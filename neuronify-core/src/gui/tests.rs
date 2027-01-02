use egui::{pos2, vec2, Event, FullOutput, PointerButton, Pos2, RawInput, Shape};
use glam::Vec3;
use hecs::Entity;

use super::*;
use crate::components::{
    CompartmentSoma, Connection, CurrentSynapse, Dendrite, Hertz, Label, LeakyNeuron, Micrometres,
    Milliseconds, Millivolts, Nanoamperes, NeuronType, NodeState, Plasticity, Seconds,
};
use crate::constants::{DEFAULT_SPEED, STIMULATION_CURRENT};
use crate::elements::{spawn_compartment, spawn_ending, Element};
use crate::measurement::{firing_rate, loudspeaker, spike_detector, voltmeter, Meter};
use crate::settings::Setting;
use crate::stimuli::alternating_current::AlternatingCurrent;
use crate::stimuli::regular_spike_generator::RegularSpikeGenerator;
use crate::stimuli::{
    alternating_current, current_source, receptive_field, regular_spike_generator, visual_input,
    CurrentClamp, Stimulus,
};
use crate::tools::{ConnectionMode, Morphology, Tool};
use rail::STROKE_ID;

const SCREEN: Vec2 = vec2(1280.0, 800.0);
const PHONE: Vec2 = vec2(390.0, 760.0);
const EMBED: Vec2 = vec2(676.0, 400.0);

struct Harness {
    context: Context,
    screen: Vec2,
    gui: Gui,
    editor: Editor,
    world: World,
    theme: Theme,
    running: bool,
    speed: f64,
    choice: Option<MenuChoice>,
    output: Option<FullOutput>,
    opened_urls: Vec<String>,
    time: f64,
    saving: Saving,
}

impl Harness {
    fn new(edit_enabled: bool) -> Harness {
        Harness::with(edit_enabled, World::new(), None)
    }

    fn with(edit_enabled: bool, world: World, selection: Option<Entity>) -> Harness {
        Harness::sized(SCREEN, edit_enabled, world, selection)
    }

    fn phone(edit_enabled: bool, world: World, selection: Option<Entity>) -> Harness {
        Harness::sized(PHONE, edit_enabled, world, selection)
    }

    fn sized(screen: Vec2, edit_enabled: bool, world: World, selection: Option<Entity>) -> Harness {
        let mut harness = Harness {
            context: Context::default(),
            screen,
            gui: Gui::default(),
            editor: Editor::default(),
            world,
            theme: Theme::Dark,
            running: true,
            speed: DEFAULT_SPEED,
            choice: None,
            output: None,
            opened_urls: Vec::new(),
            time: 0.0,
            saving: Saving::Save,
        };
        harness.editor.tool = if edit_enabled { Tool::Edit } else { Tool::View };
        harness.editor.selection = selection;
        for _ in 0..3 {
            harness.frame(vec![]);
        }
        harness
    }

    fn frame(&mut self, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.screen)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let Harness {
            context,
            gui,
            editor,
            world,
            theme,
            running,
            speed,
            choice,
            time,
            saving,
            ..
        } = self;
        let output = context.run_ui(input, |ui| {
            let controls = Controls {
                editor,
                world,
                theme,
                time: Seconds(*time).to_milliseconds(),
                running,
                speed,
                fps: Hertz(60.0),
                saving: *saving,
                stimulate_pulse: None,
                edit_hint: None,
            };
            if let Some(picked) = gui.show(ui.ctx(), controls) {
                *choice = Some(picked);
            }
        });
        for command in &output.platform_output.commands {
            if let egui::OutputCommand::OpenUrl(open) = command {
                self.opened_urls.push(open.url.clone());
            }
        }
        self.output = Some(output);
        self.time += 0.1;
    }

    fn embedded(screen: Vec2, world: World, selection: Option<Entity>) -> Harness {
        let mut harness = Harness::sized(screen, false, world, selection);
        harness.gui = Gui::new(Hosting::Embed);
        for _ in 0..3 {
            harness.frame(vec![]);
        }
        harness
    }

    fn unfold(&mut self) {
        self.click_area("edit_button");
        for _ in 0..2 {
            self.frame(vec![]);
        }
    }

    fn editing(&self) -> bool {
        self.editor.tool.edits()
    }

    fn shown_areas(&self) -> Vec<Id> {
        let mut shown: Vec<Id> = self.context.memory(|memory| {
            memory
                .areas()
                .visible_layer_ids()
                .into_iter()
                .filter(|layer| layer.order != Order::Background)
                .map(|layer| layer.id)
                .collect()
        });
        shown.sort_by_key(|id| id.value());
        shown
    }

    fn click_area(&mut self, id: &str) {
        self.frame(vec![]);
        let rect = self
            .context
            .memory(|memory| memory.area_rect(Id::new(id)))
            .unwrap_or_else(|| panic!("{id} is not on screen"));
        self.click(rect.center());
    }

    fn click(&mut self, position: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.frame(vec![Event::PointerMoved(position), button(true)]);
        self.frame(vec![button(false)]);
        self.frame(vec![]);
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.frame(vec![Event::PointerMoved(from), button(from, true)]);
        for step in 1..=4 {
            self.frame(vec![Event::PointerMoved(
                from + (to - from) * step as f32 / 4.0,
            )]);
        }
        self.frame(vec![button(to, false)]);
        for _ in 0..5 {
            self.frame(vec![]);
        }
    }

    fn text_rect(&self, text: &str) -> Option<Rect> {
        self.output
            .as_ref()?
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                Shape::Text(shape) if shape.galley.text() == text => {
                    Some(Rect::from_min_size(shape.pos, shape.galley.size()))
                }
                _ => None,
            })
    }

    fn inspector_shapes(&self) -> Vec<(Option<String>, Rect)> {
        let inspector = ["inspector", "inspector_sheet"]
            .into_iter()
            .find_map(|id| self.context.memory(|memory| memory.area_rect(Id::new(id))))
            .expect("the inspector is open");
        let Some(output) = &self.output else {
            return Vec::new();
        };
        output
            .shapes
            .iter()
            .filter(|clipped| clipped.clip_rect.height() < self.screen.y)
            .filter_map(|clipped| {
                let (text, rect) = match &clipped.shape {
                    Shape::Text(shape) if !shape.galley.text().trim().is_empty() => (
                        Some(shape.galley.text().to_string()),
                        Rect::from_min_size(shape.pos, shape.galley.size()),
                    ),
                    Shape::Rect(shape) if shape.fill.a() > 0 => (None, shape.rect),
                    _ => return None,
                };
                Some((text, rect.intersect(clipped.clip_rect)))
            })
            .filter(|(_, rect)| rect.is_positive() && inspector.contains(rect.center()))
            .collect()
    }

    fn text_position(&self, text: &str) -> Option<Pos2> {
        Some(self.text_rect(text)?.center())
    }

    fn press_the_middle_of_slider(&mut self, label: &str, value: &str) {
        let label = self.text_rect(label).unwrap();
        let value = self.text_rect(value).unwrap();
        let middle = pos2(
            (label.left() + value.right()) / 2.0,
            label.center().y + 22.0,
        );
        self.drag(middle, middle);
    }

    fn shows(&self, text: &str) -> bool {
        self.text_position(text).is_some()
    }

    fn scroll_inspector_to_the_end(&mut self) {
        self.scroll_to_the_end_at(pos2(self.screen.x - 100.0, self.screen.y / 2.0));
    }

    fn scroll_to_the_end_at(&mut self, position: Pos2) {
        self.frame(vec![
            Event::PointerMoved(position),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -10_000.0),
                modifiers: Default::default(),
                phase: egui::TouchPhase::Move,
            },
        ]);
        for _ in 0..3 {
            self.frame(vec![]);
        }
    }

    fn click_button(&mut self, id: &str) {
        let response = self
            .context
            .read_response(Id::new(id))
            .unwrap_or_else(|| panic!("{id} is not on screen"));
        self.click(response.rect.center());
    }

    fn press(&mut self, modifiers: Modifiers, key: Key) {
        self.frame(
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                })
                .into(),
        );
    }

    fn click_text(&mut self, text: &str) {
        let position = self
            .text_position(text)
            .unwrap_or_else(|| panic!("{text} is not on screen"));
        self.click(position);
    }
}

fn corner_button(from_right: usize) -> Pos2 {
    pos2(
        SCREEN.x - MARGIN - FAB_SIZE / 2.0 - from_right as f32 * (FAB_SIZE + FAB_GAP),
        SCREEN.y - MARGIN - FAB_SIZE / 2.0,
    )
}

#[test]
fn a_file_error_closes_with_its_button() {
    let context = Context::default();
    let mut error = Some(FileError::load("Could not read save file".to_owned()));
    let frame = |events: Vec<Event>, error: &mut Option<FileError>| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
            events,
            ..Default::default()
        };
        let _ = context.run_ui(input, |ui| file_error(ui.ctx(), error));
    };
    frame(vec![], &mut error);
    frame(vec![], &mut error);
    let window = context
        .memory(|memory| memory.area_rect(Id::new("Could not load file")))
        .unwrap();
    let close = pos2(window.right() - 14.0, window.top() + 14.0);
    let button = |pressed| Event::PointerButton {
        pos: close,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(vec![Event::PointerMoved(close), button(true)], &mut error);
    frame(vec![button(false)], &mut error);
    assert!(error.is_none());
}

#[test]
fn view_and_edit_sit_at_the_top_of_the_rail() {
    let mut harness = Harness::new(true);
    harness.click_text("View");
    assert!(!harness.editing());
    harness.click_text("Edit");
    assert!(harness.editing());
    assert!(harness.text_position("View").unwrap().y < harness.text_position("Edit").unwrap().y);
}

#[test]
fn the_examples_button_asks_for_the_landing_screen() {
    let mut harness = Harness::new(true);
    harness.click(corner_button(0));
    assert!(matches!(harness.choice, Some(MenuChoice::Examples)));
    assert!(harness.editing());
}

#[test]
fn the_rail_shows_while_viewing_too() {
    assert!(Harness::new(true).shows("Neurons"));
    assert!(Harness::new(false).shows("Neurons"));
}

#[test]
fn the_rail_hides_behind_a_round_button() {
    let mut harness = Harness::new(false);
    let area = |harness: &Harness, id: &str| {
        harness
            .context
            .memory(|memory| memory.area_rect(Id::new(id)))
            .unwrap()
    };
    let rail = area(&harness, "rail");
    assert_eq!(rail.bottom(), SCREEN.y - MARGIN);
    harness.click(rail.center_bottom() - vec2(0.0, 12.0));
    assert!(!harness.shows("Neurons"));
    assert!(!harness.gui.rail_shown());
    harness.frame(vec![]);
    let button = area(&harness, "show_rail");
    assert!(button.width() < RAIL_WIDTH && button.bottom() > rail.center().y);
    harness.click(button.center());
    assert!(harness.shows("Neurons"));
    assert_eq!(harness.editor.tool, Tool::View);
}

