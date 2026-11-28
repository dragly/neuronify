use egui::{
    pos2, vec2, Align2, Color32, Context, FontId, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    Ui, WidgetInfo, WidgetType,
};
use hecs::{Entity, World};

use crate::arena::{
    light_seen, Arena, Light, LightSensor, Post, Reed, Route, Side, Treadmill, Vehicle, Walker,
    Wheel, Whisker, BODY_BACK, BODY_FRONT, BODY_HALF_WIDTH, GATE_OFFSET, LEAN, POST_RADIUS,
    SENSOR_AHEAD, SENSOR_ASIDE, WHEEL_AHEAD, WHEEL_HALF_LENGTH, WHEEL_WIDTH,
};
use crate::challenges::Mark;
use crate::components::{Label, Milliseconds};
use crate::rendering::Theme;

use super::playback::BAR_HEIGHT;
use super::rail::{RAIL_WIDTH, TOOL_BAR_HEIGHT, TOOL_BAR_MARGIN};
use super::style::{Chrome, MARGIN, PANEL_RADIUS};
use super::{is_compact, Panels, FAB_GAP, FAB_SIZE};

pub const PANEL: &str = "arena_panel";
const PADDING: f32 = 12.0;
const WIDE_SHARE: f32 = 0.42;
const COMPACT_SHARE: f32 = 0.44;
const COMPACT_SHARE_IN_CHALLENGE: f32 = 0.3;
const SMALL_COMPACT_SHARE: f32 = 0.8;
const ROUTE_SAMPLE: f32 = 0.1;
const SIDE_BY_SIDE_ASPECT: f32 = 1.15;
const FLOOR_RADIUS: u8 = 6;
const WALL_STROKE: f32 = 2.0;
const GLOW_RINGS: usize = 12;
const GLOW_REACH: f32 = 4.0;
const GLOW_OPACITY: f32 = 0.5;
const LIGHT_CORE: f32 = 0.35;
const EYE_RADIUS: f32 = 0.13;
const EYE_GLOW: f32 = 0.45;
const TRAIL_STROKE: f32 = 1.5;
const TRAIL_PIECES: usize = 12;
const TRAIL_OPACITY: f32 = 0.8;
const PICK_LIGHT: f32 = 1.2;
const PICK_VEHICLE: f32 = 0.9;
const PICK_MINIMUM_POINTS: f32 = 22.0;
const LABEL_SIZE: f32 = 13.0;
const LABEL_GAP: f32 = 0.9;
const OUTLINE_STROKE: f32 = 1.5;
const EYE_STROKE: f32 = 1.0;
const LANE_OPACITY: f32 = 0.5;
const WHISKER_STROKE: f32 = 1.4;
const TOUCHING_STROKE: f32 = 2.4;
const WHISKER_LABEL_GAP: f32 = 8.0;
const WHISKER_LABEL_SIZE: f32 = 11.0;
const MARK_MATCH: Milliseconds = Milliseconds(3.0);
const IMPACT_ANGLES: [f32; 3] = [-0.9, 0.0, 0.9];
const IMPACT_FROM: f32 = 1.6;
const IMPACT_LENGTH: f32 = 1.4;
const REED_STROKE: f32 = 0.09;
const REED_HEAD: f32 = 0.09;
const REED_ROOT: f32 = 0.8;
const FLAT_OPACITY: f32 = 0.55;
const SIDE_ON: f32 = 0.45;
const UNDERNEATH: f32 = 0.5;
const BELT_HALF_WIDTH: f32 = 0.85;
const BELT_STRIPE: f32 = 0.6;
const BELT_STROKE: f32 = 1.5;
const ROLLER_RADIUS: f32 = 0.85;
const BELT_WALL: f32 = 0.22;
const DROP_SHRINK: f32 = 0.6;
const LEG_ROOTS: [f32; 3] = [0.3, 0.0, -0.3];
const LEG_REACH: f32 = 0.32;
const LEG_SWING: f32 = 0.16;
const LEG_STROKE: f32 = 0.07;
const WAITING_SIZE: f32 = 13.0;
pub const WAITING: &str = "Press Run to set off";

pub struct Outcomes<'a> {
    pub marks: &'a [Mark],
    pub time: Milliseconds,
    pub settled: Milliseconds,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelLayout {
    pub panel: Rect,
    pub floor: Rect,
    pub beside: bool,
}

