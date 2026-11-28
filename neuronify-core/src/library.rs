#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(not(target_arch = "wasm32"))]
mod folder;

use chrono::{DateTime, Utc};

use crate::components::Seconds;
use crate::serialization::{self, Meta, LONGEST_DESCRIPTION};

#[cfg(target_arch = "wasm32")]
use browser::Store;
#[cfg(not(target_arch = "wasm32"))]
pub use folder::data_directory;
#[cfg(not(target_arch = "wasm32"))]
use folder::Store;

pub const UNTITLED: &str = "Untitled";
const AUTOSAVE_DELAY: Seconds = Seconds(1.5);
const LONGEST_NAME: usize = 50;

#[derive(Clone, Debug, PartialEq)]
pub struct SavedSimulation {
    pub id: String,
    pub name: String,
    pub description: String,
    pub modified: DateTime<Utc>,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shelf {
    #[default]
    Simulations,
    Solutions,
    Challenges,
}

impl Shelf {
    pub fn folder(self) -> &'static str {
        match self {
            Shelf::Simulations => "simulations",
            Shelf::Solutions => "challenges/solutions",
            Shelf::Challenges => "challenges/own",
        }
    }

    pub fn database(self) -> &'static str {
        match self {
            Shelf::Simulations => "neuronify",
            Shelf::Solutions => "neuronify-solutions",
            Shelf::Challenges => "neuronify-own-challenges",
        }
    }

    pub fn backup_prefix(self) -> &'static str {
        match self {
            Shelf::Simulations => "neuronify-unsaved-",
            Shelf::Solutions => "neuronify-solution-unsaved-",
            Shelf::Challenges => "neuronify-challenge-unsaved-",
        }
    }
}

#[derive(Default)]
pub struct Library {
    simulations: Vec<SavedSimulation>,
    store: Option<Store>,
    revision: u64,
    problems: Vec<String>,
    shelf: Shelf,
}

impl Library {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open(shelf: Shelf) -> Library {
        let Some(store) = Store::in_data_directory(shelf) else {
            log::error!("Found no folder to save simulations in");
            return Library {
                shelf,
                ..Default::default()
            };
        };
        Library::in_folder(store, shelf)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn in_folder(mut store: Store, shelf: Shelf) -> Library {
        let read = store.read_all();
        let mut library = Library {
            store: Some(store),
            shelf,
            ..Default::default()
        };
        for simulation in read {
            library.add_read(simulation);
        }
        library.sort();
        library
    }

    #[cfg(target_arch = "wasm32")]
    pub fn open(shelf: Shelf) -> Library {
        Library {
            store: Some(Store::open(shelf)),
            shelf,
            ..Default::default()
        }
    }

    pub fn shelf(&self) -> Shelf {
        self.shelf
    }

    pub fn poll(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if let Some(loaded) = self.store.as_mut().and_then(Store::take_loaded) {
            for simulation in loaded {
                if self.get(&simulation.id).is_none() {
                    self.add_read(simulation);
                }
            }
            self.changed();
            let unsaved = self.store.as_ref().map(Store::backups).unwrap_or_default();
            for simulation in unsaved {
                self.save(simulation);
            }
        }
    }

    pub fn simulations(&self) -> &[SavedSimulation] {
        &self.simulations
    }

