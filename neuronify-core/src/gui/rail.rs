use std::ops::RangeInclusive;
use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{
    pos2, vec2, Align, Align2, Color32, Context, Event, FontId, Frame, Galley, Id, Key, Margin,
    Order, Painter, Pos2, Rect, Response, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, WidgetType,
};
use hecs::World;

use crate::components::Nanoamperes;
use crate::editor::Editor;
use crate::elements::Element;
use crate::rendering::Theme;
use crate::settings::Setting;
use crate::tools::{ConnectionMode, Morphology, Tool, ToolGroup};

use super::icons::{paint_connection_mode, paint_icon, paint_morphology, paint_tool, Icon};
use super::inspector::logarithmic_parameter;
use super::playback::BAR_HEIGHT;
use super::sheet::{self, Sheet, HANDLE_HEIGHT};
use super::style::{Chrome, MARGIN, PANEL_RADIUS};
use super::widgets::{heading, paint_flyout_marker, separator, ROW_INSET, ROW_RADIUS};
use super::Hosting;

pub const RAIL_WIDTH: f32 = 64.0;
pub const POPOVER_GAP: f32 = 10.0;
pub const TOOL_BAR_HEIGHT: f32 = ITEM_HEIGHT + 2.0 * RAIL_PADDING as f32;
pub const TOOL_BAR_MARGIN: f32 = 8.0;
const TOOL_BAR_SLOTS: usize = 5;
const TILE_HEIGHT: f32 = 78.0;
const TILE_GLYPH: f32 = 34.0;
const TILES_PER_ROW: usize = 4;
const SHEET_HEIGHT: f32 = 0.8;

const RAIL_PADDING: i8 = 6;
const HIDE_HEIGHT: f32 = 22.0;
const HIDE_ICON: f32 = 14.0;
const HIDE_OPACITY: f32 = 0.6;
const SHOW_SIZE: f32 = 40.0;
const HEADING_HEIGHT: f32 = 22.0;
const CHEVRON: f32 = 3.0;
const FOLD_HEIGHT: f32 = 36.0;
const DEPRECATED: &str = "Deprecated";
const ITEM_HEIGHT: f32 = 52.0;
const ITEM_RADIUS: u8 = 10;
const ITEM_ICON: f32 = 24.0;
const STROKE_BUTTON: f32 = 44.0;
const STROKE_RING: f32 = 1.5;
const STROKE_HEADING: &str = "Stroke";
pub const STROKE_ID: &str = "stroke";
const FLYOUT_WIDTH: f32 = 272.0;
const FLYOUT_PADDING: i8 = 8;
const OPTION_GLYPH: f32 = 34.0;
const OPTION_INSET: f32 = 8.0;
const CARD_SPACING: f32 = 6.0;
const CARD_GAP: f32 = 6.0;
const CARD_PICTURE: Vec2 = vec2(80.0, 40.0);
const TOUCH_CURRENTS: (RangeInclusive<Nanoamperes>, Nanoamperes) =
    (Nanoamperes(0.0)..=Nanoamperes(1.0), Nanoamperes(0.01));
const STIMULUS_HINT: &str = "Press and drag to place a stimulus and connect it to a neuron.";
const CONNECTION_MODES: [ConnectionMode; 3] = [
    ConnectionMode::One,
    ConnectionMode::Chain,
    ConnectionMode::FanOut,
];

fn mode_label(mode: ConnectionMode) -> &'static str {
    match mode {
        ConnectionMode::One => "Single",
        ConnectionMode::Chain => "Chain",
        ConnectionMode::FanOut => "Spread",
    }
}

fn mode_hint(mode: ConnectionMode) -> &'static str {
    match mode {
        ConnectionMode::One => "Connect to a single neuron",
        ConnectionMode::Chain => "Connect in a chain by pausing briefly on each neuron",
        ConnectionMode::FanOut => {
            "Connect one source to several neurons by pausing briefly on each"
        }
    }
}

enum Intro {
    Morphology,
    Hint(&'static str),
}

struct AddSection {
    label: &'static str,
    intro: Option<Intro>,
    tools: Vec<Tool>,
}

impl AddSection {
    fn all(morphology: Morphology) -> [AddSection; 4] {
        let group = |group: ToolGroup, intro| AddSection {
            label: group.label(),
            intro,
            tools: group.offered(morphology).collect(),
        };
        [
            group(ToolGroup::Neurons, Some(Intro::Morphology)),
            group(ToolGroup::Stimuli, Some(Intro::Hint(STIMULUS_HINT))),
            group(ToolGroup::Connections, None),
            AddSection {
                label: "Measure and annotate",
                intro: None,
                tools: ToolGroup::Meters
                    .tools()
                    .iter()
                    .copied()
                    .chain([Tool::Place(Element::Note)])
                    .collect(),
            },
        ]
    }

    fn deprecated() -> Vec<Tool> {
        [
            ToolGroup::Neurons,
            ToolGroup::Stimuli,
            ToolGroup::Connections,
            ToolGroup::Meters,
        ]
        .iter()
        .flat_map(|group| group.deprecated())
        .copied()
        .collect()
    }

