use std::path::Path;

use anyhow::{bail, Context, Result};
use indexmap::IndexMap;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::util::write_utf8_with_bom;

use crate::ustx::{
    abbr, default_exp_selectors_vec, UExpressionDescriptor, UNote, UPart, UPhonemeOverride, UProject, UTempo,
    UTimeSignature, UTrack, UVoicePart, UWavePart,
};

pub const USTX_VERSION: (u32, u32) = (0, 10);

pub fn version_string() -> String {
    format!("{}.{}", USTX_VERSION.0, USTX_VERSION.1)
}

/// On-disk layout of a .ustx file, in the original field order.
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct UstxFile {
    name: String,
    comment: String,
    output_dir: String,
    cache_dir: String,
    ustx_version: String,
    bpm: f64,
    beat_per_bar: i32,
    beat_unit: i32,
    expressions: IndexMap<String, UExpressionDescriptor>,
    exp_selectors: Vec<String>,
    exp_primary: i32,
    exp_secondary: i32,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_expression_graphs")]
    expression_graphs: Option<serde_yaml::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    default_expression_graphs: Option<IndexMap<String, String>>,
    key: i32,
    time_signatures: Vec<UTimeSignature>,
    tempos: Vec<UTempo>,
    tracks: Vec<UTrack>,
    voice_parts: Vec<UVoicePart>,
    wave_parts: Vec<UWavePart>,
    #[serde(rename = "$unknown_keys", skip_deserializing, skip_serializing_if = "serde_yaml::Mapping::is_empty")]
    unknown_keys: serde_yaml::Mapping,
}

impl Default for UstxFile {
    fn default() -> Self {
        UstxFile {
            name: "New Project".into(),
            comment: String::new(),
            output_dir: "Vocal".into(),
            cache_dir: "UCache".into(),
            ustx_version: String::new(),
            bpm: 120.0,
            beat_per_bar: 4,
            beat_unit: 4,
            expressions: IndexMap::new(),
            exp_selectors: default_exp_selectors_vec(),
            exp_primary: 0,
            exp_secondary: 1,
            expression_graphs: None,
            default_expression_graphs: None,
            key: 0,
            time_signatures: Vec::new(),
            tempos: Vec::new(),
            tracks: Vec::new(),
            voice_parts: Vec::new(),
            wave_parts: Vec::new(),
            unknown_keys: serde_yaml::Mapping::new(),
        }
    }
}

fn serialize_expression_graphs<S: serde::Serializer>(
    graphs: &Option<serde_yaml::Value>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match graphs {
        Some(graphs) => super::expression_graph_yaml::ExpressionGraphsYaml(graphs).serialize(serializer),
        None => serializer.serialize_none(),
    }
}

fn parse_version(text: &str) -> (u32, u32) {
    let mut parts = text.trim().split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0))
}

