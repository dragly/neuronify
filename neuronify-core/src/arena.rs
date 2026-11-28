use glam::{Vec2, Vec3};
use hecs::{Entity, World};
use serde::{Deserialize, Serialize};

use crate::components::{
    Connection, Deletable, Hertz, Milliseconds, NeuronType, Position, Seconds,
};
use crate::constants::DT;
use crate::simulation::{script, Engine, Spike};
use crate::stimuli::GeneratorDynamics;

pub mod drawing;
mod treadmill;

pub use treadmill::{Stride, Treadmill, Walker};

pub const ARENA_HALF_WIDTH: f32 = 10.0;
pub const SENSOR_AHEAD: f32 = 0.5;
pub const SENSOR_ASIDE: f32 = 0.4;
pub const SENSOR_TURNED_OUT: f32 = 0.6;
pub const WHEEL_BASE: f32 = 1.0;
pub const FULL_LIGHT_RATE: Hertz = Hertz(200.0);
const LIGHT_FALLOFF_DISTANCE: f32 = 4.0;
const LIGHT_SEEN_FROM_BEHIND: f32 = 0.2;
const WHEEL_TIME_CONSTANT: Milliseconds = Milliseconds(50.0);
const BODY_LENGTHS_PER_SECOND_PER_HERTZ: f32 = 0.2;
const TRAIL_INTERVAL: Milliseconds = Milliseconds(20.0);
const TRAIL_POINTS: usize = 400;
pub const BITE_REACH: f32 = 0.7;
const FRESH_FOOD_DISTANCE: f32 = 4.0;
const FRESH_FOOD_TRIES: usize = 32;
pub const BODY_FRONT: f32 = 0.56;
pub const BODY_BACK: f32 = -0.5;
pub const BODY_HALF_WIDTH: f32 = 0.44;
pub const WHEEL_AHEAD: f32 = -0.15;
pub const WHEEL_HALF_LENGTH: f32 = 0.24;
pub const WHEEL_ASIDE: f32 = 0.52;
pub const TUCKED_ASIDE: f32 = 0.3;
pub const WHEEL_WIDTH: f32 = 0.14;
pub const POST_RADIUS: f32 = 0.15;
pub const GATE_OFFSET: f32 = 0.65;
pub const POST_OFFSET: f32 = 0.95;
pub const WHISKER_JOINTS: usize = 8;
const WHISKER_ROOT_AHEAD: f32 = 0.5;
const WHISKER_ROOT_ASIDE: f32 = 0.25;
const WHISKER_ANGLE: f32 = 1.19;
const WHISKER_LENGTH: f32 = 1.4;
const WHISKER_CURL: f32 = 0.04;
const WHISKER_STIFFNESS: f32 = 2.5;
const WHISKER_TAPER: f32 = 0.7;
const WHISKER_DAMPING: f32 = 0.5;
const WHISKER_SLIP: f32 = 0.7;
const WHISKER_BEND_LIMIT: f32 = 1.5;
const CONTACT_ITERATIONS: usize = 3;
const PHYSICS_STEP: Milliseconds = Milliseconds(0.1);
const TICK_STEPS: u32 = 40;
const PHYSICS_SLACK: Milliseconds = Milliseconds(1e-6);
const NEARBY: f32 = 2.5;
const REARM: Milliseconds = Milliseconds(3.0);
const TUCK_HOLD: Milliseconds = Milliseconds(40.0);
const TUCK_TIME_CONSTANT: Milliseconds = Milliseconds(1.0);
const RECOIL: f32 = 0.3;
const BOUNCE: Milliseconds = Milliseconds(4.0);
pub const LEAN: f32 = 0.1;
const TIP_FOLD: f32 = 0.5;
const REED_BESIDE: f32 = 1.3;
const ROLL_TIME: Milliseconds = Milliseconds(6.0);
const SKID: f32 = 0.25;
const SKID_TIME: Milliseconds = Milliseconds(4.0);
const SHOVE: f32 = 0.3;
const SWERVE: f32 = 0.25;
const LEAN_GAP: f32 = 0.06;
const LEAD_SEARCH: f32 = 4.0;
const LEAD_STEP: f32 = 0.001;
pub const TURN_RADIUS: f32 = 1.0;
const ROUTE_SAMPLE: f32 = 0.05;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Side {
    #[default]
    Left,
    Right,
}

