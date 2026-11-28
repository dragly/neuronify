mod arena_panel;
mod attach_ring;
mod author_panel;
mod challenge_panel;
mod empty_scene;
mod hitboxes;
mod hold_ring;
pub(crate) mod icons;
pub(crate) mod inspector;
mod loupe;
mod playback;
mod rail;
mod replay_row;
mod sheet;
mod stimulate_pulse;
pub(crate) mod style;
#[cfg(test)]
mod tests;
pub(crate) mod text_field;
pub(crate) mod widgets;

use egui::{
    pos2, vec2, Align, Align2, Color32, Context, Id, Key, KeyboardShortcut, Layout, Modifiers,
    Order, Pos2, Rect, Response, RichText, ScrollArea, Sense, Ui, Vec2, WidgetInfo, WidgetType,
};
use hecs::{Entity, World};
use visula::winit::dpi::PhysicalPosition;

use crate::components::{
    Celsius, ConnectionDirection, ConnectionView, Hertz, Milliseconds, NeuronDisplay, Preparation,
    Seconds, Setting, Temperature,
};
use crate::editor::Editor;
use crate::links;
use crate::rendering::Theme;
use crate::tools::Tool;
pub use arena_panel::has_arena;
use arena_panel::ArenaPanel;
pub use attach_ring::{dwell_progress, AttachBurst, AttachRing, WAITING};
pub use author_panel::AuthorChoice;
use author_panel::AuthorPanel;
use challenge_panel::ChallengePanel;
pub use challenge_panel::{paint_stars, star_goals, ChallengeChoice, ChallengeView};
use empty_scene::EmptyScene;
pub use hitboxes::{paint_hitboxes, reach_slider};
pub use hold_ring::{paint_hold_ring, HoldRing, Look};
use icons::Icon;
use inspector::{Inspector, Placement};
pub use loupe::{
    paint_cursor_ring, paint_loupe, prepare_loupe, LoupeCorner, LoupeFocus, LoupeView, Subject,
    LOUPE_DELAY, LOUPE_SNAP,
};
use playback::BAR_HEIGHT;
use rail::{Rail, POPOVER_GAP, RAIL_WIDTH, TOOL_BAR_HEIGHT, TOOL_BAR_MARGIN};
pub use replay_row::{ReplayChoice, ReplayView};
use style::{Chrome, MARGIN, PANEL_RADIUS};
use widgets::{heading, icon_row, segmented, separator, switch};

const FAB_SIZE: f32 = 46.0;
const FAB_GAP: f32 = 8.0;
const ICON_SIZE: f32 = 22.0;
const DISABLED_OPACITY: f32 = 0.45;
const MENU_WIDTH: f32 = 232.0;
const MENU_PADDING: i8 = 6;
const MENU_ROW_HEIGHT: f32 = 34.0;
const COMPACT_WIDTH: f32 = 640.0;
const COMPACT_HEIGHT: f32 = 560.0;
const HINT_GAP: f32 = 20.0;
const HINT_PADDING: i8 = 8;
const FIRE_HINT: &str = "Pick Stimulate, then press the neuron";
const UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
const REDO: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
const REDO_Y: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);

#[derive(Debug, PartialEq)]
pub enum MenuChoice {
    Open,
    Save,
    Share,
    Examples,
    About,
    Challenge(ChallengeChoice),
    Author(AuthorChoice),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Saving {
    Save,
    SaveOrShare,
    Share,
}

pub struct Controls<'a> {
    pub editor: &'a mut Editor,
    pub world: &'a mut World,
    pub theme: &'a mut Theme,
    pub time: Milliseconds,
    pub running: &'a mut bool,
    pub speed: &'a mut f64,
    pub fps: Hertz,
    pub saving: Saving,
    pub stimulate_pulse: Option<Seconds>,
    pub challenge: Option<ChallengeView<'a>>,
    pub authoring: bool,
    pub replayed: Option<&'a World>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Panels {
    pub rail: bool,
    pub arena: bool,
    pub small_arena: bool,
    pub challenge: bool,
    pub authoring: bool,
}

