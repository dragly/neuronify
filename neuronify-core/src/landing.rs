pub mod about;
mod dialogs;
mod preview;
mod raster;
mod top_down;

use std::sync::Arc;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, Utc};
use egui::text::LayoutJob;
use egui::{
    pos2, vec2, Align, Align2, Color32, CursorIcon, FontId, Galley, Id, Key, Layout, Painter, Rect,
    Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextWrapMode, Ui, Vec2, WidgetInfo,
    WidgetType,
};
use hecs::World;

use crate::challenges::{self, Challenge, Progress, LADDER};
use crate::components::{Milliseconds, Seconds};
use crate::examples::{Example, EXAMPLE_CATEGORIES};
use crate::gui::icons::{paint_icon, Icon};
use crate::gui::text_field::{show_keyboard_on_tap, Lines};
use crate::library::{Library, SavedSimulation, Shelf};
use crate::links;
use crate::rendering::Theme;
use dialogs::Dialogs;
use preview::Preview;

struct Colors {
    background: Color32,
    surface: Color32,
    surface_hovered: Color32,
    accent: Color32,
    danger: Color32,
    text: Color32,
    subtext: Color32,
    folder: Color32,
    sheet: Color32,
}

const DARK: Colors = Colors {
    background: Color32::from_rgb(30, 30, 46),
    surface: Color32::from_rgb(49, 50, 68),
    surface_hovered: Color32::from_rgb(69, 71, 90),
    accent: Color32::from_rgb(137, 180, 250),
    danger: Color32::from_rgb(243, 139, 168),
    text: Color32::from_rgb(205, 214, 244),
    subtext: Color32::from_rgb(166, 173, 200),
    folder: Color32::from_rgb(88, 91, 112),
    sheet: Color32::from_rgb(127, 132, 156),
};

const LIGHT: Colors = Colors {
    background: Color32::from_rgb(236, 239, 245),
    surface: Color32::from_rgb(255, 255, 255),
    surface_hovered: Color32::from_rgb(246, 248, 253),
    accent: Color32::from_rgb(30, 102, 245),
    danger: Color32::from_rgb(210, 15, 57),
    text: Color32::from_rgb(76, 79, 105),
    subtext: Color32::from_rgb(92, 95, 119),
    folder: Color32::from_rgb(204, 208, 218),
    sheet: Color32::from_rgb(255, 255, 255),
};

impl Colors {
    fn of(theme: Theme) -> &'static Colors {
        match theme {
            Theme::Dark => &DARK,
            Theme::Light => &LIGHT,
        }
    }
}

const MAX_CONTENT_WIDTH: f32 = 1100.0;
const PAGE_MARGIN: f32 = 16.0;
const MIN_CARD_WIDTH: f32 = 200.0;
const CARDS_PER_SECTION: usize = 6;
const COMPACT_TEXT_ROWS: usize = 2;
const SECTION_HEADER_HEIGHT: f32 = 32.0;
const BACK_ICON_SIZE: f32 = 20.0;
const CARD_GAP: f32 = 16.0;
const CARD_PADDING: f32 = 10.0;
const CARD_RADIUS: u8 = 10;
const TITLE_GAP: f32 = 4.0;
const END_LINK_GAP: f32 = 24.0;
const THUMBNAIL_ASPECT: f32 = 9.0 / 16.0;
const FOLDER_THUMBNAIL_ASPECT: f32 = 3.0 / 4.0;
const THUMBNAIL_RADIUS: u8 = 6;
const STACK_LAYERS: usize = 3;
const STACK_TILE_SCALE: f32 = 0.74;
const STACK_STEP: f32 = 0.07;
const FOLDER_TAB_WIDTH: f32 = 0.4;
const FOLDER_TAB_HEIGHT: f32 = 16.0;
const FOLDER_TAB_RADIUS: u8 = 4;
const FOLDER_BACK_TOP: f32 = 8.0;
const FOLDER_FRONT_TOP: f32 = 21.0;
const FOLDER_FRONT_MARGIN: f32 = 5.0;
const FOLDER_SHEETS: usize = 2;
const FOLDER_SHEET_STEP: Vec2 = vec2(4.0, 5.0);
const STILL_DRAWING_MICROSECONDS_PER_FRAME: i64 = 2000;
const YOUR_SIMULATIONS: &str = "Your simulations";
const EXAMPLES: &str = "Examples";
const CHALLENGES: &str = "Challenges";
const OWN_CHALLENGES: &str = "Your challenges";
const LOCKED: &str = "Earn more stars to open this one.";
const NEW_SOLUTION: &str = "New solution";
const NEW_CHALLENGE: &str = "New challenge";
const EDIT_CHALLENGE: &str = "Edit challenge";
const EDIT_COPY: &str = "Edit a copy";
const NOT_SOLVED: &str = "Not solved yet";

pub struct Libraries<'a> {
    pub simulations: &'a mut Library,
    pub solutions: &'a mut Library,
    pub challenges: &'a mut Library,
}

