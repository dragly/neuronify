use glam::Vec3;
use hecs::{Entity, World};

use super::{Challenge, LADDER};
use crate::components::*;
use crate::elements::{spawn_connection, Element};
use crate::stimuli::Stimulus;

pub fn reference(challenge: &Challenge) -> Option<World> {
    match challenge.built_in? {
        0 => relay(),
        1 => paced(1),
        2 => beat_loop(5),
        3 => teaching_paths(&[1, 2]),
        4 => paced(4),
        5 => crossed(5, 0, false),
        6 => crossed(6, 1, true),
        _ => None,
    }
}

pub fn part(world: &World, index: u32) -> Option<Entity> {
    world
        .query::<(Entity, &ChallengePart)>()
        .iter()
        .find(|(_, part)| part.0 == index)
        .map(|(entity, _)| entity)
}

fn given(index: usize) -> Option<World> {
    LADDER.get(index)?.world()
}

pub fn connect(world: &mut World, from: Entity, to: Entity) -> Entity {
    spawn_connection(world, from, to)
}

pub fn neuron(world: &mut World, up: f32, right: f32) -> Entity {
    Element::ExcitatoryNeuron.spawn(world, Vec3::new(up, 0.0, right))
}

pub fn current_source(world: &mut World, up: f32, right: f32) -> Entity {
    Element::Stimulus(Stimulus::CurrentSource).spawn(world, Vec3::new(up, 0.0, right))
}

pub fn chain(world: &mut World, from: Entity, to: Entity, relays: usize, up: f32) {
    let mut previous = from;
    for index in 0..relays {
        let next = neuron(world, up, -4.0 + 3.0 * index as f32);
        connect(world, previous, next);
        previous = next;
    }
    connect(world, previous, to);
}

pub fn relay() -> Option<World> {
    let mut world = given(0)?;
    let (sensor, muscle) = (part(&world, 0)?, part(&world, 1)?);
    connect(&mut world, sensor, muscle);
    Some(world)
}

#[cfg(test)]
pub fn tonic(current: f64) -> Option<World> {
    let mut world = given(0)?;
    let muscle = part(&world, 1)?;
    let source = current_source(&mut world, 6.0, 8.0);
    if let Ok(mut clamp) = world.get::<&mut crate::stimuli::CurrentClamp>(source) {
        clamp.current_output = Nanoamperes(current);
    }
    connect(&mut world, source, muscle);
    Some(world)
}

#[cfg(test)]
pub fn inputs(challenge: usize, wired: &[u32]) -> Option<World> {
    let mut world = given(challenge)?;
    let muscle = part(&world, 3)?;
    for &input in wired {
        let input = part(&world, input)?;
        connect(&mut world, input, muscle);
    }
    Some(world)
}

pub fn inhibitory(world: &mut World, up: f32, right: f32) -> Entity {
    Element::InhibitoryNeuron.spawn(world, Vec3::new(up, 0.0, right))
}

#[cfg(test)]
pub fn gated(relays: usize, inhibitors: usize) -> Option<World> {
    let mut world = given(4)?;
    let (a, b, muscle) = (part(&world, 0)?, part(&world, 1)?, part(&world, 3)?);
    chain(&mut world, a, muscle, relays, 4.0);
    chain(&mut world, b, muscle, relays, -4.0);
    for index in 0..inhibitors {
        let inhibitor = inhibitory(&mut world, 0.0, 2.0 * index as f32);
        connect(&mut world, a, inhibitor);
        connect(&mut world, b, inhibitor);
        connect(&mut world, inhibitor, muscle);
    }
    Some(world)
}

pub fn paced(challenge: usize) -> Option<World> {
    let mut world = given(challenge)?;
    let (a, b, muscle) = (part(&world, 0)?, part(&world, 1)?, part(&world, 3)?);
    let firing = part(&world, 4)?;
    let inhibitor = inhibitory(&mut world, -2.5, 6.0);
    connect(&mut world, firing, inhibitor);
    connect(&mut world, inhibitor, muscle);
    connect(&mut world, a, muscle);
    connect(&mut world, b, muscle);
    Some(world)
}

pub fn beat_loop(relays: usize) -> Option<World> {
    let mut world = given(2)?;
    let (start, muscle) = (part(&world, 0)?, part(&world, 1)?);
    connect(&mut world, start, muscle);
    chain(&mut world, muscle, muscle, relays, 6.0);
    Some(world)
}

pub fn teaching_paths(paths: &[usize]) -> Option<World> {
    let mut world = given(3)?;
    let (sensor, learner) = (part(&world, 0)?, part(&world, 1)?);
    for (row, &relays) in paths.iter().enumerate() {
        chain(&mut world, sensor, learner, relays, 6.0 - 4.0 * row as f32);
    }
    Some(world)
}

pub fn crossed(challenge: usize, relays: usize, drive: bool) -> Option<World> {
    let mut world = given(challenge)?;
    let eyes = [part(&world, 0)?, part(&world, 1)?];
    let motors = [part(&world, 2)?, part(&world, 3)?];
    for side in 0..2 {
        let (eye, motor) = (eyes[side], motors[1 - side]);
        let right = 3.0 - 6.0 * side as f32;
        connect(&mut world, eye, motor);
        for relay in 0..relays {
            let middle = neuron(&mut world, 4.0 - 2.0 * relay as f32, right);
            connect(&mut world, eye, middle);
            connect(&mut world, middle, motor);
        }
        if drive {
            let source = current_source(&mut world, -6.0, right);
            connect(&mut world, source, motors[side]);
        }
    }
    Some(world)
}