pub fn add_default_expressions(project: &mut UProject) -> Vec<String> {
    use UExpressionDescriptor as D;
    let worldline = crate::render::WORLDLINE_RESAMPLER_NAME;
    let descriptors = [
        D::curve("dynamics (curve)", abbr::DYN, -240.0, 120.0, 0.0),
        D::curve("pitch deviation (curve)", abbr::PITD, -1200.0, 1200.0, 0.0),
        D::options("voice color", abbr::CLR, false, &[]),
        D::options("resampler engine", abbr::ENG, false, &["", worldline]),
        D::numerical("velocity", abbr::VEL, 0.0, 200.0, 100.0),
        D::numerical("volume", abbr::VOL, 0.0, 200.0, 100.0),
        D::numerical("attack", abbr::ATK, 0.0, 200.0, 100.0),
        D::numerical("decay", abbr::DEC, 0.0, 100.0, 0.0),
        D::numerical_with_flag("gender", abbr::GEN, -100.0, 100.0, 0.0, "g"),
        D::curve("gender (curve)", abbr::GENC, -100.0, 100.0, 0.0),
        D::numerical_with_flag("breath", abbr::BRE, 0.0, 100.0, 0.0, "B"),
        D::curve("breathiness (curve)", abbr::BREC, -100.0, 100.0, 0.0),
        D::numerical_with_flag("lowpass", abbr::LPF, 0.0, 100.0, 0.0, "H"),
        D::numerical_with_flag("normalize", abbr::NORM, 0.0, 100.0, 86.0, "P"),
        D::numerical("modulation", abbr::MOD, 0.0, 100.0, 0.0),
        D::numerical("modulation plus", abbr::MODP, 0.0, 100.0, 0.0),
        D::numerical("alternate", abbr::ALT, 0.0, 16.0, 0.0),
        D::options("direct", abbr::DIR, false, &["off", "on"]),
        D::numerical("tone shift", abbr::SHFT, -36.0, 36.0, 0.0),
        D::curve("tone shift (curve)", abbr::SHFC, -1200.0, 1200.0, 0.0),
        D::curve("tension (curve)", abbr::TENC, -100.0, 100.0, 0.0),
        D::curve("voicing (curve)", abbr::VOIC, 0.0, 100.0, 100.0),
        D::options("cross synthesis color", abbr::XSYC, false, &[]),
        D::curve("cross synthesis (curve)", abbr::XSY, 0.0, 100.0, 0.0),
        D::curve("growl (curve)", abbr::GRWC, 0.0, 100.0, 0.0),
        D::masked_curve("rendered pitch (masked curve)", abbr::RPIT, 2400.0, 10800.0, 6000.0),
        D::masked_curve("pitch override (masked curve)", abbr::PITO, 2400.0, 10800.0, 6000.0),
    ];
    for descriptor in descriptors {
        project.register_expression(descriptor);
    }

    let mut merged = Vec::new();
    for (flag, target, label) in [("g", abbr::GEN, "g flag -> gender"), ("B", abbr::BRE, "B flag -> bre"), ("H", abbr::LPF, "H flag-> lpf"), ("P", abbr::NORM, "P flag-> normalize")] {
        let old = project
            .expressions
            .values()
            .find(|e| e.flag() == flag && e.abbr != target)
            .map(|e| e.abbr.clone());
        if let Some(old_abbr) = old {
            project.merge_expression(&old_abbr, target);
            merged.push(label.to_string());
        }
    }
    merged
}

pub fn create() -> UProject {
    let mut project = UProject { saved: false, ..UProject::default() };
    add_default_expressions(&mut project);
    project
}

/// Serializes a project to ustx text. Runtime-only state is left untouched.
pub fn to_yaml(project: &mut UProject) -> Result<String> {
    project.ustx_version = version_string();
    project.before_save();
    let project_dir = Path::new(&project.file_path).parent().map(Path::to_path_buf);
    let mut voice_parts: Vec<UVoicePart> = project.parts.iter().filter_map(UPart::as_voice).cloned().collect();
    voice_parts.sort_by_key(|p| (p.track_no, p.position));
    let mut wave_parts: Vec<UWavePart> = project.parts.iter().filter_map(UPart::as_wave).cloned().collect();
    wave_parts.sort_by_key(|p| (p.track_no, p.position));
    for part in &mut wave_parts {
        if let Some(dir) = &project_dir {
            part.relative_path = Some(relative_path(dir, Path::new(&part.file_path)));
        }
    }
    let file = UstxFile {
        name: project.name.clone(),
        comment: project.comment.clone(),
        output_dir: project.output_dir.clone(),
        cache_dir: project.cache_dir.clone(),
        ustx_version: project.ustx_version.clone(),
        bpm: 120.0,
        beat_per_bar: 4,
        beat_unit: 4,
        expressions: project.expressions.clone(),
        exp_selectors: project.exp_selectors.clone(),
        exp_primary: project.exp_primary,
        exp_secondary: project.exp_secondary,
        expression_graphs: project.expression_graphs.clone(),
        default_expression_graphs: project.default_expression_graphs.clone(),
        key: project.key,
        time_signatures: project.time_signatures.clone(),
        tempos: project.tempos.clone(),
        tracks: project.tracks.clone(),
        voice_parts,
        wave_parts,
        unknown_keys: project.unknown_keys.clone(),
    };
    Ok(super::yaml_writer::to_string(&file)?)
}

pub fn save(path: &Path, project: &mut UProject) -> Result<()> {
    project.file_path = path.to_string_lossy().into_owned();
    let text = to_yaml(project)?;
    write_utf8_with_bom(path, &text).with_context(|| format!("Failed to save ustx: {}", path.display()))?;
    project.saved = true;
    set_recovery_path(String::new());
    Ok(())
}

