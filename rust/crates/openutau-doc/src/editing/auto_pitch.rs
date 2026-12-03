//! UtauV's neural AutoPitch (OpenUtau.Core/Editing/AutoPitchEdit.cs): note features in, a PITD
//! curve out. The ONNX session lives outside this crate behind [`AutoPitchModel`]; the app
//! registers a loader with [`register_auto_pitch_model_loader`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use openutau_core::ustx::{abbr, NoteId, PartId, UProject};
use openutau_core::util::simplex_noise::DotNetRandom;

use super::auto_pitch_lyric::{
    build_edge_ids, classify_note_edge, classify_note_edge_class, classify_phoneme, conditioning_rest_id, normalize_phoneme,
    CLASS_COUNT, EDGE_CLASS_COUNT, EDGE_REST,
};
use super::mini_json::{self, Json};
use super::{next_double, part_of, BatchEdit};
use crate::commands::MergedSetCurveCommand;
use crate::{DocManager, Notification};

const DEFAULT_MODEL_NAME: &str = "autopitch.onnx";
const DEFAULT_CONFIG_NAME: &str = "autopitch.onnx.config.json";
const DEFAULT_VOCAB_NAME: &str = "autopitch.onnx.vocab.json";
/// Chunks shorter than this are padded with rest frames.
const MODEL_MIN_LEN: usize = 2048;

#[derive(Clone, Debug, PartialEq)]
pub struct AutoPitchDataConfig {
    pub dt: i32,
    pub window_steps: i32,
    pub window_stride: i32,
    pub note_len_norm: f32,
    pub note_len_clip: f32,
    pub note_len_scale: f32,
    pub pitch_center: f32,
    pub pitch_scale: f32,
    pub interval_clip: i32,
    pub interval_scale: f32,
    pub pitd_clamp: f32,
    pub post_note_tail_ticks: i32,
    pub post_note_tail_max_gap_ticks: i32,
    pub bpm_default: f32,
    pub bpm_scale: f32,
    pub ticks_per_beat: i32,
    pub note_dur_sec_clip: f32,
    pub note_dur_sec_scale: f32,
}