impl Libraries<'_> {
    pub fn of(&mut self, shelf: Shelf) -> &mut Library {
        match shelf {
            Shelf::Simulations => self.simulations,
            Shelf::Solutions => self.solutions,
            Shelf::Challenges => self.challenges,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChallengeRef {
    BuiltIn(usize),
    Own(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum PageKind {
    #[default]
    Overview,
    Section(Section),
    Challenge {
        challenge: ChallengeRef,
        from: Option<Section>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page(PageKind);

impl ChallengeRef {
    fn home(&self) -> Section {
        match self {
            ChallengeRef::BuiltIn(_) => Section::Challenges,
            ChallengeRef::Own(_) => Section::OwnChallenges,
        }
    }
}

impl Page {
    pub fn of_challenge(challenge: ChallengeRef) -> Page {
        Page(PageKind::Challenge {
            challenge,
            from: None,
        })
    }
}

pub enum LandingChoice {
    NewSimulation,
    Saved {
        id: String,
        world: Box<World>,
        time: Milliseconds,
        speed: f64,
    },
    Example {
        name: &'static str,
        description: &'static str,
        world: Box<World>,
    },
    BackToSimulation,
    About,
    NewSolution(ChallengeRef),
    Solution(String),
    NewChallenge,
    EditChallenge(ChallengeRef),
}

#[derive(Clone, Copy)]
enum Card {
    NewSimulation,
    Saved(usize),
    Challenge(usize),
    Example { category: usize, index: usize },
    More { section: Section, hidden: usize },
    Folder { category: usize },
    ChallengeFolder,
    OwnFolder,
    NewChallenge,
    Own(usize),
    NewSolution,
    Solution(usize),
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Section {
    Yours,
    Challenges,
    OwnChallenges,
    Examples(usize),
}

impl Section {
    fn all() -> impl Iterator<Item = Section> {
        [Section::Yours, Section::Challenges, Section::OwnChallenges]
            .into_iter()
            .chain((0..EXAMPLE_CATEGORIES.len()).map(Section::Examples))
    }

    fn title(self) -> &'static str {
        match self {
            Section::Yours => YOUR_SIMULATIONS,
            Section::Challenges => CHALLENGES,
            Section::OwnChallenges => OWN_CHALLENGES,
            Section::Examples(category) => EXAMPLE_CATEGORIES[category].name,
        }
    }
}

enum Picked {
    Card(Card),
    Section(Section),
    Back,
    BackToSimulation,
    About,
    Edit,
}

enum CardAction {
    Rename(Shelf, usize),
    Delete(Shelf, usize),
}

struct ExampleCard {
    example: &'static Example,
    preview: Preview,
}

struct ChallengeCard {
    preview: Preview,
    stars: u8,
    best: Option<String>,
    open: bool,
}

struct SavedCard {
    id: String,
    name: String,
    description: String,
    modified: DateTime<Utc>,
    preview: Result<Preview, Unopenable>,
    challenge: Option<Challenge>,
}

enum Unopenable {
    TooNew { app: String },
    Damaged(String),
}

impl SavedCard {
    fn new(simulation: &SavedSimulation) -> SavedCard {
        let bytes = &simulation.bytes;
        let mut challenge = None;
        let preview = match crate::serialization::load(bytes) {
            Ok(saved) => {
                challenge = challenges::of(&saved.world);
                Ok(Preview::new(saved.world, saved.time))
            }
            Err(_) if crate::serialization::is_too_new(bytes) => Err(Unopenable::TooNew {
                app: crate::serialization::meta(bytes)
                    .map(|meta| meta.app)
                    .unwrap_or_default(),
            }),
            Err(error) => Err(Unopenable::Damaged(error)),
        };
        SavedCard {
            id: simulation.id.clone(),
            name: simulation.name.clone(),
            description: simulation.description.clone(),
            modified: simulation.modified,
            preview,
            challenge,
        }
    }

    fn made_with(&self) -> Option<String> {
        match &self.preview {
            Err(Unopenable::TooNew { app }) => Some(app.clone()),
            _ => None,
        }
    }
}

#[derive(Default)]
struct Shelved {
    cards: Vec<SavedCard>,
    revision: Option<u64>,
}

impl Shelved {
    fn follow(&mut self, library: &Library) {
        if self.revision == Some(library.revision()) {
            return;
        }
        self.revision = Some(library.revision());
        let mut previous = std::mem::take(&mut self.cards);
        self.cards = library
            .simulations()
            .iter()
            .map(|simulation| {
                let unchanged = previous.iter().position(|card| {
                    card.id == simulation.id && card.modified == simulation.modified
                });
                match unchanged {
                    Some(index) => SavedCard {
                        name: simulation.name.clone(),
                        description: simulation.description.clone(),
                        ..previous.swap_remove(index)
                    },
                    None => SavedCard::new(simulation),
                }
            })
            .collect();
    }

    fn find(&self, id: &str) -> Option<usize> {
        self.cards.iter().position(|card| card.id == id)
    }
}

pub struct LandingScreen {
    examples_by_category: Vec<Vec<ExampleCard>>,
    challenges: Vec<ChallengeCard>,
    saved: Vec<SavedCard>,
    library_revision: Option<u64>,
    own: Shelved,
    solutions: Shelved,
    progress: Progress,
    dialogs: Dialogs,
    page: PageKind,
    folded: bool,
    can_go_back: bool,
    theme: Theme,
    still_drawing_deadline: Option<DateTime<Utc>>,
}

impl LandingScreen {
    pub fn new(can_go_back: bool) -> LandingScreen {
        let examples_by_category = EXAMPLE_CATEGORIES
            .iter()
            .map(|category| {
                category
                    .examples
                    .iter()
                    .filter_map(|example| {
                        let world = example
                            .spawn()
                            .map_err(|e| log::error!("Could not load {}: {e}", example.name))
                            .ok()?;
                        Some(ExampleCard {
                            example,
                            preview: Preview::new(world, Milliseconds::ZERO),
                        })
                    })
                    .collect()
            })
            .collect();
        let challenges = LADDER
            .iter()
            .map(|challenge| ChallengeCard {
                preview: Preview::new(challenge.world().unwrap_or_default(), Milliseconds::ZERO),
                stars: 0,
                best: None,
                open: false,
            })
            .collect();
        LandingScreen {
            examples_by_category,
            challenges,
            saved: Vec::new(),
            library_revision: None,
            own: Shelved::default(),
            solutions: Shelved::default(),
            progress: Progress::default(),
            dialogs: Dialogs::default(),
            page: PageKind::Overview,
            folded: false,
            can_go_back,
            theme: Theme::default(),
            still_drawing_deadline: None,
        }
    }

    pub fn update(&mut self, elapsed: Seconds, physics_steps: u32) {
        for preview in self.previews() {
            preview.step(elapsed, physics_steps);
        }
    }

    pub fn at(mut self, page: Page) -> LandingScreen {
        self.page = page.0;
        self
    }

    pub fn page(&self) -> Page {
        Page(self.page.clone())
    }

    fn scroll_id(&self) -> Id {
        Id::new(("landing page", format!("{:?}", self.page)))
    }

    fn previews(&mut self) -> impl Iterator<Item = &mut Preview> {
        let saved = self
            .saved
            .iter_mut()
            .chain(self.own.cards.iter_mut())
            .chain(self.solutions.cards.iter_mut())
            .filter_map(|card| card.preview.as_mut().ok());
        let examples = self
            .examples_by_category
            .iter_mut()
            .flatten()
            .map(|card| &mut card.preview);
        let challenges = self.challenges.iter_mut().map(|card| &mut card.preview);
        saved.chain(examples).chain(challenges)
    }

    pub fn show(
        &mut self,
        context: &egui::Context,
        theme: Theme,
        mut libraries: Libraries,
        progress: &Progress,
    ) -> Option<LandingChoice> {
        self.follow(libraries.simulations);
        self.own.follow(libraries.challenges);
        self.solutions.follow(libraries.solutions);
        self.follow_progress(progress);
        self.leave_missing_challenge();
        for preview in self.previews() {
            preview.on_screen = false;
        }
        let mut picked = None;
        self.theme = theme;
        self.still_drawing_deadline =
            Some(Utc::now() + Duration::microseconds(STILL_DRAWING_MICROSECONDS_PER_FRAME));
        let scroll_id = self.scroll_id();
        #[allow(deprecated)]
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Colors::of(theme).background))
            .show(context, |ui| {
                ScrollArea::vertical()
                    .id_salt(scroll_id)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width =
                            (ui.available_width() - 2.0 * PAGE_MARGIN).min(MAX_CONTENT_WIDTH);
                        ui.horizontal_top(|ui| {
                            ui.add_space((ui.available_width() - width) / 2.0);
                            ui.vertical(|ui| {
                                ui.set_width(width);
                                picked = self.contents(ui, width);
                            });
                        });
                    });
            });
        let dialog_was_open = self.dialogs.is_open();
        if let Some((shelf, id)) = self
            .dialogs
            .show(context, Colors::of(theme), &mut libraries)
        {
            self.deleted(&mut libraries, shelf, &id);
        }
        if !dialog_was_open && context.input(|input| input.key_pressed(Key::Escape)) {
            if self.page != PageKind::Overview {
                picked = Some(Picked::Back);
            } else if self.can_go_back {
                picked = Some(Picked::BackToSimulation);
            }
        }
        self.choose(picked?, &libraries)
    }

    fn choose(&mut self, picked: Picked, libraries: &Libraries) -> Option<LandingChoice> {
        let from = match &self.page {
            PageKind::Section(section) => Some(*section),
            _ => None,
        };
        match picked {
            Picked::Section(section) | Picked::Card(Card::More { section, .. }) => {
                self.page = PageKind::Section(section);
                None
            }
            Picked::Card(Card::ChallengeFolder) => {
                self.page = PageKind::Section(Section::Challenges);
                None
            }
            Picked::Card(Card::OwnFolder) => {
                self.page = PageKind::Section(Section::OwnChallenges);
                None
            }
            Picked::Card(Card::Folder { category }) => {
                self.page = PageKind::Section(Section::Examples(category));
                None
            }
            Picked::Back => {
                self.page = match &self.page {
                    PageKind::Challenge { challenge, from } => match (from, self.folded) {
                        (Some(section), _) => PageKind::Section(*section),
                        (None, true) => PageKind::Section(challenge.home()),
                        (None, false) => PageKind::Overview,
                    },
                    _ => PageKind::Overview,
                };
                None
            }
            Picked::Card(Card::NewSimulation) => Some(LandingChoice::NewSimulation),
            Picked::Card(Card::Saved(index)) => {
                if let Err(Unopenable::TooNew { app }) = &self.saved[index].preview {
                    self.dialogs.too_new(app);
                    return None;
                }
                let id = self.saved[index].id.clone();
                let simulation = libraries.simulations.get(&id)?;
                let saved = crate::serialization::load(&simulation.bytes).ok()?;
                Some(LandingChoice::Saved {
                    id,
                    world: Box::new(saved.world),
                    time: saved.time,
                    speed: saved.speed,
                })
            }
            Picked::Card(Card::Example { category, index }) => {
                let example = self.examples_by_category[category][index].example;
                let world = example
                    .spawn()
                    .map_err(|e| log::error!("Could not load {}: {e}", example.name))
                    .ok()?;
                Some(LandingChoice::Example {
                    name: example.name,
                    description: example.description,
                    world: Box::new(world),
                })
            }
            Picked::Card(Card::Challenge(index)) => {
                if self.challenges[index].open {
                    self.page = PageKind::Challenge {
                        challenge: ChallengeRef::BuiltIn(index),
                        from,
                    };
                }
                None
            }
            Picked::Card(Card::Own(index)) => {
                let card = &self.own.cards[index];
                if let Err(Unopenable::TooNew { app }) = &card.preview {
                    self.dialogs.too_new(app);
                    return None;
                }
                self.page = PageKind::Challenge {
                    challenge: ChallengeRef::Own(card.id.clone()),
                    from,
                };
                None
            }
            Picked::Card(Card::NewChallenge) => Some(LandingChoice::NewChallenge),
            Picked::Card(Card::NewSolution) => match &self.page {
                PageKind::Challenge { challenge, .. } => {
                    Some(LandingChoice::NewSolution(challenge.clone()))
                }
                _ => None,
            },
            Picked::Card(Card::Solution(index)) => {
                let card = &self.solutions.cards[index];
                if let Err(Unopenable::TooNew { app }) = &card.preview {
                    self.dialogs.too_new(app);
                    return None;
                }
                Some(LandingChoice::Solution(card.id.clone()))
            }
            Picked::Edit => match &self.page {
                PageKind::Challenge { challenge, .. } => {
                    Some(LandingChoice::EditChallenge(challenge.clone()))
                }
                _ => None,
            },
            Picked::BackToSimulation => Some(LandingChoice::BackToSimulation),
            Picked::About => Some(LandingChoice::About),
        }
    }

    fn leave_missing_challenge(&mut self) {
        let missing = match &self.page {
            PageKind::Challenge {
                challenge: ChallengeRef::Own(id),
                ..
            } => self.own.revision.is_some() && self.own.find(id).is_none(),
            PageKind::Challenge {
                challenge: ChallengeRef::BuiltIn(index),
                ..
            } => *index >= self.challenges.len(),
            _ => false,
        };
        if missing {
            self.page = PageKind::Section(Section::OwnChallenges);
        }
    }

    fn deleted(&mut self, libraries: &mut Libraries, shelf: Shelf, id: &str) {
        if shelf != Shelf::Challenges {
            return;
        }
        let Some(challenge) = self
            .own
            .find(id)
            .and_then(|index| self.own.cards[index].challenge.as_ref())
            .map(|challenge| challenge.id)
        else {
            return;
        };
        let solutions: Vec<String> = self
            .solutions
            .cards
            .iter()
            .filter(|card| card.challenge.as_ref().map(|c| c.id) == Some(challenge))
            .map(|card| card.id.clone())
            .collect();
        for solution in solutions {
            libraries.solutions.delete(&solution);
        }
    }

    fn follow_progress(&mut self, progress: &Progress) {
        let open = progress.unlocked();
        for ((card, challenge), open) in self.challenges.iter_mut().zip(LADDER.iter()).zip(open) {
            card.stars = progress.stars(challenge);
            card.best = progress
                .best_score(challenge)
                .map(|best| challenge.score().format(best));
            card.open = open;
        }
        if self.progress != *progress {
            self.progress = progress.clone();
        }
    }

    fn follow(&mut self, library: &Library) {
        if self.library_revision == Some(library.revision()) {
            return;
        }
        self.library_revision = Some(library.revision());
        let mut previous = std::mem::take(&mut self.saved);
        self.saved = library
            .simulations()
            .iter()
            .map(|simulation| {
                let unchanged = previous.iter().position(|card| {
                    card.id == simulation.id && card.modified == simulation.modified
                });
                match unchanged {
                    Some(index) => SavedCard {
                        name: simulation.name.clone(),
                        description: simulation.description.clone(),
                        ..previous.swap_remove(index)
                    },
                    None => SavedCard::new(simulation),
                }
            })
            .collect();
    }

    fn contents(&mut self, ui: &mut Ui, width: f32) -> Option<Picked> {
        self.folded = columns(width) == 2;
        match self.page.clone() {
            PageKind::Section(section) => self.section_page(ui, width, section),
            PageKind::Challenge { challenge, .. } => self.challenge_page(ui, width, &challenge),
            PageKind::Overview => self.overview(ui, width),
        }
    }

    fn overview(&mut self, ui: &mut Ui, width: f32) -> Option<Picked> {
        let colors = Colors::of(self.theme);
        let mut picked = None;
        ui.add_space(if columns(width) == 2 { 16.0 } else { 40.0 });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Neuronify").size(34.0).color(colors.text));
            if self.can_go_back {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let button = egui::Button::new(
                        RichText::new("Back to simulation")
                            .size(15.0)
                            .color(colors.text),
                    )
                    .fill(colors.surface)
                    .corner_radius(CARD_RADIUS)
                    .min_size(vec2(0.0, 36.0));
                    if ui.add(button).clicked() {
                        picked = Some(Picked::BackToSimulation);
                    }
                });
            }
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new("Simulations of neurons and small circuits.")
                .size(16.0)
                .color(colors.subtext),
        );

        let folded = columns(width) == 2;
        for section in Section::all().filter(|&section| !folded || section == Section::Yours) {
            if let Some(section_picked) = self.section(ui, width, section) {
                picked = Some(section_picked);
            }
        }
        if folded {
            if let Some(folder_picked) = self.folders(ui, width) {
                picked = Some(folder_picked);
            }
        }
        ui.add_space(48.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(END_LINK_GAP, END_LINK_GAP / 2.0);
            ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
            if text_button(ui, colors, "About Neuronify").clicked() {
                picked = Some(Picked::About);
            }
            links::open_on_click(
                &text_button(ui, colors, "Support Neuronify"),
                links::SUPPORT,
            );
        });
        ui.add_space(40.0);
        picked
    }

    fn section(&mut self, ui: &mut Ui, width: f32, section: Section) -> Option<Picked> {
        let colors = Colors::of(self.theme);
        let cards = self.cards(section);
        let mut picked = None;
        let header = heading(ui, colors, width, section.title());
        if cards.len() > CARDS_PER_SECTION && see_all(ui, colors, header, section).clicked() {
            picked = Some(Picked::Section(section));
        }
        let shown: Vec<Card> = if cards.len() > CARDS_PER_SECTION {
            let kept = CARDS_PER_SECTION - 1;
            let more = Card::More {
                section,
                hidden: cards.len() - kept,
            };
            cards[..kept].iter().copied().chain([more]).collect()
        } else {
            cards
        };
        if let Some(card) = self.card_grid(ui, width, &shown, THUMBNAIL_ASPECT) {
            picked = Some(Picked::Card(card));
        }
        picked
    }

    fn folders(&mut self, ui: &mut Ui, width: f32) -> Option<Picked> {
        heading(ui, Colors::of(self.theme), width, EXAMPLES);
        let folders: Vec<Card> = [Card::ChallengeFolder, Card::OwnFolder]
            .into_iter()
            .chain(
                (0..self.examples_by_category.len())
                    .filter(|&category| !self.examples_by_category[category].is_empty())
                    .map(|category| Card::Folder { category }),
            )
            .collect();
        self.card_grid(ui, width, &folders, FOLDER_THUMBNAIL_ASPECT)
            .map(Picked::Card)
    }

    fn section_page(&mut self, ui: &mut Ui, width: f32, section: Section) -> Option<Picked> {
        let colors = Colors::of(self.theme);
        let mut picked = None;
        ui.add_space(16.0);
        if back(ui, colors).clicked() {
            picked = Some(Picked::Back);
        }
        ui.add_space(4.0);
        ui.label(RichText::new(section.title()).size(34.0).color(colors.text));
        ui.add_space(24.0);
        let cards = self.cards(section);
        if let Some(card) = self.card_grid(ui, width, &cards, THUMBNAIL_ASPECT) {
            picked = Some(Picked::Card(card));
        }
        ui.add_space(40.0);
        picked
    }

    fn shelved(&self, shelf: Shelf) -> &[SavedCard] {
        match shelf {
            Shelf::Simulations => &self.saved,
            Shelf::Solutions => &self.solutions.cards,
            Shelf::Challenges => &self.own.cards,
        }
    }

    fn page_challenge(&self, challenge: &ChallengeRef) -> Option<Challenge> {
        match challenge {
            ChallengeRef::BuiltIn(index) => LADDER.get(*index).cloned(),
            ChallengeRef::Own(id) => {
                let card = &self.own.cards[self.own.find(id)?];
                let mut challenge = card.challenge.clone()?;
                challenge.rules.name = card.name.clone();
                Some(challenge)
            }
        }
    }

    fn solution_cards(&self, challenge: &Challenge) -> Vec<Card> {
        std::iter::once(Card::NewSolution)
            .chain(
                self.solutions
                    .cards
                    .iter()
                    .enumerate()
                    .filter(|(_, card)| card.challenge.as_ref().map(|c| c.id) == Some(challenge.id))
                    .map(|(index, _)| Card::Solution(index)),
            )
            .collect()
    }

    fn challenge_page(
        &mut self,
        ui: &mut Ui,
        width: f32,
        reference: &ChallengeRef,
    ) -> Option<Picked> {
        let colors = Colors::of(self.theme);
        let chrome = crate::gui::chrome(self.theme);
        let mut picked = None;
        ui.add_space(16.0);
        if back(ui, colors).clicked() {
            picked = Some(Picked::Back);
        }
        let Some(challenge) = self.page_challenge(reference) else {
            return picked;
        };
        ui.add_space(4.0);
        let stars = self.progress.stars(&challenge);
        let star_radius = 13.0;
        let stars_width = 6.0 * star_radius + 2.0 * 3.0;
        let mut name = LayoutJob::simple(
            challenge.name().to_owned(),
            FontId::proportional(34.0),
            colors.text,
            width - stars_width - 16.0,
        );
        name.wrap.max_rows = 2;
        let name = ui.painter().layout_job(name);
        let (title, _) = ui.allocate_exact_size(
            vec2(width, name.size().y.max(2.0 * star_radius)),
            Sense::hover(),
        );
        ui.painter().galley(title.min, name, colors.text);
        crate::gui::paint_stars(
            ui.painter(),
            pos2(
                title.right() - stars_width + star_radius,
                title.top() + 22.0,
            ),
            star_radius,
            stars,
            chrome,
        );
        ui.add_space(8.0);
        let text_width = width.min(640.0);
        if !challenge.goal().trim().is_empty() {
            paragraph(ui, challenge.goal(), 16.0, colors.subtext, text_width);
            ui.add_space(10.0);
        }
        paragraph(ui, &challenge.requirement(), 16.0, colors.text, text_width);
        ui.add_space(8.0);
        crate::gui::star_goals(ui, &challenge, stars, 15.0, chrome);
        ui.add_space(6.0);
        paragraph(ui, &challenge.counting(), 13.5, colors.subtext, text_width);
        ui.add_space(14.0);
        let best = match self.progress.best_score(&challenge) {
            Some(best) => format!("Best {}", challenge.score().format(best)),
            None => NOT_SOLVED.to_owned(),
        };
        let row = vec2(ui.available_width(), 36.0);
        ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
            ui.label(RichText::new(best).size(15.0).color(colors.subtext));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = match reference {
                    ChallengeRef::BuiltIn(_) => EDIT_COPY,
                    ChallengeRef::Own(_) => EDIT_CHALLENGE,
                };
                let button = egui::Button::new(RichText::new(label).size(15.0).color(colors.text))
                    .fill(colors.surface)
                    .corner_radius(CARD_RADIUS)
                    .min_size(vec2(0.0, 36.0));
                if ui.add(button).clicked() {
                    picked = Some(Picked::Edit);
                }
            });
        });
        ui.add_space(20.0);
        let cards = self.solution_cards(&challenge);
        if let Some(card) = self.card_grid(ui, width, &cards, THUMBNAIL_ASPECT) {
            picked = Some(Picked::Card(card));
        }
        ui.add_space(40.0);
        picked
    }

    fn page_challenge_card(&self) -> Option<Card> {
        match &self.page {
            PageKind::Challenge {
                challenge: ChallengeRef::BuiltIn(index),
                ..
            } => Some(Card::Challenge(*index)),
            PageKind::Challenge {
                challenge: ChallengeRef::Own(id),
                ..
            } => self.own.find(id).map(Card::Own),
            _ => None,
        }
    }

    fn cards(&self, section: Section) -> Vec<Card> {
        match section {
            Section::Yours => std::iter::once(Card::NewSimulation)
                .chain((0..self.saved.len()).map(Card::Saved))
                .collect(),
            Section::Challenges => (0..self.challenges.len()).map(Card::Challenge).collect(),
            Section::OwnChallenges => std::iter::once(Card::NewChallenge)
                .chain((0..self.own.cards.len()).map(Card::Own))
                .collect(),
            Section::Examples(category) => (0..self.examples_by_category[category].len())
                .map(|index| Card::Example { category, index })
                .collect(),
        }
    }

    fn card_texts(&self, ui: &Ui, card: Card, width: f32, rows: usize) -> [Arc<Galley>; 2] {
        let (name, description, description_rows) = match card {
            Card::NewSimulation => (
                "New simulation".to_owned(),
                "Start from scratch.".to_owned(),
                rows,
            ),
            Card::Saved(index) => {
                let card = &self.saved[index];
                let (description, description_rows) = match &card.preview {
                    Err(Unopenable::Damaged(error)) => (error.clone(), 1),
                    _ if !card.description.is_empty() => (card.description.clone(), rows),
                    _ => (
                        edited(
                            card.modified.with_timezone(&Local).naive_local(),
                            Local::now().date_naive(),
                        ),
                        1,
                    ),
                };
                (card.name.clone(), description, description_rows)
            }
            Card::Example { category, index } => {
                let example = self.examples_by_category[category][index].example;
                (
                    example.name.to_owned(),
                    example.description.to_owned(),
                    rows,
                )
            }
            Card::Challenge(index) => {
                let card = &self.challenges[index];
                let challenge = &LADDER[index];
                let description = match (&card.best, card.open) {
                    (_, false) => LOCKED.to_owned(),
                    (Some(best), true) => format!("Best {best}"),
                    (None, true) => challenge.goal().to_owned(),
                };
                (challenge.name().to_owned(), description, rows)
            }
            Card::OwnFolder => (
                OWN_CHALLENGES.to_owned(),
                match self.own.cards.len() {
                    0 => "Make your own.".to_owned(),
                    1 => "1 challenge".to_owned(),
                    count => format!("{count} challenges"),
                },
                rows,
            ),
            Card::NewChallenge => (
                NEW_CHALLENGE.to_owned(),
                "Pick a goal and the parts to start from.".to_owned(),
                rows,
            ),
            Card::NewSolution => (
                NEW_SOLUTION.to_owned(),
                "Start again from the given parts.".to_owned(),
                rows,
            ),
            Card::Own(index) => {
                let card = &self.own.cards[index];
                let description = match (&card.preview, &card.challenge) {
                    (Err(Unopenable::Damaged(error)), _) => error.clone(),
                    (_, Some(challenge)) => match self.progress.best_score(challenge) {
                        Some(best) => format!("Best {}", challenge.score().format(best)),
                        None => challenge.goal().to_owned(),
                    },
                    (_, None) => String::new(),
                };
                (card.name.clone(), description, rows)
            }
            Card::Solution(index) => {
                let card = &self.solutions.cards[index];
                let best = card.challenge.as_ref().and_then(|challenge| {
                    let kept = self.progress.solution(challenge, &card.id)?;
                    Some(format!("Scores {}", challenge.score().format(kept.score)))
                });
                let description = match (&card.preview, best) {
                    (Err(Unopenable::Damaged(error)), _) => error.clone(),
                    (_, Some(best)) => best,
                    _ => edited(
                        card.modified.with_timezone(&Local).naive_local(),
                        Local::now().date_naive(),
                    ),
                };
                (card.name.clone(), description, 1)
            }
            Card::More { hidden, .. } => ("See all".to_owned(), format!("{hidden} more"), rows),
            Card::ChallengeFolder => {
                let stars: u32 = self
                    .challenges
                    .iter()
                    .map(|card| u32::from(card.stars))
                    .sum();
                let most = 3 * self.challenges.len();
                (
                    CHALLENGES.to_owned(),
                    format!("{stars} of {most} stars"),
                    rows,
                )
            }
            Card::Folder { category } => (
                EXAMPLE_CATEGORIES[category].name.to_owned(),
                simulations(self.examples_by_category[category].len()),
                rows,
            ),
        };
        let colors = Colors::of(self.theme);
        let name_color = match card {
            Card::More { .. } => colors.accent,
            _ => colors.text,
        };
        let layout = |text: String, size: f32, color: Color32, max_rows: usize| {
            let mut job = LayoutJob::simple(text, FontId::proportional(size), color, width);
            job.wrap.max_rows = max_rows;
            ui.painter().layout_job(job)
        };
        [
            layout(name, 16.0, name_color, rows),
            layout(description, 13.5, colors.subtext, description_rows),
        ]
    }

    fn card_grid(
        &mut self,
        ui: &mut Ui,
        width: f32,
        cards: &[Card],
        thumbnail_aspect: f32,
    ) -> Option<Card> {
        let columns = columns(width);
        let text_rows = if columns == 2 {
            COMPACT_TEXT_ROWS
        } else {
            usize::MAX
        };
        let card_width = (width - CARD_GAP * (columns - 1) as f32) / columns as f32;
        let text_width = card_width - 2.0 * CARD_PADDING;
        let thumbnail_size = vec2(text_width, (text_width * thumbnail_aspect).round());
        let theme = self.theme;
        let colors = Colors::of(theme);
        let mut clicked = None;
        let mut action = None;
        for row in cards.chunks(columns) {
            let texts: Vec<[Arc<Galley>; 2]> = row
                .iter()
                .map(|&card| self.card_texts(ui, card, text_width, text_rows))
                .collect();
            let tallest_text_in_row = texts
                .iter()
                .map(|[name, description]| name.size().y + TITLE_GAP + description.size().y)
                .fold(0.0, f32::max);
            let card_size = vec2(
                card_width,
                3.0 * CARD_PADDING + thumbnail_size.y + tallest_text_in_row,
            );
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = CARD_GAP;
                for (&card, [name, description]) in row.iter().zip(texts) {
                    let (rect, response) = ui.allocate_exact_size(card_size, Sense::click());
                    let on_screen = ui.is_rect_visible(rect);
                    let made_with = match card {
                        Card::Saved(index) => self.saved[index].made_with(),
                        Card::Own(index) => self.own.cards[index].made_with(),
                        Card::Solution(index) => self.solutions.cards[index].made_with(),
                        _ => None,
                    };
                    let previewed = match card {
                        Card::More { section, .. } => self.cards(section)[CARDS_PER_SECTION - 1],
                        Card::Folder { category } => Card::Example { category, index: 0 },
                        Card::ChallengeFolder => Card::Challenge(0),
                        Card::OwnFolder if !self.own.cards.is_empty() => Card::Own(0),
                        Card::OwnFolder => Card::NewChallenge,
                        Card::NewSolution => self.page_challenge_card().unwrap_or(card),
                        card => card,
                    };
                    let mut preview = preview_mut(
                        Previews {
                            saved: &mut self.saved,
                            own: &mut self.own.cards,
                            solutions: &mut self.solutions.cards,
                            examples_by_category: &mut self.examples_by_category,
                            challenges: &mut self.challenges,
                        },
                        previewed,
                    );
                    if let Some(preview) = &mut preview {
                        preview.on_screen = on_screen;
                    }
                    if !on_screen {
                        continue;
                    }
                    let highlighted = response.hovered() || response.has_focus();
                    let inviting = matches!(card, Card::NewSolution);
                    let painter = ui.painter();
                    painter.rect(
                        rect,
                        CARD_RADIUS,
                        match (inviting, highlighted) {
                            (true, false) => colors.accent,
                            (true, true) => colors.accent.gamma_multiply(0.85),
                            (false, true) => colors.surface_hovered,
                            (false, false) => colors.surface,
                        },
                        if highlighted {
                            Stroke::new(1.5_f32, colors.accent)
                        } else {
                            Stroke::NONE
                        },
                        StrokeKind::Inside,
                    );
                    let thumbnail = Rect::from_min_size(
                        rect.min + vec2(CARD_PADDING, CARD_PADDING),
                        thumbnail_size,
                    );
                    if !matches!(
                        card,
                        Card::More { .. }
                            | Card::Folder { .. }
                            | Card::ChallengeFolder
                            | Card::OwnFolder
                    ) {
                        painter.rect_filled(thumbnail, THUMBNAIL_RADIUS, colors.background);
                    }
                    let thumbnail_painter = ui.painter_at(thumbnail);
                    match (card, preview) {
                        (Card::NewSolution, preview) => paint_start(
                            &thumbnail_painter,
                            thumbnail,
                            preview,
                            theme,
                            &mut self.still_drawing_deadline,
                        ),
                        (Card::NewSimulation | Card::NewChallenge, _) => {
                            paint_plus(&thumbnail_painter, thumbnail, colors.subtext)
                        }
                        (Card::More { .. }, preview) => paint_stack(
                            &thumbnail_painter,
                            thumbnail,
                            preview,
                            theme,
                            &mut self.still_drawing_deadline,
                        ),
                        (
                            Card::Folder { .. } | Card::ChallengeFolder | Card::OwnFolder,
                            preview,
                        ) => paint_folder(
                            &thumbnail_painter,
                            thumbnail,
                            preview,
                            theme,
                            &mut self.still_drawing_deadline,
                        ),
                        (_, Some(preview)) => preview.paint(
                            &thumbnail_painter,
                            thumbnail,
                            theme,
                            &mut self.still_drawing_deadline,
                        ),
                        (_, None) if made_with.is_some() => paint_too_new(
                            &thumbnail_painter,
                            thumbnail,
                            made_with.as_deref().unwrap_or_default(),
                            colors.subtext,
                        ),
                        (_, None) => {}
                    }
                    match card {
                        Card::Challenge(index) => {
                            let card = &self.challenges[index];
                            paint_challenge_marks(&thumbnail_painter, thumbnail, card, theme);
                        }
                        Card::Own(index) => {
                            let stars = self.own.cards[index]
                                .challenge
                                .as_ref()
                                .map_or(0, |challenge| self.progress.stars(challenge));
                            paint_stars_on(&thumbnail_painter, thumbnail, stars, theme);
                        }
                        Card::Solution(index) => {
                            let card = &self.solutions.cards[index];
                            let stars = card.challenge.as_ref().map_or(0, |challenge| {
                                self.progress
                                    .solution(challenge, &card.id)
                                    .map_or(0, |best| best.stars)
                            });
                            paint_stars_on(&thumbnail_painter, thumbnail, stars, theme);
                        }
                        _ => {}
                    }
                    let name_position = pos2(
                        rect.left() + CARD_PADDING,
                        thumbnail.bottom() + CARD_PADDING,
                    );
                    let description_position = name_position + vec2(0.0, name.size().y + TITLE_GAP);
                    let label = name.text().to_owned();
                    match inviting {
                        true => {
                            let on_accent = crate::gui::chrome(theme).on_accent;
                            painter.galley_with_override_text_color(name_position, name, on_accent);
                            painter.galley_with_override_text_color(
                                description_position,
                                description,
                                on_accent.gamma_multiply(0.85),
                            );
                        }
                        false => {
                            painter.galley(name_position, name, colors.text);
                            painter.galley(description_position, description, colors.subtext);
                        }
                    }
                    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
                    let shelved = match card {
                        Card::Saved(index) => Some((Shelf::Simulations, index)),
                        Card::Own(index) => Some((Shelf::Challenges, index)),
                        Card::Solution(index) => Some((Shelf::Solutions, index)),
                        _ => None,
                    };
                    if let Some((shelf, index)) = shelved {
                        response.context_menu(|ui| {
                            let rename = menu_item(ui, colors.text, "Rename…");
                            show_keyboard_on_tap(&rename, Dialogs::name_field(), Lines::One);
                            if rename.clicked() {
                                action = Some(CardAction::Rename(shelf, index));
                            }
                            if menu_item(ui, colors.danger, "Delete…").clicked() {
                                action = Some(CardAction::Delete(shelf, index));
                            }
                        });
                    }
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        clicked = Some(card);
                    }
                }
            });
            ui.add_space(CARD_GAP);
        }
        match action {
            Some(CardAction::Rename(shelf, index)) => {
                let card = &self.shelved(shelf)[index];
                let (id, name, description) =
                    (card.id.clone(), card.name.clone(), card.description.clone());
                self.dialogs.rename(shelf, &id, &name, &description);
            }
            Some(CardAction::Delete(shelf, index)) => {
                let card = &self.shelved(shelf)[index];
                let (id, name) = (card.id.clone(), card.name.clone());
                self.dialogs.delete(shelf, &id, &name);
            }
            None => {}
        }
        clicked
    }
}

