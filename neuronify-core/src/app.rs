use std::cell::RefCell;
use std::collections::HashMap;

use crate::audio::{schedule, Speakers};
use crate::camera;
use crate::challenges::{self, Challenge, Dice, Progress, Rules, Session, Task, LADDER};
use crate::components::{
    ChallengePart, Locked, Milliseconds, NeuronType, Plasticity, Position, Seconds,
};
use crate::constants::{
    DEFAULT_SPEED, PHYSICS_STEPS_PER_SECOND, SIMULATION_STEPS_PER_SECOND, SPEEDS,
};
use crate::editor::{Editor, Pan, Targets};
use crate::feedback::{self, Feedback, Pointer};
use crate::fire_hint::FireHint;
use crate::frame_clock::{FrameClock, StepClock};
use crate::gui::{self, FileError, Gui, MenuChoice, Saving};
use crate::inertia::Inertia;
use crate::landing::about::{AboutChoice, AboutScreen};
use crate::landing::{ChallengeRef, LandingChoice, LandingScreen, Libraries, Page};
use crate::library::{Autosave, Library, Shelf, UNTITLED};
use crate::measurement::loudspeaker::{take_heard, Loudspeaker};
use crate::measurement::Meter;
use crate::note::Link;
use crate::rendering::{canvas_bounds, EditorMarks, SceneRenderer, Theme};
use crate::serialization::{Meta, SavedWorld};
use glam::Vec3;
use visula::winit::dpi::PhysicalPosition;
use visula::winit::event::{ElementState, Event, MouseButton, TouchPhase, WindowEvent};
use visula::{CustomEvent, RenderData, ShadowRenderData};

use crate::input::{self, Mouse, TouchGesture, Touches};
use crate::simulation;
use crate::stimuli::poisson_generator::PoissonGenerator;
use crate::stimuli::regular_spike_generator::RegularSpikeGenerator;
use crate::tools::{ConnectionHint, Tool};
use hecs::Entity;

#[cfg(target_arch = "wasm32")]
const SAVED_NAME: &str = "circuit.neuronify";
const HITBOX_TILE: f32 = 32.0;
const FIRE_HINT_LIFT: f32 = 18.0;
const TRIAL_BUDGET: Seconds = Seconds(0.012);
const CREATURE_SPEED: f64 = 8.0;
const ROUTE_SPEED: f64 = 4.0;
const ASKED_AFTER_FRAMES: u32 = 5;
const NEW_CHALLENGE: &str = "New challenge";

pub struct Neuronify {
    tapped_background: bool,
    pub landing: Option<LandingScreen>,
    about: Option<AboutScreen>,
    version: &'static str,
    editor: Editor,
    gui: Gui,
    theme: Theme,
    world: hecs::World,
    engine: simulation::Engine,
    time: Milliseconds,
    running: bool,
    speed: f64,
    mouse: Mouse,
    hover: Option<PhysicalPosition<f64>>,
    touch_input: bool,
    touches: Touches,
    inertia: Inertia,
    caught: bool,
    fire_hint: FireHint,
    renderer: SceneRenderer,
    frame_clock: FrameClock,
    simulation_clock: StepClock,
    physics_clock: StepClock,
    file_error: Option<FileError>,
    origin: Option<Origin>,
    frame_scene_requested: bool,
    saving: Saving,
    speakers: Speakers,
    library: Library,
    autosave: Autosave,
    hitboxes: bool,
    touch_reach: f64,
    feedback: Feedback,
    solutions: Library,
    own_challenges: Library,
    shelf: Shelf,
    challenge: Option<Session>,
    authoring: bool,
    landing_page: Page,
    progress: Progress,
    asked_challenge: Option<(usize, u32)>,
}

#[cfg(target_arch = "wasm32")]
fn debug_view() -> Option<String> {
    crate::web::debug_view()
}

#[cfg(not(target_arch = "wasm32"))]
fn debug_view() -> Option<String> {
    std::env::var("NEURONIFY_DEBUG").ok()
}

#[cfg(target_arch = "wasm32")]
fn sharing() -> bool {
    crate::web::sharing()
}

#[cfg(not(target_arch = "wasm32"))]
fn sharing() -> bool {
    false
}

#[cfg(target_arch = "wasm32")]
fn challenge_asked_for() -> Option<usize> {
    level_index(&crate::web::challenge_parameter()?)
}

#[cfg(not(target_arch = "wasm32"))]
fn challenge_asked_for() -> Option<usize> {
    level_index(&std::env::var("NEURONIFY_CHALLENGE").ok()?)
}

#[cfg(target_arch = "wasm32")]
fn page_asked_for() -> Option<usize> {
    level_index(&crate::web::search_parameter("page")?)
}

#[cfg(not(target_arch = "wasm32"))]
fn page_asked_for() -> Option<usize> {
    level_index(&std::env::var("NEURONIFY_PAGE").ok()?)
}

fn level_index(level: &str) -> Option<usize> {
    let level: usize = level.trim().parse().ok()?;
    (1..=LADDER.len()).contains(&level).then(|| level - 1)
}

#[cfg(not(target_arch = "wasm32"))]
fn file_stem(path: &std::path::Path) -> String {
    path.file_stem().map_or(UNTITLED.to_owned(), |stem| {
        stem.to_string_lossy().into_owned()
    })
}

#[cfg(not(target_arch = "wasm32"))]
type Origin = std::path::PathBuf;
#[cfg(target_arch = "wasm32")]
type Origin = String;

fn suggested_file_name(name: &str) -> String {
    let stem: String = name
        .chars()
        .map(|character| match character {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            character if character.is_control() => '-',
            character => character,
        })
        .collect();
    format!("{stem}.neuronify")
}

fn challenge_file(world: &hecs::World, speed: f64, meta: &Meta) -> Result<Vec<u8>, String> {
    let bytes = crate::serialization::save(world, Milliseconds::ZERO, speed, meta)?;
    let mut locked = crate::serialization::load(&bytes)?.world;
    challenges::lock_all(&mut locked);
    crate::serialization::save(&locked, Milliseconds::ZERO, speed, meta)
}

fn details(bytes: &[u8], file_name: &str) -> (String, String) {
    match crate::serialization::meta(bytes) {
        Some(meta) if !meta.name.trim().is_empty() => (meta.name, meta.description),
        Some(meta) => (file_name.to_owned(), meta.description),
        None => (file_name.to_owned(), String::new()),
    }
}

struct ReadFile {
    name: String,
    description: String,
    saved: SavedWorld,
}

