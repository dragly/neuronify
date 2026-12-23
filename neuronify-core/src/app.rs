use std::cell::RefCell;
use std::collections::HashMap;

use crate::audio::{schedule, Speakers};
use crate::camera;
use crate::components::{Milliseconds, NeuronType, Position, Seconds};
use crate::constants::{
    DEFAULT_SPEED, FLOOR_HEIGHT, PHYSICS_STEPS_PER_SECOND, SIMULATION_STEPS_PER_SECOND,
};
use crate::edit_hint::EditHint;
use crate::editor::{Editor, Pan, Targets};
use crate::examples::{self, Example, ExamplesShown};
use crate::feedback::{self, Feedback, Pointer};
use crate::fire_hint::FireHint;
use crate::frame_clock::{FrameClock, StepClock};
use crate::gui::open_in_app::{OpenInAppChoice, OpenInAppDialog};
use crate::gui::{self, FileError, Gui, Hosting, MenuChoice, Saving};
use crate::inertia::Inertia;
use crate::landing::about::{AboutChoice, AboutScreen, Build};
use crate::landing::{LandingChoice, LandingScreen};
use crate::library::{Autosave, Library, UNTITLED};
use crate::links;
use crate::measurement::loudspeaker::{take_heard, Loudspeaker};
use crate::measurement::Meter;
use crate::note::Link;
use crate::rendering::grid::FloorGrid;
use crate::rendering::{canvas_bounds, EditorMarks, SceneRenderer, Theme};
use crate::report::changes::Changes;
use crate::report::dialog::{ReportChoice, ReportDialog};
use crate::report::{ExampleCopy, Report};
use crate::serialization::{Details, LoadError, Meta, SaveError, SavedWorld};
use glam::{Vec2, Vec3};
use visula::winit::dpi::PhysicalPosition;
use visula::winit::event::{ElementState, Event, MouseButton, TouchPhase, WindowEvent};
use visula::{CustomEvent, RenderData, ShadowRenderData};

use crate::input::{self, FirstFinger, Mouse, TouchGesture, Touches};
use crate::simulation;
use crate::tools::{ConnectionHint, Tool};

