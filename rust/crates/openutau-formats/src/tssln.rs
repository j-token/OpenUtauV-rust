//! `Format/Tssln.cs`: VoiSona projects (`.tssln`), a binary JUCE ValueTree.

use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use indexmap::IndexMap;
use openutau_core::format::ustx::add_default_expressions;
use openutau_core::ustx::{MissingSinger, UPart, UProject, UTempo, UTimeSignature, UTrack, UVoicePart};

use crate::project_import::{merge_tempos, merge_time_signatures, parse_note, push_time_signature, TICK_RATE};

/// A JUCE `var` after `JuceNode.ToDictionary`; `None` stands for null.
#[derive(Clone, Debug, PartialEq)]
enum Var {
    Int(i32),
    Bool(bool),
    Double(f64),
    String(String),
    Int64(i64),
    List(Vec<Option<Var>>),
    Dict(Dict),
    Bytes(Vec<u8>),
}

type Dict = IndexMap<String, Option<Var>>;

pub fn load(file: &Path) -> Result<UProject> {
    let bytes = std::fs::read(file).with_context(|| format!("Failed to open {}", file.display()))?;
    let root = parse_root(&bytes, 0)?;
    if root.name != "TSSolution" {
        bail!("Unrecognizable TSSLN file format.");
    }
    let root_data = root.to_dict();

    let mut project = UProject { file_path: file.to_string_lossy().into_owned(), ..Default::default() };
    add_default_expressions(&mut project);
    project.tracks.clear();
    project.parts.clear();
    project.tempos = vec![UTempo::new(0, 120.0)];
    project.time_signatures = vec![UTimeSignature::new(0, 4, 4)];

    let mut all_tempos = Vec::new();
    let mut all_time_signatures = Vec::new();
    for track_group in dicts(get_list(&root_data, "Tracks")) {
        for track_item in dicts(get_list(track_group, "Track")) {
            if get_int(track_item, "Type", -1) != 0 {
                continue;
            }
            let Some((track, part, tempos, time_signatures)) = parse_singing_track(track_item, &project) else {
                continue;
            };
            project.tracks.push(track);
            project.parts.push(UPart::Voice(part));
            all_tempos.extend(tempos);
            all_time_signatures.extend(time_signatures);
        }
    }

    merge_tempos(&mut project, all_tempos);
    merge_time_signatures(&mut project, all_time_signatures);
    crate::after_load(&mut project);
    crate::validate(&mut project);
    log::info!("Loaded TSSLN file: {}, tracks={}, parts={}", file.display(), project.tracks.len(), project.parts.len());
    Ok(project)
}

fn parse_singing_track(track_item: &Dict, project: &UProject) -> Option<(UTrack, UVoicePart, Vec<UTempo>, Vec<UTimeSignature>)> {
    let plugin_data = get_dict(track_item, "PluginData")?;
    let state_information = get_dict(plugin_data, "StateInformation")?;

    let track_name = get_string(track_item, "Name", "VoiSona Track");
    let mut track = UTrack::named(&track_name);
    track.track_no = project.tracks.len();
    track.set_singer(Some(MissingSinger::create("")));
    let mut part = UVoicePart { name: track_name, position: 0, ..Default::default() };

    let mut tempos = Vec::new();
    let mut time_signatures = vec![UTimeSignature::new(0, 4, 4)];
    let mut prev_tick = 0;
    let mut part_end = 0;
    for song in dicts(get_list(state_information, "Song")) {
        for beat in dicts(get_list(song, "Beat")) {
            for time in dicts(get_list(beat, "Time")) {
                let tick = (get_int(time, "Clock", 0) as f64 / TICK_RATE) as i32;
                push_time_signature(&mut time_signatures, &mut prev_tick, tick, get_int(time, "Beats", 4), get_int(time, "BeatType", 4));
            }
        }
        for tempo_group in dicts(get_list(song, "Tempo")) {
            for sound in dicts(get_list(tempo_group, "Sound")) {
                let tick = (get_int(sound, "Clock", 0) as f64 / TICK_RATE) as i32;
                tempos.push(UTempo::new(tick, get_double(sound, "Tempo", 120.0)));
            }
        }
        for score in dicts(get_list(song, "Score")) {
            for note_node in dicts(get_list(score, "Note")) {
                let note = parse_note(
                    project,
                    get_int(note_node, "PitchStep", 0),
                    get_int(note_node, "PitchOctave", 4),
                    get_int(note_node, "Clock", 0),
                    get_int(note_node, "Duration", 0),
                    &get_string(note_node, "Lyric", ""),
                );
                part_end = part_end.max(note.end());
                part.insert_note(note);
            }
        }
    }

    if part.notes.is_empty() {
        return None;
    }
    part.duration = part_end;
    part.track_no = track.track_no;
    Some((track, part, tempos, time_signatures))
}