    fn intro(&self, ui: &mut Ui, chrome: &Chrome, theme: Theme, editor: &mut Editor, inset: f32) {
        match self.intro {
            Some(Intro::Morphology) => morphology_picker(ui, chrome, theme, editor, inset),
            Some(Intro::Hint(text)) => hint(ui, chrome, text, inset),
            None => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Tool(Tool),
    Group(ToolGroup),
}

const STIMULATION: Slot = Slot::Tool(Tool::Stimulate);
const ADD_SECTION: usize = 1;

const SECTIONS: [&[(Slot, Key)]; 2] = [
    &[
        (Slot::Tool(Tool::View), Key::H),
        (Slot::Tool(Tool::Edit), Key::V),
        (Slot::Tool(Tool::Stimulate), Key::S),
        (Slot::Tool(Tool::Erase), Key::E),
    ],
    &[
        (Slot::Group(ToolGroup::Neurons), Key::N),
        (Slot::Group(ToolGroup::Stimuli), Key::I),
        (Slot::Group(ToolGroup::Connections), Key::C),
        (Slot::Group(ToolGroup::Meters), Key::M),
        (Slot::Tool(Tool::Place(Element::Note)), Key::T),
    ],
];

pub struct RailResponse {
    pub rect: Rect,
    pub buttons: Option<RailButtons>,
}

pub struct RailButtons {
    pub menu: Response,
    pub add: Rect,
    pub stimulate: Rect,
}

pub struct BarResponse {
    pub add: Rect,
    pub stimulate: Rect,
}

#[derive(Default)]
pub struct Rail {
    hosting: Hosting,
    flyout: Option<Slot>,
    adding: bool,
    sheet: Sheet,
    recent: Vec<Tool>,
    hidden: bool,
    folded: bool,
    stroke_open: bool,
    deprecated: bool,
}

impl Rail {
    pub fn new(hosting: Hosting) -> Rail {
        Rail {
            hosting,
            ..Default::default()
        }
    }

    pub fn is_open(&self) -> bool {
        self.flyout.is_some() || self.adding
    }

    pub fn is_shown(&self) -> bool {
        !self.hidden
    }

    pub fn close(&mut self) {
        self.flyout = None;
        self.adding = false;
        self.stroke_open = false;
    }

    fn shown_for(&self, group: ToolGroup, current: Tool, morphology: Morphology) -> Tool {
        let shown = |tool: &Tool| group.holds(*tool) && tool.offered(morphology);
        if shown(&current) {
            return current;
        }
        self.recent
            .iter()
            .rev()
            .copied()
            .find(shown)
            .or_else(|| group.offered(morphology).next())
            .unwrap_or(group.tools()[0])
    }

    fn choose(&mut self, editor: &mut Editor, tool: Tool) {
        if tool == Tool::View {
            editor.selection = None;
        }
        editor.tool = tool;
        self.recent.retain(|recent| *recent != tool);
        self.recent.push(tool);
        self.flyout = None;
        self.adding = false;
        self.stroke_open = false;
    }

    fn press(&mut self, editor: &mut Editor, tool: Tool) {
        if tool == Tool::Stimulate && editor.tool == tool {
            self.flyout = (self.flyout != Some(STIMULATION)).then_some(STIMULATION);
        } else {
            self.choose(editor, tool);
        }
    }

    fn stimulation_open(&mut self, editor: &Editor) -> bool {
        if editor.tool != Tool::Stimulate && self.flyout == Some(STIMULATION) {
            self.flyout = None;
        }
        self.flyout == Some(STIMULATION)
    }

    pub fn shortcuts(&mut self, context: &Context, editor: &mut Editor) {
        if context.egui_wants_keyboard_input() {
            return;
        }
        let pressed = context.input(|input| {
            if input.pointer.any_down() {
                return None;
            }
            input.events.iter().find_map(|event| match *event {
                Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if modifiers.is_none() => SECTIONS
                    .into_iter()
                    .flatten()
                    .find(|(_, shortcut)| *shortcut == key),
                _ => None,
            })
        });
        let Some(&(slot, _)) = pressed else {
            return;
        };
        let tool = match slot {
            Slot::Tool(tool) => tool,
            Slot::Group(group) => {
                let tools: Vec<Tool> = group.offered(editor.morphology).collect();
                match tools.iter().position(|tool| *tool == editor.tool) {
                    Some(index) => tools[(index + 1) % tools.len()],
                    None if group.holds(editor.tool) => tools[0],
                    None => self.shown_for(group, editor.tool, editor.morphology),
                }
            }
        };
        self.choose(editor, tool);
    }

    pub fn show(
        &mut self,
        context: &Context,
        theme: Theme,
        menu_open: bool,
        editor: &mut Editor,
        world: &mut World,
    ) -> RailResponse {
        let chrome = Chrome::of(theme);
        if self.hidden {
            let shown = egui::Area::new(Id::new("show_rail"))
                .anchor(Align2::LEFT_BOTTOM, [MARGIN, -MARGIN])
                .show(context, |ui| show_button(ui, chrome, theme, editor))
                .inner;
            if shown.clicked() {
                self.hidden = false;
            }
            return RailResponse {
                rect: shown.rect,
                buttons: None,
            };
        }
        let height = context.content_rect().height() - 2.0 * MARGIN;
        let mut hide = false;
        let mut toggled = None;
        let mut anchors = Vec::new();
        let mut stroke_anchor = None;
        let mut folded_add = None;
        let inner = egui::Area::new(Id::new("rail"))
            .anchor(Align2::LEFT_TOP, [MARGIN, MARGIN])
            .show(context, |ui| {
                chrome
                    .panel_frame(RAIL_PADDING)
                    .show(ui, |ui| {
                        let inner_height = height - 2.0 * RAIL_PADDING as f32 - 2.0;
                        ui.set_width(RAIL_WIDTH - 2.0 * RAIL_PADDING as f32);
                        ScrollArea::vertical()
                            .max_height(inner_height)
                            .min_scrolled_height(inner_height)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                                let menu = item(
                                    ui,
                                    chrome,
                                    "Menu",
                                    menu_open,
                                    false,
                                    |painter, rect, color| {
                                        paint_icon(painter, Icon::Menu, rect, color)
                                    },
                                );
                                for (index, section) in SECTIONS.into_iter().enumerate() {
                                    separator(ui, chrome);
                                    if index == ADD_SECTION {
                                        let folded = match self.hosting {
                                            Hosting::App => self.folded,
                                            Hosting::Embed => true,
                                        };
                                        if !folded && add_heading(ui, chrome).clicked() {
                                            self.folded = true;
                                            self.flyout =
                                                self.flyout.filter(|&slot| slot == STIMULATION);
                                        }
                                        if folded {
                                            let response =
                                                add_button(ui, chrome, theme, editor, self.adding);
                                            stroke_anchor = Some(response.rect);
                                            folded_add = Some(response.rect);
                                            if response.clicked() {
                                                match self.hosting {
                                                    Hosting::App => self.folded = false,
                                                    Hosting::Embed => {
                                                        self.adding = !self.adding;
                                                        self.flyout = None;
                                                    }
                                                }
                                            }
                                            continue;
                                        }
                                    }
                                    for &(slot, key) in section {
                                        match slot {
                                            Slot::Tool(tool) => {
                                                let response = tool_item(
                                                    ui,
                                                    chrome,
                                                    theme,
                                                    tool,
                                                    tool.name(),
                                                    editor.tool == tool,
                                                )
                                                .on_hover_text(format!(
                                                    "{} ({})\n{}",
                                                    tool.name(),
                                                    key.name(),
                                                    tool.description()
                                                ));
                                                anchors.push((slot, response.rect));
                                                if response.clicked() {
                                                    self.press(editor, tool);
                                                }
                                            }
                                            Slot::Group(group) => {
                                                let shown = self.shown_for(
                                                    group,
                                                    editor.tool,
                                                    editor.morphology,
                                                );
                                                let on = group.holds(editor.tool);
                                                let morphology = editor.morphology;
                                                let response = item(
                                                    ui,
                                                    chrome,
                                                    group.label(),
                                                    on,
                                                    true,
                                                    |painter, rect, color| {
                                                        paint_tool(
                                                            painter, shown, rect, theme, color,
                                                            morphology,
                                                        )
                                                    },
                                                )
                                                .on_hover_text(format!(
                                                    "{} ({})",
                                                    group.label(),
                                                    key.name()
                                                ));
                                                if on {
                                                    stroke_anchor = Some(response.rect);
                                                }
                                                anchors.push((slot, response.rect));
                                                if response.clicked() {
                                                    toggled = Some(slot);
                                                }
                                            }
                                        }
                                    }
                                }
                                if self.hosting == Hosting::App {
                                    let spacing = ui.spacing().item_spacing.y;
                                    let used = ui.min_rect().height();
                                    ui.add_space(
                                        (inner_height - used - HIDE_HEIGHT - spacing).max(0.0),
                                    );
                                    hide = hide_button(ui, chrome).clicked();
                                }
                                menu
                            })
                            .inner
                    })
                    .inner
            });
        if hide {
            self.hidden = true;
            self.flyout = None;
        }
        let rail = inner.response.rect;
        if let Some(slot) = toggled {
            self.flyout = (self.flyout != Some(slot)).then_some(slot);
        }
        if inner.inner.clicked() {
            self.flyout = None;
        }
        self.stimulation_open(editor);
        if let Some(slot) = self.flyout {
            let anchor = anchors
                .iter()
                .find(|(candidate, _)| *candidate == slot)
                .map_or(rail, |(_, rect)| *rect);
            let flyout = self.flyout(context, theme, slot, editor, rail, anchor);
            let pressed_elsewhere = context.input(|input| {
                input.pointer.any_pressed()
                    && input.pointer.interact_pos().is_some_and(|position| {
                        !flyout.contains(position) && !rail.contains(position)
                    })
            });
            if pressed_elsewhere && slot != STIMULATION {
                self.flyout = None;
            }
        }
        if let (true, Some(add)) = (self.adding, folded_add) {
            let list = self.add_list(context, theme, editor, rail);
            let pressed_elsewhere = context.input(|input| {
                input.pointer.any_pressed()
                    && input
                        .pointer
                        .interact_pos()
                        .is_some_and(|position| !list.contains(position) && !add.contains(position))
            });
            if pressed_elsewhere {
                self.adding = false;
            }
        }
        match stroke_anchor.filter(|_| self.flyout.is_none() && !self.adding) {
            Some(anchor) => self.stroke(
                context,
                chrome,
                editor,
                world,
                (
                    Align2::LEFT_CENTER,
                    pos2(rail.right() + POPOVER_GAP, anchor.center().y),
                ),
                |button| {
                    (
                        Align2::LEFT_TOP,
                        pos2(
                            button.right() + POPOVER_GAP,
                            button.top() - FLYOUT_PADDING as f32,
                        ),
                    )
                },
            ),
            None => self.stroke_open = false,
        }
        let adding = SECTIONS[ADD_SECTION];
        let add = anchors
            .iter()
            .find(|(slot, _)| adding.iter().any(|(candidate, _)| candidate == slot))
            .map(|(_, rect)| *rect)
            .or(folded_add);
        let stimulate = anchors
            .iter()
            .find(|(slot, _)| *slot == STIMULATION)
            .map(|(_, rect)| *rect);
        let (Some(add), Some(stimulate)) = (add, stimulate) else {
            return RailResponse {
                rect: rail,
                buttons: None,
            };
        };
        RailResponse {
            rect: rail,
            buttons: Some(RailButtons {
                menu: inner.inner,
                add,
                stimulate,
            }),
        }
    }

