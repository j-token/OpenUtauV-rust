//! UtauV's per-note AutoPitch (OpenUtau.Core/Editing/AutoPitchLegacyEdit.cs): pitch points
//! for each note from a small ONNX model. The session lives outside this crate behind
//! [`AutoPitchLegacyModel`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use openutau_core::ustx::{NoteId, PartId, PitchPoint, PitchPointShape, UNote, UPitch};
use openutau_core::util::simplex_noise::DotNetRandom;

use super::mini_json::{self, Json};
use super::{next_double, note_of, target_notes, BatchEdit};
use crate::commands::SetPitchPointsCommand;
use crate::DocManager;

/// The `autopitch` session.
pub trait AutoPitchLegacyModel: Send + Sync {
    /// `pitch_params` for `note_features` `[1, n, 7]` and `phoneme_indices` `[1, n]`: the values
    /// and the size of the last dimension.
    fn run(&self, note_features: &[f32], phoneme_indices: &[i64], note_count: usize) -> anyhow::Result<(Vec<f32>, usize)>;
}

/// Loads `autopitch.onnx` and the `phoneme_to_idx` table of `phoneme_vocab.yaml` from a folder.
pub type AutoPitchLegacyLoader = Arc<dyn Fn(&Path) -> anyhow::Result<(Arc<dyn AutoPitchLegacyModel>, HashMap<String, i64>)> + Send + Sync>;

static LEGACY_LOADER: Mutex<Option<AutoPitchLegacyLoader>> = Mutex::new(None);

pub fn register_auto_pitch_legacy_loader(loader: AutoPitchLegacyLoader) {
    *LEGACY_LOADER.lock().unwrap() = Some(loader);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutoPitchLegacySettings {
    pub noise_scale: f32,
    pub use_21_points: bool,
}

impl Default for AutoPitchLegacySettings {
    fn default() -> Self {
        AutoPitchLegacySettings { noise_scale: 0.1, use_21_points: false }
    }
}

fn find_case_insensitive<'a>(json: &'a Json, key: &str) -> Option<&'a Json> {
    match json {
        Json::Object(entries) => entries.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
        _ => None,
    }
}

impl AutoPitchLegacySettings {
    fn from_json(text: &str) -> Result<Self, String> {
        let json = mini_json::parse(text)?;
        let mut settings = AutoPitchLegacySettings::default();
        if json == Json::Null {
            return Ok(settings);
        }
        if let Some(v) = find_case_insensitive(&json, "noiseScale") {
            settings.noise_scale = v.as_f64().ok_or("noiseScale is not a number")? as f32;
        }
        if let Some(v) = find_case_insensitive(&json, "use21point") {
            settings.use_21_points = v.as_bool().ok_or("use21point is not a boolean")?;
        }
        Ok(settings)
    }

    /// `LoadConfig`: reads `config.json`, writing the defaults when it is missing.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("config.json");
        let result = (|| -> Result<Self, String> {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            if !path.is_file() {
                std::fs::write(&path, "{\n  \"noiseScale\": 0.1,\n  \"use21point\": false\n}").map_err(|e| e.to_string())?;
                return Ok(Self::default());
            }
            Self::from_json(&std::fs::read_to_string(&path).map_err(|e| e.to_string())?)
        })();
        let settings = result.unwrap_or_else(|e| {
            log::error!("Error loading/creating AutoPitch config: {e}");
            Self::default()
        });
        log::info!("AutoPitch Config Loaded: noiseScale={}, use21point={}", settings.noise_scale, settings.use_21_points);
        settings
    }
}

pub fn auto_pitch_legacy_dir() -> PathBuf {
    openutau_core::util::path_manager::PathManager::inst().dependency_path().join("autopitch")
}