impl Default for AutoPitchDataConfig {
    fn default() -> Self {
        AutoPitchDataConfig {
            dt: 2,
            window_steps: 4096,
            window_stride: 512,
            note_len_norm: 480.0,
            note_len_clip: 4.0,
            note_len_scale: 4.0,
            pitch_center: 60.0,
            pitch_scale: 24.0,
            interval_clip: 24,
            interval_scale: 24.0,
            pitd_clamp: 1200.0,
            post_note_tail_ticks: 24,
            post_note_tail_max_gap_ticks: 96,
            bpm_default: 120.0,
            bpm_scale: 120.0,
            ticks_per_beat: 480,
            note_dur_sec_clip: 2.0,
            note_dur_sec_scale: 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AutoPitchModelConfig {
    pub in_channels: i32,
    pub channels: i32,
    pub num_blocks: i32,
    pub kernel_size: i32,
    pub dropout: f32,
    pub use_lyric: bool,
    pub lyric_conditioning: Option<String>,
    pub lyric_embed_dim: i32,
    pub style_conditioning: bool,
}

impl Default for AutoPitchModelConfig {
    fn default() -> Self {
        AutoPitchModelConfig {
            in_channels: 10,
            channels: 64,
            num_blocks: 8,
            kernel_size: 7,
            dropout: 0.1,
            use_lyric: false,
            lyric_conditioning: Some("vocab".into()),
            lyric_embed_dim: 16,
            style_conditioning: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AutoPitchInferConfig {
    pub smooth_window: i32,
    pub rdp_epsilon: f32,
    pub chunk_size: i32,
    pub chunk_overlap: i32,
    pub pad_ticks: i32,
    pub clamp_output: f32,
}

impl Default for AutoPitchInferConfig {
    fn default() -> Self {
        AutoPitchInferConfig { smooth_window: 2, rdp_epsilon: 12.0, chunk_size: 2048, chunk_overlap: 128, pad_ticks: 10, clamp_output: 1200.0 }
    }
}

/// The model's sidecar config (`autopitch.onnx.config.json`); `model` is `None` for a JSON `null`.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoPitchConfig {
    pub data: AutoPitchDataConfig,
    pub model: Option<AutoPitchModelConfig>,
    pub infer: AutoPitchInferConfig,
    pub always_random_seed: bool,
    pub stochastic_dropout: bool,
    pub dropout_p: Option<f32>,
    pub feat_noise_std: Option<f32>,
    pub feat_noise_std_tiny: Option<f32>,
    pub use_lyric: bool,
    pub lyric_conditioning: Option<String>,
    pub selection_pad_left: i32,
    pub selection_pad_right: i32,
    pub style: Option<String>,
    pub style_strength: f32,
    pub phoneme_class_names: Option<Vec<String>>,
}

impl Default for AutoPitchConfig {
    fn default() -> Self {
        AutoPitchConfig {
            data: AutoPitchDataConfig::default(),
            model: Some(AutoPitchModelConfig::default()),
            infer: AutoPitchInferConfig::default(),
            always_random_seed: true,
            stochastic_dropout: false,
            dropout_p: None,
            feat_noise_std: None,
            feat_noise_std_tiny: None,
            use_lyric: false,
            lyric_conditioning: Some("vocab".into()),
            selection_pad_left: 100,
            selection_pad_right: 50,
            style: Some("base".into()),
            style_strength: 1.0,
            phoneme_class_names: Some(Vec::new()),
        }
    }
}

/// Reads the JSON fields present over the defaults, as `System.Text.Json` does: names are
/// case-sensitive and a value of the wrong type fails the whole document.
struct Fields<'a>(&'a Json);

impl Fields<'_> {
    fn int(&self, key: &str, target: &mut i32) -> Result<(), String> {
        if let Some(value) = self.0.get(key) {
            let n = value.as_f64().filter(|n| n.fract() == 0.0 && *n >= i32::MIN as f64 && *n <= i32::MAX as f64);
            *target = n.ok_or_else(|| format!("\"{key}\" is not an integer"))? as i32;
        }
        Ok(())
    }
    fn float(&self, key: &str, target: &mut f32) -> Result<(), String> {
        if let Some(value) = self.0.get(key) {
            *target = value.as_f64().ok_or_else(|| format!("\"{key}\" is not a number"))? as f32;
        }
        Ok(())
    }
    fn opt_float(&self, key: &str, target: &mut Option<f32>) -> Result<(), String> {
        match self.0.get(key) {
            Some(Json::Null) => *target = None,
            Some(value) => *target = Some(value.as_f64().ok_or_else(|| format!("\"{key}\" is not a number"))? as f32),
            None => {}
        }
        Ok(())
    }
    fn boolean(&self, key: &str, target: &mut bool) -> Result<(), String> {
        if let Some(value) = self.0.get(key) {
            *target = value.as_bool().ok_or_else(|| format!("\"{key}\" is not a boolean"))?;
        }
        Ok(())
    }
    fn string(&self, key: &str, target: &mut Option<String>) -> Result<(), String> {
        match self.0.get(key) {
            Some(Json::Null) => *target = None,
            Some(value) => *target = Some(value.as_str().ok_or_else(|| format!("\"{key}\" is not a string"))?.to_string()),
            None => {}
        }
        Ok(())
    }
    fn object(&self, key: &str) -> Result<Option<Option<Fields<'_>>>, String> {
        match self.0.get(key) {
            None => Ok(None),
            Some(Json::Null) => Ok(Some(None)),
            Some(value @ Json::Object(_)) => Ok(Some(Some(Fields(value)))),
            Some(_) => Err(format!("\"{key}\" is not an object")),
        }
    }
}

impl AutoPitchConfig {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let json = mini_json::parse(text)?;
        if json == Json::Null {
            return Err("The config is null.".into());
        }
        if !matches!(json, Json::Object(_)) {
            return Err("The config is not an object.".into());
        }
        let root = Fields(&json);
        let mut cfg = AutoPitchConfig::default();
        match root.object("data")? {
            Some(Some(f)) => {
                let d = &mut cfg.data;
                f.int("dt", &mut d.dt)?;
                f.int("window_steps", &mut d.window_steps)?;
                f.int("window_stride", &mut d.window_stride)?;
                f.float("note_len_norm", &mut d.note_len_norm)?;
                f.float("note_len_clip", &mut d.note_len_clip)?;
                f.float("note_len_scale", &mut d.note_len_scale)?;
                f.float("pitch_center", &mut d.pitch_center)?;
                f.float("pitch_scale", &mut d.pitch_scale)?;
                f.int("interval_clip", &mut d.interval_clip)?;
                f.float("interval_scale", &mut d.interval_scale)?;
                f.float("pitd_clamp", &mut d.pitd_clamp)?;
                f.int("post_note_tail_ticks", &mut d.post_note_tail_ticks)?;
                f.int("post_note_tail_max_gap_ticks", &mut d.post_note_tail_max_gap_ticks)?;
                f.float("bpm_default", &mut d.bpm_default)?;
                f.float("bpm_scale", &mut d.bpm_scale)?;
                f.int("ticks_per_beat", &mut d.ticks_per_beat)?;
                f.float("note_dur_sec_clip", &mut d.note_dur_sec_clip)?;
                f.float("note_dur_sec_scale", &mut d.note_dur_sec_scale)?;
            }
            Some(None) => return Err("\"data\" is null.".into()),
            None => {}
        }
        match root.object("model")? {
            Some(Some(f)) => {
                let mut m = AutoPitchModelConfig::default();
                f.int("in_channels", &mut m.in_channels)?;
                f.int("channels", &mut m.channels)?;
                f.int("num_blocks", &mut m.num_blocks)?;
                f.int("kernel_size", &mut m.kernel_size)?;
                f.float("dropout", &mut m.dropout)?;
                f.boolean("use_lyric", &mut m.use_lyric)?;
                f.string("lyric_conditioning", &mut m.lyric_conditioning)?;
                f.int("lyric_embed_dim", &mut m.lyric_embed_dim)?;
                f.boolean("style_conditioning", &mut m.style_conditioning)?;
                cfg.model = Some(m);
            }
            Some(None) => cfg.model = None,
            None => {}
        }
        match root.object("infer")? {
            Some(Some(f)) => {
                let i = &mut cfg.infer;
                f.int("smooth_window", &mut i.smooth_window)?;
                f.float("rdp_epsilon", &mut i.rdp_epsilon)?;
                f.int("chunk_size", &mut i.chunk_size)?;
                f.int("chunk_overlap", &mut i.chunk_overlap)?;
                f.int("pad_ticks", &mut i.pad_ticks)?;
                f.float("clamp_output", &mut i.clamp_output)?;
            }
            Some(None) => return Err("\"infer\" is null.".into()),
            None => {}
        }
        root.boolean("always_random_seed", &mut cfg.always_random_seed)?;
        root.boolean("stochastic_dropout", &mut cfg.stochastic_dropout)?;
        root.opt_float("dropout_p", &mut cfg.dropout_p)?;
        root.opt_float("feat_noise_std", &mut cfg.feat_noise_std)?;
        root.opt_float("feat_noise_std_tiny", &mut cfg.feat_noise_std_tiny)?;
        root.boolean("use_lyric", &mut cfg.use_lyric)?;
        root.string("lyric_conditioning", &mut cfg.lyric_conditioning)?;
        root.int("selection_pad_left", &mut cfg.selection_pad_left)?;
        root.int("selection_pad_right", &mut cfg.selection_pad_right)?;
        root.string("style", &mut cfg.style)?;
        root.float("style_strength", &mut cfg.style_strength)?;
        match root.0.get("phoneme_class_names") {
            Some(Json::Null) => cfg.phoneme_class_names = None,
            Some(Json::Array(items)) => {
                let names: Option<Vec<String>> = items.iter().map(|i| i.as_str().map(String::from)).collect();
                cfg.phoneme_class_names = Some(names.ok_or("\"phoneme_class_names\" holds a non-string")?);
            }
            Some(_) => return Err("\"phoneme_class_names\" is not an array".into()),
            None => {}
        }
        Ok(cfg)
    }

    fn in_channels(&self) -> usize {
        self.model.as_ref().map_or(10, |m| m.in_channels.max(0) as usize)
    }

    /// `ResolveLyricConditioning`.
    pub fn lyric_conditioning(&self) -> String {
        let mode = self.lyric_conditioning.clone().or_else(|| self.model.as_ref().and_then(|m| m.lyric_conditioning.clone())).unwrap_or_default();
        if matches!(mode.as_str(), "vocab" | "class" | "edge" | "edge_class" | "class_edge" | "none") {
            return mode;
        }
        let use_lyric = self.use_lyric || self.model.as_ref().is_some_and(|m| m.use_lyric);
        if use_lyric { "vocab" } else { "none" }.into()
    }

    /// `GetConditioningClassCount`.
    fn conditioning_class_count(&self, lyric_conditioning: &str) -> i32 {
        if let Some(names) = self.phoneme_class_names.as_ref().filter(|n| !n.is_empty()) {
            return names.len() as i32;
        }
        match lyric_conditioning {
            "class" => CLASS_COUNT,
            "edge" => 7,
            "edge_class" => CLASS_COUNT * CLASS_COUNT,
            "class_edge" => CLASS_COUNT * EDGE_CLASS_COUNT,
            _ => 0,
        }
    }
}

/// A lyric vocabulary file: token -> id.
pub fn parse_auto_pitch_vocab(text: &str) -> Result<HashMap<String, i64>, String> {
    match mini_json::parse(text)? {
        Json::Object(entries) => entries
            .into_iter()
            .map(|(k, v)| {
                let id = v.as_f64().filter(|n| n.fract() == 0.0).ok_or_else(|| format!("\"{k}\" is not an integer"))?;
                Ok((k, id as i64))
            })
            .collect(),
        _ => Err("The vocabulary is not an object.".into()),
    }
}

/// One chunk of model input; `features` is `[1, channels, length]`, the rest `[1, length]`.
pub struct AutoPitchInputs {
    pub features: Vec<f32>,
    pub channels: usize,
    pub length: usize,
    /// The input name (`phoneme_class_ids` or `lyric_ids`) and its ids.
    pub lyric: Option<(String, Vec<i64>)>,
    pub note_idx: Option<Vec<i64>>,
    /// `style_id`, shape `[1]`.
    pub style_id: Option<f32>,
}

/// The AutoPitch ONNX session: a CPU session over `autopitch.onnx`.
pub trait AutoPitchModel: Send + Sync {
    fn input_names(&self) -> Vec<String>;
    /// A custom metadata entry of the model.
    fn metadata(&self, key: &str) -> Option<String>;
    /// The `pitd_base_residual` output, `[1, 2, length]` row-major.
    fn run(&self, inputs: &AutoPitchInputs) -> anyhow::Result<Vec<f32>>;
}

pub type AutoPitchModelLoader = Arc<dyn Fn(&Path) -> anyhow::Result<Arc<dyn AutoPitchModel>> + Send + Sync>;

static MODEL_LOADER: Mutex<Option<AutoPitchModelLoader>> = Mutex::new(None);
static CACHED_ASSETS: Mutex<Option<AutoPitchAssets>> = Mutex::new(None);

/// Installs how `autopitch.onnx` becomes a session; the app passes the `openutau-ml` loader.
pub fn register_auto_pitch_model_loader(loader: AutoPitchModelLoader) {
    *MODEL_LOADER.lock().unwrap() = Some(loader);
}

/// `AutoPitchEdit.ClearCache`: drops the loaded session.
pub fn clear_auto_pitch_cache() {
    CACHED_ASSETS.lock().unwrap().take();
}

#[derive(Clone)]
pub struct AutoPitchAssets {
    pub model: Arc<dyn AutoPitchModel>,
    pub config: AutoPitchConfig,
    pub vocab: HashMap<String, i64>,
    pub config_path: PathBuf,
    pub vocab_path: PathBuf,
}

pub fn auto_pitch_base_path() -> PathBuf {
    openutau_core::util::path_manager::PathManager::inst().dependency_path().join("autopitchcurve")
}

/// A load failure: the title and message of the original's error dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoPitchLoadError {
    pub title: String,
    pub message: String,
}

