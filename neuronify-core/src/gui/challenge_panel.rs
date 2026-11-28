use std::f32::consts::{FRAC_PI_2, PI};

use egui::text::LayoutJob;
use egui::{
    pos2, vec2, Align2, Color32, Context, FontId, Id, Order, Painter, Pos2, Rect, Response, Sense,
    Shape, Stroke, Ui, Vec2, WidgetInfo, WidgetType,
};

use crate::challenges::{Challenge, Verdict};
use crate::rendering::Theme;

use super::rail::RAIL_WIDTH;
use super::replay_row::{self, ReplayChoice, ReplayView};
use super::style::{Chrome, MARGIN, PANEL_RADIUS};
use super::{is_compact, FAB_GAP, FAB_SIZE};

pub const PANEL: &str = "challenge_panel";
pub const WIDE_WIDTH: f32 = 340.0;
pub const AUTHOR_COMPACT_HEIGHT: f32 = 84.0;
const PADDING: f32 = 12.0;
const BUTTON_HEIGHT: f32 = 32.0;
const BUTTON_GAP: f32 = 6.0;
const BUTTON_RADIUS: u8 = 8;
const NAME_SIZE: f32 = 16.5;
const TEXT_SIZE: f32 = 13.0;
const SMALL_SIZE: f32 = 12.0;
const STAR_RADIUS: f32 = 8.5;
const STAR_GAP: f32 = 3.0;
const WRITTEN_ROWS: usize = 3;
const TEXT_ROW: f32 = 16.0;
const TEXT_GAP: f32 = 6.0;
const SMALL_STAR: f32 = 5.5;
const TITLE_HEIGHT: f32 = 22.0;
const NAME_GAP: f32 = 10.0;
const CHEVRON_ROOM: f32 = 18.0;
const GOALS_GAP: f32 = 14.0;
const WIDE_HEIGHT: f32 = 2.0 * PADDING
    + TITLE_HEIGHT
    + 2.0
    + SMALL_SIZE
    + 6.0
    + WRITTEN_ROWS as f32 * TEXT_ROW
    + TEXT_GAP
    + BUTTON_HEIGHT;
const AUTHOR_WIDE_HEIGHT: f32 = 178.0;
const COMPACT_HEIGHT: f32 = 2.0 * PADDING + BUTTON_HEIGHT;
const STAR_COLOR: Color32 = Color32::from_rgb(242, 183, 5);
const BUTTON_WIDTH: f32 = 76.0;
const COMPACT_BUTTON_WIDTH: f32 = 64.0;

pub const RUN: &str = "Run";
pub const STOP: &str = "Stop";
pub const NEXT: &str = "Next";
pub const NEW_BEST: &str = "New best!";
pub const SHOW_SOLUTION: &str = "Show solution";
pub const NOT_SOLVED: &str = "Not solved yet";

pub struct ChallengeView<'a> {
    pub challenge: &'a Challenge,
    pub stars: u8,
    pub best: Option<f64>,
    pub shared: bool,
    pub stale: bool,
    pub verdict: Option<&'a Verdict>,
    pub waiting: Option<f32>,
    pub improved: bool,
    pub next: bool,
    pub live: Option<String>,
    pub replay: Option<ReplayView<'a>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChallengeChoice {
    Run,
    Stop,
    Next,
    Solution,
    Replay(ReplayChoice),
}

pub fn rect(screen: Rect, rail_shown: bool) -> Rect {
    panel_rect(screen, rail_shown, COMPACT_HEIGHT, WIDE_HEIGHT)
}

pub fn author_rect(screen: Rect, rail_shown: bool) -> Rect {
    panel_rect(
        screen,
        rail_shown,
        AUTHOR_COMPACT_HEIGHT,
        AUTHOR_WIDE_HEIGHT,
    )
}

fn panel_rect(screen: Rect, rail_shown: bool, compact_height: f32, wide_height: f32) -> Rect {
    if is_compact(screen) {
        Rect::from_min_size(
            pos2(
                screen.left() + MARGIN,
                screen.top() + MARGIN + FAB_SIZE + FAB_GAP,
            ),
            vec2(screen.width() - 2.0 * MARGIN, compact_height),
        )
    } else {
        let rail = if rail_shown { RAIL_WIDTH + MARGIN } else { 0.0 };
        Rect::from_min_size(
            pos2(screen.left() + MARGIN + rail, screen.top() + MARGIN),
            vec2(WIDE_WIDTH, wide_height),
        )
    }
}

