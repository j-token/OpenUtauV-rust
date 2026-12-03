use std::collections::HashMap;
use std::path::{Path, PathBuf};

use once_cell::sync::Lazy;
use parking_lot::{RwLock, RwLockReadGuard, RwLockWriteGuard};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::ustx::UMixFx;
use crate::util::path_manager::PathManager;

/// Field names, order and defaults follow the C# `SerializablePreferences`, so prefs.json files are shared.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct SerializablePreferences {
    pub main_window_size: WindowSize,
    pub pianoroll_window_size: WindowSize,
    pub undo_limit: i32,
    pub singer_search_paths: Vec<String>,
    pub playback_device: String,
    pub playback_device_number: i32,
    pub playback_device_index: Option<i32>,
    pub show_prefs: bool,
    pub show_tips: bool,
    pub theme_name: String,
    pub ui_font_path: String,
    pub ui_font_family: String,
    pub use_ui_font_for_notes: bool,
    pub piano_roll_background_image: String,
    pub piano_roll_background_opacity: f64,
    pub note_font_family: String,
    pub button_corner_radius: f64,
    pub note_corner_radius: f64,
    pub note_opacity: f64,
    pub note_highlight_thickness: f64,
    pub ui_corner_radius: f64,
    pub degree_style: i32,
    pub use_track_color: bool,
    pub use_track_color_in_piano_roll: bool,
    pub track_color_opacity: f64,
    pub use_custom_singer_theme: bool,
    pub clear_cache_on_quit: bool,
    pub pre_render: bool,
    pub num_render_threads: i32,
    pub default_renderer: String,
    pub worldline_r: i32,
    pub extend_ending_phonemes: bool,
    pub onnx_runner: String,
    pub onnx_gpu: i32,
    pub merge_phrases_sec: f32,
    pub game_backend: String,
    pub diff_singer_depth: f64,
    pub diff_singer_steps: i32,
    pub diff_singer_steps_variance: i32,
    pub diff_singer_steps_pitch: i32,
    pub diff_singer_tensor_cache: bool,
    pub diff_singer_variance_local_pitch_patch: bool,
    pub diff_singer_take_lock: bool,
    pub diff_singer_lang_code_hide: bool,
    #[serde(rename = "DiffSingerAutoSP")]
    pub diff_singer_auto_sp: bool,
    #[serde(rename = "DiffSingerAutoSPMs")]
    pub diff_singer_auto_sp_ms: i32,
    pub diff_singer_local_retaking: bool,
    pub diff_singer_show_render_phrase_boundaries: bool,
    pub show_waveform_phrase_boundaries: bool,
    pub diff_singer_merge_nearby_phrases: bool,
    pub metronome: bool,
    pub skip_rendering_muted_tracks: bool,
    pub experimental_cross_pitch_blend: bool,
    /// 0 = final pitch curve, 1 = static note tone.
    pub cross_pitch_blend_mode: i32,
    pub language: String,
    pub sorting_order: Option<String>,
    pub recent_files: Vec<String>,
    pub skip_update: String,
    pub additional_singer_path: String,
    pub additional_resampler_path: String,
    pub install_to_additional_singers_path: bool,
    pub load_deep_folder_singer: bool,
    pub prefer_comma_separator: bool,
    pub resampler_logging: bool,
    pub recent_singers: Vec<String>,
    pub favorite_singers: Vec<String>,
    pub singer_phonemizers: HashMap<String, String>,
    pub recent_phonemizers: Vec<String>,
    /// 0 = Automatic, 1 = MiniAudio, 2 = SDL.
    pub audio_back_end: u32,
    pub use_system_default_audio_device: bool,
    pub play_pos_marker_margin: f64,
    pub metronome_volume: i32,
    pub metronome_high_frequency: i32,
    pub metronome_low_frequency: i32,
    pub lock_start_time: i32,
    pub playback_auto_scroll: i32,
    pub playback_vertical_follow_margin: f64,
    pub playback_vertical_follow_damping: f64,
    pub playback_vertical_follow_max_step: f64,
    pub reverse_log_order: bool,
    pub show_portrait: bool,
    pub show_icon: bool,
    pub lip_sync_enabled: bool,
    pub lip_sync_interpolation: bool,
    pub show_ghost_notes: bool,
    pub note_hover_glow: bool,
    pub show_playback_vertical_follow: bool,
    pub use_singer_flyout: bool,
    pub reduce_animations: bool,
    pub low_performance_mode: bool,
    pub windows_render_backend: i32,
    pub playback_update_rate: i32,
    pub show_playback_note_highlight: bool,
    pub playback_highlight_fade_in_per_second: f64,
    pub playback_highlight_fade_out_per_second: f64,
    pub show_playback_note_bounce: bool,
    pub playback_note_bounce_height: f64,
    pub playback_note_bounce_duration: f64,
    pub show_playback_note_orbit: bool,
    pub show_playback_portrait_spin: bool,
    pub show_rainbow_effect: bool,
    pub edit_tool: EditTool,
    pub play_tone: bool,
    pub play_sine_when_no_singer: bool,
    /// Legacy; migrated to `real_time_pitch_mode` on load.
    pub real_time_pitch_generation: bool,
    pub real_time_pitch_mode: i32,
    pub show_vibrato: bool,
    pub show_pitch: bool,
    pub show_final_pitch: bool,
    pub show_waveform: bool,
    pub show_phoneme: bool,
    pub show_phoneme_panel: bool,
    pub diff_singer_bar_style: bool,
    pub pitch_edit_mode: bool,
    pub pitch_edit_dim: f64,
    pub show_expressions: bool,
    pub show_phonemizer_tags: bool,
    pub show_note_params: bool,
    pub default_resamplers: HashMap<String, String>,
    pub default_wavtools: HashMap<String, String>,
    pub lyric_helper: String,
    pub lyrics_helper_brackets: bool,
    pub render_status_in_track_bar: bool,
    pub oto_editor: i32,
    #[serde(rename = "VLabelerPath")]
    pub v_labeler_path: String,
    pub set_param_path: String,
    /// Deprecated, migrated to `channel`.
    pub beta: bool,
    /// Release channel for the auto updater: "stable", "beta" or "alpha".
    pub channel: String,
    pub remember_mid: bool,
    pub remember_ust: bool,
    pub remember_vsqx: bool,
    pub wine_path: String,
    pub ffmpeg_path: String,
    pub use_wayland: bool,
    pub phonetic_assistant: String,
    pub recent_open_singer_directory: String,
    pub recent_open_project_directory: String,
    pub lock_unselected_notes_pitch: bool,
    pub lock_unselected_notes_vibrato: bool,
    pub lock_unselected_notes_expressions: bool,
    pub lyric_live_preview: bool,
    pub lyric_apply_selection_only: bool,
    pub voicebank_publish_use_ignore: bool,
    pub voicebank_publish_ignores: String,
    pub recovery_path: String,
    /// A C# `AutosaveMode` name.
    pub autosave: String,
    pub autosave_interval_sec: i32,
    pub detach_piano_roll: bool,
    pub mix_fx_apply_on_export_mixdown: bool,
    pub mix_fx_user_presets: Vec<MixFxUserPreset>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<i32>,
    pub prefer_port_audio: Option<bool>,
    /// Upstream OpenUtau only; UtauV ignores it.
    pub ui_scale: f64,
    /// Keys this struct does not know, written back unchanged.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