/// `LoadAssets` from `base_path`: the session, then the sidecar config and vocabulary, each
/// falling back to the model's metadata.
pub fn load_auto_pitch_assets(base_path: &Path) -> Result<AutoPitchAssets, AutoPitchLoadError> {
    let model_path = base_path.join(DEFAULT_MODEL_NAME);
    let config_path = base_path.join(DEFAULT_CONFIG_NAME);
    let vocab_path = base_path.join(DEFAULT_VOCAB_NAME);
    if !model_path.is_file() {
        return Err(AutoPitchLoadError {
            title: "AutoPitch model not found".into(),
            message: format!(
                "AutoPitch model not found at {}. Install model files via the Package Manager or place them manually.",
                model_path.display()
            ),
        });
    }
    let failed = |e: String| AutoPitchLoadError { title: "AutoPitch model failed to load".into(), message: format!("Failed to load AutoPitch ONNX model. {e}") };
    let loader = MODEL_LOADER.lock().unwrap().clone().ok_or_else(|| failed("No AutoPitch runtime is registered.".into()))?;
    let model = loader(&model_path).map_err(|e| {
        log::error!("Failed to load AutoPitch ONNX session: {e:#}");
        failed(format!("{e:#}"))
    })?;

    let config_text = if config_path.is_file() {
        std::fs::read_to_string(&config_path).map_err(|e| e.to_string())
    } else {
        model.metadata("autopitch_config_json").ok_or_else(String::new)
    };
    let config = match config_text.and_then(|text| AutoPitchConfig::from_json(&text)) {
        Ok(config) => config,
        Err(e) => {
            if !e.is_empty() {
                log::warn!("Failed to parse AutoPitch config. Using defaults. {e}");
            }
            AutoPitchConfig::default()
        }
    };
    let vocab_text = if vocab_path.is_file() {
        std::fs::read_to_string(&vocab_path).map_err(|e| e.to_string())
    } else {
        model.metadata("lyric_vocab_json").ok_or_else(String::new)
    };
    let vocab = vocab_text.and_then(|text| parse_auto_pitch_vocab(&text)).unwrap_or_else(|e| {
        if !e.is_empty() {
            log::warn!("Failed to parse AutoPitch vocab. {e}");
        }
        HashMap::new()
    });
    log::info!(
        "[AutoPitch] loaded config: dt={} chunk_size={} chunk_overlap={} rdp_eps={} smooth={} pitd_clamp={} in_channels={} vocab size={}",
        config.data.dt,
        config.infer.chunk_size,
        config.infer.chunk_overlap,
        config.infer.rdp_epsilon,
        config.infer.smooth_window,
        config.data.pitd_clamp,
        config.model.as_ref().map_or(-1, |m| m.in_channels),
        vocab.len()
    );
    Ok(AutoPitchAssets { model, config, vocab, config_path, vocab_path })
}

/// `RefreshConfigAndVocab`: re-reads the sidecar files, keeping what fails to parse.
fn refresh_config_and_vocab(assets: &mut AutoPitchAssets) {
    if let Ok(text) = std::fs::read_to_string(&assets.config_path) {
        match AutoPitchConfig::from_json(&text) {
            Ok(config) => assets.config = config,
            Err(e) => log::warn!("Failed to reload AutoPitch config. {e}"),
        }
    }
    if let Ok(text) = std::fs::read_to_string(&assets.vocab_path) {
        match parse_auto_pitch_vocab(&text) {
            Ok(vocab) => assets.vocab = vocab,
            Err(e) => log::warn!("Failed to reload AutoPitch vocab. {e}"),
        }
    }
}

/// The cached assets, loaded on first use from the dependency folder, with the sidecar files re-read.
pub fn auto_pitch_assets() -> Result<AutoPitchAssets, AutoPitchLoadError> {
    let mut cache = CACHED_ASSETS.lock().unwrap();
    if cache.is_none() {
        *cache = Some(load_auto_pitch_assets(&auto_pitch_base_path())?);
    }
    let assets = cache.as_mut().unwrap();
    refresh_config_and_vocab(assets);
    Ok(assets.clone())
}

#[derive(Clone, Debug)]
struct NoteInput {
    position: i32,
    duration: i32,
    tone: i32,
    lyric: String,
}

/// A snapshot of the part for the background inference (`RunAsync` up to the model run).
#[derive(Clone, Debug)]
pub struct AutoPitchJob {
    pub part_id: PartId,
    notes: Vec<NoteInput>,
    range: Option<(i32, i32)>,
    bpm: f64,
}

/// The simplified prediction, merged into the part's current PITD curve by [`AutoPitchCurve::apply`].
#[derive(Clone, Debug, PartialEq)]
pub struct AutoPitchCurve {
    pub part_id: PartId,
    pub xs: Vec<i32>,
    pub ys: Vec<f32>,
    pub merge_range: Option<(i32, i32)>,
    pub clamp: f32,
}

impl AutoPitchJob {
    /// The part's notes by position and the selection's tick range; `None` for an empty part.
    pub fn prepare(project: &UProject, part_id: PartId, selected_notes: &[NoteId]) -> Option<AutoPitchJob> {
        let part = project.part(part_id)?.as_voice()?;
        let mut notes: Vec<NoteInput> = part
            .notes
            .iter()
            .map(|n| NoteInput { position: n.position, duration: n.duration, tone: n.tone, lyric: n.lyric.clone() })
            .collect();
        notes.sort_by_key(|n| n.position);
        if notes.is_empty() {
            return None;
        }
        let selected: Vec<_> = part.notes.iter().filter(|n| selected_notes.contains(&n.id)).collect();
        let range = (!selected.is_empty()).then(|| {
            (selected.iter().map(|n| n.position).min().unwrap(), selected.iter().map(|n| n.position + n.duration).max().unwrap())
        });
        let bpm = project.tempos.first().map_or(120.0, |t| t.bpm);
        Some(AutoPitchJob { part_id, notes, range, bpm: if bpm <= 0.0 { 120.0 } else { bpm } })
    }