fn dicts(list: &[Option<Var>]) -> impl Iterator<Item = &Dict> {
    list.iter().filter_map(|v| match v {
        Some(Var::Dict(d)) => Some(d),
        _ => None,
    })
}

fn get_list<'a>(dict: &'a Dict, key: &str) -> &'a [Option<Var>] {
    match dict.get(key) {
        Some(Some(Var::List(list))) => list,
        _ => &[],
    }
}

/// Binary plugin data arrives wrapped as `{ "<NodeName>": { ... } }`, which is unwrapped.
fn get_dict<'a>(dict: &'a Dict, key: &str) -> Option<&'a Dict> {
    let Some(Some(Var::Dict(result))) = dict.get(key) else {
        return None;
    };
    if result.len() == 1 && !result.contains_key("Song") && !result.contains_key("StateInformation") {
        if let Some((_, Some(Var::Dict(inner)))) = result.first() {
            return Some(inner);
        }
    }
    Some(result)
}

fn get_string(dict: &Dict, key: &str, default: &str) -> String {
    match dict.get(key) {
        Some(Some(Var::String(s))) => s.clone(),
        _ => default.to_string(),
    }
}

fn get_int(dict: &Dict, key: &str, default: i32) -> i32 {
    match dict.get(key) {
        Some(Some(Var::Int(i))) => *i,
        Some(Some(Var::Int64(l))) => *l as i32,
        Some(Some(Var::Double(d))) => *d as i32,
        _ => default,
    }
}

fn get_double(dict: &Dict, key: &str, default: f64) -> f64 {
    match dict.get(key) {
        Some(Some(Var::Int(i))) => *i as f64,
        Some(Some(Var::Int64(l))) => *l as f64,
        Some(Some(Var::Double(d))) => *d,
        _ => default,
    }
}

struct JuceNode {
    name: String,
    attributes: Dict,
    children: Vec<JuceNode>,
}

impl JuceNode {
    /// Attributes, then children grouped by name into lists, a group replacing a same-named attribute.
    fn to_dict(&self) -> Dict {
        let mut dict = self.attributes.clone();
        let mut groups: IndexMap<&str, Vec<Option<Var>>> = IndexMap::new();
        for child in &self.children {
            groups.entry(child.name.as_str()).or_default().push(Some(Var::Dict(child.to_dict())));
        }
        for (name, list) in groups {
            dict.insert(name.to_string(), Some(Var::List(list)));
        }
        dict
    }
}

/// Deeper nesting than any project has; stops a crafted file from overflowing the stack.
const MAX_DEPTH: usize = 256;

