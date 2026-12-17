use egui::{vec2, Color32, Context, FontId, Id, LayerId, Order, Pos2, Rect};

use super::style::Chrome;
use crate::components::Seconds;
use crate::edit_hint::LASTS;
use crate::rendering::Theme;

const FADE: f64 = 0.25;
const HINT: &str = "Edit mode - tap background to exit";

pub fn show(context: &Context, theme: Theme, shown: Option<Seconds>, top: Pos2) {
    let Some(age) = shown else {
        return;
    };
    context.request_repaint();
    let chrome = Chrome::of(theme);
    let fade_in = age.0 / FADE;
    let fade_out = (LASTS.0 - age.0) / FADE;
    let opacity = fade_in.min(fade_out).clamp(0.0, 1.0) as f32;
    let painter = context.layer_painter(LayerId::new(Order::Foreground, Id::new("edit_hint")));
    let galley = painter.layout_no_wrap(
        HINT.to_owned(),
        FontId::proportional(13.0),
        chrome.on_accent.gamma_multiply(opacity),
    );
    let size = galley.size() + vec2(24.0, 12.0);
    let pill = Rect::from_center_size(top + vec2(0.0, size.y / 2.0), size);
    painter.rect_filled(
        pill,
        (size.y / 2.0) as u8,
        chrome.accent.gamma_multiply(opacity),
    );
    painter.galley(
        pill.center() - galley.size() / 2.0,
        galley,
        Color32::PLACEHOLDER,
    );
}