    /// Features, inference and curve simplification. `progress` gets `(step, 3)`; `None` when
    /// cancelled or nothing is voiced.
    pub fn compute(
        &self,
        model: &dyn AutoPitchModel,
        config: &AutoPitchConfig,
        vocab: &HashMap<String, i64>,
        progress: &mut dyn FnMut(usize, usize),
        cancelled: &dyn Fn() -> bool,
    ) -> anyhow::Result<Option<AutoPitchCurve>> {
        let cfg = config;
        let mut lyric_conditioning = cfg.lyric_conditioning();
        if lyric_conditioning == "vocab" && vocab.is_empty() {
            lyric_conditioning = "none".into();
        }
        let channels = cfg.in_channels();
        let (mut pad_left, mut pad_right) = (cfg.infer.pad_ticks, cfg.infer.pad_ticks);
        if self.range.is_some() {
            pad_left = pad_left.max(cfg.selection_pad_left);
            pad_right = pad_right.max(cfg.selection_pad_right);
        }

        progress(0, 3);
        let (grid_start, ticks) = build_tick_grid(&self.notes, cfg.data.dt, pad_left, pad_right, self.range);
        if ticks.is_empty() || cancelled() {
            return Ok(None);
        }
        let class_count = cfg.conditioning_class_count(&lyric_conditioning);
        let mut features =
            build_features(&self.notes, grid_start, &ticks, &cfg.data, channels, &lyric_conditioning, vocab, class_count, self.bpm as f32);
        if features.mask.iter().all(|&m| m <= 0.5) || cancelled() {
            return Ok(None);
        }
        apply_inference_noise(&mut features.features, cfg);
        progress(1, 3);

        let style_conditioning = cfg.model.as_ref().is_some_and(|m| m.style_conditioning);
        let manual_style = cfg.style.as_deref().is_some_and(|s| s.eq_ignore_ascii_case("manual"));
        let style_id = if manual_style { 1.0 } else { 0.0 };
        let residual_strength = if style_conditioning && manual_style { cfg.style_strength } else { 0.0 };
        let t_len = ticks.len();
        let pred_norm = predict_full(
            model,
            &features.features,
            features.lyric_ids.as_deref(),
            channels,
            t_len,
            cfg.infer.chunk_size,
            cfg.infer.chunk_overlap,
            &lyric_conditioning,
            style_conditioning.then_some(style_id),
        )?;
        if pred_norm.is_empty() || cancelled() {
            return Ok(None);
        }
        progress(2, 3);

        let pred_total: Vec<f32> = (0..t_len).map(|t| pred_norm[t] + pred_norm[t_len + t] * residual_strength).collect();
        let pred_total = moving_average(&pred_total, cfg.infer.smooth_window);
        let pred_cents: Vec<f32> = pred_total
            .iter()
            .map(|v| (v.clamp(-1.0, 1.0) * cfg.data.pitd_clamp).clamp(-cfg.infer.clamp_output, cfg.infer.clamp_output))
            .collect();

        let mut forced: HashSet<i32> = HashSet::new();
        for note in &self.notes {
            forced.insert(note.position);
            forced.insert(note.position + note.duration);
        }
        if let Some((start, end)) = self.range {
            let (min_tick, max_tick) = (start - pad_left, end + pad_right);
            forced.retain(|&t| t >= min_tick && t <= max_tick);
        }
        let (mut xs, mut ys) = simplify_curve(&ticks, &pred_cents, &features.mask, cfg.infer.rdp_epsilon, &forced);
        if xs.is_empty() {
            return Ok(None);
        }
        let merge_range = self.range.map(|(start, end)| (start - pad_left, end + pad_right));
        if let Some((anchor_start, anchor_end)) = merge_range {
            let (min_tick, max_tick) = (ticks[0], ticks[t_len - 1]);
            add_boundary_anchors(&mut xs, &mut ys, anchor_start.clamp(min_tick, max_tick), anchor_end.clamp(min_tick, max_tick));
        }
        progress(3, 3);
        Ok(Some(AutoPitchCurve { part_id: self.part_id, xs, ys, merge_range, clamp: cfg.infer.clamp_output }))
    }
}

impl AutoPitchCurve {
    /// The final PITD points over the part's current curve: merged outside the selection, or replacing it.
    pub fn final_points(&self, old: Option<&(Vec<i32>, Vec<i32>)>) -> (Vec<i32>, Vec<i32>) {
        match (self.merge_range, old.filter(|(xs, _)| !xs.is_empty())) {
            (Some((start, end)), Some((old_xs, old_ys))) => {
                let mut xs = Vec::new();
                let mut ys = Vec::new();
                for (&x, &y) in old_xs.iter().zip(old_ys) {
                    if x < start || x > end {
                        xs.push(x);
                        ys.push(y as f32);
                    }
                }
                xs.extend_from_slice(&self.xs);
                ys.extend_from_slice(&self.ys);
                validate_curve(&xs, &ys, self.clamp)
            }
            _ => validate_curve(&self.xs, &self.ys, self.clamp),
        }
    }

    /// Sets the part's PITD curve in one undo group.
    pub fn apply(&self, doc: &mut DocManager) {
        let Some(part) = part_of(doc, self.part_id) else {
            return;
        };
        let old = part.curve(abbr::PITD).map(|c| (c.xs.clone(), c.ys.clone()));
        let new = self.final_points(old.as_ref());
        if new.0.is_empty() {
            return;
        }
        doc.start_undo_group(None, true);
        doc.execute(Box::new(MergedSetCurveCommand::new(self.part_id, abbr::PITD, old, Some(new), false)));
        doc.end_undo_group();
    }
}

fn build_tick_grid(notes: &[NoteInput], dt: i32, pad_left: i32, pad_right: i32, range: Option<(i32, i32)>) -> (i32, Vec<i32>) {
    if notes.is_empty() || dt <= 0 {
        return (0, Vec::new());
    }
    let min_pos = range.map_or_else(|| notes.iter().map(|n| n.position).min().unwrap(), |r| r.0);
    let max_end = range.map_or_else(|| notes.iter().map(|n| n.position + n.duration).max().unwrap(), |r| r.1);
    let min_pos = (min_pos - pad_left).max(0);
    let max_end = (min_pos + dt).max(max_end + pad_right);
    let grid_start = (min_pos / dt) * dt;
    let grid_end = (max_end as f64 / dt as f64).ceil() as i32 * dt;
    let length = ((grid_end - grid_start) / dt).max(0);
    (grid_start, (0..length).map(|i| grid_start + i * dt).collect())
}

struct FeatureBundle {
    features: Vec<f32>,
    mask: Vec<f32>,
    lyric_ids: Option<Vec<i64>>,
}