    fn flyout(
        &mut self,
        context: &Context,
        theme: Theme,
        slot: Slot,
        editor: &mut Editor,
        rail: Rect,
        anchor: Rect,
    ) -> Rect {
        let chrome = Chrome::of(theme);
        egui::Area::new(Id::new("flyout"))
            .order(Order::Foreground)
            .fixed_pos(pos2(
                rail.right() + POPOVER_GAP,
                anchor.top() - FLYOUT_PADDING as f32,
            ))
            .show(context, |ui| {
                chrome.panel_frame(FLYOUT_PADDING).show(ui, |ui| {
                    ui.set_width(FLYOUT_WIDTH);
                    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                    let group = match slot {
                        Slot::Group(group) => group,
                        Slot::Tool(_) => {
                            stimulation_settings(ui, chrome, editor);
                            return;
                        }
                    };
                    heading(ui, chrome, group.label(), ROW_INSET);
                    match group {
                        ToolGroup::Neurons => {
                            morphology_picker(ui, chrome, theme, editor, ROW_INSET)
                        }
                        ToolGroup::Stimuli => hint(ui, chrome, STIMULUS_HINT, ROW_INSET),
                        ToolGroup::Connections | ToolGroup::Meters => {}
                    }
                    let offered: Vec<Tool> = group.offered(editor.morphology).collect();
                    self.options(ui, chrome, theme, editor, &offered);
                    let deprecated = group.deprecated();
                    if deprecated.is_empty() {
                        return;
                    }
                    separator(ui, chrome);
                    if fold_heading(ui, chrome, DEPRECATED, self.deprecated, ROW_INSET).clicked() {
                        self.deprecated = !self.deprecated;
                    }
                    if self.deprecated {
                        self.options(ui, chrome, theme, editor, deprecated);
                    }
                });
            })
            .response
            .rect
    }

