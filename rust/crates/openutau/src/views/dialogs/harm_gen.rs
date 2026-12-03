//! UtauV's `HarmGenDialog` with `HarmGenViewModel`: the tracks to harmonise, the voices and
//! style, the key, the harmony rules, the voice ranges, note filtering, humanizing and lyrics.
//! OK hands the `HarmGenConfig` to the caller; Cancel closes without it.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    canvas, div, prelude::*, px, AnyElement, App, Bounds, Context, ElementInputHandler, EntityInputHandler, FocusHandle, FontWeight,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, ScrollHandle, SharedString, UTF16Selection, Window,
};
use openutau_core::api;
use openutau_core::ustx::{UPart, UProject};
use openutau_doc::editing::{detect_keys, harm_gen_default_ranges, style_names, HarmGenConfig, KeyMode};

use super::drop_down::{self, DropDown};
use super::message_box;
use super::text_box::{TextBox, TextBoxKey};
use super::widgets::{button, check_box, combo_box, label, row_label, slider, slider_value_at, BoundsCell, ClickHandler, Look, CONTROL_HEIGHT, FONT_SIZE};
use super::{DialogOptions, Placement};
use crate::theme::{with_opacity, UiFont};

const SIZE: (f32, f32) = (720.0, 620.0);
const MARGIN: f32 = 12.0;
const SPACING: f32 = 8.0;
const SPIN_WIDTH: f32 = 58.0;
/// The Fluent `TextBox` `MinWidth`, wider than the `Width="58"` of `TextBox.spin`.
const TEXT_BOX_MIN_WIDTH: f32 = 64.0;
const TRACKS_MAX_HEIGHT: f32 = 150.0;
const RANGE_NAME_WIDTH: f32 = 30.0;
const BUTTON_MIN_WIDTH: f32 = 90.0;
const SECTION_SIZE: f32 = 13.0;
const HINT_SIZE: f32 = 11.0;
const HINT_OPACITY: f32 = 0.72;
const READOUT_SIZE: f32 = 12.0;
const UNIT_OPACITY: f32 = 0.6;
const CHECK_SIZE: f32 = 20.0;
const LYRIC_MAX_LENGTH: usize = 64;

const KEY_NAMES: [&str; 12] = ["C", "C#/Db", "D", "D#/Eb", "E", "F", "F#/Gb", "G", "G#/Ab", "A", "A#/Bb", "B"];
const STYLE_KEYS: [&str; 4] =
    ["dialogs.harmgen.style.pop", "dialogs.harmgen.style.choir", "dialogs.harmgen.style.cinematic", "dialogs.harmgen.style.randomized"];
const WINDOW_KEYS: [&str; 3] = ["dialogs.harmgen.window.coarse", "dialogs.harmgen.window.medium", "dialogs.harmgen.window.fine"];

pub type OnFinish = Box<dyn FnOnce(HarmGenConfig, &mut Window, &mut App)>;

/// What the dialog reads of the project: each track's name and its notes' tones and durations.
pub struct Source {
    tracks: Vec<String>,
    notes: Vec<Vec<(i32, i32)>>,
}

impl Source {
    pub fn of(project: &UProject) -> Source {
        let mut notes = vec![Vec::new(); project.tracks.len()];
        for part in project.parts.iter().filter_map(UPart::as_voice) {
            if let Some(track) = notes.get_mut(part.track_no) {
                track.extend(part.notes.iter().map(|n| (n.tone, n.duration)));
            }
        }
        Source { tracks: project.tracks.iter().map(|t| t.track_name.clone()).collect(), notes }
    }
}

/// The view model's values, with `RefreshDefaultRanges` run on every change it is bound to.
struct Model {
    checked: Vec<bool>,
    num_voices: i32,
    style_index: usize,
    window_index: usize,
    phonemizer_index: usize,
    use_manual_key: bool,
    key_index: usize,
    mode_index: usize,
    allow_sus: bool,
    allow_sevenths: bool,
    avoid_crossing: bool,
    ranges_relative: bool,
    use_default_ranges: bool,
    voice_ranges: Vec<(i32, i32)>,
    density_min: i32,
    melisma_duration: i32,
    melisma_run: i32,
    humanize_timing: i32,
    humanize_velocity: i32,
    seed: i32,
    harmony_volume: f64,
    /// The original's Blank lyrics check box binds no property, so `BlankLyrics` stays false.
    blank_lyrics_box: bool,
    lyric_replacement: String,
}

impl Model {
    fn new(track_count: usize, default_track_no: usize) -> Model {
        let defaults = HarmGenConfig::default();
        let mut checked = vec![false; track_count];
        if let Some(track) = checked.get_mut(default_track_no) {
            *track = true;
        }
        let mut model = Model {
            checked,
            num_voices: defaults.num_voices,
            style_index: 0,
            window_index: defaults.window_size_index as usize,
            phonemizer_index: 0,
            use_manual_key: defaults.use_manual_key,
            key_index: 0,
            mode_index: 0,
            allow_sus: defaults.allow_sus,
            allow_sevenths: defaults.allow_sevenths,
            avoid_crossing: defaults.avoid_crossing,
            ranges_relative: defaults.ranges_relative,
            use_default_ranges: defaults.use_default_ranges,
            voice_ranges: Vec::new(),
            density_min: defaults.density_min_duration,
            melisma_duration: defaults.melisma_note_duration,
            melisma_run: defaults.melisma_run_len,
            humanize_timing: defaults.humanize_timing,
            humanize_velocity: defaults.humanize_velocity,
            seed: defaults.seed,
            harmony_volume: defaults.harmony_volume,
            blank_lyrics_box: false,
            lyric_replacement: String::new(),
        };
        model.refresh_default_ranges();
        model
    }

