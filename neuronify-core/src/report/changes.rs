use hecs::{Entity, EntityBuilder, EntityRef, World};

use crate::components::{Cable, Connection, Label, Milliseconds, Position, SpatialDynamics};
use crate::editor::{copy_edited, keep_simulated};
use crate::examples::Example;
use crate::note::Annotation;
use crate::serialization::{LoadError, Meta};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    Note,
    Label,
    Description,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextChange {
    Edited {
        text: Text,
        before: String,
        after: String,
    },
    Added {
        text: Text,
        after: String,
    },
    Removed {
        text: Text,
        before: String,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub added: usize,
    pub removed: usize,
    pub moved: usize,
    pub edited: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub texts: Vec<TextChange>,
    pub elements: Counts,
    pub wiring: usize,
    pub settings: usize,
}

enum Part {
    Element,
    Wiring,
    Setting,
}

impl Changes {
    pub fn of_copy(
        example: &Example,
        world: &World,
        description: &str,
    ) -> Result<Changes, LoadError> {
        let mut changes = Changes::between(&example.spawn()?, world);
        changes.texts.extend(text_change(
            Text::Description,
            Some(example.description),
            Some(description),
        ));
        Ok(changes)
    }

    pub fn between(original: &World, current: &World) -> Changes {
        let mut changes = Changes::default();
        for now in current.iter() {
            match original.entity(now.entity()) {
                Ok(before) => changes.compare(before, now),
                Err(_) => changes.add(now),
            }
        }
        for before in original.iter() {
            if !current.contains(before.entity()) {
                changes.remove(before);
            }
        }
        changes
    }

    pub fn beyond_text(&self) -> bool {
        self.elements != Counts::default() || self.wiring > 0 || self.settings > 0
    }

    fn compare(&mut self, before: EntityRef, now: EntityRef) {
        self.texts.extend(text_change(
            Text::Note,
            note(before).as_deref(),
            note(now).as_deref(),
        ));
        self.texts.extend(text_change(
            Text::Label,
            label(before).as_deref(),
            label(now).as_deref(),
        ));
        let part = part(now);
        if matches!(part, Part::Element) && position(before) != position(now) {
            self.elements.moved += 1;
        }
        let mut edits_before = copy_edited(before);
        keep_simulated(now, &mut edits_before);
        if design(edits_before, now.entity()) == design(copy_edited(now), now.entity()) {
            return;
        }
        match part {
            Part::Element => self.elements.edited += 1,
            Part::Wiring => self.wiring += 1,
            Part::Setting => self.settings += 1,
        }
    }

    fn add(&mut self, now: EntityRef) {
        if !editable(now) {
            return;
        }
        if let Some(after) = note(now) {
            self.texts.push(TextChange::Added {
                text: Text::Note,
                after,
            });
            return;
        }
        match part(now) {
            Part::Element => self.elements.added += 1,
            Part::Wiring => self.wiring += 1,
            Part::Setting => self.settings += 1,
        }
    }

    fn remove(&mut self, before: EntityRef) {
        if !editable(before) {
            return;
        }
        if let Some(before) = note(before) {
            self.texts.push(TextChange::Removed {
                text: Text::Note,
                before,
            });
            return;
        }
        match part(before) {
            Part::Element => self.elements.removed += 1,
            Part::Wiring => self.wiring += 1,
            Part::Setting => self.settings += 1,
        }
    }
}

fn written(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.trim().is_empty())
}

fn text_change(text: Text, before: Option<&str>, after: Option<&str>) -> Option<TextChange> {
    match (written(before), written(after)) {
        (Some(before), Some(after)) if before == after => None,
        (Some(before), Some(after)) => Some(TextChange::Edited {
            text,
            before: before.to_owned(),
            after: after.to_owned(),
        }),
        (None, Some(after)) => Some(TextChange::Added {
            text,
            after: after.to_owned(),
        }),
        (Some(before), None) => Some(TextChange::Removed {
            text,
            before: before.to_owned(),
        }),
        (None, None) => None,
    }
}

fn note(entity: EntityRef) -> Option<String> {
    entity.get::<&Annotation>().map(|note| note.text.clone())
}

fn label(entity: EntityRef) -> Option<String> {
    entity.get::<&Label>().map(|label| label.text.clone())
}

fn position(entity: EntityRef) -> Option<glam::Vec3> {
    entity.get::<&Position>().map(|at| at.position)
}

fn editable(entity: EntityRef) -> bool {
    copy_edited(entity).component_types().next().is_some()
}