/// Writes a recovery copy through a temporary file without touching the project's path or saved
/// flag, and remembers it for the welcome page's recovery button unless it is the project file.
pub fn auto_save(path: &Path, project: &mut UProject) -> Result<()> {
    let text = to_yaml(project)?;
    let mut temp_path = path.as_os_str().to_owned();
    temp_path.push(".tmp");
    write_utf8_with_bom(Path::new(&temp_path), &text)?;
    std::fs::rename(&temp_path, path)?;
    let path = path.to_string_lossy().into_owned();
    if path != project.file_path {
        set_recovery_path(path);
    }
    Ok(())
}

fn set_recovery_path(path: String) {
    crate::util::preferences::get_mut().recovery_path = path;
    crate::util::preferences::save();
}

/// Parses ustx text; singers and phonemizers are resolved later by the caller.
pub fn from_yaml(text: &str, file_path: &str) -> Result<UProject> {
    let mut file: UstxFile = serde_yaml::from_str(text)?;
    attach_unknown_keys(&mut file, &serde_yaml::from_str(text)?);
    let version = parse_version(&file.ustx_version);
    if version > USTX_VERSION {
        bail!("Project file is newer than software: {file_path}");
    }
    let mut project = UProject {
        name: file.name,
        comment: file.comment,
        output_dir: file.output_dir,
        cache_dir: file.cache_dir,
        ustx_version: file.ustx_version,
        expressions: file.expressions,
        exp_selectors: file.exp_selectors,
        exp_primary: file.exp_primary,
        exp_secondary: file.exp_secondary,
        expression_graphs: file.expression_graphs,
        default_expression_graphs: file.default_expression_graphs,
        key: file.key,
        time_signatures: file.time_signatures,
        tempos: file.tempos,
        tracks: file.tracks,
        parts: Vec::new(),
        unknown_keys: file.unknown_keys,
        file_path: file_path.to_string(),
        saved: true,
        time_axis: Default::default(),
    };
    if version < (0, 6) || project.time_signatures.is_empty() {
        project.time_signatures = vec![UTimeSignature::new(0, file.beat_per_bar, file.beat_unit)];
    }
    if version < (0, 6) || project.tempos.is_empty() {
        project.tempos = vec![UTempo::new(0, file.bpm)];
    }
    if project.tracks.is_empty() {
        project.tracks.push(UTrack::named("Track1"));
    }
    add_default_expressions(&mut project);
    project.build_time_axis();

    let project_dir = Path::new(file_path).parent().map(Path::to_path_buf).unwrap_or_default();
    project.parts.extend(file.voice_parts.into_iter().map(UPart::Voice));
    project.parts.extend(file.wave_parts.into_iter().map(|mut wave| {
        let relative = wave.relative_path.clone().unwrap_or_default();
        let full = project_dir.join(relative);
        let full = full.canonicalize().unwrap_or(full);
        wave.set_file_path(&strip_verbatim(&full.to_string_lossy()));
        UPart::Wave(wave)
    }));
    for (i, track) in project.tracks.iter_mut().enumerate() {
        track.track_no = i;
        if !track.solo && track.mute {
            track.muted = true;
        }
    }

    if version < (0, 4) {
        if let Some(mut exp) = project.expressions.get("acc").filter(|e| e.name == "accent").cloned() {
            project.expressions.shift_remove("acc");
            exp.abbr = abbr::ATK.into();
            exp.name = "attack".into();
            project.expressions.insert(abbr::ATK.into(), exp);
            for part in project.parts.iter_mut().filter_map(UPart::as_voice_mut) {
                for e in part.notes.iter_mut().flat_map(|n| n.phoneme_expressions.iter_mut()) {
                    if e.abbr == "acc" {
                        e.abbr = abbr::ATK.into();
                    }
                }
            }
        }
    }
    if version < (0, 5) {
        for note in project.parts.iter_mut().filter_map(UPart::as_voice_mut).flat_map(|p| p.notes.iter_mut()) {
            if note.lyric.starts_with("...") {
                note.lyric = note.lyric.replace("...", "+");
            }
        }
    }
    if version < (0, 7) {
        let mut selectors = default_exp_selectors_vec();
        if project.exp_selectors.len() < selectors.len() {
            for (i, s) in project.exp_selectors.iter().enumerate() {
                selectors[i] = s.clone();
            }
            project.exp_selectors = selectors;
        }
    }
    project.ustx_version = version_string();
    Ok(project)
}