/// `ExtractFeatures`: duration and neighbour intervals with multiplicative noise, rest and
/// neighbour flags, and the vocabulary index of each lyric.
pub(crate) fn extract_features(notes: &[&UNote], noise: f32, vocab: &HashMap<String, i64>, random: &mut DotNetRandom) -> (Vec<f32>, Vec<i64>) {
    let n = notes.len();
    let mut features = vec![0f32; n * 7];
    let mut indices = vec![0i64; n];
    let jitter = |random: &mut DotNetRandom| 1.0 + (next_double(random) * 2.0 - 1.0) as f32 * noise;
    for (i, note) in notes.iter().enumerate() {
        let base = i * 7;
        features[base] = note.duration as f32 / 480.0 * jitter(random);
        if i > 0 {
            let prev = notes[i - 1];
            features[base + 1] = (note.tone - prev.tone) as f32 / 127.0 * jitter(random);
            features[base + 5] = 1.0;
            features[base + 3] = if note.position - (prev.position + prev.duration) > 0 { 1.0 } else { 0.0 };
        }
        if let Some(next) = notes.get(i + 1) {
            features[base + 2] = (next.tone - note.tone) as f32 / 127.0 * jitter(random);
            features[base + 6] = 1.0;
        }
        indices[i] = vocab.get(&note.lyric).or_else(|| vocab.get("<UNK>")).copied().unwrap_or(0);
    }
    (features, indices)
}

fn shape_from_index(index: i32) -> PitchPointShape {
    match index {
        1 => PitchPointShape::I,
        2 => PitchPointShape::O,
        3 => PitchPointShape::L,
        _ => PitchPointShape::Io,
    }
}

/// `ApplyPitchBends` for one note: the non-zero points, then a return to 0 15 ms later.
pub(crate) fn pitch_from_params(params: &[f32], use_21_points: bool) -> Option<UPitch> {
    let num_points = if use_21_points { 7 } else { 5 };
    if params.len() < num_points * 3 {
        return None;
    }
    let mut data = Vec::new();
    let mut last_x = 0f32;
    for point in params[..num_points * 3].chunks(3) {
        let (x, y, shape) = (point[0] * 100.0, point[1] * 100.0, point[2]);
        const EPSILON: f32 = 1e-5;
        if x.abs() < EPSILON && y.abs() < EPSILON && shape.abs() < EPSILON {
            continue;
        }
        let index = ((shape * 5.0) as f64).round_ties_even().clamp(0.0, 5.0) as i32;
        data.push(PitchPoint::new(x, y, shape_from_index(index)));
        last_x = x;
    }
    if !data.is_empty() {
        data.push(PitchPoint::new(last_x + 15.0, 0.0, PitchPointShape::Io));
    }
    Some(UPitch { data, snap_first: true })
}

/// UtauV's "AutoPitch (legacy)" (Ctrl+T). The model loads on the first run from
/// `Dependencies/autopitch` through the registered loader.
pub struct AutoPitchEditLegacy {
    dir: PathBuf,
    settings: Mutex<AutoPitchLegacySettings>,
    model: Mutex<Option<(Arc<dyn AutoPitchLegacyModel>, HashMap<String, i64>)>>,
    /// The seed of the feature noise; the original's `Random` is unseeded.
    pub seed: i32,
}

impl AutoPitchEditLegacy {
    pub fn new() -> Self {
        Self::with_dir(auto_pitch_legacy_dir())
    }

    pub fn with_dir(dir: PathBuf) -> Self {
        let settings = AutoPitchLegacySettings::load(&dir);
        AutoPitchEditLegacy {
            dir,
            settings: Mutex::new(settings),
            model: Mutex::new(None),
            seed: openutau_core::ustx::project::random_non_negative_i32(),
        }
    }

    /// An edit over an already loaded model, for tests and callers that manage the session.
    pub fn with_model(model: Arc<dyn AutoPitchLegacyModel>, vocab: HashMap<String, i64>, settings: AutoPitchLegacySettings, seed: i32) -> Self {
        AutoPitchEditLegacy { dir: PathBuf::new(), settings: Mutex::new(settings), model: Mutex::new(Some((model, vocab))), seed }
    }