pub const DEFAULT_VOICEBANK_PUBLISH_IGNORES: &str = "#Adobe Audition
*.pkf

#UTAU Engines
*.ctspec
*.d4c
*.dio
*.frc
*.frt
#*.frq
*.harvest
*.lessaudio
*.llsm
*.mrq
*.pitchtier
*.pkf
*.platinum
*.pmk
*.sc.npz
*.star
*.uspec
*.vs4ufrq

#UTAU related tools
\\$read
*.setParam-Scache
*.lbp
*.lbp.caches/*

#OpenUtau
errors.txt";

/// Values of the C# `LivePitchMode` enum.
pub mod live_pitch_mode {
    pub const OFF: i32 = 0;
    pub const NORMAL: i32 = 1;
    pub const FAST: i32 = 2;
}

/// The C# `Renderers.getRendererOptions()`.
const RENDERER_OPTIONS: [&str; 3] = ["WORLDLINE-R", "WORLDLINE-R1.1", "CLASSIC"];

impl Default for SerializablePreferences {
    fn default() -> Self {
        let use_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v == "wayland");
        SerializablePreferences {
            main_window_size: WindowSize::default(),
            pianoroll_window_size: WindowSize::default(),
            undo_limit: 100,
            singer_search_paths: Vec::new(),
            playback_device: String::new(),
            playback_device_number: 0,
            playback_device_index: None,
            show_prefs: true,
            show_tips: true,
            theme_name: "Graphite".into(),
            ui_font_path: String::new(),
            ui_font_family: String::new(),
            use_ui_font_for_notes: false,
            piano_roll_background_image: String::new(),
            piano_roll_background_opacity: 0.5,
            note_font_family: String::new(),
            button_corner_radius: 0.0,
            note_corner_radius: 2.0,
            note_opacity: 1.0,
            note_highlight_thickness: 1.0,
            ui_corner_radius: 0.0,
            degree_style: 0,
            use_track_color: false,
            use_track_color_in_piano_roll: false,
            track_color_opacity: 1.0,
            use_custom_singer_theme: true,
            clear_cache_on_quit: false,
            pre_render: true,
            num_render_threads: 2,
            default_renderer: String::new(),
            worldline_r: 0,
            extend_ending_phonemes: false,
            onnx_runner: String::new(),
            onnx_gpu: 0,
            merge_phrases_sec: 0.0,
            game_backend: "onnx".into(),
            diff_singer_depth: 1.0,
            diff_singer_steps: 20,
            diff_singer_steps_variance: 20,
            diff_singer_steps_pitch: 10,
            diff_singer_tensor_cache: true,
            diff_singer_variance_local_pitch_patch: false,
            diff_singer_take_lock: false,
            diff_singer_lang_code_hide: false,
            diff_singer_auto_sp: false,
            diff_singer_auto_sp_ms: 40,
            diff_singer_local_retaking: false,
            diff_singer_show_render_phrase_boundaries: false,
            show_waveform_phrase_boundaries: false,
            diff_singer_merge_nearby_phrases: false,
            metronome: false,
            skip_rendering_muted_tracks: false,
            experimental_cross_pitch_blend: false,
            cross_pitch_blend_mode: 0,
            language: String::new(),
            sorting_order: None,
            recent_files: Vec::new(),
            skip_update: String::new(),
            additional_singer_path: String::new(),
            additional_resampler_path: String::new(),
            install_to_additional_singers_path: true,
            load_deep_folder_singer: true,
            prefer_comma_separator: false,
            resampler_logging: false,
            recent_singers: Vec::new(),
            favorite_singers: Vec::new(),
            singer_phonemizers: HashMap::new(),
            recent_phonemizers: Vec::new(),
            audio_back_end: 0,
            use_system_default_audio_device: true,
            play_pos_marker_margin: 0.9,
            metronome_volume: 60,
            metronome_high_frequency: 2200,
            metronome_low_frequency: 1320,
            lock_start_time: 0,
            playback_auto_scroll: 2,
            playback_vertical_follow_margin: 1.5,
            playback_vertical_follow_damping: 3.0,
            playback_vertical_follow_max_step: 1.5,
            reverse_log_order: true,
            show_portrait: true,
            show_icon: true,
            lip_sync_enabled: true,
            lip_sync_interpolation: false,
            show_ghost_notes: true,
            note_hover_glow: true,
            show_playback_vertical_follow: false,
            use_singer_flyout: false,
            reduce_animations: false,
            low_performance_mode: false,
            windows_render_backend: 0,
            playback_update_rate: 66,
            show_playback_note_highlight: true,
            playback_highlight_fade_in_per_second: 8.0,
            playback_highlight_fade_out_per_second: 6.2,
            show_playback_note_bounce: false,
            playback_note_bounce_height: 12.0,
            playback_note_bounce_duration: 0.25,
            show_playback_note_orbit: false,
            show_playback_portrait_spin: false,
            show_rainbow_effect: false,
            edit_tool: EditTool::default(),
            play_tone: true,
            play_sine_when_no_singer: true,
            real_time_pitch_generation: false,
            real_time_pitch_mode: live_pitch_mode::OFF,
            show_vibrato: true,
            show_pitch: true,
            show_final_pitch: true,
            show_waveform: true,
            show_phoneme: true,
            show_phoneme_panel: false,
            diff_singer_bar_style: false,
            pitch_edit_mode: false,
            pitch_edit_dim: 59.0,
            show_expressions: true,
            show_phonemizer_tags: true,
            show_note_params: true,
            default_resamplers: HashMap::new(),
            default_wavtools: HashMap::new(),
            lyric_helper: String::new(),
            lyrics_helper_brackets: false,
            render_status_in_track_bar: true,
            oto_editor: 0,
            v_labeler_path: String::new(),
            set_param_path: String::new(),
            beta: false,
            channel: "stable".into(),
            remember_mid: false,
            remember_ust: true,
            remember_vsqx: true,
            wine_path: String::new(),
            ffmpeg_path: String::new(),
            use_wayland,
            phonetic_assistant: String::new(),
            recent_open_singer_directory: String::new(),
            recent_open_project_directory: String::new(),
            lock_unselected_notes_pitch: true,
            lock_unselected_notes_vibrato: true,
            lock_unselected_notes_expressions: true,
            lyric_live_preview: true,
            lyric_apply_selection_only: true,
            voicebank_publish_use_ignore: true,
            voicebank_publish_ignores: DEFAULT_VOICEBANK_PUBLISH_IGNORES.into(),
            recovery_path: String::new(),
            autosave: "BackupFile".into(),
            autosave_interval_sec: 30,
            detach_piano_roll: true,
            mix_fx_apply_on_export_mixdown: true,
            mix_fx_user_presets: Vec::new(),
            theme: None,
            prefer_port_audio: None,
            ui_scale: 1.0,
            extra: serde_json::Map::new(),
        }
    }
}

impl SerializablePreferences {
    pub fn migrate_real_time_pitch_mode(&mut self) {
        if self.real_time_pitch_generation && self.real_time_pitch_mode == live_pitch_mode::OFF {
            self.real_time_pitch_mode = live_pitch_mode::NORMAL;
        }
        self.real_time_pitch_generation = false;
        if !(live_pitch_mode::OFF..=live_pitch_mode::FAST).contains(&self.real_time_pitch_mode) {
            self.real_time_pitch_mode = live_pitch_mode::OFF;
        }
    }

    /// The load-time migrations and validations of the C# `Preferences.Load`; returns whether C# saves right away.
    /// Culture names are not validated: there is no culture database to check them against.
    fn migrate(&mut self) -> bool {
        let mut needs_save = false;
        if self.beta {
            self.channel = "beta".into();
            self.beta = false;
        }
        if !["stable", "beta", "alpha"].contains(&self.channel.as_str()) {
            self.channel = "stable".into();
        }
        if self.default_renderer == "Classic" {
            self.default_renderer = "CLASSIC".into();
        }
        if !RENDERER_OPTIONS.contains(&self.default_renderer.as_str()) {
            self.default_renderer = String::new();
        }
        if !onnx_runner_options().contains(&self.onnx_runner.as_str()) {
            self.onnx_runner = String::new();
        }
        if let Some(theme) = self.theme.take() {
            self.theme_name = if theme == 1 { "Dark" } else { "Light" }.into();
        }
        if let Some(prefer_port_audio) = self.prefer_port_audio.take() {
            self.audio_back_end = if prefer_port_audio { 1 } else { 0 };
            needs_save = true;
        }
        if self.ui_scale < 0.75 || self.ui_scale > 2.0 {
            self.ui_scale = 1.0;
        }
        self.migrate_real_time_pitch_mode();
        self.recent_singers.retain(|s| !s.trim().is_empty());
        self.favorite_singers.retain(|s| !s.trim().is_empty());
        needs_save
    }
}

/// Superset of the C# `Onnx.getRunnerOptions()` per OS; availability of GPUs is checked by the ML crate.
fn onnx_runner_options() -> &'static [&'static str] {
    if cfg!(windows) {
        &["CPU", "DirectML"]
    } else if cfg!(target_os = "macos") {
        &["CPU", "WebGPU"]
    } else {
        &["CPU", "CUDA"]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct WindowSize {
    pub width: f64,
    pub height: f64,
    pub position_x: Option<i32>,
    pub position_y: Option<i32>,
    pub state: i32,
}

impl Default for WindowSize {
    fn default() -> Self {
        WindowSize { width: 1200.0, height: 650.0, position_x: None, position_y: None, state: 0 }
    }
}

impl WindowSize {
    pub fn try_get_position(&self) -> Option<(i32, i32)> {
        Some((self.position_x?, self.position_y?))
    }

    /// `state`: 0 normal, 1 minimized, 2 maximized, 3 full screen.
    pub fn set(&mut self, width: f64, height: f64, pos_x: i32, pos_y: i32, state: i32) {
        if state == 0 {
            self.width = width;
            self.height = height;
        }
        self.position_x = Some(pos_x);
        self.position_y = Some(pos_y);
        // Full screen comes back maximized so the taskbar stays visible; minimized comes back normal.
        self.state = if state == 2 || state == 3 { 2 } else { 0 };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditTools {
    CursorTool = 0,
    PenTool = 10,
    PenPlusTool = 11,
    EraserTool = 20,
    KnifeTool = 30,
    PitchPointTool = 40,
    DrawPitchTool = 50,
    PitchLineTool = 60,
    PitchSCurveTool = 70,
    PitchSineWaveTool = 80,
    PitchSmoothenTool = 90,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct EditTool {
    pub base_tool: i32,
    pub pen_tool_variation: i32,
    pub overwrite_pitch: bool,
}

impl Default for EditTool {
    fn default() -> Self {
        EditTool { base_tool: 1, pen_tool_variation: 0, overwrite_pitch: false }
    }
}

impl EditTool {
    /// `None` for a base tool value with no matching `EditTools` (C# would hold an undefined enum value).
    pub fn current_tool(&self) -> Option<EditTools> {
        if self.base_tool == 1 {
            return Some(if self.pen_tool_variation == 1 { EditTools::PenPlusTool } else { EditTools::PenTool });
        }
        Some(match self.base_tool * 10 {
            0 => EditTools::CursorTool,
            10 => EditTools::PenTool,
            20 => EditTools::EraserTool,
            30 => EditTools::KnifeTool,
            40 => EditTools::PitchPointTool,
            50 => EditTools::DrawPitchTool,
            60 => EditTools::PitchLineTool,
            70 => EditTools::PitchSCurveTool,
            80 => EditTools::PitchSineWaveTool,
            90 => EditTools::PitchSmoothenTool,
            _ => return None,
        })
    }

    pub fn is_pitch_tool(&self) -> bool {
        (5..=9).contains(&self.base_tool)
    }

    pub fn is_match(&self, tools: &[EditTools]) -> bool {
        self.current_tool().is_some_and(|tool| tools.contains(&tool))
    }
}

/// Named full-rack FX snapshot. `fx` is stored with the C# property names (PascalCase).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct MixFxUserPreset {
    pub name: String,
    #[serde(serialize_with = "serialize_pascal_mix_fx", deserialize_with = "deserialize_pascal_mix_fx")]
    pub fx: UMixFx,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutosaveMode {
    BackupFile,
    BackupsFolder,
    OverwriteAutosaveFile,
    SaveInPlace,
    Off,
}

impl AutosaveMode {
    pub const ALL: [AutosaveMode; 5] = [
        AutosaveMode::BackupFile,
        AutosaveMode::BackupsFolder,
        AutosaveMode::OverwriteAutosaveFile,
        AutosaveMode::SaveInPlace,
        AutosaveMode::Off,
    ];

    pub fn name(self) -> &'static str {
        match self {
            AutosaveMode::BackupFile => "BackupFile",
            AutosaveMode::BackupsFolder => "BackupsFolder",
            AutosaveMode::OverwriteAutosaveFile => "OverwriteAutosaveFile",
            AutosaveMode::SaveInPlace => "SaveInPlace",
            AutosaveMode::Off => "Off",
        }
    }

    /// `Enum.TryParse` of `Preferences.Autosave`, falling back to `BackupFile`.
    pub fn parse(value: &str) -> AutosaveMode {
        let value = value.trim();
        if let Ok(index) = value.parse::<i64>() {
            return usize::try_from(index).ok().and_then(|i| Self::ALL.get(i).copied()).unwrap_or(AutosaveMode::BackupFile);
        }
        Self::ALL.into_iter().find(|mode| mode.name() == value).unwrap_or(AutosaveMode::BackupFile)
    }
}

fn snake_to_pascal(key: &str) -> String {
    key.split('_')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map(|first| first.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default()
        })
        .collect()
}

fn pascal_to_snake(key: &str) -> String {
    let mut out = String::with_capacity(key.len() + 4);
    for (i, c) in key.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn rename_keys(value: serde_json::Value, rename: fn(&str) -> String) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            serde_json::Value::Object(map.into_iter().map(|(k, v)| (rename(&k), v)).collect())
        }
        other => other,
    }
}

fn serialize_pascal_mix_fx<S: Serializer>(fx: &UMixFx, serializer: S) -> Result<S::Ok, S::Error> {
    let value = serde_json::to_value(fx).map_err(serde::ser::Error::custom)?;
    rename_keys(value, snake_to_pascal).serialize(serializer)
}

fn deserialize_pascal_mix_fx<'de, D: Deserializer<'de>>(deserializer: D) -> Result<UMixFx, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    serde_json::from_value(rename_keys(value, pascal_to_snake)).map_err(serde::de::Error::custom)
}

static DEFAULT: Lazy<RwLock<SerializablePreferences>> = Lazy::new(|| {
    let path = PathManager::inst().prefs_file_path();
    let (prefs, needs_save) = load_from(&path);
    if needs_save {
        write_to(&prefs, &path);
    }
    RwLock::new(prefs)
});

/// The process-wide preferences (C# `Preferences.Default`), loaded from prefs.json on first use.
pub fn get() -> RwLockReadGuard<'static, SerializablePreferences> {
    DEFAULT.read()
}

pub fn get_mut() -> RwLockWriteGuard<'static, SerializablePreferences> {
    DEFAULT.write()
}

pub fn save() {
    write_to(&get(), &PathManager::inst().prefs_file_path());
}

pub fn reset() {
    *get_mut() = shipped_defaults();
    save();
}

pub fn get_singer_search_paths() -> Vec<String> {
    get().singer_search_paths.clone()
}

pub fn set_singer_search_paths(paths: Vec<String>) {
    get_mut().singer_search_paths = paths;
    save();
}

/// Adds .ustx files always, and .mid/.ust/.vsqx files when the user enabled remembering them.
pub fn add_recent_file_if_enabled(file_path: &str) {
    let ext = Path::new(file_path).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let enabled = {
        let prefs = get();
        match ext.as_str() {
            ".ustx" => true,
            ".mid" | ".midi" => prefs.remember_mid,
            ".ust" => prefs.remember_ust,
            ".vsqx" => prefs.remember_vsqx,
            _ => false,
        }
    };
    if enabled {
        add_recent_file(file_path);
    }
}

fn add_recent_file(file_path: &str) {
    if file_path.is_empty() || !Path::new(file_path).is_file() {
        return;
    }
    let templates_path = PathManager::inst().templates_path().to_string_lossy().into_owned();
    {
        let mut prefs = get_mut();
        let recent = &mut prefs.recent_files;
        recent.retain(|f| f != file_path);
        recent.insert(0, file_path.to_string());
        recent.retain(|f| !f.is_empty() && Path::new(f).is_file() && !f.contains(&templates_path));
        recent.truncate(16);
    }
    save();
}

/// Returns the preferences and whether they must be written back (a reset or a saving migration happened).
pub fn load_from(path: &Path) -> (SerializablePreferences, bool) {
    if !path.is_file() {
        return (shipped_defaults(), true);
    }
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            log::error!("Failed to load prefs: {e}");
            return (SerializablePreferences::default(), false);
        }
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if text.trim() == "null" {
        return (shipped_defaults(), true);
    }
    match serde_json::from_str::<SerializablePreferences>(text) {
        Ok(mut prefs) => {
            let needs_save = prefs.migrate();
            (prefs, needs_save)
        }
        Err(e) => {
            log::error!("Failed to load prefs: {e}");
            (SerializablePreferences::default(), false)
        }
    }
}

/// Writes `<path>.tmp` and moves it over `path`, so a failed save leaves the old file intact.
pub fn write_to(prefs: &SerializablePreferences, path: &Path) {
    let mut tmp_path = path.as_os_str().to_owned();
    tmp_path.push(".tmp");
    let tmp_path = PathBuf::from(tmp_path);
    let result = (|| -> anyhow::Result<()> {
        let json = serde_json::to_string_pretty(prefs)?;
        if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        super::write_utf8_with_bom(&tmp_path, &json)?;
        std::fs::rename(&tmp_path, path)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp_path);
        log::error!("Failed to save prefs: {e}");
    }
}

/// Defaults, overridden by a `prefs-default.json` in the root folder, or else next to the executable.
fn shipped_defaults() -> SerializablePreferences {
    let exe_dir_path: Option<PathBuf> =
        std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("prefs-default.json")));
    let shipped_path = Some(PathManager::inst().root_path.join("prefs-default.json")).filter(|p| p.is_file()).or(exe_dir_path);
    let Some(shipped_path) = shipped_path.filter(|p| p.is_file()) else {
        return SerializablePreferences::default();
    };
    match std::fs::read_to_string(&shipped_path).map_err(anyhow::Error::from).and_then(|text| {
        serde_json::from_str::<Option<SerializablePreferences>>(text.strip_prefix('\u{feff}').unwrap_or(&text))
            .map_err(anyhow::Error::from)
    }) {
        Ok(Some(prefs)) => prefs,
        Ok(None) => SerializablePreferences::default(),
        Err(e) => {
            log::error!("failed to load prefs-default.json: {e}");
            SerializablePreferences::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csharp_prefs_json_loads_and_migrates() {
        let json = r#"{
  "MainWindowSize": { "Width": 1000, "Height": 600, "PositionX": 10, "PositionY": null, "State": 2 },
  "UndoLimit": 50,
  "VLabelerPath": "C:\\vlabeler.exe",
  "Theme": 1,
  "PreferPortAudio": true,
  "DefaultRenderer": "Classic",
  "RealTimePitchGeneration": true,
  "RecentSingers": ["a", " ", ""],
  "MixFxUserPresets": [{ "Name": "mine", "Fx": { "Enabled": true, "ReverbWet": 0.5 } }],
  "UnknownField": 1
}"#;
        let dir = std::env::temp_dir().join(format!("ou-prefs-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("prefs.json");
        std::fs::write(&path, json).unwrap();

        let (prefs, needs_save) = load_from(&path);

        assert!(needs_save);
        assert_eq!(prefs.main_window_size.width, 1000.0);
        assert_eq!(prefs.main_window_size.try_get_position(), None);
        assert_eq!(prefs.undo_limit, 50);
        assert_eq!(prefs.v_labeler_path, "C:\\vlabeler.exe");
        assert_eq!(prefs.theme_name, "Dark");
        assert_eq!(prefs.theme, None);
        assert_eq!(prefs.audio_back_end, 1);
        assert_eq!(prefs.default_renderer, "CLASSIC");
        assert_eq!(prefs.real_time_pitch_mode, live_pitch_mode::NORMAL);
        assert_eq!(prefs.recent_singers, vec!["a".to_string()]);
        assert!(prefs.mix_fx_user_presets[0].fx.enabled);
        assert_eq!(prefs.mix_fx_user_presets[0].fx.reverb_wet, 0.5);
        assert!(prefs.show_tips);
        assert_eq!(prefs.extra.get("UnknownField"), Some(&serde_json::json!(1)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn serialized_prefs_use_csharp_names() {
        let json = serde_json::to_string(&SerializablePreferences::default()).unwrap();

        assert!(json.starts_with(r#"{"MainWindowSize":{"Width":1200.0,"Height":650.0,"PositionX":null"#));
        assert!(json.contains(r#""VLabelerPath":"""#));
        assert!(json.contains(r#""PreferPortAudio":null"#));
        assert!(json.contains(r#""DiffSingerAutoSP":false,"DiffSingerAutoSPMs":40"#));
        assert!(!json.contains(r#""Theme""#));
        assert!(!json.contains(r#""DefaultSnapCurve""#));
    }

    /// The UtauV C# `SerializablePreferences` fields in declaration order.
    const CSHARP_KEYS: [&str; 151] = [
        "MainWindowSize", "PianorollWindowSize", "UndoLimit", "SingerSearchPaths", "PlaybackDevice", "PlaybackDeviceNumber", "PlaybackDeviceIndex",
        "ShowPrefs", "ShowTips", "ThemeName", "UiFontPath", "UiFontFamily", "UseUiFontForNotes", "PianoRollBackgroundImage", "PianoRollBackgroundOpacity",
        "NoteFontFamily", "ButtonCornerRadius", "NoteCornerRadius", "NoteOpacity", "NoteHighlightThickness", "UiCornerRadius", "DegreeStyle", "UseTrackColor",
        "UseTrackColorInPianoRoll", "TrackColorOpacity", "UseCustomSingerTheme", "ClearCacheOnQuit", "PreRender", "NumRenderThreads", "DefaultRenderer",
        "WorldlineR", "ExtendEndingPhonemes", "OnnxRunner", "OnnxGpu", "MergePhrasesSec", "GameBackend", "DiffSingerDepth", "DiffSingerSteps",
        "DiffSingerStepsVariance", "DiffSingerStepsPitch", "DiffSingerTensorCache", "DiffSingerVarianceLocalPitchPatch", "DiffSingerTakeLock",
        "DiffSingerLangCodeHide", "DiffSingerAutoSP", "DiffSingerAutoSPMs", "DiffSingerLocalRetaking", "DiffSingerShowRenderPhraseBoundaries",
        "ShowWaveformPhraseBoundaries", "DiffSingerMergeNearbyPhrases", "Metronome", "SkipRenderingMutedTracks", "ExperimentalCrossPitchBlend",
        "CrossPitchBlendMode", "Language", "SortingOrder", "RecentFiles", "SkipUpdate", "AdditionalSingerPath", "AdditionalResamplerPath",
        "InstallToAdditionalSingersPath", "LoadDeepFolderSinger", "PreferCommaSeparator", "ResamplerLogging", "RecentSingers", "FavoriteSingers",
        "SingerPhonemizers", "RecentPhonemizers", "AudioBackEnd", "UseSystemDefaultAudioDevice", "PlayPosMarkerMargin", "MetronomeVolume",
        "MetronomeHighFrequency", "MetronomeLowFrequency", "LockStartTime", "PlaybackAutoScroll", "PlaybackVerticalFollowMargin",
        "PlaybackVerticalFollowDamping", "PlaybackVerticalFollowMaxStep", "ReverseLogOrder", "ShowPortrait", "ShowIcon", "LipSyncEnabled",
        "LipSyncInterpolation", "ShowGhostNotes", "NoteHoverGlow", "ShowPlaybackVerticalFollow", "UseSingerFlyout", "ReduceAnimations",
        "LowPerformanceMode", "WindowsRenderBackend", "PlaybackUpdateRate", "ShowPlaybackNoteHighlight", "PlaybackHighlightFadeInPerSecond",
        "PlaybackHighlightFadeOutPerSecond", "ShowPlaybackNoteBounce", "PlaybackNoteBounceHeight", "PlaybackNoteBounceDuration", "ShowPlaybackNoteOrbit",
        "ShowPlaybackPortraitSpin", "ShowRainbowEffect", "EditTool", "PlayTone", "PlaySineWhenNoSinger", "RealTimePitchGeneration", "RealTimePitchMode",
        "ShowVibrato", "ShowPitch", "ShowFinalPitch", "ShowWaveform", "ShowPhoneme", "ShowPhonemePanel", "DiffSingerBarStyle", "PitchEditMode",
        "PitchEditDim", "ShowExpressions", "ShowPhonemizerTags", "ShowNoteParams", "DefaultResamplers", "DefaultWavtools", "LyricHelper",
        "LyricsHelperBrackets", "RenderStatusInTrackBar", "OtoEditor", "VLabelerPath", "SetParamPath", "Beta", "Channel", "RememberMid", "RememberUst",
        "RememberVsqx", "WinePath", "FfmpegPath", "UseWayland", "PhoneticAssistant", "RecentOpenSingerDirectory", "RecentOpenProjectDirectory",
        "LockUnselectedNotesPitch", "LockUnselectedNotesVibrato", "LockUnselectedNotesExpressions", "LyricLivePreview", "LyricApplySelectionOnly",
        "VoicebankPublishUseIgnore", "VoicebankPublishIgnores", "RecoveryPath", "Autosave", "AutosaveIntervalSec", "DetachPianoRoll",
        "MixFxApplyOnExportMixdown", "MixFxUserPresets", "PreferPortAudio",
    ];

    #[test]
    fn serialized_keys_follow_the_csharp_declaration_order() {
        let json = serde_json::to_string(&SerializablePreferences::default()).unwrap();
        let top_level: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&json).unwrap();

        let positions: Vec<usize> = CSHARP_KEYS.iter().map(|key| json.find(&format!(",\"{key}\":")).unwrap_or_else(|| json.find(&format!("{{\"{key}\":")).unwrap())).collect();

        assert!(positions.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(top_level.keys().filter(|k| !CSHARP_KEYS.contains(&k.as_str())).collect::<Vec<_>>(), vec!["UiScale"]);
    }

    #[test]
    fn new_utauv_fields_default_like_csharp() {
        let value = serde_json::to_value(SerializablePreferences::default()).unwrap();
        let expected: serde_json::Value = serde_json::from_str(r#"{
            "ThemeName": "Graphite", "PreferPortAudio": null,
            "PianoRollBackgroundImage": "", "PianoRollBackgroundOpacity": 0.5, "NoteFontFamily": "", "ButtonCornerRadius": 0.0, "NoteCornerRadius": 2.0,
            "NoteOpacity": 1.0, "NoteHighlightThickness": 1.0, "UiCornerRadius": 0.0, "UseTrackColorInPianoRoll": false, "TrackColorOpacity": 1.0,
            "UseCustomSingerTheme": true, "ExtendEndingPhonemes": false, "DiffSingerTakeLock": false, "DiffSingerAutoSP": false, "DiffSingerAutoSPMs": 40,
            "DiffSingerLocalRetaking": false, "DiffSingerShowRenderPhraseBoundaries": false, "ShowWaveformPhraseBoundaries": false,
            "ExperimentalCrossPitchBlend": false, "CrossPitchBlendMode": 0, "AdditionalResamplerPath": "", "PlaybackVerticalFollowMargin": 1.5,
            "PlaybackVerticalFollowDamping": 3.0, "PlaybackVerticalFollowMaxStep": 1.5, "LipSyncEnabled": true, "LipSyncInterpolation": false,
            "ShowPlaybackVerticalFollow": false, "UseSingerFlyout": false, "LowPerformanceMode": false, "WindowsRenderBackend": 0, "PlaybackUpdateRate": 66,
            "PlaybackHighlightFadeInPerSecond": 8.0, "PlaybackHighlightFadeOutPerSecond": 6.2, "PlaybackNoteBounceHeight": 12.0,
            "PlaybackNoteBounceDuration": 0.25, "ShowPlaybackNoteOrbit": false, "ShowPlaybackPortraitSpin": false, "ShowRainbowEffect": false,
            "ShowPhonemePanel": false, "DiffSingerBarStyle": false, "PitchEditMode": false, "PitchEditDim": 59.0, "FfmpegPath": "",
            "Autosave": "BackupFile", "AutosaveIntervalSec": 30
        }"#)
        .unwrap();

        for (key, want) in expected.as_object().unwrap() {
            assert_eq!(value.get(key), Some(want), "{key}");
        }
    }

    #[test]
    fn utauv_prefs_round_trip_keeps_unknown_keys_and_leaves_no_tmp() {
        let json = r#"{
  "ThemeName": "Graphite",
  "NoteCornerRadius": 4,
  "DiffSingerAutoSP": true,
  "Autosave": "SaveInPlace",
  "PreferPortAudio": null,
  "DefaultSnapCurve": false,
  "FutureSetting": { "Nested": [1, 2.5, "x", null, true], "Empty": {} },
  "FutureNumber": 0.1,
  "FutureBig": 18446744073709551615
}"#;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("prefs.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, json).unwrap();

        let (prefs, needs_save) = load_from(&path);
        write_to(&prefs, &path);

        assert!(!needs_save);
        assert!(prefs.diff_singer_auto_sp);
        assert_eq!(prefs.note_corner_radius, 4.0);
        assert_eq!(prefs.autosave, "SaveInPlace");
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"\xEF\xBB\xBF"));
        let written: serde_json::Value = serde_json::from_slice(&bytes[3..]).unwrap();
        let original: serde_json::Value = serde_json::from_str(json).unwrap();
        for key in ["DefaultSnapCurve", "FutureSetting", "FutureNumber", "FutureBig"] {
            assert_eq!(written.get(key), original.get(key), "{key}");
        }
        assert_eq!(written["DiffSingerAutoSP"], serde_json::json!(true));
        assert!(!path.with_file_name("prefs.json.tmp").exists());
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn write_creates_missing_folders() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a").join("b").join("prefs.json");

        write_to(&SerializablePreferences::default(), &path);

        assert!(path.is_file());
        assert!(!path.with_file_name("prefs.json.tmp").exists());
    }

    #[test]
    fn mix_fx_preset_round_trips_with_pascal_case_keys() {
        let preset = MixFxUserPreset { name: "p".into(), fx: UMixFx::default() };

        let json = serde_json::to_string(&preset).unwrap();
        let back: MixFxUserPreset = serde_json::from_str(&json).unwrap();

        assert!(json.contains(r#""EqMidFreq":3000.0"#));
        assert_eq!(back, preset);
    }
}
