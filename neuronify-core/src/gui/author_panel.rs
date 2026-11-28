use std::ops::RangeInclusive;

use egui::{
    pos2, vec2, Align2, ComboBox, Context, FontId, Id, Margin, Order, Rect, RichText, ScrollArea,
    Sense, Slider, SliderClamping, Ui,
};
use hecs::{Entity, World};

use crate::challenges::{
    self, Role, RoleKind, Rules, Task, LONGEST_DURATION, MOST_FOOD, SHORTEST_DURATION,
};
use crate::components::{CurrentSynapse, Label, Seconds};
use crate::elements::Element;
use crate::rendering::Theme;
use crate::stimuli::Stimulus;
use crate::tools::Tool;

use super::challenge_panel::{self, button, AUTHOR_COMPACT_HEIGHT, WIDE_WIDTH};
use super::inspector::apply_style;
use super::style::{Chrome, MARGIN, PANEL_RADIUS};
use super::text_field::{text_field, Lines};
use super::widgets::{heading, switch};
use super::{is_compact, FAB_GAP};

pub const PANEL: &str = "author_panel";
pub const TITLE: &str = "Edit challenge";
pub const TRY: &str = "Try it";
pub const SHARE: &str = "Share";
pub const ADD_MISSING: &str = "Add missing parts";
pub const USE_SELECTED: &str = "Use selected";
const PADDING: f32 = 12.0;
const BUTTON_HEIGHT: f32 = 32.0;
const BUTTON_GAP: f32 = 6.0;
const LABEL_SIZE: f32 = 12.5;
const ROLE_BUTTON_WIDTH: f32 = 96.0;
const ROLE_ROW_HEIGHT: f32 = 28.0;
const PLACEABLE: [Element; 9] = [
    Element::ExcitatoryNeuron,
    Element::InhibitoryNeuron,
    Element::AdaptiveNeuron,
    Element::BurstNeuron,
    Element::Stimulus(Stimulus::CurrentSource),
    Element::Stimulus(Stimulus::AlternatingCurrentSource),
    Element::Stimulus(Stimulus::TouchSensor),
    Element::Stimulus(Stimulus::RegularSpikeGenerator),
    Element::Stimulus(Stimulus::PoissonGenerator),
];

#[derive(Clone, Debug, PartialEq)]
pub enum AuthorChoice {
    Rules(Rules),
    Assign(Role),
    AddMissingParts,
    Try,
    Share,
}

#[derive(Default)]
pub struct AuthorPanel {
    open: bool,
}

impl AuthorPanel {
    pub fn show(
        &mut self,
        context: &Context,
        theme: Theme,
        world: &World,
        selection: Option<Entity>,
        rail_shown: bool,
    ) -> Option<AuthorChoice> {
        let rules = challenges::rules_of(world)?;
        let chrome = Chrome::of(theme);
        let screen = context.content_rect();
        let area = challenge_panel::author_rect(screen, rail_shown);
        match is_compact(screen) {
            true => self.compact(context, chrome, area, &rules, world, selection),
            false => wide(context, chrome, area, screen, &rules, world, selection),
        }
    }

    fn compact(
        &mut self,
        context: &Context,
        chrome: &Chrome,
        area: Rect,
        rules: &Rules,
        world: &World,
        selection: Option<Entity>,
    ) -> Option<AuthorChoice> {
        let mut choice = None;
        egui::Area::new(Id::new(PANEL))
            .fixed_pos(area.min)
            .show(context, |ui| {
                let (rect, _) = ui
                    .allocate_exact_size(vec2(area.width(), AUTHOR_COMPACT_HEIGHT), Sense::hover());
                chrome.paint_floating(ui.painter(), rect, PANEL_RADIUS, chrome.panel);
                let inner = rect.shrink(PADDING);
                let title = Rect::from_min_size(inner.min, vec2(inner.width(), 22.0));
                let toggle = ui.interact(title, Id::new("author_toggle"), Sense::click());
                if toggle.clicked() {
                    self.open = !self.open;
                }
                let written = ui.painter().text(
                    title.left_center(),
                    Align2::LEFT_CENTER,
                    display_name(rules),
                    FontId::proportional(16.5),
                    chrome.text,
                );
                challenge_panel::paint_chevron(
                    ui.painter(),
                    pos2(written.right() + 10.0, written.center().y),
                    self.open,
                    chrome.subtext,
                );
                toggle.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, TITLE)
                });
                let buttons = Rect::from_min_max(
                    pos2(inner.left(), inner.bottom() - BUTTON_HEIGHT),
                    inner.max,
                );
                choice = actions(ui, chrome, buttons);
            });
        if self.open {
            let top = area.top() + AUTHOR_COMPACT_HEIGHT + FAB_GAP;
            let height = (context.content_rect().bottom() - top - MARGIN).max(120.0) * 0.7;
            egui::Area::new(Id::new("author_form"))
                .order(Order::Foreground)
                .fixed_pos(pos2(area.left(), top))
                .show(context, |ui| {
                    chrome
                        .panel_frame(PADDING as i8)
                        .corner_radius(PANEL_RADIUS)
                        .show(ui, |ui| {
                            ui.set_width(area.width() - 2.0 * PADDING);
                            ScrollArea::vertical().max_height(height).show(ui, |ui| {
                                if let Some(picked) = form(ui, chrome, rules, world, selection) {
                                    choice = Some(picked);
                                }
                            });
                        });
                });
        }
        choice
    }
}