    pub fn get(&self, id: &str) -> Option<&SavedSimulation> {
        self.simulations
            .iter()
            .find(|simulation| simulation.id == id)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn create(&mut self, name: &str, description: &str, bytes: Vec<u8>) -> String {
        let id = new_id();
        self.save(SavedSimulation {
            id: id.clone(),
            name: name.to_owned(),
            description: description.to_owned(),
            modified: Utc::now(),
            bytes,
        });
        id
    }

    pub fn save(&mut self, simulation: SavedSimulation) {
        let index = match self.simulations.iter().position(|s| s.id == simulation.id) {
            Some(index) => {
                let saved = &mut self.simulations[index];
                saved.bytes = with_details(simulation.bytes, &saved.name, &saved.description);
                saved.modified = simulation.modified;
                index
            }
            None => {
                let name = self.unique_name(&simulation.name, None);
                let description = bounded_description(&simulation.description);
                let bytes = with_details(simulation.bytes, &name, &description);
                self.simulations.push(SavedSimulation {
                    name,
                    description,
                    bytes,
                    ..simulation
                });
                self.simulations.len() - 1
            }
        };
        if let Some(store) = &mut self.store {
            if let Err(problem) = store.write(&self.simulations[index]) {
                self.problems.push(problem);
            }
        }
        self.changed();
    }

    pub fn take_problem(&mut self) -> Option<String> {
        (!self.problems.is_empty()).then(|| self.problems.remove(0))
    }

    #[cfg(target_arch = "wasm32")]
    pub fn back_up(&self, simulation: &SavedSimulation) {
        if let Some(store) = &self.store {
            store.back_up(simulation);
        }
    }

    pub fn edit_details(&mut self, id: &str, name: &str, description: &str) {
        let Some(index) = self.simulations.iter().position(|s| s.id == id) else {
            return;
        };
        let name = match name.trim() {
            "" => self.simulations[index].name.clone(),
            name => self.unique_name(name, Some(id)),
        };
        let description = bounded_description(description);
        let simulation = &mut self.simulations[index];
        if simulation.name == name && simulation.description == description {
            return;
        }
        let old = simulation.clone();
        simulation.bytes = with_details(std::mem::take(&mut simulation.bytes), &name, &description);
        simulation.name = name;
        simulation.description = description;
        if let Some(store) = &mut self.store {
            if let Err(problem) = store.rename(&old.name, simulation) {
                *simulation = old;
                self.problems.push(problem);
            }
        }
        self.changed();
    }

    pub fn delete(&mut self, id: &str) {
        let Some(index) = self.simulations.iter().position(|s| s.id == id) else {
            return;
        };
        let simulation = self.simulations.remove(index);
        if let Some(store) = &mut self.store {
            store.delete(&simulation);
        }
        self.changed();
    }

    fn add_read(&mut self, simulation: SavedSimulation) {
        let simulation = match serialization::meta(&simulation.bytes) {
            Some(meta) => SavedSimulation {
                name: match meta.name.trim() {
                    "" => simulation.name,
                    _ => meta.name,
                },
                description: bounded_description(&meta.description),
                ..simulation
            },
            None => simulation,
        };
        let name = self.unique_name(&simulation.name, None);
        self.simulations
            .push(SavedSimulation { name, ..simulation });
    }

    fn changed(&mut self) {
        self.sort();
        self.revision += 1;
        #[cfg(target_arch = "wasm32")]
        if self.shelf == Shelf::Simulations {
            browser::remember_count(self.simulations.len());
        }
    }

    fn sort(&mut self) {
        self.simulations
            .sort_by(|a, b| b.modified.cmp(&a.modified).then(a.name.cmp(&b.name)));
    }

    fn unique_name(&self, wanted: &str, renamed: Option<&str>) -> String {
        let wanted: String = match wanted.trim() {
            "" => UNTITLED,
            trimmed => trimmed,
        }
        .chars()
        .take(LONGEST_NAME)
        .collect();
        let wanted = wanted.trim_end();
        let taken = |name: &str| {
            self.simulations.iter().any(|simulation| {
                Some(simulation.id.as_str()) != renamed
                    && simulation.name.to_lowercase() == name.to_lowercase()
            })
        };
        let mut name = wanted.to_owned();
        let mut number = 1;
        while taken(&name) {
            number += 1;
            name = format!("{wanted} {number}");
        }
        name
    }
}

fn with_details(bytes: Vec<u8>, name: &str, description: &str) -> Vec<u8> {
    serialization::with_details(&bytes, name, description).unwrap_or(bytes)
}

fn bounded_description(description: &str) -> String {
    description
        .trim()
        .chars()
        .take(LONGEST_DESCRIPTION)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

fn new_id() -> String {
    format!("{:016x}", rand::random::<u64>())
}

pub struct Autosave {
    id: String,
    name: String,
    description: String,
    last_edit: Option<Seconds>,
}

impl Autosave {
    pub fn copy_of(name: &str, description: &str) -> Autosave {
        Autosave {
            id: new_id(),
            name: name.to_owned(),
            description: description.to_owned(),
            last_edit: None,
        }
    }

    pub fn saved(library: &Library, id: String) -> Autosave {
        let (name, description) = match library.get(&id) {
            Some(simulation) => (simulation.name.clone(), simulation.description.clone()),
            None => (UNTITLED.to_owned(), String::new()),
        };
        Autosave {
            id,
            name,
            description,
            last_edit: None,
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn meta(&self, library: &Library, app: &str) -> Meta {
        let (name, description) = match library.get(&self.id) {
            Some(simulation) => (&simulation.name, &simulation.description),
            None => (&self.name, &self.description),
        };
        Meta {
            name: name.clone(),
            description: description.clone(),
            app: app.to_owned(),
        }
    }

    pub fn edited(&mut self, now: Seconds) {
        self.last_edit = Some(now);
    }

    pub fn is_in(&self, library: &Library) -> bool {
        library.get(&self.id).is_some()
    }

    pub fn has_unsaved_edits(&self) -> bool {
        self.last_edit.is_some()
    }

    pub fn is_due(&self, now: Seconds) -> bool {
        self.last_edit
            .is_some_and(|edited| now - edited >= AUTOSAVE_DELAY)
    }

    pub fn save(&mut self, library: &mut Library, bytes: Vec<u8>) {
        self.last_edit = None;
        library.save(self.simulation(bytes));
    }

    #[cfg(target_arch = "wasm32")]
    pub fn back_up(&self, library: &Library, bytes: Vec<u8>) {
        library.back_up(&self.simulation(bytes));
    }

    fn simulation(&self, bytes: Vec<u8>) -> SavedSimulation {
        SavedSimulation {
            id: self.id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            modified: Utc::now(),
            bytes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_unique_regardless_of_case() {
        let mut library = Library::default();
        let first = library.create("Leaky", "", vec![]);
        let second = library.create("leaky", "", vec![]);
        let third = library.create("Leaky", "", vec![]);
        let names: Vec<&str> = [&first, &second, &third]
            .map(|id| library.get(id).unwrap().name.as_str())
            .to_vec();
        assert_eq!(names, ["Leaky", "leaky 2", "Leaky 3"]);
    }

    #[test]
    fn renaming_keeps_names_unique_and_ignores_blank_names() {
        let mut library = Library::default();
        library.create("Leaky", "", vec![]);
        let other = library.create("Circuit", "", vec![]);
        library.edit_details(&other, "Leaky", "");
        assert_eq!(library.get(&other).unwrap().name, "Leaky 2");
        library.edit_details(&other, "  ", "");
        assert_eq!(library.get(&other).unwrap().name, "Leaky 2");
        library.edit_details(&other, "Leaky 2", "");
        assert_eq!(library.get(&other).unwrap().name, "Leaky 2");
    }

    #[test]
    fn newest_first() {
        let mut library = Library::default();
        let older = library.create("Older", "", vec![]);
        let newer = library.create("Newer", "", vec![]);
        for simulation in &mut library.simulations {
            simulation.modified = DateTime::UNIX_EPOCH;
            if simulation.id == newer {
                simulation.modified += chrono::Duration::days(1);
            }
        }
        library.sort();
        let order = |library: &Library| -> Vec<String> {
            library.simulations().iter().map(|s| s.id.clone()).collect()
        };
        assert_eq!(order(&library), [newer.clone(), older.clone()]);
        Autosave::saved(&library, older.clone()).save(&mut library, vec![1]);
        assert_eq!(order(&library), [older, newer]);
    }

    #[test]
    fn every_change_bumps_the_revision() {
        let mut library = Library::default();
        let id = library.create("Leaky", "", vec![]);
        Autosave::saved(&library, id.clone()).save(&mut library, vec![1]);
        library.edit_details(&id, "Renamed", "");
        library.delete(&id);
        assert_eq!(library.revision(), 4);
        assert!(library.simulations().is_empty());
    }

    #[test]
    fn saving_updates_a_known_simulation_or_adds_it_under_a_unique_name() {
        let mut library = Library::default();
        let id = library.create("Leaky", "", vec![1]);
        let simulation = |id: &str, bytes: Vec<u8>| SavedSimulation {
            id: id.to_owned(),
            name: "Leaky".to_owned(),
            description: String::new(),
            modified: Utc::now(),
            bytes,
        };
        library.save(simulation(&id, vec![2]));
        library.save(simulation("unsaved", vec![3]));
        let saved = |id: &str| {
            let simulation = library.get(id).unwrap();
            (simulation.name.as_str(), &simulation.bytes[..])
        };
        assert_eq!(saved(&id), ("Leaky", &[2][..]));
        assert_eq!(saved("unsaved"), ("Leaky 2", &[3][..]));
    }

    #[test]
    fn a_copy_is_saved_on_its_first_edit_and_updated_after_that() {
        let mut library = Library::default();
        let mut autosave = Autosave::copy_of("Leaky", "");
        assert!(!autosave.is_due(Seconds(10.0)));

        autosave.edited(Seconds(1.0));
        assert!(!autosave.is_due(Seconds(2.0)));
        assert!(autosave.is_due(Seconds(2.5)));
        autosave.save(&mut library, vec![1]);
        assert!(!autosave.has_unsaved_edits());
        let id = autosave.id.clone();
        assert_eq!(library.get(&id).unwrap().name, "Leaky");

        autosave.edited(Seconds(3.0));
        autosave.save(&mut library, vec![2]);
        assert_eq!(library.simulations().len(), 1);
        assert_eq!(library.get(&id).unwrap().bytes, [2]);
    }

    #[test]
    fn a_copy_is_in_the_library_only_once_it_has_been_saved() {
        let mut library = Library::default();
        let mut copy = Autosave::copy_of("Leaky", "");
        assert!(!copy.is_in(&library));

        copy.edited(Seconds(0.0));
        copy.save(&mut library, vec![1]);

        assert!(copy.is_in(&library));
    }

    #[test]
    fn a_deleted_simulation_comes_back_when_edited_again() {
        let mut library = Library::default();
        let id = library.create("Leaky", "", vec![1]);
        let mut autosave = Autosave::saved(&library, id.clone());
        library.delete(&id);

        autosave.edited(Seconds(0.0));
        autosave.save(&mut library, vec![2]);
        let restored = library.get(&id).unwrap();
        assert_eq!(
            (restored.name.as_str(), &restored.bytes[..]),
            ("Leaky", &[2][..])
        );
    }

    fn file(name: &str, description: &str) -> Vec<u8> {
        let meta = Meta {
            name: name.to_owned(),
            description: description.to_owned(),
            app: "2.0.0".to_owned(),
        };
        serialization::save(
            &hecs::World::new(),
            crate::components::Milliseconds::ZERO,
            crate::constants::DEFAULT_SPEED,
            &meta,
        )
        .unwrap()
    }

    fn read(name: &str, bytes: Vec<u8>) -> SavedSimulation {
        SavedSimulation {
            id: new_id(),
            name: name.to_owned(),
            description: String::new(),
            modified: Utc::now(),
            bytes,
        }
    }

    fn details(bytes: &[u8]) -> (String, String) {
        let meta = serialization::meta(bytes).unwrap();
        (meta.name, meta.description)
    }

    #[test]
    fn the_name_and_description_in_a_file_win_over_the_name_it_was_stored_under() {
        let mut library = Library::default();
        library.add_read(read("leaky (1)", file("Leaky", "Leaks.")));
        library.add_read(read("Old file", vec![1, 2, 3]));
        library.add_read(read("Example copy", file(" ", "Has no name.")));
        let details: Vec<(&str, &str)> = library
            .simulations()
            .iter()
            .map(|s| (s.name.as_str(), s.description.as_str()))
            .collect();
        assert_eq!(
            details,
            [
                ("Leaky", "Leaks."),
                ("Old file", ""),
                ("Example copy", "Has no name.")
            ]
        );
    }

    #[test]
    fn two_files_with_the_same_name_are_told_apart() {
        let mut library = Library::default();
        library.add_read(read("a", file("Leaky", "")));
        library.add_read(read("b", file("Leaky", "")));
        let names: Vec<&str> = library
            .simulations()
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(names, ["Leaky", "Leaky 2"]);
    }

    #[test]
    fn saving_writes_the_name_the_library_gave_into_the_file() {
        let mut library = Library::default();
        library.create("Leaky", "", file("Leaky", ""));
        let second = library.create("Leaky", "Leaks.", file("Leaky", "Leaks."));
        let saved = library.get(&second).unwrap();
        assert_eq!(saved.name, "Leaky 2");
        assert_eq!(
            details(&saved.bytes),
            ("Leaky 2".to_owned(), "Leaks.".to_owned())
        );
        assert_eq!(serialization::meta(&saved.bytes).unwrap().app, "2.0.0");
    }

    #[test]
    fn editing_the_details_rewrites_the_file() {
        let mut library = Library::default();
        let id = library.create("Leaky", "", file("Leaky", ""));
        library.edit_details(&id, "Renamed", "  Leaks slowly.  ");
        let edited = library.get(&id).unwrap();
        assert_eq!(edited.description, "Leaks slowly.");
        assert_eq!(
            details(&edited.bytes),
            ("Renamed".to_owned(), "Leaks slowly.".to_owned())
        );
    }

    #[test]
    fn a_blank_name_keeps_the_name_but_takes_the_description() {
        let mut library = Library::default();
        let id = library.create("Leaky", "", file("Leaky", ""));
        library.edit_details(&id, " ", "Leaks.");
        let edited = library.get(&id).unwrap();
        assert_eq!(
            (edited.name.as_str(), edited.description.as_str()),
            ("Leaky", "Leaks.")
        );
    }

    #[test]
    fn descriptions_are_bounded() {
        let mut library = Library::default();
        let id = library.create("Leaky", "", file("Leaky", ""));
        library.edit_details(&id, "Leaky", &"a".repeat(2 * LONGEST_DESCRIPTION));
        assert_eq!(
            library.get(&id).unwrap().description.len(),
            LONGEST_DESCRIPTION
        );
    }

    #[test]
    fn autosaves_keep_the_details_given_in_the_library() {
        let mut library = Library::default();
        let mut autosave = Autosave::copy_of("1. Spikes", "Press the touch sensor.");
        autosave.edited(Seconds(0.0));
        autosave.save(&mut library, file("1. Spikes", "Press the touch sensor."));
        let id = autosave.id.clone();
        assert_eq!(
            library.get(&id).unwrap().description,
            "Press the touch sensor."
        );

        library.edit_details(&id, "My spikes", "Mine now.");
        let meta = autosave.meta(&library, "2.1.0");
        assert_eq!(
            (
                meta.name.as_str(),
                meta.description.as_str(),
                meta.app.as_str()
            ),
            ("My spikes", "Mine now.", "2.1.0")
        );
        autosave.edited(Seconds(1.0));
        autosave.save(&mut library, file("1. Spikes", "Press the touch sensor."));
        assert_eq!(
            details(&library.get(&id).unwrap().bytes),
            ("My spikes".to_owned(), "Mine now.".to_owned())
        );
    }
}