    fn add_list(
        &mut self,
        context: &Context,
        theme: Theme,
        editor: &mut Editor,
        rail: Rect,
    ) -> Rect {
        let chrome = Chrome::of(theme);
        let room = rail.height() - 2.0 * FLYOUT_PADDING as f32 - 2.0;
        egui::Area::new(Id::new("add_list"))
            .order(Order::Foreground)
            .fixed_pos(pos2(rail.right() + POPOVER_GAP, rail.top()))
            .show(context, |ui| {
                chrome.panel_frame(FLYOUT_PADDING).show(ui, |ui| {
                    ui.set_width(FLYOUT_WIDTH);
                    ScrollArea::vertical()
                        .max_height(room)
                        .min_scrolled_height(room)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                            for section in AddSection::all(editor.morphology) {
                                heading(ui, chrome, section.label, ROW_INSET);
                                section.intro(ui, chrome, theme, editor, ROW_INSET);
                                self.options(ui, chrome, theme, editor, &section.tools);
                            }
                            let deprecated = AddSection::deprecated();
                            if deprecated.is_empty() {
                                return;
                            }
                            separator(ui, chrome);
                            let toggled =
                                fold_heading(ui, chrome, DEPRECATED, self.deprecated, ROW_INSET)
                                    .clicked();
                            self.deprecated ^= toggled;
                            if self.deprecated {
                                self.options(ui, chrome, theme, editor, &deprecated);
                            }
                            if toggled && self.deprecated {
                                ui.scroll_to_cursor(Some(Align::BOTTOM));
                            }
                        });
                });
            })
            .response
            .rect
    }

    fn options(
        &mut self,
        ui: &mut Ui,
        chrome: &Chrome,
        theme: Theme,
        editor: &mut Editor,
        tools: &[Tool],
    ) {
        for &tool in tools {
            let on = editor.tool == tool;
            if option(ui, chrome, theme, tool, on, editor.morphology).clicked() {
                self.choose(editor, tool);
            }
        }
    }

    fn tiles(
        &mut self,
        ui: &mut Ui,
        chrome: &Chrome,
        theme: Theme,
        editor: &mut Editor,
        tools: &[Tool],
    ) {
        for row in tools.chunks(TILES_PER_ROW) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let size = vec2(ui.available_width() / TILES_PER_ROW as f32, TILE_HEIGHT);
                for &tool in row {
                    let on = editor.tool == tool;
                    if tile(ui, chrome, theme, tool, size, on, editor.morphology).clicked() {
                        self.choose(editor, tool);
                        editor.selection = None;
                    }
                }
            });
        }
    }

    fn stroke(
        &mut self,
        context: &Context,
        chrome: &Chrome,
        editor: &mut Editor,
        world: &mut World,
        (pivot, position): (Align2, Pos2),
        menu_at: impl FnOnce(Rect) -> (Align2, Pos2),
    ) {
        if !editor.tool.connects() {
            self.stroke_open = false;
            return;
        }
        let mode = editor.connection_mode(world);
        let open = self.stroke_open;
        let button = egui::Area::new(Id::new("stroke_button"))
            .pivot(pivot)
            .fixed_pos(position)
            .show(context, |ui| stroke_button(ui, chrome, mode, open))
            .inner;
        if button.clicked() {
            self.stroke_open = !self.stroke_open;
        }
        if !self.stroke_open {
            return;
        }
        let (pivot, position) = menu_at(button.rect);
        let room = context.content_rect().width() - 2.0 * (MARGIN + FLYOUT_PADDING as f32);
        let menu = egui::Area::new(Id::new("stroke_menu"))
            .order(Order::Foreground)
            .pivot(pivot)
            .fixed_pos(position)
            .show(context, |ui| {
                chrome
                    .panel_frame(FLYOUT_PADDING)
                    .show(ui, |ui| {
                        ui.set_width(FLYOUT_WIDTH.min(room));
                        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                        heading(ui, chrome, STROKE_HEADING, ROW_INSET);
                        let mut picked = None;
                        for candidate in CONNECTION_MODES {
                            let on = candidate == mode;
                            let color = if on { chrome.accent } else { chrome.text };
                            let paint = |painter: &Painter, glyph: Rect| {
                                let icon =
                                    Rect::from_center_size(glyph.center(), Vec2::splat(ITEM_ICON));
                                paint_connection_mode(painter, candidate, icon, color);
                            };
                            let (label, hint) = (mode_label(candidate), mode_hint(candidate));
                            if choice(ui, chrome, label, hint, on, paint).clicked() {
                                picked = Some(candidate);
                            }
                        }
                        picked
                    })
                    .inner
            });
        if let Some(picked) = menu.inner {
            editor.set_connection_mode(world, picked);
        }
        let pressed_elsewhere = context.input(|input| {
            input.pointer.any_pressed()
                && input.pointer.interact_pos().is_some_and(|position| {
                    !menu.response.rect.contains(position) && !button.rect.contains(position)
                })
        });
        if menu.inner.is_some() || pressed_elsewhere {
            self.stroke_open = false;
        }
    }
}