#[test]
fn the_rail_fits_a_short_window_and_can_still_hide() {
    let short = vec2(SCREEN.x, 600.0);
    let mut harness = Harness::sized(short, true, World::new(), None);
    let rail = harness
        .context
        .memory(|memory| memory.area_rect(Id::new("rail")))
        .unwrap();
    assert!(rail.bottom() <= short.y - MARGIN + 0.5, "{rail:?}");
    harness.scroll_to_the_end_at(rail.center());
    harness.click(rail.center_bottom() - vec2(0.0, 12.0));
    assert!(!harness.gui.rail_shown());
}

#[test]
fn a_tool_on_the_rail_is_chosen_with_one_click() {
    let mut harness = Harness::new(true);
    harness.click_text("Erase");
    assert_eq!(harness.editor.tool, Tool::Erase);
}

#[test]
fn a_group_opens_a_flyout_to_choose_from() {
    let mut harness = Harness::new(true);
    assert!(!harness.shows("Inhibitory neuron"));
    harness.click_text("Neurons");
    harness.click_text("Inhibitory neuron");
    assert_eq!(harness.editor.tool, Tool::Place(Element::InhibitoryNeuron));
    assert!(!harness.shows("Inhibitory neuron"));
}

#[test]
fn the_add_heading_folds_the_elements_behind_an_add_button() {
    let mut harness = Harness::new(false);
    harness.click_text("Neurons");
    assert!(harness.shows("Point neurons"));
    harness.click_text("ADD");
    assert!(!harness.shows("Neurons") && !harness.shows("Point neurons"));
    harness.press(Modifiers::NONE, Key::N);
    assert_eq!(harness.editor.tool, Tool::Place(Element::ExcitatoryNeuron));
    harness.click_text("Add");
    assert!(harness.shows("Neurons") && harness.shows("ADD"));
}

#[test]
fn pressing_outside_closes_the_flyout() {
    let mut harness = Harness::new(true);
    harness.click_text("Stimuli");
    assert!(harness.shows("Touch sensor"));
    harness.click(pos2(700.0, 400.0));
    assert!(!harness.shows("Touch sensor"));
    assert_eq!(harness.editor.tool, Tool::Edit);
}

#[test]
fn clicking_stimulate_again_sets_the_current() {
    let mut harness = Harness::new(true);
    harness.click_text("Stimulate");
    assert_eq!(harness.editor.tool, Tool::Stimulate);
    assert!(!harness.shows("300 pA"));
    harness.click_text("Stimulate");
    harness.press_the_middle_of_slider("Current", "300 pA");
    let current = harness.editor.stimulation.current;
    assert!(
        current > Nanoamperes(0.01) && current < STIMULATION_CURRENT,
        "{current}"
    );
    harness.click(pos2(700.0, 400.0));
    assert!(harness.shows("Current"));
    harness.click_text("Stimulate");
    assert!(!harness.shows("Current"));
    harness.click_text("Stimulate");
    harness.click_text("Erase");
    assert!(!harness.shows("Current"));
}

#[test]
fn the_neurons_flyout_chooses_between_point_and_compartmental_neurons() {
    let mut harness = Harness::new(true);
    harness.click_text("Neurons");
    assert!(harness.shows("Drag from a neuron to connect it to another."));
    harness.click_text("Compartmental neurons");
    assert_eq!(harness.editor.morphology, Morphology::Compartmental);
    assert!(harness.shows("Drag from a neuron or dendrite to grow an axon."));
    harness.click_text("Point neurons");
    assert_eq!(harness.editor.morphology, Morphology::Point);
}

#[test]
fn the_neurons_flyout_keeps_the_older_bursting_neuron_folded_under_deprecated() {
    let mut harness = Harness::new(true);
    harness.click_text("Neurons");
    assert!(harness.shows("Bursting neuron"));
    assert!(!harness.shows("Older bursting neuron"));
    harness.click_text("DEPRECATED");
    let thalamic = harness.text_position("Thalamic neuron").unwrap();
    let older = harness.text_position("Older bursting neuron").unwrap();
    assert!(thalamic.y < older.y);
    harness.click_text("Older bursting neuron");
    assert_eq!(
        harness.editor.tool,
        Tool::Place(Element::DeprecatedBurstNeuron)
    );
}

#[test]
fn compartmental_neurons_leave_out_the_bursting_and_thalamic_neurons() {
    let mut harness = Harness::new(true);
    harness.click_text("Neurons");
    harness.click_text("Thalamic neuron");
    assert_eq!(harness.editor.tool, Tool::Place(Element::ThalamicNeuron));
    harness.click_text("Neurons");
    harness.click_text("Compartmental neurons");
    assert_eq!(harness.editor.tool, Tool::Place(Element::ExcitatoryNeuron));
    assert!(!harness.shows("Bursting neuron"));
    assert!(!harness.shows("Thalamic neuron"));
    harness.click_text("DEPRECATED");
    assert!(harness.shows("Older bursting neuron"));
    harness.click_text("Point neurons");
    assert!(harness.shows("Bursting neuron"));
    assert!(harness.shows("Thalamic neuron"));
}

#[test]
fn the_add_sheet_keeps_the_older_bursting_neuron_folded_under_deprecated_at_the_bottom() {
    let mut harness = Harness::phone(false, World::new(), None);
    harness.click_text("Add");
    assert!(harness.shows("Thalamic neuron"));
    assert!(!harness.shows("Older bursting neuron"));
    harness.scroll_to_the_end_at(harness.text_position("Thalamic neuron").unwrap());
    let deprecated = harness.text_position("DEPRECATED").unwrap();
    harness.frame(vec![Event::PointerMoved(deprecated)]);
    harness.click(deprecated);
    harness.frame(vec![]);
    let note = harness
        .text_position(Tool::Place(Element::Note).name())
        .unwrap();
    let older = harness.text_rect("Older bursting neuron").unwrap();
    assert!(note.y < older.center().y);
    assert!(older.bottom() < harness.text_rect("Add").unwrap().top());
    harness.frame(vec![Event::PointerMoved(older.center())]);
    harness.click(older.center());
    assert_eq!(
        harness.editor.tool,
        Tool::Place(Element::DeprecatedBurstNeuron)
    );
}

fn stroke_button(harness: &mut Harness) -> Option<Rect> {
    for _ in 0..3 {
        harness.frame(vec![]);
    }
    let response = harness.context.read_response(Id::new(STROKE_ID))?;
    Some(response.rect)
}

#[test]
fn the_stroke_button_beside_the_rail_picks_a_stroke_that_stays_for_other_tools() {
    let mut harness = Harness::new(true);
    assert_eq!(stroke_button(&mut harness), None);
    harness.click_text("Connect");
    harness.click_text("Axon");
    let button = stroke_button(&mut harness).unwrap();
    let connect = harness.text_rect("Connect").unwrap();
    assert!(button.left() > connect.right());
    assert!(button.y_range().contains(connect.top()));
    assert_eq!(
        harness.editor.connection_mode(&harness.world),
        ConnectionMode::Chain
    );
    harness.editor.take_settings_changed();
    harness.click_button(STROKE_ID);
    assert!(harness.shows("Connect to a single neuron"));
    harness.click_text("Single");
    assert_eq!(
        harness.editor.connection_mode(&harness.world),
        ConnectionMode::One
    );
    assert!(harness.editor.take_settings_changed());
    assert!(!harness.shows("Connect to a single neuron"));
    harness.click_text("Erase");
    assert_eq!(stroke_button(&mut harness), None);
    harness.press(Modifiers::NONE, Key::C);
    assert_eq!(harness.editor.tool, Tool::Axon);
    assert_eq!(
        harness.editor.connection_mode(&harness.world),
        ConnectionMode::One
    );
}

#[test]
fn placing_neurons_and_stimuli_offers_the_stroke_but_dendrites_do_not() {
    let mut harness = Harness::new(true);
    for (tool, offered) in [
        (Tool::Place(Element::ExcitatoryNeuron), true),
        (Tool::Place(Element::Stimulus(Stimulus::TouchSensor)), true),
        (Tool::StaticConnection, true),
        (Tool::Dendrite, false),
        (Tool::Place(Element::Note), false),
        (Tool::Meter(Meter::Voltmeter), false),
    ] {
        harness.editor.tool = tool;
        assert_eq!(stroke_button(&mut harness).is_some(), offered, "{tool:?}");
    }
}

#[test]
fn phones_pick_the_stroke_from_a_button_above_add() {
    let mut harness = Harness::phone(false, World::new(), None);
    harness.editor.tool = Tool::StaticConnection;
    let button = stroke_button(&mut harness).unwrap();
    let add = harness.text_rect("Add").unwrap();
    assert!(button.bottom() < add.top());
    assert!((button.center().x - add.center().x).abs() < 1.0);
    harness.click_button(STROKE_ID);
    harness.click_text("Spread");
    assert_eq!(
        harness.editor.connection_mode(&harness.world),
        ConnectionMode::FanOut
    );
    harness.click_text("Add");
    assert_eq!(stroke_button(&mut harness), None);
}

#[test]
fn the_stimuli_say_how_to_connect_them() {
    let hint = "Press and drag to place a stimulus and connect it to a neuron.";
    let mut harness = Harness::new(true);
    harness.click_text("Stimuli");
    assert!(harness.shows(hint));

    let mut harness = Harness::phone(false, World::new(), None);
    harness.click_text("Add");
    let height = |harness: &Harness, text: &str| harness.text_position(text).unwrap().y;
    assert!(height(&harness, "STIMULI") < height(&harness, hint));
    assert!(height(&harness, hint) < height(&harness, "Current source"));
}

#[test]
fn the_menu_switches_firing_rates_on_and_voltages_off() {
    use crate::components::{NeuronDisplay, Setting};
    let mut harness = Harness::new(true);
    harness.click_text("Menu");
    harness.click_text("Show firing rate");
    harness.click_text("Show voltage");
    let display = NeuronDisplay::of(&harness.world);
    assert!(display.firing_rate);
    assert!(!display.voltage);
}

#[test]
fn the_menu_picks_rings_and_which_way_they_point() {
    use crate::components::{ConnectionDirection, ConnectionView, Setting};
    let mut harness = Harness::new(true);
    harness.click_text("Menu");
    assert!(!harness.shows("Outputs"));
    let left = harness.text_rect("Connections").unwrap().left() - 8.0;
    assert!(harness.text_rect("None").unwrap().right() < left + MENU_WIDTH);
    harness.click_text("Rings");
    harness.click_text("Outputs");
    assert_eq!(ConnectionView::of(&harness.world), ConnectionView::Rings);
    assert_eq!(
        ConnectionDirection::of(&harness.world),
        ConnectionDirection::Outputs
    );
}

#[test]
fn the_menu_reaches_down_to_the_margin_before_it_scrolls() {
    let screen = vec2(SCREEN.x, 700.0);
    let mut harness = Harness::sized(screen, true, World::new(), None);
    harness.click_text("Menu");
    let menu = harness
        .context
        .memory(|memory| memory.area_rect(Id::new("menu")))
        .unwrap();
    assert!(menu.bottom() <= screen.y - MARGIN);
    assert!(menu.bottom() > screen.y - MARGIN - MENU_ROW_HEIGHT);
}

