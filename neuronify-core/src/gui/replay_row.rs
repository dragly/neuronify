use egui::{
    pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui,
    WidgetInfo, WidgetType,
};

use crate::challenges::Mark;
use crate::components::Milliseconds;

use super::style::Chrome;

pub const SKIP: &str = "Skip";
pub const NEXT_MISS: &str = "Next miss";
pub const GETTING_READY: &str = "Getting ready";
pub const SETTLED: Milliseconds = Milliseconds(15.0);
pub const ICON_WIDTH: f32 = 32.0;
const SPEED_WIDTH: f32 = 40.0;
const GAP: f32 = 6.0;
const RADIUS: u8 = 8;
const TEXT_SIZE: f32 = 12.5;
const SMALL_SIZE: f32 = 11.5;
const LINE_TOP: f32 = 8.0;
const LINE_HEIGHT: f32 = 3.0;
const TICK_HEIGHT: f32 = 9.0;
const TICK_STROKE: f32 = 2.0;
const HEAD_RADIUS: f32 = 4.0;
const SIDE_PADDING: f32 = 10.0;
const ICON_SIZE: f32 = 5.0;
const SEEK_STEP: Milliseconds = Milliseconds(0.5);

pub struct ReplayView<'a> {
    pub time: Milliseconds,
    pub end: Milliseconds,
    pub marks: &'a [Mark],
    pub speed: f64,
    pub next_miss: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReplayChoice {
    Skip,
    NextMiss,
    Seek(Milliseconds),
    Speed,
}

pub fn show(ui: &mut Ui, area: Rect, view: &ReplayView, chrome: &Chrome) -> Option<ReplayChoice> {
    let mut right = area.right();
    let mut slot = |width: f32| {
        let rect = Rect::from_min_max(pos2(right - width, area.top()), pos2(right, area.bottom()));
        right -= width + GAP;
        rect
    };
    let speed = slot(SPEED_WIDTH);
    let skip = slot(ICON_WIDTH);
    let next_miss = slot(ICON_WIDTH);
    let progress = Rect::from_min_max(area.min, pos2(right, area.bottom()));
    let mut choice = progress_line(ui, progress, view, chrome);
    if icon_button(
        ui,
        next_miss,
        NEXT_MISS,
        view.next_miss,
        chrome,
        paint_next_miss,
    )
    .clicked()
        && view.next_miss
    {
        choice = Some(ReplayChoice::NextMiss);
    }
    if icon_button(ui, skip, SKIP, true, chrome, paint_skip).clicked() {
        choice = Some(ReplayChoice::Skip);
    }
    let label = format!("{}x", view.speed);
    if text_button(ui, speed, &label, chrome).clicked() {
        choice = Some(ReplayChoice::Speed);
    }
    choice
}

fn progress_line(
    ui: &mut Ui,
    rect: Rect,
    view: &ReplayView,
    chrome: &Chrome,
) -> Option<ReplayChoice> {
    let response = ui.interact(
        rect,
        ui.id().with("replay_progress"),
        Sense::click_and_drag(),
    );
    let painter = ui.painter();
    painter.rect_filled(rect, RADIUS, chrome.raised);
    let line = track(rect);
    let end = view.end.max(Milliseconds(1.0));
    let x = |time: Milliseconds| line.left() + (time / end).clamp(0.0, 1.0) as f32 * line.width();
    painter.rect_filled(line, 1.5, chrome.border);
    let played = Rect::from_min_max(line.min, pos2(x(view.time), line.bottom()));
    painter.rect_filled(played, 1.5, chrome.subtext);
    let ticks = line.center().y;
    for mark in view
        .marks
        .iter()
        .filter(|mark| mark.time + SETTLED <= view.time)
    {
        let color = match mark.right {
            true => chrome.accent,
            false => chrome.danger,
        };
        painter.vline(
            x(mark.time),
            (ticks - TICK_HEIGHT / 2.0)..=(ticks + TICK_HEIGHT / 2.0),
            Stroke::new(TICK_STROKE, color),
        );
    }
    painter.circle_filled(pos2(x(view.time), ticks), HEAD_RADIUS, chrome.text);
    let summary = format!("{:.2} s", view.time.to_seconds().0);
    painter.text(
        pos2(line.left(), rect.bottom() - 4.0),
        Align2::LEFT_BOTTOM,
        &summary,
        FontId::proportional(SMALL_SIZE),
        chrome.text,
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, true, &summary));
    let pointer = response.interact_pointer_pos()?;
    let fraction = ((pointer.x - line.left()) / line.width()).clamp(0.0, 1.0) as f64;
    let wanted = end * fraction;
    ((wanted - view.time).abs() >= SEEK_STEP).then_some(ReplayChoice::Seek(wanted))
}