pub fn layout(screen: Rect, panels: Panels) -> PanelLayout {
    let rail_shown = panels.rail;
    let compact = is_compact(screen);
    let beside = !compact || screen.width() >= SIDE_BY_SIDE_ASPECT * screen.height();
    let challenge = panels.challenge_rect(screen);
    let bounds = if compact {
        let top =
            challenge.map_or(screen.top() + MARGIN + FAB_SIZE, |panel| panel.bottom()) + FAB_GAP;
        let bottom = screen.bottom() - TOOL_BAR_MARGIN - TOOL_BAR_HEIGHT - FAB_GAP;
        let left = screen.left() + MARGIN;
        match beside {
            true => Rect::from_min_max(pos2(left, top), pos2(screen.center().x, bottom)),
            false => Rect::from_min_size(
                pos2(left, top),
                vec2(
                    screen.width() - 2.0 * MARGIN,
                    screen.height()
                        * match panels.challenge {
                            true => COMPACT_SHARE_IN_CHALLENGE,
                            false => COMPACT_SHARE,
                        },
                ),
            ),
        }
    } else {
        let rail = if rail_shown { RAIL_WIDTH + MARGIN } else { 0.0 };
        let left = screen.left() + MARGIN + rail;
        let top = challenge.map_or(screen.top(), |panel| panel.bottom()) + MARGIN;
        let bottom = screen.bottom() - 2.0 * MARGIN - BAR_HEIGHT;
        Rect::from_min_max(
            pos2(left, top),
            pos2(left + screen.width() * WIDE_SHARE, bottom),
        )
    };
    let side = (bounds.width().min(bounds.height()) - 2.0 * PADDING).max(1.0);
    let side = match (panels.small_arena, compact) {
        (false, _) => side,
        (true, true) => side * SMALL_COMPACT_SHARE,
        (true, false) => side.min(super::challenge_panel::WIDE_WIDTH - 2.0 * PADDING),
    };
    let square = vec2(side, side) + vec2(2.0, 2.0) * PADDING;
    let panel = match (beside, panels.small_arena) {
        (true, _) => Rect::from_min_size(bounds.min, square),
        (false, true) => Rect::from_min_size(
            pos2(bounds.center().x - square.x / 2.0, bounds.top()),
            square,
        ),
        (false, false) => {
            Rect::from_min_size(bounds.min, vec2(bounds.width(), side + 2.0 * PADDING))
        }
    };
    PanelLayout {
        panel,
        floor: Rect::from_center_size(panel.center(), vec2(side, side)),
        beside,
    }
}

