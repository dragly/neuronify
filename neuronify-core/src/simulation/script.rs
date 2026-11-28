use hecs::{Entity, World};
use serde::{Deserialize, Serialize};

use super::Engine;
use crate::components::Milliseconds;
use crate::constants::DT;

const STEP_TOLERANCE: f64 = 1e-6;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Script {
    pub presses: Vec<Milliseconds>,
}

pub fn step_index(time: Milliseconds) -> u64 {
    (time / DT).round().max(0.0) as u64
}

pub fn press_step(at: Milliseconds) -> u64 {
    (at / DT - STEP_TOLERANCE).ceil().max(0.0) as u64
}

pub fn due(world: &World, first: u64, steps: u32) -> Vec<(u32, Entity)> {
    let end = first + u64::from(steps);
    let mut presses: Vec<(u32, Entity)> = world
        .query::<(Entity, &Script)>()
        .iter()
        .flat_map(|(entity, script)| {
            let from = script.presses.partition_point(|&at| press_step(at) < first);
            let to = script.presses.partition_point(|&at| press_step(at) < end);
            script.presses[from..to]
                .iter()
                .map(move |&at| ((press_step(at) - first) as u32, entity))
        })
        .collect();
    presses.sort_by_key(|&(offset, entity)| (offset, entity.id()));
    presses
}

pub fn run(world: &World, engine: &mut Engine, steps: u32) {
    let (presses, cuts) = cuts(world, engine, steps);
    engine.run_cut(steps, &cuts, |engine, cut| {
        press(world, engine, &presses, cut)
    });
}

pub fn run_more(world: &World, engine: &mut Engine, steps: u32) {
    let (presses, cuts) = cuts(world, engine, steps);
    engine.run_cut_more(steps, &cuts, |engine, cut| {
        press(world, engine, &presses, cut)
    });
}

fn cuts(world: &World, engine: &Engine, steps: u32) -> (Vec<(u32, Entity)>, Vec<u32>) {
    let presses = due(world, step_index(engine.time()), steps);
    let mut cuts: Vec<u32> = presses.iter().map(|&(offset, _)| offset).collect();
    cuts.dedup();
    (presses, cuts)
}

fn press(world: &World, engine: &mut Engine, presses: &[(u32, Entity)], cut: u32) {
    for &(_, entity) in presses.iter().filter(|&&(offset, _)| offset == cut) {
        engine.fire(world, entity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::Vehicle;
    use crate::elements::{spawn_connection, Element};
    use crate::simulation::step_simulation;
    use crate::stimuli::Stimulus;
    use glam::Vec3;

    const PRESS: Milliseconds = Milliseconds(10.0);

    fn sensor_and_neuron(world: &mut World, presses: Vec<Milliseconds>) -> Entity {
        let sensor = Element::Stimulus(Stimulus::TouchSensor).spawn(world, Vec3::ZERO);
        let neuron = Element::ExcitatoryNeuron.spawn(world, Vec3::X * 3.0);
        spawn_connection(world, sensor, neuron);
        world.insert_one(sensor, Script { presses }).unwrap();
        sensor
    }

    fn spike_times(presses: Vec<Milliseconds>, chunk: u32, until: Milliseconds) -> Vec<f64> {
        spike_times_in(World::new(), presses, chunk, until)
    }

    fn spike_times_in(
        mut world: World,
        presses: Vec<Milliseconds>,
        chunk: u32,
        until: Milliseconds,
    ) -> Vec<f64> {
        let sensor = sensor_and_neuron(&mut world, presses);
        let (mut engine, mut time) = (Engine::default(), Milliseconds::ZERO);
        let mut times = Vec::new();
        while time < until {
            step_simulation(&mut world, &mut engine, &mut time, chunk, None);
            times.extend(
                engine
                    .spikes()
                    .iter()
                    .filter(|spike| spike.entity == sensor)
                    .map(|spike| spike.time.0),
            );
        }
        times
    }

    #[test]
    fn a_press_fires_at_the_first_step_at_or_after_its_time() {
        let times = spike_times(vec![PRESS], 7, Milliseconds(20.0));
        assert_eq!(times.len(), 1);
        assert!((times[0] - PRESS.0).abs() <= DT.0 * 1.5, "{times:?}");
    }

    #[test]
    fn presses_fire_at_the_same_steps_whatever_the_chunks() {
        let presses = vec![
            Milliseconds(0.0),
            PRESS,
            Milliseconds(10.0125),
            Milliseconds(17.3),
        ];
        let whole = spike_times(presses.clone(), 1000, Milliseconds(25.0));
        for chunk in [1, 3, 40, 401] {
            assert_eq!(
                spike_times(presses.clone(), chunk, Milliseconds(25.0)),
                whole
            );
        }
        assert_eq!(whole.len(), 4);
    }

    #[test]
    fn presses_fire_at_the_same_steps_while_a_creature_moves_on_its_ticks() {
        let presses = vec![
            Milliseconds(0.0),
            PRESS,
            Milliseconds(10.0125),
            Milliseconds(17.3),
        ];
        let alone = spike_times(presses.clone(), 1000, Milliseconds(25.0));
        for chunk in [1, 3, 40, 401, 1000] {
            let mut world = World::new();
            world.spawn((Vehicle::default(),));
            assert_eq!(
                spike_times_in(world, presses.clone(), chunk, Milliseconds(25.0)),
                alone
            );
        }
        assert_eq!(alone.len(), 4);
    }

    #[test]
    fn a_press_before_the_current_time_does_not_fire() {
        let mut world = World::new();
        let sensor = sensor_and_neuron(&mut world, vec![PRESS]);
        let mut engine = Engine::starting_at(Milliseconds(15.0));
        let mut time = engine.time();
        step_simulation(&mut world, &mut engine, &mut time, 400, None);
        assert!(!engine.fired(sensor));
    }

    #[test]
    fn steps_count_from_absolute_time() {
        assert_eq!(press_step(Milliseconds(200.0)), 8000);
        assert_eq!(press_step(Milliseconds(200.01)), 8001);
        assert_eq!(step_index(Milliseconds(200.0)), 8000);
    }
}