impl Panels {
    pub fn of(world: &World, rail: bool, challenge: bool, authoring: bool) -> Panels {
        Panels {
            rail,
            arena: has_arena(world),
            small_arena: world
                .query::<&crate::arena::Route>()
                .iter()
                .next()
                .is_some(),
            challenge: challenge || authoring,
            authoring,
        }
    }

    pub fn challenge_rect(self, screen: Rect) -> Option<Rect> {
        match (self.challenge, self.authoring) {
            (_, true) => Some(challenge_panel::author_rect(screen, self.rail)),
            (true, false) => Some(challenge_panel::rect(screen, self.rail)),
            (false, false) => None,
        }
    }
}

#[derive(Default)]
pub struct Gui {
    rail: Rail,
    inspector: Inspector,
    arena_panel: ArenaPanel,
    challenge_panel: ChallengePanel,
    author_panel: AuthorPanel,
    menu_open: bool,
    playback_open: bool,
    empty_scene: EmptyScene,
}

impl Gui {
    fn panels(&self, controls: &Controls, rail: bool) -> Panels {
        Panels::of(
            controls.world,
            rail && self.rail.is_shown(),
            controls.challenge.is_some(),
            controls.authoring,
        )
    }

    fn show_scene(
        &mut self,
        context: &Context,
        theme: Theme,
        controls: &mut Controls,
        panels: Panels,
    ) {
        let replay = controls
            .challenge
            .as_ref()
            .and_then(|view| view.replay.as_ref());
        match (controls.replayed, replay) {
            (Some(replayed), Some(replay)) => {
                let outcomes = arena_panel::Outcomes {
                    marks: replay.marks,
                    time: replay.time,
                    settled: replay_row::SETTLED,
                };
                self.arena_panel
                    .show_replay(context, theme, replayed, panels, &outcomes)
            }
            _ => self
                .arena_panel
                .show(context, theme, controls.world, panels),
        }
    }

    fn show_challenge(
        &mut self,
        context: &Context,
        theme: Theme,
        controls: &Controls,
        panels: Panels,
    ) -> Option<MenuChoice> {
        if controls.authoring {
            return self
                .author_panel
                .show(
                    context,
                    theme,
                    controls.world,
                    controls.editor.selection,
                    panels.rail,
                )
                .map(MenuChoice::Author);
        }
        let view = controls.challenge.as_ref()?;
        self.challenge_panel
            .show(context, theme, view, panels.rail)
            .map(MenuChoice::Challenge)
    }

    pub fn forget_world(&mut self) {
        self.empty_scene.forget();
    }

    pub fn rail_shown(&self) -> bool {
        self.rail.is_shown()
    }

    pub fn show(&mut self, context: &Context, controls: Controls) -> Option<MenuChoice> {
        if controls.editor.selection.is_some() && !controls.editor.tool.edits() {
            controls.editor.tool = Tool::Edit;
        }
        history_shortcuts(context, controls.editor, controls.world);
        self.rail.shortcuts(context, controls.editor);
        if is_compact(context.content_rect()) {
            self.compact(context, controls)
        } else {
            self.wide(context, controls)
        }
    }