pub fn has_arena(world: &World) -> bool {
    world.query::<&Arena>().iter().next().is_some()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Dragged {
    Light(Entity),
    Vehicle(Entity),
}

#[derive(Default)]
pub struct ArenaPanel {
    dragged: Option<Dragged>,
}

struct View {
    center: Pos2,
    scale: f32,
}

impl View {
    fn screen(&self, point: glam::Vec2) -> Pos2 {
        self.center + vec2(point.x, -point.y) * self.scale
    }

    fn arena(&self, point: Pos2) -> glam::Vec2 {
        let offset = (point - self.center) / self.scale;
        glam::Vec2::new(offset.x, -offset.y)
    }
}

struct Colors {
    floor: Color32,
    wall: Color32,
    light: Color32,
    body: Color32,
    outline: Color32,
    wheel: Color32,
    eye: Color32,
    trail: Color32,
    label: Color32,
    lane: Color32,
    post: Color32,
    right: Color32,
    wrong: Color32,
    whisker: Color32,
    reed: Color32,
    seed: Color32,
}

impl Colors {
    fn of(theme: Theme) -> Colors {
        let chrome = Chrome::of(theme);
        let light = match theme {
            Theme::Dark => Color32::from_rgb(249, 226, 175),
            Theme::Light => Color32::from_rgb(223, 142, 29),
        };
        Colors {
            floor: chrome.raised,
            wall: chrome.border,
            light,
            body: chrome.hovered,
            outline: chrome.subtext,
            wheel: chrome.text,
            eye: chrome.panel,
            trail: chrome.accent,
            label: chrome.subtext,
            lane: chrome.panel.gamma_multiply(LANE_OPACITY),
            post: chrome.subtext,
            right: chrome.accent,
            wrong: chrome.danger,
            whisker: chrome.text,
            reed: match theme {
                Theme::Dark => Color32::from_rgb(166, 227, 161),
                Theme::Light => Color32::from_rgb(64, 160, 43),
            },
            seed: match theme {
                Theme::Dark => Color32::from_rgb(205, 172, 124),
                Theme::Light => Color32::from_rgb(140, 98, 52),
            },
        }
    }
}

impl ArenaPanel {
    pub fn show(&mut self, context: &Context, theme: Theme, world: &mut World, panels: Panels) {
        let Some(arena) = world.query::<&Arena>().iter().next().cloned() else {
            self.dragged = None;
            return;
        };
        let layout = layout(context.content_rect(), panels);
        let chrome = Chrome::of(theme);
        egui::Area::new(Id::new(PANEL))
            .fixed_pos(layout.panel.min)
            .show(context, |ui| {
                let (rect, response) =
                    ui.allocate_exact_size(layout.panel.size(), Sense::click_and_drag());
                chrome.paint_floating(ui.painter(), rect, PANEL_RADIUS, chrome.panel);
                let view = View {
                    center: layout.floor.center(),
                    scale: layout.floor.width() / (2.0 * arena.half_width),
                };
                if let Some(pointer) = response.interact_pointer_pos() {
                    self.handle(world, &view, &arena, pointer, &response);
                } else {
                    self.dragged = None;
                }
                paint(ui, world, &view, layout.floor, Colors::of(theme), None);
                response.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, "Arena"));
            });
    }

    pub fn show_replay(
        &mut self,
        context: &Context,
        theme: Theme,
        world: &World,
        panels: Panels,
        outcomes: &Outcomes,
    ) {
        self.dragged = None;
        let Some(arena) = world.query::<&Arena>().iter().next().cloned() else {
            return;
        };
        let layout = layout(context.content_rect(), panels);
        let chrome = Chrome::of(theme);
        egui::Area::new(Id::new(PANEL))
            .fixed_pos(layout.panel.min)
            .show(context, |ui| {
                let (rect, response) = ui.allocate_exact_size(layout.panel.size(), Sense::hover());
                chrome.paint_floating(ui.painter(), rect, PANEL_RADIUS, chrome.panel);
                let view = View {
                    center: layout.floor.center(),
                    scale: layout.floor.width() / (2.0 * arena.half_width),
                };
                paint(
                    ui,
                    world,
                    &view,
                    layout.floor,
                    Colors::of(theme),
                    Some(outcomes),
                );
                response.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, "Arena"));
            });
    }

    fn handle(
        &mut self,
        world: &mut World,
        view: &View,
        arena: &Arena,
        pointer: Pos2,
        response: &egui::Response,
    ) {
        let at = view.arena(pointer).clamp(
            glam::Vec2::splat(-arena.half_width),
            glam::Vec2::splat(arena.half_width),
        );
        if response.drag_started() || response.clicked() {
            self.dragged = pick(world, view, at).or_else(|| nearest_light(world, at));
        }
        if !(response.dragged() || response.clicked()) {
            return;
        }
        match self.dragged {
            Some(Dragged::Light(light)) => {
                if let Ok(mut light) = world.get::<&mut Light>(light) {
                    light.position = at;
                }
            }
            Some(Dragged::Vehicle(vehicle)) => {
                if let Ok(mut vehicle) = world.get::<&mut Vehicle>(vehicle) {
                    vehicle.position = at;
                    vehicle.trail.clear();
                }
            }
            None => {}
        }
    }
}

fn pick(world: &World, view: &View, at: glam::Vec2) -> Option<Dragged> {
    let reach = |radius: f32| radius.max(PICK_MINIMUM_POINTS / view.scale);
    let light = world
        .query::<(Entity, &Light)>()
        .iter()
        .map(|(entity, light)| (entity, light.position.distance(at)))
        .filter(|&(_, distance)| distance < reach(PICK_LIGHT))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(entity, _)| Dragged::Light(entity));
    light.or_else(|| {
        world
            .query::<(Entity, &Vehicle)>()
            .without::<&Route>()
            .iter()
            .map(|(entity, vehicle)| (entity, vehicle.position.distance(at)))
            .filter(|&(_, distance)| distance < reach(PICK_VEHICLE))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(entity, _)| Dragged::Vehicle(entity))
    })
}

fn nearest_light(world: &World, at: glam::Vec2) -> Option<Dragged> {
    world
        .query::<(Entity, &Light)>()
        .iter()
        .min_by(|a, b| {
            a.1.position
                .distance(at)
                .total_cmp(&b.1.position.distance(at))
        })
        .map(|(entity, _)| Dragged::Light(entity))
}