#[derive(Default)]
pub struct ChallengePanel {
    goal_open: bool,
}

impl ChallengePanel {
    pub fn show(
        &mut self,
        context: &Context,
        theme: Theme,
        view: &ChallengeView,
        rail_shown: bool,
    ) -> Option<ChallengeChoice> {
        let chrome = Chrome::of(theme);
        let screen = context.content_rect();
        let area = rect(screen, rail_shown);
        let compact = is_compact(screen);
        let busy = view.replay.is_some() || view.waiting.is_some();
        let mut choice = None;
        egui::Area::new(Id::new(PANEL))
            .fixed_pos(area.min)
            .show(context, |ui| {
                let (rect, _) = ui.allocate_exact_size(area.size(), Sense::hover());
                chrome.paint_floating(ui.painter(), rect, PANEL_RADIUS, chrome.panel);
                let inner = rect.shrink(PADDING);
                let row = Rect::from_min_max(
                    pos2(inner.left(), inner.bottom() - BUTTON_HEIGHT),
                    inner.max,
                );
                if busy {
                    choice = busy_row(ui, row, view, chrome);
                } else {
                    let width = match compact {
                        true => COMPACT_BUTTON_WIDTH,
                        false => BUTTON_WIDTH,
                    };
                    let (picked, left) = buttons(ui, row, width, view, chrome);
                    choice = picked;
                    let rest = Rect::from_min_max(row.min, pos2(left - BUTTON_GAP, row.bottom()));
                    match compact {
                        true => self.title(ui, rest, view, chrome, true),
                        false => paint_goals(ui.painter(), rest, view, offers_next(view), chrome),
                    }
                }
                if !compact {
                    let title = Rect::from_min_size(inner.min, vec2(inner.width(), TITLE_HEIGHT));
                    self.title(ui, title, view, chrome, false);
                    let mut y = title.bottom() + 2.0;
                    ui.painter().text(
                        pos2(inner.left(), y),
                        Align2::LEFT_TOP,
                        status_line(view),
                        FontId::proportional(SMALL_SIZE),
                        chrome.subtext,
                    );
                    y += SMALL_SIZE + 6.0;
                    let goal = goal_text(ui, view.challenge, inner.width(), chrome);
                    ui.painter()
                        .galley(pos2(inner.left(), y), goal, chrome.subtext);
                }
            });
        if compact && self.goal_open && !busy {
            goal_card(context, chrome, view, area);
        }
        choice
    }

    fn title(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        view: &ChallengeView,
        chrome: &Chrome,
        compact: bool,
    ) {
        let stars_width = 3.0 * 2.0 * STAR_RADIUS + 2.0 * STAR_GAP;
        let stars_left = area.right() - stars_width;
        paint_stars(
            ui.painter(),
            pos2(stars_left + STAR_RADIUS, area.center().y),
            STAR_RADIUS,
            view.stars,
            chrome,
        );
        let chevron = if compact { CHEVRON_ROOM } else { 0.0 };
        let room = (stars_left - NAME_GAP - chevron - area.left()).max(0.0);
        let name = name_text(ui, view.challenge.name(), room, chrome.text);
        let written = Rect::from_min_size(
            pos2(area.left(), area.center().y - name.size().y / 2.0),
            name.size(),
        );
        ui.painter().galley(written.min, name, chrome.text);
        let toggle = ui.interact(
            Rect::from_min_max(area.min, pos2(stars_left, area.bottom())),
            Id::new("challenge_name"),
            Sense::click(),
        );
        if compact {
            if toggle.clicked() {
                self.goal_open = !self.goal_open;
            }
            paint_chevron(
                ui.painter(),
                pos2(written.right() + 10.0, written.center().y),
                self.goal_open,
                chrome.subtext,
            );
        }
        toggle.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, view.challenge.name()));
    }
}

fn name_text(ui: &Ui, name: &str, width: f32, color: Color32) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple(
        name.to_owned(),
        FontId::proportional(NAME_SIZE),
        color,
        width,
    );
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('\u{2026}');
    ui.painter().layout_job(job)
}