#[test]
fn the_menu_switches_the_theme() {
    let mut harness = Harness::new(true);
    harness.click_text("Menu");
    harness.click_text("Light");
    assert_eq!(harness.theme, Theme::Light);
}

#[test]
fn the_menu_opens_the_examples() {
    let mut harness = Harness::new(false);
    harness.click(pos2(MARGIN + FAB_SIZE / 2.0, MARGIN + FAB_SIZE / 2.0));
    harness.click_text("Examples");
    assert!(matches!(harness.choice, Some(MenuChoice::Examples)));
    assert!(!harness.shows("Examples"));
}

#[test]
fn the_menu_opens_about() {
    let mut harness = Harness::new(false);
    harness.click_text("Menu");
    harness.click_text("About Neuronify");
    assert_eq!(harness.choice, Some(MenuChoice::About));
    assert!(!harness.shows("About Neuronify"));
}

#[test]
fn the_menu_opens_feedback() {
    let mut harness = Harness::new(false);
    harness.click_text("Menu");
    harness.click_text("Send feedback…");
    assert_eq!(harness.choice, Some(MenuChoice::Feedback));
    assert!(!harness.shows("Send feedback…"));
}

#[test]
fn the_menu_opens_the_support_page() {
    let mut harness = Harness::new(false);
    harness.click_text("Menu");
    harness.click_text("Support Neuronify");
    assert_eq!(harness.opened_urls, [crate::links::SUPPORT]);
    assert_eq!(harness.choice, None);
    assert!(!harness.shows("Support Neuronify"));
}

#[test]
fn the_menu_asks_for_a_new_simulation_and_to_open_and_save() {
    for (row, asked) in [
        ("New simulation", MenuChoice::NewSimulation),
        ("Open…", MenuChoice::Open),
        ("Save…", MenuChoice::Save),
    ] {
        let mut harness = Harness::new(false);
        harness.click(pos2(MARGIN + FAB_SIZE / 2.0, MARGIN + FAB_SIZE / 2.0));
        harness.click_text(row);
        assert_eq!(harness.choice, Some(asked));
    }
}

#[test]
fn the_menu_offers_to_share_where_the_browser_can() {
    for (saving, save, share) in [
        (Saving::Save, true, false),
        (Saving::SaveOrShare, true, true),
        (Saving::Share, false, true),
    ] {
        let mut harness = Harness::new(false);
        harness.saving = saving;
        harness.click(pos2(MARGIN + FAB_SIZE / 2.0, MARGIN + FAB_SIZE / 2.0));
        assert_eq!(harness.shows("Save…"), save);
        assert_eq!(harness.shows("Share…"), share);
        if share {
            harness.click_text("Share…");
            assert_eq!(harness.choice, Some(MenuChoice::Share));
        }
    }
}

fn one_neuron() -> (World, Entity) {
    let mut world = World::new();
    let neuron = Element::AdaptiveNeuron.spawn(&mut world, Vec3::ZERO);
    (world, neuron)
}

#[test]
fn the_inspector_shows_the_selection() {
    for edit_enabled in [true, false] {
        let (world, neuron) = one_neuron();
        let harness = Harness::with(edit_enabled, world, Some(neuron));
        assert!(harness.shows("Adaptive neuron"));
        assert!(harness.shows("Threshold"));
    }
    assert!(!Harness::new(true).shows("Threshold"));
}

#[test]
fn a_selection_starts_editing_on_desktops_and_phones() {
    for screen in [SCREEN, PHONE] {
        let (world, neuron) = one_neuron();
        let harness = Harness::sized(screen, false, world, Some(neuron));
        assert_eq!(harness.editor.tool, Tool::Edit);
    }
}

#[test]
fn choosing_view_leaves_the_selection_behind() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::with(true, world, Some(neuron));

    harness.press(Modifiers::NONE, Key::H);
    harness.frame(vec![]);

    assert_eq!(harness.editor.tool, Tool::View);
    assert_eq!(harness.editor.selection, None);
}

#[test]
fn the_inspector_explains_each_setting() {
    let (world, neuron) = one_neuron();
    let harness = Harness::with(true, world, Some(neuron));
    for setting in [
        Setting::THRESHOLD,
        Setting::RESTING_POTENTIAL,
        Setting::CAPACITANCE,
    ] {
        assert!(harness.shows(setting.label));
        assert!(harness.shows(setting.description));
    }
}

#[test]
fn the_inspector_leaves_values_beyond_a_slider_alone() {
    let (world, neuron) = one_neuron();
    world.get::<&mut LeakyNeuron>(neuron).unwrap().threshold = Millivolts(0.5);
    let harness = Harness::with(true, world, Some(neuron));
    assert_eq!(
        harness.world.get::<&LeakyNeuron>(neuron).unwrap().threshold,
        Millivolts(0.5)
    );
}

#[test]
fn spike_generators_reach_a_thousand_spikes_a_second() {
    let mut world = World::new();
    let generator = Stimulus::RegularSpikeGenerator.spawn(&mut world, Vec3::ZERO);
    let mut harness = Harness::with(true, world, Some(generator));
    let slider = harness
        .text_position(regular_spike_generator::FREQUENCY.label)
        .unwrap()
        + vec2(0.0, 22.0);
    harness.drag(slider, slider + vec2(400.0, 0.0));
    let frequency = harness
        .world
        .get::<&RegularSpikeGenerator>(generator)
        .unwrap()
        .frequency;
    assert_eq!(frequency, Hertz(1000.0));
}

#[test]
fn current_sources_reach_thirty_nanoamperes() {
    let mut world = World::new();
    let source = Stimulus::CurrentSource.spawn(&mut world, Vec3::ZERO);
    let mut harness = Harness::with(true, world, Some(source));
    let slider = harness
        .text_position(current_source::CURRENT.label)
        .unwrap()
        + vec2(0.0, 22.0);
    harness.drag(slider, slider + vec2(400.0, 0.0));
    let current = harness
        .world
        .get::<&CurrentClamp>(source)
        .unwrap()
        .current_output;
    assert_eq!(current, Nanoamperes(30.0));
}

#[test]
fn a_neuron_with_dendrites_sets_its_soma_diameter_instead_of_resistance_and_capacitance() {
    let mut world = World::new();
    let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
    crate::dendrites::spawn_dendrites(&mut world, neuron);
    world.remove_one::<CompartmentSoma>(neuron).unwrap();
    let mut harness = Harness::with(true, world, Some(neuron));
    assert!(!harness.shows(Setting::RESISTANCE.label));
    assert!(!harness.shows(Setting::CAPACITANCE.label));
    let slider = harness.text_position(Setting::SOMA_DIAMETER.label).unwrap() + vec2(0.0, 22.0);
    harness.drag(slider, slider + vec2(400.0, 0.0));
    let diameter = harness
        .world
        .get::<&LeakyNeuron>(neuron)
        .unwrap()
        .soma_diameter;
    assert_eq!(diameter, Micrometres(100.0));
}

#[test]
fn a_compartment_soma_sets_its_spike_threshold_instead_of_the_firing_rule() {
    let mut world = World::new();
    let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
    crate::dendrites::spawn_dendrites(&mut world, neuron);
    let mut harness = Harness::with(true, world, Some(neuron));
    for hidden in [
        Setting::THRESHOLD,
        Setting::RESET,
        Setting::REFRACTORY_PERIOD,
        Setting::RESISTANCE,
        Setting::CAPACITANCE,
    ] {
        assert!(!harness.shows(hidden.label), "{}", hidden.label);
    }
    assert!(harness.shows(Setting::RESTING_POTENTIAL.label));
    assert!(harness.shows(Setting::SOMA_DIAMETER.label));
    let slider = harness
        .text_position(Setting::SPIKE_THRESHOLD.label)
        .unwrap()
        + vec2(0.0, 22.0);
    harness.drag(slider, slider + vec2(400.0, 0.0));
    let threshold = harness
        .world
        .get::<&CompartmentSoma>(neuron)
        .unwrap()
        .threshold;
    assert_eq!(threshold, Millivolts(50.0));
}

fn type_of(world: &World, entity: Entity) -> NeuronType {
    *world.get::<&NeuronType>(entity).unwrap()
}

#[test]
fn neurons_switch_between_excitatory_and_inhibitory_with_undo() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::with(true, world, Some(neuron));
    harness.click_text("Inhibitory");
    assert_eq!(type_of(&harness.world, neuron), NeuronType::Inhibitory);
    assert!(harness.shows("Adaptive neuron"));

    harness.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(type_of(&harness.world, neuron), NeuronType::Excitatory);
}

#[test]
fn switching_a_compartmental_neuron_switches_its_dendrites() {
    let mut world = World::new();
    let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
    crate::dendrites::spawn_dendrites(&mut world, neuron);
    let dendrites = crate::dendrites::compartment_tree(&world, neuron);
    assert!(!dendrites.is_empty());
    let mut harness = Harness::with(true, world, Some(neuron));
    harness.click_text("Inhibitory");
    for &dendrite in &dendrites {
        assert_eq!(type_of(&harness.world, dendrite), NeuronType::Inhibitory);
    }

    harness.press(Modifiers::COMMAND, Key::Z);
    for &dendrite in &dendrites {
        assert_eq!(type_of(&harness.world, dendrite), NeuronType::Excitatory);
    }
}

#[test]
fn spike_generators_switch_type_but_touch_sensors_and_current_sources_do_not() {
    for (element, switches) in [
        (Element::Stimulus(Stimulus::RegularSpikeGenerator), true),
        (Element::Stimulus(Stimulus::PoissonGenerator), true),
        (Element::Stimulus(Stimulus::TouchSensor), false),
        (Element::Stimulus(Stimulus::CurrentSource), false),
    ] {
        let mut world = World::new();
        let entity = element.spawn(&mut world, Vec3::ZERO);
        let harness = Harness::with(true, world, Some(entity));
        assert_eq!(harness.shows("Inhibitory"), switches, "{element:?}");
    }
}

#[test]
fn the_inspector_shows_every_neuron_setting_from_neuronify_1() {
    let mut world = World::new();
    let leaky = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
    let harness = Harness::with(true, world, Some(leaky));
    for setting in [
        Setting::TYPE,
        Setting::REFRACTORY_PERIOD,
        Setting::THRESHOLD,
        Setting::RESET,
        Setting::RESTING_POTENTIAL,
        Setting::RESISTANCE,
        Setting::CAPACITANCE,
        Setting::TIME_CONSTANT,
    ] {
        assert!(harness.shows(setting.label), "{setting:?}");
        assert!(harness.shows(setting.description), "{setting:?}");
    }
    assert!(harness.shows("20.0 ms"));
    assert!(!harness.shows(Setting::ADAPTATION.label));

    let (world, adaptive) = one_neuron();
    let harness = Harness::with(true, world, Some(adaptive));
    assert!(harness.shows(Setting::ADAPTATION.label));
    assert!(harness.shows(Setting::ADAPTATION_TIME_CONSTANT.label));
}