/// Keeps the keys of `raw`, the same document read untyped, that the typed structs did not take.
/// Serde reads lists in order, so `raw`'s sequences line up with the typed ones.
fn attach_unknown_keys(file: &mut UstxFile, raw: &serde_yaml::Value) {
    file.unknown_keys = unknown_keys::<UstxFile>(raw);
    for (track, raw) in file.tracks.iter_mut().zip(raw_seq(raw, "tracks")) {
        track.unknown_keys = unknown_keys::<UTrack>(raw);
    }
    for (part, raw) in file.voice_parts.iter_mut().zip(raw_seq(raw, "voice_parts")) {
        part.unknown_keys = unknown_keys::<UVoicePart>(raw);
        for (note, raw) in part.notes.iter_mut().zip(raw_seq(raw, "notes")) {
            note.unknown_keys = unknown_keys::<UNote>(raw);
            for (o, raw) in note.phoneme_overrides.iter_mut().zip(raw_seq(raw, "phoneme_overrides")) {
                o.unknown_keys = unknown_keys::<UPhonemeOverride>(raw);
            }
        }
    }
    for (part, raw) in file.wave_parts.iter_mut().zip(raw_seq(raw, "wave_parts")) {
        part.unknown_keys = unknown_keys::<UWavePart>(raw);
    }
}

fn raw_seq<'a>(raw: &'a serde_yaml::Value, key: &str) -> &'a [serde_yaml::Value] {
    raw.get(key).and_then(serde_yaml::Value::as_sequence).map_or(&[], Vec::as_slice)
}

fn unknown_keys<T: DeserializeOwned>(raw: &serde_yaml::Value) -> serde_yaml::Mapping {
    let known = field_names::<T>();
    raw.as_mapping()
        .map(|m| {
            m.iter()
                .filter(|(k, _)| !k.as_str().is_some_and(|k| known.contains(&k)))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// The field names a derived `Deserialize` asks for, including renames.
fn field_names<T: DeserializeOwned>() -> &'static [&'static str] {
    struct Probe<'a>(&'a mut &'static [&'static str]);

    impl<'de> serde::Deserializer<'de> for Probe<'_> {
        type Error = serde::de::value::Error;

        fn deserialize_any<V: serde::de::Visitor<'de>>(self, _visitor: V) -> Result<V::Value, Self::Error> {
            Err(serde::de::Error::custom("field probe"))
        }

        fn deserialize_struct<V: serde::de::Visitor<'de>>(
            self,
            _name: &'static str,
            fields: &'static [&'static str],
            _visitor: V,
        ) -> Result<V::Value, Self::Error> {
            *self.0 = fields;
            Err(serde::de::Error::custom("field probe"))
        }

        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option unit
            unit_struct newtype_struct seq tuple tuple_struct map enum identifier ignored_any
        }
    }

    let mut fields: &'static [&'static str] = &[];
    let _ = T::deserialize(Probe(&mut fields));
    fields
}

pub fn load(path: &Path) -> Result<UProject> {
    let bytes = std::fs::read(path).with_context(|| format!("Failed to open {}", path.display()))?;
    let text = String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).into_owned();
    from_yaml(&text, &path.to_string_lossy())
}

pub fn strip_verbatim(path: &str) -> String {
    path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
}