    fn wide(&mut self, context: &Context, mut controls: Controls) -> Option<MenuChoice> {
        let theme = *controls.theme;
        let chrome = Chrome::of(theme);
        let editing = controls.editor.tool.edits();
        let mut choice = None;
        if corner_buttons(context, theme) {
            choice = Some(MenuChoice::Examples);
        }
        if editing {
            floating(
                context,
                "history_buttons",
                Align2::RIGHT_BOTTOM,
                vec2(-(MARGIN + FAB_SIZE + FAB_GAP), -MARGIN),
                |ui| history_buttons(ui, chrome, controls.editor, controls.world),
            );
        }
        let rail = self.rail.show(
            context,
            theme,
            self.menu_open,
            controls.editor,
            controls.world,
        );
        if let Some(invitation) = self
            .empty_scene
            .invitation(controls.world, controls.editor.tool)
        {
            let canvas = canvas_area(context.content_rect(), self.panels(&controls, true));
            empty_scene::message(context, theme, canvas, invitation);
            if let Some(add) = rail.add.filter(|_| !self.rail.is_open() && !self.menu_open) {
                empty_scene::callout(context, theme, add, false);
            }
        }
        let quiet = !self.rail.is_open() && !self.menu_open;
        if let (Some(age), Some(stimulate)) = (controls.stimulate_pulse, rail.stimulate) {
            if quiet {
                stimulate_pulse::paint(context, theme, stimulate, age);
            }
        }
        let menu_button = rail.menu.map(|menu| {
            let position = pos2(
                rail.rect.right() + POPOVER_GAP,
                menu.rect.top() - MENU_PADDING as f32,
            );
            (menu, position)
        });
        self.inspector.show(
            context,
            theme,
            controls.world,
            controls.editor,
            controls.time,
            Placement::Panel,
        );
        let panels = self.panels(&controls, true);
        self.show_scene(context, theme, &mut controls, panels);
        let screen = context.content_rect();
        let canvas = canvas_area(screen, panels);
        if let Some(picked) = self.show_challenge(context, theme, &controls, panels) {
            choice = Some(picked);
        }
        let shift = canvas.center().x - screen.center().x;
        playback::bar(
            context,
            theme,
            Align2::CENTER_BOTTOM,
            vec2(shift, -MARGIN),
            controls.running,
            controls.speed,
            controls.time,
        );
        let Some((menu_button, menu_position)) = menu_button else {
            self.menu_open = false;
            return choice;
        };
        let picked = self.menu(
            context,
            &menu_button,
            (Align2::LEFT_TOP, menu_position),
            &mut controls,
        );
        choice.or(picked)
    }

    fn compact(&mut self, context: &Context, mut controls: Controls) -> Option<MenuChoice> {
        let theme = *controls.theme;
        let chrome = Chrome::of(theme);
        let editing = controls.editor.tool.edits();
        let mut choice = None;
        let back = floating(
            context,
            "back_button",
            Align2::LEFT_TOP,
            vec2(MARGIN, MARGIN),
            |ui| fab(ui, chrome, Icon::Back, "Examples", false),
        );
        if back.clicked() {
            choice = Some(MenuChoice::Examples);
        }
        let more_inset = if editing {
            MARGIN + FAB_SIZE + FAB_GAP
        } else {
            MARGIN
        };
        let open = self.menu_open;
        let more = floating(
            context,
            "more_button",
            Align2::RIGHT_TOP,
            vec2(-more_inset, MARGIN),
            |ui| fab(ui, chrome, Icon::More, "More", open),
        );
        if editing {
            let done = floating(
                context,
                "done_button",
                Align2::RIGHT_TOP,
                vec2(-MARGIN, MARGIN),
                |ui| fab(ui, chrome, Icon::Check, "Done", true),
            );
            if done.clicked() {
                controls.editor.selection = None;
                controls.editor.tool = Tool::View;
                self.rail.close();
            }
            floating(
                context,
                "history_buttons",
                Align2::RIGHT_TOP,
                vec2(-(more_inset + FAB_SIZE + FAB_GAP), MARGIN),
                |ui| history_buttons(ui, chrome, controls.editor, controls.world),
            );
        }
        let bar = self.rail.bar(
            context,
            theme,
            controls.editor,
            controls.world,
            &mut self.playback_open,
        );
        let add = bar.add;
        let quiet = !self.rail.is_open() && !self.playback_open && !self.menu_open;
        if let (Some(age), Some(stimulate)) = (controls.stimulate_pulse, bar.stimulate) {
            if quiet {
                stimulate_pulse::paint(context, theme, stimulate, age);
            }
        }
        let invitation = self
            .empty_scene
            .invitation(controls.world, controls.editor.tool);
        if let Some(invitation) = invitation.filter(|_| !self.rail.is_open()) {
            let canvas = canvas_area(context.content_rect(), self.panels(&controls, false));
            empty_scene::message(context, theme, canvas, invitation);
            if let Some(add) = add.filter(|_| !self.playback_open && !self.menu_open) {
                empty_scene::callout(context, theme, add, true);
            }
        }
        let panels = self.panels(&controls, false);
        self.show_scene(context, theme, &mut controls, panels);
        if let Some(picked) = self.show_challenge(context, theme, &controls, panels) {
            choice = Some(picked);
        }
        if self.playback_open {
            playback::bar(
                context,
                theme,
                Align2::CENTER_BOTTOM,
                vec2(0.0, -(TOOL_BAR_MARGIN + TOOL_BAR_HEIGHT + FAB_GAP)),
                controls.running,
                controls.speed,
                controls.time,
            );
        }
        self.inspector.show(
            context,
            theme,
            controls.world,
            controls.editor,
            controls.time,
            Placement::Sheet,
        );
        let position = pos2(more.rect.right(), more.rect.bottom() + FAB_GAP);
        let picked = self.menu(context, &more, (Align2::RIGHT_TOP, position), &mut controls);
        choice.or(picked)
    }