#[test]
fn the_threshold_stays_above_the_reset() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::with(true, world, Some(neuron));
    let slider = harness.text_position(Setting::THRESHOLD.label).unwrap() + vec2(0.0, 22.0);
    harness.drag(slider, slider - vec2(400.0, 0.0));
    let neuron = harness.world.get::<&LeakyNeuron>(neuron).unwrap();
    assert!(neuron.threshold > neuron.initial_potential);
    assert!(neuron.threshold - neuron.initial_potential < Millivolts(1.0));
}

#[test]
fn undoing_a_refractory_period_leaves_the_voltage_alone() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::with(true, world, Some(neuron));
    let slider = harness
        .text_position(Setting::REFRACTORY_PERIOD.label)
        .unwrap()
        + vec2(0.0, 22.0);
    harness.drag(slider, slider + vec2(120.0, 0.0));
    let refractory_period = |harness: &Harness| {
        harness
            .world
            .get::<&LeakyNeuron>(neuron)
            .unwrap()
            .refractory_period
    };
    assert_ne!(refractory_period(&harness), Milliseconds(2.0));
    harness.world.get::<&mut NodeState>(neuron).unwrap().voltage = Millivolts(-60.0);

    harness.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(refractory_period(&harness), Milliseconds(2.0));
    assert_eq!(
        harness.world.get::<&NodeState>(neuron).unwrap().voltage,
        Millivolts(-60.0)
    );
}

#[test]
fn a_selected_learning_synapse_shows_how_much_it_has_learned() {
    for learning in [false, true] {
        let mut world = World::new();
        let a = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
        let b = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::X * 10.0);
        let synapse = crate::elements::spawn_synapse(&mut world, a, b);
        if learning {
            world
                .insert_one(synapse, Plasticity::starting_at(0.4))
                .unwrap();
        }
        let harness = Harness::with(true, world, Some(synapse));
        assert_eq!(harness.shows("Learned strength"), learning);
        assert_eq!(harness.shows("40 %"), learning);
    }
}

#[test]
fn a_selected_synapse_shows_its_settings_and_undoes_them() {
    let mut world = World::new();
    let a = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
    let b = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::X * 10.0);
    let synapse = crate::elements::spawn_synapse(&mut world, a, b);
    let mut harness = Harness::with(true, world, Some(synapse));
    assert!(harness.shows("Synapse"));
    for setting in [
        Setting::MAXIMUM_CURRENT,
        Setting::SYNAPSE_TIME_CONSTANT,
        Setting::DELAY,
    ] {
        assert!(harness.shows(setting.label), "{setting:?}");
        assert!(harness.shows(setting.description), "{setting:?}");
    }
    let maximum_current = |harness: &Harness| {
        harness
            .world
            .get::<&CurrentSynapse>(synapse)
            .unwrap()
            .maximum_current
    };
    let slider = harness
        .text_position(Setting::MAXIMUM_CURRENT.label)
        .unwrap()
        + vec2(0.0, 22.0);
    harness.drag(slider, slider + vec2(400.0, 0.0));
    assert_eq!(maximum_current(&harness), Nanoamperes(10.0));
    harness
        .world
        .get::<&mut CurrentSynapse>(synapse)
        .unwrap()
        .exponential = 0.5;

    harness.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(
        maximum_current(&harness),
        CurrentSynapse::default().maximum_current
    );
    assert_eq!(
        harness
            .world
            .get::<&CurrentSynapse>(synapse)
            .unwrap()
            .exponential,
        0.5
    );
}

#[test]
fn a_voltmeter_sets_the_voltages_at_the_top_and_bottom_of_its_plots() {
    let mut world = World::new();
    let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
    let voltmeter = Meter::Voltmeter.spawn_measuring(&mut world, neuron, Vec3::Z * 3.0);
    let mut harness = Harness::with(true, world, Some(voltmeter));
    for setting in [voltmeter::HIGHEST_VOLTAGE, voltmeter::LOWEST_VOLTAGE] {
        assert!(harness.shows(setting.label), "{setting:?}");
        assert!(harness.shows(setting.description), "{setting:?}");
    }
    let slider = harness
        .text_position(voltmeter::LOWEST_VOLTAGE.label)
        .unwrap()
        + vec2(0.0, 22.0);
    harness.drag(slider, slider + vec2(400.0, 0.0));
    let range = |harness: &Harness| {
        let range = harness
            .world
            .get::<&crate::measurement::voltmeter::VoltmeterRange>(voltmeter)
            .unwrap();
        (*range).clone()
    };
    assert_eq!(
        range(&harness).minimum,
        range(&harness).maximum - Millivolts(1.0)
    );

    harness.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(range(&harness), Default::default());
}

#[test]
fn a_neuron_gets_a_label_that_undo_takes_back() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::with(true, world, Some(neuron));
    assert!(harness.shows(Setting::LABEL.description));
    harness.click_button(inspector::LABEL);
    harness.frame(vec![Event::Text("Output".to_string())]);
    harness.frame(vec![]);
    assert_eq!(harness.world.get::<&Label>(neuron).unwrap().text, "Output");

    harness.click(pos2(SCREEN.x / 2.0, SCREEN.y / 2.0));
    harness.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(harness.world.get::<&Label>(neuron).unwrap().text, "");
}

#[test]
fn undo_in_a_label_never_brings_back_the_label_of_another_neuron() {
    let (mut world, first) = one_neuron();
    let second = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::new(0.0, 0.0, 10.0));
    let mut harness = Harness::with(true, world, Some(first));
    harness.click_button(inspector::LABEL);
    harness.frame(vec![Event::Text("Alpha".to_string())]);
    harness.frame(vec![]);
    harness.click(pos2(SCREEN.x / 2.0, SCREEN.y / 2.0));

    harness.editor.selection = Some(second);
    for _ in 0..10 {
        harness.frame(vec![]);
    }
    harness.click_button(inspector::LABEL);
    harness.press(Modifiers::COMMAND, Key::Z);
    harness.frame(vec![]);

    let label = |entity| {
        harness
            .world
            .get::<&Label>(entity)
            .map(|label| label.text.clone())
            .unwrap_or_default()
    };
    assert_eq!(label(second), "");
    assert_eq!(label(first), "Alpha");
}

#[test]
fn undo_in_a_note_never_brings_back_the_text_of_another_note() {
    use crate::note::Annotation;
    let mut world = World::new();
    let first = Element::Note.spawn(&mut world, Vec3::ZERO);
    let second = Element::Note.spawn(&mut world, Vec3::new(0.0, 0.0, 20.0));
    let mut harness = Harness::with(true, world, Some(first));
    let text = |harness: &Harness, entity| {
        harness
            .world
            .get::<&Annotation>(entity)
            .unwrap()
            .text
            .clone()
    };
    let original = text(&harness, second);
    let field = harness.text_position(&text(&harness, first)).unwrap();
    harness.click(field);
    harness.frame(vec![Event::Text(" Alpha".to_string())]);
    harness.frame(vec![]);
    assert!(text(&harness, first).contains("Alpha"));
    harness.click(pos2(SCREEN.x / 2.0, SCREEN.y / 2.0));

    harness.editor.selection = Some(second);
    for _ in 0..10 {
        harness.frame(vec![]);
    }
    let field = harness.text_position(&original).unwrap();
    harness.click(field);
    harness.press(Modifiers::COMMAND, Key::Z);
    harness.frame(vec![]);

    assert_eq!(text(&harness, second), original);
}

#[test]
fn an_alternating_current_source_sets_its_amplitude_and_frequency() {
    let mut world = World::new();
    let source = Stimulus::AlternatingCurrentSource.spawn(&mut world, Vec3::ZERO);
    let harness = Harness::with(true, world, Some(source));
    assert!(harness.shows("Alternating current"));
    for setting in [
        alternating_current::AMPLITUDE,
        alternating_current::FREQUENCY,
    ] {
        assert!(harness.shows(setting.label), "{setting:?}");
        assert!(harness.shows(setting.description), "{setting:?}");
    }
    assert!(!harness.shows(current_source::CURRENT.label));
}

#[test]
fn the_sliders_of_an_alternating_current_source_are_logarithmic() {
    let mut world = World::new();
    let source = Stimulus::AlternatingCurrentSource.spawn(&mut world, Vec3::ZERO);
    let mut harness = Harness::with(true, world, Some(source));
    harness.press_the_middle_of_slider(alternating_current::AMPLITUDE.label, "300 pA");
    harness.press_the_middle_of_slider(alternating_current::FREQUENCY.label, "50 Hz");
    let alternating = harness.world.get::<&AlternatingCurrent>(source).unwrap();
    assert!((alternating.amplitude / Nanoamperes(0.1) - 1.0).abs() < 0.05);
    assert!((alternating.frequency / Hertz(200.0_f64.sqrt()) - 1.0).abs() < 0.05);
}

#[test]
fn a_spike_detector_sets_its_time_range() {
    let mut world = World::new();
    let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
    let detector = Meter::SpikeDetector.spawn_measuring(&mut world, neuron, Vec3::Z * 3.0);
    let mut harness = Harness::with(true, world, Some(detector));
    assert!(harness.shows("Spike detector"));
    assert!(harness.shows(spike_detector::TIME_RANGE.description));
    let slider = harness
        .text_position(spike_detector::TIME_RANGE.label)
        .unwrap()
        + vec2(0.0, 22.0);
    harness.drag(slider, slider + vec2(400.0, 0.0));
    let time_range = |harness: &Harness| {
        harness
            .world
            .get::<&crate::measurement::spike_detector::SpikeDetector>(detector)
            .unwrap()
            .time_range
    };
    assert_eq!(time_range(&harness), Milliseconds(1000.0));
    harness.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(time_range(&harness), Milliseconds(100.0));
}

#[test]
fn a_spike_detector_orders_its_rows_by_height_or_connection() {
    use crate::measurement::frame::RowOrder;
    let mut world = World::new();
    let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
    let detector = Meter::SpikeDetector.spawn_measuring(&mut world, neuron, Vec3::Z * 3.0);
    let mut harness = Harness::with(true, world, Some(detector));
    assert!(harness.shows(spike_detector::ROW_ORDER.description));
    let order = |harness: &Harness| *harness.world.get::<&RowOrder>(detector).unwrap();
    assert_eq!(order(&harness), RowOrder::Height);
    harness.click_text("Connection");
    assert_eq!(order(&harness), RowOrder::Connection);
    harness.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(order(&harness), RowOrder::Height);
}

