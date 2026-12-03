//! `Format/Ccs.cs`: CeVIO Creative Studio projects (`.ccs`).

use std::collections::HashMap;
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use openutau_core::format::ustx::add_default_expressions;
use openutau_core::ustx::{MissingSinger, UPart, UProject, UTempo, UTimeSignature, UTrack, UVoicePart};
use roxmltree::Node;

use crate::project_import::{merge_tempos, merge_time_signatures, parse_note, push_time_signature, TICK_RATE};

struct GroupInfo {
    name: String,
    is_muted: bool,
    is_solo: bool,
}

pub fn load(file: &Path) -> Result<UProject> {
    let bytes = std::fs::read(file).with_context(|| format!("Failed to open {}", file.display()))?;
    let text = openutau_classic::text::decode(&bytes, encoding_rs::UTF_8);
    let document = roxmltree::Document::parse(&text)?;
    let root = document.root_element();
    if root.tag_name().name() != "Scenario" {
        bail!("Unrecognizable CCS file format.");
    }

    let mut project = UProject { file_path: file.to_string_lossy().into_owned(), ..Default::default() };
    add_default_expressions(&mut project);
    project.tracks.clear();
    project.parts.clear();
    project.tempos = vec![UTempo::new(0, 120.0)];
    project.time_signatures = vec![UTimeSignature::new(0, 4, 4)];

    let scene = child(root, "Sequence")
        .and_then(|sequence| child(sequence, "Scene"))
        .ok_or_else(|| anyhow!("CCS file does not contain Sequence/Scene."))?;
    let groups = build_group_map(scene);
    let mut all_tempos = Vec::new();
    let mut all_time_signatures = Vec::new();

    for unit in child(scene, "Units").into_iter().flat_map(|units| children(units, "Unit")) {
        if !unit.attribute("Category").is_some_and(|c| c.eq_ignore_ascii_case("SingerSong")) {
            continue;
        }
        let Some(song) = child(unit, "Song") else {
            continue;
        };
        let group = groups.get(unit.attribute("Group").unwrap_or(""));
        let track_name = match (unit.attribute("Name"), group) {
            (Some(name), _) if !name.trim().is_empty() => name.to_string(),
            (_, Some(group)) if !group.name.trim().is_empty() => group.name.clone(),
            _ => format!("Track{}", project.tracks.len() + 1),
        };
        let mut track = UTrack::named(&track_name);
        track.track_no = project.tracks.len();
        track.set_singer(Some(MissingSinger::create("")));
        track.mute = group.is_some_and(|g| g.is_muted);
        track.solo = group.is_some_and(|g| g.is_solo);
        let Some((mut part, tempos, time_signatures)) = parse_part(song, &track_name, &project) else {
            continue;
        };
        part.track_no = track.track_no;
        project.tracks.push(track);
        project.parts.push(UPart::Voice(part));
        all_tempos.extend(tempos);
        all_time_signatures.extend(time_signatures);
    }

    merge_tempos(&mut project, all_tempos);
    merge_time_signatures(&mut project, all_time_signatures);
    crate::after_load(&mut project);
    crate::validate(&mut project);
    log::info!("Loaded CCS file: {}, tracks={}, parts={}", file.display(), project.tracks.len(), project.parts.len());
    Ok(project)
}

fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.children().find(|c| c.is_element() && c.tag_name().name() == name)
}

fn children<'a, 'input: 'a>(node: Node<'a, 'input>, name: &'a str) -> impl Iterator<Item = Node<'a, 'input>> + 'a {
    node.children().filter(move |c| c.is_element() && c.tag_name().name() == name)
}

fn build_group_map(scene: Node) -> HashMap<String, GroupInfo> {
    let mut map = HashMap::new();
    for group in child(scene, "Groups").into_iter().flat_map(|groups| children(groups, "Group")) {
        let Some(id) = group.attribute("Id").filter(|id| !id.trim().is_empty()) else {
            continue;
        };
        map.insert(
            id.to_string(),
            GroupInfo {
                name: group.attribute("Name").unwrap_or("").to_string(),
                is_muted: attr_bool(group, "IsMuted", false),
                is_solo: attr_bool(group, "IsSolo", false),
            },
        );
    }
    map
}

fn parse_part(song: Node, name: &str, project: &UProject) -> Option<(UVoicePart, Vec<UTempo>, Vec<UTimeSignature>)> {
    let mut tempos = Vec::new();
    let mut time_signatures = vec![UTimeSignature::new(0, 4, 4)];
    let mut prev_tick = 0;
    for time in child(song, "Beat").into_iter().flat_map(|beat| children(beat, "Time")) {
        let tick = (attr_int(time, "Clock", 0) as f64 / TICK_RATE) as i32;
        push_time_signature(&mut time_signatures, &mut prev_tick, tick, attr_int(time, "Beats", 4), attr_int(time, "BeatType", 4));
    }
    for sound in child(song, "Tempo").into_iter().flat_map(|tempo| children(tempo, "Sound")) {
        let tick = (attr_int(sound, "Clock", 0) as f64 / TICK_RATE) as i32;
        tempos.push(UTempo::new(tick, attr_double(sound, "Tempo", 120.0)));
    }

    let mut part = UVoicePart { name: name.to_string(), position: 0, ..Default::default() };
    let mut part_end = 0;
    for note_node in child(song, "Score").into_iter().flat_map(|score| children(score, "Note")) {
        let mut note = parse_note(
            project,
            attr_int(note_node, "PitchStep", 0),
            attr_int(note_node, "PitchOctave", 4),
            attr_int(note_node, "Clock", 0),
            attr_int(note_node, "Duration", 0),
            note_node.attribute("Lyric").unwrap_or(""),
        );
        if let Some(phonetic) = note_node.attribute("Phonetic").filter(|p| !p.trim().is_empty()) {
            note.lyric = format!("{}[{}]", note.lyric, phonetic.replace(',', " "));
        }
        part_end = part_end.max(note.end());
        part.insert_note(note);
    }
    if part.notes.is_empty() {
        return None;
    }
    part.duration = part_end;
    Some((part, tempos, time_signatures))
}