    fn menu(
        &mut self,
        context: &Context,
        button: &Response,
        (pivot, position): (Align2, Pos2),
        controls: &mut Controls,
    ) -> Option<MenuChoice> {
        if button.clicked() {
            self.menu_open = !self.menu_open;
        }
        if !self.menu_open {
            return None;
        }
        let (picked, opened_link, rect) = menu(context, pivot, position, controls);
        let pressed_elsewhere = context.input(|input| {
            input.pointer.any_pressed()
                && input.pointer.interact_pos().is_some_and(|position| {
                    !rect.contains(position) && !button.rect.contains(position)
                })
        });
        if picked.is_some() || opened_link || pressed_elsewhere {
            self.menu_open = false;
        }
        picked
    }
}

pub fn chrome(theme: Theme) -> &'static Chrome {
    Chrome::of(theme)
}

pub fn paint_lock(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let body = Rect::from_center_size(center + vec2(0.0, size * 0.18), vec2(size, size * 0.72));
    painter.rect_filled(body, size * 0.12, color);
    let shackle: Vec<Pos2> = (0..=16)
        .map(|step| {
            let angle = std::f32::consts::PI * step as f32 / 16.0;
            center
                + vec2(
                    -angle.cos() * size * 0.3,
                    -size * 0.18 - angle.sin() * size * 0.38,
                )
        })
        .collect();
    painter.add(egui::Shape::line(
        [
            vec![center + vec2(-size * 0.3, size * 0.0)],
            shackle,
            vec![center + vec2(size * 0.3, size * 0.0)],
        ]
        .concat(),
        egui::Stroke::new(size * 0.13, color),
    ));
}

pub fn is_compact(screen: Rect) -> bool {
    screen.width() < COMPACT_WIDTH || screen.height() < COMPACT_HEIGHT
}

pub fn canvas_area(screen: Rect, panels: Panels) -> Rect {
    let mut area = screen;
    let compact = is_compact(screen);
    if compact {
        area.min.y += MARGIN + FAB_SIZE;
        area.max.y -= TOOL_BAR_MARGIN + TOOL_BAR_HEIGHT;
    } else {
        if panels.rail {
            area.min.x += MARGIN + RAIL_WIDTH;
        }
        area.max.y -= MARGIN + BAR_HEIGHT;
    }
    if let Some(challenge) = panels.challenge_rect(screen) {
        match compact {
            true => area.min.y = area.min.y.max(challenge.bottom()),
            false => area.min.x = area.min.x.max(challenge.right()),
        }
    }
    if panels.arena {
        let arena = arena_panel::layout(screen, panels);
        match arena.beside {
            true => area.min.x = area.min.x.max(arena.panel.right()),
            false => area.min.y = area.min.y.max(arena.panel.bottom()),
        }
    }
    area
}

pub fn takes_press(application: &visula::Application, position: PhysicalPosition<f64>) -> bool {
    let context = application.egui_renderer.state.egui_ctx();
    let point = pos2(position.x as f32, position.y as f32) / context.pixels_per_point();
    let radius = context.global_style().interaction.interact_radius;
    context.memory(|memory| {
        memory.areas().visible_layer_ids().into_iter().any(|layer| {
            layer.order != Order::Background
                && memory
                    .area_rect(layer.id)
                    .is_some_and(|rect| rect.distance_to_pos(point) <= radius)
        })
    })
}