pub fn waiting(ui: &mut Ui, rect: Rect, progress: f32, chrome: &Chrome) {
    let response = ui.interact(rect, ui.id().with("replay_waiting"), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, RADIUS, chrome.raised);
    let line = track(rect);
    painter.rect_filled(line, 1.5, chrome.border);
    let done = line.left() + progress.clamp(0.0, 1.0) * line.width();
    painter.rect_filled(
        Rect::from_min_max(line.min, pos2(done, line.bottom())),
        1.5,
        chrome.accent,
    );
    painter.text(
        pos2(line.left(), rect.bottom() - 4.0),
        Align2::LEFT_BOTTOM,
        GETTING_READY,
        FontId::proportional(SMALL_SIZE),
        chrome.text,
    );
    response
        .widget_info(|| WidgetInfo::labeled(WidgetType::ProgressIndicator, true, GETTING_READY));
}

fn track(rect: Rect) -> Rect {
    Rect::from_min_size(
        pos2(rect.left() + SIDE_PADDING, rect.top() + LINE_TOP),
        vec2(rect.width() - 2.0 * SIDE_PADDING, LINE_HEIGHT),
    )
}

fn fill(response: &Response, chrome: &Chrome) -> Color32 {
    match response.hovered() {
        true => chrome.hovered,
        false => chrome.raised,
    }
}

fn text_button(ui: &mut Ui, rect: Rect, label: &str, chrome: &Chrome) -> Response {
    let response = ui.interact(rect, ui.id().with(("replay_button", label)), Sense::click());
    ui.painter()
        .rect_filled(rect, RADIUS, fill(&response, chrome));
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(TEXT_SIZE),
        chrome.text,
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    response
}

pub fn icon_button(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    enabled: bool,
    chrome: &Chrome,
    paint: fn(&Painter, Pos2, Color32, &Chrome),
) -> Response {
    let response = ui.interact(rect, ui.id().with(("replay_button", label)), Sense::click());
    let color = match enabled {
        true => chrome.text,
        false => chrome.subtext.gamma_multiply(0.6),
    };
    let background = match enabled {
        true => fill(&response, chrome),
        false => chrome.raised,
    };
    ui.painter().rect_filled(rect, RADIUS, background);
    paint(ui.painter(), rect.center(), color, chrome);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    response
}

fn triangle(center: Pos2, size: f32) -> Vec<Pos2> {
    vec![
        center + vec2(-size * 0.8, -size),
        center + vec2(size * 0.8, 0.0),
        center + vec2(-size * 0.8, size),
    ]
}

pub fn paint_stop(painter: &Painter, center: Pos2, color: Color32, _: &Chrome) {
    painter.rect_filled(
        Rect::from_center_size(center, vec2(2.0, 2.0) * ICON_SIZE * 0.9),
        1.5,
        color,
    );
}

fn paint_skip(painter: &Painter, center: Pos2, color: Color32, _: &Chrome) {
    for offset in [-ICON_SIZE * 0.8, ICON_SIZE * 0.6] {
        painter.add(Shape::convex_polygon(
            triangle(center + vec2(offset, 0.0), ICON_SIZE * 0.8),
            color,
            Stroke::NONE,
        ));
    }
    painter.vline(
        center.x + ICON_SIZE * 1.4,
        (center.y - ICON_SIZE * 0.8)..=(center.y + ICON_SIZE * 0.8),
        Stroke::new(1.6_f32, color),
    );
}

fn paint_next_miss(painter: &Painter, center: Pos2, color: Color32, chrome: &Chrome) {
    painter.add(Shape::convex_polygon(
        triangle(center + vec2(-ICON_SIZE * 0.6, 0.0), ICON_SIZE * 0.8),
        color,
        Stroke::NONE,
    ));
    let cross = center + vec2(ICON_SIZE * 0.9, 0.0);
    let size = ICON_SIZE * 0.6;
    let stroke = Stroke::new(
        1.6_f32,
        match color == chrome.text {
            true => chrome.danger,
            false => color,
        },
    );
    painter.line_segment(
        [cross + vec2(-size, -size), cross + vec2(size, size)],
        stroke,
    );
    painter.line_segment(
        [cross + vec2(-size, size), cross + vec2(size, -size)],
        stroke,
    );
}