fn part(entity: EntityRef) -> Part {
    if entity.has::<Connection>() || entity.has::<SpatialDynamics>() || entity.has::<Cable>() {
        Part::Wiring
    } else if entity.has::<Position>() {
        Part::Element
    } else {
        Part::Setting
    }
}

fn design(mut edits: EntityBuilder, entity: Entity) -> Option<Vec<u8>> {
    let mut alone = World::new();
    alone.spawn_at(entity, edits.build());
    let _ = alone.remove_one::<Position>(entity);
    let _ = alone.remove_one::<Annotation>(entity);
    let _ = alone.remove_one::<Label>(entity);
    crate::serialization::save(&alone, Milliseconds::ZERO, 0.0, &Meta::default()).ok()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use glam::Vec3;

    use super::*;
    use crate::constants::DEFAULT_SPEED;
    use crate::elements::Element;
    use crate::examples::EXAMPLE_CATEGORIES;
    use crate::simulation::{step_physics, step_simulation, Engine};
    use crate::LeakyNeuron;

    fn examples() -> impl Iterator<Item = &'static Example> {
        EXAMPLE_CATEGORIES
            .iter()
            .flat_map(|category| category.examples)
    }

    fn summation() -> &'static Example {
        crate::examples::find("summation.neuronify").unwrap()
    }

    fn run(world: &mut World, calls: usize) {
        let (mut engine, mut time) = (Engine::default(), Milliseconds::ZERO);
        for _ in 0..calls {
            step_simulation(world, &mut engine, &mut time, 40, None);
            step_physics(world, 10, &HashSet::new());
        }
        engine.store(world);
    }

    fn reopened(world: &World, example: &Example) -> World {
        let bytes = crate::serialization::save_copy(
            example.file(),
            world,
            Milliseconds::ZERO,
            DEFAULT_SPEED,
            &Meta::default(),
        )
        .unwrap();
        crate::serialization::load(&bytes).unwrap().world
    }

    fn first<T: hecs::Component>(world: &World) -> Entity {
        world.query::<(Entity, &T)>().iter().next().unwrap().0
    }

    #[test]
    fn an_example_that_only_ran_has_no_changes_before_or_after_reopening() {
        for example in examples() {
            let original = example.spawn().unwrap();
            let mut world = example.spawn().unwrap();
            run(&mut world, 100);
            assert_eq!(
                Changes::between(&original, &world),
                Changes::default(),
                "{} changed by running",
                example.name
            );
            assert_eq!(
                Changes::between(&original, &reopened(&world, example)),
                Changes::default(),
                "{} changed by reopening",
                example.name
            );
        }
    }

    #[test]
    fn edited_added_and_removed_notes_are_text_changes() {
        let original = summation().spawn().unwrap();
        let mut world = summation().spawn().unwrap();
        let note = first::<Annotation>(&world);
        let before = world.get::<&Annotation>(note).unwrap().text.clone();
        world.get::<&mut Annotation>(note).unwrap().text = "Fixed.".to_owned();
        let added = crate::note::spawn(&mut world, Vec3::ZERO);
        let changes = Changes::between(&original, &world);
        assert_eq!(
            changes.texts,
            [
                TextChange::Edited {
                    text: Text::Note,
                    before: before.clone(),
                    after: "Fixed.".to_owned(),
                },
                TextChange::Added {
                    text: Text::Note,
                    after: "New note".to_owned(),
                },
            ]
        );
        assert!(!changes.beyond_text());
        world.despawn(note).unwrap();
        world.despawn(added).unwrap();
        assert_eq!(
            Changes::between(&original, &world).texts,
            [TextChange::Removed {
                text: Text::Note,
                before,
            }]
        );
    }

    #[test]
    fn moved_added_and_edited_neurons_are_counted_beyond_text() {
        let original = summation().spawn().unwrap();
        let mut world = summation().spawn().unwrap();
        let neuron = first::<LeakyNeuron>(&world);
        world.get::<&mut Position>(neuron).unwrap().position += Vec3::X;
        world.get::<&mut LeakyNeuron>(neuron).unwrap().threshold.0 += 5.0;
        Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
        let changes = Changes::between(&original, &world);
        assert_eq!(
            changes.elements,
            Counts {
                added: 1,
                removed: 0,
                moved: 1,
                edited: 1,
            }
        );
        assert!(changes.beyond_text());
    }

    #[test]
    fn a_new_description_is_a_text_change() {
        let world = summation().spawn().unwrap();
        let changes = Changes::of_copy(summation(), &world, "Fixed.").unwrap();
        assert_eq!(
            changes.texts,
            [TextChange::Edited {
                text: Text::Description,
                before: summation().description.to_owned(),
                after: "Fixed.".to_owned(),
            }]
        );
    }
}
