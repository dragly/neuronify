use glam::Vec2;
use hecs::{Entity, World};
use serde::{Deserialize, Serialize};

use super::{Mishap, MishapKind, Vehicle, BODY_FRONT, PHYSICS_SLACK, PHYSICS_STEP};
use crate::components::Milliseconds;

const STRIDE_TIME: Milliseconds = Milliseconds(10.0);
const DROP_TIME: Milliseconds = Milliseconds(30.0);

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Treadmill {
    pub back: f32,
    pub front: f32,
    pub speed: f32,
    #[serde(skip)]
    pub running: bool,
    #[serde(skip)]
    pub steps: u64,
    #[serde(skip)]
    pub travel: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Walker {
    pub stride: f32,
    #[serde(skip)]
    pub strides: u32,
    #[serde(skip)]
    pub left: f32,
    #[serde(skip)]
    pub heard: Vec<Milliseconds>,
    #[serde(skip)]
    pub dropped: f32,
}

impl Walker {
    pub fn swing(&self) -> f32 {
        match self.stride > 0.0 {
            true => 1.0 - (self.left / self.stride).clamp(0.0, 1.0),
            false => 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Stride {
    pub vehicle: Entity,
}

pub fn hear_stride(world: &mut World, muscle: Entity, time: Milliseconds) {
    let Some(vehicle) = world
        .get::<&Stride>(muscle)
        .ok()
        .map(|stride| stride.vehicle)
    else {
        return;
    };
    if let Ok(mut walker) = world.get::<&mut Walker>(vehicle) {
        walker.heard.push(time);
    }
}

pub fn start_treadmills(world: &mut World) {
    for treadmill in world.query_mut::<&mut Treadmill>() {
        treadmill.running = false;
        treadmill.steps = 0;
        treadmill.travel = 0.0;
    }
    for (vehicle, walker) in world.query_mut::<(&mut Vehicle, &mut Walker)>() {
        vehicle.position = Vec2::ZERO;
        vehicle.heading = 0.0;
        vehicle.mishap = None;
        walker.strides = 0;
        walker.left = 0.0;
        walker.heard.clear();
        walker.dropped = 0.0;
    }
}

pub fn set_off_treadmills(world: &mut World) {
    for treadmill in world.query_mut::<&mut Treadmill>() {
        treadmill.running = true;
    }
}

pub fn run_treadmills(world: &mut World, time: Milliseconds) {
    let Some(mut treadmill) = world
        .query_mut::<&Treadmill>()
        .into_iter()
        .find(|treadmill| treadmill.running)
        .cloned()
    else {
        for walker in world.query_mut::<&mut Walker>() {
            walker.heard.clear();
        }
        return;
    };
    for (vehicle, walker) in world.query_mut::<(&mut Vehicle, &mut Walker)>() {
        let heard = std::mem::take(&mut walker.heard);
        let mut steps = treadmill.steps;
        while PHYSICS_STEP * (steps + 1) as f64 <= time + PHYSICS_SLACK {
            steps += 1;
            let now = PHYSICS_STEP * steps as f64;
            walk(&treadmill, vehicle, walker, &heard, now);
        }
    }
    while PHYSICS_STEP * (treadmill.steps + 1) as f64 <= time + PHYSICS_SLACK {
        treadmill.steps += 1;
        treadmill.travel += treadmill.speed * PHYSICS_STEP.to_seconds().0 as f32;
    }
    for stored in world.query_mut::<&mut Treadmill>() {
        *stored = treadmill.clone();
    }
}

fn walk(
    treadmill: &Treadmill,
    vehicle: &mut Vehicle,
    walker: &mut Walker,
    heard: &[Milliseconds],
    now: Milliseconds,
) {
    let step = PHYSICS_STEP;
    let seconds = step.to_seconds().0 as f32;
    let carried = treadmill.speed * seconds;
    if let Some(mishap) = vehicle.mishap {
        walker.dropped = ((now - mishap.at) / DROP_TIME).min(1.0) as f32;
        vehicle.position.x -= carried;
        return;
    }
    for &at in heard {
        if at <= now && at > now - step {
            walker.left += walker.stride;
            walker.strides += 1;
        }
    }
    let forward = walker.left.min(walker.stride * (step / STRIDE_TIME) as f32);
    walker.left -= forward;
    let mut x = vehicle.position.x + forward - carried;
    let wall = treadmill.front - BODY_FRONT;
    if x > wall {
        x = wall;
        walker.left = 0.0;
    }
    vehicle.position.x = x;
    if x < treadmill.back {
        vehicle.mishap = Some(Mishap {
            at: now,
            travelled: 0.0,
            kind: MishapKind::Fell,
        });
    }
}