    fn initialize(&self) -> Option<(Arc<dyn AutoPitchLegacyModel>, HashMap<String, i64>)> {
        let mut model = self.model.lock().unwrap();
        if model.is_none() {
            let model_path = self.dir.join("autopitch.onnx");
            let vocab_path = self.dir.join("phoneme_vocab.yaml");
            if !model_path.is_file() {
                log::error!(
                    "AutoPitch model not found. Please ensure 'autopitch.onnx' exists in:\n{}\nCheck the 'use21point' setting in '{}' matches your model version.",
                    self.dir.display(),
                    self.dir.join("config.json").display()
                );
                return None;
            }
            if !vocab_path.is_file() {
                log::error!("AutoPitch vocabulary not found. Please ensure 'phoneme_vocab.yaml' exists in:\n{}", self.dir.display());
                return None;
            }
            let loader = LEGACY_LOADER.lock().unwrap().clone();
            match loader.map(|l| l(&self.dir)) {
                Some(Ok(loaded)) => *model = Some(loaded),
                Some(Err(e)) => log::error!("Failed to initialize AutoPitch: {e:#}"),
                None => log::error!("Failed to initialize AutoPitch: no runtime is registered."),
            }
        }
        model.clone()
    }
}

impl Default for AutoPitchEditLegacy {
    fn default() -> Self {
        Self::new()
    }
}

impl BatchEdit for AutoPitchEditLegacy {
    fn name(&self) -> &str {
        "AutoPitch (legacy)"
    }

    fn run(&self, doc: &mut DocManager, part_id: PartId, selected_notes: &[NoteId]) {
        let Some((model, vocab)) = self.initialize() else {
            return;
        };
        let ids = target_notes(doc, part_id, selected_notes);
        let notes: Vec<&UNote> = ids.iter().filter_map(|&id| note_of(doc, part_id, id)).collect();
        if notes.is_empty() {
            return;
        }
        let mut settings = *self.settings.lock().unwrap();
        let mut random = DotNetRandom::new(self.seed);
        let (features, indices) = extract_features(&notes, settings.noise_scale, &vocab, &mut random);
        let (params, per_note) = match model.run(&features, &indices, notes.len()) {
            Ok(output) => output,
            Err(e) => {
                log::error!("Error during AutoPitch inference or application: {e:#}");
                return;
            }
        };
        let expected = if settings.use_21_points { 21 } else { 15 };
        if per_note != expected {
            log::error!(
                "AutoPitch configuration mismatch: Config expects {expected} parameters per note (use21point={}), but the ONNX model output {per_note}. Using model output size.",
                settings.use_21_points
            );
            settings.use_21_points = per_note == 21;
            *self.settings.lock().unwrap() = settings;
        }
        let stride = if settings.use_21_points { 21 } else { 15 };
        let pitches: Vec<(NoteId, Option<UPitch>)> = notes
            .iter()
            .enumerate()
            .map(|(i, note)| (note.id, params.get(i * stride..).and_then(|p| pitch_from_params(&p[..p.len().min(stride)], settings.use_21_points))))
            .collect();
        doc.start_undo_group(None, true);
        for (id, pitch) in pitches {
            match pitch {
                Some(pitch) => {
                    let command = SetPitchPointsCommand::new(doc.project(), part_id, vec![id], pitch);
                    doc.execute(Box::new(command));
                }
                None => log::error!("Warning: Insufficient pitch parameters for note {id}. Skipping pitch bend for this note."),
            }
        }
        doc.end_undo_group();
    }
}

#[cfg(test)]
mod tests {
    use openutau_core::format::ustx;
    use openutau_core::ustx::{UPart, UVoicePart};

    use super::*;