impl Rail {
    pub fn bar(
        &mut self,
        context: &Context,
        theme: Theme,
        editor: &mut Editor,
        world: &mut World,
        playback_open: &mut bool,
    ) -> BarResponse {
        let chrome = Chrome::of(theme);
        let width = context.content_rect().width() - 2.0 * TOOL_BAR_MARGIN;
        let order = if self.adding {
            Order::Foreground
        } else {
            Order::Middle
        };
        let bar = egui::Area::new(Id::new("tool_bar"))
            .order(order)
            .anchor(Align2::CENTER_BOTTOM, [0.0, -TOOL_BAR_MARGIN])
            .show(context, |ui| {
                chrome
                    .panel_frame(RAIL_PADDING)
                    .corner_radius(PANEL_RADIUS + 6)
                    .show(ui, |ui| {
                        ui.set_width(width - 2.0 * RAIL_PADDING as f32);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let slot = vec2(
                                (ui.available_width() - 2.0 * (TOOL_BAR_SLOTS - 1) as f32)
                                    / TOOL_BAR_SLOTS as f32,
                                ITEM_HEIGHT,
                            );
                            let mut tool_slot = |ui: &mut Ui, tool: Tool| {
                                let on = editor.tool == tool;
                                let response = ui
                                    .allocate_ui(slot, |ui| {
                                        tool_item(ui, chrome, theme, tool, tool.name(), on)
                                    })
                                    .inner;
                                if response.clicked() {
                                    self.press(editor, tool);
                                    if self.flyout == Some(STIMULATION) {
                                        *playback_open = false;
                                    }
                                }
                                response.rect
                            };
                            tool_slot(ui, Tool::Edit);
                            let stimulate = tool_slot(ui, Tool::Stimulate);
                            tool_slot(ui, Tool::Erase);
                            let response = ui
                                .allocate_ui(slot, |ui| {
                                    add_button(ui, chrome, theme, editor, self.adding)
                                })
                                .inner;
                            if response.clicked() {
                                self.adding = !self.adding;
                            }
                            let add = response.rect;
                            let response = ui
                                .allocate_ui(slot, |ui| {
                                    item(
                                        ui,
                                        chrome,
                                        "Playback",
                                        *playback_open,
                                        false,
                                        |painter, rect, color| {
                                            paint_icon(painter, Icon::Playback, rect, color)
                                        },
                                    )
                                })
                                .inner;
                            if response.clicked() {
                                *playback_open = !*playback_open;
                                if *playback_open {
                                    self.flyout = None;
                                }
                            }
                            BarResponse { add, stimulate }
                        })
                        .inner
                    })
                    .inner
            });
        let BarResponse { add, stimulate } = bar.inner;
        if self.stimulation_open(editor) {
            egui::Area::new(Id::new("stimulation"))
                .anchor(
                    Align2::CENTER_BOTTOM,
                    [0.0, -(2.0 * TOOL_BAR_MARGIN + TOOL_BAR_HEIGHT)],
                )
                .show(context, |ui| {
                    chrome.panel_frame(FLYOUT_PADDING).show(ui, |ui| {
                        ui.set_width(FLYOUT_WIDTH.min(width - 2.0 * FLYOUT_PADDING as f32));
                        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                        stimulation_settings(ui, chrome, editor);
                    });
                });
        }
        match self.adding {
            false => {
                let screen = context.content_rect();
                let lift = match *playback_open {
                    true => BAR_HEIGHT + POPOVER_GAP,
                    false => 0.0,
                };
                let bottom =
                    screen.bottom() - TOOL_BAR_MARGIN - TOOL_BAR_HEIGHT - POPOVER_GAP - lift;
                self.stroke(
                    context,
                    chrome,
                    editor,
                    world,
                    (Align2::CENTER_BOTTOM, pos2(add.center().x, bottom)),
                    |button| {
                        let width = FLYOUT_WIDTH + 2.0 * FLYOUT_PADDING as f32;
                        let right = (button.center().x + width / 2.0)
                            .max(screen.left() + TOOL_BAR_MARGIN + width)
                            .min(screen.right() - TOOL_BAR_MARGIN);
                        (
                            Align2::RIGHT_BOTTOM,
                            pos2(right, button.top() - POPOVER_GAP),
                        )
                    },
                );
            }
            true => self.stroke_open = false,
        }
        if self.adding {
            let bar_rect = bar.response.rect;
            let sheet = self.add_sheet(context, theme, editor, bar_rect.top());
            context.move_to_top(bar.response.layer_id);
            let pressed_elsewhere = context.input(|input| {
                input.pointer.any_pressed()
                    && input.pointer.interact_pos().is_some_and(|position| {
                        let on_sheet = sheet.contains(position) && !bar_rect.contains(position);
                        !on_sheet && !add.contains(position)
                    })
            });
            if pressed_elsewhere {
                self.adding = false;
            }
        }
        BarResponse { add, stimulate }
    }

    fn add_sheet(
        &mut self,
        context: &Context,
        theme: Theme,
        editor: &mut Editor,
        bar_top: f32,
    ) -> Rect {
        let chrome = Chrome::of(theme);
        let width = context.content_rect().width();
        let padding = 16;
        let below = context.content_rect().bottom() - bar_top + POPOVER_GAP - padding as f32;
        let id = Id::new("add_sheet");
        let detents =
            [context.content_rect().height() * SHEET_HEIGHT + HANDLE_HEIGHT + padding as f32];
        let height = self.sheet.height(context, id, &detents);
        let (laid_out, dropped) = sheet::layout(height, &detents);
        egui::Area::new(id)
            .order(Order::Foreground)
            .anchor(Align2::LEFT_BOTTOM, [0.0, dropped])
            .show(context, |ui| {
                chrome.sheet_frame(padding).show(ui, |ui| {
                    ui.set_width(width - 2.0 * padding as f32);
                    ui.set_min_height(laid_out - padding as f32);
                    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                    if self.sheet.handle(ui, chrome, height, &detents) {
                        self.adding = false;
                    }
                    let room = laid_out - HANDLE_HEIGHT - padding as f32 - below;
                    ScrollArea::vertical()
                        .max_height(room)
                        .min_scrolled_height(room)
                        .show(ui, |ui| {
                            for section in AddSection::all(editor.morphology) {
                                heading(ui, chrome, section.label, 0.0);
                                section.intro(ui, chrome, theme, editor, 0.0);
                                self.tiles(ui, chrome, theme, editor, &section.tools);
                            }
                            let deprecated = AddSection::deprecated();
                            if deprecated.is_empty() {
                                return;
                            }
                            let toggled =
                                fold_heading(ui, chrome, DEPRECATED, self.deprecated, 0.0)
                                    .clicked();
                            self.deprecated ^= toggled;
                            let opened = toggled && self.deprecated;
                            if self.deprecated {
                                self.tiles(ui, chrome, theme, editor, &deprecated);
                            }
                            if opened {
                                ui.scroll_to_cursor(Some(Align::BOTTOM));
                            }
                        });
                    ui.add_space(below);
                });
            })
            .response
            .rect
    }
}