    fn selected_track_count(&self) -> usize {
        self.checked.iter().filter(|&&c| c).count()
    }

    fn can_generate(&self) -> bool {
        self.selected_track_count() > 0
    }

    fn voice_count(&self) -> usize {
        self.num_voices.clamp(1, 8) as usize
    }

    fn style_name(&self) -> &'static str {
        let names = style_names();
        names[self.style_index.min(names.len() - 1)]
    }

    fn set_num_voices(&mut self, value: i32) {
        self.num_voices = value;
        self.refresh_default_ranges();
    }

    fn set_style(&mut self, index: usize) {
        self.style_index = index;
        self.refresh_default_ranges();
    }

    fn set_ranges_relative(&mut self, value: bool) {
        self.ranges_relative = value;
        if !value && self.use_default_ranges {
            self.set_use_default_ranges(false);
        }
    }

    fn set_use_default_ranges(&mut self, value: bool) {
        self.use_default_ranges = value;
        self.refresh_default_ranges();
    }

    fn refresh_default_ranges(&mut self) {
        let count = self.voice_count();
        let ranges = harm_gen_default_ranges(self.style_name(), count, false);
        self.voice_ranges.truncate(count);
        for i in self.voice_ranges.len()..count {
            self.voice_ranges.push(ranges.get(i).copied().unwrap_or((0, 0)));
        }
        if self.use_default_ranges {
            for (i, range) in self.voice_ranges.iter_mut().enumerate() {
                *range = ranges.get(i).copied().unwrap_or((0, 0));
            }
        }
    }

    fn summary(&self, look: &Look) -> String {
        let tracks = self.selected_track_count();
        if tracks == 0 {
            return look.get("dialogs.harmgen.summary.none").to_string();
        }
        let voices = self.voice_count();
        format_args3(look.get("dialogs.harmgen.summary"), tracks, voices, tracks * voices)
    }

    fn detected_key_text(&self, source: &Source, look: &Look) -> String {
        if self.use_manual_key {
            return String::new();
        }
        let notes: Vec<(i32, i32)> =
            source.notes.iter().zip(&self.checked).filter(|(_, checked)| **checked).flat_map(|(notes, _)| notes.iter().copied()).collect();
        let ranked = if notes.is_empty() { Vec::new() } else { detect_keys(notes, 3) };
        let Some(best) = ranked.first() else {
            return look.get("dialogs.harmgen.key.detected.none").to_string();
        };
        let key = |index: i32| KEY_NAMES[index.clamp(0, 11) as usize];
        let mode = |mode: KeyMode| look.get(if mode == KeyMode::Minor { "dialogs.harmgen.key.mode.minor" } else { "dialogs.harmgen.key.mode.major" });
        let alternatives: Vec<String> =
            ranked.iter().skip(1).map(|e| format!("{} {} ({})", key(e.key_index), mode(e.mode), percent(e.confidence))).collect();
        let alternative_text = if alternatives.is_empty() { String::new() } else { format!(" · {}", alternatives.join(" / ")) };
        format!(
            "{} {} {} ({}){alternative_text}",
            look.get("dialogs.harmgen.key.detected"),
            key(best.key_index),
            mode(best.mode),
            percent(best.confidence)
        )
    }

    fn build_config(&self, phonemizers: &[api::PhonemizerFactory]) -> HarmGenConfig {
        let phonemizer = self.phonemizer_index.checked_sub(1).and_then(|i| phonemizers.get(i)).map(|f| f.id.clone());
        HarmGenConfig {
            track_indexes: self.checked.iter().enumerate().filter(|(_, c)| **c).map(|(i, _)| i as i32).collect(),
            num_voices: self.voice_count() as i32,
            style_name: self.style_name().to_string(),
            sustained_choir: false,
            window_size_index: self.window_index.min(2) as i32,
            use_manual_key: self.use_manual_key,
            manual_key_index: self.key_index.min(11) as i32,
            manual_mode: if self.mode_index == 1 { KeyMode::Minor } else { KeyMode::Major },
            allow_sus: self.allow_sus,
            allow_sevenths: self.allow_sevenths,
            avoid_crossing: self.avoid_crossing,
            ranges_relative: self.ranges_relative,
            use_default_ranges: self.use_default_ranges,
            voice_ranges: self.voice_ranges.clone(),
            density_min_duration: self.density_min.max(0),
            melisma_note_duration: self.melisma_duration.max(0),
            melisma_run_len: self.melisma_run.max(2),
            humanize_timing: self.humanize_timing.max(0),
            humanize_velocity: self.humanize_velocity.max(0),
            seed: self.seed,
            harmony_volume: self.harmony_volume,
            blank_lyrics: false,
            lyric_replacement: self.lyric_replacement.clone(),
            phonemizer_full_name: phonemizer,
            ..HarmGenConfig::default()
        }
    }
}

/// `string.Format` with `{0}`, `{1}` and `{2}`.
fn format_args3(format: &str, a: usize, b: usize, c: usize) -> String {
    format.replace("{0}", &a.to_string()).replace("{1}", &b.to_string()).replace("{2}", &c.to_string())
}