fn wide(
    context: &Context,
    chrome: &Chrome,
    area: Rect,
    screen: Rect,
    rules: &Rules,
    world: &World,
    selection: Option<Entity>,
) -> Option<AuthorChoice> {
    let mut choice = None;
    let height = screen.bottom() - area.top() - 2.0 * MARGIN - 56.0;
    egui::Area::new(Id::new(PANEL))
        .fixed_pos(area.min)
        .show(context, |ui| {
            chrome
                .panel_frame(PADDING as i8)
                .corner_radius(PANEL_RADIUS)
                .show(ui, |ui| {
                    ui.set_width(WIDE_WIDTH - 2.0 * PADDING);
                    ui.label(RichText::new(TITLE).size(16.5).color(chrome.text));
                    ui.add_space(6.0);
                    ScrollArea::vertical()
                        .max_height(height - 2.0 * BUTTON_HEIGHT)
                        .show(ui, |ui| {
                            if let Some(picked) = form(ui, chrome, rules, world, selection) {
                                choice = Some(picked);
                            }
                        });
                    ui.add_space(8.0);
                    let (row, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), BUTTON_HEIGHT),
                        Sense::hover(),
                    );
                    if let Some(picked) = actions(ui, chrome, row) {
                        choice = Some(picked);
                    }
                });
        });
    choice
}

fn display_name(rules: &Rules) -> &str {
    match rules.name.trim() {
        "" => TITLE,
        name => name,
    }
}

fn actions(ui: &mut Ui, chrome: &Chrome, row: Rect) -> Option<AuthorChoice> {
    let width = (row.width() - BUTTON_GAP) / 2.0;
    let share = Rect::from_min_size(row.min, vec2(width, row.height()));
    let try_it = Rect::from_min_size(
        pos2(row.left() + width + BUTTON_GAP, row.top()),
        vec2(width, row.height()),
    );
    let mut choice = None;
    if button(ui, share, SHARE, false, chrome).clicked() {
        choice = Some(AuthorChoice::Share);
    }
    if button(ui, try_it, TRY, true, chrome).clicked() {
        choice = Some(AuthorChoice::Try);
    }
    choice
}

fn label(ui: &mut Ui, chrome: &Chrome, text: &str) {
    ui.label(RichText::new(text).size(LABEL_SIZE).color(chrome.subtext));
}

fn form(
    ui: &mut Ui,
    chrome: &Chrome,
    rules: &Rules,
    world: &World,
    selection: Option<Entity>,
) -> Option<AuthorChoice> {
    apply_style(ui.style_mut(), chrome);
    let mut edited = rules.clone();
    let mut choice = None;
    label(ui, chrome, "Name");
    text_field(
        ui,
        Id::new("author_name"),
        &mut edited.name,
        Lines::One,
        |edit| {
            edit.desired_width(f32::INFINITY)
                .margin(Margin::symmetric(8, 6))
        },
    );
    ui.add_space(6.0);
    label(ui, chrome, "Goal");
    text_field(
        ui,
        Id::new("author_goal"),
        &mut edited.goal,
        Lines::Many,
        |edit| {
            edit.desired_width(f32::INFINITY)
                .desired_rows(3)
                .margin(Margin::symmetric(8, 6))
        },
    );
    ui.add_space(6.0);
    label(ui, chrome, "Goal kind");
    ComboBox::from_id_salt("author_kind")
        .selected_text(edited.task.kind_name())
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for kind in Task::KINDS {
                let current = edited.task.is_kind_of(kind);
                if ui.selectable_label(current, kind.kind_name()).clicked() && !current {
                    edited = edited.with_task(kind);
                }
            }
        });
    ui.add_space(6.0);
    match &mut edited.task {
        Task::Rhythm { rate } => {
            number(ui, chrome, "Rate", &mut rate.0, 1.0..=100.0, |value| {
                format!("{value:.0} Hz")
            });
        }
        Task::Forage { food } => {
            let mut count = f64::from(*food);
            number(
                ui,
                chrome,
                "Food",
                &mut count,
                1.0..=f64::from(MOST_FOOD),
                |value| format!("{value:.0}"),
            );
            *food = count.round() as u32;
        }
        _ => {}
    }
    heading(ui, chrome, "Given parts", 0.0);
    for role in edited.task.roles() {
        if role_row(ui, chrome, world, selection, role) {
            choice = Some(AuthorChoice::Assign(*role));
        }
    }
    if edited.task.needs_creature() {
        let present = world
            .query::<&crate::arena::Vehicle>()
            .iter()
            .next()
            .is_some();
        status_row(ui, chrome, "Creature", present);
    }
    if !challenges::is_complete(world, edited.task) {
        let (row, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), BUTTON_HEIGHT), Sense::hover());
        if button(ui, row, ADD_MISSING, false, chrome).clicked() {
            choice = Some(AuthorChoice::AddMissingParts);
        }
    }
    heading(ui, chrome, "Scoring", 0.0);
    let mut seconds = edited.duration.to_seconds().0;
    let shortest = SHORTEST_DURATION.to_seconds().0;
    let longest = LONGEST_DURATION.to_seconds().0;
    number(
        ui,
        chrome,
        "Duration",
        &mut seconds,
        shortest..=longest,
        |value| format!("{value:.1} s"),
    );
    edited.duration = Seconds(seconds).to_milliseconds();
    let score = edited.task.score(edited.stars);
    let marks = edited.task.marks(edited.duration);
    for (index, title) in ["Two stars at", "Three stars at"].into_iter().enumerate() {
        number(
            ui,
            chrome,
            title,
            &mut edited.stars[index],
            marks.clone(),
            |value| score.format(value),
        );
    }
    heading(ui, chrome, "Players can add", 0.0);
    for element in PLACEABLE {
        let mut on = edited.elements.contains(&element);
        if switch(ui, chrome, Tool::Place(element).name(), &mut on).changed() {
            match on {
                true => edited.elements.push(element),
                false => edited.elements.retain(|&other| other != element),
            }
        }
    }
    choice.or((edited != *rules).then_some(AuthorChoice::Rules(edited)))
}