fn morphology_picker(ui: &mut Ui, chrome: &Chrome, theme: Theme, editor: &mut Editor, inset: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = CARD_GAP;
        let width = (ui.available_width() - CARD_GAP) / 2.0;
        let names =
            Morphology::ALL.map(|morphology| card_name(ui, chrome, morphology.name(), width));
        let tallest = names.iter().map(|name| name.size().y).fold(0.0, f32::max);
        let size = vec2(width, CARD_PICTURE.y + tallest + 4.0 * CARD_SPACING);
        for (morphology, name) in Morphology::ALL.into_iter().zip(names) {
            let on = editor.morphology == morphology;
            if morphology_card(ui, chrome, theme, morphology, name, size, on).clicked() {
                editor.set_morphology(morphology);
            }
        }
    });
    hint(ui, chrome, editor.morphology.hint(), inset);
}

fn fold_heading(ui: &mut Ui, chrome: &Chrome, text: &str, open: bool, inset: f32) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), FOLD_HEIGHT), Sense::click());
    let painter = ui.painter();
    let color = if response.hovered() {
        painter.rect_filled(rect, ROW_RADIUS, chrome.raised);
        chrome.text
    } else {
        chrome.subtext
    };
    let label = painter.text(
        pos2(rect.left() + inset, rect.center().y),
        Align2::LEFT_CENTER,
        text.to_uppercase(),
        FontId::proportional(11.0),
        color,
    );
    let center = pos2(label.right() + 3.0 * CHEVRON, rect.center().y);
    let (across, along) = match open {
        true => (vec2(CHEVRON, 0.0), vec2(0.0, CHEVRON / 2.0)),
        false => (vec2(0.0, CHEVRON), vec2(CHEVRON / 2.0, 0.0)),
    };
    painter.add(Shape::line(
        vec![
            center - across - along,
            center + along,
            center + across - along,
        ],
        Stroke::new(1.25_f32, color),
    ));
    response.widget_info(|| WidgetInfo::selected(WidgetType::CollapsingHeader, true, open, text));
    response
}