#[test]
fn a_rate_plot_sets_its_window_smoothing_and_range() {
    let mut world = World::new();
    let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
    let plot = Meter::RatePlot.spawn_measuring(&mut world, neuron, Vec3::Z * 3.0);
    let mut harness = Harness::with(true, world, Some(plot));
    assert!(harness.shows("Firing rate plot"));
    for setting in [
        firing_rate::WINDOW,
        firing_rate::KERNEL_WIDTH,
        firing_rate::HIGHEST_RATE,
        firing_rate::LOWEST_RATE,
    ] {
        assert!(harness.shows(setting.label), "{setting:?}");
        assert!(harness.shows(setting.description), "{setting:?}");
    }
    harness.scroll_inspector_to_the_end();
    let slider = harness
        .text_position(firing_rate::LOWEST_RATE.label)
        .unwrap()
        + vec2(0.0, 22.0);
    harness.drag(slider, slider + vec2(400.0, 0.0));
    let plot = harness
        .world
        .get::<&crate::measurement::firing_rate::RatePlot>(plot)
        .unwrap();
    assert_eq!(plot.minimum, plot.maximum - Hertz(1.0));
}

#[test]
fn a_loudspeaker_picks_its_sound_volume_and_mute() {
    use crate::measurement::loudspeaker::{Loudspeaker, Sound};
    let mut world = World::new();
    let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
    let speaker = Meter::Loudspeaker.spawn_measuring(&mut world, neuron, Vec3::Z * 3.0);
    let mut harness = Harness::with(true, world, Some(speaker));
    for setting in [loudspeaker::SOUND, loudspeaker::VOLUME, loudspeaker::MUTE] {
        assert!(harness.shows(setting.label), "{setting:?}");
        assert!(harness.shows(setting.description), "{setting:?}");
    }
    harness.click_text(Sound::Tone.name());
    harness.click_text("On");
    let state = |harness: &Harness| {
        let speaker = harness.world.get::<&Loudspeaker>(speaker).unwrap();
        (speaker.sound, speaker.muted)
    };
    assert_eq!(state(&harness), (Sound::Tone, true));

    harness.press(Modifiers::COMMAND, Key::Z);
    harness.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(state(&harness), (Sound::Click, false));
}

#[test]
fn a_visual_input_picks_its_picture() {
    use crate::stimuli::visual_input::{Pattern, VisualInput};
    let mut world = World::new();
    let input = Stimulus::VisualInput.spawn(&mut world, Vec3::ZERO);
    let mut harness = Harness::with(true, world, Some(input));
    assert!(harness.shows("Visual input"));
    for setting in [
        visual_input::PICTURE,
        visual_input::PICTURE_ANGLE,
        visual_input::SPEED,
        visual_input::PHASE,
    ] {
        assert!(harness.shows(setting.label), "{setting:?}");
        assert!(harness.shows(setting.description), "{setting:?}");
    }
    assert!(!harness.shows(receptive_field::FIELD.label));
    harness.click_text(Pattern::Dot.name());
    let pattern = |harness: &Harness| harness.world.get::<&VisualInput>(input).unwrap().pattern;
    assert_eq!(pattern(&harness), Pattern::Dot);
    harness.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(pattern(&harness), Pattern::Bar);
}

#[test]
fn the_reverse_button_turns_the_picture_around_and_undo_turns_it_back() {
    use crate::stimuli::visual_input::VisualInput;
    let mut world = World::new();
    let input = Stimulus::VisualInput.spawn(&mut world, Vec3::ZERO);
    let mut harness = Harness::with(false, world, Some(input));
    assert!(harness.shows(visual_input::REVERSE.description));
    let speed = |harness: &Harness| harness.world.get::<&VisualInput>(input).unwrap().speed;
    let forward = speed(&harness);
    harness.click_button(inspector::REVERSE);
    assert_eq!(speed(&harness), -forward);
    assert!(harness.shows(&format!("{forward:.1}")));
    harness.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(speed(&harness), forward);
}

#[test]
fn the_stop_button_stops_the_picture_and_then_offers_to_start_it() {
    use crate::stimuli::visual_input::VisualInput;
    let mut world = World::new();
    let input = Stimulus::VisualInput.spawn(&mut world, Vec3::ZERO);
    let mut harness = Harness::with(false, world, Some(input));
    let stopped = |harness: &Harness| harness.world.get::<&VisualInput>(input).unwrap().stopped;
    assert!(harness.shows(visual_input::STOP.description));
    harness.click_button(inspector::STOP_PICTURE);
    assert!(stopped(&harness));
    assert!(harness.shows(visual_input::START.description));
    harness.press(Modifiers::COMMAND, Key::Z);
    assert!(!stopped(&harness));
}

#[test]
fn undoing_a_reverse_keeps_where_the_moving_picture_has_got_to() {
    use crate::stimuli::visual_input::VisualInput;
    let mut world = World::new();
    let input = Stimulus::VisualInput.spawn(&mut world, Vec3::ZERO);
    let mut harness = Harness::with(false, world, Some(input));
    harness.click_button(inspector::REVERSE);
    harness.world.get::<&mut VisualInput>(input).unwrap().phase = 0.25;
    harness.press(Modifiers::COMMAND, Key::Z);
    let picture = harness.world.get::<&VisualInput>(input).unwrap().clone();
    assert!(picture.speed.0 > 0.0);
    assert_eq!(picture.phase, 0.25);
}

#[test]
fn on_phones_reverse_shows_in_the_peeking_sheet() {
    let mut world = World::new();
    let input = Stimulus::VisualInput.spawn(&mut world, Vec3::ZERO);
    let harness = Harness::phone(false, world, Some(input));
    let reverse = harness
        .context
        .read_response(Id::new(inspector::REVERSE))
        .unwrap();
    assert!(reverse.rect.bottom() <= PHONE.y, "{:?}", reverse.rect);
}

#[test]
fn a_receptive_field_picks_its_field_and_sensitivity() {
    use crate::stimuli::receptive_field::{ReceptiveField, ReceptiveFieldCell};
    let mut world = World::new();
    let cell = Stimulus::ReceptiveField.spawn(&mut world, Vec3::ZERO);
    let mut harness = Harness::with(true, world, Some(cell));
    assert!(harness.shows("Receptive field"));
    for setting in [
        receptive_field::FIELD,
        receptive_field::FIELD_ANGLE,
        receptive_field::FIELD_SIDEWAYS,
        receptive_field::FIELD_UP_DOWN,
        receptive_field::SENSITIVITY,
    ] {
        assert!(harness.shows(setting.label), "{setting:?}");
        assert!(harness.shows(setting.description), "{setting:?}");
    }
    assert!(!harness.shows(visual_input::PICTURE.label));
    harness.click_text("Center");
    let field = |harness: &Harness| {
        harness
            .world
            .get::<&ReceptiveFieldCell>(cell)
            .unwrap()
            .field
    };
    assert_eq!(
        field(&harness),
        ReceptiveField::CenterSurround {
            off_center: false,
            x: 0.0,
            y: 0.0
        }
    );
    assert!(harness.shows(receptive_field::OFF_CENTER.label));
    harness.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(field(&harness), ReceptiveField::default());
}

#[test]
fn two_on_off_rows_in_the_inspector_switch_only_themselves() {
    let context = Context::default();
    let chrome = Chrome::of(Theme::Dark);
    let mut rows = (false, false);
    let frame = |events: Vec<Event>, rows: &mut (bool, bool)| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
            events,
            ..Default::default()
        };
        context.run_ui(input, |ui| {
            let on_off = [(true, "On"), (false, "Off")];
            inspector::choice(
                ui,
                chrome,
                receptive_field::OFF_CENTER,
                &mut rows.0,
                &on_off,
            );
            inspector::choice(ui, chrome, loudspeaker::MUTE, &mut rows.1, &on_off);
        })
    };
    let output = frame(vec![], &mut rows);
    let first_on = output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::Text(shape) if shape.galley.text() == "On" => {
                Some(Rect::from_min_size(shape.pos, shape.galley.size()).center())
            }
            _ => None,
        })
        .min_by(|a, b| a.y.total_cmp(&b.y))
        .unwrap();
    let button = |pressed| Event::PointerButton {
        pos: first_on,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(vec![Event::PointerMoved(first_on), button(true)], &mut rows);
    frame(vec![button(false)], &mut rows);
    assert_eq!(rows, (true, false));
}

#[test]
fn the_inspector_deletes_the_selection() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::with(true, world, Some(neuron));
    harness.scroll_inspector_to_the_end();
    harness.click_button(inspector::DELETE);
    assert!(!harness.world.contains(neuron));
    assert_eq!(harness.editor.selection, None);
    assert!(!harness.shows("Threshold"));
}

#[test]
fn undo_and_redo_what_the_inspector_deleted() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::with(true, world, Some(neuron));
    harness.scroll_inspector_to_the_end();
    harness.click_button(inspector::DELETE);
    assert!(!harness.world.contains(neuron));
    harness.click(corner_button(2));
    assert!(harness.world.contains(neuron));
    harness.click(corner_button(1));
    assert!(!harness.world.contains(neuron));
}

#[test]
fn ctrl_z_undoes_and_ctrl_shift_z_or_ctrl_y_redoes() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::with(true, world, Some(neuron));
    harness.editor.erase_selection(&mut harness.world);
    harness.press(Modifiers::COMMAND, Key::Z);
    assert!(harness.world.contains(neuron));
    harness.press(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert!(!harness.world.contains(neuron));
    harness.press(Modifiers::COMMAND, Key::Z);
    harness.press(Modifiers::COMMAND, Key::Y);
    assert!(!harness.world.contains(neuron));
}

#[test]
fn ctrl_z_undoes_while_viewing_too() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::with(true, world, Some(neuron));
    harness.editor.erase_selection(&mut harness.world);
    harness.editor.tool = Tool::View;
    harness.press(Modifiers::COMMAND, Key::Z);
    assert!(harness.world.contains(neuron));
    assert_eq!(harness.editor.tool, Tool::View);
}

#[test]
fn ctrl_z_is_left_to_the_text_of_a_note() {
    let mut world = World::new();
    let note = Element::Note.spawn(&mut world, Vec3::ZERO);
    let mut harness = Harness::with(true, world, Some(note));
    let neuron = Element::ExcitatoryNeuron.spawn(&mut harness.world, Vec3::X * 10.0);
    harness.editor.selection = Some(neuron);
    harness.editor.erase_selection(&mut harness.world);
    harness.editor.selection = Some(note);
    harness.frame(vec![]);
    harness.click_text("New note");
    harness.press(Modifiers::COMMAND, Key::Z);
    assert!(!harness.world.contains(neuron));
}

#[test]
fn letters_choose_tools_and_step_through_a_group() {
    let mut harness = Harness::new(true);
    harness.press(Modifiers::NONE, Key::N);
    assert_eq!(harness.editor.tool, Tool::Place(Element::ExcitatoryNeuron));
    harness.press(Modifiers::NONE, Key::N);
    assert_eq!(harness.editor.tool, Tool::Place(Element::InhibitoryNeuron));
    harness.press(Modifiers::NONE, Key::C);
    assert_eq!(harness.editor.tool, Tool::StaticConnection);
    harness.press(Modifiers::NONE, Key::N);
    assert_eq!(harness.editor.tool, Tool::Place(Element::InhibitoryNeuron));
    harness.press(Modifiers::SHIFT, Key::E);
    assert_eq!(harness.editor.tool, Tool::Place(Element::InhibitoryNeuron));
    harness.press(Modifiers::NONE, Key::V);
    assert_eq!(harness.editor.tool, Tool::Edit);
    harness.press(Modifiers::NONE, Key::H);
    assert_eq!(harness.editor.tool, Tool::View);
}

