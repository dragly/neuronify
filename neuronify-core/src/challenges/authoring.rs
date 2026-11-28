use hecs::{Entity, World};

use super::ladder;
use super::task::{Role, RoleKind, Task, LEARNED, LEARNER, SENSOR, STARTING_WEIGHT};
use super::trial::Dice;
use super::Rules;
use crate::arena::Vehicle;
use crate::components::*;
use crate::constants::DEFAULT_SPEED;
use crate::serialization::{load, save, Meta};

const FIRST_CUSTOM_ID: u32 = 1 << 20;

pub fn is_custom_id(id: u32) -> bool {
    id >= FIRST_CUSTOM_ID
}

pub fn new_custom_id(taken: impl Fn(u32) -> bool) -> u32 {
    let mut dice = Dice::fresh();
    loop {
        let span = u64::from(u32::MAX - FIRST_CUSTOM_ID);
        let id = FIRST_CUSTOM_ID + (dice.roll() % span) as u32;
        if !taken(id) {
            return id;
        }
    }
}

pub fn rules_of(world: &World) -> Option<Rules> {
    world
        .query::<&ChallengeRules>()
        .iter()
        .next()
        .map(|rules| rules.0.clone())
}

pub fn set_rules(world: &mut World, rules: Rules) {
    let key = ChallengeKey {
        id: ChallengeKey::of(world).id,
        version: rules.version(),
    };
    key.set_in(world);
    let existing = world.query_mut::<&mut ChallengeRules>().into_iter().next();
    match existing {
        Some(current) => current.0 = rules,
        None => {
            world.spawn((ChallengeRules(rules),));
        }
    }
}

pub fn new_custom(id: u32, rules: Rules) -> World {
    let mut world = World::new();
    ChallengeKey {
        id,
        version: rules.version(),
    }
    .set_in(&mut world);
    let task = rules.task;
    set_rules(&mut world, rules);
    add_missing_parts(&mut world, task);
    world
}

pub fn part_holder(world: &World, part: ChallengePart) -> Option<Entity> {
    world
        .query::<(Entity, &ChallengePart)>()
        .iter()
        .find(|(_, held)| **held == part)
        .map(|(entity, _)| entity)
}

fn has_creature(world: &World) -> bool {
    world.query::<&Vehicle>().iter().next().is_some()
}

pub fn missing_roles(world: &World, task: Task) -> Vec<&'static Role> {
    task.roles()
        .iter()
        .filter(|role| part_holder(world, role.part).is_none())
        .collect()
}

pub fn is_complete(world: &World, task: Task) -> bool {
    missing_roles(world, task).is_empty() && (!task.needs_creature() || has_creature(world))
}

pub fn add_missing_parts(world: &mut World, task: Task) {
    if task.needs_creature() && !has_creature(world) {
        ladder::spawn_creature(world);
    }
    for (row, role) in task.roles().iter().enumerate() {
        if part_holder(world, role.part).is_none() {
            ladder::default_part(world, task, role, row);
        }
    }
    if task == Task::Learning && part_holder(world, LEARNED).is_none() {
        if let (Some(sensor), Some(learner)) =
            (part_holder(world, SENSOR), part_holder(world, LEARNER))
        {
            ladder::learning_synapse(world, sensor, learner);
        }
    }
}

pub fn assign(world: &mut World, entity: Entity, role: &Role) {
    if let Some(previous) = part_holder(world, role.part) {
        let _ = world.remove_one::<ChallengePart>(previous);
        if role.kind == RoleKind::Synapse {
            let _ = world.remove_one::<Plasticity>(previous);
        }
    }
    let _ = world.remove_one::<ChallengePart>(entity);
    let _ = world.insert_one(entity, role.part);
    match role.kind {
        RoleKind::Synapse => {
            if !world.satisfies::<&Plasticity>(entity) {
                let _ = world.insert_one(entity, Plasticity::starting_at(STARTING_WEIGHT));
            }
        }
        RoleKind::Element => {
            let unlabeled = world
                .get::<&Label>(entity)
                .map_or(true, |label| label.text.trim().is_empty());
            if unlabeled {
                let _ = world.insert_one(
                    entity,
                    Label {
                        text: role.name.to_owned(),
                    },
                );
            }
        }
    }
}

pub fn lock_all(world: &mut World) {
    let open: Vec<Entity> = world
        .query::<Entity>()
        .with::<&Deletable>()
        .iter()
        .collect();
    for entity in open {
        let _ = world.remove_one::<Deletable>(entity);
        let _ = world.insert_one(entity, Locked);
    }
}

pub fn unlock_all(world: &mut World) {
    let locked: Vec<Entity> = world
        .query::<Entity>()
        .with::<&Locked>()
        .without::<&Vehicle>()
        .iter()
        .collect();
    for entity in locked {
        let _ = world.remove_one::<Locked>(entity);
        let _ = world.insert_one(entity, Deletable {});
    }
}

pub fn given(world: &World) -> Result<World, String> {
    let bytes = save(world, Milliseconds::ZERO, DEFAULT_SPEED, &Meta::default())?;
    let mut copy = load(&bytes)?.world;
    let added: Vec<Entity> = copy.query::<Entity>().with::<&Deletable>().iter().collect();
    for entity in added {
        let _ = copy.despawn(entity);
    }
    Ok(copy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::challenges::{of, LADDER};
    use crate::elements::{spawn_connection, Element};
    use crate::stimuli::Stimulus;
    use glam::Vec3;

    #[test]
    fn a_new_challenge_starts_with_a_part_for_every_role() {
        for task in Task::KINDS {
            let world = new_custom(FIRST_CUSTOM_ID, Rules::new("Mine", task));
            assert!(is_complete(&world, task), "{task:?}");
            let challenge = of(&world).unwrap();
            assert_eq!(challenge.task(), task);
            assert!(challenge.is_custom());
        }
    }

    #[test]
    fn assigning_a_role_moves_it_from_its_last_holder() {
        let mut world = new_custom(FIRST_CUSTOM_ID, Rules::new("Mine", Task::Relay));
        let muscle = Task::Relay.roles()[1];
        let first = part_holder(&world, muscle.part).unwrap();
        let other = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
        assign(&mut world, other, &muscle);
        assert_eq!(part_holder(&world, muscle.part), Some(other));
        assert!(world.get::<&ChallengePart>(first).is_err());
    }

    #[test]
    fn a_learning_synapse_role_makes_the_connection_learn() {
        let mut world = World::new();
        let from = Element::Stimulus(Stimulus::PoissonGenerator).spawn(&mut world, Vec3::ZERO);
        let to = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::X);
        let connection = spawn_connection(&mut world, from, to);
        assign(&mut world, connection, &Task::Learning.roles()[2]);
        assert!(world.satisfies::<&Plasticity>(connection));
    }

    #[test]
    fn the_given_parts_leave_out_what_the_player_added() {
        let mut world = LADDER[0].world().unwrap();
        let before = world.len();
        let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
        let sensor = part_holder(&world, SENSOR).unwrap();
        spawn_connection(&mut world, sensor, neuron);
        assert_eq!(given(&world).unwrap().len(), before);
    }

    #[test]
    fn locking_and_unlocking_round_trips_except_the_creature() {
        let mut world = LADDER[5].world().unwrap();
        unlock_all(&mut world);
        assert_eq!(
            world.query::<&Locked>().iter().count(),
            world.query::<&Vehicle>().iter().count()
        );
        lock_all(&mut world);
        assert_eq!(world.query::<&Deletable>().iter().count(), 0);
    }
}