fn buttons(
    ui: &mut Ui,
    row: Rect,
    width: f32,
    view: &ChallengeView,
    chrome: &Chrome,
) -> (Option<ChallengeChoice>, f32) {
    let slot = |from_right: f32| {
        let right = row.right() - from_right * (width + BUTTON_GAP);
        Rect::from_min_max(pos2(right - width, row.top()), pos2(right, row.bottom()))
    };
    let mut picked = None;
    let run = slot(0.0);
    if button(ui, run, RUN, true, chrome).clicked() {
        picked = Some(ChallengeChoice::Run);
    }
    if !offers_next(view) {
        return (picked, run.left());
    }
    let next = slot(1.0);
    if button(ui, next, NEXT, false, chrome).clicked() {
        picked = Some(ChallengeChoice::Next);
    }
    (picked, next.left())
}

fn busy_row(
    ui: &mut Ui,
    row: Rect,
    view: &ChallengeView,
    chrome: &Chrome,
) -> Option<ChallengeChoice> {
    let stop = Rect::from_min_max(
        pos2(row.right() - replay_row::ICON_WIDTH, row.top()),
        row.max,
    );
    let mut picked = None;
    if replay_row::icon_button(ui, stop, STOP, true, chrome, replay_row::paint_stop).clicked() {
        picked = Some(ChallengeChoice::Stop);
    }
    let rest = Rect::from_min_max(row.min, pos2(stop.left() - BUTTON_GAP, row.bottom()));
    match (&view.replay, view.waiting) {
        (Some(replay), _) => {
            if let Some(choice) = replay_row::show(ui, rest, replay, chrome) {
                picked = Some(ChallengeChoice::Replay(choice));
            }
        }
        (None, Some(progress)) => replay_row::waiting(ui, rest, progress, chrome),
        (None, None) => {}
    }
    picked
}

fn status_line(view: &ChallengeView) -> String {
    let score = view.challenge.score();
    let mut parts = Vec::new();
    if view.shared {
        parts.push("Shared circuit".to_owned());
    } else if let Some(best) = view.best {
        parts.push(format!("Best {}", score.format(best)));
        if view.improved && !view.stale {
            parts.push(NEW_BEST.to_owned());
        }
    } else {
        parts.push(NOT_SOLVED.to_owned());
    }
    if let Some(live) = &view.live {
        parts.push(live.clone());
    }
    parts.join(" · ")
}

fn wrapped(
    ui: &Ui,
    text: &str,
    width: f32,
    rows: usize,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple(
        text.to_owned(),
        FontId::proportional(TEXT_SIZE),
        color,
        width,
    );
    job.wrap.max_rows = rows;
    ui.painter().layout_job(job)
}

fn goal_text(
    ui: &Ui,
    challenge: &Challenge,
    width: f32,
    chrome: &Chrome,
) -> std::sync::Arc<egui::Galley> {
    let text = match challenge.goal().trim().is_empty() {
        true => challenge.requirement(),
        false => challenge.goal().to_owned(),
    };
    wrapped(ui, &text, width, WRITTEN_ROWS, chrome.subtext)
}

fn paint_goals(
    painter: &Painter,
    area: Rect,
    view: &ChallengeView,
    open_only: bool,
    chrome: &Chrome,
) {
    let middle = area.center().y;
    let mut x = area.left();
    for (index, goal) in view.challenge.short_star_goals().into_iter().enumerate() {
        let count = index + 1;
        let reached = usize::from(view.stars) >= count;
        if open_only && reached {
            continue;
        }
        let color = if reached { chrome.text } else { chrome.subtext };
        let written = painter.layout_no_wrap(goal, FontId::proportional(SMALL_SIZE), color);
        let stars = count as f32 * (2.0 * SMALL_STAR + 1.0);
        if x + stars + 3.0 + written.size().x > area.right() {
            break;
        }
        for _ in 0..count {
            paint_star_outlined(
                painter,
                pos2(x + SMALL_STAR, middle),
                SMALL_STAR,
                reached,
                chrome.subtext,
            );
            x += 2.0 * SMALL_STAR + 1.0;
        }
        let width = written.size().x;
        painter.galley(
            pos2(x + 3.0, middle - written.size().y / 2.0),
            written,
            color,
        );
        x += 3.0 + width + GOALS_GAP;
    }
}

pub fn star_goals(ui: &mut Ui, challenge: &Challenge, stars: u8, size: f32, chrome: &Chrome) {
    let radius = 0.45 * size;
    let column = 3.0 * 2.0 * radius + 2.0 * STAR_GAP + 12.0;
    for (index, goal) in challenge.star_goals().iter().enumerate() {
        let count = index + 1;
        let reached = usize::from(stars) >= count;
        let (row, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 1.7 * size), Sense::hover());
        for star in 0..count {
            let center = pos2(
                row.left() + radius + star as f32 * (2.0 * radius + STAR_GAP),
                row.center().y,
            );
            paint_star_outlined(ui.painter(), center, radius, reached, chrome.subtext);
        }
        ui.painter().text(
            pos2(row.left() + column, row.center().y),
            Align2::LEFT_CENTER,
            goal,
            FontId::proportional(size),
            if reached { chrome.text } else { chrome.subtext },
        );
    }
}