fn warm(
    editor: &mut Editor,
    world: &mut World,
    temperature: Temperature,
    warmed: bool,
    settled: bool,
) {
    let stored = world.query::<Entity>().with::<&Temperature>().iter().next();
    let stored = match stored {
        Some(entity) => entity,
        None if warmed => world.spawn((Temperature::of(world),)),
        None => return,
    };
    editor.adjust(world, stored, settled, || {
        if warmed {
            if let Ok(mut celsius) = world.get::<&mut Temperature>(stored) {
                *celsius = temperature;
            }
        }
        warmed
    });
}

pub struct FileError {
    title: &'static str,
    message: String,
}

impl FileError {
    pub fn load(message: String) -> FileError {
        FileError {
            title: "Could not load file",
            message,
        }
    }

    pub fn save(message: String) -> FileError {
        FileError {
            title: "Could not save file",
            message,
        }
    }
}

pub fn file_error(context: &Context, error: &mut Option<FileError>) {
    let Some(shown) = error.as_ref() else {
        return;
    };
    let mut open = true;
    egui::Window::new(shown.title)
        .open(&mut open)
        .show(context, |ui| {
            ui.label(&shown.message);
        });
    if !open {
        *error = None;
    }
}

pub fn fire_hint(context: &Context, theme: Theme, tip: Pos2, shown: f32) {
    let chrome = Chrome::of(theme);
    egui::Area::new(Id::new("fire_hint"))
        .order(Order::Tooltip)
        .interactable(false)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(tip - vec2(0.0, HINT_GAP))
        .show(context, |ui| {
            ui.multiply_opacity(shown);
            chrome.panel_frame(HINT_PADDING).show(ui, |ui| {
                let text = RichText::new(FIRE_HINT).color(chrome.text);
                ui.add(egui::Label::new(text).extend());
            });
        });
}

pub fn connection_hint(context: &Context, theme: Theme, tip: Pos2, shown: f32, neuron: bool) {
    let chrome = Chrome::of(theme);
    let text = match neuron {
        true => "Drag from a neuron to connect",
        false => "Drag to connect",
    };
    egui::Area::new(Id::new("connection_hint"))
        .order(Order::Tooltip)
        .interactable(false)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(tip - vec2(0.0, HINT_GAP))
        .show(context, |ui| {
            ui.multiply_opacity(shown);
            chrome.panel_frame(HINT_PADDING).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(text).color(chrome.text)).extend());
            });
        });
}

fn fab(ui: &mut Ui, chrome: &Chrome, icon: Icon, label: &str, on: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(FAB_SIZE), Sense::click());
    let (fill, color) = if on {
        (chrome.accent, chrome.on_accent)
    } else if response.hovered() {
        (chrome.hovered, chrome.text)
    } else {
        (chrome.panel, chrome.text)
    };
    paint_fab(ui, chrome, icon, rect, fill, color);
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, on, label));
    response.on_hover_text(label)
}

fn action_fab(
    ui: &mut Ui,
    chrome: &Chrome,
    icon: Icon,
    label: &str,
    shortcut: &KeyboardShortcut,
    enabled: bool,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(FAB_SIZE), sense);
    let (fill, color) = if !enabled {
        (
            chrome.panel,
            chrome.subtext.gamma_multiply(DISABLED_OPACITY),
        )
    } else if response.hovered() {
        (chrome.hovered, chrome.text)
    } else {
        (chrome.panel, chrome.text)
    };
    paint_fab(ui, chrome, icon, rect, fill, color);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    let shortcut = ui.ctx().format_shortcut(shortcut);
    response.on_hover_text(format!("{label} ({shortcut})"))
}

fn paint_fab(ui: &Ui, chrome: &Chrome, icon: Icon, rect: Rect, fill: Color32, color: Color32) {
    chrome.paint_floating(ui.painter(), rect, PANEL_RADIUS, fill);
    icons::paint_icon(
        ui.painter(),
        icon,
        Rect::from_center_size(rect.center(), Vec2::splat(ICON_SIZE)),
        color,
    );
}