#[cfg(not(target_arch = "wasm32"))]
fn read_file(path: &std::path::Path) -> Result<ReadFile, String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let saved = crate::serialization::load_from_bytes(&bytes)?;
    let (name, description) = details(&bytes, &file_stem(path));
    Ok(ReadFile {
        name,
        description,
        saved,
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn file_from_command_line() -> Option<Result<(Origin, ReadFile), String>> {
    let path = std::path::PathBuf::from(std::env::args_os().nth(1)?);
    Some(read_file(&path).map(|file| (path, file)))
}

#[cfg(target_arch = "wasm32")]
fn file_from_command_line() -> Option<Result<(Origin, ReadFile), String>> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn saving() -> Saving {
    Saving::Save
}

#[cfg(target_arch = "wasm32")]
fn saving() -> Saving {
    match (crate::web::can_share(SAVED_NAME), crate::web::is_ios()) {
        (false, _) => Saving::Save,
        (true, false) => Saving::SaveOrShare,
        (true, true) => Saving::Share,
    }
}

fn is_press_scroll_or_touch(event: &Event<CustomEvent>) -> bool {
    matches!(
        event,
        Event::WindowEvent {
            event: WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::Touch(_),
            ..
        }
    )
}

fn is_press(event: &Event<CustomEvent>) -> bool {
    matches!(
        event,
        Event::WindowEvent {
            event: WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            } | WindowEvent::KeyboardInput {
                event: visula::winit::event::KeyEvent {
                    state: ElementState::Pressed,
                    ..
                },
                ..
            } | WindowEvent::Touch(visula::winit::event::Touch {
                phase: TouchPhase::Started,
                ..
            }),
            ..
        }
    )
}

impl Neuronify {
    pub fn new(application: &mut visula::Application, version: &'static str) -> Neuronify {
        #[cfg(not(target_arch = "wasm32"))]
        crate::window::name(&application.window);
        camera::set_up(application);

        let theme = match application.window.theme() {
            Some(visula::winit::window::Theme::Light) => Theme::Light,
            _ => Theme::Dark,
        };
        let renderer = SceneRenderer::new(application, theme)
            .expect("the shaders and font built into Neuronify should compile");

        let opened = file_from_command_line();
        let mut neuronify = Neuronify {
            tapped_background: false,
            landing: (!matches!(opened, Some(Ok(_)))).then(|| LandingScreen::new(false)),
            about: None,
            version,
            editor: Editor::default(),
            gui: Gui::default(),
            theme,
            frame_scene_requested: false,
            world: hecs::World::new(),
            engine: simulation::Engine::default(),
            time: Milliseconds::ZERO,
            running: true,
            speed: DEFAULT_SPEED,
            mouse: Mouse::default(),
            hover: None,
            touch_input: false,
            touches: Touches::default(),
            inertia: Inertia::default(),
            caught: false,
            fire_hint: FireHint::default(),
            renderer,
            frame_clock: FrameClock::default(),
            simulation_clock: StepClock::default(),
            physics_clock: StepClock::default(),
            file_error: None,
            origin: None,
            saving: saving(),
            speakers: Speakers::default(),
            library: Library::open(Shelf::Simulations),
            solutions: Library::open(Shelf::Solutions),
            own_challenges: Library::open(Shelf::Challenges),
            shelf: Shelf::Simulations,
            autosave: Autosave::copy_of(UNTITLED, ""),
            hitboxes: debug_view().as_deref() == Some("hitboxes"),
            touch_reach: input::TOUCH_REACH,
            feedback: Feedback::default(),
            challenge: None,
            authoring: false,
            landing_page: Page::default(),
            progress: Progress::load(),
            asked_challenge: None,
        };
        neuronify.asked_challenge = challenge_asked_for().map(|index| (index, ASKED_AFTER_FRAMES));
        if let Some(index) = page_asked_for() {
            neuronify.landing_page = Page::of_challenge(ChallengeRef::BuiltIn(index));
            neuronify.landing = neuronify
                .landing
                .take()
                .map(|landing| landing.at(neuronify.landing_page.clone()));
        }
        match opened {
            Some(Ok((origin, file))) => neuronify.open_saved(origin, file),
            Some(Err(error)) => {
                log::error!("{error}");
                neuronify.file_error = Some(FileError::load(error));
            }
            None => {}
        }
        neuronify
    }

    fn press_pointer(&mut self, application: &mut visula::Application, pressed: bool) {
        if self.mouse.press(pressed, input::now()) && !self.caught {
            self.tap(application);
        }
        self.handle_tool(application);
        if !pressed {
            let scale_factor = application.window.scale_factor();
            self.inertia.release(input::now(), scale_factor);
            self.caught = false;
        }
    }

    fn answer_tap(&mut self, application: &visula::Application) -> bool {
        let Some(position) = self.mouse.position else {
            return false;
        };
        let position = camera::ground_position(application, position);
        let Some((tapped, _)) = Targets::new(&self.world).at(position) else {
            return false;
        };
        self.fire_hint
            .tap(&self.world, tapped, self.editor.tool, input::now())
    }

    fn catch_glide(&mut self, application: &visula::Application) {
        self.caught = self.inertia.press(application.window.scale_factor());
    }

    fn editing(&self) -> bool {
        self.editor.tool.edits()
    }

    fn tap(&mut self, application: &visula::Application) {
        let answered = self.answer_tap(application);
        if self.editing() {
            self.editor.snap_back(&mut self.world);
            if self.editor.tap_while_editing() {
                self.tapped_background = true;
            } else if !answered {
                self.editor.offer_connection(&self.world, input::now());
            }
        } else if let Some(position) = self.mouse.position {
            let position = camera::ground_position(application, position);
            if self.editor.touch().is_none()
                && self.editor.reverse_picture_at(&mut self.world, position)
            {
                feedback::tick();
            } else if self.editor.touch().is_none() && self.editor.empty_at(&self.world, position) {
                self.tapped_background = true;
            } else {
                self.editor.tap(&self.world, position);
                self.follow_link();
            }
        }
    }

    fn follow_link(&mut self) {
        let Some(file) = self.editor.selection.and_then(|selected| {
            let link = self.world.get::<&Link>(selected).ok()?;
            Some(link.example.clone())
        }) else {
            return;
        };
        self.editor.selection = None;
        let Some(example) = crate::examples::find(&file) else {
            if !self.open_beside_origin(&file) {
                self.show_landing();
            }
            return;
        };
        match example.spawn() {
            Ok(world) => {
                let autosave = Autosave::copy_of(example.name, example.description);
                self.open_world(world, Milliseconds::ZERO, DEFAULT_SPEED, autosave)
            }
            Err(error) => self.file_error = Some(FileError::load(error)),
        }
    }

    fn move_pointer(
        &mut self,
        application: &mut visula::Application,
        position: PhysicalPosition<f64>,
    ) {
        self.mouse
            .move_to(position, application.window.scale_factor());
        self.handle_tool(application);
    }

    fn sync_pointer_with_gui(&mut self, context: &egui::Context) {
        let held = context.input(|input| input.pointer.any_down() || input.any_touches());
        if !held {
            self.touches.forget_fingers();
            self.mouse.cancel();
            self.editor.release(&self.world);
        }
    }

    fn eraser(&self, application: &visula::Application) -> Option<Vec3> {
        if self.editor.tool != Tool::Erase {
            return None;
        }
        let finger = self
            .mouse
            .position
            .filter(|_| self.touch_input && self.mouse.left_down);
        let hover = self
            .hover
            .filter(|&hover| !gui::takes_press(application, hover));
        let pointer = finger.or(hover)?;
        Some(camera::ground_position(application, pointer))
    }

    fn paint_hitboxes(&self, application: &visula::Application, context: &egui::Context) {
        let targets = Targets::new(&self.world);
        let to_ground = camera::ground_under(application, context);
        let tiles = RefCell::new(HashMap::new());
        gui::paint_hitboxes(context, |point| {
            let tile = (point.to_vec2() / HITBOX_TILE).floor();
            let mut tiles = tiles.borrow_mut();
            let nearby = tiles
                .entry([tile.x, tile.y].map(|index| index as i32))
                .or_insert_with(|| {
                    let corner = |x: f32, y: f32| {
                        to_ground(((tile + egui::vec2(x, y)) * HITBOX_TILE).to_pos2())
                    };
                    let center = corner(0.5, 0.5);
                    let radius = [
                        corner(0.0, 0.0),
                        corner(1.0, 0.0),
                        corner(0.0, 1.0),
                        corner(1.0, 1.0),
                    ]
                    .into_iter()
                    .map(|point| point.distance(center))
                    .fold(0.0, f32::max);
                    targets.around(center, radius)
                });
            self.editor
                .hold_target(nearby, to_ground(point))
                .map(|(entity, _)| entity)
        });
    }

    fn paint_fire_hint(&self, application: &visula::Application, context: &egui::Context) {
        let Some((tapped, shown)) = self.fire_hint.answer(&self.world, input::now()) else {
            return;
        };
        let Ok(position) = self.world.get::<&Position>(tapped).map(|at| at.position) else {
            return;
        };
        let center = camera::screen_position(application, position);
        let pixels_per_point = context.pixels_per_point();
        let tip = egui::pos2(
            center.x as f32 / pixels_per_point,
            center.y as f32 / pixels_per_point - FIRE_HINT_LIFT,
        );
        gui::fire_hint(context, self.theme, tip, shown);
    }

    fn connection_hint(&mut self) -> Option<ConnectionHint> {
        let hint = self.editor.connection_hint(&self.world, input::now());
        hint.filter(|_| self.editing())
    }

    fn pointer_feedback(&mut self) -> (&mut Feedback, Pointer<'_>) {
        let pointer = Pointer {
            editor: &self.editor,
            world: &self.world,
            mouse: &self.mouse,
            hover: self.hover,
            touch_input: self.touch_input,
        };
        (&mut self.feedback, pointer)
    }

    fn handle_tool(&mut self, application: &mut visula::Application) {
        self.use_tool(application);
        let (feedback, pointer) = self.pointer_feedback();
        feedback.follow_ending(&pointer);
    }

    fn use_tool(&mut self, application: &mut visula::Application) {
        if !self.mouse.left_down {
            if let Some(target) = self.editor.lift(&mut self.world) {
                self.feedback.attached(target, input::now());
            }
            return;
        }
        if self.mouse.moved_while_pressed() {
            self.editor.move_held();
        }
        let Some(screen_position) = self.mouse.position else {
            return;
        };
        let position = camera::ground_position(application, screen_position);
        let requested_pan = if self.caught {
            self.editor.pan(position)
        } else if self.editing() {
            self.editor.edit(&mut self.world, position)
        } else {
            self.editor.view(&mut self.world, position)
        };
        if let Some(Pan(offset)) = requested_pan {
            camera::pan(application, offset);
        }
        if self.editor.pressed_background() {
            self.inertia.track(input::now(), screen_position);
        }
    }

    fn shelf_library(&self) -> &Library {
        match self.shelf {
            Shelf::Simulations => &self.library,
            Shelf::Solutions => &self.solutions,
            Shelf::Challenges => &self.own_challenges,
        }
    }

    fn saved(&mut self) -> Result<Vec<u8>, String> {
        let meta = self.autosave.meta(self.shelf_library(), self.version);
        self.saved_as(&meta)
    }

    fn shelf_bytes(&mut self) -> Result<Vec<u8>, String> {
        if self.shelf != Shelf::Challenges {
            return self.saved();
        }
        let meta = self.autosave.meta(self.shelf_library(), self.version);
        challenge_file(&self.world, self.speed, &meta)
    }

    fn saved_as(&mut self, meta: &Meta) -> Result<Vec<u8>, String> {
        self.engine.store(&mut self.world);
        crate::serialization::save(&self.world, self.time, self.speed, meta)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save(&mut self) {
        let meta = self.autosave.meta(self.shelf_library(), self.version);
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Neuronify", &["neuronify"])
            .set_file_name(suggested_file_name(&meta.name))
            .save_file()
        else {
            return;
        };
        let meta = Meta {
            name: file_stem(&path),
            ..meta
        };
        let written = self.saved_as(&meta).and_then(|bytes| {
            std::fs::write(&path, bytes)
                .map_err(|error| format!("Could not write {}: {error}", path.display()))
        });
        if let Err(error) = written {
            log::error!("{error}");
            self.file_error = Some(FileError::save(error));
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn save(&mut self) {
        match self.saved() {
            Ok(bytes) => {
                if let Err(error) = crate::web::download(&bytes, SAVED_NAME) {
                    log::error!("Could not save: {error:?}");
                }
            }
            Err(error) => self.file_error = Some(FileError::save(error)),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn share(&mut self) {
        self.save();
    }

    #[cfg(target_arch = "wasm32")]
    fn share(&mut self) {
        match self.saved() {
            Ok(bytes) => {
                if let Err(error) = crate::web::share(&bytes, SAVED_NAME) {
                    log::error!("Could not share: {error:?}");
                }
            }
            Err(error) => self.file_error = Some(FileError::save(error)),
        }
    }

    fn note_edits(&mut self) {
        let edited = self.editor.take_edited();
        let settings_changed =
            self.editor.take_settings_changed() && self.autosave.is_in(self.shelf_library());
        if edited {
            if let Some(session) = &mut self.challenge {
                session.edited(input::now());
            }
        }
        if self
            .challenge
            .as_ref()
            .is_some_and(|session| session.shared)
        {
            return;
        }
        if edited || settings_changed {
            self.autosave.edited(input::now());
            #[cfg(target_arch = "wasm32")]
            self.back_up_edits();
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn back_up_edits(&mut self) {
        match self.shelf_bytes() {
            Ok(bytes) => self.autosave.back_up(self.shelf_library(), bytes),
            Err(error) => log::error!("{error}"),
        }
    }

    fn save_edits(&mut self) {
        self.note_edits();
        if !self.autosave.has_unsaved_edits() {
            return;
        }
        let bytes = match self.shelf_bytes() {
            Ok(bytes) => bytes,
            Err(error) => {
                log::error!("{error}");
                return;
            }
        };
        match self.shelf {
            Shelf::Simulations => self.autosave.save(&mut self.library, bytes),
            Shelf::Solutions => self.autosave.save(&mut self.solutions, bytes),
            Shelf::Challenges => {
                self.autosave.save(&mut self.own_challenges, bytes);
                if let Some(rules) = challenges::rules_of(&self.world) {
                    let id = self.autosave.id().to_owned();
                    let named = self.own_challenges.get(&id).map(|saved| saved.name.clone());
                    if named.is_some_and(|name| name != rules.name.trim()) {
                        self.own_challenges.edit_details(&id, &rules.name, "");
                    }
                }
            }
        }
    }

    fn show_landing(&mut self) {
        self.save_edits();
        self.landing = Some(LandingScreen::new(true).at(self.landing_page.clone()));
    }

    fn challenge_speed(world: &hecs::World) -> f64 {
        let route = world
            .query::<&crate::arena::Route>()
            .iter()
            .next()
            .is_some();
        match (route, crate::gui::has_arena(world)) {
            (true, _) => ROUTE_SPEED,
            (false, true) => CREATURE_SPEED,
            (false, false) => DEFAULT_SPEED,
        }
    }

    fn enter_challenge(
        &mut self,
        challenge: Challenge,
        circuit: hecs::World,
        shared: bool,
        autosave: Autosave,
    ) {
        let world =
            challenges::prepare(&challenge, &circuit, &mut Dice::fresh()).unwrap_or_else(|error| {
                log::error!("Could not prepare the challenge: {error}");
                circuit
            });
        let speed = Self::challenge_speed(&world);
        self.open_world(world, Milliseconds::ZERO, speed, autosave);
        self.shelf = Shelf::Solutions;
        self.editor.palette = Some(challenge.tools());
        self.editor.compartments = false;
        self.challenge = Some(Session::new(challenge, shared));
    }

    fn show_solution(&mut self) {
        let Some(challenge) = self
            .challenge
            .as_ref()
            .map(|session| session.challenge.clone())
        else {
            return;
        };
        let Some(answer) = challenges::reference(&challenge) else {
            return;
        };
        let name = challenge.name().to_owned();
        self.enter_challenge(challenge, answer, true, Autosave::copy_of(&name, ""));
    }

    fn own_challenge(&self, id: &str) -> Option<(Challenge, hecs::World)> {
        let saved = self.own_challenges.get(id)?;
        let mut world = crate::serialization::load(&saved.bytes).ok()?.world;
        let mut rules = challenges::rules_of(&world)?;
        rules.name = saved.name.clone();
        challenges::set_rules(&mut world, rules);
        Some((challenges::of(&world)?, world))
    }

    fn own_challenge_with(&self, challenge: u32) -> Option<String> {
        self.own_challenges
            .simulations()
            .iter()
            .find(|saved| {
                crate::serialization::load(&saved.bytes)
                    .ok()
                    .and_then(|loaded| challenges::of(&loaded.world))
                    .is_some_and(|found| found.id == challenge)
            })
            .map(|saved| saved.id.clone())
    }

    fn new_solution(&mut self, reference: ChallengeRef) {
        let found = match &reference {
            ChallengeRef::BuiltIn(index) => LADDER
                .get(*index)
                .and_then(|challenge| Some((challenge.clone(), challenge.world()?))),
            ChallengeRef::Own(id) => self.own_challenge(id),
        };
        let Some((challenge, given)) = found else {
            return;
        };
        self.landing_page = Page::of_challenge(reference);
        let name = challenge.name().to_owned();
        self.enter_challenge(challenge, given, false, Autosave::copy_of(&name, ""));
    }

    fn open_solution(&mut self, id: &str) {
        let Some(saved) = self.solutions.get(id) else {
            return;
        };
        let mut world = match crate::serialization::load(&saved.bytes) {
            Ok(loaded) => loaded.world,
            Err(error) => {
                self.file_error = Some(FileError::load(error));
                return;
            }
        };
        let Some(mut challenge) = challenges::of(&world) else {
            return;
        };
        if challenge.is_custom() {
            let current = self
                .own_challenge_with(challenge.id)
                .and_then(|own| self.own_challenge(&own));
            if let Some((own, _)) = current {
                challenges::set_rules(&mut world, own.rules);
                challenge = challenges::of(&world).unwrap_or(challenge);
            }
        }
        let autosave = Autosave::saved(&self.solutions, id.to_owned());
        self.enter_challenge(challenge, world, false, autosave);
    }

    fn author(&mut self, mut world: hecs::World, id: String) {
        challenges::unlock_all(&mut world);
        let speed = Self::challenge_speed(&world);
        let autosave = Autosave::saved(&self.own_challenges, id.clone());
        self.open_world(world, Milliseconds::ZERO, speed, autosave);
        self.shelf = Shelf::Challenges;
        self.authoring = true;
        self.landing_page = Page::of_challenge(ChallengeRef::Own(id));
    }

    fn create_own_challenge(&mut self, world: hecs::World, name: &str) -> Option<String> {
        let meta = Meta {
            name: name.to_owned(),
            description: String::new(),
            app: self.version.to_owned(),
        };
        match challenge_file(&world, DEFAULT_SPEED, &meta) {
            Ok(bytes) => Some(self.own_challenges.create(name, "", bytes)),
            Err(error) => {
                self.file_error = Some(FileError::save(error));
                None
            }
        }
    }

    fn new_custom_id(&self) -> u32 {
        let taken: Vec<u32> = self
            .own_challenges
            .simulations()
            .iter()
            .filter_map(|saved| crate::serialization::load(&saved.bytes).ok())
            .filter_map(|loaded| challenges::of(&loaded.world))
            .map(|challenge| challenge.id)
            .collect();
        challenges::new_custom_id(|id| taken.contains(&id))
    }

    fn new_own_challenge(&mut self) {
        let rules = Rules::new(NEW_CHALLENGE, Task::Relay);
        let world = challenges::new_custom(self.new_custom_id(), rules);
        if let Some(id) = self.create_own_challenge(world, NEW_CHALLENGE) {
            self.edit_own_challenge(&id);
        }
    }

    fn copy_challenge(&mut self, index: usize) {
        let Some(challenge) = LADDER.get(index) else {
            return;
        };
        let Some(mut world) = challenge.world() else {
            return;
        };
        crate::components::Setting::set_in(
            crate::components::ChallengeKey {
                id: self.new_custom_id(),
                version: 0,
            },
            &mut world,
        );
        challenges::set_rules(&mut world, challenge.rules.clone());
        if let Some(id) = self.create_own_challenge(world, challenge.name()) {
            self.edit_own_challenge(&id);
        }
    }

    fn edit_own_challenge(&mut self, id: &str) {
        if let Some((_, world)) = self.own_challenge(id) {
            self.author(world, id.to_owned());
        }
    }

    fn choose_in_authoring(&mut self, choice: gui::AuthorChoice) {
        use gui::AuthorChoice;
        match choice {
            AuthorChoice::Rules(rules) => {
                challenges::set_rules(&mut self.world, rules);
                self.autosave.edited(input::now());
            }
            AuthorChoice::Assign(role) => {
                if let Some(entity) = self.editor.selection {
                    challenges::assign(&mut self.world, entity, &role);
                    self.autosave.edited(input::now());
                }
            }
            AuthorChoice::AddMissingParts => {
                if let Some(rules) = challenges::rules_of(&self.world) {
                    challenges::add_missing_parts(&mut self.world, rules.task);
                    challenges::unlock_all(&mut self.world);
                    self.speed = Self::challenge_speed(&self.world);
                    self.autosave.edited(input::now());
                }
            }
            AuthorChoice::Try => {
                self.autosave.edited(input::now());
                self.save_edits();
                let id = self.autosave.id().to_owned();
                self.new_solution(ChallengeRef::Own(id));
            }
            AuthorChoice::Share => self.share_own_challenge(),
        }
    }

    fn share_own_challenge(&mut self) {
        let meta = self.autosave.meta(self.shelf_library(), self.version);
        let bytes = challenge_file(&self.world, self.speed, &meta);
        self.share_bytes(meta.name, bytes);
    }

    fn replays(&self) -> bool {
        self.challenge
            .as_ref()
            .is_some_and(|session| session.replay.is_some())
    }

    fn solution_to_record(&self) -> Option<String> {
        let session = self.challenge.as_ref()?;
        let kept = self.autosave.is_in(&self.solutions) || self.autosave.has_unsaved_edits();
        (!session.shared && kept).then(|| self.autosave.id().to_owned())
    }

    fn reveal(&mut self) {
        let solution = self.solution_to_record();
        if let Some(session) = &mut self.challenge {
            session.reveal(&mut self.progress, solution.as_deref());
        }
    }

    fn play_replay(&mut self, steps: u32) {
        let Some(session) = &mut self.challenge else {
            return;
        };
        let Some(replay) = &mut session.replay else {
            return;
        };
        replay.advance(&session.challenge, steps);
        if replay.is_done() {
            self.reveal();
        }
    }

    fn choose_in_replay(&mut self, choice: gui::ReplayChoice) {
        use gui::ReplayChoice;
        match choice {
            ReplayChoice::Skip => self.reveal(),
            ReplayChoice::Speed => {
                let next = SPEEDS
                    .iter()
                    .copied()
                    .find(|&speed| speed > self.speed)
                    .unwrap_or(SPEEDS[0]);
                self.speed = next;
                self.editor.mark_settings_changed();
            }
            ReplayChoice::NextMiss | ReplayChoice::Seek(_) => {
                let Some(session) = &mut self.challenge else {
                    return;
                };
                let Some(replay) = &mut session.replay else {
                    return;
                };
                let target = match choice {
                    ReplayChoice::Seek(time) => Some(time),
                    _ => replay.next_miss(),
                };
                if let Some(time) = target {
                    if let Err(error) = replay.seek(&session.challenge, &self.world, time) {
                        log::error!("Could not move the replay: {error}");
                    }
                }
            }
        }
    }

    fn choose_in_challenge(&mut self, choice: gui::ChallengeChoice) {
        use gui::ChallengeChoice;
        match choice {
            ChallengeChoice::Run => {
                if let Some(session) = &mut self.challenge {
                    session.run(&self.world);
                }
            }
            ChallengeChoice::Stop => {
                if let Some(session) = &mut self.challenge {
                    session.stop();
                }
            }
            ChallengeChoice::Replay(choice) => self.choose_in_replay(choice),
            ChallengeChoice::Next => {
                let next = self
                    .challenge
                    .as_ref()
                    .and_then(|session| self.progress.next_after(&session.challenge));
                if let Some(next) = next {
                    self.new_solution(ChallengeRef::BuiltIn(next));
                }
            }
            ChallengeChoice::Solution => self.show_solution(),
        }
    }

    fn challenge_bytes(&mut self) -> Option<(String, Result<Vec<u8>, String>)> {
        let session = self.challenge.as_ref()?;
        let challenge = session.challenge.clone();
        let best = session
            .verdict
            .as_ref()
            .filter(|verdict| verdict.passed && !session.is_stale())
            .map(|verdict| format!("Scores {}", challenge.score().format(verdict.score)))
            .unwrap_or_default();
        let meta = Meta {
            name: self.autosave.meta(self.shelf_library(), self.version).name,
            description: best,
            app: self.version.to_owned(),
        };
        let bytes = self.saved_as(&meta);
        Some((meta.name, bytes))
    }

    fn share_challenge(&mut self) {
        if let Some((name, bytes)) = self.challenge_bytes() {
            self.share_bytes(name, bytes);
        }
    }

    fn open_challenge_file(&mut self, challenge: Challenge, world: hecs::World) {
        let played = world
            .query::<&crate::components::Deletable>()
            .iter()
            .next()
            .is_some();
        let name = challenge.name().to_owned();
        if !challenge.is_custom() || played {
            if challenge.is_custom() && self.own_challenge_with(challenge.id).is_none() {
                if let Ok(given) = challenges::given(&world) {
                    self.create_own_challenge(given, &name);
                }
            }
            self.enter_challenge(challenge, world, true, Autosave::copy_of(&name, ""));
            return;
        }
        let own = match self.own_challenge_with(challenge.id) {
            Some(own) => Some(own),
            None => self.create_own_challenge(world, &name),
        };
        if let Some(own) = own {
            self.new_solution(ChallengeRef::Own(own));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn share_bytes(&mut self, name: String, bytes: Result<Vec<u8>, String>) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Neuronify", &["neuronify"])
            .set_file_name(suggested_file_name(&name))
            .save_file()
        else {
            return;
        };
        let written = bytes.and_then(|bytes| {
            std::fs::write(&path, bytes)
                .map_err(|error| format!("Could not write {}: {error}", path.display()))
        });
        if let Err(error) = written {
            log::error!("{error}");
            self.file_error = Some(FileError::save(error));
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn share_bytes(&mut self, name: String, bytes: Result<Vec<u8>, String>) {
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(error) => {
                self.file_error = Some(FileError::save(error));
                return;
            }
        };
        let name = suggested_file_name(&name);
        let sent = match crate::web::can_share(&name) {
            true => crate::web::share(&bytes, &name),
            false => crate::web::download(&bytes, &name),
        };
        if let Err(error) = sent {
            log::error!("Could not share: {error:?}");
        }
    }

    fn open_world(
        &mut self,
        world: hecs::World,
        time: Milliseconds,
        speed: f64,
        autosave: Autosave,
    ) {
        self.save_edits();
        self.challenge = None;
        self.authoring = false;
        self.shelf = Shelf::Simulations;
        self.editor.palette = None;
        self.autosave = autosave;
        self.file_error = None;
        self.origin = None;
        self.world = world;
        self.engine = simulation::Engine::starting_at(time);
        self.time = time;
        self.speed = speed;
        self.simulation_clock = StepClock::default();
        self.physics_clock = StepClock::default();
        self.running = true;
        self.editor.tool = Tool::View;
        self.editor.forget_world();
        self.gui.forget_world();
        self.fire_hint.forget_world();
        self.feedback = Feedback::default();
        self.landing = None;
        self.frame_scene_requested = true;
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open(&mut self) {
        let Some(path) = rfd::FileDialog::new().pick_file() else {
            return;
        };
        let opened = std::fs::read(&path)
            .map_err(|error| format!("Could not read {}: {error}", path.display()))
            .and_then(|bytes| self.open_file(&file_stem(&path), &bytes, true));
        match opened {
            Ok(()) => self.origin = Some(path),
            Err(error) => {
                log::error!("{error}");
                self.file_error = Some(FileError::load(error));
            }
        }
    }

    fn open_saved(&mut self, origin: Origin, file: ReadFile) {
        self.open_world(
            file.saved.world,
            file.saved.time,
            file.saved.speed,
            Autosave::copy_of(&file.name, &file.description),
        );
        self.origin = Some(origin);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open_beside_origin(&mut self, file: &str) -> bool {
        let Some(path) = crate::legacy::sibling_file(file)
            .zip(self.origin.as_ref().and_then(|origin| origin.parent()))
            .map(|(name, folder)| folder.join(name))
            .filter(|path| path.is_file())
        else {
            return false;
        };
        match read_file(&path) {
            Ok(file) => self.open_saved(path, file),
            Err(error) => self.file_error = Some(FileError::load(error)),
        }
        true
    }

    #[cfg(target_arch = "wasm32")]
    fn open_beside_origin(&mut self, file: &str) -> bool {
        match (crate::legacy::sibling_file(file), &self.origin) {
            (Some(name), Some(origin)) => crate::web::fetch_beside(origin, name),
            _ => false,
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn open(&mut self) {
        if let Err(error) = crate::web::pick_file() {
            log::error!("Could not open: {error:?}");
        }
    }

    fn open_file(&mut self, file_name: &str, bytes: &[u8], import: bool) -> Result<(), String> {
        let saved = crate::serialization::load_from_bytes(bytes)?;
        if let Some(challenge) = challenges::of(&saved.world) {
            self.open_challenge_file(challenge, saved.world);
            return Ok(());
        }
        let (name, description) = details(bytes, file_name);
        let autosave = if import {
            let meta = Meta {
                name,
                description,
                app: self.version.to_owned(),
            };
            let bytes = crate::serialization::save(&saved.world, saved.time, saved.speed, &meta)?;
            let id = self.library.create(&meta.name, &meta.description, bytes);
            Autosave::saved(&self.library, id)
        } else {
            Autosave::copy_of(&name, &description)
        };
        self.open_world(saved.world, saved.time, saved.speed, autosave);
        Ok(())
    }
}

impl visula::Simulation for Neuronify {
    fn clear_color(&self) -> wgpu::Color {
        wgpu::Color {
            r: crate::rendering::srgb_component(30) as f64,
            g: crate::rendering::srgb_component(30) as f64,
            b: crate::rendering::srgb_component(46) as f64,
            a: 1.0,
        }
    }
    fn update(&mut self, application: &mut visula::Application) {
        let elapsed = self.frame_clock.tick();
        let simulation_steps = self
            .simulation_clock
            .steps(elapsed, self.speed * SIMULATION_STEPS_PER_SECOND);
        let physics_steps = self.physics_clock.steps(elapsed, PHYSICS_STEPS_PER_SECOND);

        #[cfg(target_arch = "wasm32")]
        if let Some(loaded) = crate::web::take_loaded_file() {
            let opened = loaded.and_then(|file| {
                self.open_file(&file.name, &file.bytes, file.picked)?;
                self.origin = file.url;
                Ok(())
            });
            if let Err(error) = opened {
                log::error!("{error}");
                self.file_error = Some(FileError::load(error));
            }
        }
        #[cfg(target_arch = "wasm32")]
        if crate::web::take_missing_link() {
            self.show_landing();
        }
        #[cfg(target_arch = "wasm32")]
        crate::web::hide_loading_screen_when_ready();
        let reach = self.touch_reach * application.window.scale_factor();
        self.editor.touch_reach = camera::ground_length(application, reach);
        for library in [
            &mut self.library,
            &mut self.solutions,
            &mut self.own_challenges,
        ] {
            library.poll();
            if let Some(problem) = library.take_problem() {
                log::error!("{problem}");
                self.file_error = Some(FileError::save(problem));
            }
        }
        match self.asked_challenge {
            Some((index, 0)) => {
                self.asked_challenge = None;
                self.new_solution(ChallengeRef::BuiltIn(index));
            }
            Some((index, frames)) => self.asked_challenge = Some((index, frames - 1)),
            None => {}
        }
        self.note_edits();
        if self.autosave.is_due(input::now()) {
            self.save_edits();
        }
        if let Some(session) = &mut self.challenge {
            session.advance(TRIAL_BUDGET, input::now, &self.world);
        }

        if self.tapped_background && !self.touches.may_double_tap(input::now()) {
            self.tapped_background = false;
            self.editor.selection = None;
            if self.editing() {
                self.editor.tool = Tool::View;
            }
        }
        self.editor.sync_selection(&mut self.world);
        if let TouchGesture::Press(position) = self.touches.poll(input::now()) {
            self.move_pointer(application, position);
            self.press_pointer(application, true);
        }
        let holds = !self.caught && (!self.editing() || matches!(self.editor.tool, Tool::Place(_)));
        let now = input::now();
        let mut grabbed = false;
        if holds {
            if let Some(position) = self.mouse.take_hold(now) {
                let position = camera::ground_position(application, position);
                let select = !self.editing();
                grabbed = self.editor.hold(&self.world, position, select);
            }
        }
        let (feedback, pointer) = self.pointer_feedback();
        feedback.follow_hold(&pointer, application, holds, grabbed, now);
        if let Some(target) = self.editor.dwell(&mut self.world, now) {
            self.feedback.attached(target, now);
        }
        let (feedback, pointer) = self.pointer_feedback();
        feedback.follow_dwell(&pointer, now);
        let presses = self.editor.take_presses();
        let shown = self.landing.is_none() && self.about.is_none() && !sharing();
        if self.replays() {
            if self.running && shown {
                self.play_replay(simulation_steps);
            }
        } else {
            for position in presses {
                simulation::fire_nearby(&mut self.world, &mut self.engine, position);
            }
        }
        let quiet = match &self.challenge {
            Some(_) if !self.authoring => challenge_inputs(&self.world),
            _ => Vec::new(),
        };
        self.engine.quiet(quiet);
        if self.running && shown && !self.replays() {
            let start = self.time;
            simulation::step_simulation(
                &mut self.world,
                &mut self.engine,
                &mut self.time,
                simulation_steps,
                self.editor.touch(),
            );
            let plays = schedule(take_heard(&mut self.world), start, self.time, elapsed);
            self.speakers.play(&plays);
        }
        if shown {
            simulation::step_physics(&mut self.world, physics_steps, self.editor.drawn());
        }

        if let Some(landing) = &mut self.landing {
            landing.update(elapsed, physics_steps);
        }
        if !shown {
            self.inertia.stop();
        }
        if let Some((from, to)) = self.inertia.step(input::now()) {
            camera::slide(application, from, to);
        }
        if self.frame_scene_requested {
            self.frame_scene_requested = false;
            self.inertia.stop();
            let pixels_per_point = application
                .egui_renderer
                .state
                .egui_ctx()
                .pixels_per_point();
            let screen = egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(
                    application.config.width as f32,
                    application.config.height as f32,
                ) / pixels_per_point,
            );
            let panels = gui::Panels::of(
                &self.world,
                self.gui.rail_shown(),
                self.challenge.is_some(),
                self.authoring,
            );
            let free = gui::canvas_area(screen, panels);
            let free = egui::Rect::from_min_max(
                (free.min.to_vec2() * pixels_per_point).to_pos2(),
                (free.max.to_vec2() * pixels_per_point).to_pos2(),
            );
            camera::frame(application, canvas_bounds(&self.world), free);
        }

        self.fire_hint.update(&self.world, input::now());
        self.feedback
            .land_placed(self.editor.take_placed_neuron(), self.theme);
        let (feedback, pointer) = self.pointer_feedback();
        feedback.dangle_ghost(&pointer, application, elapsed);
        feedback.prepare_loupe(&pointer, application);
        let candidate = feedback
            .candidate(&pointer)
            .filter(|&candidate| Some(candidate) != pointer.editor.selection);
        let cable = self.editor.cable_being_drawn(&self.world);
        let wire = self.editor.connection_being_drawn(&self.world);
        let hint = self.connection_hint();
        let (dangling, drawn_connection) = match (cable, wire, hint) {
            (Some((from, start, end)), _, _) => (Some((from, vec![start, end])), Vec::new()),
            (None, Some((start, end)), _) => (None, vec![start, end]),
            (None, None, Some(hint)) if Meter::of(&self.world, hint.from).is_none() => {
                (Some((hint.from, hint.string)), Vec::new())
            }
            (None, None, hint) => (None, hint.map(|hint| hint.string).unwrap_or_default()),
        };
        let (shown_world, shown_time) =
            match self.challenge.as_ref().and_then(|s| s.replay.as_ref()) {
                Some(replay) => (replay.world(), replay.time()),
                None => (&self.world, self.time),
            };
        self.renderer.update(
            application,
            shown_world,
            shown_time,
            self.theme,
            EditorMarks {
                drawn_connection: &drawn_connection,
                waiting: self
                    .editor
                    .axon_waiting(&self.world)
                    .map(|(_, start, end)| (start, end)),
                dangling: dangling
                    .as_ref()
                    .map(|(from, points)| (*from, points.as_slice())),
                axon: self.editor.axon_being_grown(&self.world),
                ending: self.editor.new_ending(&self.world),
                bead: self.editor.bead(&self.world),
                dendrite: self.editor.dendrite_being_grown(),
                ghost: self.feedback.ghost(),
                landing_ghosts: self.feedback.landing_ghosts(),
                selection: self.editor.selection,
                candidate,
                eraser: self.eraser(application),
                pulled: self.editor.pulled_tip(),
            },
        );
    }

    fn render(&mut self, data: &mut RenderData) {
        self.renderer.render(data);
    }

    fn render_shadow(&mut self, data: &mut ShadowRenderData) {
        self.renderer.render_shadow(data);
    }

    fn gui(&mut self, application: &visula::Application, context: &egui::Context) {
        #[cfg(target_arch = "wasm32")]
        crate::web::settle_keyboard(context);
        context.set_theme(match self.theme {
            Theme::Dark => egui::Theme::Dark,
            Theme::Light => egui::Theme::Light,
        });
        self.sync_pointer_with_gui(context);
        gui::file_error(context, &mut self.file_error);
        if let Some(about) = &mut self.about {
            if let Some(AboutChoice::Back) = about.show(context, self.theme) {
                self.about = None;
            }
            return;
        }
        if let Some(landing) = &mut self.landing {
            let libraries = Libraries {
                simulations: &mut self.library,
                solutions: &mut self.solutions,
                challenges: &mut self.own_challenges,
            };
            let chosen = landing.show(context, self.theme, libraries, &self.progress);
            if chosen.is_some() {
                self.landing_page = landing.page();
            }
            match chosen {
                Some(LandingChoice::Example {
                    name,
                    description,
                    world,
                }) => self.open_world(
                    *world,
                    Milliseconds::ZERO,
                    DEFAULT_SPEED,
                    Autosave::copy_of(name, description),
                ),
                Some(LandingChoice::Saved {
                    id,
                    world,
                    time,
                    speed,
                }) => {
                    let autosave = Autosave::saved(&self.library, id);
                    self.open_world(*world, time, speed, autosave)
                }
                Some(LandingChoice::NewSimulation) => {
                    let autosave = Autosave::copy_of(UNTITLED, "");
                    self.open_world(
                        hecs::World::new(),
                        Milliseconds::ZERO,
                        DEFAULT_SPEED,
                        autosave,
                    )
                }
                Some(LandingChoice::BackToSimulation) => self.landing = None,
                Some(LandingChoice::NewSolution(challenge)) => self.new_solution(challenge),
                Some(LandingChoice::Solution(id)) => self.open_solution(&id),
                Some(LandingChoice::NewChallenge) => self.new_own_challenge(),
                Some(LandingChoice::EditChallenge(ChallengeRef::BuiltIn(index))) => {
                    self.copy_challenge(index)
                }
                Some(LandingChoice::EditChallenge(ChallengeRef::Own(id))) => {
                    self.edit_own_challenge(&id)
                }
                Some(LandingChoice::About) => self.about = Some(AboutScreen::new(self.version)),
                None => {}
            }
            return;
        }
        let (feedback, pointer) = self.pointer_feedback();
        let drawing = feedback.shows_loupe(&pointer);
        let speed = self.speed;
        let stimulate_pulse = self.fire_hint.pulse(self.editor.tool, input::now());
        let replayed = self
            .challenge
            .as_ref()
            .and_then(|session| session.replay.as_ref())
            .map(|replay| replay.world());
        let live = live_readout(replayed.unwrap_or(&self.world));
        let challenge = challenge_view(
            self.challenge.as_ref(),
            &self.progress,
            self.autosave.id(),
            live,
            self.speed,
        );
        let controls = gui::Controls {
            editor: &mut self.editor,
            world: &mut self.world,
            theme: &mut self.theme,
            time: self.time,
            running: &mut self.running,
            speed: &mut self.speed,
            fps: self.frame_clock.fps(),
            saving: self.saving,
            stimulate_pulse,
            challenge,
            authoring: self.authoring,
            replayed,
        };
        let chosen = match drawing {
            true => None,
            false => self.gui.show(context, controls),
        };
        if self.speed != speed {
            self.editor.mark_settings_changed();
        }
        match chosen {
            Some(MenuChoice::Examples) => self.show_landing(),
            Some(MenuChoice::About) => self.about = Some(AboutScreen::new(self.version)),
            Some(MenuChoice::Save) => self.save(),
            Some(MenuChoice::Share) if self.challenge.is_some() => self.share_challenge(),
            Some(MenuChoice::Share) => self.share(),
            Some(MenuChoice::Open) => self.open(),
            Some(MenuChoice::Challenge(choice)) => self.choose_in_challenge(choice),
            Some(MenuChoice::Author(choice)) => self.choose_in_authoring(choice),
            None => {}
        }
        if let Some(hint) = self.connection_hint() {
            let tip = camera::screen_position(application, hint.label);
            let pixels_per_point = context.pixels_per_point();
            let tip = egui::pos2(
                tip.x as f32 / pixels_per_point,
                tip.y as f32 / pixels_per_point,
            );
            let neuron = self.world.satisfies::<&NeuronType>(hint.from);
            gui::connection_hint(context, self.theme, tip, hint.shown, neuron);
        }
        self.paint_fire_hint(application, context);
        if self.hitboxes {
            gui::reach_slider(context, &mut self.touch_reach);
            self.paint_hitboxes(application, context);
        }
        let theme = self.theme;
        let (feedback, pointer) = self.pointer_feedback();
        feedback.paint(&pointer, application, context, theme);
    }

    fn handle_event(&mut self, application: &mut visula::Application, event: &Event<CustomEvent>) {
        if is_press(event) {
            let needed = self
                .world
                .query::<(Entity, &Loudspeaker)>()
                .iter()
                .next()
                .is_some();
            self.speakers.unlock(needed);
        }
        if matches!(
            event,
            Event::WindowEvent {
                event: WindowEvent::Occluded(true) | WindowEvent::CloseRequested,
                ..
            }
        ) {
            self.save_edits();
        }
        if (self.landing.is_some() || self.about.is_some()) && is_press_scroll_or_touch(event) {
            return;
        }
        if let Event::WindowEvent { window_id, .. } = event {
            if &application.window.id() != window_id {
                return;
            }
        }
        match event {
            Event::WindowEvent {
                event:
                    WindowEvent::MouseInput {
                        state,
                        button: MouseButton::Left,
                        ..
                    },
                ..
            } => {
                self.touch_input = false;
                let pressed = *state == ElementState::Pressed;
                if pressed {
                    self.catch_glide(application);
                }
                self.press_pointer(application, pressed);
            }
            Event::WindowEvent {
                event: WindowEvent::CursorMoved { position, .. },
                ..
            } => {
                self.hover = Some(*position);
                self.touch_input = false;
                self.move_pointer(application, *position);
            }
            Event::WindowEvent {
                event: WindowEvent::CursorLeft { .. },
                ..
            } => self.hover = None,
            Event::WindowEvent {
                event: WindowEvent::Touch(touch),
                ..
            } => {
                self.hover = None;
                self.touch_input = true;
                if touch.phase == TouchPhase::Started {
                    if gui::takes_press(application, touch.location) {
                        self.touches.forget_tap();
                        return;
                    }
                    let position = camera::ground_position(application, touch.location);
                    if !self.editor.empty_at(&self.world, position) {
                        self.touches.forget_tap();
                    }
                    self.catch_glide(application);
                }
                let wait = !self.caught
                    && !matches!(self.editor.tool, Tool::View | Tool::Edit | Tool::Stimulate);
                let scale_factor = application.window.scale_factor();
                let gesture = self.touches.update(touch, input::now(), wait, scale_factor);
                if self.caught {
                    self.touches.forget_tap();
                }
                match gesture {
                    TouchGesture::Press(position) => {
                        self.move_pointer(application, position);
                        self.press_pointer(application, true);
                    }
                    TouchGesture::Drag(position) => self.move_pointer(application, position),
                    TouchGesture::Stroke { start, current } => {
                        self.move_pointer(application, start);
                        self.press_pointer(application, true);
                        self.move_pointer(application, current);
                    }
                    TouchGesture::Release => self.press_pointer(application, false),
                    TouchGesture::Tap(position) => {
                        self.move_pointer(application, position);
                        self.press_pointer(application, true);
                        self.press_pointer(application, false);
                    }
                    TouchGesture::Cancel => {
                        self.mouse.cancel();
                        self.editor.release(&self.world);
                    }
                    TouchGesture::Pinch { previous, current } => {
                        camera::pinch(application, previous, current);
                        self.inertia.track(input::now(), input::midpoint(current));
                    }
                    TouchGesture::PinchEnded => {
                        let scale_factor = application.window.scale_factor();
                        self.inertia.release(input::now(), scale_factor);
                    }
                    TouchGesture::Zoom {
                        anchor,
                        previous,
                        current,
                    } => {
                        self.tapped_background = false;
                        camera::drag_zoom(application, anchor, previous, current);
                    }
                    TouchGesture::None => {}
                }
            }
            Event::WindowEvent {
                event: WindowEvent::MouseWheel { delta, .. },
                ..
            } => camera::scroll(application, delta),
            _ => {}
        }
    }
}

fn live_readout(world: &hecs::World) -> Option<String> {
    let learning = world
        .query::<&Plasticity>()
        .with::<&ChallengePart>()
        .iter()
        .next()
        .map(Plasticity::relative);
    if let Some(weight) = learning {
        return Some(format!("synapse at {:.0} %", 100.0 * weight));
    }
    world
        .query::<&crate::arena::Meals>()
        .iter()
        .next()
        .map(|meals| format!("eaten {}", meals.eaten))
}

fn challenge_inputs(world: &hecs::World) -> Vec<Entity> {
    world
        .query::<(
            Entity,
            Option<&PoissonGenerator>,
            Option<&RegularSpikeGenerator>,
            Option<&crate::arena::LightSensor>,
        )>()
        .with::<&Locked>()
        .iter()
        .filter(|(_, poisson, regular, eye)| {
            poisson.is_some() || regular.is_some() || eye.is_some()
        })
        .map(|(entity, ..)| entity)
        .collect()
}

fn challenge_view<'a>(
    session: Option<&'a Session>,
    progress: &Progress,
    solution: &str,
    live: Option<String>,
    speed: f64,
) -> Option<gui::ChallengeView<'a>> {
    let session = session?;
    let challenge = &session.challenge;
    let replay = session.replay.as_ref().map(|replay| gui::ReplayView {
        time: replay.time(),
        end: replay.end(),
        marks: &replay.marks,
        speed,
        next_miss: replay.next_miss().is_some(),
    });
    let kept = progress
        .solution(challenge, solution)
        .map_or(0, |kept| kept.stars);
    Some(gui::ChallengeView {
        challenge,
        stars: session
            .verdict
            .as_ref()
            .map_or(kept, |verdict| verdict.stars),
        best: progress.best_score(challenge),
        shared: session.shared,
        stale: session.is_stale(),
        verdict: session.verdict.as_ref(),
        waiting: session.waiting(),
        improved: session.improved,
        next: progress.next_after(challenge).is_some(),
        live,
        replay,
    })
}