fn stimulation_settings(ui: &mut Ui, chrome: &Chrome, editor: &mut Editor) {
    heading(ui, chrome, Tool::Stimulate.name(), ROW_INSET);
    Frame::new()
        .inner_margin(Margin::symmetric(ROW_INSET as i8, 0))
        .show(ui, |ui| {
            logarithmic_parameter(
                ui,
                chrome,
                Setting::TOUCH_CURRENT,
                &mut editor.stimulation.current,
                TOUCH_CURRENTS,
                |current| format!("{:.0} pA", current.in_picoamperes()),
            );
        });
}

fn hint(ui: &mut Ui, chrome: &Chrome, text: &str, inset: f32) {
    let width = ui.available_width();
    let galley = ui.painter().layout(
        text.to_string(),
        FontId::proportional(12.0),
        chrome.subtext,
        width - 2.0 * inset,
    );
    let (rect, _) = ui.allocate_exact_size(vec2(width, galley.size().y + 10.0), Sense::hover());
    ui.painter().galley(
        pos2(rect.left() + inset, rect.top() + 4.0),
        galley,
        chrome.subtext,
    );
}

fn card_name(ui: &Ui, chrome: &Chrome, label: &str, width: f32) -> Arc<Galley> {
    let mut name = LayoutJob::simple(
        label.to_string(),
        FontId::proportional(11.5),
        chrome.text,
        width - 2.0 * CARD_SPACING,
    );
    name.halign = Align::Center;
    ui.fonts_mut(|fonts| fonts.layout_job(name))
}

fn morphology_card(
    ui: &mut Ui,
    chrome: &Chrome,
    theme: Theme,
    morphology: Morphology,
    name: Arc<Galley>,
    size: Vec2,
    on: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let (fill, border) = if on {
        (chrome.selected(), chrome.accent)
    } else if response.hovered() {
        (chrome.raised, chrome.border)
    } else {
        (Color32::TRANSPARENT, chrome.border)
    };
    painter.rect(
        rect,
        ROW_RADIUS,
        fill,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    let picture = Rect::from_center_size(
        pos2(
            rect.center().x,
            rect.top() + CARD_SPACING + CARD_PICTURE.y / 2.0,
        ),
        CARD_PICTURE,
    );
    paint_morphology(painter, morphology, picture, theme);
    let label = name.text().to_string();
    painter.galley(
        pos2(rect.center().x, picture.bottom() + CARD_SPACING),
        name,
        chrome.text,
    );
    response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, on, &label));
    response
}

fn tile(
    ui: &mut Ui,
    chrome: &Chrome,
    theme: Theme,
    tool: Tool,
    size: Vec2,
    on: bool,
    morphology: Morphology,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect.shrink(1.0), ROW_RADIUS, chrome.selected());
    } else if response.hovered() {
        painter.rect_filled(rect.shrink(1.0), ROW_RADIUS, chrome.raised);
    }
    paint_tool(
        painter,
        tool,
        Rect::from_center_size(
            pos2(rect.center().x, rect.top() + 6.0 + TILE_GLYPH / 2.0),
            Vec2::splat(TILE_GLYPH),
        ),
        theme,
        chrome.text,
        morphology,
    );
    let mut name = LayoutJob::simple(
        tool.name().to_string(),
        FontId::proportional(11.0),
        chrome.text,
        size.x - 8.0,
    );
    name.halign = Align::Center;
    let name = ui.fonts_mut(|fonts| fonts.layout_job(name));
    painter.galley(
        pos2(rect.center().x, rect.top() + 10.0 + TILE_GLYPH),
        name,
        chrome.text,
    );
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, on, tool.name()));
    response
}

fn hide_button(ui: &mut Ui, chrome: &Chrome) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), HIDE_HEIGHT), Sense::click());
    let color = if response.hovered() {
        chrome.text
    } else {
        chrome.subtext.gamma_multiply(HIDE_OPACITY)
    };
    paint_icon(
        ui.painter(),
        Icon::Back,
        Rect::from_center_size(rect.center(), Vec2::splat(HIDE_ICON)),
        color,
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Hide tools"));
    response.on_hover_text("Hide tools")
}

fn show_button(ui: &mut Ui, chrome: &Chrome, theme: Theme, editor: &Editor) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(SHOW_SIZE), Sense::click());
    let fill = if response.hovered() {
        chrome.hovered
    } else {
        chrome.panel
    };
    chrome.paint_floating(ui.painter(), rect, (SHOW_SIZE / 2.0) as u8, fill);
    paint_tool(
        ui.painter(),
        editor.tool,
        Rect::from_center_size(rect.center(), Vec2::splat(ITEM_ICON * 0.85)),
        theme,
        chrome.text,
        editor.morphology,
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Show tools"));
    response.on_hover_text(format!("Show tools ({})", editor.tool.name()))
}

fn add_heading(ui: &mut Ui, chrome: &Chrome) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), HEADING_HEIGHT), Sense::click());
    let painter = ui.painter();
    let color = if response.hovered() {
        painter.rect_filled(rect, ROW_RADIUS, chrome.raised);
        chrome.text
    } else {
        chrome.subtext
    };
    let text = painter.text(
        rect.center() - vec2(CHEVRON, 0.0),
        Align2::CENTER_CENTER,
        "ADD",
        FontId::proportional(11.0),
        color,
    );
    let tip = pos2(
        text.right() + 2.0 * CHEVRON,
        rect.center().y + CHEVRON / 2.0,
    );
    painter.add(Shape::line(
        vec![
            tip + vec2(-CHEVRON, -CHEVRON),
            tip,
            tip + vec2(CHEVRON, -CHEVRON),
        ],
        Stroke::new(1.25_f32, color),
    ));
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Add"));
    response
}