fn history_buttons(
    ui: &mut Ui,
    chrome: &Chrome,
    editor: &mut Editor,
    world: &mut World,
) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = FAB_GAP;
        if action_fab(ui, chrome, Icon::Undo, "Undo", &UNDO, editor.can_undo()).clicked() {
            editor.undo(world);
        }
        if action_fab(ui, chrome, Icon::Redo, "Redo", &REDO, editor.can_redo()).clicked() {
            editor.redo(world);
        }
    })
    .response
}

fn history_shortcuts(context: &Context, editor: &mut Editor, world: &mut World) {
    if context.egui_wants_keyboard_input() {
        return;
    }
    let redo =
        context.input_mut(|input| input.consume_shortcut(&REDO) || input.consume_shortcut(&REDO_Y));
    if redo {
        editor.redo(world);
    } else if context.input_mut(|input| input.consume_shortcut(&UNDO)) {
        editor.undo(world);
    }
}

fn floating(
    context: &Context,
    id: &str,
    anchor: Align2,
    offset: Vec2,
    contents: impl FnOnce(&mut Ui) -> Response,
) -> Response {
    egui::Area::new(Id::new(id))
        .anchor(anchor, offset)
        .show(context, contents)
        .inner
}

fn corner_buttons(context: &Context, theme: Theme) -> bool {
    let chrome = Chrome::of(theme);
    let mut examples_clicked = false;
    egui::Area::new("corner_buttons".into())
        .anchor(Align2::RIGHT_BOTTOM, [-MARGIN, -MARGIN])
        .show(context, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = FAB_GAP;
                examples_clicked = fab(ui, chrome, Icon::Grid, "Examples", false).clicked();
            });
        });
    examples_clicked
}