#[allow(clippy::too_many_arguments)]
fn build_features(
    notes: &[NoteInput],
    grid_start: i32,
    ticks: &[i32],
    cfg: &AutoPitchDataConfig,
    channels: usize,
    lyric_conditioning: &str,
    vocab: &HashMap<String, i64>,
    class_count: i32,
    bpm: f32,
) -> FeatureBundle {
    let t_len = ticks.len();
    let mut features = vec![0f32; channels * t_len];
    let mut mask = vec![0f32; t_len];
    let use_lyric = lyric_conditioning != "none";
    let use_class = lyric_conditioning == "class";
    let use_class_edge = lyric_conditioning == "class_edge";
    let use_edge = lyric_conditioning == "edge";
    let use_edge_class = lyric_conditioning == "edge_class";
    let mut lyric_ids = use_lyric.then(|| vec![conditioning_rest_id(lyric_conditioning); t_len]);
    let or_one = |v: f32| if v != 0.0 { v } else { 1.0 };
    let pitch_scale = or_one(cfg.pitch_scale);
    let interval_scale = or_one(cfg.interval_scale);
    let note_len_scale = or_one(cfg.note_len_scale);
    let note_len_norm = or_one(cfg.note_len_norm);
    let bpm_clamped = bpm.max(1.0);
    let seconds_per_tick = 60.0f32 / (bpm_clamped * cfg.ticks_per_beat as f32);
    let bpm_scale = if cfg.bpm_scale > 0.0 { cfg.bpm_scale } else { 120.0 };
    let note_dur_sec_scale = if cfg.note_dur_sec_scale > 0.0 { cfg.note_dur_sec_scale } else { 1.0 };
    let time_scale = (bpm_clamped / bpm_scale).clamp(0.0, 4.0);
    if notes.is_empty() || t_len == 0 {
        if t_len > 0 && channels > 1 {
            features[t_len..2 * t_len].fill(1.0);
        }
        if t_len > 0 && channels >= 12 {
            features[11 * t_len..12 * t_len].fill(time_scale);
        }
        return FeatureBundle { features, mask, lyric_ids };
    }
    let lyrics: Vec<&str> = notes.iter().map(|n| n.lyric.as_str()).collect();
    let edge_ids = (use_edge || use_class_edge).then(|| build_edge_ids(&lyrics, classify_note_edge, EDGE_REST));
    let edge_class_ids = use_edge_class.then(|| build_edge_ids(&lyrics, classify_note_edge_class, classify_note_edge_class("R", "R")));
    let dt = cfg.dt as f64;
    let index_of = |tick: i32| ((tick - grid_start) as f64 / dt).ceil() as i64;

    for (i, note) in notes.iter().enumerate() {
        let (pos, dur, tone) = (note.position, note.duration, note.tone);
        if dur <= 0 {
            continue;
        }
        let start_idx = index_of(pos).clamp(0, t_len as i64) as usize;
        let end_idx = index_of(pos + dur).clamp(0, t_len as i64) as usize;
        if end_idx <= start_idx {
            continue;
        }
        let prev = i.checked_sub(1).map(|p| &notes[p]);
        let next = notes.get(i + 1);
        let interval_prev = prev.map_or(0, |p| tone - p.tone).clamp(-cfg.interval_clip, cfg.interval_clip);
        let interval_next = next.map_or(0, |n| n.tone - tone).clamp(-cfg.interval_clip, cfg.interval_clip);
        let legato_prev = if prev.is_some_and(|p| p.position + p.duration == pos) { 1.0 } else { 0.0 };
        let legato_next = if next.is_some_and(|n| pos + dur == n.position) { 1.0 } else { 0.0 };
        if pos >= ticks[0] {
            features[2 * t_len + start_idx] = 1.0;
        }
        let note_end = pos + dur;
        if note_end <= ticks[t_len - 1] + cfg.dt {
            features[3 * t_len + start_idx.max(end_idx - 1)] = 1.0;
        }
        let note_len = (dur as f32 / note_len_norm).clamp(0.0, cfg.note_len_clip) / note_len_scale;
        let base_pitch = (tone as f32 - cfg.pitch_center) / pitch_scale;
        let interval_prev_scaled = interval_prev as f32 / interval_scale;
        let interval_next_scaled = interval_next as f32 / interval_scale;

        let mut token_id: i64 = 0;
        if use_lyric {
            let token = normalize_phoneme(&note.lyric);
            if use_class {
                token_id = classify_phoneme(&token) as i64;
            } else if let (true, Some(edges)) = (use_class_edge, &edge_ids) {
                token_id = (classify_phoneme(&token) * EDGE_CLASS_COUNT + edges[i]) as i64;
            } else if let (true, Some(edges)) = (use_edge, &edge_ids) {
                token_id = edges[i] as i64;
            } else if let (true, Some(edges)) = (use_edge_class, &edge_class_ids) {
                token_id = edges[i] as i64;
            } else if let Some(&id) = vocab.get(&token) {
                token_id = id;
            }
            if (use_class || use_class_edge || use_edge || use_edge_class) && class_count > 0 {
                token_id = token_id.clamp(0, class_count as i64 - 1);
            }
        }
        let note_dur_sec_feat = if channels >= 12 { (dur as f32 * seconds_per_tick).min(cfg.note_dur_sec_clip) / note_dur_sec_scale } else { 0.0 };

        let fill = |t: usize, position_feature: f32, features: &mut [f32], mask: &mut [f32], lyric_ids: &mut Option<Vec<i64>>| {
            mask[t] = 1.0;
            features[t] = base_pitch;
            features[4 * t_len + t] = position_feature;
            features[5 * t_len + t] = note_len;
            features[6 * t_len + t] = interval_prev_scaled;
            features[7 * t_len + t] = interval_next_scaled;
            features[8 * t_len + t] = legato_prev;
            features[9 * t_len + t] = legato_next;
            if channels >= 12 {
                features[10 * t_len + t] = note_dur_sec_feat;
                features[11 * t_len + t] = time_scale;
            }
            if let Some(ids) = lyric_ids {
                ids[t] = token_id;
            }
        };
        for t in start_idx..end_idx {
            let pos_in_note = (ticks[t] - pos) as f32 / dur as f32;
            fill(t, pos_in_note.clamp(0.0, 1.0), &mut features, &mut mask, &mut lyric_ids);
        }

        let tail_ticks = cfg.post_note_tail_ticks.max(0);
        let tail_max_gap = cfg.post_note_tail_max_gap_ticks.max(0);
        if tail_ticks > 0 {
            let mut max_tail = tail_ticks;
            if let Some(next) = next {
                max_tail = max_tail.min((next.position - note_end).max(0));
            }
            if tail_max_gap > 0 {
                max_tail = max_tail.min(tail_max_gap);
            }
            if max_tail > 0 {
                let tail_start = end_idx;
                let tail_end = index_of(note_end + max_tail).clamp(0, t_len as i64) as usize;
                for t in tail_start..tail_end {
                    let pos_in_tail = (ticks[t] - note_end) as f32 / max_tail.max(1) as f32;
                    fill(t, 1.0 + pos_in_tail.clamp(0.0, 1.0), &mut features, &mut mask, &mut lyric_ids);
                }
            }
        }
    }
    if channels > 1 {
        for t in 0..t_len {
            features[t_len + t] = 1.0 - mask[t];
        }
    }
    FeatureBundle { features, mask, lyric_ids }
}

fn next_gaussian(random: &mut DotNetRandom, std: f32) -> f32 {
    let u1 = 1.0 - next_double(random);
    let u2 = 1.0 - next_double(random);
    let normal = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).sin();
    (std as f64 * normal) as f32
}

