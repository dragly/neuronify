use egui::{
    pos2, vec2, Align, Align2, Color32, Context, Frame, Id, Layout, Modal, Rect, Response,
    RichText, ScrollArea, Sense, Ui, UiBuilder, Vec2,
};

use super::style::{Chrome, PANEL_RADIUS};
use super::text_field::covered_by_keyboard;
use super::widgets::close_button;

pub const BUTTON_RADIUS: u8 = 10;
const DIALOG_WIDTH: f32 = 300.0;
const DIALOG_PADDING: i8 = 20;
const SCREEN_MARGIN: f32 = 16.0;
const MIN_HEIGHT: f32 = 44.0;
const BUTTON_HEIGHT: f32 = 36.0;
const CLOSE_SIZE: f32 = 32.0;
const CLOSE_ICON: f32 = 18.0;

pub struct Shown<R> {
    pub closed: bool,
    pub inner: R,
}

pub fn show<R>(
    context: &Context,
    id: Id,
    chrome: &Chrome,
    title: &str,
    close: Id,
    contents: impl FnOnce(&mut Ui) -> R,
) -> Shown<R> {
    let padding = 2.0 * DIALOG_PADDING as f32;
    let height =
        context.content_rect().height() - 2.0 * SCREEN_MARGIN - padding - covered_by_keyboard();
    let above_keyboard = vec2(0.0, -covered_by_keyboard() / 2.0);
    let modal = Modal::new(id)
        .area(Modal::default_area(id).anchor(Align2::CENTER_CENTER, above_keyboard))
        .frame(frame(chrome))
        .show(context, |ui| {
            ui.set_width(inner_width(context));
            ui.set_max_height(height.max(MIN_HEIGHT));
            ui.style_mut().interaction.selectable_labels = false;
            let closed = heading(ui, chrome, title, close);
            let inner = ScrollArea::vertical().show(ui, contents).inner;
            Shown { closed, inner }
        });
    let closed = modal.should_close();
    let mut shown = modal.inner;
    shown.closed |= closed;
    shown
}

pub fn inner_width(context: &Context) -> f32 {
    DIALOG_WIDTH.min(context.content_rect().width() - 2.0 * SCREEN_MARGIN)
        - 2.0 * DIALOG_PADDING as f32
}

pub fn frame(chrome: &Chrome) -> Frame {
    Frame::new()
        .fill(chrome.panel)
        .corner_radius(PANEL_RADIUS)
        .inner_margin(DIALOG_PADDING)
}

fn heading(ui: &mut Ui, chrome: &Chrome, title: &str, close: Id) -> bool {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), CLOSE_SIZE), Sense::hover());
    ui.new_child(
        UiBuilder::new()
            .max_rect(row)
            .layout(Layout::left_to_right(Align::Center)),
    )
    .label(RichText::new(title).size(18.0).color(chrome.text));
    let button = Rect::from_center_size(
        pos2(row.right() - CLOSE_ICON / 2.0, row.center().y),
        Vec2::splat(CLOSE_SIZE),
    );
    close_button(ui, chrome, button, close).clicked()
}

pub fn buttons(ui: &mut Ui, add_buttons: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), BUTTON_HEIGHT),
        Layout::right_to_left(Align::Center),
        add_buttons,
    );
}

pub fn button(ui: &mut Ui, label: &str, text: Color32, fill: Color32) -> Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(15.0).color(text))
            .fill(fill)
            .corner_radius(BUTTON_RADIUS)
            .min_size(vec2(88.0, BUTTON_HEIGHT)),
    )
}