impl Side {
    pub fn leftward(self) -> f32 {
        match self {
            Side::Left => 1.0,
            Side::Right => -1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Arena {
    pub half_width: f32,
}

impl Default for Arena {
    fn default() -> Self {
        Arena {
            half_width: ARENA_HALF_WIDTH,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Light {
    pub position: Vec2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Food {
    pub grows_back: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Meals {
    pub eaten: u32,
    pub random: u64,
}

impl Meals {
    fn uniform(&mut self) -> f32 {
        self.random = self.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.random;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        (z >> 40) as f32 / (1u64 << 24) as f32
    }

    fn spot(&mut self, half_width: f32, away_from: Vec2) -> Vec2 {
        let inside = 0.9 * half_width;
        let mut spot = Vec2::ZERO;
        for _ in 0..FRESH_FOOD_TRIES {
            spot = Vec2::new(
                (2.0 * self.uniform() - 1.0) * inside,
                (2.0 * self.uniform() - 1.0) * inside,
            );
            if spot.distance(away_from) >= FRESH_FOOD_DISTANCE.min(half_width) {
                break;
            }
        }
        spot
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Vehicle {
    pub position: Vec2,
    pub heading: f32,
    #[serde(skip)]
    pub trail: Vec<Vec2>,
    #[serde(skip)]
    pub since_trail: Milliseconds,
    #[serde(skip)]
    pub fold: f32,
    #[serde(skip)]
    pub tucked_for: Milliseconds,
    #[serde(skip)]
    pub tucks: Vec<Milliseconds>,
    #[serde(skip)]
    pub mishap: Option<Mishap>,
    #[serde(skip)]
    pub roll: f32,
}

impl Vehicle {
    pub fn ahead(&self) -> Vec2 {
        Vec2::from_angle(self.heading)
    }

    pub fn to_arena(&self, ahead: f32, leftward: f32) -> Vec2 {
        self.position + self.ahead().rotate(Vec2::new(ahead, leftward))
    }

    pub fn sensor_position(&self, side: Side) -> Vec2 {
        self.to_arena(SENSOR_AHEAD, side.leftward() * SENSOR_ASIDE)
    }

    pub fn sensor_heading(&self, side: Side) -> f32 {
        self.heading + side.leftward() * SENSOR_TURNED_OUT
    }

    pub fn to_body(&self, point: Vec2) -> Vec2 {
        (point - self.position).rotate(Vec2::from_angle(-self.heading))
    }

    pub fn wheel_aside(&self) -> f32 {
        WHEEL_ASIDE + (TUCKED_ASIDE - WHEEL_ASIDE) * self.fold
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Leg {
    pub straight: f32,
    pub turn: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Route {
    pub start: Vec2,
    pub heading: f32,
    pub legs: Vec<Leg>,
    pub speed: f32,
    #[serde(skip)]
    pub running: bool,
    #[serde(skip)]
    pub steps: u64,
    #[serde(skip)]
    pub shift: f32,
}

impl Route {
    pub fn length(&self) -> f32 {
        self.legs
            .iter()
            .map(|leg| leg.straight + leg.turn.abs() * TURN_RADIUS)
            .sum()
    }

    pub fn pose(&self, travelled: f32) -> (Vec2, f32) {
        let mut position = self.start;
        let mut heading = self.heading;
        let mut left = travelled;
        for leg in &self.legs {
            let straight = left.min(leg.straight);
            position += Vec2::from_angle(heading) * straight;
            left -= straight;
            if left <= 0.0 {
                return (position, heading);
            }
            let arc = leg.turn.abs() * TURN_RADIUS;
            let turned = leg.turn.signum() * left.min(arc) / TURN_RADIUS;
            let center =
                position + Vec2::from_angle(heading).perp() * leg.turn.signum() * TURN_RADIUS;
            position = center + (position - center).rotate(Vec2::from_angle(turned));
            heading += turned;
            left -= arc;
            if left <= 0.0 {
                return (position, heading);
            }
        }
        (position + Vec2::from_angle(heading) * left, heading)
    }

    pub fn beside(&self, travelled: f32, side: Side, offset: f32) -> Vec2 {
        let (position, heading) = self.pose(travelled);
        position + Vec2::from_angle(heading).perp() * side.leftward() * offset
    }

    pub fn travelled(&self, time: Milliseconds) -> f32 {
        self.speed * time.to_seconds().0 as f32 + self.shift
    }

    pub fn points(&self, spacing: f32) -> Vec<Vec2> {
        let length = self.length();
        let count = (length / spacing).ceil().max(1.0) as usize;
        (0..=count)
            .map(|index| self.pose(length * index as f32 / count as f32).0)
            .collect()
    }

    pub fn direction_near(&self, point: Vec2) -> Vec2 {
        let length = self.length();
        let count = (length / ROUTE_SAMPLE).ceil().max(1.0) as usize;
        (0..=count)
            .map(|index| self.pose(length * index as f32 / count as f32))
            .min_by(|a, b| a.0.distance(point).total_cmp(&b.0.distance(point)))
            .map_or(Vec2::X, |(_, heading)| Vec2::from_angle(heading))
    }

    fn recoil(&self, since: Milliseconds) -> f32 {
        let bump = BOUNCE + Seconds(f64::from(RECOIL / self.speed)).to_milliseconds();
        let into = Milliseconds(since.0.rem_euclid(bump.0));
        match into < BOUNCE {
            true => RECOIL * (1.0 - (1.0 - (into / BOUNCE) as f32).powi(2)),
            false => RECOIL - self.speed * (into - BOUNCE).to_seconds().0 as f32,
        }
    }

    pub fn touched_beside(&self, side: Side, offset: f32, touched_after: f32) -> Vec2 {
        self.beside(touched_after + touch_lead(side, offset), side, offset)
    }
}

fn touch_lead(side: Side, offset: f32) -> f32 {
    let nodes = Whisker::new(Entity::DANGLING, side).nodes();
    let mut ahead = LEAD_SEARCH;
    while ahead > 0.0 {
        let post = Vec2::new(ahead, side.leftward() * offset);
        if nodes[1..]
            .iter()
            .any(|node| node.distance(post) < POST_RADIUS)
        {
            return ahead;
        }
        ahead -= LEAD_STEP;
    }
    0.0
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MishapKind {
    Jammed,
    Tipped(Side),
    Fell,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mishap {
    pub at: Milliseconds,
    pub travelled: f32,
    pub kind: MishapKind,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Reed {
    pub tip: Vec2,
    #[serde(skip)]
    pub flat: Option<Vec2>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Post {
    pub position: Vec2,
    #[serde(skip)]
    pub lean: Vec2,
    #[serde(skip)]
    pub touched_at: Option<Milliseconds>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Whisker {
    pub vehicle: Entity,
    pub side: Side,
    #[serde(skip)]
    pub bend: [f32; WHISKER_JOINTS],
    #[serde(skip)]
    pub spin: [f32; WHISKER_JOINTS],
    #[serde(skip)]
    pub touching: bool,
    #[serde(skip)]
    pub free_for: Milliseconds,
    #[serde(skip)]
    pub pending: bool,
    #[serde(skip)]
    pub slipped: Vec<Entity>,
}

impl Whisker {
    pub fn new(vehicle: Entity, side: Side) -> Whisker {
        Whisker {
            vehicle,
            side,
            bend: [0.0; WHISKER_JOINTS],
            spin: [0.0; WHISKER_JOINTS],
            touching: false,
            free_for: Milliseconds::ZERO,
            pending: false,
            slipped: Vec::new(),
        }
    }

    fn root(side: Side) -> Vec2 {
        Vec2::new(WHISKER_ROOT_AHEAD, side.leftward() * WHISKER_ROOT_ASIDE)
    }

    fn rest(&self, joint: usize) -> f32 {
        let leftward = self.side.leftward();
        match joint {
            0 => leftward * WHISKER_ANGLE,
            _ => -leftward * WHISKER_CURL,
        }
    }

    fn stiffness(joint: usize) -> f32 {
        let share = joint as f32 / WHISKER_JOINTS as f32;
        WHISKER_STIFFNESS * (1.0 - WHISKER_TAPER * share).powi(2)
    }

    pub fn nodes(&self) -> [Vec2; WHISKER_JOINTS + 1] {
        let segment = WHISKER_LENGTH / WHISKER_JOINTS as f32;
        let mut nodes = [Whisker::root(self.side); WHISKER_JOINTS + 1];
        let mut angle = 0.0;
        for joint in 0..WHISKER_JOINTS {
            angle += self.rest(joint) + self.bend[joint];
            nodes[joint + 1] = nodes[joint] + Vec2::from_angle(angle) * segment;
        }
        nodes
    }

    pub fn shape(&self, vehicle: &Vehicle) -> Vec<Vec2> {
        self.nodes()
            .iter()
            .map(|node| vehicle.to_arena(node.x, node.y))
            .collect()
    }

    fn reaches(side: Side, local: Vec2) -> bool {
        local.distance(Whisker::root(side)) < WHISKER_LENGTH + 2.0 * POST_RADIUS
    }

    fn step(&mut self, posts: &[(Entity, Vec2)], step: Milliseconds) -> Vec<Entity> {
        let dt = step.0 as f32;
        let before = self.bend;
        for joint in 0..WHISKER_JOINTS {
            let pull = -Whisker::stiffness(joint) * self.bend[joint];
            self.spin[joint] += (pull - WHISKER_DAMPING * self.spin[joint]) * dt;
            self.bend[joint] = (self.bend[joint] + self.spin[joint] * dt)
                .clamp(-WHISKER_BEND_LIMIT, WHISKER_BEND_LIMIT);
        }
        let mut touched = Vec::new();
        let near: Vec<(Entity, Vec2)> = posts
            .iter()
            .filter(|(post, local)| {
                !self.slipped.contains(post) && Whisker::reaches(self.side, *local)
            })
            .copied()
            .collect();
        let mut nodes = self.nodes();
        for _ in 0..CONTACT_ITERATIONS {
            for &(post, center) in &near {
                for node in 1..=WHISKER_JOINTS {
                    if self.push_out(&nodes, node, center) {
                        nodes = self.nodes();
                        if !touched.contains(&post) {
                            touched.push(post);
                        }
                    }
                }
            }
        }
        let bent: f32 = self.bend.iter().map(|bend| bend.abs()).sum();
        if bent > WHISKER_SLIP {
            self.slipped.append(&mut touched);
        }
        for ((spin, bend), before) in self.spin.iter_mut().zip(self.bend).zip(before) {
            *spin = (bend - before) / dt;
        }
        touched
    }

    fn push_out(&mut self, nodes: &[Vec2], node: usize, center: Vec2) -> bool {
        let away = nodes[node] - center;
        let distance = away.length();
        if !(1e-6..POST_RADIUS).contains(&distance) {
            return false;
        }
        let normal = away / distance;
        let mut levers = [0.0; WHISKER_JOINTS];
        for (joint, lever) in levers.iter_mut().enumerate().take(node) {
            *lever = normal.dot((nodes[node] - nodes[joint]).perp());
        }
        let levers = &levers[..node];
        let resistance: f32 = levers
            .iter()
            .enumerate()
            .map(|(joint, lever)| lever * lever / Whisker::stiffness(joint))
            .sum();
        if resistance < 1e-9 {
            return false;
        }
        let push = (POST_RADIUS - distance) / resistance;
        for (joint, lever) in levers.iter().enumerate() {
            self.bend[joint] = (self.bend[joint] + push * lever / Whisker::stiffness(joint))
                .clamp(-WHISKER_BEND_LIMIT, WHISKER_BEND_LIMIT);
        }
        true
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Tuck {
    pub vehicle: Entity,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct LightSensor {
    pub vehicle: Entity,
    pub side: Side,
    pub full_light_rate: Hertz,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Wheel {
    pub vehicle: Entity,
    pub side: Side,
    pub rate: Hertz,
    #[serde(skip)]
    pub turned: f32,
    #[serde(skip)]
    pub heard: u32,
}

pub fn spawn_light_sensor(world: &mut World, vehicle: Entity, side: Side, at: Vec3) -> Entity {
    world.spawn((
        Position { position: at },
        LightSensor {
            vehicle,
            side,
            full_light_rate: FULL_LIGHT_RATE,
        },
        GeneratorDynamics::default(),
        NeuronType::Excitatory,
        Deletable {},
    ))
}

pub fn spawn_wheel(world: &mut World, vehicle: Entity, side: Side, at: Vec3) -> Entity {
    world.spawn((
        Position { position: at },
        Wheel {
            vehicle,
            side,
            rate: Hertz::ZERO,
            turned: 0.0,
            heard: 0,
        },
        Deletable {},
    ))
}

pub fn spawn_wheel_wire(world: &mut World, motor: Entity, wheel: Entity) -> Entity {
    world.spawn((
        Connection {
            from: motor,
            to: wheel,
            strength: 1.0,
            directional: true,
        },
        Deletable {},
    ))
}

impl Wheel {
    pub fn speed(&self) -> f32 {
        BODY_LENGTHS_PER_SECOND_PER_HERTZ * self.rate.0 as f32
    }
}

pub fn light_seen(lights: &[Vec2], position: Vec2, heading: f32) -> f64 {
    let seen: f32 = lights
        .iter()
        .map(|&light| {
            let towards = light - position;
            let off_axis = Vec2::from_angle(heading).angle_to(towards);
            let facing = LIGHT_SEEN_FROM_BEHIND
                + (1.0 - LIGHT_SEEN_FROM_BEHIND) * (1.0 + off_axis.cos()) / 2.0;
            facing / (1.0 + (towards.length() / LIGHT_FALLOFF_DISTANCE).powi(2))
        })
        .sum();
    f64::from(seen.min(1.0))
}

pub fn run(world: &mut World, engine: &mut Engine, steps: u32) {
    if world.query_mut::<&Vehicle>().into_iter().next().is_none() {
        sense(world, engine);
        feel(world, engine);
        script::run(world, engine, steps);
        return;
    }
    engine.run(0);
    let mut left = steps;
    while left > 0 {
        let into = ((engine.time() / DT).round() as u64 % u64::from(TICK_STEPS)) as u32;
        if into == 0 {
            sense(world, engine);
            feel(world, engine);
        }
        let segment = left.min(TICK_STEPS - into);
        let heard = engine.spikes().len();
        script::run_more(world, engine, segment);
        hear(world, &engine.spikes()[heard..]);
        if into + segment == TICK_STEPS {
            settle(world, f64::from(TICK_STEPS) * DT, engine.time());
        }
        left -= segment;
    }
}

fn sense(world: &World, engine: &mut Engine) {
    let lights: Vec<Vec2> = world
        .query::<&Light>()
        .iter()
        .map(|light| light.position)
        .collect();
    for (entity, sensor) in world.query::<(Entity, &LightSensor)>().iter() {
        let rate = match world.get::<&Vehicle>(sensor.vehicle) {
            Ok(vehicle) => {
                let seen = light_seen(
                    &lights,
                    vehicle.sensor_position(sensor.side),
                    vehicle.sensor_heading(sensor.side),
                );
                sensor.full_light_rate * seen
            }
            Err(_) => Hertz::ZERO,
        };
        engine.set_rate(entity, rate);
    }
}

#[cfg(test)]
fn drive(world: &mut World, spikes: &[Spike], duration: Milliseconds, time: Milliseconds) {
    hear(world, spikes);
    settle(world, duration, time);
}

fn hear(world: &mut World, spikes: &[Spike]) {
    if spikes.is_empty() {
        return;
    }
    let wires: Vec<(Entity, Entity)> = world
        .query::<&Connection>()
        .iter()
        .filter(|connection| world.satisfies::<&Wheel>(connection.to))
        .map(|connection| (connection.from, connection.to))
        .collect();
    for spike in spikes {
        let tucked = world
            .get::<&Tuck>(spike.entity)
            .ok()
            .map(|tuck| tuck.vehicle);
        if let Some(Ok(mut vehicle)) = tucked.map(|vehicle| world.get::<&mut Vehicle>(vehicle)) {
            vehicle.tucks.push(spike.time);
        }
        treadmill::hear_stride(world, spike.entity, spike.time);
        for &(from, to) in &wires {
            if from != spike.entity {
                continue;
            }
            if let Ok(mut wheel) = world.get::<&mut Wheel>(to) {
                wheel.heard += 1;
            }
        }
    }
}

fn settle(world: &mut World, duration: Milliseconds, time: Milliseconds) {
    let half_width = world
        .query_mut::<&Arena>()
        .into_iter()
        .next()
        .map_or(ARENA_HALF_WIDTH, |arena| arena.half_width);
    let speeds: Vec<(Entity, Side, f32)> = world
        .query_mut::<&Wheel>()
        .into_iter()
        .map(|wheel| (wheel.vehicle, wheel.side, wheel.speed()))
        .collect();
    for (vehicle_entity, vehicle) in world
        .query_mut::<(Entity, &mut Vehicle)>()
        .without::<&Route>()
        .without::<&Walker>()
    {
        let wheel_speed = |side: Side| -> f32 {
            speeds
                .iter()
                .filter(|&&(of, on, _)| of == vehicle_entity && on == side)
                .map(|&(_, _, speed)| speed)
                .sum()
        };
        let (left, right) = (wheel_speed(Side::Left), wheel_speed(Side::Right));
        roll(vehicle, left, right, duration, half_width);
    }
    run_routes(world, duration, time);
    treadmill::run_treadmills(world, time);
    let seconds = duration.to_seconds().0 as f32;
    for wheel in world.query_mut::<&mut Wheel>() {
        wheel.turned += wheel.speed() * seconds;
    }
    spin_wheels(world, duration);
    eat(world, half_width);
    for vehicle in world.query_mut::<&mut Vehicle>() {
        vehicle.tucks.clear();
    }
}

fn eat(world: &mut World, half_width: f32) {
    let foods: Vec<(Entity, Vec2, Food)> = world
        .query_mut::<(Entity, &Light, &Food)>()
        .into_iter()
        .map(|(entity, light, food)| (entity, light.position, *food))
        .collect();
    if foods.is_empty() {
        return;
    }
    let mut gone = Vec::new();
    let mut moved = Vec::new();
    for (vehicle, meals) in world.query_mut::<(&Vehicle, &mut Meals)>() {
        for &(food, position, kind) in &foods {
            if gone.contains(&food) || moved.iter().any(|&(moved, _)| moved == food) {
                continue;
            }
            if vehicle.position.distance(position) > BITE_REACH {
                continue;
            }
            meals.eaten += 1;
            match kind.grows_back {
                true => moved.push((food, meals.spot(half_width, vehicle.position))),
                false => gone.push(food),
            }
        }
    }
    for (food, spot) in moved {
        if let Ok(mut light) = world.get::<&mut Light>(food) {
            light.position = spot;
        }
    }
    for food in gone {
        let _ = world.despawn(food);
    }
}

pub fn scatter_food(world: &mut World, count: usize, grows_back: bool, seed: u64) {
    let half_width = world
        .query_mut::<&Arena>()
        .into_iter()
        .next()
        .map_or(ARENA_HALF_WIDTH, |arena| arena.half_width);
    let start = world
        .query_mut::<&Vehicle>()
        .into_iter()
        .next()
        .map_or(Vec2::ZERO, |vehicle| vehicle.position);
    let mut placer = Meals {
        eaten: 0,
        random: seed,
    };
    for _ in 0..count {
        let position = placer.spot(half_width, start);
        world.spawn((Light { position }, Food { grows_back }));
    }
}

fn roll(vehicle: &mut Vehicle, left: f32, right: f32, duration: Milliseconds, half_width: f32) {
    let seconds = duration.to_seconds().0 as f32;
    let forward = (left + right) / 2.0;
    let turn = (right - left) / WHEEL_BASE;
    vehicle.position += vehicle.ahead() * forward * seconds;
    vehicle.heading += turn * seconds;
    let mut ahead = vehicle.ahead();
    for axis in 0..2 {
        if vehicle.position[axis] > half_width {
            vehicle.position[axis] = 2.0 * half_width - vehicle.position[axis];
            ahead[axis] = -ahead[axis];
        }
        if vehicle.position[axis] < -half_width {
            vehicle.position[axis] = -2.0 * half_width - vehicle.position[axis];
            ahead[axis] = -ahead[axis];
        }
    }
    vehicle.heading = ahead.to_angle();
    leave_trail(vehicle, duration);
}

fn leave_trail(vehicle: &mut Vehicle, duration: Milliseconds) {
    vehicle.since_trail += duration;
    if vehicle.since_trail >= TRAIL_INTERVAL || vehicle.trail.is_empty() {
        vehicle.since_trail = Milliseconds::ZERO;
        vehicle.trail.push(vehicle.position);
        if vehicle.trail.len() > TRAIL_POINTS {
            vehicle.trail.remove(0);
        }
    }
}

pub fn start_creatures(world: &mut World) {
    treadmill::start_treadmills(world);
    for (vehicle, route) in world.query_mut::<(&mut Vehicle, &mut Route)>() {
        route.running = false;
        route.steps = 0;
        (vehicle.position, vehicle.heading) = route.pose(route.shift);
        vehicle.fold = 0.0;
        vehicle.tucked_for = Milliseconds::ZERO;
        vehicle.tucks.clear();
        vehicle.mishap = None;
        vehicle.roll = 0.0;
        vehicle.trail.clear();
        vehicle.since_trail = Milliseconds::ZERO;
    }
    for whisker in world.query_mut::<&mut Whisker>() {
        *whisker = Whisker::new(whisker.vehicle, whisker.side);
    }
    for post in world.query_mut::<&mut Post>() {
        post.lean = Vec2::ZERO;
        post.touched_at = None;
    }
    for reed in world.query_mut::<&mut Reed>() {
        reed.flat = None;
    }
}

pub fn set_off(world: &mut World) {
    for route in world.query_mut::<&mut Route>() {
        route.running = true;
    }
    treadmill::set_off_treadmills(world);
}

fn feel(world: &mut World, engine: &mut Engine) {
    let touched: Vec<Entity> = world
        .query_mut::<(Entity, &mut Whisker)>()
        .into_iter()
        .filter_map(|(entity, whisker)| std::mem::take(&mut whisker.pending).then_some(entity))
        .collect();
    for whisker in touched {
        engine.fire(world, whisker);
    }
}

fn run_routes(world: &mut World, duration: Milliseconds, time: Milliseconds) {
    let routes: Vec<(Entity, Route, Vehicle)> = world
        .query_mut::<(Entity, &Route, &Vehicle)>()
        .into_iter()
        .filter(|(_, route, _)| route.running)
        .map(|(entity, route, vehicle)| (entity, route.clone(), vehicle.clone()))
        .collect();
    if routes.is_empty() {
        return;
    }
    let mut posts: Vec<(Entity, Post)> = world
        .query_mut::<(Entity, &Post)>()
        .into_iter()
        .map(|(entity, post)| (entity, post.clone()))
        .collect();
    let mut reeds: Vec<(Entity, Reed)> = world
        .query_mut::<(Entity, &Reed)>()
        .into_iter()
        .map(|(entity, reed)| (entity, reed.clone()))
        .collect();
    for (entity, mut route, mut vehicle) in routes {
        let mut whiskers: Vec<(Entity, Whisker)> = world
            .query_mut::<(Entity, &Whisker)>()
            .into_iter()
            .filter(|(_, whisker)| whisker.vehicle == entity)
            .map(|(whisker_entity, whisker)| (whisker_entity, whisker.clone()))
            .collect();
        let tucked = std::mem::take(&mut vehicle.tucks);
        while PHYSICS_STEP * (route.steps + 1) as f64 <= time + PHYSICS_SLACK {
            route.steps += 1;
            let now = PHYSICS_STEP * route.steps as f64;
            let mut moment = Moment {
                route: &route,
                vehicle: &mut vehicle,
                whiskers: &mut whiskers,
                posts: &mut posts,
                reeds: &mut reeds,
            };
            moment.step(now, &tucked);
        }
        leave_trail(&mut vehicle, duration);
        if let Ok(mut stored) = world.get::<&mut Route>(entity) {
            *stored = route;
        }
        if let Ok(mut stored) = world.get::<&mut Vehicle>(entity) {
            *stored = vehicle;
        }
        for (whisker_entity, whisker) in whiskers {
            if let Ok(mut stored) = world.get::<&mut Whisker>(whisker_entity) {
                *stored = whisker;
            }
        }
    }
    for (entity, post) in posts {
        if let Ok(mut stored) = world.get::<&mut Post>(entity) {
            *stored = post;
        }
    }
    for (entity, reed) in reeds {
        if let Ok(mut stored) = world.get::<&mut Reed>(entity) {
            *stored = reed;
        }
    }
}

struct Moment<'a> {
    route: &'a Route,
    vehicle: &'a mut Vehicle,
    whiskers: &'a mut Vec<(Entity, Whisker)>,
    posts: &'a mut Vec<(Entity, Post)>,
    reeds: &'a mut Vec<(Entity, Reed)>,
}

impl Moment<'_> {
    fn step(&mut self, now: Milliseconds, tucked: &[Milliseconds]) {
        let step = PHYSICS_STEP;
        let travelled = self.place(now);
        for &at in tucked {
            if at <= now && at > now - step {
                self.vehicle.tucked_for = TUCK_HOLD - (now - at);
            }
        }
        let target = match self.vehicle.tucked_for > Milliseconds::ZERO {
            true => 1.0,
            false => 0.0,
        };
        let approach = 1.0 - (-(step / TUCK_TIME_CONSTANT)).exp() as f32;
        self.vehicle.fold += (target - self.vehicle.fold) * approach;
        self.vehicle.tucked_for = (self.vehicle.tucked_for - step).max(Milliseconds::ZERO);
        let vehicle = &*self.vehicle;
        let nearby: Vec<(Entity, Vec2)> = self
            .posts
            .iter()
            .map(|(entity, post)| (*entity, vehicle.to_body(post.position)))
            .filter(|(_, local)| local.length() < NEARBY)
            .collect();
        for (_, whisker) in self.whiskers.iter_mut() {
            let side = whisker.side;
            whisker.slipped.retain(|slipped| {
                nearby
                    .iter()
                    .any(|(post, local)| post == slipped && Whisker::reaches(side, *local))
            });
            let touched = whisker.step(&nearby, step);
            match touched.is_empty() {
                true => {
                    whisker.touching = false;
                    whisker.free_for += step;
                }
                false => {
                    if !whisker.touching
                        && whisker.free_for >= REARM
                        && self.vehicle.mishap.is_none()
                    {
                        whisker.pending = true;
                    }
                    whisker.touching = true;
                    whisker.free_for = Milliseconds::ZERO;
                }
            }
            for (entity, post) in self.posts.iter_mut() {
                if touched.contains(entity) && post.touched_at.is_none() {
                    post.touched_at = Some(now);
                }
            }
        }
        self.jam(&nearby, now, travelled);
        self.brush(now, travelled);
    }

    fn place(&mut self, now: Milliseconds) -> f32 {
        let Some(mishap) = self.vehicle.mishap else {
            let travelled = self.route.travelled(now);
            (self.vehicle.position, self.vehicle.heading) = self.route.pose(travelled);
            return travelled;
        };
        let since = now - mishap.at;
        match mishap.kind {
            MishapKind::Jammed => {
                let travelled = mishap.travelled - self.route.recoil(since);
                (self.vehicle.position, self.vehicle.heading) = self.route.pose(travelled);
                travelled
            }
            MishapKind::Fell => {
                (self.vehicle.position, self.vehicle.heading) = self.route.pose(mishap.travelled);
                mishap.travelled
            }
            MishapKind::Tipped(side) => {
                let rolled = (since / ROLL_TIME).min(1.0) as f32;
                let skidded = 1.0 - (-(since / SKID_TIME)).exp() as f32;
                let travelled = mishap.travelled + SKID * skidded;
                let (position, heading) = self.route.pose(travelled);
                let aside = Vec2::from_angle(heading).perp() * side.leftward();
                self.vehicle.position = position + aside * SHOVE * rolled;
                self.vehicle.heading = heading + side.leftward() * SWERVE * rolled;
                self.vehicle.roll = side.leftward() * rolled;
                travelled
            }
        }
    }

    fn brush(&mut self, now: Milliseconds, travelled: f32) {
        if self.vehicle.mishap.is_some() {
            return;
        }
        for (entity, reed) in self.reeds.iter_mut() {
            if reed.flat.is_some() {
                continue;
            }
            let Some((_, post)) = self.posts.iter().find(|(of, _)| of == entity) else {
                continue;
            };
            let local = self.vehicle.to_body(post.position);
            let beside = local.y.abs() < REED_BESIDE
                && local.x <= WHEEL_AHEAD + WHEEL_HALF_LENGTH
                && local.x >= WHEEL_AHEAD - WHEEL_HALF_LENGTH;
            if !beside {
                continue;
            }
            if self.vehicle.fold > TIP_FOLD {
                let away = match local.y > 0.0 {
                    true => Side::Right,
                    false => Side::Left,
                };
                self.vehicle.mishap = Some(Mishap {
                    at: now,
                    travelled,
                    kind: MishapKind::Tipped(away),
                });
                return;
            }
            reed.flat = Some(self.vehicle.ahead() * reed.tip.length());
        }
    }

    fn jam(&mut self, nearby: &[(Entity, Vec2)], now: Milliseconds, travelled: f32) {
        if matches!(
            self.vehicle.mishap,
            Some(Mishap {
                kind: MishapKind::Tipped(_),
                ..
            })
        ) {
            return;
        }
        let vehicle = &*self.vehicle;
        let aside = vehicle.wheel_aside();
        let mut hit = false;
        for &(entity, local) in nearby {
            let wheel = Vec2::new(
                local.x.clamp(
                    WHEEL_AHEAD - WHEEL_HALF_LENGTH,
                    WHEEL_AHEAD + WHEEL_HALF_LENGTH,
                ),
                local.y.signum() * aside,
            );
            let body = Vec2::new(
                local.x.clamp(BODY_BACK, BODY_FRONT),
                local.y.clamp(-BODY_HALF_WIDTH, BODY_HALF_WIDTH),
            );
            let gap = (local.distance(wheel) - POST_RADIUS - WHEEL_WIDTH / 2.0)
                .min(local.distance(body) - POST_RADIUS);
            hit |= gap < 0.0;
            let pressed = match vehicle.mishap {
                Some(_) => (1.0 - gap.max(0.0) / LEAN_GAP).max(0.0),
                None => 0.0,
            };
            let nearest = match local.distance(wheel) - WHEEL_WIDTH / 2.0 < local.distance(body) {
                true => wheel,
                false => body,
            };
            let away = vehicle
                .ahead()
                .rotate((local - nearest).try_normalize().unwrap_or(Vec2::X));
            if let Some((_, post)) = self.posts.iter_mut().find(|(of, _)| *of == entity) {
                post.lean = away * LEAN * pressed;
            }
        }
        if hit && self.vehicle.mishap.is_none() {
            self.vehicle.mishap = Some(Mishap {
                at: now,
                travelled,
                kind: MishapKind::Jammed,
            });
        }
    }
}

fn spin_wheels(world: &mut World, duration: Milliseconds) {
    let decay = (-(duration / WHEEL_TIME_CONSTANT)).exp();
    let per_spike = 1.0 / WHEEL_TIME_CONSTANT.to_seconds();
    for wheel in world.query_mut::<&mut Wheel>() {
        wheel.rate *= decay;
        for _ in 0..std::mem::take(&mut wheel.heard) {
            wheel.rate += per_spike;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;
    use crate::components::{Randomness, Setting};
    use crate::simulation::step_simulation;

    const NEAR: f32 = 0.01;

    fn world_with_vehicle(position: Vec2, heading: f32) -> (World, Entity) {
        let mut world = World::new();
        world.spawn((Arena::default(),));
        let vehicle = world.spawn((Vehicle {
            position,
            heading,
            ..Default::default()
        },));
        (world, vehicle)
    }

    fn wheels(world: &mut World, vehicle: Entity, left: Hertz, right: Hertz) -> [Entity; 2] {
        [(Side::Left, left), (Side::Right, right)].map(|(side, rate)| {
            let wheel = spawn_wheel(world, vehicle, side, Vec3::ZERO);
            world.get::<&mut Wheel>(wheel).unwrap().rate = rate;
            wheel
        })
    }

    #[test]
    fn a_light_straight_ahead_is_seen_fully_and_one_behind_at_a_fifth() {
        let ahead = light_seen(&[Vec2::new(NEAR, 0.0)], Vec2::ZERO, 0.0);
        let behind = light_seen(&[Vec2::new(-NEAR, 0.0)], Vec2::ZERO, 0.0);
        assert!((ahead - 1.0).abs() < 1e-4, "{ahead}");
        assert!(
            (behind - f64::from(LIGHT_SEEN_FROM_BEHIND)).abs() < 1e-4,
            "{behind}"
        );
    }

    #[test]
    fn a_light_four_body_lengths_ahead_is_seen_at_half() {
        let seen = light_seen(&[Vec2::new(4.0, 0.0)], Vec2::ZERO, 0.0);
        assert!((seen - 0.5).abs() < 1e-6, "{seen}");
    }

    #[test]
    fn equal_wheels_drive_straight_ahead() {
        let heading = 0.5;
        let (mut world, vehicle) = world_with_vehicle(Vec2::ZERO, heading);
        wheels(&mut world, vehicle, Hertz(10.0), Hertz(10.0));
        drive(&mut world, &[], Milliseconds(1.0), Milliseconds(1.0));
        let body = world.get::<&Vehicle>(vehicle).unwrap().clone();
        assert!((body.heading - heading).abs() < 1e-6);
        let travelled = body.position.length();
        assert!((travelled - 2e-3).abs() < 1e-5, "{travelled}");
        assert!(body.position.angle_to(Vec2::from_angle(heading)).abs() < 1e-4);
    }

    #[test]
    fn a_faster_right_wheel_turns_the_vehicle_left() {
        let (mut world, vehicle) = world_with_vehicle(Vec2::ZERO, 0.0);
        wheels(&mut world, vehicle, Hertz(5.0), Hertz(10.0));
        drive(&mut world, &[], Milliseconds(10.0), Milliseconds(10.0));
        assert!(world.get::<&Vehicle>(vehicle).unwrap().heading > 0.0);
    }

    #[test]
    fn a_wall_turns_the_vehicle_back_into_the_arena() {
        let edge = ARENA_HALF_WIDTH - 0.001;
        let (mut world, vehicle) = world_with_vehicle(Vec2::new(edge, 0.0), 0.1);
        wheels(&mut world, vehicle, Hertz(100.0), Hertz(100.0));
        drive(&mut world, &[], Milliseconds(1.0), Milliseconds(1.0));
        let body = world.get::<&Vehicle>(vehicle).unwrap().clone();
        assert!(body.position.x <= ARENA_HALF_WIDTH);
        assert!(
            body.ahead().x < 0.0 && body.ahead().y > 0.0,
            "{:?}",
            body.ahead()
        );
    }

    #[test]
    fn each_motor_spike_speeds_its_wheel_and_the_speed_fades_over_fifty_ms() {
        let (mut world, vehicle) = world_with_vehicle(Vec2::ZERO, 0.0);
        let [left, right] = wheels(&mut world, vehicle, Hertz::ZERO, Hertz::ZERO);
        let motor = world.spawn((NeuronType::Excitatory,));
        spawn_wheel_wire(&mut world, motor, left);
        let spike = Spike {
            entity: motor,
            time: Milliseconds::ZERO,
        };
        drive(
            &mut world,
            &[spike],
            Milliseconds(0.025),
            Milliseconds(0.025),
        );
        let rate = |world: &World, wheel: Entity| world.get::<&Wheel>(wheel).unwrap().rate;
        let per_spike = 1.0 / WHEEL_TIME_CONSTANT.to_seconds();
        assert!((rate(&world, left) - per_spike).abs() < Hertz(1e-9));
        assert_eq!(rate(&world, right), Hertz::ZERO);
        drive(&mut world, &[], WHEEL_TIME_CONSTANT, WHEEL_TIME_CONSTANT);
        let faded = rate(&world, left) / per_spike;
        assert!((faded - (-1.0f64).exp()).abs() < 1e-9, "{faded}");
    }

    #[test]
    fn a_whisker_bends_around_a_passing_post_and_springs_back_once_it_slips() {
        let mut whisker = Whisker::new(Entity::DANGLING, Side::Left);
        let bent = |whisker: &Whisker| whisker.bend.iter().map(|bend| bend.abs()).sum::<f32>();
        let mut most = 0.0f32;
        let mut ahead = 1.5;
        while ahead > -1.5 {
            let post = (Entity::DANGLING, Vec2::new(ahead, POST_OFFSET));
            whisker.step(&[post], PHYSICS_STEP);
            most = most.max(bent(&whisker));
            ahead -= 0.0035;
        }
        assert!(most > 0.5, "{most}");
        assert_eq!(whisker.slipped, [Entity::DANGLING]);
        for _ in 0..1000 {
            whisker.step(&[], PHYSICS_STEP);
        }
        assert!(bent(&whisker) < 1e-3, "{}", bent(&whisker));
    }

    #[test]
    fn a_route_turns_on_an_arc_between_its_straight_legs() {
        let route = Route {
            legs: vec![
                Leg {
                    straight: 2.0,
                    turn: FRAC_PI_2,
                },
                Leg {
                    straight: 1.0,
                    turn: 0.0,
                },
            ],
            ..Route::default()
        };
        let quarter = FRAC_PI_2 * TURN_RADIUS;
        let (position, heading) = route.pose(2.0 + quarter + 1.0);
        let expected = Vec2::new(2.0 + TURN_RADIUS, TURN_RADIUS + 1.0);
        assert!(position.distance(expected) < 1e-5, "{position}");
        assert!((heading - FRAC_PI_2).abs() < 1e-6);
        assert!((route.length() - (3.0 + quarter)).abs() < 1e-6);
    }

    #[test]
    fn wheels_jam_against_a_gate_unless_the_creature_tucks_them_in() {
        for tucked in [false, true] {
            let mut world = World::new();
            world.spawn((Arena { half_width: 7.0 },));
            let route = Route {
                start: Vec2::new(-4.0, 0.0),
                legs: vec![Leg {
                    straight: 8.0,
                    turn: 0.0,
                }],
                speed: 35.0,
                ..Route::default()
            };
            let vehicle = world.spawn((Vehicle::default(), route.clone()));
            let muscle = world.spawn((Tuck { vehicle },));
            for (side, offset, at) in [
                (Side::Left, GATE_OFFSET, 2.0),
                (Side::Right, GATE_OFFSET, 2.0),
                (Side::Left, POST_OFFSET, 4.0),
            ] {
                world.spawn((Post {
                    position: route.beside(at, side, offset),
                    ..Post::default()
                },));
            }
            start_creatures(&mut world);
            set_off(&mut world);
            for millisecond in 1..=200 {
                let time = Milliseconds(f64::from(millisecond));
                let spike = Spike {
                    entity: muscle,
                    time,
                };
                let spikes = match tucked && millisecond == 40 {
                    true => vec![spike],
                    false => Vec::new(),
                };
                drive(&mut world, &spikes, Milliseconds(1.0), time);
            }
            let creature = world.get::<&Vehicle>(vehicle).unwrap();
            match tucked {
                true => assert!(creature.mishap.is_none() && creature.position.x > 2.0),
                false => {
                    let jam = creature.mishap.unwrap();
                    assert_eq!(jam.kind, MishapKind::Jammed);
                    assert!(jam.at < Milliseconds(60.0));
                    assert!(creature.position.x < -2.0);
                }
            }
        }
    }

    #[test]
    fn a_reed_lies_flat_under_wheels_that_are_out_and_tips_a_tucked_creature_over() {
        for tucked in [false, true] {
            let mut world = World::new();
            world.spawn((Arena { half_width: 7.0 },));
            let route = Route {
                start: Vec2::new(-4.0, 0.0),
                legs: vec![Leg {
                    straight: 8.0,
                    turn: 0.0,
                }],
                speed: 35.0,
                ..Route::default()
            };
            let vehicle = world.spawn((Vehicle::default(), route.clone()));
            let muscle = world.spawn((Tuck { vehicle },));
            let reed = world.spawn((
                Post {
                    position: route.beside(2.0, Side::Left, POST_OFFSET),
                    ..Post::default()
                },
                Reed {
                    tip: Vec2::new(0.0, -0.6),
                    flat: None,
                },
            ));
            start_creatures(&mut world);
            set_off(&mut world);
            for millisecond in 1..=120 {
                let time = Milliseconds(f64::from(millisecond));
                let spikes = match tucked && millisecond == 45 {
                    true => vec![Spike {
                        entity: muscle,
                        time,
                    }],
                    false => Vec::new(),
                };
                drive(&mut world, &spikes, Milliseconds(1.0), time);
            }
            let creature = world.get::<&Vehicle>(vehicle).unwrap();
            let flat = world.get::<&Reed>(reed).unwrap().flat;
            match tucked {
                true => {
                    assert_eq!(
                        creature.mishap.map(|mishap| mishap.kind),
                        Some(MishapKind::Tipped(Side::Right))
                    );
                    assert_eq!(creature.roll, -1.0);
                    assert_eq!(flat, None);
                }
                false => {
                    assert_eq!(creature.mishap, None);
                    assert!(flat.is_some());
                }
            }
        }
    }

    #[test]
    fn a_light_sensor_fires_faster_when_it_faces_the_light() {
        let spikes_facing = |heading: f32| {
            let (mut world, vehicle) = world_with_vehicle(Vec2::ZERO, heading);
            world.spawn((Light {
                position: Vec2::new(1.0, 0.0),
            },));
            let sensor = spawn_light_sensor(&mut world, vehicle, Side::Left, Vec3::ZERO);
            Randomness::default().set_in(&mut world);
            let mut engine = Engine::default();
            let mut time = Milliseconds::ZERO;
            let mut count = 0;
            while time < Milliseconds(1000.0) {
                step_simulation(&mut world, &mut engine, &mut time, 40, None);
                count += engine
                    .spikes()
                    .iter()
                    .filter(|spike| spike.entity == sensor)
                    .count();
            }
            count
        };
        let facing = spikes_facing(-SENSOR_TURNED_OUT);
        let away = spikes_facing(std::f32::consts::PI - SENSOR_TURNED_OUT);
        assert!(facing > 100, "{facing}");
        assert!(away * 2 < facing, "{away} {facing}");
    }
}