/// `ApplyInferenceNoise`: optional dropout and smoothed feature noise.
fn apply_inference_noise(features: &mut [f32], cfg: &AutoPitchConfig) {
    let dropout_p = cfg.dropout_p.unwrap_or_else(|| cfg.model.as_ref().map_or(0.0, |m| m.dropout));
    let use_dropout = cfg.stochastic_dropout && dropout_p > 0.0;
    let noise_std = cfg.feat_noise_std.unwrap_or(0.0);
    let tiny_std = cfg.feat_noise_std_tiny.unwrap_or(0.0);
    if !use_dropout && noise_std <= 0.0 && tiny_std <= 0.0 {
        return;
    }
    let seed = if cfg.always_random_seed { openutau_core::ustx::project::random_non_negative_i32() } else { 1337 };
    let mut rng = DotNetRandom::new(seed);
    if use_dropout {
        for f in features.iter_mut() {
            if next_double(&mut rng) < dropout_p as f64 {
                *f = 0.0;
            }
        }
    }
    if noise_std > 0.0 || tiny_std > 0.0 {
        let channels = cfg.in_channels().max(1);
        let t_len = features.len() / channels;
        const WINDOW: i32 = 50;
        let scale = (WINDOW as f64).sqrt() as f32;
        for c in 0..channels {
            let mut noise = vec![0f32; t_len];
            for n in noise.iter_mut() {
                let std = if tiny_std > 0.0 && matches!(c, 0 | 6 | 7) { tiny_std } else { noise_std };
                *n = if std > 0.0 { next_gaussian(&mut rng, std) } else { 0.0 };
            }
            let smoothed = moving_average(&noise, WINDOW);
            for t in 0..t_len {
                features[c * t_len + t] += smoothed[t] * scale;
            }
        }
    }
    if tiny_std > 0.0 && cfg.model.as_ref().is_some_and(|m| m.in_channels > 0) {
        let channels = cfg.in_channels();
        let t_len = features.len() / channels;
        for c in [0usize, 6, 7] {
            if c >= channels {
                continue;
            }
            for t in 0..t_len {
                features[c * t_len + t] += next_gaussian(&mut rng, tiny_std);
            }
        }
    }
}

/// `BuildNoteIdxChunk`: per-frame note indices from the is-rest and onset channels.
fn build_note_idx_chunk(chunk: &[f32], channels: usize, model_len: usize, win_len: usize) -> Vec<i64> {
    let mut note_idx = vec![-1i64; model_len];
    let mut current: i64 = -1;
    let mut prev_voiced = false;
    for (t, idx) in note_idx.iter_mut().enumerate() {
        if t >= win_len || channels < 3 {
            prev_voiced = false;
            continue;
        }
        let voiced = chunk[model_len + t] < 0.5;
        let onset = chunk[2 * model_len + t] > 0.5;
        if voiced && (onset || !prev_voiced) {
            current += 1;
        }
        *idx = if voiced { current.max(0) } else { -1 };
        prev_voiced = voiced;
    }
    note_idx
}

/// `PredictFull`: overlapping chunks averaged; base then residual, `2 * t_len` values.
#[allow(clippy::too_many_arguments)]
fn predict_full(
    model: &dyn AutoPitchModel,
    features: &[f32],
    lyric_ids: Option<&[i64]>,
    channels: usize,
    t_len: usize,
    chunk_size: i32,
    chunk_overlap: i32,
    lyric_conditioning: &str,
    style_id: Option<f32>,
) -> anyhow::Result<Vec<f32>> {
    if t_len == 0 {
        return Ok(Vec::new());
    }
    let declared: HashSet<String> = model.input_names().into_iter().collect();
    let step = (chunk_size - chunk_overlap).max(1) as usize;
    let chunk_size = chunk_size.max(0) as usize;
    let mut output = vec![0f32; 2 * t_len];
    let mut weight = vec![0f32; t_len];
    let class_like = matches!(lyric_conditioning, "class" | "edge" | "edge_class" | "class_edge");
    let mut start = 0;
    while start < t_len {
        let end = t_len.min(start + chunk_size);
        let win_len = end - start;
        let model_len = win_len + MODEL_MIN_LEN.saturating_sub(win_len);
        let mut chunk = vec![0f32; channels * model_len];
        for c in 0..channels {
            chunk[c * model_len..c * model_len + win_len].copy_from_slice(&features[c * t_len + start..c * t_len + end]);
        }
        if channels > 1 {
            chunk[model_len + win_len..2 * model_len].fill(1.0);
        }
        let lyric = match lyric_ids.filter(|_| lyric_conditioning != "none") {
            Some(ids) => {
                let (preferred, fallback) = if class_like { ("phoneme_class_ids", "lyric_ids") } else { ("lyric_ids", "phoneme_class_ids") };
                let name = [preferred, fallback].into_iter().find(|n| declared.contains(*n));
                name.map(|name| {
                    let mut ids_chunk = vec![0i64; model_len];
                    ids_chunk[..win_len].copy_from_slice(&ids[start..end]);
                    (name.to_string(), ids_chunk)
                })
            }
            None => None,
        };
        let note_idx = declared.contains("note_idx").then(|| build_note_idx_chunk(&chunk, channels, model_len, win_len));
        let style_id = style_id.filter(|_| declared.contains("style_id"));
        let inputs = AutoPitchInputs { features: chunk, channels, length: model_len, lyric, note_idx, style_id };
        let mut pred = model.run(&inputs)?;
        anyhow::ensure!(pred.len() >= 2 * model_len, "AutoPitch output has {} values, expected {}.", pred.len(), 2 * model_len);
        if pred.iter().any(|v| v.is_nan()) {
            log::warn!("[AutoPitch] NaN in model output (chunk start={start}, winLen={win_len}) — replacing with 0.");
            for v in pred.iter_mut().filter(|v| !v.is_finite()) {
                *v = 0.0;
            }
        }
        for t in 0..win_len {
            output[start + t] += pred[t];
            output[t_len + start + t] += pred[model_len + t];
            weight[start + t] += 1.0;
        }
        start += step;
    }
    for t in 0..t_len {
        let w = weight[t].max(1.0);
        output[t] /= w;
        output[t_len + t] /= w;
    }
    Ok(output)
}

fn moving_average(data: &[f32], window: i32) -> Vec<f32> {
    if window <= 1 || data.is_empty() {
        return data.to_vec();
    }
    let (n, window) = (data.len() as i64, window as i64);
    let radius = window / 2;
    (0..n)
        .map(|i| {
            let start = (i - radius).max(0);
            let end = n.min(i - radius + window);
            let mut sum = 0f32;
            for j in start..end {
                sum += data[j as usize];
            }
            sum / (end - start).max(1) as f32
        })
        .collect()
}