fn paint_challenge_marks(painter: &Painter, thumbnail: Rect, card: &ChallengeCard, theme: Theme) {
    let chrome = crate::gui::chrome(theme);
    if !card.open {
        painter.rect_filled(
            thumbnail,
            THUMBNAIL_RADIUS,
            Colors::of(theme).background.gamma_multiply(0.75),
        );
        crate::gui::paint_lock(painter, thumbnail.center(), 18.0, Colors::of(theme).subtext);
        return;
    }
    let radius = 9.0;
    let first = pos2(
        thumbnail.left() + 8.0 + radius,
        thumbnail.bottom() - 8.0 - radius,
    );
    crate::gui::paint_stars(painter, first, radius, card.stars, chrome);
}

struct Previews<'a> {
    saved: &'a mut [SavedCard],
    own: &'a mut [SavedCard],
    solutions: &'a mut [SavedCard],
    examples_by_category: &'a mut [Vec<ExampleCard>],
    challenges: &'a mut [ChallengeCard],
}

fn preview_mut<'a>(previews: Previews<'a>, card: Card) -> Option<&'a mut Preview> {
    match card {
        Card::NewSimulation
        | Card::NewChallenge
        | Card::NewSolution
        | Card::More { .. }
        | Card::Folder { .. }
        | Card::ChallengeFolder
        | Card::OwnFolder => None,
        Card::Challenge(index) => Some(&mut previews.challenges[index].preview),
        Card::Saved(index) => previews.saved[index].preview.as_mut().ok(),
        Card::Own(index) => previews.own[index].preview.as_mut().ok(),
        Card::Solution(index) => previews.solutions[index].preview.as_mut().ok(),
        Card::Example { category, index } => {
            Some(&mut previews.examples_by_category[category][index].preview)
        }
    }
}