fn menu(
    context: &Context,
    pivot: Align2,
    position: Pos2,
    controls: &mut Controls,
) -> (Option<MenuChoice>, bool, Rect) {
    let chrome = Chrome::of(*controls.theme);
    let saving = controls.saving;
    let mut picked = None;
    let mut opened_link = false;
    let frame = chrome.panel_frame(MENU_PADDING);
    let room =
        (context.content_rect().bottom() - MARGIN - position.y - frame.total_margin().sum().y)
            .max(MENU_ROW_HEIGHT);
    let rect = egui::Area::new(Id::new("menu"))
        .order(Order::Foreground)
        .pivot(pivot)
        .fixed_pos(position)
        .show(context, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(MENU_WIDTH);
                ScrollArea::vertical().max_height(room).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                    if icon_row(ui, chrome, Icon::Folder, "Open…").clicked() {
                        picked = Some(MenuChoice::Open);
                    }
                    if saving != Saving::Share
                        && icon_row(ui, chrome, Icon::Save, "Save…").clicked()
                    {
                        picked = Some(MenuChoice::Save);
                    }
                    if saving != Saving::Save
                        && icon_row(ui, chrome, Icon::Share, "Share…").clicked()
                    {
                        picked = Some(MenuChoice::Share);
                    }
                    if icon_row(ui, chrome, Icon::Grid, "Examples").clicked() {
                        picked = Some(MenuChoice::Examples);
                    }
                    let solved = controls
                        .challenge
                        .as_ref()
                        .is_some_and(|view| !view.challenge.is_custom());
                    if solved
                        && icon_row(ui, chrome, Icon::Eye, challenge_panel::SHOW_SOLUTION).clicked()
                    {
                        picked = Some(MenuChoice::Challenge(ChallengeChoice::Solution));
                    }
                    if icon_row(ui, chrome, Icon::Info, "About Neuronify").clicked() {
                        picked = Some(MenuChoice::About);
                    }
                    let support = icon_row(ui, chrome, Icon::Heart, "Support Neuronify");
                    links::open_on_click(&support, links::SUPPORT);
                    opened_link = support.clicked();
                    separator(ui, chrome);
                    heading(ui, chrome, "View", 8.0);
                    labelled_row(ui, chrome, "Theme", |ui| {
                        segmented(
                            ui,
                            chrome,
                            "theme",
                            controls.theme,
                            &[(Theme::Dark, "Dark"), (Theme::Light, "Light")],
                        );
                    });
                    let mut connection_view = ConnectionView::of(controls.world);
                    stacked_row(ui, chrome, "Connections", |ui| {
                        segmented(
                            ui,
                            chrome,
                            "connections",
                            &mut connection_view,
                            &[
                                (ConnectionView::All, "All"),
                                (ConnectionView::LastSelected, "Last selected"),
                                (ConnectionView::Rings, "Rings"),
                                (ConnectionView::None, "None"),
                            ],
                        );
                    });
                    if connection_view != ConnectionView::of(controls.world) {
                        connection_view.set_in(controls.world);
                        controls.editor.mark_settings_changed();
                    }
                    if matches!(
                        connection_view,
                        ConnectionView::LastSelected | ConnectionView::Rings
                    ) {
                        let mut direction = ConnectionDirection::of(controls.world);
                        stacked_row(ui, chrome, "Direction", |ui| {
                            segmented(
                                ui,
                                chrome,
                                "direction",
                                &mut direction,
                                &[
                                    (ConnectionDirection::Both, "Both"),
                                    (ConnectionDirection::Inputs, "Inputs"),
                                    (ConnectionDirection::Outputs, "Outputs"),
                                ],
                            );
                        });
                        if direction != ConnectionDirection::of(controls.world) {
                            direction.set_in(controls.world);
                            controls.editor.mark_settings_changed();
                        }
                    }
                    let mut display = NeuronDisplay::of(controls.world);
                    let voltage = switch(ui, chrome, "Show voltage", &mut display.voltage);
                    let firing_rate =
                        switch(ui, chrome, "Show firing rate", &mut display.firing_rate);
                    let proportions = switch(
                        ui,
                        chrome,
                        "True proportions",
                        &mut display.true_proportions,
                    );
                    if voltage.changed() || firing_rate.changed() || proportions.changed() {
                        display.set_in(controls.world);
                        controls.editor.mark_settings_changed();
                    }
                    labelled_row(ui, chrome, "Frame rate", |ui| {
                        ui.label(
                            RichText::new(format!("{:.0} fps", controls.fps.0))
                                .size(13.0)
                                .color(chrome.subtext),
                        );
                    });
                    separator(ui, chrome);
                    heading(ui, chrome, "Simulation", 8.0);
                    let preparation = Preparation::of(controls.world);
                    let mut chosen = preparation;
                    let mut temperature = Temperature::of(controls.world);
                    let warmed = egui::Frame::new()
                        .inner_margin(egui::Margin {
                            left: 8,
                            right: 4,
                            top: 0,
                            bottom: 0,
                        })
                        .show(ui, |ui| {
                            inspector::choice(
                                ui,
                                chrome,
                                crate::settings::Setting::CHANNELS,
                                &mut chosen,
                                &[
                                    (Preparation::Squid, "Squid"),
                                    (Preparation::Mammal, "Mammal"),
                                ],
                            );
                            inspector::parameter(
                                ui,
                                chrome,
                                crate::settings::Setting::TEMPERATURE,
                                &mut temperature.celsius,
                                preparation.temperatures(),
                                |celsius: Celsius| format!("{:.1} °C", celsius.0),
                            )
                        })
                        .inner;
                    if chosen != preparation {
                        controls.editor.prepare(controls.world, chosen);
                    } else {
                        let settled = !ui.ctx().egui_wants_keyboard_input()
                            && !ui.input(|input| input.pointer.any_down());
                        warm(
                            controls.editor,
                            controls.world,
                            temperature,
                            warmed,
                            settled,
                        );
                    }
                });
            });
        })
        .response
        .rect;
    (picked, opened_link, rect)
}

fn stacked_row(ui: &mut Ui, chrome: &Chrome, label: &str, value: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), MENU_ROW_HEIGHT),
        Layout::left_to_right(Align::Max),
        |ui| {
            ui.add_space(8.0);
            ui.label(RichText::new(label).size(13.5).color(chrome.text));
        },
    );
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), MENU_ROW_HEIGHT),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.add_space(8.0);
            value(ui);
        },
    );
}

fn labelled_row(ui: &mut Ui, chrome: &Chrome, label: &str, value: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), MENU_ROW_HEIGHT),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.add_space(8.0);
            ui.label(RichText::new(label).size(13.5).color(chrome.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(4.0);
                value(ui);
            });
        },
    );
}
