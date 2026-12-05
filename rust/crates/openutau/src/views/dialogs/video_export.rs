//! `VideoExportDialog`: the resolution and frame rate of the video. OK calls `on_confirm` with
//! `ResolutionIndex` and `FpsIndex`; Cancel closes.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, Context, FocusHandle, KeyDownEvent, SharedString, Window};

use super::drop_down::{self, DropDown};
use super::widgets::{button, combo_box, label, row_label, BoundsCell, ClickHandler, Look, CONTROL_HEIGHT, FONT_SIZE};
use super::{DialogOptions, Placement};
use crate::theme::UiFont;

const SIZE: (f32, f32) = (400.0, 250.0);
const MARGIN: f32 = 15.0;
const SPACING: f32 = 10.0;
const TITLE_SIZE: f32 = 18.0;
const LABEL_GAP: f32 = 10.0;
const BUTTON_WIDTH: f32 = 80.0;

const RESOLUTIONS: [&str; 3] = ["videoexport.resolution.half", "videoexport.resolution.1x", "videoexport.resolution.2x"];
const FPS: [&str; 3] = ["30", "60", "144"];

pub type OnConfirm = Box<dyn FnOnce(usize, usize, &mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Combo {
    Resolution,
    Fps,
}

pub struct VideoExportDialog {
    look: Look,
    focus: FocusHandle,
    resolution_index: usize,
    fps_index: usize,
    popup: Option<Combo>,
    probes: [BoundsCell; 2],
    on_confirm: Option<OnConfirm>,
}

pub fn open(owner: &Window, cx: &mut App, look: Look, on_confirm: OnConfirm) {
    let options = DialogOptions { title: look.get("videoexport.title"), size: SIZE, resizable: false, placement: Placement::CenterOwner };
    super::open_dialog(owner, cx, options, move |window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus);
        VideoExportDialog {
            look,
            focus,
            resolution_index: 1,
            fps_index: 1,
            popup: None,
            probes: Default::default(),
            on_confirm: Some(on_confirm),
        }
    });
}

impl VideoExportDialog {
    fn items(&self, combo: Combo) -> Vec<SharedString> {
        match combo {
            Combo::Resolution => RESOLUTIONS.iter().map(|key| SharedString::from(self.look.get(key))).collect(),
            Combo::Fps => FPS.iter().map(|fps| SharedString::from(*fps)).collect(),
        }
    }

    fn index(&mut self, combo: Combo) -> &mut usize {
        match combo {
            Combo::Resolution => &mut self.resolution_index,
            Combo::Fps => &mut self.fps_index,
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        super::modal::release_owner(super::modal::native_handle(window));
        if let Some(on_confirm) = self.on_confirm.take() {
            on_confirm(self.resolution_index, self.fps_index, window, cx);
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

    fn render_combo(&mut self, combo: Combo, cx: &mut Context<Self>) -> impl IntoElement {
        let index = *self.index(combo);
        let text = self.items(combo)[index].clone();
        let on_click: ClickHandler = Box::new(cx.listener(move |this, _, _, cx| {
            this.popup = if this.popup == Some(combo) { None } else { Some(combo) };
            cx.notify();
        }));
        let id = match combo {
            Combo::Resolution => "video-resolution",
            Combo::Fps => "video-fps",
        };
        combo_box(id, &text, true, &self.look, self.probes[combo as usize].clone(), on_click).flex_1()
    }

    fn drop_down(&self, window: &Window, cx: &mut Context<Self>) -> Option<DropDown> {
        let combo = self.popup?;
        let bounds = self.probes[combo as usize].get()?;
        let selected = match combo {
            Combo::Resolution => self.resolution_index,
            Combo::Fps => self.fps_index,
        };
        let entity = cx.entity().downgrade();
        let on_select: Rc<dyn Fn(usize, &mut Window, &mut App)> = Rc::new(move |index, _, cx| {
            let _ = entity.update(cx, |this, cx| {
                *this.index(combo) = index;
                this.popup = None;
                cx.notify();
            });
        });
        let on_dismiss = drop_down::on_dismiss(cx, |this: &mut Self| this.popup = None);
        Some(drop_down::combo_list(window, bounds, self.items(combo), Some(selected), drop_down::MAX_HEIGHT, self.look, on_select, on_dismiss))
    }

    fn row(&mut self, key: &'static str, combo: Combo, cx: &mut Context<Self>) -> impl IntoElement {
        let foreground = self.look.theme.foreground;
        div()
            .flex()
            .mb(px(SPACING))
            .child(row_label(self.look.get(key), FONT_SIZE, foreground, CONTROL_HEIGHT).mr(px(LABEL_GAP)))
            .child(self.render_combo(combo, cx))
    }
}

impl Render for VideoExportDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let drop_down = self.drop_down(window, cx);
        drop_down::sync(window, cx, drop_down);
        let look = self.look;
        let theme = look.theme;
        let rows = div()
            .mt(px(SPACING))
            .flex()
            .flex_col()
            .child(self.row("videoexport.resolution", Combo::Resolution, cx))
            .child(self.row("videoexport.fps", Combo::Fps, cx));
        let ok: ClickHandler = Box::new(cx.listener(|this, _, window, cx| this.confirm(window, cx)));
        let cancel: ClickHandler = Box::new(|_, window, _| super::close(window));
        let buttons = div()
            .flex()
            .justify_end()
            .gap(px(SPACING))
            .child(button("cancel", look.get("button.cancel"), true, &look, cancel).w(px(BUTTON_WIDTH)))
            .child(button("ok", look.get("button.ok"), true, &look, ok).w(px(BUTTON_WIDTH)));
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.popup.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .ui_font(look.family)
            .text_size(px(FONT_SIZE))
            .p(px(MARGIN))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(SPACING))
                    .child(label(look.get("videoexport.title"), TITLE_SIZE, theme.foreground).font_weight(gpui::FontWeight::SEMIBOLD))
                    .child(rows),
            )
            .child(buttons)
    }
}