fn number(
    ui: &mut Ui,
    chrome: &Chrome,
    title: &str,
    value: &mut f64,
    range: RangeInclusive<f64>,
    shown: impl Fn(f64) -> String,
) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    ui.spacing_mut().slider_width = ui.available_width();
    ui.add(
        Slider::new(value, range)
            .show_value(false)
            .clamping(SliderClamping::Edits),
    );
    ui.painter().text(
        row.left_center(),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(LABEL_SIZE),
        chrome.subtext,
    );
    ui.painter().text(
        row.right_center(),
        Align2::RIGHT_CENTER,
        shown(*value),
        FontId::monospace(LABEL_SIZE),
        chrome.text,
    );
    ui.add_space(8.0);
}

fn holder_name(world: &World, holder: Entity) -> String {
    world
        .get::<&Label>(holder)
        .ok()
        .map(|label| label.text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "Set".to_owned())
}

fn fits(world: &World, entity: Entity, role: &Role) -> bool {
    match role.kind {
        RoleKind::Synapse => world.satisfies::<&CurrentSynapse>(entity),
        RoleKind::Element => !world.satisfies::<&crate::components::Connection>(entity),
    }
}

fn role_row(
    ui: &mut Ui,
    chrome: &Chrome,
    world: &World,
    selection: Option<Entity>,
    role: &Role,
) -> bool {
    let holder = challenges::part_holder(world, role.part);
    let (row, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROLE_ROW_HEIGHT), Sense::hover());
    let names = row.width() - ROLE_BUTTON_WIDTH - BUTTON_GAP;
    ui.painter().text(
        row.left_center(),
        Align2::LEFT_CENTER,
        role.name,
        FontId::proportional(13.0),
        chrome.text,
    );
    let (held, color) = match holder {
        Some(holder) => (holder_name(world, holder), chrome.subtext),
        None => ("Missing".to_owned(), chrome.danger),
    };
    ui.painter().text(
        pos2(row.left() + names * 0.5, row.center().y),
        Align2::LEFT_CENTER,
        held,
        FontId::proportional(12.5),
        color,
    );
    let usable =
        selection.is_some_and(|entity| Some(entity) != holder && fits(world, entity, role));
    if !usable {
        return false;
    }
    let target = Rect::from_min_max(
        pos2(row.right() - ROLE_BUTTON_WIDTH, row.top() + 2.0),
        row.max,
    );
    ui.push_id(role.name, |ui| {
        button(ui, target, USE_SELECTED, false, chrome).clicked()
    })
    .inner
}

fn status_row(ui: &mut Ui, chrome: &Chrome, name: &str, present: bool) {
    let (row, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROLE_ROW_HEIGHT), Sense::hover());
    ui.painter().text(
        row.left_center(),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(13.0),
        chrome.text,
    );
    let (text, color) = match present {
        true => ("Set", chrome.subtext),
        false => ("Missing", chrome.danger),
    };
    ui.painter().text(
        pos2(
            row.left() + (row.width() - ROLE_BUTTON_WIDTH - BUTTON_GAP) * 0.5,
            row.center().y,
        ),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(12.5),
        color,
    );
}