fn goal_card(context: &Context, chrome: &Chrome, view: &ChallengeView, panel: Rect) {
    egui::Area::new(Id::new("challenge_goal"))
        .order(Order::Foreground)
        .fixed_pos(pos2(panel.left(), panel.bottom() + FAB_GAP))
        .show(context, |ui| {
            chrome
                .panel_frame(PADDING as i8)
                .corner_radius(PANEL_RADIUS)
                .show(ui, |ui| {
                    let width = panel.width() - 2.0 * PADDING;
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let written = view.challenge.goal();
                    if !written.trim().is_empty() {
                        let goal = wrapped(ui, written, width, 6, chrome.subtext);
                        let (rect, _) = ui.allocate_exact_size(goal.size(), Sense::hover());
                        ui.painter().galley(rect.min, goal, chrome.subtext);
                        ui.add_space(TEXT_GAP);
                    }
                    let numbers = wrapped(ui, &view.challenge.requirement(), width, 6, chrome.text);
                    let (rect, _) = ui.allocate_exact_size(numbers.size(), Sense::hover());
                    ui.painter().galley(rect.min, numbers, chrome.text);
                    ui.add_space(TEXT_GAP);
                    star_goals(ui, view.challenge, view.stars, TEXT_SIZE, chrome);
                    ui.add_space(TEXT_GAP);
                    ui.label(
                        egui::RichText::new(status_line(view))
                            .size(SMALL_SIZE)
                            .color(chrome.subtext),
                    );
                });
        });
}

fn offers_next(view: &ChallengeView) -> bool {
    view.next
        && !view.stale
        && view.replay.is_none()
        && view.verdict.is_some_and(|verdict| verdict.passed)
}