#[cfg(target_arch = "wasm32")]
const SAVED_NAME: &str = "circuit.neuronify";
const HITBOX_TILE: f32 = 32.0;
const FIRE_HINT_LIFT: f32 = 18.0;
const PAGE_CANVAS: &str = "glcanvas";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scrolling {
    Scene,
    Page,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Visibility {
    Visible,
    Occluded,
}

pub enum Start {
    Landing,
    File,
    Embed { canvas: String },
}

impl Start {
    #[cfg(target_arch = "wasm32")]
    pub fn detect() -> Start {
        crate::web::start()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn detect() -> Start {
        Start::Landing
    }

    pub fn run_config(&self) -> visula::RunConfig {
        let canvas_name = match self {
            Start::Embed { canvas } => canvas.clone(),
            Start::Landing | Start::File => PAGE_CANVAS.to_owned(),
        };
        visula::RunConfig {
            canvas_name,
            click_to_activate: false,
            app_id: None,
            when_occluded: visula::WhenOccluded::Pause,
        }
    }

    fn hosting(&self) -> Hosting {
        match self {
            Start::Embed { .. } => Hosting::Embed,
            Start::Landing | Start::File => Hosting::App,
        }
    }
}

pub struct Neuronify {
    tapped_background: bool,
    landing: Option<LandingScreen>,
    about: Option<AboutScreen>,
    report: Option<ReportDialog>,
    open_in_app: Option<OpenInAppDialog>,
    version: &'static str,
    build: Build,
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
    edit_hint: EditHint,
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
    hosting: Hosting,
    visibility: Visibility,
    #[cfg(target_arch = "wasm32")]
    applied_scrolling: Option<Scrolling>,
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

#[cfg(not(target_arch = "wasm32"))]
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

fn details(bytes: &[u8], file_name: &str) -> Details {
    match crate::serialization::meta(bytes) {
        Some(meta) if !meta.name.trim().is_empty() => Details {
            name: meta.name,
            description: meta.description,
        },
        Some(meta) => Details {
            name: file_name.to_owned(),
            description: meta.description,
        },
        None => Details::named(file_name),
    }
}

#[derive(Clone, Copy)]
enum Opening {
    Import,
    #[cfg(target_arch = "wasm32")]
    Copy,
}

struct ReadFile {
    details: Details,
    example: Option<&'static Example>,
    saved: SavedWorld,
}

enum FileFailure {
    #[cfg(not(target_arch = "wasm32"))]
    Read {
        path: std::path::PathBuf,
        error: std::io::Error,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Write {
        path: std::path::PathBuf,
        error: std::io::Error,
    },
    #[cfg(target_arch = "wasm32")]
    Browser(crate::web::ReadError),
    Load(LoadError),
    Save(SaveError),
}

impl std::fmt::Display for FileFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            FileFailure::Read { path, error } => {
                write!(formatter, "Could not read {}: {error}", path.display())
            }
            #[cfg(not(target_arch = "wasm32"))]
            FileFailure::Write { path, error } => {
                write!(formatter, "Could not write {}: {error}", path.display())
            }
            #[cfg(target_arch = "wasm32")]
            FileFailure::Browser(error) => error.fmt(formatter),
            FileFailure::Load(error) => error.fmt(formatter),
            FileFailure::Save(error) => error.fmt(formatter),
        }
    }
}

impl From<LoadError> for FileFailure {
    fn from(error: LoadError) -> FileFailure {
        FileFailure::Load(error)
    }
}

impl From<SaveError> for FileFailure {
    fn from(error: SaveError) -> FileFailure {
        FileFailure::Save(error)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_file(path: &std::path::Path) -> Result<ReadFile, FileFailure> {
    let bytes = std::fs::read(path).map_err(|error| FileFailure::Read {
        path: path.to_owned(),
        error,
    })?;
    let saved = crate::serialization::load_from_bytes(&bytes)?;
    Ok(ReadFile {
        details: details(&bytes, &file_stem(path)),
        example: examples::copied_in(&bytes),
        saved,
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn file_from_command_line() -> Option<Result<(Origin, ReadFile), FileFailure>> {
    let path = std::path::PathBuf::from(std::env::args_os().nth(1)?);
    Some(read_file(&path).map(|file| (path, file)))
}

#[cfg(target_arch = "wasm32")]
fn file_from_command_line() -> Option<Result<(Origin, ReadFile), FileFailure>> {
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

fn save_file(
    world: &hecs::World,
    time: Milliseconds,
    speed: f64,
    meta: &Meta,
    example: Option<&Example>,
) -> Result<Vec<u8>, SaveError> {
    match example {
        Some(example) => crate::serialization::save_copy(example.file(), world, time, speed, meta),
        None => crate::serialization::save(world, time, speed, meta),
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
    pub fn new(
        application: &mut visula::Application,
        version: &'static str,
        build: Build,
        start: &Start,
    ) -> Neuronify {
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
        let hosting = start.hosting();
        let landing = match start {
            Start::Landing if !matches!(opened, Some(Ok(_))) => {
                Some(LandingScreen::new(false, ExamplesShown::in_this_build()))
            }
            Start::Landing | Start::File | Start::Embed { .. } => None,
        };
        let library = match hosting {
            Hosting::App => Library::open(),
            Hosting::Embed => Library::default(),
        };
        let mut neuronify = Neuronify {
            tapped_background: false,
            landing,
            about: None,
            report: None,
            open_in_app: None,
            version,
            build,
            editor: Editor::default(),
            gui: Gui::new(hosting),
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
            edit_hint: EditHint::default(),
            renderer,
            frame_clock: FrameClock::default(),
            simulation_clock: StepClock::default(),
            physics_clock: StepClock::default(),
            file_error: None,
            origin: None,
            saving: saving(),
            speakers: Speakers::default(),
            library,
            autosave: Autosave::copy_of(Details::named(UNTITLED), None),
            hitboxes: debug_view().as_deref() == Some("hitboxes"),
            touch_reach: input::TOUCH_REACH,
            feedback: Feedback::default(),
            hosting,
            visibility: Visibility::Visible,
            #[cfg(target_arch = "wasm32")]
            applied_scrolling: None,
        };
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

    fn press_pointer(&mut self, application: &mut visula::Application) {
        self.mouse.press(input::now());
        self.edit_hint.press(self.editor.selection);
        self.handle_tool(application);
    }

    fn release_pointer(&mut self, application: &mut visula::Application) {
        if self.mouse.release() && !self.caught {
            self.tap(application);
        }
        self.handle_tool(application);
        let scale_factor = application.window.scale_factor();
        self.inertia.release(input::now(), scale_factor);
        self.caught = false;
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

    fn scrolling(&self) -> Scrolling {
        match self.gui.folds(&self.editor) && !crate::full_screen::is_on() {
            true => Scrolling::Page,
            false => Scrolling::Scene,
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn apply_scrolling(&mut self, application: &visula::Application) {
        if self.hosting == Hosting::App {
            return;
        }
        let scrolling = self.scrolling();
        if self.applied_scrolling != Some(scrolling) {
            crate::web::set_scrolling(&application.window, scrolling);
            self.applied_scrolling = Some(scrolling);
        }
    }

    fn tap(&mut self, application: &visula::Application) {
        let tapped_at = self
            .mouse
            .position
            .map(|position| camera::ground_position(application, position));
        let hinted = self.edit_hint.tap(
            &self.world,
            self.editor.picked(),
            tapped_at,
            self.editor.tool,
            input::now(),
        );
        let answered = self.answer_tap(application) || hinted;
        if self.editing() {
            self.editor.snap_back(&mut self.world);
            if self.editor.tap_while_editing() && !hinted {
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
        let Some(example) = examples::find(&file) else {
            if !self.open_beside_origin(&file) {
                self.show_landing();
            }
            return;
        };
        match example.open() {
            Ok(saved) => self.open_world(
                saved.world,
                saved.time,
                saved.speed,
                Autosave::copy_of_example(example),
            ),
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
            .filter(|_| self.touch_input && self.mouse.left_down());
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

    fn floor_grid(&self, application: &visula::Application) -> Option<FloorGrid> {
        if !self.editing() {
            return None;
        }
        let ground = camera::positions_at_height(application, FLOOR_HEIGHT);
        let width = f64::from(application.config.width);
        let height = f64::from(application.config.height);
        let camera = &application.camera_controller.current_transform;
        let center = Vec2::new(camera.center.x, camera.center.z);
        let reach = Vec2::splat(4.0 * camera.distance);
        let seen = [(0.0, 0.0), (width, 0.0), (0.0, height), (width, height)].map(|(x, y)| {
            let point = ground(PhysicalPosition::new(x, y));
            let point = Vec2::new(point.x, point.z);
            match point.is_finite() {
                true => point.clamp(center - reach, center + reach),
                false => center,
            }
        });
        let from = seen
            .iter()
            .fold(Vec2::INFINITY, |least, &point| least.min(point));
        let to = seen
            .iter()
            .fold(Vec2::NEG_INFINITY, |most, &point| most.max(point));
        let shown = self
            .edit_hint
            .shown(&self.world, self.editor.tool, input::now());
        Some(FloorGrid {
            from,
            to,
            flash: crate::edit_hint::flash(shown),
        })
    }

    fn edit_hint_shown(&mut self) -> Option<Seconds> {
        if !self.editing() {
            self.edit_hint.dismiss();
        }
        self.edit_hint
            .shown(&self.world, self.editor.tool, input::now())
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
        if !self.mouse.left_down() {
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

    fn saved(&mut self) -> Result<Vec<u8>, SaveError> {
        let meta = self.autosave.meta(&self.library, self.version);
        self.saved_as(&meta)
    }

    fn saved_as(&mut self, meta: &Meta) -> Result<Vec<u8>, SaveError> {
        self.engine.store(&mut self.world);
        let example = self.autosave.example();
        save_file(&self.world, self.time, self.speed, meta, example)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save(&mut self) -> bool {
        let meta = self.autosave.meta(&self.library, self.version);
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Neuronify", &["neuronify"])
            .set_file_name(suggested_file_name(&meta.name))
            .save_file()
        else {
            return false;
        };
        let meta = Meta {
            name: file_stem(&path),
            ..meta
        };
        let written = self
            .saved_as(&meta)
            .map_err(FileFailure::Save)
            .and_then(|bytes| {
                std::fs::write(&path, bytes).map_err(|error| FileFailure::Write { path, error })
            });
        match written {
            Ok(()) => true,
            Err(error) => {
                log::error!("{error}");
                self.file_error = Some(FileError::save(error));
                false
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn save(&mut self) -> bool {
        let downloaded = self.saved().map_err(FileError::save).and_then(|bytes| {
            crate::web::download(&bytes, SAVED_NAME).map_err(|error| {
                log::error!("Could not save: {error:?}");
                FileError::save(crate::web::reason(&error))
            })
        });
        match downloaded {
            Ok(()) => true,
            Err(error) => {
                self.file_error = Some(error);
                false
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn share(&mut self) -> bool {
        self.save()
    }

    #[cfg(target_arch = "wasm32")]
    fn share(&mut self) -> bool {
        let shared = self.saved().map_err(FileError::save).and_then(|bytes| {
            crate::web::share(&bytes, SAVED_NAME).map_err(|error| {
                log::error!("Could not share: {error:?}");
                FileError::save(crate::web::reason(&error))
            })
        });
        match shared {
            Ok(()) => true,
            Err(error) => {
                self.file_error = Some(error);
                false
            }
        }
    }

    fn save_or_share(&mut self) -> bool {
        match self.saving {
            Saving::Share => self.share(),
            Saving::Save | Saving::SaveOrShare => self.save(),
        }
    }

    fn open_report(&mut self) {
        let meta = self.autosave.meta(&self.library, self.version);
        let copy = self.autosave.example().and_then(|example| {
            Changes::of_copy(example, &self.world, &meta.description)
                .map_err(|error| log::error!("Could not compare with {}: {error}", example.name))
                .ok()
                .map(|changes| ExampleCopy { example, changes })
        });
        let report = Report::new(meta.name, copy, self.version, self.build);
        self.report = Some(ReportDialog::new(report));
    }

    fn note_edits(&mut self) {
        let edited = self.editor.take_edited();
        let settings_changed =
            self.editor.take_settings_changed() && self.autosave.is_in(&self.library);
        if edited || settings_changed {
            self.autosave.edited(input::now());
            #[cfg(target_arch = "wasm32")]
            self.back_up_edits();
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn back_up_edits(&mut self) {
        match self.saved() {
            Ok(bytes) => self.autosave.back_up(&self.library, bytes),
            Err(error) => log::error!("{error}"),
        }
    }

    fn save_edits(&mut self) {
        self.note_edits();
        if !self.autosave.has_unsaved_edits() {
            return;
        }
        match self.saved() {
            Ok(bytes) => self.autosave.save(&mut self.library, bytes),
            Err(error) => log::error!("{error}"),
        }
    }

    fn show_landing(&mut self) {
        if self.hosting == Hosting::Embed {
            return;
        }
        self.save_edits();
        self.landing = Some(LandingScreen::new(true, ExamplesShown::in_this_build()));
    }

    fn new_simulation(&mut self) {
        let autosave = Autosave::copy_of(Details::named(UNTITLED), None);
        self.open_world(
            hecs::World::new(),
            Milliseconds::ZERO,
            DEFAULT_SPEED,
            autosave,
        )
    }

    fn open_world(
        &mut self,
        world: hecs::World,
        time: Milliseconds,
        speed: f64,
        autosave: Autosave,
    ) {
        self.save_edits();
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
        self.edit_hint.forget_world();
        self.feedback = Feedback::default();
        self.report = None;
        self.open_in_app = None;
        self.landing = None;
        self.frame_scene_requested = true;
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open(&mut self) {
        let Some(path) = rfd::FileDialog::new().pick_file() else {
            return;
        };
        let opened = std::fs::read(&path)
            .map_err(|error| FileFailure::Read {
                path: path.clone(),
                error,
            })
            .and_then(|bytes| self.open_file(&file_stem(&path), &bytes, Opening::Import));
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
            Autosave::copy_of(file.details, file.example),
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
            self.file_error = Some(FileError::load(crate::web::reason(&error)));
        }
    }

    fn open_file(
        &mut self,
        file_name: &str,
        bytes: &[u8],
        opening: Opening,
    ) -> Result<(), FileFailure> {
        let saved = crate::serialization::load_from_bytes(bytes)?;
        let details = details(bytes, file_name);
        let example = examples::copied_in(bytes);
        let autosave = match opening {
            Opening::Import => {
                let meta = Meta::of(&details, self.version);
                let bytes = save_file(&saved.world, saved.time, saved.speed, &meta, example)?;
                let id = self.library.create(details, bytes);
                Autosave::saved(&self.library, id)
            }
            #[cfg(target_arch = "wasm32")]
            Opening::Copy => Autosave::copy_of(details, example),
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
            let opened = loaded.map_err(FileFailure::Browser).and_then(|file| {
                let (opening, origin) = match file.source {
                    crate::web::Source::Picked => (Opening::Import, None),
                    crate::web::Source::Fetched { url } => (Opening::Copy, url),
                };
                self.open_file(&file.name, &file.bytes, opening)?;
                self.origin = origin;
                Ok(())
            });
            if let Err(error) = opened {
                log::error!("{error}");
                self.file_error = Some(FileError::load(error));
            }
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(error) = crate::web::take_share_failure() {
            self.file_error = Some(FileError::save(crate::web::reason(&error)));
        }
        #[cfg(target_arch = "wasm32")]
        if crate::web::take_missing_link() {
            self.show_landing();
        }
        #[cfg(target_arch = "wasm32")]
        if crate::web::hide_loading_screen_when_ready() == crate::web::LoadingScreen::Shown {
            application.window.request_redraw();
        }
        #[cfg(target_arch = "wasm32")]
        self.apply_scrolling(application);
        let reach = self.touch_reach * application.window.scale_factor();
        self.editor.touch_reach = camera::ground_length(application, reach);
        self.library.poll();
        if let Some(problem) = self.library.take_problem() {
            log::error!("{problem}");
            self.file_error = Some(FileError::save(problem));
        }
        self.note_edits();
        if self.autosave.is_due(input::now()) {
            self.save_edits();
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
            self.press_pointer(application);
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
        for position in self.editor.take_presses() {
            simulation::fire_nearby(&mut self.world, &mut self.engine, position);
        }
        let shown = self.landing.is_none()
            && self.about.is_none()
            && !sharing()
            && self.visibility == Visibility::Visible;
        if self.running && shown {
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
        if let Some(slide) = self.inertia.step(input::now()) {
            camera::slide(application, slide.from, slide.to);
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
            let free = self.gui.canvas_area(screen, &self.editor);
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
        self.renderer.update(
            application,
            &self.world,
            self.time,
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
                grid: self.floor_grid(application),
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
            match landing.show(context, self.theme, &mut self.library) {
                Some(LandingChoice::Example { example, saved }) => self.open_world(
                    saved.world,
                    saved.time,
                    saved.speed,
                    Autosave::copy_of_example(example),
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
                Some(LandingChoice::NewSimulation) => self.new_simulation(),
                Some(LandingChoice::Open) => self.open(),
                Some(LandingChoice::BackToSimulation) => self.landing = None,
                Some(LandingChoice::About) => {
                    self.about = Some(AboutScreen::new(self.version, self.build))
                }
                None => {}
            }
            return;
        }
        let (feedback, pointer) = self.pointer_feedback();
        let drawing = feedback.shows_loupe(&pointer);
        let speed = self.speed;
        let stimulate_pulse = self.fire_hint.pulse(self.editor.tool, input::now());
        let edit_hint = self.edit_hint_shown();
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
            edit_hint,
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
            Some(MenuChoice::About) => {
                self.about = Some(AboutScreen::new(self.version, self.build))
            }
            Some(MenuChoice::Save) => {
                self.save();
            }
            Some(MenuChoice::Share) => {
                self.share();
            }
            Some(MenuChoice::NewSimulation) => self.new_simulation(),
            Some(MenuChoice::Open) => self.open(),
            Some(MenuChoice::Feedback) => self.open_report(),
            Some(MenuChoice::OpenInApp) => {
                self.open_in_app = Some(OpenInAppDialog::new(links::app(), self.saving))
            }
            None => {}
        }
        let reported = self
            .report
            .as_mut()
            .and_then(|report| report.show(context, self.theme));
        match reported {
            Some(ReportChoice::Close) => self.report = None,
            Some(ReportChoice::SaveFile) if self.save_or_share() => {
                if let Some(report) = &mut self.report {
                    report.file_saved();
                }
            }
            Some(ReportChoice::SaveFile) | None => {}
        }
        let opening = self
            .open_in_app
            .as_mut()
            .and_then(|dialog| dialog.show(context, self.theme));
        match opening {
            Some(OpenInAppChoice::Close) => self.open_in_app = None,
            Some(OpenInAppChoice::SaveFile) if self.save_or_share() => {
                if let Some(dialog) = &mut self.open_in_app {
                    dialog.file_saved();
                }
            }
            Some(OpenInAppChoice::SaveFile) | None => {}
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
            if self.world.query::<&Loudspeaker>().iter().next().is_some() {
                self.speakers.open();
            }
            self.speakers.unlock();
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
        let covered = self.landing.is_some()
            || self.about.is_some()
            || self.report.is_some()
            || self.open_in_app.is_some();
        if covered && is_press_scroll_or_touch(event) {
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
                match state {
                    ElementState::Pressed => {
                        self.catch_glide(application);
                        self.press_pointer(application);
                    }
                    ElementState::Released => self.release_pointer(application),
                }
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
                let first = match self.caught {
                    true => FirstFinger::Press,
                    false => self.editor.tool.first_finger(),
                };
                let scale_factor = application.window.scale_factor();
                let gesture = self
                    .touches
                    .update(touch, input::now(), first, scale_factor);
                if self.caught {
                    self.touches.forget_tap();
                }
                match gesture {
                    TouchGesture::Press(position) => {
                        self.move_pointer(application, position);
                        self.press_pointer(application);
                    }
                    TouchGesture::Drag(position) => self.move_pointer(application, position),
                    TouchGesture::Stroke { start, current } => {
                        self.move_pointer(application, start);
                        self.press_pointer(application);
                        self.move_pointer(application, current);
                    }
                    TouchGesture::Release => self.release_pointer(application),
                    TouchGesture::Tap(position) => {
                        self.move_pointer(application, position);
                        self.press_pointer(application);
                        self.release_pointer(application);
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
            } if self.scrolling() == Scrolling::Scene => camera::scroll(application, delta),
            Event::WindowEvent {
                event: WindowEvent::Occluded(occluded),
                ..
            } => {
                self.visibility = match occluded {
                    true => Visibility::Occluded,
                    false => {
                        self.frame_clock.resume();
                        Visibility::Visible
                    }
                };
            }
            _ => {}
        }
    }
}