fn add_button(ui: &mut Ui, chrome: &Chrome, theme: Theme, editor: &Editor, open: bool) -> Response {
    let placing = editor.tool.adds();
    item(
        ui,
        chrome,
        "Add",
        placing || open,
        false,
        |painter, rect, color| {
            if placing {
                paint_tool(painter, editor.tool, rect, theme, color, editor.morphology);
            } else {
                paint_icon(painter, Icon::Plus, rect, color);
            }
        },
    )
}

fn item(
    ui: &mut Ui,
    chrome: &Chrome,
    label: &str,
    on: bool,
    has_flyout: bool,
    paint: impl FnOnce(&Painter, Rect, Color32),
) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ITEM_HEIGHT), Sense::click());
    let painter = ui.painter();
    let hovered = response.hovered();
    if on {
        painter.rect_filled(rect, ITEM_RADIUS, chrome.selected());
    } else if hovered {
        painter.rect_filled(rect, ITEM_RADIUS, chrome.raised);
    }
    paint(
        painter,
        Rect::from_center_size(
            pos2(rect.center().x, rect.top() + 20.0),
            Vec2::splat(ITEM_ICON),
        ),
        if on { chrome.accent } else { chrome.text },
    );
    painter.text(
        pos2(rect.center().x, rect.bottom() - 5.0),
        Align2::CENTER_BOTTOM,
        label,
        FontId::proportional(10.5),
        if on || hovered {
            chrome.text
        } else {
            chrome.subtext
        },
    );
    if has_flyout {
        paint_flyout_marker(
            painter,
            pos2(rect.right() - 4.0, rect.top() + 20.0),
            chrome.subtext,
        );
    }
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, on, label));
    response
}

fn tool_item(
    ui: &mut Ui,
    chrome: &Chrome,
    theme: Theme,
    tool: Tool,
    label: &str,
    on: bool,
) -> Response {
    let has_flyout = on && tool == Tool::Stimulate;
    item(ui, chrome, label, on, has_flyout, |painter, rect, color| {
        paint_tool(painter, tool, rect, theme, color, Morphology::Point)
    })
}

fn stroke_button(ui: &mut Ui, chrome: &Chrome, mode: ConnectionMode, open: bool) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(STROKE_BUTTON), Sense::hover());
    let response = ui.interact(rect, Id::new(STROKE_ID), Sense::click());
    let fill = match open || response.hovered() {
        true => chrome.hovered,
        false => chrome.panel,
    };
    let radius = STROKE_BUTTON / 2.0;
    let painter = ui.painter();
    chrome.paint_floating(painter, rect, radius as u8, fill);
    let chosen = mode != ConnectionMode::default();
    if chosen {
        painter.circle_stroke(
            rect.center(),
            radius - STROKE_RING / 2.0,
            Stroke::new(STROKE_RING, chrome.accent),
        );
    }
    let color = if chosen { chrome.accent } else { chrome.text };
    let icon = Rect::from_center_size(rect.center(), Vec2::splat(ITEM_ICON));
    paint_connection_mode(painter, mode, icon, color);
    let label = format!("{STROKE_HEADING}: {}", mode_label(mode));
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
    response.on_hover_text(label)
}

fn option(
    ui: &mut Ui,
    chrome: &Chrome,
    theme: Theme,
    tool: Tool,
    on: bool,
    morphology: Morphology,
) -> Response {
    choice(
        ui,
        chrome,
        tool.name(),
        tool.description(),
        on,
        |painter, glyph| paint_tool(painter, tool, glyph, theme, chrome.text, morphology),
    )
}

fn choice(
    ui: &mut Ui,
    chrome: &Chrome,
    label: &str,
    description: &str,
    on: bool,
    paint: impl FnOnce(&Painter, Rect),
) -> Response {
    let width = ui.available_width();
    let text_width = width - OPTION_GLYPH - 3.0 * OPTION_INSET;
    let name =
        ui.painter()
            .layout_no_wrap(label.to_string(), FontId::proportional(14.0), chrome.text);
    let description = ui.painter().layout(
        description.to_string(),
        FontId::proportional(12.0),
        chrome.subtext,
        text_width,
    );
    let text_height = name.size().y + 2.0 + description.size().y;
    let height = text_height.max(OPTION_GLYPH) + 2.0 * OPTION_INSET;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect, ROW_RADIUS, chrome.selected());
    } else if response.hovered() {
        painter.rect_filled(rect, ROW_RADIUS, chrome.raised);
    }
    let glyph = Rect::from_min_size(
        pos2(
            rect.left() + OPTION_INSET,
            rect.center().y - OPTION_GLYPH / 2.0,
        ),
        Vec2::splat(OPTION_GLYPH),
    );
    paint(painter, glyph);
    let text_left = glyph.right() + OPTION_INSET;
    let text_top = rect.center().y - text_height / 2.0;
    let name_height = name.size().y;
    painter.galley(pos2(text_left, text_top), name, chrome.text);
    painter.galley(
        pos2(text_left, text_top + name_height + 2.0),
        description,
        chrome.subtext,
    );
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, on, label));
    response
}