#[test]
fn stepping_through_the_neurons_skips_what_compartmental_neurons_leave_out() {
    let mut harness = Harness::new(true);
    harness.editor.set_morphology(Morphology::Compartmental);
    let mut stepped = Vec::new();
    for _ in 0..4 {
        harness.press(Modifiers::NONE, Key::N);
        stepped.push(harness.editor.tool);
    }
    assert_eq!(
        stepped,
        [
            Element::ExcitatoryNeuron,
            Element::InhibitoryNeuron,
            Element::AdaptiveNeuron,
            Element::ExcitatoryNeuron,
        ]
        .map(Tool::Place)
    );
    harness.editor.tool = Tool::Place(Element::DeprecatedBurstNeuron);
    harness.press(Modifiers::NONE, Key::N);
    assert_eq!(harness.editor.tool, Tool::Place(Element::ExcitatoryNeuron));
}

#[test]
fn tool_letters_are_left_to_the_text_of_a_note() {
    let mut world = World::new();
    let note = Element::Note.spawn(&mut world, Vec3::ZERO);
    let mut harness = Harness::with(true, world, Some(note));
    harness.click_text("New note");
    harness.press(Modifiers::NONE, Key::N);
    assert_eq!(harness.editor.tool, Tool::Edit);
}

#[test]
fn dragging_a_slider_is_one_step_to_undo() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::with(true, world, Some(neuron));
    let threshold =
        |harness: &Harness| harness.world.get::<&LeakyNeuron>(neuron).unwrap().threshold;
    let original = threshold(&harness);
    let slider = harness.text_position("Threshold").unwrap() + vec2(0.0, 22.0);
    harness.drag(slider, slider + vec2(120.0, 0.0));
    assert_ne!(threshold(&harness), original);

    harness.click(corner_button(2));
    assert_eq!(threshold(&harness), original);
    assert!(!harness.editor.can_undo());
}

#[test]
fn undo_takes_back_a_change_to_a_neuron_with_an_ending_of_its_own() {
    let (mut world, neuron) = one_neuron();
    let other = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::new(0.0, 0.0, 2.5));
    spawn_ending(&mut world, neuron, other);
    let mut harness = Harness::with(true, world, Some(neuron));
    let threshold =
        |harness: &Harness| harness.world.get::<&LeakyNeuron>(neuron).unwrap().threshold;
    let original = threshold(&harness);
    let slider = harness.text_position("Threshold").unwrap() + vec2(0.0, 22.0);
    harness.drag(slider, slider + vec2(120.0, 0.0));
    assert_ne!(threshold(&harness), original);

    harness.click(corner_button(2));
    assert_eq!(threshold(&harness), original);
}

#[test]
fn a_selected_dendrite_is_named_a_dendrite() {
    let mut world = World::new();
    let dendrite = spawn_compartment(&mut world, Vec3::ZERO, NeuronType::Excitatory);
    world.insert_one(dendrite, Dendrite).unwrap();
    let harness = Harness::with(true, world, Some(dendrite));
    assert!(harness.shows("Dendrite"));
    assert!(!harness.shows("Compartment"));
}

#[test]
fn the_strength_of_an_axon_ending_is_one_step_to_undo() {
    let mut world = World::new();
    let terminal = spawn_compartment(&mut world, Vec3::ZERO, NeuronType::Excitatory);
    let dendrite = spawn_compartment(&mut world, Vec3::X, NeuronType::Excitatory);
    let ending = spawn_ending(&mut world, terminal, dendrite);
    let mut harness = Harness::with(true, world, Some(terminal));
    assert!(harness.shows("Axon terminal"));
    let strength = |harness: &Harness| harness.world.get::<&Connection>(ending).unwrap().strength;
    let slider = harness.text_position("Strength").unwrap() + vec2(0.0, 22.0);
    harness.drag(slider, slider + vec2(120.0, 0.0));
    assert!(strength(&harness) > 1.0);

    harness.click(corner_button(2));
    assert_eq!(strength(&harness), 1.0);
    assert!(!harness.editor.can_undo());
}

#[test]
fn the_inspector_reports_changes_as_edits() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::with(false, world, Some(neuron));
    let threshold = |harness: &Harness| {
        let neuron = harness.world.get::<&LeakyNeuron>(neuron).unwrap();
        neuron.threshold
    };
    let before = threshold(&harness);
    assert!(!harness.editor.take_edited());

    let label = harness.text_position("Threshold").unwrap();
    harness.click(label + vec2(0.0, 22.0));
    assert_ne!(threshold(&harness), before);
    assert!(harness.editor.take_edited());

    harness.scroll_inspector_to_the_end();
    harness.click_button(inspector::DELETE);
    assert!(harness.editor.take_edited());
}

#[test]
fn closing_the_inspector_clears_the_selection() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::with(true, world, Some(neuron));
    harness.click_button(inspector::CLOSE);
    assert!(harness.world.contains(neuron));
    assert_eq!(harness.editor.selection, None);
}

#[test]
fn the_inspector_forgets_a_selection_that_was_erased() {
    let (mut world, neuron) = one_neuron();
    let other = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::X * 10.0);
    world.despawn(neuron).unwrap();
    let harness = Harness::with(true, world, Some(neuron));
    assert!(!harness.shows("Threshold"));
    assert!(harness.world.contains(other));
}

#[test]
fn the_playback_bar_pauses_and_resumes() {
    for edit_enabled in [true, false] {
        let mut harness = Harness::new(edit_enabled);
        harness.click_button(playback::PLAY);
        assert!(!harness.running);
        harness.click_button(playback::PLAY);
        assert!(harness.running);
    }
}

#[test]
fn the_playback_bar_keeps_the_speed_within_bounds() {
    let mut harness = Harness::new(true);
    harness.speed = 4.0;
    harness.click_button(playback::FASTER);
    assert_eq!(harness.speed, 8.0);
    harness.click_button(playback::FASTER);
    assert_eq!(harness.speed, 8.0);
    harness.speed = 1.0;
    harness.click_button(playback::SLOWER);
    assert_eq!(harness.speed, 0.5);
    harness.click_button(playback::SLOWER);
    assert_eq!(harness.speed, 0.5);
}

#[test]
fn the_canvas_area_leaves_out_the_rail_and_the_playback_bar() {
    let screen = Rect::from_min_size(Pos2::ZERO, SCREEN);
    assert_eq!(Layout::of(Hosting::App, screen), Layout::Wide);
    let shown = canvas_area(screen, Layout::Wide, true);
    let hidden = canvas_area(screen, Layout::Wide, false);
    assert_eq!(shown.left(), MARGIN + RAIL_WIDTH);
    assert_eq!(hidden.left(), 0.0);
    assert_eq!(shown.bottom(), SCREEN.y - MARGIN - BAR_HEIGHT);
    assert_eq!(shown.right(), SCREEN.x);
}

fn top_corner(right: bool) -> Pos2 {
    let inset = MARGIN + FAB_SIZE / 2.0;
    pos2(if right { PHONE.x - inset } else { inset }, inset)
}

#[test]
fn phones_get_a_tool_bar_instead_of_the_rail() {
    for edit_enabled in [true, false] {
        let harness = Harness::phone(edit_enabled, World::new(), None);
        assert!(harness.shows("Stimulate") && harness.shows("Add") && harness.shows("Playback"));
        assert!(!harness.shows("Neurons") && !harness.shows("×4"));
    }
}

#[test]
fn a_tool_on_the_tool_bar_starts_editing() {
    let mut harness = Harness::phone(false, World::new(), None);
    harness.click_text("Erase");
    assert_eq!(harness.editor.tool, Tool::Erase);
    assert!(harness.editing());
}

#[test]
fn the_add_sheet_starts_editing_with_what_to_place() {
    let mut harness = Harness::phone(false, World::new(), None);
    harness.click_text("Add");
    harness.click_text("Random spikes");
    assert_eq!(
        harness.editor.tool,
        Tool::Place(Element::Stimulus(Stimulus::PoissonGenerator))
    );
    assert!(harness.editing());
    assert!(!harness.shows("Random spikes"));
}

#[test]
fn the_add_sheet_chooses_the_kind_of_neuron_right_under_the_neurons() {
    let mut harness = Harness::phone(false, World::new(), None);
    harness.click_text("Add");
    let height = |harness: &Harness, text: &str| harness.text_position(text).unwrap().y;
    let choice = height(&harness, "Compartmental neurons");
    assert!(height(&harness, "NEURONS") < choice);
    assert!(choice < height(&harness, "Excitatory neuron"));
    harness.click_text("Compartmental neurons");
    assert_eq!(harness.editor.morphology, Morphology::Compartmental);
    assert!(harness.shows("Excitatory neuron"));
}

#[test]
fn the_add_sheet_closes_when_pulled_down() {
    let mut harness = Harness::phone(false, World::new(), None);
    harness.click_text("Add");
    let tile = harness.text_position("Random spikes").unwrap();
    let sheet = harness
        .context
        .memory(|memory| memory.area_rect(Id::new("add_sheet")))
        .unwrap();
    let handle = sheet.center_top() + vec2(0.0, 10.0);
    harness.drag(handle, handle + vec2(0.0, 40.0));
    assert_eq!(harness.text_position("Random spikes"), Some(tile));
    harness.drag(handle, handle + vec2(0.0, 500.0));
    assert!(!harness.shows("Random spikes"));
}

#[test]
fn the_tool_bar_stays_on_top_of_the_add_sheet() {
    let mut harness = Harness::phone(false, World::new(), None);
    let add = harness.text_position("Add").unwrap();
    harness.click(add);
    assert!(harness.shows("Random spikes"));
    harness.click(add);
    assert!(!harness.shows("Random spikes"));

    harness.click(add);
    harness.click_text("Erase");
    assert_eq!(harness.editor.tool, Tool::Erase);
    assert!(!harness.shows("Random spikes"));
}

#[test]
fn the_end_of_the_add_sheet_scrolls_clear_of_the_tool_bar() {
    let mut harness = Harness::phone(false, World::new(), None);
    harness.click_text("Add");
    harness.scroll_to_the_end_at(pos2(PHONE.x / 2.0, PHONE.y / 2.0));
    let bar = harness
        .context
        .memory(|memory| memory.area_rect(Id::new("tool_bar")))
        .unwrap();
    let last = harness.text_rect("Note").unwrap();
    assert!(last.bottom() < bar.top(), "{last:?} {bar:?}");
    harness.click(last.center());
    assert_eq!(harness.editor.tool, Tool::Place(Element::Note));
}

#[test]
fn done_stops_editing_on_phones() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::phone(true, world, Some(neuron));
    harness.editor.tool = Tool::Erase;
    harness.click(top_corner(true));
    assert!(!harness.editing());
    assert_eq!(harness.editor.selection, None);
    assert_eq!(harness.editor.tool, Tool::View);
}