    #[test]
    fn settings_read_case_insensitively_and_default_on_missing_fields() {
        let settings = AutoPitchLegacySettings::from_json(r#"{"NoiseScale": 0.3, "USE21POINT": true}"#).unwrap();
        assert_eq!(settings, AutoPitchLegacySettings { noise_scale: 0.3, use_21_points: true });
        assert_eq!(AutoPitchLegacySettings::from_json("{}").unwrap(), AutoPitchLegacySettings::default());
        assert!(AutoPitchLegacySettings::from_json(r#"{"noiseScale": "x"}"#).is_err());
    }

    #[test]
    fn a_missing_config_is_written_with_the_defaults() {
        let dir = std::env::temp_dir().join(format!("utauv-autopitch-legacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(AutoPitchLegacySettings::load(&dir), AutoPitchLegacySettings::default());
        let written = std::fs::read_to_string(dir.join("config.json")).unwrap();
        assert_eq!(AutoPitchLegacySettings::from_json(&written).unwrap(), AutoPitchLegacySettings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn features_without_noise_follow_the_note_layout() {
        let a = UNote { position: 0, duration: 480, tone: 60, lyric: "a".into(), ..UNote::default() };
        let b = UNote { position: 960, duration: 240, tone: 67, lyric: "zz".into(), ..UNote::default() };
        let vocab = HashMap::from([("a".to_string(), 3), ("<UNK>".to_string(), 1)]);
        let (features, indices) = extract_features(&[&a, &b], 0.0, &vocab, &mut DotNetRandom::new(1));
        assert_eq!(features[..7], [1.0, 0.0, 7.0 / 127.0, 0.0, 0.0, 0.0, 1.0]);
        assert_eq!(features[7..], [0.5, 7.0 / 127.0, 0.0, 1.0, 0.0, 1.0, 0.0]);
        assert_eq!(indices, [3, 1]);
    }

    #[test]
    fn params_become_points_with_a_closing_point() {
        let mut params = vec![0f32; 15];
        params[..3].copy_from_slice(&[-0.2, -0.5, 0.0]);
        params[3..6].copy_from_slice(&[0.1, 0.0, 0.6]);
        let pitch = pitch_from_params(&params, false).unwrap();
        let points: Vec<(f32, f32, PitchPointShape)> = pitch.data.iter().map(|p| (p.x, p.y, p.shape)).collect();
        assert_eq!(points, [(-20.0, -50.0, PitchPointShape::Io), (10.0, 0.0, PitchPointShape::L), (25.0, 0.0, PitchPointShape::Io)]);
        assert!(pitch_from_params(&params[..14], false).is_none());
        assert!(pitch_from_params(&vec![0.0; 15], false).unwrap().data.is_empty());
    }

    struct Fixed;

    impl AutoPitchLegacyModel for Fixed {
        fn run(&self, _features: &[f32], _indices: &[i64], note_count: usize) -> anyhow::Result<(Vec<f32>, usize)> {
            let mut one = vec![0f32; 21];
            one[..3].copy_from_slice(&[0.25, 0.2, 0.2]);
            Ok((one.repeat(note_count), 21))
        }
    }

    #[test]
    fn a_run_sets_every_note_in_one_undo_group_and_follows_the_model_size() {
        let mut project = ustx::create();
        let mut part = UVoicePart { track_no: 0, duration: 1920, ..Default::default() };
        part.insert_note(UNote { position: 0, duration: 480, tone: 60, ..UNote::default() });
        part.insert_note(UNote { position: 480, duration: 480, tone: 62, ..UNote::default() });
        let part_id = part.id;
        project.parts.push(UPart::Voice(part));
        let mut doc = DocManager::new();
        doc.load_project(project);
        let before: Vec<UPitch> = doc.project().part(part_id).unwrap().as_voice().unwrap().notes.iter().map(|n| n.pitch.clone()).collect();

        let edit = AutoPitchEditLegacy::with_model(Arc::new(Fixed), HashMap::new(), AutoPitchLegacySettings::default(), 5);
        edit.run(&mut doc, part_id, &[]);
        let notes = &doc.project().part(part_id).unwrap().as_voice().unwrap().notes;
        for note in notes {
            let xs: Vec<f32> = note.pitch.data.iter().map(|p| p.x).collect();
            assert_eq!(xs, [25.0, 40.0]);
            assert_eq!(note.pitch.data[0].shape, PitchPointShape::I);
        }
        assert!(edit.settings.lock().unwrap().use_21_points);

        doc.undo();
        let after: Vec<UPitch> = doc.project().part(part_id).unwrap().as_voice().unwrap().notes.iter().map(|n| n.pitch.clone()).collect();
        assert_eq!(after, before);
    }
}