/// `Path.GetRelativePath` equivalent for absolute paths.
pub fn relative_path(base_dir: &Path, target: &Path) -> String {
    let base: Vec<_> = base_dir.components().collect();
    let target_components: Vec<_> = target.components().collect();
    let common = base.iter().zip(&target_components).take_while(|(a, b)| {
        a.as_os_str().to_string_lossy().eq_ignore_ascii_case(&b.as_os_str().to_string_lossy())
    }).count();
    if common == 0 {
        return target.to_string_lossy().into_owned();
    }
    let mut parts: Vec<String> = std::iter::repeat_n("..".to_string(), base.len() - common).collect();
    parts.extend(target_components[common..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
    if parts.is_empty() {
        return ".".into();
    }
    parts.join(std::path::MAIN_SEPARATOR_STR)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ustx::UTickRange;

    #[test]
    fn project_round_trips_through_yaml() {
        let mut project = create();
        let mut part = UVoicePart { duration: 1920, ..Default::default() };
        part.insert_note(UNote { position: 0, duration: 480, tone: 60, lyric: "la".into(), ..Default::default() });
        project.parts.push(UPart::Voice(part));

        let yaml = to_yaml(&mut project).unwrap();
        let loaded = from_yaml(&yaml, "test.ustx").unwrap();

        assert_eq!(loaded.parts.len(), 1);
        assert_eq!(loaded.parts[0].as_voice().unwrap().notes[0].lyric, "la");
        assert_eq!(loaded.expressions.len(), project.expressions.len());
        assert!(yaml.starts_with("name: New Project\ncomment: \"\"\noutput_dir: Vocal\n"));
        assert!(yaml.contains("voice_parts:\n- duration: 1920\n  name: New Part\n"));
    }

    const UTAUV_PROJECT: &str = "name: utauv
ustx_version: 0.10
future_project_key: kept
tracks:
- phonemizer: OpenUtau.Core.DefaultPhonemizer
  track_name: Track1
  future_track_key: {a: 1}
voice_parts:
- duration: 960
  name: Part
  track_no: 0
  position: 0
  notes:
  - position: 0
    duration: 480
    tone: 60
    lyric: la
    vibrato: {length: 50, period: 175, depth: 25, in: 10, out: 10, shift: 0, drift: 0, vol_link: 0, variation: 1.5, pitch_variation: 0.25, variation_freq: 3, variation_seed: 12345}
    tuning: 0
    diff_singer_retake: 2
    phoneme_expressions:
    - {index: 0, abbr: xsyc, value: 1}
    phoneme_overrides:
    - index: 0
      offset: 10
      future_override_key: 7
    future_note_key: [1, 2]
  curves: []
  masked_curves: []
  preserved_ranges:
  - start: 0
    end: 480
  - start: 600
    end: 900
  future_part_key: true
wave_parts:
- name: Wave
  track_no: 0
  position: 0
  relative_path: a.wav
  future_wave_key: \"x\"
";

    #[test]
    fn utauv_fields_round_trip() {
        let mut project = from_yaml(UTAUV_PROJECT, "test.ustx").unwrap();
        let yaml = to_yaml(&mut project).unwrap();
        let loaded = from_yaml(&yaml, "test.ustx").unwrap();

        let part = loaded.parts[0].as_voice().unwrap();
        assert_eq!(part.preserved_ranges, Some(vec![UTickRange::new(0, 480), UTickRange::new(600, 900)]));
        let note = &part.notes[0];
        assert_eq!(note.diff_singer_retake, 2);
        assert_eq!(note.vibrato.variation(), 1.5);
        assert_eq!(note.vibrato.pitch_variation(), 0.25);
        assert_eq!(note.vibrato.variation_freq(), 3.0);
        assert_eq!(note.vibrato.variation_seed(), 12345);
        assert_eq!(note.phoneme_expressions[0].abbr, abbr::XSYC);
        assert_eq!(loaded.tracks[0].phonemizer.as_deref(), Some("OpenUtau.Core.DefaultPhonemizer"));
        assert!(yaml.contains(
            "vibrato: {length: 50, period: 175, depth: 25, in: 10, out: 10, shift: 0, drift: 0, vol_link: 0, variation: 1.5, pitch_variation: 0.25, variation_freq: 3, variation_seed: 12345}\n    tuning: 0\n    diff_singer_retake: 2\n"
        ));
        assert!(yaml.contains("  masked_curves: []\n  preserved_ranges:\n  - start: 0\n    end: 480\n"));
    }

    #[test]
    fn parts_without_preserved_ranges_do_not_gain_the_field() {
        let mut project = create();
        project.parts.push(UPart::Voice(UVoicePart::default()));
        let yaml = to_yaml(&mut project).unwrap();
        assert!(!yaml.contains("preserved_ranges"));
    }

    #[test]
    fn unknown_keys_round_trip() {
        let mut project = from_yaml(UTAUV_PROJECT, "test.ustx").unwrap();
        let yaml = to_yaml(&mut project).unwrap();
        let reloaded = from_yaml(&yaml, "test.ustx").unwrap();

        let get = |m: &serde_yaml::Mapping, k: &str| m.get(k).cloned();
        let value = |text: &str| serde_yaml::from_str::<serde_yaml::Value>(text).unwrap();
        for p in [&project, &reloaded] {
            assert_eq!(p.unknown_keys.len(), 1);
            assert_eq!(get(&p.unknown_keys, "future_project_key"), Some(value("kept")));
            assert_eq!(p.tracks[0].unknown_keys.len(), 1);
            assert_eq!(get(&p.tracks[0].unknown_keys, "future_track_key"), Some(value("{a: 1}")));
            let part = p.parts[0].as_voice().unwrap();
            assert_eq!(part.unknown_keys.len(), 1);
            assert_eq!(get(&part.unknown_keys, "future_part_key"), Some(value("true")));
            assert_eq!(get(&part.notes[0].unknown_keys, "future_note_key"), Some(value("[1, 2]")));
            assert_eq!(get(&part.notes[0].phoneme_overrides[0].unknown_keys, "future_override_key"), Some(value("7")));
            let wave = p.parts[1].as_wave().unwrap();
            assert_eq!(get(&wave.unknown_keys, "future_wave_key"), Some(value("x")));
        }
        assert!(yaml.contains("\nfuture_project_key: kept\n"));
        assert!(yaml.contains("  voice_color_names:\n  - \"\"\n  future_track_key:\n"));
        assert!(!yaml.contains("$unknown_keys"));
    }

    #[test]
    fn new_project_has_cross_synthesis_color() {
        let project = create();
        let xsyc = project.expressions.get(abbr::XSYC).unwrap();
        assert_eq!(xsyc.name, "cross synthesis color");
        assert!(!project.expressions.contains_key("clry"));
        assert!(project.unknown_keys.is_empty());
    }

    #[test]
    fn vibrato_variation_is_clamped_like_the_original() {
        let yaml = "name: v\nustx_version: 0.10\nvoice_parts:\n- notes:\n  - vibrato: {variation: 5, pitch_variation: -1, variation_freq: 0, variation_seed: -7}\n  - vibrato: {variation: -0.5, pitch_variation: 2.5, variation_freq: 20}\n";
        let project = from_yaml(yaml, "v.ustx").unwrap();
        let notes = &project.parts[0].as_voice().unwrap().notes;
        let v = notes[0].vibrato;
        assert_eq!((v.variation(), v.pitch_variation(), v.variation_freq(), v.variation_seed()), (2.0, 0.0, 0.1, -7));
        let v = notes[1].vibrato;
        assert_eq!((v.variation(), v.pitch_variation(), v.variation_freq(), v.variation_seed()), (0.0, 2.0, 8.0, 0));

        let mut v = UNote::default().vibrato;
        assert_eq!((v.variation(), v.pitch_variation(), v.variation_freq(), v.variation_seed()), (0.0, 0.0, 1.0, 0));
        v.set_variation_freq(0.05);
        assert_eq!(v.variation_freq(), 0.1);
    }

    #[test]
    fn created_notes_get_a_non_negative_variation_seed() {
        let project = create();
        for _ in 0..16 {
            assert!(project.create_note().vibrato.variation_seed() >= 0);
        }
    }

    #[test]
    fn auto_save_of_the_project_file_replaces_it_through_a_temp_file() {
        let dir = std::env::temp_dir().join(format!("openutau-autosave-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.ustx");
        std::fs::write(&path, "old").unwrap();
        let mut project = create();
        project.file_path = path.to_string_lossy().into_owned();

        auto_save(&path, &mut project).unwrap();

        assert!(load(&path).is_ok());
        assert!(!dir.join("song.ustx.tmp").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn legacy_tempo_fields_are_upgraded() {
        let yaml = "name: old\nustx_version: 0.5\nbpm: 90\nbeat_per_bar: 3\nbeat_unit: 4\n";

        let project = from_yaml(yaml, "old.ustx").unwrap();

        assert_eq!(project.tempos[0].bpm, 90.0);
        assert_eq!(project.time_signatures[0].beat_per_bar, 3);
    }
}
