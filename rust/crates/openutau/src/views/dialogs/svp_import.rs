//! `SvpImportDialog`: what to import from SVP files. The check boxes edit the options the main
//! window keeps, so they carry over to the next import even when cancelled. OK or Enter calls
//! `on_confirm`; Cancel or Escape closes without importing.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{div, prelude::*, px, App, Context, FocusHandle, KeyDownEvent, Window};
use openutau_formats::svp::SvpImportOptions;

use super::widgets::{button, check_box, label, text_line_height, ClickHandler, Look, CONTROL_HEIGHT};
use super::{DialogOptions, Placement};
use crate::theme::UiFont;

const WIDTH: f32 = 320.0;
const MARGIN: f32 = 10.0;
const SPACING: f32 = 4.0;
const TEXT_SIZE: f32 = 14.0;
const MESSAGE_MARGIN_BOTTOM: f32 = 6.0;
const ROW_HEIGHT: f32 = 25.0;
const CHECK_LABEL_GAP: f32 = 6.0;
const BUTTON_WIDTH: f32 = 100.0;
const BUTTON_GAP: f32 = 10.0;
const BUTTONS_MARGIN_TOP: f32 = 10.0;
/// The `Margin="0,4"` of the Button style.
const BUTTON_MARGIN_Y: f32 = 4.0;

const ROWS: [&str; 11] = [
    "dialogs.svpimport.pitch",
    "dialogs.svpimport.dynamics",
    "dialogs.svpimport.tension",
    "dialogs.svpimport.breathiness",
    "dialogs.svpimport.gender",
    "dialogs.svpimport.voicing",
    "dialogs.svpimport.toneshift",
    "dialogs.svpimport.mouthopening",
    "dialogs.svpimport.vocalmodes",
    "dialogs.svpimport.phonemehints",
    "dialogs.svpimport.vibrato",
];

pub type OnConfirm = Box<dyn FnOnce(SvpImportOptions, &mut Window, &mut App)>;

pub struct SvpImportDialog {
    look: Look,
    focus: FocusHandle,
    options: Rc<RefCell<SvpImportOptions>>,
    on_confirm: Option<OnConfirm>,
}

/// The option of the row `index` of the grid.
fn field(options: &mut SvpImportOptions, index: usize) -> &mut bool {
    match index {
        0 => &mut options.pitch,
        1 => &mut options.dynamics,
        2 => &mut options.tension,
        3 => &mut options.breathiness,
        4 => &mut options.gender,
        5 => &mut options.voicing,
        6 => &mut options.tone_shift,
        7 => &mut options.mouth_opening,
        8 => &mut options.vocal_modes,
        9 => &mut options.phoneme_hints,
        _ => &mut options.vibrato,
    }
}

/// `SizeToContent="Height"`.
fn content_height(look: &Look) -> f32 {
    let message = text_line_height(look.get("dialogs.svpimport.message"), TEXT_SIZE) + MESSAGE_MARGIN_BOTTOM;
    let grid = ROWS.len() as f32 * ROW_HEIGHT;
    let buttons = BUTTONS_MARGIN_TOP + CONTROL_HEIGHT + 2.0 * BUTTON_MARGIN_Y;
    2.0 * MARGIN + message + SPACING + grid + SPACING + buttons
}

pub fn open(owner: &Window, cx: &mut App, look: Look, options: Rc<RefCell<SvpImportOptions>>, on_confirm: OnConfirm) {
    let size = (WIDTH, content_height(&look));
    let dialog = DialogOptions { title: look.get("dialogs.svpimport.caption"), size, resizable: false, placement: Placement::CenterOwner };
    super::open_dialog(owner, cx, dialog, move |window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus);
        SvpImportDialog { look, focus, options, on_confirm: Some(on_confirm) }
    });
}

impl SvpImportDialog {
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        super::modal::release_owner(super::modal::native_handle(window));
        if let Some(on_confirm) = self.on_confirm.take() {
            on_confirm(self.options.borrow().clone(), window, cx);
        }
        window.remove_window();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => super::close(window),
            "enter" => self.confirm(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let checked = *field(&mut self.options.borrow_mut(), index);
        let on_click: ClickHandler = Box::new(cx.listener(move |this, _, _, cx| {
            let mut options = this.options.borrow_mut();
            let value = field(&mut options, index);
            *value = !*value;
            cx.notify();
        }));
        let text = self.look.get(ROWS[index]);
        div()
            .flex()
            .items_center()
            .h(px(ROW_HEIGHT))
            .child(check_box(format!("svp-option-{index}"), checked, &self.look, on_click))
            .child(label(text, TEXT_SIZE, self.look.theme.foreground).ml(px(CHECK_LABEL_GAP)))
    }
}

impl Render for SvpImportDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.look;
        let theme = look.theme;
        let rows: Vec<_> = (0..ROWS.len()).map(|index| self.row(index, cx)).collect();
        let ok: ClickHandler = Box::new(cx.listener(|this, _, window, cx| this.confirm(window, cx)));
        let cancel: ClickHandler = Box::new(|_, window, _| super::close(window));
        let buttons = div()
            .mt(px(BUTTONS_MARGIN_TOP))
            .flex()
            .justify_center()
            .gap(px(BUTTON_GAP))
            .child(button("ok", look.get("button.ok"), true, &look, ok).w(px(BUTTON_WIDTH)).my(px(BUTTON_MARGIN_Y)))
            .child(button("cancel", look.get("button.cancel"), true, &look, cancel).w(px(BUTTON_WIDTH)).my(px(BUTTON_MARGIN_Y)));
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .ui_font(look.family)
            .p(px(MARGIN))
            .flex()
            .flex_col()
            .gap(px(SPACING))
            .child(label(look.get("dialogs.svpimport.message"), TEXT_SIZE, theme.foreground).mb(px(MESSAGE_MARGIN_BOTTOM)))
            .child(div().flex().flex_col().children(rows))
            .child(buttons)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_row_toggles_its_own_option() {
        for index in 0..ROWS.len() {
            let mut options = SvpImportOptions::default();
            *field(&mut options, index) = false;
            let off = (0..ROWS.len()).filter(|&i| !*field(&mut options, i)).collect::<Vec<_>>();
            assert_eq!(off, vec![index]);
        }
    }
}