fn paint(
    ui: &Ui,
    world: &World,
    view: &View,
    floor: Rect,
    colors: Colors,
    outcomes: Option<&Outcomes>,
) {
    let painter = ui.painter_at(floor);
    painter.rect(
        floor,
        FLOOR_RADIUS,
        colors.floor,
        Stroke::new(WALL_STROKE, colors.wall),
        StrokeKind::Inside,
    );
    for route in world.query::<&Route>().iter() {
        let points: Vec<Pos2> = route
            .points(ROUTE_SAMPLE)
            .into_iter()
            .map(|point| view.screen(point))
            .collect();
        let width = 2.0 * GATE_OFFSET * view.scale;
        for &end in [points.first(), points.last()].into_iter().flatten() {
            painter.circle_filled(end, width / 2.0, colors.lane);
        }
        painter.add(Shape::line(points, Stroke::new(width, colors.lane)));
    }
    let lights: Vec<glam::Vec2> = world
        .query::<&Light>()
        .iter()
        .map(|light| light.position)
        .collect();
    for &light in &lights {
        for ring in 0..GLOW_RINGS {
            let reach = GLOW_REACH * (1.0 - ring as f32 / GLOW_RINGS as f32);
            let opacity = GLOW_OPACITY / GLOW_RINGS as f32;
            painter.circle_filled(
                view.screen(light),
                reach * view.scale,
                colors.light.gamma_multiply(opacity),
            );
        }
        painter.circle_filled(view.screen(light), LIGHT_CORE * view.scale, colors.light);
    }
    for treadmill in world.query::<&Treadmill>().iter() {
        paint_treadmill(&painter, view, treadmill, &colors);
    }
    for vehicle in world.query::<&Vehicle>().iter() {
        paint_trail(&painter, view, &vehicle.trail, colors.trail);
    }
    for (post, reed) in world.query::<(&Post, Option<&Reed>)>().iter() {
        let outcome = outcome(post, outcomes);
        match reed {
            Some(reed) => paint_reed(&painter, view, post, reed, outcome, &colors),
            None => paint_post(&painter, view, post, outcome, &colors),
        }
    }
    for (entity, vehicle) in world.query::<(Entity, &Vehicle)>().iter() {
        paint_vehicle(&painter, world, view, entity, vehicle, &lights, &colors);
    }
    let waiting = world.query::<&Route>().iter().any(|route| !route.running);
    if waiting && outcomes.is_none() {
        painter.text(
            view.screen(glam::Vec2::ZERO),
            Align2::CENTER_CENTER,
            WAITING,
            FontId::proportional(WAITING_SIZE),
            colors.label,
        );
    }
}

fn outcome(post: &Post, outcomes: Option<&Outcomes>) -> Option<bool> {
    let outcomes = outcomes?;
    let touched = post.touched_at?;
    outcomes
        .marks
        .iter()
        .filter(|mark| (mark.time - touched).abs() <= MARK_MATCH)
        .filter(|mark| mark.time + outcomes.settled <= outcomes.time)
        .min_by(|a, b| {
            (a.time - touched)
                .abs()
                .0
                .total_cmp(&(b.time - touched).abs().0)
        })
        .map(|mark| mark.right)
}

fn paint_post(
    painter: &egui::Painter,
    view: &View,
    post: &Post,
    outcome: Option<bool>,
    colors: &Colors,
) {
    let color = match outcome {
        Some(true) => colors.right,
        Some(false) => colors.wrong,
        None => colors.post,
    };
    let radius = POST_RADIUS * view.scale;
    let top = post.position + post.lean;
    painter.line_segment(
        [view.screen(post.position), view.screen(top)],
        Stroke::new(2.0 * radius, color),
    );
    painter.circle_filled(view.screen(post.position), radius, color);
    painter.circle(
        view.screen(top),
        radius,
        color,
        Stroke::new(OUTLINE_STROKE, colors.outline),
    );
    let pressed = post.lean.length() / LEAN;
    let Some(away) = post.lean.try_normalize() else {
        return;
    };
    for angle in IMPACT_ANGLES {
        let out = away.rotate(glam::Vec2::from_angle(angle));
        let from = top + out * POST_RADIUS * IMPACT_FROM;
        let to = from + out * POST_RADIUS * IMPACT_LENGTH * pressed;
        painter.line_segment(
            [view.screen(from), view.screen(to)],
            Stroke::new(OUTLINE_STROKE, color),
        );
    }
}