#[test]
fn undo_and_redo_sit_at_the_top_on_phones() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::phone(true, world, Some(neuron));
    let slot = |from_right: f32| top_corner(true) - vec2(from_right * (FAB_SIZE + FAB_GAP), 0.0);
    harness.editor.erase_selection(&mut harness.world);
    harness.frame(vec![]);
    assert!(!harness.world.contains(neuron));
    harness.click(slot(3.0));
    assert!(harness.world.contains(neuron));
    harness.click(slot(2.0));
    assert!(!harness.world.contains(neuron));
}

#[test]
fn the_more_menu_sits_at_the_top_right_on_phones() {
    let mut harness = Harness::phone(false, World::new(), None);
    harness.click(top_corner(true));
    harness.click_text("Light");
    assert_eq!(harness.theme, Theme::Light);
}

#[test]
fn the_menu_scrolls_to_the_channels_when_the_window_is_short() {
    use crate::components::{Preparation, Setting};
    for (short, open) in [
        (vec2(PHONE.x, 420.0), top_corner(true)),
        (vec2(SCREEN.x, 600.0), pos2(MARGIN + 20.0, MARGIN + 20.0)),
    ] {
        let mut harness = Harness::sized(short, false, World::new(), None);
        harness.click(open);
        let menu = harness
            .context
            .memory(|memory| memory.area_rect(Id::new("menu")));
        assert!(menu.unwrap().bottom() <= short.y - MARGIN);
        harness.scroll_to_the_end_at(menu.unwrap().center());
        let mammal = harness
            .text_rect("Mammal")
            .expect("Mammal is not on screen");
        assert!(mammal.bottom() <= short.y);
        harness.click(mammal.center());
        assert_eq!(Preparation::of(&harness.world), Preparation::Mammal);
    }
}

#[test]
fn undo_takes_back_a_change_of_temperature() {
    use crate::components::{Setting, Temperature};
    let mut harness = Harness::sized(SCREEN, false, World::new(), None);
    harness.click(pos2(MARGIN + 20.0, MARGIN + 20.0));
    harness.scroll_to_the_end_at(
        harness
            .context
            .memory(|memory| memory.area_rect(Id::new("menu")))
            .unwrap()
            .center(),
    );
    let before = Temperature::of(&harness.world).celsius;
    harness.press_the_middle_of_slider(
        crate::settings::Setting::TEMPERATURE.label,
        &format!("{before:.1}"),
    );
    let warmed = Temperature::of(&harness.world).celsius;
    assert_ne!(warmed, before);

    harness.editor.undo(&mut harness.world);

    assert_eq!(Temperature::of(&harness.world).celsius, before);
}

#[test]
fn settings_saved_with_a_simulation_are_reported_but_are_not_edits() {
    let mut harness = Harness::sized(SCREEN, false, World::new(), None);
    harness.click(pos2(MARGIN + 20.0, MARGIN + 20.0));
    harness.click_text("None");

    assert!(harness.editor.take_settings_changed());
    assert!(!harness.editor.take_edited());
}

#[test]
fn a_chosen_direction_is_reported_as_a_setting() {
    use crate::components::Setting as _;
    let mut harness = Harness::sized(SCREEN, false, World::new(), None);
    harness.click(pos2(MARGIN + 20.0, MARGIN + 20.0));
    harness.click_text("Rings");
    harness.editor.take_settings_changed();
    harness.click_text("Outputs");

    assert_eq!(
        ConnectionDirection::of(&harness.world),
        ConnectionDirection::Outputs
    );
    assert!(harness.editor.take_settings_changed());
    assert!(!harness.editor.take_edited());
}

#[test]
fn the_playback_bar_hides_behind_a_button_on_phones() {
    let mut harness = Harness::phone(false, World::new(), None);
    harness.click_text("Playback");
    assert!(harness.shows("×2"));
    harness.frame(vec![]);
    harness.click_button(playback::PLAY);
    assert!(!harness.running);
}

#[test]
fn tapping_stimulate_again_sets_the_current_on_phones() {
    let mut harness = Harness::phone(false, World::new(), None);
    harness.click_text("Stimulate");
    assert!(!harness.shows("300 pA"));
    harness.click_text("Stimulate");
    assert!(harness.shows("300 pA"));
    harness.click_text("Playback");
    assert!(harness.shows("×2") && !harness.shows("300 pA"));
    harness.click_text("Stimulate");
    assert!(harness.shows("300 pA") && !harness.shows("×2"));
}

#[test]
fn selecting_starts_editing_on_phones() {
    let (world, neuron) = one_neuron();
    let harness = Harness::phone(false, world, Some(neuron));
    assert!(harness.editing());
    assert!(harness.shows("Threshold"));
}

#[test]
fn the_examples_button_sits_at_the_top_left_on_phones() {
    let mut harness = Harness::phone(false, World::new(), None);
    harness.click(top_corner(false));
    assert!(matches!(harness.choice, Some(MenuChoice::Examples)));
}

#[test]
fn the_inspector_is_a_sheet_on_phones() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::phone(true, world, Some(neuron));
    let close = harness
        .context
        .read_response(Id::new(inspector::CLOSE))
        .unwrap();
    assert!(close.rect.top() > PHONE.y / 2.0);
    harness.click_button(inspector::CLOSE);
    assert_eq!(harness.editor.selection, None);
}

#[test]
fn the_inspector_sheet_keeps_its_height_for_a_new_selection_only() {
    let (mut world, neuron) = one_neuron();
    let other = Element::InhibitoryNeuron.spawn(&mut world, Vec3::X * 10.0);
    let mut harness = Harness::phone(true, world, Some(neuron));
    let title = |harness: &Harness| {
        ["Adaptive neuron", "Inhibitory neuron"]
            .into_iter()
            .find_map(|name| harness.text_position(name))
            .map(|position| position.y)
    };
    let peeking = title(&harness).unwrap();
    harness.click(pos2(PHONE.x / 2.0, peeking - 30.0));
    for _ in 0..5 {
        harness.frame(vec![]);
    }
    let expanded = title(&harness).unwrap();
    assert!(expanded < peeking - 300.0, "{peeking} {expanded}");

    harness.editor.selection = Some(other);
    for _ in 0..4 {
        harness.frame(vec![]);
        assert_eq!(title(&harness), Some(expanded));
    }

    harness.editor.selection = None;
    harness.frame(vec![]);
    harness.frame(vec![]);
    harness.editor.selection = Some(neuron);
    for _ in 0..4 {
        harness.frame(vec![]);
        assert_eq!(title(&harness), Some(peeking));
    }
}

#[test]
fn the_inspector_sheet_follows_its_handle() {
    let (world, neuron) = one_neuron();
    let mut harness = Harness::phone(true, world, Some(neuron));
    let close_top = |harness: &Harness| {
        harness
            .context
            .read_response(Id::new(inspector::CLOSE))
            .unwrap()
            .rect
            .top()
    };
    let peeking = close_top(&harness);
    let handle = |harness: &Harness| pos2(PHONE.x / 2.0, close_top(harness) - 15.0);
    harness.drag(handle(&harness), handle(&harness) - vec2(0.0, 300.0));
    let expanded = close_top(&harness);
    assert!(expanded < peeking - 300.0, "{peeking} {expanded}");
    harness.drag(handle(&harness), handle(&harness) + vec2(0.0, 300.0));
    assert_eq!(close_top(&harness), peeking);
    harness.drag(handle(&harness), handle(&harness) + vec2(0.0, 150.0));
    assert_eq!(harness.editor.selection, None);
}

#[test]
fn the_canvas_area_on_phones_leaves_out_the_bars() {
    let screen = Rect::from_min_size(Pos2::ZERO, PHONE);
    assert_eq!(Layout::of(Hosting::App, screen), Layout::Compact);
    for rail_shown in [true, false] {
        let area = canvas_area(screen, Layout::Compact, rail_shown);
        assert_eq!(area.left(), 0.0);
        assert_eq!(area.top(), MARGIN + FAB_SIZE);
        assert_eq!(area.bottom(), PHONE.y - TOOL_BAR_MARGIN - TOOL_BAR_HEIGHT);
    }
}

#[test]
fn a_visual_input_stops_at_zero_speed_and_takes_a_phase_set_by_hand() {
    use crate::stimuli::visual_input::VisualInput;
    let mut world = World::new();
    let input = Stimulus::VisualInput.spawn(&mut world, Vec3::ZERO);
    let mut harness = Harness::with(true, world, Some(input));
    let speed = harness.text_position(visual_input::SPEED.label).unwrap() + vec2(0.0, 22.0);
    harness.drag(speed, speed - vec2(400.0, 0.0));
    let phase = harness.text_position(visual_input::PHASE.label).unwrap() + vec2(0.0, 22.0);
    harness.drag(phase, phase + vec2(400.0, 0.0));
    let input = harness.world.get::<&VisualInput>(input).unwrap();
    assert_eq!(input.speed, Hertz(0.0));
    assert_eq!(input.phase, 1.0);
}

#[test]
fn no_text_in_the_inspector_is_covered_by_other_text_or_controls() {
    let spawners: [fn(&mut World) -> Entity; 18] = [
        |world| Element::ExcitatoryNeuron.spawn(world, Vec3::ZERO),
        |world| Element::InhibitoryNeuron.spawn(world, Vec3::ZERO),
        |world| Element::AdaptiveNeuron.spawn(world, Vec3::ZERO),
        |world| Element::BurstNeuron.spawn(world, Vec3::ZERO),
        |world| Element::ThalamicNeuron.spawn(world, Vec3::ZERO),
        |world| Element::DeprecatedBurstNeuron.spawn(world, Vec3::ZERO),
        |world| Stimulus::CurrentSource.spawn(world, Vec3::ZERO),
        |world| Stimulus::AlternatingCurrentSource.spawn(world, Vec3::ZERO),
        |world| Stimulus::TouchSensor.spawn(world, Vec3::ZERO),
        |world| Stimulus::RegularSpikeGenerator.spawn(world, Vec3::ZERO),
        |world| Stimulus::PoissonGenerator.spawn(world, Vec3::ZERO),
        |world| Stimulus::VisualInput.spawn(world, Vec3::ZERO),
        |world| Stimulus::ReceptiveField.spawn(world, Vec3::ZERO),
        |world| Element::Note.spawn(world, Vec3::ZERO),
        |world| Meter::Voltmeter.spawn(world, Vec3::ZERO),
        |world| Meter::SpikeDetector.spawn(world, Vec3::ZERO),
        |world| Meter::RatePlot.spawn(world, Vec3::ZERO),
        |world| Meter::Loudspeaker.spawn(world, Vec3::ZERO),
    ];
    for spawn in spawners {
        for screen in [SCREEN, PHONE] {
            let mut world = World::new();
            let entity = spawn(&mut world);
            let mut harness = Harness::sized(screen, true, world, Some(entity));
            for scrolled in [false, true] {
                if scrolled {
                    harness.scroll_inspector_to_the_end();
                }
                let shapes = harness.inspector_shapes();
                assert!(shapes.iter().any(|(text, _)| text.is_some()));
                for (index, (text, rect)) in shapes.iter().enumerate() {
                    let Some(text) = text else {
                        continue;
                    };
                    for (above, above_rect) in &shapes[index + 1..] {
                        let overlap = rect.intersect(*above_rect);
                        if !overlap.is_positive() || overlap.area() < 4.0 {
                            continue;
                        }
                        match above {
                            Some(above) => panic!("{text:?} runs into {above:?} at {screen:?}"),
                            None => assert!(
                                above_rect.contains_rect(*rect),
                                "{text:?} is partly covered at {screen:?}"
                            ),
                        }
                    }
                }
            }
        }
    }
}