const TYPE_INT: u8 = 1;
const TYPE_BOOL_TRUE: u8 = 2;
const TYPE_BOOL_FALSE: u8 = 3;
const TYPE_DOUBLE: u8 = 4;
const TYPE_STRING: u8 = 5;
const TYPE_INT64: u8 = 6;
const TYPE_ARRAY: u8 = 7;
const TYPE_BINARY: u8 = 8;

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Result<u8> {
        let b = *self.bytes.get(self.pos).ok_or_else(|| anyhow!("Unable to read beyond the end of the stream."))?;
        self.pos += 1;
        Ok(b)
    }

    fn exact<const N: usize>(&mut self) -> Result<[u8; N]> {
        let bytes = self.bytes.get(self.pos..self.pos + N).ok_or_else(|| anyhow!("Unable to read beyond the end of the stream."))?;
        self.pos += N;
        Ok(bytes.try_into().expect("N bytes"))
    }

    /// `BinaryReader.ReadBytes`: up to `count` bytes, fewer at the end of the stream.
    fn up_to(&mut self, count: usize) -> &'a [u8] {
        let end = self.pos.saturating_add(count).min(self.bytes.len());
        let bytes = &self.bytes[self.pos..end];
        self.pos = end;
        bytes
    }

    fn compressed_int(&mut self) -> Result<i32> {
        let width = self.byte()?;
        let mut value = 0i32;
        for i in 0..width as u32 {
            value |= (self.byte()? as i32).wrapping_shl(8 * i);
        }
        Ok(value)
    }

    fn cstring(&mut self) -> Result<String> {
        let start = self.pos;
        while self.byte()? != 0 {}
        Ok(String::from_utf8_lossy(&self.bytes[start..self.pos - 1]).into_owned())
    }

    fn node(&mut self, depth: usize) -> Result<JuceNode> {
        if depth > MAX_DEPTH {
            bail!("TSSLN nodes nest too deeply.");
        }
        let mut node = JuceNode { name: self.cstring()?, attributes: Dict::new(), children: Vec::new() };
        for _ in 0..self.compressed_int()? {
            let name = self.cstring()?;
            let value = self.variant(depth)?;
            node.attributes.insert(name, value);
        }
        for _ in 0..self.compressed_int()? {
            node.children.push(self.node(depth + 1)?);
        }
        Ok(node)
    }

    fn variant(&mut self, depth: usize) -> Result<Option<Var>> {
        let length = self.compressed_int()?;
        if length <= 0 {
            return Ok(None);
        }
        let mut payload = Reader { bytes: self.up_to(length as usize), pos: 0 };
        Ok(match payload.byte()? {
            TYPE_INT => Some(Var::Int(i32::from_le_bytes(payload.exact()?))),
            TYPE_BOOL_TRUE => Some(Var::Bool(true)),
            TYPE_BOOL_FALSE => Some(Var::Bool(false)),
            TYPE_DOUBLE => Some(Var::Double(f64::from_le_bytes(payload.exact()?))),
            TYPE_STRING => Some(Var::String(payload.cstring()?)),
            TYPE_INT64 => Some(Var::Int64(i64::from_le_bytes(payload.exact()?))),
            TYPE_ARRAY => {
                let count = payload.compressed_int()?;
                if count < 0 {
                    bail!("Negative array length.");
                }
                let mut list = Vec::new();
                for _ in 0..count {
                    list.push(payload.variant(depth + 1)?);
                }
                Some(Var::List(list))
            }
            TYPE_BINARY => {
                let rest = payload.up_to(usize::MAX);
                Some(match parse_root(rest, depth + 1) {
                    Ok(node) => Var::Dict(Dict::from([(node.name.clone(), Some(Var::Dict(node.to_dict())))])),
                    Err(_) => Var::Bytes(rest.to_vec()),
                })
            }
            _ => None,
        })
    }
}