/// `{0:P0}` in en-US.
fn percent(value: f64) -> String {
    format!("{}%", (value * 100.0).round())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Field {
    NumVoices,
    DensityMin,
    MelismaDuration,
    MelismaRun,
    HumanizeTiming,
    HumanizeVelocity,
    Seed,
    HarmonyVolume,
    RangeMin(usize),
    RangeMax(usize),
    LyricReplacement,
}

impl Field {
    /// The bound slider's minimum, maximum and tick frequency.
    fn slider(self) -> Option<(f64, f64, f64)> {
        Some(match self {
            Field::NumVoices => (1.0, 8.0, 1.0),
            Field::DensityMin | Field::MelismaDuration => (0.0, 4800.0, 60.0),
            Field::MelismaRun => (2.0, 16.0, 1.0),
            Field::HumanizeTiming => (0.0, 120.0, 5.0),
            Field::HumanizeVelocity => (0.0, 60.0, 5.0),
            Field::HarmonyVolume => (-24.0, 6.0, 0.5),
            _ => return None,
        })
    }

    fn get(self, model: &Model) -> f64 {
        match self {
            Field::NumVoices => model.num_voices as f64,
            Field::DensityMin => model.density_min as f64,
            Field::MelismaDuration => model.melisma_duration as f64,
            Field::MelismaRun => model.melisma_run as f64,
            Field::HumanizeTiming => model.humanize_timing as f64,
            Field::HumanizeVelocity => model.humanize_velocity as f64,
            Field::Seed => model.seed as f64,
            Field::HarmonyVolume => model.harmony_volume,
            Field::RangeMin(i) => model.voice_ranges.get(i).map_or(0.0, |r| r.0 as f64),
            Field::RangeMax(i) => model.voice_ranges.get(i).map_or(0.0, |r| r.1 as f64),
            Field::LyricReplacement => 0.0,
        }
    }

    fn text(self, model: &Model) -> String {
        match self {
            Field::LyricReplacement => model.lyric_replacement.clone(),
            Field::HarmonyVolume => format!("{:.2}", model.harmony_volume),
            _ => (self.get(model) as i32).to_string(),
        }
    }

    /// Sets a parsed value as the binding would; text that is no number changes nothing.
    fn set(self, model: &mut Model, text: &str) -> bool {
        if self == Field::LyricReplacement {
            model.lyric_replacement = text.chars().take(LYRIC_MAX_LENGTH).collect();
            return true;
        }
        if self == Field::HarmonyVolume {
            return match text.trim().parse::<f64>() {
                Ok(value) if value.is_finite() => {
                    model.harmony_volume = value;
                    true
                }
                _ => false,
            };
        }
        let Ok(value) = text.trim().parse::<i32>() else {
            return false;
        };
        self.set_value(model, value as f64);
        true
    }

    fn set_value(self, model: &mut Model, value: f64) {
        let int = value as i32;
        match self {
            Field::NumVoices => model.set_num_voices(int),
            Field::DensityMin => model.density_min = int,
            Field::MelismaDuration => model.melisma_duration = int,
            Field::MelismaRun => model.melisma_run = int,
            Field::HumanizeTiming => model.humanize_timing = int,
            Field::HumanizeVelocity => model.humanize_velocity = int,
            Field::Seed => model.seed = int,
            Field::HarmonyVolume => model.harmony_volume = value,
            Field::RangeMin(i) => {
                if let Some(range) = model.voice_ranges.get_mut(i) {
                    range.0 = int;
                }
            }
            Field::RangeMax(i) => {
                if let Some(range) = model.voice_ranges.get_mut(i) {
                    range.1 = int;
                }
            }
            Field::LyricReplacement => {}
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Combo {
    Style,
    Window,
    Phonemizer,
    Key,
    Mode,
}

pub struct HarmGenDialog {
    look: Look,
    focus: FocusHandle,
    scroll: ScrollHandle,
    tracks_scroll: ScrollHandle,
    source: Source,
    phonemizers: Vec<api::PhonemizerFactory>,
    model: Model,
    editors: HashMap<Field, TextBox>,
    input: Option<Field>,
    input_bounds: HashMap<Field, BoundsCell>,
    slider_bounds: HashMap<Field, BoundsCell>,
    dragging: Option<Field>,
    combo_bounds: HashMap<Combo, BoundsCell>,
    open_combo: Option<Combo>,
    on_finish: Option<OnFinish>,
}

pub fn open(owner: &Window, cx: &mut App, look: Look, source: Source, default_track_no: usize, on_finish: OnFinish) {
    let options = DialogOptions { title: look.get("dialogs.harmgen.caption"), size: SIZE, resizable: false, placement: Placement::CenterOwner };
    super::open_dialog(owner, cx, options, move |window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus);
        let model = Model::new(source.tracks.len(), default_track_no);
        let mut dialog = HarmGenDialog {
            look,
            focus,
            scroll: ScrollHandle::new(),
            tracks_scroll: ScrollHandle::new(),
            source,
            phonemizers: api::all_factories(),
            model,
            editors: HashMap::new(),
            input: None,
            input_bounds: HashMap::new(),
            slider_bounds: HashMap::new(),
            dragging: None,
            combo_bounds: HashMap::new(),
            open_combo: None,
            on_finish: Some(on_finish),
        };
        dialog.reload_editors();
        dialog
    });
}

impl HarmGenDialog {
    fn fields(&self) -> Vec<Field> {
        let mut fields = vec![
            Field::NumVoices,
            Field::DensityMin,
            Field::MelismaDuration,
            Field::MelismaRun,
            Field::HumanizeTiming,
            Field::HumanizeVelocity,
            Field::Seed,
            Field::HarmonyVolume,
            Field::LyricReplacement,
        ];
        for i in 0..self.model.voice_ranges.len() {
            fields.extend([Field::RangeMin(i), Field::RangeMax(i)]);
        }
        fields
    }

    /// Every editor but the focused one shows its value.
    fn reload_editors(&mut self) {
        let count = self.model.voice_ranges.len();
        self.editors.retain(|field, _| !matches!(field, Field::RangeMin(i) | Field::RangeMax(i) if *i >= count));
        for field in self.fields() {
            if self.input != Some(field) {
                self.editors.entry(field).or_default().text = field.text(&self.model);
            }
        }
    }

    fn change(&mut self, edit: impl FnOnce(&mut Model), cx: &mut Context<Self>) {
        self.blur_input();
        self.open_combo = None;
        edit(&mut self.model);
        self.reload_editors();
        cx.notify();
    }

    fn blur_input(&mut self) {
        let Some(field) = self.input.take() else {
            return;
        };
        if let Some(editor) = self.editors.get_mut(&field) {
            editor.focused = false;
            editor.text = field.text(&self.model);
        }
    }

    fn focus_input(&mut self, field: Field, x: f32, window: &Window) {
        self.blur_input();
        self.open_combo = None;
        self.input = Some(field);
        let look = self.look;
        self.editors.entry(field).or_default().click(x, window, &look);
    }

    fn on_text_edited(&mut self, field: Field) {
        let text = self.editors.get(&field).map(|e| e.text.clone()).unwrap_or_default();
        if field.set(&mut self.model, &text) {
            self.reload_editors();
        }
    }

    fn drag_slider(&mut self, field: Field, x: Pixels, cx: &mut Context<Self>) {
        let Some((min, max, tick)) = field.slider() else {
            return;
        };
        let Some(value) = self.slider_bounds.get(&field).and_then(|probe| slider_value_at(probe, x, min, max, tick)) else {
            return;
        };
        if (field.get(&self.model) - value).abs() > f64::EPSILON {
            field.set_value(&mut self.model, value);
            self.reload_editors();
            cx.notify();
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.input else {
            return;
        };
        match self.editors.entry(field).or_default().key(event, cx) {
            TextBoxKey::Ignored => return,
            TextBoxKey::Edited => self.on_text_edited(field),
            TextBoxKey::Moved => {}
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn combo_items(&self, combo: Combo) -> (Vec<SharedString>, usize, bool) {
        let look = &self.look;
        let manual = self.model.use_manual_key;
        match combo {
            Combo::Style => (STYLE_KEYS.iter().map(|k| SharedString::from(look.get(k))).collect(), self.model.style_index, true),
            Combo::Window => (WINDOW_KEYS.iter().map(|k| SharedString::from(look.get(k))).collect(), self.model.window_index, true),
            Combo::Phonemizer => {
                let mut items = vec![SharedString::from(look.get("dialogs.harmgen.phonemizer.track"))];
                items.extend(self.phonemizers.iter().map(|f| SharedString::from(f.to_string())));
                (items, self.model.phonemizer_index, true)
            }
            Combo::Key => (KEY_NAMES.iter().map(|k| SharedString::from(*k)).collect(), self.model.key_index, manual),
            Combo::Mode => (
                ["dialogs.harmgen.key.mode.major", "dialogs.harmgen.key.mode.minor"].iter().map(|k| SharedString::from(look.get(k))).collect(),
                self.model.mode_index,
                manual,
            ),
        }
    }

    fn select(&mut self, combo: Combo, index: usize, cx: &mut Context<Self>) {
        self.change(
            |model| match combo {
                Combo::Style => model.set_style(index),
                Combo::Window => model.window_index = index,
                Combo::Phonemizer => model.phonemizer_index = index,
                Combo::Key => model.key_index = index,
                Combo::Mode => model.mode_index = index,
            },
            cx,
        );
    }

    fn drop_down(&self, window: &Window, cx: &mut Context<Self>) -> Option<DropDown> {
        let combo = self.open_combo?;
        let bounds = self.combo_bounds.get(&combo)?.get()?;
        let (items, selected, _) = self.combo_items(combo);
        let entity = cx.entity().downgrade();
        let on_select: Rc<dyn Fn(usize, &mut Window, &mut App)> = Rc::new(move |index, _, cx| {
            let _ = entity.update(cx, |this, cx| this.select(combo, index, cx));
        });
        let on_dismiss = drop_down::on_dismiss(cx, |this: &mut Self| this.open_combo = None);
        Some(drop_down::combo_list(window, bounds, items, Some(selected), drop_down::MAX_HEIGHT, self.look, on_select, on_dismiss))
    }

    /// `OnOkClicked`.
    fn ok(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.blur_input();
        if !self.model.can_generate() {
            let look = self.look;
            let (text, title) = (look.get("dialogs.harmgen.notracks"), look.get("dialogs.harmgen.caption"));
            message_box::show(window, cx, look, text, title, message_box::MessageBoxButtons::Ok, None, Box::new(|_, _| {}));
            return;
        }
        let config = self.model.build_config(&self.phonemizers);
        super::modal::release_owner(super::modal::native_handle(window));
        if let Some(on_finish) = self.on_finish.take() {
            on_finish(config, window, cx);
        }
        window.remove_window();
    }
}

impl EntityInputHandler for HarmGenDialog {
    fn text_for_range(&mut self, range: Range<usize>, adjusted: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        Some(self.editors.get(&self.input?)?.text_for_range_utf16(range, adjusted))
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(self.editors.get(&self.input?)?.selection_utf16())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.editors.get(&self.input?)?.marked_range_utf16()
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.input.and_then(|field| self.editors.get_mut(&field)) {
            editor.unmark_text();
        }
        cx.notify();
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.input else {
            return;
        };
        self.editors.entry(field).or_default().replace_text_in_range(range, text);
        self.on_text_edited(field);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.input else {
            return;
        };
        self.editors.entry(field).or_default().replace_and_mark_text_in_range(range, text, selected);
        self.on_text_edited(field);
        cx.notify();
    }

    fn bounds_for_range(&mut self, range: Range<usize>, element: Bounds<Pixels>, window: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let look = self.look;
        Some(self.editors.get(&self.input?)?.bounds_for_range_utf16(range, element, window, &look))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

impl HarmGenDialog {
    fn section(&self, key: &'static str) -> gpui::Div {
        label(self.look.get(key), SECTION_SIZE, self.look.theme.foreground).font_weight(FontWeight::SEMIBOLD).mt(px(2.0))
    }

    fn hint(&self, key: &'static str) -> gpui::Div {
        div()
            .w_full()
            .mt(px(1.0))
            .text_size(px(HINT_SIZE))
            .text_color(with_opacity(self.look.theme.foreground, HINT_OPACITY))
            .child(self.look.get(key))
    }

    fn readout(&self, text: String) -> gpui::Div {
        div().text_size(px(READOUT_SIZE)).font_weight(FontWeight::SEMIBOLD).text_color(self.look.theme.foreground).child(text)
    }

    fn card(&self) -> gpui::Div {
        div().w_full().mt(px(4.0)).px(px(10.0)).py(px(8.0)).border_1().border_color(self.look.border()).rounded(px(4.0)).flex().flex_col()
    }

    fn check(&self, id: impl Into<SharedString>, text: impl Into<SharedString>, checked: bool, enabled: bool, on_click: ClickHandler) -> AnyElement {
        let theme = self.look.theme;
        let color = if enabled { theme.foreground } else { theme.foreground_disabled };
        let id: SharedString = id.into();
        let mut row = div()
            .id(SharedString::from(format!("{id}-row")))
            .flex()
            .items_start()
            .min_h(px(CHECK_SIZE))
            .child(check_box(id, checked, &self.look, Box::new(|_, _, _| {})))
            .child(div().pl(px(8.0)).child(row_label(text.into(), FONT_SIZE, color, CHECK_SIZE)));
        if enabled {
            row = row.cursor_pointer().on_click(on_click);
        }
        row.into_any_element()
    }

    fn toggle(&self, cx: &mut Context<Self>, edit: impl Fn(&mut Model) + 'static) -> ClickHandler {
        Box::new(cx.listener(move |this, _, _, cx| this.change(&edit, cx)))
    }

    fn text_box(&self, field: Field, enabled: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(text_box) = self.editors.get(&field) else {
            return div().into_any_element();
        };
        let probe = self.input_bounds.get(&field).cloned().unwrap_or_default();
        let mut element = div()
            .id(SharedString::from(format!("{field:?}")))
            .relative()
            .w_full()
            .child(text_box.render_enabled(window, &self.look, enabled))
            .child(super::widgets::bounds_probe(probe.clone()));
        if !enabled {
            return element.into_any_element();
        }
        element = element.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let left = probe.get().map_or(0.0, |bounds| f32::from(bounds.origin.x));
                this.focus_input(field, f32::from(event.position.x) - left, window);
                cx.notify();
            }),
        );
        if self.input == Some(field) {
            let entity = cx.entity();
            let focus = self.focus.clone();
            element = element.child(
                canvas(|_, _, _| {}, move |bounds, _, window, cx| window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx))
                    .absolute()
                    .size_full(),
            );
        }
        element.into_any_element()
    }

    /// A `TextBox.spin` in its 58 px column; the box keeps the Fluent minimum width, centred.
    fn spin(&self, field: Field, enabled: bool, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let overhang = (TEXT_BOX_MIN_WIDTH - SPIN_WIDTH) / 2.0;
        div()
            .relative()
            .flex_none()
            .w(px(SPIN_WIDTH))
            .h(px(CONTROL_HEIGHT))
            .child(div().absolute().left(px(-overhang)).w(px(TEXT_BOX_MIN_WIDTH)).child(self.text_box(field, enabled, window, cx)))
    }

    fn slider(&self, field: Field, cx: &mut Context<Self>) -> AnyElement {
        let (min, max, _) = field.slider().unwrap_or((0.0, 1.0, 1.0));
        let probe = self.slider_bounds.get(&field).cloned().unwrap_or_default();
        div()
            .id(SharedString::from(format!("slider-{field:?}")))
            .flex_1()
            .child(slider(field.get(&self.model), min, max, &self.look, probe))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.blur_input();
                    this.open_combo = None;
                    this.dragging = Some(field);
                    this.drag_slider(field, event.position.x, cx);
                }),
            )
            .into_any_element()
    }

    /// `ColumnDefinitions="Auto,58,8,Auto,*"`: label, editor, slider and the unit at the right.
    fn fader_row(&self, key: &'static str, field: Field, unit: Option<String>, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let theme = self.look.theme;
        let mut row = div()
            .flex()
            .items_center()
            .w_full()
            .mt(px(6.0))
            .child(div().pr(px(8.0)).child(label(self.look.get(key), FONT_SIZE, theme.foreground)))
            .child(self.spin(field, true, window, cx))
            .child(div().w(px(8.0)).flex_none())
            .child(self.slider(field, cx));
        if let Some(unit) = unit {
            row = row.child(div().pl(px(8.0)).child(label(unit, FONT_SIZE, with_opacity(theme.foreground, UNIT_OPACITY))));
        }
        row
    }

    fn combo(&self, combo: Combo, cx: &mut Context<Self>) -> AnyElement {
        let (items, selected, enabled) = self.combo_items(combo);
        let text = items.get(selected).map(|item| item.to_string()).unwrap_or_default();
        let probe = self.combo_bounds.get(&combo).cloned().unwrap_or_default();
        let on_click: ClickHandler = Box::new(cx.listener(move |this, _, _, cx| {
            this.blur_input();
            this.open_combo = if this.open_combo == Some(combo) { None } else { Some(combo) };
            cx.notify();
        }));
        div().flex_1().child(combo_box(SharedString::from(format!("{combo:?}")), &text, enabled, &self.look, probe, on_click)).into_any_element()
    }

    /// `ColumnDefinitions="Auto,*"`: a label and a stretched combo box.
    fn combo_row(&self, key: &'static str, combo: Combo, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .items_center()
            .w_full()
            .mt(px(6.0))
            .child(div().pr(px(8.0)).child(label(self.look.get(key), FONT_SIZE, self.look.theme.foreground)))
            .child(self.combo(combo, cx))
    }

    fn link(&self, id: &'static str, key: &'static str, checked: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.look.theme;
        div()
            .id(id)
            .px(px(6.0))
            .py(px(2.0))
            .cursor_pointer()
            .hover(move |style| style.bg(theme.button_background_pointer_over))
            .child(label(self.look.get(key), HINT_SIZE, theme.foreground))
            .on_click(cx.listener(move |this, _, _, cx| this.change(|model| model.checked.iter_mut().for_each(|c| *c = checked), cx)))
            .into_any_element()
    }

    fn tracks_section(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut list = div().flex().flex_col();
        for (index, name) in self.source.tracks.iter().enumerate() {
            let checked = self.model.checked[index];
            let on_click = self.toggle(cx, move |model| model.checked[index] = !model.checked[index]);
            list = list.child(div().my(px(1.0)).child(self.check(format!("track-{index}"), format!("{}: {name}", index + 1), checked, true, on_click)));
        }
        let links = div()
            .flex()
            .gap(px(4.0))
            .mb(px(4.0))
            .child(self.link("tracks-all", "dialogs.harmgen.tracks.all", true, cx))
            .child(self.link("tracks-none", "dialogs.harmgen.tracks.none", false, cx));
        let tracks = div().id("harmgen-tracks").max_h(px(TRACKS_MAX_HEIGHT)).overflow_y_scroll().track_scroll(&self.tracks_scroll).child(list);
        div()
            .flex()
            .flex_col()
            .child(self.section("dialogs.harmgen.tracks"))
            .child(self.hint("dialogs.harmgen.tracks.hint"))
            .child(self.card().child(links).child(tracks))
    }

    fn voices_section(&self, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .child(self.section("dialogs.harmgen.voices"))
            .child(self.fader_row("dialogs.harmgen.voices.count", Field::NumVoices, Some(self.model.num_voices.to_string()), window, cx))
            .child(self.combo_row("dialogs.harmgen.style", Combo::Style, cx))
            .child(self.combo_row("dialogs.harmgen.window", Combo::Window, cx))
            .child(self.combo_row("dialogs.harmgen.phonemizer", Combo::Phonemizer, cx))
            .child(self.hint("dialogs.harmgen.window.hint").mt(px(6.0)))
    }

    fn key_section(&self, cx: &mut Context<Self>) -> gpui::Div {
        let look = &self.look;
        let manual = self.model.use_manual_key;
        let enabled_color = if manual { look.theme.foreground } else { look.theme.foreground_disabled };
        let label_cell = |key: &'static str| div().pr(px(8.0)).child(label(look.get(key), FONT_SIZE, enabled_color));
        let combos = div()
            .flex()
            .items_center()
            .w_full()
            .mt(px(6.0))
            .child(label_cell("dialogs.harmgen.key.tonic"))
            .child(self.combo(Combo::Key, cx))
            .child(label_cell("dialogs.harmgen.key.mode"))
            .child(self.combo(Combo::Mode, cx));
        let toggle = self.toggle(cx, |model| model.use_manual_key = !model.use_manual_key);
        let mut card = self.card().child(self.check("manual-key", look.get("dialogs.harmgen.key.manual"), manual, true, toggle)).child(combos);
        if !manual {
            card = card.child(self.readout(self.model.detected_key_text(&self.source, look)).mt(px(8.0)));
        }
        div().flex().flex_col().child(self.section("dialogs.harmgen.key")).child(card.child(self.hint("dialogs.harmgen.key.hint").mt(px(6.0))))
    }

    fn behaviour_section(&self, cx: &mut Context<Self>) -> gpui::Div {
        let look = &self.look;
        let m = &self.model;
        let sus = self.toggle(cx, |model| model.allow_sus = !model.allow_sus);
        let sevenths = self.toggle(cx, |model| model.allow_sevenths = !model.allow_sevenths);
        let crossing = self.toggle(cx, |model| model.avoid_crossing = !model.avoid_crossing);
        let relative = self.toggle(cx, |model| model.set_ranges_relative(!model.ranges_relative));
        let card = self
            .card()
            .child(self.check("sus", look.get("dialogs.harmgen.sus"), m.allow_sus, true, sus))
            .child(div().mt(px(4.0)).child(self.check("sevenths", look.get("dialogs.harmgen.sevenths"), m.allow_sevenths, true, sevenths)))
            .child(div().mt(px(4.0)).child(self.check("crossing", look.get("dialogs.harmgen.crossing"), m.avoid_crossing, true, crossing)))
            .child(div().mt(px(4.0)).child(self.check("relative", look.get("dialogs.harmgen.relative"), m.ranges_relative, true, relative)))
            .child(self.hint("dialogs.harmgen.relative.hint").pl(px(24.0)).mt(px(2.0)));
        div().flex().flex_col().child(self.section("dialogs.harmgen.behaviour")).child(card)
    }

    fn ranges_section(&self, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let look = &self.look;
        let editable = !self.model.use_default_ranges;
        let color = if editable { look.theme.foreground } else { look.theme.foreground_disabled };
        let cell = |width: f32| div().flex_none().w(px(width));
        let centered_label = |key: &'static str| cell(SPIN_WIDTH).flex().justify_center().child(label(look.get(key), FONT_SIZE, color));
        let mut rows = div().flex().flex_col().gap(px(4.0)).child(
            div()
                .flex()
                .child(cell(RANGE_NAME_WIDTH).child(label(look.get("dialogs.harmgen.ranges.voice"), FONT_SIZE, color)))
                .child(centered_label("dialogs.harmgen.ranges.min"))
                .child(cell(8.0))
                .child(centered_label("dialogs.harmgen.ranges.max")),
        );
        for i in 0..self.model.voice_ranges.len() {
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .child(cell(RANGE_NAME_WIDTH).child(label(format!("V{}", i + 1), FONT_SIZE, color)))
                    .child(self.spin(Field::RangeMin(i), editable, window, cx))
                    .child(cell(8.0))
                    .child(self.spin(Field::RangeMax(i), editable, window, cx)),
            );
        }
        let toggle = self.toggle(cx, |model| model.set_use_default_ranges(!model.use_default_ranges));
        div()
            .flex()
            .flex_col()
            .child(self.section("dialogs.harmgen.ranges"))
            .child(div().mt(px(4.0)).child(self.check("default-ranges", look.get("dialogs.harmgen.ranges.default"), !editable, true, toggle)))
            .child(self.hint("dialogs.harmgen.ranges.hint"))
            .child(self.card().child(rows))
    }

    fn filter_section(&self, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let ticks = || Some(self.look.get("dialogs.harmgen.unit.ticks").to_string());
        div()
            .flex()
            .flex_col()
            .child(self.section("dialogs.harmgen.filter"))
            .child(self.fader_row("dialogs.harmgen.minduration", Field::DensityMin, ticks(), window, cx))
            .child(self.fader_row("dialogs.harmgen.melismaduration", Field::MelismaDuration, ticks(), window, cx))
            .child(self.fader_row("dialogs.harmgen.melismarun", Field::MelismaRun, Some(self.look.get("dialogs.harmgen.unit.notes").to_string()), window, cx))
            .child(self.hint("dialogs.harmgen.filter.hint").mt(px(6.0)))
    }

    fn humanize_section(&self, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let look = &self.look;
        let seed = div()
            .flex()
            .items_center()
            .w_full()
            .mt(px(6.0))
            .child(div().pr(px(8.0)).child(label(look.get("dialogs.harmgen.seed"), FONT_SIZE, look.theme.foreground)))
            .child(self.spin(Field::Seed, true, window, cx))
            .child(div().w(px(8.0)).flex_none())
            .child(div().flex_1().child(self.hint("dialogs.harmgen.seed.hint")));
        div()
            .flex()
            .flex_col()
            .child(self.section("dialogs.harmgen.humanize"))
            .child(self.fader_row("dialogs.harmgen.humanize.timing", Field::HumanizeTiming, Some(look.get("dialogs.harmgen.unit.ticks").to_string()), window, cx))
            .child(self.fader_row("dialogs.harmgen.humanize.velocity", Field::HumanizeVelocity, None, window, cx))
            .child(seed)
            .child(self.fader_row("dialogs.harmgen.volume", Field::HarmonyVolume, Some(look.get("dialogs.harmgen.unit.db").to_string()), window, cx))
    }

    fn lyrics_section(&self, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let look = &self.look;
        let blank = self.toggle(cx, |model| model.blank_lyrics_box = !model.blank_lyrics_box);
        let row = div()
            .flex()
            .items_center()
            .w_full()
            .mt(px(6.0))
            .child(div().flex_1().child(self.check("blank-lyrics", look.get("dialogs.harmgen.lyrics.blank"), self.model.blank_lyrics_box, true, blank)))
            .child(div().pr(px(8.0)).child(label(look.get("dialogs.harmgen.lyrics.replacement"), FONT_SIZE, look.theme.foreground)))
            .child(div().flex_1().child(self.text_box(Field::LyricReplacement, true, window, cx)));
        div()
            .flex()
            .flex_col()
            .child(self.section("dialogs.harmgen.lyrics"))
            .child(row)
            .child(self.hint("dialogs.harmgen.lyrics.hint").mt(px(6.0)))
    }
}