const ADD_CALLOUT: &str = "Press Add for neurons and more";
const NEURON_CALLOUT: &str = "Pick a neuron to start";
const HEADING: &str = "Nothing here yet";

#[test]
fn an_empty_scene_points_at_add_on_phones_until_something_is_chosen() {
    let mut harness = Harness::phone(false, World::new(), None);
    let add = harness.text_rect("Add").unwrap();
    let callout = harness.text_rect(ADD_CALLOUT).unwrap();
    assert!(callout.bottom() < add.top(), "{callout:?} {add:?}");
    assert!(harness.shows(HEADING));

    harness.click(add.center());
    assert!(!harness.shows(ADD_CALLOUT));
    assert!(!harness.shows(HEADING));
    harness.click(add.center());
    assert!(harness.shows(ADD_CALLOUT));

    harness.editor.tool = Tool::Place(Element::ExcitatoryNeuron);
    harness.frame(vec![]);
    assert!(!harness.shows(ADD_CALLOUT));
    assert!(!harness.shows(HEADING));
}

#[test]
fn an_empty_scene_points_beside_the_add_tools_on_desktop() {
    let mut harness = Harness::new(false);
    let callout = harness.text_rect(NEURON_CALLOUT).unwrap();
    let neurons = harness.text_rect("Neurons").unwrap();
    assert!(callout.left() > neurons.right());
    assert!((neurons.top() - 40.0..neurons.bottom()).contains(&callout.center().y));
    assert!(harness.shows(HEADING));

    harness.click(neurons.center());
    assert!(!harness.shows(NEURON_CALLOUT));
    assert!(harness.shows(HEADING));
}

#[test]
fn a_scene_with_anything_in_it_shows_no_invitation() {
    for phone in [false, true] {
        let mut harness = match phone {
            false => Harness::new(false),
            true => Harness::phone(false, World::new(), None),
        };
        assert!(harness.shows(HEADING));
        harness.world = one_neuron().0;
        harness.frame(vec![]);
        assert!(!harness.shows(ADD_CALLOUT) && !harness.shows(NEURON_CALLOUT));
        assert!(!harness.shows(HEADING));
    }
}

fn suggestions_shown(harness: &Harness) -> Vec<&'static str> {
    empty_scene::SUGGESTIONS
        .into_iter()
        .filter(|suggestion| harness.shows(suggestion))
        .collect()
}

#[test]
fn an_empty_scene_keeps_its_suggestion_while_it_stays_empty() {
    let mut harness = Harness::new(false);
    let shown = suggestions_shown(&harness);
    assert_eq!(shown.len(), 1);

    harness.editor.tool = Tool::Place(Element::ExcitatoryNeuron);
    harness.frame(vec![]);
    assert!(suggestions_shown(&harness).is_empty());
    harness.editor.tool = Tool::View;
    harness.frame(vec![]);
    assert_eq!(suggestions_shown(&harness), shown);
}

#[test]
fn a_scene_that_empties_again_suggests_something_new() {
    let mut empty_scene = EmptyScene::default();
    let full = one_neuron().0;
    let suggested: std::collections::HashSet<_> = (0..50)
        .filter_map(|_| {
            empty_scene.invitation(&full, Tool::View);
            empty_scene.invitation(&World::new(), Tool::View)
        })
        .collect();
    assert!(suggested.len() > 1);
}

fn only(ids: &[&str]) -> Vec<Id> {
    let mut ids: Vec<Id> = ids.iter().map(Id::new).collect();
    ids.sort_by_key(|id| id.value());
    ids
}

#[test]
fn an_embed_shows_only_edit_and_full_screen_until_edit_is_pressed() {
    for screen in [SCREEN, PHONE, EMBED] {
        let mut harness = Harness::embedded(screen, World::new(), None);
        assert_eq!(
            harness.shown_areas(),
            only(&["edit_button", "full_screen_button"])
        );
        harness.click_area("edit_button");
        assert!(harness.editing());
        let shown = harness.shown_areas();
        assert!(shown.contains(&Id::new("full_screen_button")));
        assert!(shown.len() > 2);
        assert!(!shown.contains(&Id::new("back_button")));
        assert!(!shown.contains(&Id::new("corner_buttons")));
    }
}

#[test]
fn full_screen_keeps_its_corner_while_an_embed_unfolds() {
    for screen in [SCREEN, PHONE, EMBED] {
        let mut harness = Harness::embedded(screen, World::new(), None);
        let area = |harness: &Harness| {
            harness
                .context
                .memory(|memory| memory.area_rect(Id::new("full_screen_button")))
                .unwrap()
        };
        let folded = area(&harness);
        harness.click_area("edit_button");
        assert_eq!(area(&harness), folded);
    }
}

#[test]
fn done_folds_an_embed_on_phones() {
    let mut harness = Harness::embedded(PHONE, World::new(), None);
    harness.click_area("edit_button");
    harness.click_area("done_button");
    assert!(!harness.editing());
    assert_eq!(
        harness.shown_areas(),
        only(&["edit_button", "full_screen_button"])
    );
}

#[test]
fn view_on_the_rail_folds_an_embed() {
    let mut harness = Harness::embedded(SCREEN, World::new(), None);
    harness.click_area("edit_button");
    harness.click_text("View");
    assert!(!harness.editing());
    assert!(!harness.shows("Erase"));
}

#[test]
fn a_selection_unfolds_an_embed() {
    let (world, neuron) = one_neuron();
    let harness = Harness::embedded(SCREEN, world, Some(neuron));
    assert!(harness.editing());
    assert!(harness.shows("Erase"));
}

#[test]
fn a_wide_embed_takes_the_rail_and_the_inspector_panel_however_short() {
    let (world, neuron) = one_neuron();
    let harness = Harness::embedded(EMBED, world, Some(neuron));
    let shown = harness.shown_areas();
    assert!(shown.contains(&Id::new("rail")));
    assert!(shown.contains(&Id::new("inspector")));
    assert!(!shown.contains(&Id::new("tool_bar")));
    assert!(!shown.contains(&Id::new("inspector_sheet")));
}

#[test]
fn a_narrow_embed_keeps_the_tool_bar() {
    let mut harness = Harness::embedded(vec2(346.0, 400.0), World::new(), None);
    harness.unfold();
    let shown = harness.shown_areas();
    assert!(shown.contains(&Id::new("tool_bar")));
    assert!(!shown.contains(&Id::new("rail")));
}

#[test]
fn the_rail_of_an_embed_keeps_its_elements_behind_add_to_fit() {
    let mut harness = Harness::embedded(EMBED, World::new(), None);
    harness.unfold();
    assert!(!harness.shows("Neurons") && !harness.shows("ADD"));
    let add = harness.text_rect("Add").unwrap();
    assert!(add.bottom() < EMBED.y - MARGIN);
    let rail = harness
        .context
        .memory(|memory| memory.area_rect(Id::new("rail")))
        .unwrap();
    assert!(rail.bottom() <= EMBED.y - MARGIN + 1.0);
}

#[test]
fn add_in_an_embed_lists_every_element_beside_the_rail() {
    let mut harness = Harness::embedded(EMBED, World::new(), None);
    harness.unfold();
    harness.click_text("Add");
    assert!(harness.shows("Point neurons") && harness.shows("Excitatory neuron"));
    let list = harness
        .context
        .memory(|memory| memory.area_rect(Id::new("add_list")))
        .unwrap();
    assert!(list.bottom() <= EMBED.y - MARGIN + 1.0);
    harness.scroll_to_the_end_at(list.center());
    let note = Tool::Place(Element::Note);
    harness.click_text(note.name());
    assert_eq!(harness.editor.tool, note);
    assert!(!harness.shown_areas().contains(&Id::new("add_list")));
}

#[test]
fn add_in_an_embed_closes_its_list_when_pressed_again_or_elsewhere() {
    let mut harness = Harness::embedded(EMBED, World::new(), None);
    harness.unfold();
    harness.click_text("Add");
    assert!(harness.shows("Point neurons"));
    harness.click_text("Add");
    assert!(!harness.shows("Point neurons"));
    harness.click_text("Add");
    harness.click(pos2(EMBED.x - 100.0, EMBED.y / 2.0));
    assert!(!harness.shows("Point neurons"));
    assert!(harness.editing());
}

#[test]
fn the_playback_bar_of_a_wide_embed_stays_clear_of_the_rail_and_the_corner_buttons() {
    for width in [640.0, EMBED.x, 1280.0] {
        let mut harness = Harness::embedded(vec2(width, EMBED.y), World::new(), None);
        harness.unfold();
        let area = |id: &str| {
            harness
                .context
                .memory(|memory| memory.area_rect(Id::new(id)))
                .unwrap_or_else(|| panic!("{id} is not on screen"))
        };
        let playback = area("playback");
        assert!(playback.left() > area("rail").right(), "{width}");
        assert!(playback.right() < area("history_buttons").left(), "{width}");
    }
}

#[test]
fn the_menu_of_an_embed_leaves_out_open_and_examples() {
    let mut harness = Harness::embedded(SCREEN, World::new(), None);
    harness.click_area("edit_button");
    harness.click_text("Menu");
    assert!(harness.shows("Open in Neuronify"));
    assert!(harness.shows("Save…"));
    assert!(harness.shows("About Neuronify"));
    assert!(!harness.shows("New simulation"));
    assert!(!harness.shows("Open…"));
    assert!(!harness.shows("Examples"));
}

#[test]
fn the_app_leaves_open_in_neuronify_out_of_its_menu() {
    let mut harness = Harness::new(true);
    harness.click_text("Menu");
    assert!(harness.shows("Open…"));
    assert!(!harness.shows("Open in Neuronify"));
}

#[test]
fn an_embed_offers_its_scene_only_while_its_menu_is_open() {
    let mut harness = Harness::embedded(SCREEN, World::new(), None);
    harness.click_area("edit_button");
    assert!(!harness.gui.offers_scene());
    harness.click_text("Menu");
    assert!(harness.gui.offers_scene());
    harness.click_text("Menu");
    assert!(!harness.gui.offers_scene());
}

#[test]
fn a_folded_embed_frames_its_scene_in_the_whole_canvas() {
    let harness = Harness::embedded(SCREEN, World::new(), None);
    let screen = Rect::from_min_size(Pos2::ZERO, SCREEN);
    assert_eq!(harness.gui.canvas_area(screen, &harness.editor), screen);
}