fn mask_to_segments(mask: &[f32]) -> Vec<(usize, usize)> {
    let mut segments = Vec::new();
    let mut start: Option<usize> = None;
    for (i, &m) in mask.iter().enumerate() {
        let voiced = m > 0.5;
        match (voiced, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                segments.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        segments.push((s, mask.len()));
    }
    segments
}

/// `RdpSimplify` with the original's mixed float and double arithmetic.
fn rdp_simplify(xs: &[i32], ys: &[f32], epsilon: f32) -> (Vec<i32>, Vec<f32>) {
    let n = xs.len();
    if n <= 2 {
        return (xs.to_vec(), ys.to_vec());
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    while let Some((start, end)) = stack.pop() {
        if end - start <= 1 {
            continue;
        }
        let (x1, y1, x2, y2) = (xs[start], ys[start], xs[end], ys[end]);
        let dx = (x2 - x1) as f64;
        let dy = (y2 - y1) as f64;
        let mut max_dist = -1.0;
        let mut max_idx: Option<usize> = None;
        for i in start + 1..end {
            let dist = if dx == 0.0 && dy == 0.0 {
                (ys[i] - y1).abs() as f64
            } else {
                let numer = (dy * xs[i] as f64 - dx * ys[i] as f64 + (x2 as f32 * y1) as f64 - (y2 * x1 as f32) as f64).abs();
                numer / ((dx * dx + dy * dy).sqrt() + 1e-8)
            };
            if dist > max_dist {
                max_dist = dist;
                max_idx = Some(i);
            }
        }
        if let Some(i) = max_idx.filter(|_| max_dist > epsilon as f64) {
            keep[i] = true;
            stack.push((start, i));
            stack.push((i, end));
        }
    }
    (0..n).filter(|&i| keep[i]).map(|i| (xs[i], ys[i])).unzip()
}

fn interp(xs: &[i32], ys: &[f32], x: i32) -> f32 {
    match xs.binary_search(&x) {
        Ok(i) => ys[i],
        Err(0) => ys[0],
        Err(i) if i >= xs.len() => ys[ys.len() - 1],
        Err(i) => {
            let (x0, x1, y0, y1) = (xs[i - 1], xs[i], ys[i - 1], ys[i]);
            if x1 == x0 {
                y0
            } else {
                y0 + (x - x0) as f32 * (y1 - y0) / (x1 - x0) as f32
            }
        }
    }
}

fn simplify_curve(ticks: &[i32], pitd: &[f32], mask: &[f32], epsilon: f32, forced: &HashSet<i32>) -> (Vec<i32>, Vec<f32>) {
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    for (start, end) in mask_to_segments(mask) {
        let (sx, sy) = rdp_simplify(&ticks[start..end], &pitd[start..end], epsilon);
        xs.extend(sx);
        ys.extend(sy);
    }
    let mut forced: Vec<i32> = forced.iter().copied().collect();
    forced.sort();
    for tick in forced {
        if tick < ticks[0] || tick > ticks[ticks.len() - 1] {
            continue;
        }
        xs.push(tick);
        ys.push(interp(ticks, pitd, tick));
    }
    (xs, ys)
}

fn add_boundary_anchors(xs: &mut Vec<i32>, ys: &mut Vec<f32>, start: i32, end: i32) {
    if xs.is_empty() || ys.is_empty() || start > end {
        return;
    }
    for tick in [start, end] {
        let keep: Vec<bool> = xs.iter().map(|&x| x != tick).collect();
        let mut k = keep.iter();
        ys.retain(|_| *k.next().unwrap());
        xs.retain(|&x| x != tick);
    }
    xs.push(start);
    ys.push(0.0);
    if end != start {
        xs.push(end);
        ys.push(0.0);
    }
}

/// `ValidateCurve`: ascending distinct ticks, the first point of a tick winning, values clamped and rounded.
fn validate_curve(xs: &[i32], ys: &[f32], clamp: f32) -> (Vec<i32>, Vec<i32>) {
    let mut order: Vec<usize> = (0..xs.len().min(ys.len())).collect();
    order.sort_by_key(|&i| xs[i]);
    let (mut out_xs, mut out_ys) = (Vec::new(), Vec::new());
    let mut last_x = i32::MIN;
    for i in order {
        if xs[i] <= last_x {
            continue;
        }
        out_xs.push(xs[i]);
        out_ys.push(ys[i].clamp(-clamp, clamp).round_ties_even() as i32);
        last_x = xs[i];
    }
    (out_xs, out_ys)
}

/// UtauV's AutoPitch (Ctrl+E). [`BatchEdit::run`] does everything on the calling thread; the
/// app can instead run [`AutoPitchJob::compute`] in the background and [`AutoPitchCurve::apply`] after.
pub struct AutoPitchEdit;

impl BatchEdit for AutoPitchEdit {
    fn name(&self) -> &str {
        "Auto Pitch"
    }
    fn is_async(&self) -> bool {
        true
    }
    fn run(&self, doc: &mut DocManager, part_id: PartId, selected_notes: &[NoteId]) {
        let assets = match auto_pitch_assets() {
            Ok(assets) => assets,
            Err(e) => {
                doc.notify(Notification::error_with(e.title, e.message));
                return;
            }
        };
        let Some(job) = AutoPitchJob::prepare(doc.project(), part_id, selected_notes) else {
            return;
        };
        match job.compute(assets.model.as_ref(), &assets.config, &assets.vocab, &mut |_, _| {}, &|| false) {
            Ok(Some(curve)) => curve.apply(doc),
            Ok(None) => {}
            Err(e) => log::error!("AutoPitch failed: {e:#}"),
        }
    }
}

/// The reset menu's "AutoPitch: unload model".
pub struct AutoPitchUnload;

impl BatchEdit for AutoPitchUnload {
    fn name(&self) -> &str {
        "AutoPitch: unload model"
    }
    fn run(&self, _doc: &mut DocManager, _part_id: PartId, _selected_notes: &[NoteId]) {
        clear_auto_pitch_cache();
    }
}

#[cfg(test)]
mod tests {
    use openutau_core::format::ustx;
    use openutau_core::ustx::{UCurve, UNote, UPart, UVoicePart};

    use super::*;

    fn note(position: i32, duration: i32, tone: i32, lyric: &str) -> NoteInput {
        NoteInput { position, duration, tone, lyric: lyric.into() }
    }

    #[test]
    fn config_reads_present_fields_over_the_defaults() {
        let cfg = AutoPitchConfig::from_json(r#"{"data": {"dt": 4}, "infer": {"rdp_epsilon": 3.5}, "model": {"in_channels": 12, "style_conditioning": true}, "style": "Manual", "dropout_p": null}"#).unwrap();
        assert_eq!(cfg.data.dt, 4);
        assert_eq!(cfg.data.pitd_clamp, 1200.0);
        assert_eq!(cfg.infer.rdp_epsilon, 3.5);
        assert_eq!(cfg.infer.chunk_size, 2048);
        assert_eq!(cfg.model.as_ref().unwrap().in_channels, 12);
        assert_eq!(cfg.model.as_ref().unwrap().kernel_size, 7);
        assert_eq!(cfg.style.as_deref(), Some("Manual"));
        assert!(AutoPitchConfig::from_json(r#"{"data": {"dt": 2.5}}"#).is_err());
        assert!(AutoPitchConfig::from_json(r#"{"use_lyric": 1}"#).is_err());
        assert_eq!(AutoPitchConfig::from_json(r#"{"model": null}"#).unwrap().in_channels(), 10);
    }

    #[test]
    fn lyric_conditioning_falls_back_to_use_lyric() {
        let mut cfg = AutoPitchConfig::default();
        assert_eq!(cfg.lyric_conditioning(), "vocab");
        cfg.lyric_conditioning = Some("bogus".into());
        assert_eq!(cfg.lyric_conditioning(), "none");
        cfg.use_lyric = true;
        assert_eq!(cfg.lyric_conditioning(), "vocab");
        cfg.lyric_conditioning = None;
        cfg.model = None;
        assert_eq!(cfg.lyric_conditioning(), "vocab");
        assert_eq!(cfg.conditioning_class_count("class_edge"), 77);
    }

    #[test]
    fn tick_grid_pads_and_aligns_to_dt() {
        let notes = [note(15, 10, 60, "a")];
        let (start, ticks) = build_tick_grid(&notes, 4, 10, 10, None);
        assert_eq!(start, 4);
        assert_eq!(ticks.first(), Some(&4));
        assert_eq!(ticks.last(), Some(&32));
        assert_eq!(ticks.len(), 8);
        let (start, ticks) = build_tick_grid(&notes, 4, 100, 50, Some((15, 25)));
        assert_eq!((start, ticks.len()), (0, 19));
    }

    #[test]
    fn features_mark_notes_tails_and_rests() {
        let notes = [note(0, 8, 72, "a"), note(8, 4, 60, "ka")];
        let ticks: Vec<i32> = (0..10).map(|i| i * 2).collect();
        let cfg = AutoPitchDataConfig { post_note_tail_ticks: 4, ..AutoPitchDataConfig::default() };
        let vocab = HashMap::from([("か".to_string(), 7i64)]);
        let bundle = build_features(&notes, 0, &ticks, &cfg, 10, "vocab", &vocab, 0, 120.0);
        let f = |c: usize, t: usize| bundle.features[c * 10 + t];
        assert_eq!(bundle.mask, [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0]);
        assert_eq!(f(0, 0), 0.5);
        assert_eq!(f(0, 4), 0.0);
        assert_eq!(f(1, 9), 1.0);
        assert_eq!((f(2, 0), f(2, 4)), (1.0, 1.0));
        assert_eq!((f(3, 3), f(3, 5)), (1.0, 1.0));
        assert_eq!(f(4, 2), 0.5);
        assert_eq!(f(4, 7), 1.5);
        assert_eq!(f(5, 0), 8.0 / 480.0 / 4.0);
        assert_eq!((f(6, 4), f(7, 0)), (-12.0 / 24.0, -12.0 / 24.0));
        assert_eq!((f(8, 4), f(9, 0)), (1.0, 1.0));
        assert_eq!(bundle.lyric_ids.as_ref().unwrap()[..8], [0, 0, 0, 0, 7, 7, 7, 7]);
    }

    struct FlatModel {
        inputs: Vec<String>,
        value: f32,
        calls: std::sync::Mutex<Vec<(usize, Option<String>, bool)>>,
    }

    impl AutoPitchModel for FlatModel {
        fn input_names(&self) -> Vec<String> {
            self.inputs.clone()
        }
        fn metadata(&self, _key: &str) -> Option<String> {
            None
        }
        fn run(&self, inputs: &AutoPitchInputs) -> anyhow::Result<Vec<f32>> {
            self.calls.lock().unwrap().push((inputs.length, inputs.lyric.as_ref().map(|l| l.0.clone()), inputs.note_idx.is_some()));
            let mut out = vec![self.value; inputs.length];
            out.extend(vec![0.0; inputs.length]);
            Ok(out)
        }
    }

    fn flat_model(value: f32) -> FlatModel {
        FlatModel { inputs: vec!["features".into(), "lyric_ids".into(), "note_idx".into()], value, calls: Default::default() }
    }

    #[test]
    fn chunks_overlap_and_pad_to_the_model_length() {
        let model = flat_model(0.25);
        let t_len = 3000;
        let features = vec![0f32; 10 * t_len];
        let ids = vec![0i64; t_len];
        let out = predict_full(&model, &features, Some(&ids), 10, t_len, 2048, 128, "vocab", None).unwrap();
        assert_eq!(out.len(), 2 * t_len);
        assert!(out[..t_len].iter().all(|v| (v - 0.25).abs() < 1e-6));
        let calls = model.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0], (2048, Some("lyric_ids".to_string()), true));
        assert_eq!(calls[1].0, 2048);
    }

    #[test]
    fn note_idx_counts_voiced_runs() {
        let model_len = 6;
        let mut chunk = vec![0f32; 3 * model_len];
        chunk[model_len + 2] = 1.0;
        chunk[2 * model_len + 4] = 1.0;
        assert_eq!(build_note_idx_chunk(&chunk, 3, model_len, 5), [0, 0, -1, 1, 2, -1]);
    }

    #[test]
    fn rdp_keeps_corners_and_moving_average_is_centered() {
        let xs = [0, 1, 2, 3, 4];
        let ys = [0.0, 0.0, 10.0, 0.0, 0.0];
        assert_eq!(rdp_simplify(&xs, &ys, 1.0).0, [0, 2, 4]);
        assert_eq!(rdp_simplify(&xs, &ys, 0.9).0, [0, 1, 2, 3, 4]);
        assert_eq!(rdp_simplify(&xs, &[0.0, 1.0, 2.0, 3.0, 4.0], 0.1).0, [0, 4]);
        assert_eq!(moving_average(&[0.0, 2.0, 4.0], 2), [0.0, 1.0, 3.0]);
        assert_eq!(interp(&[0, 10], &[0.0, 10.0], 5), 5.0);
    }

    #[test]
    fn merge_keeps_old_points_outside_the_selection() {
        let curve = AutoPitchCurve { part_id: 0, xs: vec![10, 20, 15], ys: vec![0.0, 0.0, 1300.6], merge_range: Some((10, 20)), clamp: 1200.0 };
        let old = (vec![0, 12, 30], vec![5, 6, 7]);
        assert_eq!(curve.final_points(Some(&old)), (vec![0, 10, 15, 20, 30], vec![5, 0, 1200, 0, 7]));
        let whole = AutoPitchCurve { merge_range: None, ys: vec![2.5, 3.5, -1.5], ..curve };
        assert_eq!(whole.final_points(Some(&old)), (vec![10, 15, 20], vec![2, -2, 4]));
    }

    #[test]
    fn a_run_sets_the_pitd_curve_in_one_undo_group() {
        let mut project = ustx::create();
        let mut part = UVoicePart { track_no: 0, duration: 1920, ..Default::default() };
        part.insert_note(UNote { position: 0, duration: 480, tone: 60, lyric: "a".into(), ..UNote::default() });
        part.insert_note(UNote { position: 480, duration: 480, tone: 62, lyric: "ka".into(), ..UNote::default() });
        part.curves.push(UCurve::new(abbr::PITD));
        let part_id = part.id;
        project.parts.push(UPart::Voice(part));
        let mut doc = DocManager::new();
        doc.load_project(project);

        let job = AutoPitchJob::prepare(doc.project(), part_id, &[]).unwrap();
        let model = flat_model(0.1);
        let mut steps = Vec::new();
        let curve = job.compute(&model, &AutoPitchConfig::default(), &HashMap::new(), &mut |s, _| steps.push(s), &|| false).unwrap().unwrap();
        assert_eq!(steps, [0, 1, 2, 3]);
        curve.apply(&mut doc);

        let pitd = |doc: &DocManager| part_of(doc, part_id).unwrap().curve(abbr::PITD).unwrap().clone();
        let applied = pitd(&doc);
        assert!(applied.xs.contains(&0) && applied.xs.contains(&480) && applied.xs.contains(&960));
        assert!(applied.ys.iter().all(|&y| y == 120));
        doc.undo();
        assert!(pitd(&doc).xs.is_empty());
    }
}