/// `int.TryParse` with `NumberStyles.Integer`.
fn attr_int(node: Node, name: &str, default: i32) -> i32 {
    node.attribute(name).and_then(|s| s.trim().parse().ok()).unwrap_or(default)
}

/// `double.TryParse` with `NumberStyles.Float`.
fn attr_double(node: Node, name: &str, default: f64) -> f64 {
    node.attribute(name).and_then(|s| s.trim().parse().ok()).unwrap_or(default)
}

/// `bool.TryParse`.
fn attr_bool(node: Node, name: &str, default: bool) -> bool {
    match node.attribute(name).map(str::trim) {
        Some(s) if s.eq_ignore_ascii_case("true") => true,
        Some(s) if s.eq_ignore_ascii_case("false") => false,
        _ => default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CCS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<Scenario Code="7251BC4B6168E7B2992FA620BD3E1E77">
  <Sequence Id="">
    <Scene Id="">
      <Units>
        <Unit Version="1.0" Id="" Category="SingerSong" Group="g1" StartTime="00:00:00" Duration="00:00:10" CastId="A" Language="Japanese">
          <Song Version="1.07">
            <Tempo>
              <Sound Clock="0" Tempo="150" />
              <Sound Clock="7680" Tempo="90.5" />
            </Tempo>
            <Beat>
              <Time Clock="0" Beats="3" BeatType="4" />
              <Time Clock="5760" Beats="4" BeatType="4" />
            </Beat>
            <Score>
              <Note Clock="0" PitchStep="0" PitchOctave="4" Duration="960" Lyric="あ" />
              <Note Clock="960" PitchStep="2" PitchOctave="4" Duration="961" Lyric="ー" />
              <Note Clock="1921" PitchStep="11" PitchOctave="3" Duration="41" Lyric="か" Phonetic="k,a" />
            </Score>
          </Song>
        </Unit>
        <Unit Category="SingerSong" Name="Second" Group="g2">
          <Song><Score><Note Clock="3840" PitchStep="9" PitchOctave="5" Duration="1920" Lyric="la" /></Score></Song>
        </Unit>
        <Unit Category="SingerSong" Group="g1"><Song><Score /></Song></Unit>
        <Unit Category="Talk" Group="g1"><Song><Score><Note Clock="0" Duration="960" Lyric="x" /></Score></Song></Unit>
      </Units>
      <Groups>
        <Group Version="1.0" Id="g1" Category="SingerSong" Name="Vocal" IsSolo="True" IsMuted="false" />
        <Group Id="g2" Category="SingerSong" Name="Other" IsMuted="True" />
      </Groups>
    </Scene>
  </Sequence>
</Scenario>"#;

    fn load_text(text: &str) -> Result<UProject> {
        let path = std::env::temp_dir().join(format!("openutau-formats-ccs-{}-{}.ccs", std::process::id(), text.len()));
        std::fs::write(&path, text).unwrap();
        let result = load(&path);
        std::fs::remove_file(&path).unwrap();
        result
    }

    #[test]
    fn notes_tracks_and_tempos_are_imported() {
        let project = load_text(CCS).unwrap();

        let tracks: Vec<(&str, bool, bool)> = project.tracks.iter().map(|t| (t.track_name.as_str(), t.mute, t.solo)).collect();
        assert_eq!(tracks, vec![("Vocal", false, true), ("Second", true, false)]);
        let part = project.parts[0].as_voice().unwrap();
        let notes: Vec<(i32, i32, i32, &str)> = part.notes.iter().map(|n| (n.position, n.duration, n.tone, n.lyric.as_str())).collect();
        assert_eq!(notes, vec![(0, 480, 60, "あ"), (480, 480, 62, "-"), (960, 20, 59, "か[k a]")]);
        assert!(part.duration >= 980);
        let second = project.parts[1].as_voice().unwrap();
        assert_eq!(second.track_no, 1);
        assert_eq!(second.notes.iter().map(|n| (n.position, n.duration, n.tone)).collect::<Vec<_>>(), vec![(1920, 960, 81)]);
        assert_eq!(project.tempos, vec![UTempo::new(0, 150.0), UTempo::new(3840, 90.5)]);
        // The default 4/4 at bar 0 wins over the file's first signature, as in the original.
        assert_eq!(project.time_signatures, vec![UTimeSignature::new(0, 4, 4), UTimeSignature::new(2, 4, 4)]);
    }

    #[test]
    fn other_roots_are_rejected() {
        let error = load_text("<Other />").unwrap_err();
        assert!(error.to_string().contains("Unrecognizable CCS file format."));
        let error = load_text("<Scenario><Sequence /></Scenario>").unwrap_err();
        assert!(error.to_string().contains("Sequence/Scene"));
    }
}