pub(super) fn button(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    main: bool,
    chrome: &Chrome,
) -> Response {
    let response = ui.interact(
        rect,
        ui.id().with(("challenge_button", label)),
        Sense::click(),
    );
    let fill = match (main, response.hovered()) {
        (true, _) => chrome.accent,
        (false, true) => chrome.hovered,
        (false, false) => chrome.raised,
    };
    ui.painter().rect_filled(rect, BUTTON_RADIUS, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(TEXT_SIZE + 0.5),
        if main { chrome.on_accent } else { chrome.text },
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    response
}

pub fn paint_stars(painter: &Painter, first: Pos2, radius: f32, stars: u8, chrome: &Chrome) {
    for index in 0..3u8 {
        let center = first + vec2(index as f32 * (2.0 * radius + STAR_GAP), 0.0);
        paint_star(painter, center, radius, index < stars, chrome);
    }
}

fn paint_star(painter: &Painter, center: Pos2, radius: f32, filled: bool, chrome: &Chrome) {
    paint_star_outlined(painter, center, radius, filled, chrome.border);
}

fn paint_star_outlined(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    filled: bool,
    outline: Color32,
) {
    let points: Vec<Pos2> = (0..10)
        .map(|corner| {
            let angle = -FRAC_PI_2 + corner as f32 * PI / 5.0;
            let reach = if corner % 2 == 0 {
                radius
            } else {
                0.45 * radius
            };
            center + reach * Vec2::angled(angle)
        })
        .collect();
    let stroke = Stroke::new(1.2_f32, if filled { STAR_COLOR } else { outline });
    let fill = if filled {
        STAR_COLOR
    } else {
        Color32::TRANSPARENT
    };
    let triangles: Vec<Shape> = (0..10)
        .map(|corner| {
            Shape::convex_polygon(
                vec![center, points[corner], points[(corner + 1) % 10]],
                fill,
                Stroke::NONE,
            )
        })
        .collect();
    painter.extend(triangles);
    painter.add(Shape::closed_line(points, stroke));
}

pub(super) fn paint_chevron(painter: &Painter, center: Pos2, open: bool, color: Color32) {
    let size = 4.0;
    let tip = if open { -size } else { size } * 0.6;
    painter.add(Shape::line(
        vec![
            center + vec2(-size, -tip),
            center + vec2(0.0, tip),
            center + vec2(size, -tip),
        ],
        Stroke::new(1.6_f32, color),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::challenges::{answers, Dice, Trial, LADDER};
    use egui::{Event, PointerButton, RawInput};

    fn scored(circuit: &hecs::World) -> Verdict {
        Trial::new(&LADDER[0], circuit, &mut Dice::new(1))
            .unwrap()
            .run_to_end()
    }

    fn view(verdict: &Verdict) -> ChallengeView<'_> {
        ChallengeView {
            challenge: &LADDER[0],
            stars: 0,
            best: None,
            shared: false,
            stale: false,
            verdict: Some(verdict),
            waiting: None,
            improved: false,
            next: false,
            live: None,
            replay: None,
        }
    }

    fn click(view: &ChallengeView, at: impl Fn(&Context) -> Pos2) -> Option<ChallengeChoice> {
        click_on(vec2(1280.0, 800.0), view, at)
    }

    fn click_on(
        size: Vec2,
        view: &ChallengeView,
        at: impl Fn(&Context) -> Pos2,
    ) -> Option<ChallengeChoice> {
        let context = Context::default();
        let mut panel = ChallengePanel::default();
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let mut frame = |events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut choice = None;
            let _ = context.run_ui(input, |ui| {
                choice = panel.show(ui.ctx(), Theme::Dark, view, true);
            });
            choice
        };
        for _ in 0..3 {
            frame(vec![]);
        }
        let at = at(&context);
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let choice = frame(vec![Event::PointerMoved(at), press(true)]);
        choice.or(frame(vec![press(false)]))
    }

    fn panel(context: &Context) -> Rect {
        context
            .memory(|memory| memory.area_rect(Id::new(PANEL)))
            .expect("the panel shows")
    }

    fn slot(context: &Context, from_right: f32) -> Pos2 {
        let panel = panel(context);
        pos2(
            panel.right() - PADDING - BUTTON_WIDTH / 2.0 - from_right * (BUTTON_WIDTH + BUTTON_GAP),
            panel.bottom() - PADDING - BUTTON_HEIGHT / 2.0,
        )
    }

    fn left_of_run(context: &Context) -> Pos2 {
        let panel = panel(context);
        pos2(
            panel.left() + PADDING + 40.0,
            panel.bottom() - PADDING - BUTTON_HEIGHT / 2.0,
        )
    }

    #[test]
    fn run_stays_in_place_and_a_fresh_pass_puts_next_beside_it() {
        let verdict = scored(&answers::relay().unwrap());
        assert!(verdict.passed);
        let mut view = view(&verdict);
        assert_eq!(click(&view, |c| slot(c, 0.0)), Some(ChallengeChoice::Run));
        assert_eq!(click(&view, |c| slot(c, 1.0)), None);
        view.next = true;
        assert_eq!(click(&view, |c| slot(c, 0.0)), Some(ChallengeChoice::Run));
        assert_eq!(click(&view, |c| slot(c, 1.0)), Some(ChallengeChoice::Next));
        view.stale = true;
        assert_eq!(click(&view, |c| slot(c, 1.0)), None);
    }

    #[test]
    fn phones_put_run_at_the_end_of_the_title_row() {
        let verdict = scored(&LADDER[0].world().unwrap());
        let phone = vec2(390.0, 844.0);
        let run = |context: &Context| {
            let panel = panel(context);
            assert_eq!(panel.height(), COMPACT_HEIGHT);
            pos2(
                panel.right() - PADDING - COMPACT_BUTTON_WIDTH / 2.0,
                panel.center().y,
            )
        };
        assert_eq!(
            click_on(phone, &view(&verdict), run),
            Some(ChallengeChoice::Run)
        );
    }

    #[test]
    fn the_goals_beside_run_do_nothing_when_tapped() {
        let verdict = scored(&LADDER[0].world().unwrap());
        assert_eq!(click(&view(&verdict), left_of_run), None);
    }

    #[test]
    fn a_run_waiting_for_its_circuit_can_be_stopped() {
        let verdict = scored(&LADDER[0].world().unwrap());
        let mut view = view(&verdict);
        view.waiting = Some(0.4);
        let stop = |context: &Context| {
            let panel = panel(context);
            pos2(
                panel.right() - PADDING - replay_row::ICON_WIDTH / 2.0,
                panel.bottom() - PADDING - BUTTON_HEIGHT / 2.0,
            )
        };
        assert_eq!(click(&view, stop), Some(ChallengeChoice::Stop));
        assert_eq!(click(&view, left_of_run), None);
    }
}