impl Render for HarmGenDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for field in self.fields() {
            self.input_bounds.entry(field).or_default();
            if field.slider().is_some() {
                self.slider_bounds.entry(field).or_default();
            }
        }
        for combo in [Combo::Style, Combo::Window, Combo::Phonemizer, Combo::Key, Combo::Mode] {
            self.combo_bounds.entry(combo).or_default();
        }
        let drop_down = self.drop_down(window, cx);
        drop_down::sync(window, cx, drop_down);

        let look = self.look;
        let theme = look.theme;
        let content = div()
            .id("harmgen-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(SPACING))
                    .child(self.tracks_section(cx))
                    .child(self.voices_section(window, cx))
                    .child(self.key_section(cx))
                    .child(self.behaviour_section(cx))
                    .child(self.ranges_section(window, cx))
                    .child(self.filter_section(window, cx))
                    .child(self.humanize_section(window, cx))
                    .child(self.lyrics_section(window, cx)),
            );
        let cancel = button("cancel", look.get("dialogs.harmgen.cancel"), true, &look, Box::new(|_, window, _| super::close(window)))
            .min_w(px(BUTTON_MIN_WIDTH))
            .ml(px(8.0));
        let ok = button("ok", look.get("button.ok"), self.model.can_generate(), &look, Box::new(cx.listener(|this, _, window, cx| this.ok(window, cx))))
            .min_w(px(BUTTON_MIN_WIDTH))
            .ml(px(8.0));
        let bottom = div()
            .flex_none()
            .flex()
            .items_center()
            .mt(px(MARGIN))
            .pt(px(10.0))
            .border_t_1()
            .border_color(look.border())
            .child(div().flex_1().child(self.readout(self.model.summary(&look))))
            .child(cancel)
            .child(ok);
        div()
            .id("harmgen")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .relative()
            .size_full()
            .p(px(MARGIN))
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .ui_font(look.family)
            .text_size(px(FONT_SIZE))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.blur_input();
                    this.open_combo = None;
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if let Some(field) = this.dragging {
                    if event.pressed_button == Some(MouseButton::Left) {
                        this.drag_slider(field, event.position.x, cx);
                    } else {
                        this.dragging = None;
                    }
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.dragging = None))
            .child(content)
            .child(super::widgets::scroll_indicator(self.scroll.clone()))
            .child(bottom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Strings;
    use crate::theme::Theme;

    fn look() -> Look {
        Look { theme: Theme::for_theme_name("Light"), strings: Strings::new("en-US"), family: "Segoe UI" }
    }

    fn source(notes: Vec<Vec<(i32, i32)>>) -> Source {
        Source { tracks: (0..notes.len()).map(|i| format!("Track{}", i + 1)).collect(), notes }
    }

    #[test]
    fn the_dialog_starts_with_the_view_model_defaults_and_the_part_track_checked() {
        let model = Model::new(3, 1);

        assert_eq!(model.checked, vec![false, true, false]);
        assert_eq!(model.num_voices, 2);
        assert_eq!(model.window_index, 1);
        assert_eq!(model.melisma_run, 4);
        assert_eq!(model.harmony_volume, -5.0);
        assert!(model.allow_sus && model.allow_sevenths && model.avoid_crossing && model.ranges_relative && model.use_default_ranges);
        assert_eq!(model.voice_ranges, vec![(-8, -3), (3, 8)]);
    }

    #[test]
    fn more_voices_take_the_style_ranges_then_the_wider_ones() {
        let mut model = Model::new(1, 0);

        model.set_style(2);
        model.set_num_voices(6);

        assert_eq!(model.style_name(), "Cinematic");
        assert_eq!(model.voice_ranges, vec![(-12, -5), (7, 14), (12, 19), (-19, -12), (-21, -14), (17, 23)]);
    }

    #[test]
    fn hand_edited_ranges_survive_a_style_change_and_absolute_ranges_turn_off_the_defaults() {
        let mut model = Model::new(1, 0);
        model.set_ranges_relative(false);
        assert!(!model.use_default_ranges);
        Field::RangeMin(0).set(&mut model, "60");

        model.set_style(1);

        assert_eq!(model.voice_ranges[0], (60, -3));
    }

    #[test]
    fn the_config_clamps_like_build_config_and_never_blanks_lyrics() {
        let mut model = Model::new(2, 0);
        model.checked = vec![true, true];
        model.num_voices = 12;
        model.melisma_run = 0;
        model.density_min = -5;
        model.mode_index = 1;
        model.blank_lyrics_box = true;

        let config = model.build_config(&[]);

        assert_eq!(config.track_indexes, vec![0, 1]);
        assert_eq!(config.num_voices, 8);
        assert_eq!(config.melisma_run_len, 2);
        assert_eq!(config.density_min_duration, 0);
        assert_eq!(config.manual_mode, KeyMode::Minor);
        assert!(!config.blank_lyrics);
        assert_eq!(config.phonemizer_full_name, None);
        assert_eq!(config.style_name, "Pop");
    }

    #[test]
    fn the_summary_counts_the_new_tracks() {
        let look = look();
        let mut model = Model::new(2, 0);
        model.checked = vec![true, true];
        model.set_num_voices(3);

        assert_eq!(model.summary(&look), "2 track(s) x 3 voice(s) = 6 new track(s)");
        model.checked = vec![false, false];
        assert_eq!(model.summary(&look), look.get("dialogs.harmgen.summary.none"));
        assert!(!model.can_generate());
    }

    #[test]
    fn the_detected_key_reads_the_checked_tracks() {
        let look = look();
        let profile = [635, 223, 348, 233, 438, 409, 252, 378, 214, 404, 200, 350];
        let c_major: Vec<(i32, i32)> = profile.iter().enumerate().map(|(pc, &duration)| (60 + pc as i32, duration)).collect();
        let model = Model::new(2, 0);

        let text = model.detected_key_text(&source(vec![c_major, Vec::new()]), &look);
        assert!(text.starts_with("Detected: C Major ("), "{text}");
        let empty = Model::new(2, 1).detected_key_text(&source(vec![vec![(60, 480)], Vec::new()]), &look);
        assert_eq!(empty, look.get("dialogs.harmgen.key.detected.none"));
    }

    #[test]
    fn editors_parse_like_their_bindings() {
        let mut model = Model::new(1, 0);

        assert!(!Field::NumVoices.set(&mut model, "x"));
        assert!(Field::NumVoices.set(&mut model, "4"));
        assert_eq!(model.voice_ranges.len(), 4);
        assert!(Field::HarmonyVolume.set(&mut model, "-3.5"));
        assert_eq!(Field::HarmonyVolume.text(&model), "-3.50");
        Field::LyricReplacement.set(&mut model, &"a".repeat(70));
        assert_eq!(model.lyric_replacement.len(), LYRIC_MAX_LENGTH);
    }
}