fn paint_treadmill(painter: &egui::Painter, view: &View, treadmill: &Treadmill, colors: &Colors) {
    let point = |x: f32, y: f32| view.screen(glam::Vec2::new(x, y));
    for x in [treadmill.back, treadmill.front] {
        painter.circle(
            point(x, 0.0),
            ROLLER_RADIUS * view.scale,
            colors.floor,
            Stroke::new(BELT_STROKE, colors.outline),
        );
    }
    let belt = Rect::from_two_pos(
        point(treadmill.back, BELT_HALF_WIDTH),
        point(treadmill.front, -BELT_HALF_WIDTH),
    );
    painter.rect(
        belt,
        0.0,
        colors.lane,
        Stroke::new(BELT_STROKE, colors.outline),
        StrokeKind::Inside,
    );
    let offset = treadmill.travel.rem_euclid(BELT_STRIPE);
    let mut x = treadmill.front - offset;
    while x > treadmill.back {
        painter.line_segment(
            [point(x, BELT_HALF_WIDTH), point(x, -BELT_HALF_WIDTH)],
            Stroke::new(BELT_STROKE, colors.wall),
        );
        x -= BELT_STRIPE;
    }
    painter.line_segment(
        [
            point(treadmill.front, BELT_HALF_WIDTH + BELT_WALL),
            point(treadmill.front, -BELT_HALF_WIDTH - BELT_WALL),
        ],
        Stroke::new(2.0 * BELT_WALL * view.scale, colors.post),
    );
}

fn paint_legs(
    painter: &egui::Painter,
    at: &impl Fn(f32, f32) -> Pos2,
    walker: &Walker,
    scale: f32,
    colors: &Colors,
) {
    let swing = walker.swing();
    for (index, root) in LEG_ROOTS.into_iter().enumerate() {
        for (side, leftward) in [1.0f32, -1.0].into_iter().enumerate() {
            let moving = (index + side) % 2 == (walker.strides % 2) as usize;
            let reach = match moving {
                true => -LEG_SWING + 2.0 * LEG_SWING * swing,
                false => LEG_SWING - 2.0 * LEG_SWING * swing,
            };
            painter.line_segment(
                [
                    at(root, leftward * BODY_HALF_WIDTH * 0.8),
                    at(root + reach, leftward * (BODY_HALF_WIDTH + LEG_REACH)),
                ],
                Stroke::new(LEG_STROKE * scale, colors.wheel),
            );
        }
    }
}

fn paint_reed(
    painter: &egui::Painter,
    view: &View,
    post: &Post,
    reed: &Reed,
    outcome: Option<bool>,
    colors: &Colors,
) {
    let root = match outcome {
        Some(true) => colors.right,
        Some(false) => colors.wrong,
        None => colors.post,
    };
    let (stalk, opacity) = match reed.flat {
        Some(flat) => (flat, FLAT_OPACITY),
        None => (reed.tip, 1.0),
    };
    let tip = view.screen(post.position + stalk);
    painter.line_segment(
        [view.screen(post.position), tip],
        Stroke::new(
            REED_STROKE * view.scale,
            colors.reed.gamma_multiply(opacity),
        ),
    );
    painter.circle_filled(
        tip,
        REED_HEAD * view.scale,
        colors.seed.gamma_multiply(opacity),
    );
    painter.circle(
        view.screen(post.position),
        REED_ROOT * POST_RADIUS * view.scale,
        root,
        Stroke::new(OUTLINE_STROKE, colors.outline),
    );
}

fn paint_trail(painter: &egui::Painter, view: &View, trail: &[glam::Vec2], color: Color32) {
    if trail.len() < 2 {
        return;
    }
    let piece = trail.len().div_ceil(TRAIL_PIECES).max(1);
    let pieces = trail.len().div_ceil(piece);
    for (index, start) in (0..trail.len() - 1).step_by(piece).enumerate() {
        let end = (start + piece + 1).min(trail.len());
        let points: Vec<Pos2> = trail[start..end]
            .iter()
            .map(|&point| view.screen(point))
            .collect();
        let opacity = TRAIL_OPACITY * (index + 1) as f32 / pieces as f32;
        painter.add(Shape::line(
            points,
            Stroke::new(TRAIL_STROKE, color.gamma_multiply(opacity)),
        ));
    }
}