fn parse_root(bytes: &[u8], depth: usize) -> Result<JuceNode> {
    Reader { bytes, pos: 0 }.node(depth)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cint(value: i32) -> Vec<u8> {
        let bytes = value.to_le_bytes();
        let width = bytes.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
        let mut out = vec![width as u8];
        out.extend(&bytes[..width]);
        out
    }

    fn cstr(s: &str) -> Vec<u8> {
        let mut out = s.as_bytes().to_vec();
        out.push(0);
        out
    }

    fn var(type_byte: u8, data: &[u8]) -> Vec<u8> {
        let mut payload = vec![type_byte];
        payload.extend(data);
        let mut out = cint(payload.len() as i32);
        out.extend(payload);
        out
    }

    fn int(v: i32) -> Vec<u8> {
        var(TYPE_INT, &v.to_le_bytes())
    }

    fn string(s: &str) -> Vec<u8> {
        var(TYPE_STRING, &cstr(s))
    }

    fn node(name: &str, attributes: &[(&str, Vec<u8>)], children: &[Vec<u8>]) -> Vec<u8> {
        let mut out = cstr(name);
        out.extend(cint(attributes.len() as i32));
        for (key, value) in attributes {
            out.extend(cstr(key));
            out.extend(value);
        }
        out.extend(cint(children.len() as i32));
        for child in children {
            out.extend(child);
        }
        out
    }

    fn note(clock: Vec<u8>, duration: i32, step: i32, octave: i32, lyric: &str) -> Vec<u8> {
        let attributes = [
            ("Clock", clock),
            ("Duration", int(duration)),
            ("PitchStep", int(step)),
            ("PitchOctave", int(octave)),
            ("Lyric", string(lyric)),
            ("Phoneme", string("x")),
        ];
        node("Note", &attributes, &[])
    }

    fn singing_track(name: &str, track_type: i32, song: Vec<u8>) -> Vec<u8> {
        let state = node("TSSPluginState", &[], &[song]);
        let plugin = node("Plugin", &[("StateInformation", var(TYPE_BINARY, &state))], &[]);
        node("Track", &[("Type", int(track_type)), ("Name", string(name)), ("PluginData", var(TYPE_BINARY, &plugin))], &[])
    }

    fn solution() -> Vec<u8> {
        let song = node(
            "Song",
            &[],
            &[
                node("Beat", &[], &[node("Time", &[("Clock", int(0)), ("Beats", int(3)), ("BeatType", int(4))], &[]), node("Time", &[("Clock", int(5760)), ("Beats", int(4)), ("BeatType", int(4))], &[])]),
                node("Tempo", &[], &[node("Sound", &[("Clock", int(0)), ("Tempo", var(TYPE_DOUBLE, &150.0f64.to_le_bytes()))], &[]), node("Sound", &[("Clock", var(TYPE_INT64, &7680i64.to_le_bytes())), ("Tempo", int(90))], &[])]),
                node(
                    "Score",
                    &[],
                    &[
                        note(int(0), 960, 0, 4, "あ"),
                        note(var(TYPE_DOUBLE, &960.0f64.to_le_bytes()), 961, 2, 4, "ー"),
                        note(int(1921), 41, 11, 3, "か"),
                    ],
                ),
            ],
        );
        let other = node("Song", &[], &[node("Score", &[], &[note(int(0), 960, 0, 4, "x")])]);
        let tracks = node("Tracks", &[], &[singing_track("Voice", 0, song), singing_track("Audio", 1, other)]);
        node("TSSolution", &[("Version", string("1"))], &[tracks])
    }

    fn load_bytes(bytes: &[u8]) -> Result<UProject> {
        let path = std::env::temp_dir().join(format!("openutau-formats-tssln-{}-{}.tssln", std::process::id(), bytes.len()));
        std::fs::write(&path, bytes).unwrap();
        let result = load(&path);
        std::fs::remove_file(&path).unwrap();
        result
    }

    #[test]
    fn notes_tracks_and_tempos_are_imported() {
        let project = load_bytes(&solution()).unwrap();

        assert_eq!(project.tracks.len(), 1);
        assert_eq!(project.tracks[0].track_name, "Voice");
        assert_eq!(project.parts.len(), 1);
        let part = project.parts[0].as_voice().unwrap();
        assert_eq!(part.name, "Voice");
        let notes: Vec<(i32, i32, i32, &str)> = part.notes.iter().map(|n| (n.position, n.duration, n.tone, n.lyric.as_str())).collect();
        assert_eq!(notes, vec![(0, 480, 60, "あ"), (480, 480, 62, "-"), (960, 20, 59, "か")]);
        assert!(part.duration >= 980);
        assert_eq!(project.tempos, vec![UTempo::new(0, 150.0), UTempo::new(3840, 90.0)]);
        assert_eq!(project.time_signatures, vec![UTimeSignature::new(0, 4, 4), UTimeSignature::new(2, 4, 4)]);
    }

    #[test]
    fn other_roots_are_rejected() {
        let error = load_bytes(&node("Other", &[], &[])).unwrap_err();
        assert!(error.to_string().contains("Unrecognizable TSSLN file format."));
        assert!(load_bytes(&[b'T', b'S']).is_err());
    }

    #[test]
    fn compressed_ints_are_little_endian_by_width() {
        let mut reader = Reader { bytes: &[2, 0x34, 0x12, 0], pos: 0 };
        assert_eq!(reader.compressed_int().unwrap(), 0x1234);
        assert_eq!(reader.compressed_int().unwrap(), 0);
    }

    #[test]
    fn unparsable_binary_stays_bytes() {
        let bytes = node("N", &[("B", var(TYPE_BINARY, &[0xff, 0xff]))], &[]);
        let root = parse_root(&bytes, 0).unwrap();
        assert_eq!(root.to_dict()["B"], Some(Var::Bytes(vec![0xff, 0xff])));
    }
}
