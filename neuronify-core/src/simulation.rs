pub mod engine;
pub mod firing_rate;
pub mod learning_trail;
pub mod mammal;
pub mod model;
pub mod script;
pub mod spatial;
pub mod stimulation;

pub use engine::{run_headless, Engine, Spike};
pub use firing_rate::update_firing_rates;
pub use spatial::{apply_spatial_forces, integrate_motion};
pub use stimulation::{fire_nearby, touch_sensor_near, touched, Touch};

use std::collections::HashSet;

use glam::Vec3;
use hecs::{Entity, World};
use neuronify_engine::units::{Milliseconds, Seconds};

use crate::components::{Position, SpatialDynamics};
use crate::constants::*;
use crate::measurement;

const LONGEST_SETTLING: Seconds = Seconds(600.0);
const REST_DISTANCE: f32 = 0.004;

pub fn step_simulation(
    world: &mut World,
    engine: &mut Engine,
    time: &mut Milliseconds,
    steps: u32,
    touch: Option<Touch>,
) {
    engine.sync(world);
    engine.touch(world, touched(world, touch));
    let duration = steps as f64 * DT;
    crate::stimuli::advance(world, engine, *time, duration);
    script::run(world, engine, steps);
    *time = engine.time();
    engine.reflect(world);
    update_firing_rates(world, engine.spikes(), duration, *time);
    learning_trail::update_learning_trails(world, duration);
    let probes = engine.samples();
    measurement::record(world, engine.spikes(), &probes, *time, duration);
}

pub fn step_physics(world: &mut World, steps: u32, held: &HashSet<Entity>) {
    for _ in 0..steps {
        apply_spatial_forces(world, held);
        integrate_motion(world, PHYSICS_DT, held);
    }
}

pub fn settle_physics(world: &mut World) {
    for _ in 0..LONGEST_SETTLING.0 as usize {
        let before = moving_positions(world);
        step_physics(
            world,
            (Seconds(1.0) * PHYSICS_STEPS_PER_SECOND) as u32,
            &HashSet::new(),
        );
        let at_rest = moving_positions(world)
            .iter()
            .zip(&before)
            .all(|(now, before)| now.distance(*before) < REST_DISTANCE);
        if at_rest {
            break;
        }
    }
    for dynamics in world.query_mut::<&mut SpatialDynamics>() {
        *dynamics = SpatialDynamics::default();
    }
}

fn moving_positions(world: &World) -> Vec<Vec3> {
    world
        .query::<&Position>()
        .with::<&SpatialDynamics>()
        .iter()
        .map(|position| position.position)
        .collect()
}