fn paint_stars_on(painter: &Painter, thumbnail: Rect, stars: u8, theme: Theme) {
    let radius = 9.0;
    let first = pos2(
        thumbnail.left() + 8.0 + radius,
        thumbnail.bottom() - 8.0 - radius,
    );
    crate::gui::paint_stars(painter, first, radius, stars, crate::gui::chrome(theme));
}

fn menu_item(ui: &mut Ui, color: Color32, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(15.0).color(color))
            .frame(false)
            .min_size(vec2(160.0, 34.0)),
    )
}

fn columns(width: f32) -> usize {
    if width + CARD_GAP >= 3.0 * (MIN_CARD_WIDTH + CARD_GAP) {
        3
    } else {
        2
    }
}

fn heading(ui: &mut Ui, colors: &Colors, width: f32, title: &str) -> Rect {
    ui.add_space(24.0);
    let (header, _) = ui.allocate_exact_size(vec2(width, SECTION_HEADER_HEIGHT), Sense::hover());
    ui.painter().text(
        header.left_center(),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(20.0),
        colors.text,
    );
    ui.add_space(8.0);
    header
}

fn simulations(count: usize) -> String {
    match count {
        1 => "1 simulation".to_owned(),
        count => format!("{count} simulations"),
    }
}

fn see_all(ui: &mut Ui, colors: &Colors, header: Rect, section: Section) -> Response {
    let label = "See all";
    let text =
        ui.painter()
            .layout_no_wrap(label.to_owned(), FontId::proportional(15.0), colors.accent);
    let text_rect = Rect::from_min_size(
        pos2(
            header.right() - text.size().x,
            header.center().y - text.size().y / 2.0,
        ),
        text.size(),
    );
    let area = Rect::from_x_y_ranges(text_rect.x_range().expand(8.0), header.y_range());
    let response = ui.interact(area, ui.id().with(section), Sense::click());
    ui.painter().galley(text_rect.min, text, colors.accent);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn text_button(ui: &mut Ui, colors: &Colors, label: &str) -> Response {
    let response = ui.add(
        egui::Label::new(RichText::new(label).size(15.0).color(colors.accent))
            .selectable(false)
            .sense(Sense::click()),
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn back(ui: &mut Ui, colors: &Colors) -> Response {
    let label = "Back";
    let text =
        ui.painter()
            .layout_no_wrap(label.to_owned(), FontId::proportional(16.0), colors.accent);
    let text_left = BACK_ICON_SIZE / 2.0;
    let (rect, response) = ui.allocate_exact_size(
        vec2(text_left + text.size().x, SECTION_HEADER_HEIGHT + 4.0),
        Sense::click(),
    );
    let icon = Rect::from_min_size(
        pos2(
            rect.left() - BACK_ICON_SIZE / 3.0,
            rect.center().y - BACK_ICON_SIZE / 2.0,
        ),
        vec2(BACK_ICON_SIZE, BACK_ICON_SIZE),
    );
    paint_icon(ui.painter(), Icon::Back, icon, colors.accent);
    ui.painter().galley(
        pos2(
            rect.left() + text_left,
            rect.center().y - text.size().y / 2.0,
        ),
        text,
        colors.accent,
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn edited(modified: NaiveDateTime, today: NaiveDate) -> String {
    let date = modified.date();
    let time = modified.format("%H:%M");
    if date == today {
        format!("Today at {time}")
    } else if today.pred_opt() == Some(date) {
        format!("Yesterday at {time}")
    } else if date.year() == today.year() {
        modified.format("%-d %B").to_string()
    } else {
        modified.format("%-d %B %Y").to_string()
    }
}

fn needs_newer_neuronify(app: &str) -> String {
    match app {
        "" => "Needs a newer Neuronify".to_owned(),
        app => format!("Needs a newer Neuronify (at least {app})"),
    }
}

fn paint_too_new(painter: &Painter, area: Rect, app: &str, color: Color32) {
    let mut job = LayoutJob::simple(
        needs_newer_neuronify(app),
        FontId::proportional(13.5),
        color,
        area.width() - 2.0 * CARD_PADDING,
    );
    job.halign = Align::Center;
    let text = painter.layout_job(job);
    painter.galley(
        pos2(area.center().x, area.center().y - text.size().y / 2.0),
        text,
        color,
    );
}

fn paragraph(ui: &mut Ui, text: &str, size: f32, color: Color32, width: f32) {
    let mut job = LayoutJob::simple(text.to_owned(), FontId::proportional(size), color, width);
    job.wrap.max_rows = 8;
    let galley = ui.painter().layout_job(job);
    let (line, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    ui.painter().galley(line.min, galley, color);
}

fn paint_start(
    painter: &Painter,
    area: Rect,
    preview: Option<&mut Preview>,
    theme: Theme,
    still_drawing_deadline: &mut Option<DateTime<Utc>>,
) {
    if let Some(preview) = preview {
        preview.paint(painter, area, theme, still_drawing_deadline);
    }
    let chrome = crate::gui::chrome(theme);
    let radius = (area.height() * 0.2).clamp(14.0, 30.0);
    painter.circle_filled(area.center(), radius, Colors::of(theme).accent);
    let arm = radius * 0.45;
    let stroke = Stroke::new(2.5_f32, chrome.on_accent);
    let center = area.center();
    painter.line_segment([center - vec2(arm, 0.0), center + vec2(arm, 0.0)], stroke);
    painter.line_segment([center - vec2(0.0, arm), center + vec2(0.0, arm)], stroke);
}

fn paint_plus(painter: &Painter, area: Rect, color: Color32) {
    let center = area.center();
    let arm = area.height() * 0.15;
    let stroke = Stroke::new(2.0_f32, color);
    painter.line_segment([center - vec2(arm, 0.0), center + vec2(arm, 0.0)], stroke);
    painter.line_segment([center - vec2(0.0, arm), center + vec2(0.0, arm)], stroke);
}

fn paint_stack(
    painter: &Painter,
    area: Rect,
    preview: Option<&mut Preview>,
    theme: Theme,
    still_drawing_deadline: &mut Option<DateTime<Utc>>,
) {
    let colors = Colors::of(theme);
    let tile = Rect::from_center_size(area.center(), area.size() * STACK_TILE_SCALE);
    let step = vec2(area.width(), -area.height()) * STACK_STEP;
    let front = tile.translate(-step);
    for layer in (0..STACK_LAYERS).rev() {
        let depth = layer as f32 / STACK_LAYERS as f32;
        painter.rect_filled(
            front.translate(step * layer as f32),
            THUMBNAIL_RADIUS,
            colors.background.lerp_to_gamma(colors.surface, depth),
        );
    }
    if let Some(preview) = preview {
        let tile_painter = painter.with_clip_rect(front);
        preview.paint(&tile_painter, front, theme, still_drawing_deadline);
    }
}

fn paint_folder(
    painter: &Painter,
    area: Rect,
    preview: Option<&mut Preview>,
    theme: Theme,
    still_drawing_deadline: &mut Option<DateTime<Utc>>,
) {
    let colors = Colors::of(theme);
    let tab = Rect::from_min_size(
        area.min,
        vec2(area.width() * FOLDER_TAB_WIDTH, FOLDER_TAB_HEIGHT),
    );
    painter.rect_filled(tab, FOLDER_TAB_RADIUS, colors.folder);
    let back = Rect::from_min_max(area.min + vec2(0.0, FOLDER_BACK_TOP), area.max);
    painter.rect_filled(back, THUMBNAIL_RADIUS, colors.folder);
    let front = Rect::from_min_max(
        area.min + vec2(FOLDER_FRONT_MARGIN, FOLDER_FRONT_TOP),
        area.max - Vec2::splat(FOLDER_FRONT_MARGIN),
    );
    for sheet in (1..=FOLDER_SHEETS).rev() {
        let step = FOLDER_SHEET_STEP * sheet as f32;
        let paper = Rect::from_min_max(
            front.min + vec2(step.x, -step.y),
            front.max - vec2(step.x, 0.0),
        );
        let shade = colors
            .folder
            .lerp_to_gamma(colors.sheet, 1.0 / sheet as f32);
        painter.rect_filled(paper, FOLDER_TAB_RADIUS, shade);
    }
    painter.rect_filled(front, THUMBNAIL_RADIUS, colors.background);
    if let Some(preview) = preview {
        let front_painter = painter.with_clip_rect(front);
        preview.paint(&front_painter, front, theme, still_drawing_deadline);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::*;
    use crate::landing::preview::{PreviewMode, PREVIEW_FADE_IN};
    use egui::{Event, PointerButton, Pos2, RawInput, Shape};
    use hecs::Entity;

    #[test]
    fn the_loading_screen_shows_the_sections_and_cards_of_the_landing_screen() {
        let page = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../neuronify/index.html"
        ))
        .unwrap();
        let sections: Vec<(usize, usize)> = page
            .split(r#"<div class="cards">"#)
            .skip(1)
            .map(|section| {
                let end = section
                    .find(r#"<div class="heading">"#)
                    .unwrap_or(section.len());
                let section = &section[..end];
                (
                    section.matches(r#"<div class="card">"#).count(),
                    section.matches(r#"<div class="card more">"#).count(),
                )
            })
            .collect();
        let shown = |count: usize| match count {
            count if count > CARDS_PER_SECTION => (CARDS_PER_SECTION - 1, 1),
            count => (count, 0),
        };
        let expected: Vec<(usize, usize)> = [LADDER.len(), 1]
            .into_iter()
            .chain(
                EXAMPLE_CATEGORIES
                    .iter()
                    .map(|category| category.examples.len()),
            )
            .map(shown)
            .collect();
        assert_eq!(sections.len(), 1 + expected.len());
        assert_eq!(sections[1..], expected);
        let folders = page.matches(r#"<div class="card folder">"#).count();
        assert_eq!(folders, 2 + EXAMPLE_CATEGORIES.len());
    }

    const WINDOW_WITH_ROOM_FOR_EVERY_SECTION: Vec2 = vec2(1280.0, 2400.0);
    const PHONE_SCREEN: Vec2 = vec2(390.0, 664.0);
    const PHONE_WITH_ROOM_FOR_EVERY_FOLDER: Vec2 = vec2(390.0, 2400.0);

    fn run(
        context: &egui::Context,
        landing: &mut LandingScreen,
        events: Vec<Event>,
    ) -> (egui::FullOutput, Option<LandingChoice>) {
        run_with(context, landing, &mut Library::default(), events)
    }

    fn run_with(
        context: &egui::Context,
        landing: &mut LandingScreen,
        library: &mut Library,
        events: Vec<Event>,
    ) -> (egui::FullOutput, Option<LandingChoice>) {
        let screen = WINDOW_WITH_ROOM_FOR_EVERY_SECTION;
        run_at(context, landing, library, events, screen, 0.0, Theme::Dark)
    }

    fn run_sized(
        context: &egui::Context,
        landing: &mut LandingScreen,
        events: Vec<Event>,
        screen: Vec2,
    ) -> (egui::FullOutput, Option<LandingChoice>) {
        let library = &mut Library::default();
        run_at(context, landing, library, events, screen, 0.0, Theme::Dark)
    }

    fn run_at(
        context: &egui::Context,
        landing: &mut LandingScreen,
        library: &mut Library,
        events: Vec<Event>,
        screen: Vec2,
        time: f64,
        theme: Theme,
    ) -> (egui::FullOutput, Option<LandingChoice>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut choice = None;
        let progress = Progress::default();
        let (mut solutions, mut challenges) = (Library::default(), Library::default());
        let output = context.run_ui(input, |ui| {
            let libraries = Libraries {
                simulations: &mut *library,
                solutions: &mut solutions,
                challenges: &mut challenges,
            };
            choice = landing.show(ui.ctx(), theme, libraries, &progress)
        });
        (output, choice)
    }

    fn click(
        context: &egui::Context,
        landing: &mut LandingScreen,
        library: &mut Library,
        position: Pos2,
        button: PointerButton,
    ) -> (egui::FullOutput, Option<LandingChoice>) {
        let screen = WINDOW_WITH_ROOM_FOR_EVERY_SECTION;
        click_on(context, landing, library, position, button, screen)
    }

    fn click_on(
        context: &egui::Context,
        landing: &mut LandingScreen,
        library: &mut Library,
        position: Pos2,
        button: PointerButton,
        screen: Vec2,
    ) -> (egui::FullOutput, Option<LandingChoice>) {
        let press = |pressed| Event::PointerButton {
            pos: position,
            button,
            pressed,
            modifiers: Default::default(),
        };
        let events = vec![Event::PointerMoved(position), press(true)];
        run_at(context, landing, library, events, screen, 0.0, Theme::Dark);
        run_at(
            context,
            landing,
            library,
            vec![press(false)],
            screen,
            0.0,
            Theme::Dark,
        )
    }

    fn tap_text_on_a_phone(
        context: &egui::Context,
        landing: &mut LandingScreen,
        library: &mut Library,
        output: &egui::FullOutput,
        text: &str,
    ) -> (egui::FullOutput, Option<LandingChoice>) {
        let position = text_position(output, text).unwrap_or_else(|| panic!("no {text}"));
        let screen = PHONE_WITH_ROOM_FOR_EVERY_FOLDER;
        let primary = PointerButton::Primary;
        click_on(
            context,
            landing,
            library,
            position + vec2(4.0, 4.0),
            primary,
            screen,
        )
    }

    fn run_on_a_phone(
        context: &egui::Context,
        landing: &mut LandingScreen,
        library: &mut Library,
    ) -> egui::FullOutput {
        let screen = PHONE_WITH_ROOM_FOR_EVERY_FOLDER;
        run_at(context, landing, library, vec![], screen, 0.0, Theme::Dark).0
    }

    fn click_text(
        context: &egui::Context,
        landing: &mut LandingScreen,
        library: &mut Library,
        output: &egui::FullOutput,
        text: &str,
        button: PointerButton,
    ) -> (egui::FullOutput, Option<LandingChoice>) {
        let position = text_position(output, text).unwrap_or_else(|| panic!("no {text}"));
        click(context, landing, library, position + vec2(4.0, 4.0), button)
    }

    const SAVED_SPEED: f64 = 4.0;

    fn saved_example() -> World {
        EXAMPLE_CATEGORIES[0].examples[0].spawn().unwrap()
    }

    fn library_with(names: &[&str]) -> Library {
        let mut library = Library::default();
        for name in names {
            let time = Milliseconds(1000.0);
            let bytes = crate::serialization::save(
                &saved_example(),
                time,
                SAVED_SPEED,
                &crate::serialization::Meta::default(),
            )
            .unwrap();
            library.create(name, "", bytes);
        }
        library
    }

    fn escape() -> Event {
        Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }
    }

    fn card_rects(output: &egui::FullOutput) -> Vec<Rect> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                Shape::Rect(rect) if rect.fill == DARK.surface => Some(rect.rect),
                _ => None,
            })
            .collect()
    }

    fn text_positions<'a>(
        output: &'a egui::FullOutput,
        text: &'a str,
    ) -> impl Iterator<Item = Pos2> + 'a {
        output
            .shapes
            .iter()
            .filter_map(move |clipped| match &clipped.shape {
                Shape::Text(shape) if shape.galley.text() == text => Some(shape.pos),
                _ => None,
            })
    }

    fn text_position(output: &egui::FullOutput, text: &str) -> Option<Pos2> {
        text_positions(output, text).next()
    }

    fn see_all_of(output: &egui::FullOutput, section: &str) -> Pos2 {
        let heading = text_position(output, section).unwrap_or_else(|| panic!("no {section}"));
        text_positions(output, "See all")
            .min_by(|a, b| (a.y - heading.y).abs().total_cmp(&(b.y - heading.y).abs()))
            .unwrap_or_else(|| panic!("no See all next to {section}"))
            + vec2(4.0, 4.0)
    }

    #[test]
    fn the_about_link_comes_after_the_last_section() {
        let context = egui::Context::default();
        let mut landing = LandingScreen::new(false);
        let screen_with_room_for_the_whole_landing = vec2(1280.0, 8000.0);
        let (output, _) = run_sized(
            &context,
            &mut landing,
            vec![],
            screen_with_room_for_the_whole_landing,
        );
        let last_section = EXAMPLE_CATEGORIES.last().unwrap().name;
        let about = text_position(&output, "About Neuronify").unwrap();
        assert!(about.y > text_position(&output, last_section).unwrap().y);

        let click = |pressed| Event::PointerButton {
            pos: about + vec2(4.0, 4.0),
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let events = vec![Event::PointerMoved(about + vec2(4.0, 4.0)), click(true)];
        run_sized(
            &context,
            &mut landing,
            events,
            screen_with_room_for_the_whole_landing,
        );
        let (_, choice) = run_sized(
            &context,
            &mut landing,
            vec![click(false)],
            screen_with_room_for_the_whole_landing,
        );
        assert!(matches!(choice, Some(LandingChoice::About)));
    }

    #[test]
    fn the_support_link_sits_beside_about_and_opens_the_support_page() {
        let context = egui::Context::default();
        let mut landing = LandingScreen::new(false);
        let screen_with_room_for_the_whole_landing = vec2(1280.0, 8000.0);
        let (output, _) = run_sized(
            &context,
            &mut landing,
            vec![],
            screen_with_room_for_the_whole_landing,
        );
        let about = text_position(&output, "About Neuronify").unwrap();
        let support = text_position(&output, "Support Neuronify").unwrap();
        assert_eq!(support.y, about.y);
        assert!(support.x > about.x);

        let click = |pressed| Event::PointerButton {
            pos: support + vec2(4.0, 4.0),
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let events = vec![Event::PointerMoved(support + vec2(4.0, 4.0)), click(true)];
        run_sized(
            &context,
            &mut landing,
            events,
            screen_with_room_for_the_whole_landing,
        );
        let (output, choice) = run_sized(
            &context,
            &mut landing,
            vec![click(false)],
            screen_with_room_for_the_whole_landing,
        );
        assert!(choice.is_none());
        let opened = output.platform_output.commands.iter().any(|command| {
            matches!(command, egui::OutputCommand::OpenUrl(open) if open.url == links::SUPPORT)
        });
        assert!(opened);
    }

    fn run_previews(landing: &mut LandingScreen) {
        landing.update(Seconds(1.0), 10);
        assert!(landing
            .previews()
            .any(|preview| preview.time > Milliseconds::ZERO));
    }

    fn as_saved(world: &World, time: Milliseconds, speed: f64) -> Vec<u8> {
        crate::serialization::save(world, time, speed, &crate::serialization::Meta::default())
            .unwrap()
    }

    #[test]
    fn clicking_a_card_opens_its_example() {
        let context = egui::Context::default();
        let mut landing = LandingScreen::new(false);
        let (output, _) = run(&context, &mut landing, vec![]);
        run_previews(&mut landing);
        let position = text_position(&output, "1. Spikes").unwrap() + vec2(4.0, 4.0);

        let click = |pressed| Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(
            &context,
            &mut landing,
            vec![Event::PointerMoved(position), click(true)],
        );
        let (_, choice) = run(&context, &mut landing, vec![click(false)]);

        let Some(LandingChoice::Example { name, world, .. }) = choice else {
            panic!("clicking the card did not open an example");
        };
        assert_eq!(world.query::<(Entity, &LeakyNeuron)>().iter().count(), 2);
        let example = EXAMPLE_CATEGORIES
            .iter()
            .flat_map(|category| category.examples)
            .find(|example| example.name == name)
            .unwrap();
        assert_eq!(
            as_saved(&world, Milliseconds::ZERO, SAVED_SPEED),
            as_saved(&example.spawn().unwrap(), Milliseconds::ZERO, SAVED_SPEED),
            "the example did not open as its file has it"
        );
    }

    #[test]
    fn escape_goes_back_only_when_there_is_something_to_go_back_to() {
        let escape = || {
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }]
        };
        let context = egui::Context::default();
        let (_, choice) = run(&context, &mut LandingScreen::new(false), escape());
        assert!(choice.is_none());
        let (_, choice) = run(&context, &mut LandingScreen::new(true), escape());
        assert!(matches!(choice, Some(LandingChoice::BackToSimulation)));
    }

    #[test]
    fn previews_out_of_view_do_not_run() {
        let context = egui::Context::default();
        let mut landing = LandingScreen::new(false);
        let window_with_room_for_two_rows = vec2(1280.0, 700.0);
        run_sized(
            &context,
            &mut landing,
            vec![],
            window_with_room_for_two_rows,
        );
        landing.update(Seconds(1.0 / 60.0), 4);
        let first = &landing.challenges[0].preview;
        let last = &landing
            .examples_by_category
            .last()
            .unwrap()
            .last()
            .unwrap()
            .preview;
        assert!(first.on_screen && first.time > Milliseconds::ZERO);
        assert!(!last.on_screen && last.time == Milliseconds::ZERO);
    }

    #[test]
    fn follows_the_theme() {
        let screen = vec2(1280.0, 800.0);
        for theme in [Theme::Dark, Theme::Light] {
            let context = egui::Context::default();
            let mut landing = LandingScreen::new(false);
            let library = &mut Library::default();
            let (output, _) = run_at(&context, &mut landing, library, vec![], screen, 0.0, theme);
            let background = Colors::of(theme).background;
            assert!(output.shapes.iter().any(|clipped| matches!(
                &clipped.shape,
                Shape::Rect(rect) if rect.fill == background
            )));
        }
    }

    #[test]
    fn still_previews_are_drawn_again_when_the_theme_changes() {
        let context = egui::Context::default();
        let mut landing = LandingScreen::new(false);
        landing.challenges[0].preview.mode = PreviewMode::Still;
        for theme in [Theme::Dark, Theme::Light] {
            run_at(
                &context,
                &mut landing,
                &mut Library::default(),
                vec![],
                vec2(1280.0, 800.0),
                0.0,
                theme,
            );
            let preview = &landing.challenges[0].preview;
            assert_eq!(preview.still_drawing.as_ref().unwrap().theme, theme);
        }
    }

    #[test]
    fn live_previews_are_hidden_while_warming_up_and_then_fade_in() {
        let context = egui::Context::default();
        let mut landing = LandingScreen::new(false);
        let screen = vec2(1280.0, 800.0);
        let neuron_opacities = |output: &egui::FullOutput| -> Vec<u8> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    Shape::Circle(circle) if circle.stroke.is_empty() => Some(circle.fill.a()),
                    _ => None,
                })
                .collect()
        };
        let mut frame = 0;
        let mut next_frame = |landing: &mut LandingScreen| {
            landing.update(Seconds(1.0 / 60.0), 4);
            frame += 1;
            run_at(
                &context,
                landing,
                &mut Library::default(),
                vec![],
                screen,
                frame as f64 / 60.0,
                Theme::Dark,
            )
            .0
        };

        let output = next_frame(&mut landing);
        assert!(neuron_opacities(&output).is_empty());
        while !landing.challenges[0].preview.warmed_up() {
            let output = next_frame(&mut landing);
            assert!(neuron_opacities(&output).is_empty());
        }
        let fade_frames = (PREVIEW_FADE_IN * Hertz(60.0)) as usize;
        let mut output = next_frame(&mut landing);
        for _ in 0..fade_frames / 2 {
            output = next_frame(&mut landing);
        }
        let halfway_through_fade = neuron_opacities(&output);
        assert!(
            halfway_through_fade.iter().any(|&a| 0 < a && a < 255),
            "{halfway_through_fade:?}"
        );
        for _ in 0..fade_frames {
            output = next_frame(&mut landing);
        }
        let shown = neuron_opacities(&output);
        assert!(!shown.is_empty() && shown.iter().all(|&a| a == 255));
    }
    #[test]
    fn your_simulations_come_first_with_the_newest_after_the_new_card() {
        let context = egui::Context::default();
        let mut library = library_with(&["Older", "Newer"]);
        let mut landing = LandingScreen::new(false);
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        let position = |text| text_position(&output, text).unwrap();
        assert!(position(YOUR_SIMULATIONS).y < position("Getting started").y);
        let row = ["New simulation", "Newer", "Older"].map(position);
        assert!(row.iter().all(|card| card.y == row[0].y));
        assert!(row[0].x < row[1].x && row[1].x < row[2].x, "{row:?}");
    }

    #[test]
    fn the_new_card_starts_an_empty_simulation() {
        let context = egui::Context::default();
        let mut library = Library::default();
        let mut landing = LandingScreen::new(false);
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        let primary = PointerButton::Primary;
        let (_, choice) = click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            "New simulation",
            primary,
        );
        assert!(matches!(choice, Some(LandingChoice::NewSimulation)));
    }

    #[test]
    fn clicking_a_saved_simulation_opens_it() {
        let context = egui::Context::default();
        let mut library = library_with(&["Mine"]);
        let id = library.simulations()[0].id.clone();
        let mut landing = LandingScreen::new(false);
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        run_previews(&mut landing);
        let primary = PointerButton::Primary;
        let (_, choice) = click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            "Mine",
            primary,
        );
        let Some(LandingChoice::Saved {
            id: opened,
            world,
            time,
            speed,
        }) = choice
        else {
            panic!("clicking the card did not open the saved simulation");
        };
        assert_eq!(opened, id);
        assert_eq!(time, Milliseconds(1000.0));
        assert_eq!(speed, SAVED_SPEED);
        let saved = &library.simulations()[0];
        let opened = as_saved(&world, time, speed);
        assert_eq!(
            crate::serialization::with_details(&opened, &saved.name, &saved.description),
            Some(saved.bytes.clone()),
            "the simulation did not open as it was saved"
        );
    }

    #[test]
    fn cards_follow_the_library() {
        let context = egui::Context::default();
        let mut library = library_with(&["Mine", "Other"]);
        let mut landing = LandingScreen::new(false);
        run_with(&context, &mut landing, &mut library, vec![]);
        let id = library.simulations()[0].id.clone();
        library.edit_details(&id, "Renamed", "");
        let other = library.simulations()[1].id.clone();
        library.delete(&other);
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        assert!(text_position(&output, "Renamed").is_some());
        assert!(text_position(&output, "Other").is_none());
        assert_eq!(landing.saved.len(), 1);
    }

    #[test]
    fn deleting_asks_first_and_escape_only_closes_the_question() {
        let context = egui::Context::default();
        let mut library = library_with(&["Mine"]);
        let mut landing = LandingScreen::new(true);
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        let secondary = PointerButton::Secondary;
        let primary = PointerButton::Primary;
        click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            "Mine",
            secondary,
        );
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            "Delete…",
            primary,
        );
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        assert!(text_position(&output, "Delete “Mine”?").is_some());

        let (_, choice) = run_with(&context, &mut landing, &mut library, vec![escape()]);
        assert!(choice.is_none());
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        assert!(text_position(&output, "Delete “Mine”?").is_none());
        assert_eq!(library.simulations().len(), 1);

        click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            "Mine",
            secondary,
        );
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            "Delete…",
            primary,
        );
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            "Delete",
            primary,
        );
        assert!(library.simulations().is_empty());
    }

    #[test]
    fn renaming_from_the_card_menu() {
        let context = egui::Context::default();
        let mut library = library_with(&["Mine"]);
        let mut landing = LandingScreen::new(false);
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            "Mine",
            PointerButton::Secondary,
        );
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            "Rename…",
            PointerButton::Primary,
        );
        run_with(&context, &mut landing, &mut library, vec![]);
        let typed = vec![Event::Text(" too".to_owned())];
        run_with(&context, &mut landing, &mut library, typed);
        let enter = Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        run_with(&context, &mut landing, &mut library, vec![enter]);
        assert_eq!(library.simulations()[0].name, "Mine too");
        assert!(!landing.dialogs.is_open());
    }

    fn texts(output: &egui::FullOutput) -> Vec<String> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                Shape::Text(shape) => Some(shape.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn describing_from_the_card_menu_shows_the_description_instead_of_the_date() {
        let context = egui::Context::default();
        let mut library = library_with(&["Mine"]);
        let mut landing = LandingScreen::new(false);
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        assert!(texts(&output)
            .iter()
            .any(|text| text.starts_with("Today at")));
        let primary = PointerButton::Primary;
        let secondary = PointerButton::Secondary;
        click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            "Mine",
            secondary,
        );
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            "Rename…",
            primary,
        );
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        let label = text_position(&output, "Description").expect("no description field");
        click(
            &context,
            &mut landing,
            &mut library,
            label + vec2(10.0, 35.0),
            primary,
        );
        let typed = vec![Event::Text("Leaks slowly.".to_owned())];
        run_with(&context, &mut landing, &mut library, typed);
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            "Save",
            primary,
        );

        let saved = &library.simulations()[0];
        assert_eq!(
            (saved.name.as_str(), saved.description.as_str()),
            ("Mine", "Leaks slowly.")
        );
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        assert!(text_position(&output, "Leaks slowly.").is_some());
        assert!(!texts(&output)
            .iter()
            .any(|text| text.starts_with("Today at")));
    }

    #[test]
    fn a_file_too_new_to_name_its_neuronify_still_says_it_needs_a_newer_one() {
        let context = egui::Context::default();
        let mut library = Library::default();
        let mut future = b"neuronify".to_vec();
        future.extend_from_slice(&(crate::serialization::CONTAINER_VERSION + 1).to_le_bytes());
        library.create("Future", "", future);
        let mut landing = LandingScreen::new(false);
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        assert!(text_position(&output, "Future").is_some());
        assert!(text_position(&output, "Needs a newer Neuronify").is_some());
    }

    #[test]
    fn a_simulation_from_a_newer_neuronify_shows_its_details_and_explains_why_it_does_not_open() {
        let context = egui::Context::default();
        let mut library = Library::default();
        let newer = include_bytes!("../tests/save_files/from_a_newer_neuronify.neuronify");
        let meta = crate::serialization::meta(newer).unwrap();
        library.create(&meta.name, &meta.description, newer.to_vec());
        let mut landing = LandingScreen::new(false);
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        assert!(text_position(&output, "Grid cells").is_some());
        assert!(text_position(&output, &meta.description).is_some());
        assert!(text_position(&output, "Needs a newer Neuronify (at least 9.0.0)").is_some());

        let (_, choice) = click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            "Grid cells",
            PointerButton::Primary,
        );
        assert!(choice.is_none());
        run_with(&context, &mut landing, &mut library, vec![]);
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        assert!(texts(&output)
            .iter()
            .any(|text| text.contains("Neuronify 9.0.0")));
        assert!(landing.dialogs.is_open());
    }

    #[test]
    fn a_phone_screen_fits_six_cards_in_two_columns() {
        let context = egui::Context::default();
        let names = ["One", "Two", "Three", "Four", "Five", "Six", "Seven"];
        let mut library = library_with(&names);
        let mut landing = LandingScreen::new(false);
        run_with(&context, &mut landing, &mut library, vec![]);
        let longest_date = NaiveDate::from_ymd_opt(2025, 12, 31)
            .unwrap()
            .and_hms_opt(23, 59, 0)
            .unwrap()
            .and_local_timezone(Local)
            .unwrap()
            .to_utc();
        for card in &mut landing.saved {
            card.modified = longest_date;
        }
        let phone = PHONE_SCREEN;
        let (output, _) = run_at(
            &context,
            &mut landing,
            &mut library,
            vec![],
            phone,
            0.0,
            Theme::Dark,
        );
        let mut cards = card_rects(&output);
        cards.sort_by(|a, b| {
            a.top()
                .total_cmp(&b.top())
                .then(a.left().total_cmp(&b.left()))
        });
        let first_six = &cards[..6];
        assert!(
            first_six.iter().all(|card| card.bottom() <= phone.y),
            "{first_six:?}"
        );
        for row in first_six.chunks(2) {
            assert_eq!(row[0].top(), row[1].top());
            assert!(row[0].right() < row[1].left());
        }

        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        let shown = names
            .iter()
            .filter(|name| text_position(&output, name).is_some())
            .count();
        assert_eq!(shown, CARDS_PER_SECTION - 2);
        assert!(text_position(&output, "See all").is_some());
    }

    #[test]
    fn see_all_opens_the_whole_category_on_a_page_of_its_own() {
        let context = egui::Context::default();
        let mut library = Library::default();
        let mut landing = LandingScreen::new(true);
        let category = EXAMPLE_CATEGORIES
            .iter()
            .position(|category| category.name == "Getting started")
            .unwrap();
        let names: Vec<&str> = EXAMPLE_CATEGORIES[category]
            .examples
            .iter()
            .map(|example| example.name)
            .collect();
        let last = *names.last().unwrap();
        let shown = |output: &egui::FullOutput| {
            names
                .iter()
                .filter(|name| text_position(output, name).is_some())
                .count()
        };
        let last_preview_runs = |landing: &LandingScreen| {
            landing.examples_by_category[category][names.len() - 1]
                .preview
                .on_screen
        };
        let primary = PointerButton::Primary;

        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        assert_eq!(shown(&output), CARDS_PER_SECTION - 1);
        let (_, choice) = click(
            &context,
            &mut landing,
            &mut library,
            see_all_of(&output, "Getting started"),
            primary,
        );
        assert!(choice.is_none());
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        assert_eq!(shown(&output), names.len());
        assert!(text_position(&output, "Neurons").is_none());
        assert!(last_preview_runs(&landing));

        let (_, choice) = run_with(&context, &mut landing, &mut library, vec![escape()]);
        assert!(choice.is_none());
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        assert_eq!(shown(&output), CARDS_PER_SECTION - 1);
        assert!(!last_preview_runs(&landing));

        click(
            &context,
            &mut landing,
            &mut library,
            see_all_of(&output, "Getting started"),
            primary,
        );
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            "Back",
            primary,
        );
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        assert!(text_position(&output, "Neurons").is_some());

        click(
            &context,
            &mut landing,
            &mut library,
            see_all_of(&output, "Getting started"),
            primary,
        );
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        let (_, choice) = click_text(&context, &mut landing, &mut library, &output, last, primary);
        let Some(LandingChoice::Example { name, .. }) = choice else {
            panic!("clicking a card on the page did not open its example");
        };
        assert_eq!(name, last);
    }

    #[test]
    fn the_last_card_shows_the_next_example_and_opens_the_whole_category() {
        let context = egui::Context::default();
        let mut library = Library::default();
        let mut landing = LandingScreen::new(false);
        let category = EXAMPLE_CATEGORIES
            .iter()
            .position(|category| category.name == "Getting started")
            .unwrap();
        let examples = EXAMPLE_CATEGORIES[category].examples;
        let first_hidden = CARDS_PER_SECTION - 1;
        let more = format!("{} more", examples.len() - first_hidden);

        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        assert!(text_position(&output, examples[first_hidden].name).is_none());
        assert!(
            landing.examples_by_category[category][first_hidden]
                .preview
                .on_screen
        );
        let primary = PointerButton::Primary;
        let (_, choice) = click_text(
            &context,
            &mut landing,
            &mut library,
            &output,
            &more,
            primary,
        );
        assert!(choice.is_none());
        let (output, _) = run_with(&context, &mut landing, &mut library, vec![]);
        assert!(examples
            .iter()
            .all(|example| text_position(&output, example.name).is_some()));
        assert!(text_position(&output, &more).is_none());
    }

    #[test]
    fn a_phone_shows_each_category_as_one_folder_after_your_simulations() {
        let context = egui::Context::default();
        let mut library = Library::default();
        let mut landing = LandingScreen::new(false);
        let output = run_on_a_phone(&context, &mut landing, &mut library);
        let yours = text_position(&output, YOUR_SIMULATIONS).unwrap();
        let examples = text_position(&output, EXAMPLES).unwrap();
        assert!(yours.y < examples.y);
        for (category, cards) in EXAMPLE_CATEGORIES.iter().zip(&landing.examples_by_category) {
            let folder = text_position(&output, category.name)
                .unwrap_or_else(|| panic!("no folder for {}", category.name));
            assert!(folder.y > examples.y);
            assert!(text_position(&output, &simulations(cards.len())).is_some());
            assert!(cards[0].preview.on_screen, "{}", category.name);
            assert!(
                cards[1..].iter().all(|card| !card.preview.on_screen),
                "{}",
                category.name
            );
        }
        let examples_shown = EXAMPLE_CATEGORIES
            .iter()
            .flat_map(|category| category.examples)
            .filter(|example| text_position(&output, example.name).is_some())
            .count();
        assert_eq!(examples_shown, 0);
        assert!(text_position(&output, "See all").is_none());
    }

    #[test]
    fn on_a_phone_every_folder_starts_within_two_screens() {
        let context = egui::Context::default();
        let mut library = Library::default();
        let mut landing = LandingScreen::new(false);
        let output = run_on_a_phone(&context, &mut landing, &mut library);
        for category in EXAMPLE_CATEGORIES {
            let folder = text_position(&output, category.name).unwrap();
            assert!(folder.y < 2.0 * PHONE_SCREEN.y, "{}", category.name);
        }
    }

    #[test]
    fn tapping_a_folder_opens_its_category_and_back_returns_to_the_folders() {
        let context = egui::Context::default();
        let mut library = Library::default();
        let mut landing = LandingScreen::new(false);
        let category = EXAMPLE_CATEGORIES
            .iter()
            .find(|category| category.name == "Memory")
            .unwrap();

        let output = run_on_a_phone(&context, &mut landing, &mut library);
        let (_, choice) =
            tap_text_on_a_phone(&context, &mut landing, &mut library, &output, "Memory");
        assert!(choice.is_none());
        let output = run_on_a_phone(&context, &mut landing, &mut library);
        assert!(category
            .examples
            .iter()
            .all(|example| text_position(&output, example.name).is_some()));
        assert!(text_position(&output, EXAMPLES).is_none());

        tap_text_on_a_phone(&context, &mut landing, &mut library, &output, "Back");
        let output = run_on_a_phone(&context, &mut landing, &mut library);
        assert!(text_position(&output, EXAMPLES).is_some());
    }

    #[test]
    fn edited_times_read_like_a_list_of_notes() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 28).unwrap();
        let at = |date: NaiveDate| date.and_hms_opt(9, 5, 0).unwrap();
        assert_eq!(edited(at(today), today), "Today at 09:05");
        assert_eq!(
            edited(at(today.pred_opt().unwrap()), today),
            "Yesterday at 09:05"
        );
        let earlier = NaiveDate::from_ymd_opt(2026, 3, 4).unwrap();
        assert_eq!(edited(at(earlier), today), "4 March");
        let last_year = NaiveDate::from_ymd_opt(2025, 12, 31).unwrap();
        assert_eq!(edited(at(last_year), today), "31 December 2025");
    }
}