fn paint_vehicle(
    painter: &egui::Painter,
    world: &World,
    view: &View,
    entity: Entity,
    vehicle: &Vehicle,
    lights: &[glam::Vec2],
    colors: &Colors,
) {
    let walker = world.get::<&Walker>(entity).ok();
    let shrink = 1.0 - DROP_SHRINK * walker.as_ref().map_or(0.0, |walker| walker.dropped);
    let at = |ahead: f32, leftward: f32| {
        view.screen(vehicle.to_arena(ahead * shrink, leftward * shrink))
    };
    if let Some(walker) = &walker {
        paint_legs(painter, &at, walker, view.scale * shrink, colors);
    }
    let mut sides: Vec<Side> = world
        .query::<&Wheel>()
        .iter()
        .filter(|wheel| wheel.vehicle == entity)
        .map(|wheel| wheel.side)
        .collect();
    if world.satisfies::<&Route>(entity) {
        sides = vec![Side::Left, Side::Right];
    }
    for whisker in world
        .query::<&Whisker>()
        .iter()
        .filter(|whisker| whisker.vehicle == entity)
    {
        let points: Vec<Pos2> = whisker
            .shape(vehicle)
            .into_iter()
            .map(|point| view.screen(point))
            .collect();
        let width = match whisker.touching {
            true => TOUCHING_STROKE,
            false => WHISKER_STROKE,
        };
        painter.add(Shape::line(points, Stroke::new(width, colors.whisker)));
    }
    let rolled = vehicle.roll.abs();
    let up = -vehicle.roll.signum();
    let half = BODY_HALF_WIDTH * (1.0 - SIDE_ON * rolled);
    let wheel = |leftward: f32| {
        let upright = leftward * vehicle.wheel_aside();
        let fallen = match leftward == up {
            true => up * half,
            false => -up * half * UNDERNEATH,
        };
        let aside = upright + (fallen - upright) * rolled;
        painter.line_segment(
            [
                at(WHEEL_AHEAD - WHEEL_HALF_LENGTH, aside),
                at(WHEEL_AHEAD + WHEEL_HALF_LENGTH, aside),
            ],
            Stroke::new(WHEEL_WIDTH * view.scale, colors.wheel),
        );
    };
    let on_top = |side: &Side| rolled > 0.5 && side.leftward() == up;
    for side in sides.iter().filter(|side| !on_top(side)) {
        wheel(side.leftward());
    }
    let body = vec![
        at(BODY_FRONT, half),
        at(BODY_BACK, half),
        at(BODY_BACK, -half),
        at(BODY_FRONT, -half),
    ];
    painter.add(Shape::convex_polygon(
        body,
        colors.body,
        Stroke::new(OUTLINE_STROKE, colors.outline),
    ));
    for side in sides.iter().filter(|side| on_top(side)) {
        wheel(side.leftward());
    }
    for sensor in world
        .query::<&LightSensor>()
        .iter()
        .filter(|sensor| sensor.vehicle == entity)
    {
        let seen = light_seen(
            lights,
            vehicle.sensor_position(sensor.side),
            vehicle.sensor_heading(sensor.side),
        ) as f32;
        let center = at(SENSOR_AHEAD, sensor.side.leftward() * SENSOR_ASIDE);
        painter.circle_filled(
            center,
            EYE_GLOW * view.scale,
            colors.light.gamma_multiply(0.5 * seen),
        );
        painter.circle(
            center,
            EYE_RADIUS * view.scale,
            colors.eye.lerp_to_gamma(colors.light, seen),
            Stroke::new(EYE_STROKE, colors.outline),
        );
    }
    for (whisker_entity, whisker) in world.query::<(Entity, &Whisker)>().iter() {
        if whisker.vehicle != entity {
            continue;
        }
        let Ok(label) = world.get::<&Label>(whisker_entity) else {
            continue;
        };
        let shape = whisker.shape(vehicle);
        let (Some(&tip), Some(&before)) = (shape.last(), shape.iter().rev().nth(1)) else {
            continue;
        };
        let outward = (view.screen(tip) - view.screen(before)).normalized();
        painter.text(
            view.screen(tip) + outward * WHISKER_LABEL_GAP,
            Align2::CENTER_CENTER,
            &label.text,
            FontId::proportional(WHISKER_LABEL_SIZE),
            colors.label,
        );
    }
    if let Ok(label) = world.get::<&Label>(entity) {
        if !label.text.is_empty() {
            let below = vehicle.position - glam::Vec2::Y * LABEL_GAP;
            painter.text(
                view.screen(below),
                Align2::CENTER_TOP,
                &label.text,
                FontId::proportional(LABEL_SIZE),
                colors.label,
            );
        }
    }
}
