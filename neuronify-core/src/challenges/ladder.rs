use glam::{Vec2, Vec3};
use hecs::{Entity, World};

use super::task::*;
use super::{Challenge, Rules};
use crate::arena::{scatter_food, spawn_light_sensor, spawn_wheel, spawn_wheel_wire, Arena};
use crate::arena::{Leg, Meals, Post, Reed, Route, Side, Stride, Treadmill, Tuck, Vehicle};
use crate::arena::{Walker, Whisker};
use crate::arena::{GATE_OFFSET, POST_OFFSET, TURN_RADIUS};
use crate::components::*;
use crate::elements::{spawn_connection, Element};
use crate::measurement::voltmeter::{ThresholdLine, VoltmeterRange};
use crate::measurement::Meter;
use crate::stimuli::poisson_generator::PoissonGenerator;
use crate::stimuli::Stimulus;

const LEARNING_DELAY: Milliseconds = Milliseconds(8.0);
const DRIVEN_BELOW: f32 = 5.0;
const SOURCE_BESIDE: f32 = 4.0;
const CREATURE_ARENA: f32 = 8.0;
const RELAY_RATE: Hertz = Hertz(60.0);
const COURSE_ARENA: f32 = 5.6;
const COURSE_SPEED: f32 = 35.0;
const COURSE_START: Vec2 = Vec2::new(-4.32, -3.68);
const COURSE_DURATION: Milliseconds = Milliseconds(660.0);
const LEG_STRAIGHT: f32 = 4.7;
const FIRST_LEAD: f32 = 0.7;
const TOUCH_INTO_LEG: f32 = 0.3;
const TOUCH_SPACING: f32 = 1.4;
const REED_LENGTH: f32 = 0.6;
const REED_FORWARD: f32 = 0.35;
const BEAT_RATE: Hertz = Hertz(30.0);
const BELT_ARENA: f32 = 6.5;
const BELT_BACK: f32 = -6.0;
const BELT_FRONT: f32 = 2.5;
const STRIDE: f32 = 0.5;
const GAUGE_BESIDE: f32 = 3.5;
const GAUGE_LOWEST: Millivolts = Millivolts(-75.0);
const GAUGE_HIGHEST: Millivolts = Millivolts(-50.0);
const TURNS_DEGREES: [f32; 3] = [60.0, 100.0, 80.0];

#[derive(Clone, Copy)]
enum Obstacle {
    Left,
    Right,
    Gate,
}

const COURSE: [[Obstacle; 3]; 4] = [
    [Obstacle::Left, Obstacle::Gate, Obstacle::Right],
    [Obstacle::Right, Obstacle::Gate, Obstacle::Left],
    [Obstacle::Right, Obstacle::Left, Obstacle::Gate],
    [Obstacle::Right, Obstacle::Gate, Obstacle::Left],
];

const GATES: [&[f32]; 4] = [
    &[0.3, 1.5, 3.4],
    &[0.8, 2.0, 3.1],
    &[0.9, 2.6],
    &[0.8, 1.8, 3.4],
];

struct BuiltIn {
    id: u32,
    version: u32,
    name: &'static str,
    goal: &'static str,
    task: Task,
    duration: Milliseconds,
    stars: [f64; 2],
    build: fn() -> World,
}

const BUILT_IN: [BuiltIn; 7] = [
    BuiltIn {
        id: 1,
        version: 3,
        name: "Pass it on",
        goal: "Make the muscle fire once for every spike from the sensor, as soon as you can.",
        task: Task::Relay,
        duration: COURSE_DURATION,
        stars: [9.0, 7.0],
        build: pass_it_on,
    },
    BuiltIn {
        id: 2,
        version: 10,
        name: "Both at once",
        goal: "Make the creature tuck its wheels in at gates, which bend whiskers A and B together, but not at reeds, which bend only one.",
        task: Task::Coincidence,
        duration: COURSE_DURATION,
        stars: [87.0, 94.0],
        build: both_at_once,
    },
    BuiltIn {
        id: 3,
        version: 4,
        name: "Keep the beat",
        goal: "After the start signal, make the muscle fire on its own, 30 times a second, as evenly as you can.",
        task: Task::Rhythm { rate: BEAT_RATE },
        duration: Milliseconds(1500.0),
        stars: [1.2, 0.6],
        build: keep_the_beat,
    },
    BuiltIn {
        id: 4,
        version: 2,
        name: "Fire together",
        goal: "Strengthen the learning synapse until the sensor can make the learner fire on its own.",
        task: Task::Learning,
        duration: Milliseconds(3000.0),
        stars: [1500.0, 900.0],
        build: fire_together,
    },
    BuiltIn {
        id: 7,
        version: 5,
        name: "Only together",
        goal: "This tuck muscle fires at any single spike. Make the creature tuck in only at gates, which bend whiskers A and B together.",
        task: Task::Coincidence,
        duration: COURSE_DURATION,
        stars: [87.0, 94.0],
        build: only_together,
    },
    BuiltIn {
        id: 5,
        version: 2,
        name: "Find the food",
        goal: "Wire the eyes to the motors so the creature finds the glowing food quickly.",
        task: Task::FindFood,
        duration: Milliseconds(8000.0),
        stars: [1.6, 1.25],
        build: find_the_food,
    },
    BuiltIn {
        id: 6,
        version: 3,
        name: "Forage",
        goal: "Food grows back somewhere else when it is eaten. Eat as much as you can.",
        task: Task::Forage { food: 6 },
        duration: Milliseconds(6000.0),
        stars: [10.0, 12.0],
        build: forage,
    },
];

pub fn challenges() -> Vec<Challenge> {
    BUILT_IN
        .iter()
        .enumerate()
        .map(|(index, built_in)| Challenge {
            id: built_in.id,
            version: built_in.version,
            rules: Rules {
                name: built_in.name.to_owned(),
                goal: built_in.goal.to_owned(),
                task: built_in.task,
                duration: built_in.duration,
                stars: built_in.stars,
                elements: built_in.task.default_elements(),
            },
            built_in: Some(index),
        })
        .collect()
}

pub fn build(index: usize) -> World {
    BUILT_IN
        .get(index)
        .map_or_else(World::new, |built_in| (built_in.build)())
}

fn at(up: f32, right: f32) -> Vec3 {
    Vec3::new(up, 0.0, right)
}

pub fn lock(world: &mut World, entity: Entity, part: ChallengePart, label: &str) {
    let _ = world.remove_one::<Deletable>(entity);
    let _ = world.insert(
        entity,
        (
            Locked,
            part,
            Label {
                text: label.to_owned(),
            },
        ),
    );
}

fn lock_connection(world: &mut World, from: Entity, to: Entity) -> Entity {
    let connection = spawn_connection(world, from, to);
    let _ = world.remove_one::<Deletable>(connection);
    let _ = world.insert_one(connection, Locked);
    connection
}

fn place(
    world: &mut World,
    element: Element,
    position: Vec3,
    part: ChallengePart,
    label: &str,
) -> Entity {
    let entity = element.spawn(world, position);
    lock(world, entity, part, label);
    entity
}

fn fixed(world: &mut World, element: Element, position: Vec3) -> Entity {
    let entity = element.spawn(world, position);
    let _ = world.remove_one::<Deletable>(entity);
    let _ = world.insert_one(entity, Locked);
    entity
}

fn poisson(world: &mut World, position: Vec3, rate: Hertz, label: &str) -> Entity {
    let generator = fixed(
        world,
        Element::Stimulus(Stimulus::PoissonGenerator),
        position,
    );
    let _ = world.insert_one(
        generator,
        Label {
            text: label.to_owned(),
        },
    );
    if let Ok(mut poisson) = world.get::<&mut PoissonGenerator>(generator) {
        poisson.rate = rate;
    }
    generator
}

fn poisson_part(
    world: &mut World,
    position: Vec3,
    rate: Hertz,
    part: ChallengePart,
    label: &str,
) -> Entity {
    let generator = poisson(world, position, rate, label);
    let _ = world.insert_one(generator, part);
    generator
}

pub fn learning_synapse(world: &mut World, from: Entity, to: Entity) -> Entity {
    let synapse = lock_connection(world, from, to);
    let _ = world.insert(synapse, (LEARNED, Plasticity::starting_at(STARTING_WEIGHT)));
    if let Ok(mut current) = world.get::<&mut CurrentSynapse>(synapse) {
        current.delay = LEARNING_DELAY;
    }
    synapse
}

fn driven(world: &mut World, element: Element, above: Vec3) -> Entity {
    let below = above - at(DRIVEN_BELOW, 0.0);
    let neuron = fixed(world, element, below);
    let source = fixed(
        world,
        Element::Stimulus(Stimulus::CurrentSource),
        below + at(0.0, SOURCE_BESIDE),
    );
    lock_connection(world, source, neuron);
    neuron
}

fn given_source(world: &mut World, position: Vec3) {
    let source = fixed(world, Element::Stimulus(Stimulus::CurrentSource), position);
    let _ = world.insert_one(source, ALWAYS_ON);
}

pub fn default_part(world: &mut World, task: Task, role: &Role, row: usize) -> Option<Entity> {
    let element = match (task, role.part) {
        _ if role.kind == RoleKind::Synapse => return None,
        (Task::Rhythm { .. }, START) => Element::Stimulus(Stimulus::TouchSensor),
        (Task::Coincidence, LEFT | RIGHT) | (Task::Relay | Task::Learning, SENSOR) => {
            Element::Stimulus(Stimulus::PoissonGenerator)
        }
        _ => Element::ExcitatoryNeuron,
    };
    let right = if element.is_stimulus() { -8.0 } else { 8.0 };
    let position = at(6.0 - 6.0 * row as f32, right);
    let entity = place(world, element, position, role.part, role.name);
    if (task, role.part) == (Task::Coincidence, BOTH_MUSCLE) {
        given_source(world, at(position.x, 0.0));
    }
    if let Ok(mut poisson) = world.get::<&mut PoissonGenerator>(entity) {
        poisson.rate = match task {
            Task::Relay => RELAY_RATE,
            _ => Hertz(20.0),
        };
    }
    Some(entity)
}

fn pass_it_on() -> World {
    let mut world = World::new();
    let sensor = place(
        &mut world,
        Element::ExcitatoryNeuron,
        at(0.0, -8.0),
        SENSOR,
        "Sensor",
    );
    let muscle = place(
        &mut world,
        Element::ExcitatoryNeuron,
        at(0.0, 8.0),
        MUSCLE,
        "Muscle",
    );
    let obstacles: Vec<Vec<(f32, Obstacle)>> = GATES
        .iter()
        .map(|leg| leg.iter().map(|&into| (into, Obstacle::Gate)).collect())
        .collect();
    spawn_course(&mut world, &[(sensor, Side::Left)], muscle, &obstacles);
    world
}

fn coincidence() -> (World, Vec3) {
    let mut world = World::new();
    let a = place(
        &mut world,
        Element::ExcitatoryNeuron,
        at(5.0, -8.0),
        LEFT,
        "A",
    );
    let b = place(
        &mut world,
        Element::ExcitatoryNeuron,
        at(-5.0, -8.0),
        RIGHT,
        "B",
    );
    let position = at(0.0, 10.0);
    let muscle = place(
        &mut world,
        Element::ExcitatoryNeuron,
        position,
        BOTH_MUSCLE,
        "Muscle",
    );
    let obstacles: Vec<Vec<(f32, Obstacle)>> = COURSE
        .iter()
        .map(|leg| {
            leg.iter()
                .enumerate()
                .map(|(index, &obstacle)| (TOUCH_INTO_LEG + TOUCH_SPACING * index as f32, obstacle))
                .collect()
        })
        .collect();
    spawn_course(
        &mut world,
        &[(a, Side::Left), (b, Side::Right)],
        muscle,
        &obstacles,
    );
    (world, position)
}

fn spawn_course(
    world: &mut World,
    whiskers: &[(Entity, Side)],
    muscle: Entity,
    obstacles: &[Vec<(f32, Obstacle)>],
) {
    world.spawn((Arena {
        half_width: COURSE_ARENA,
    },));
    let legs: Vec<Leg> = (0..obstacles.len())
        .map(|index| Leg {
            straight: LEG_STRAIGHT + if index == 0 { FIRST_LEAD } else { 0.0 },
            turn: TURNS_DEGREES
                .get(index)
                .map_or(0.0, |turn| turn.to_radians()),
        })
        .collect();
    let route = Route {
        start: COURSE_START,
        legs: legs.clone(),
        speed: COURSE_SPEED,
        ..Route::default()
    };
    let (position, heading) = route.pose(0.0);
    let vehicle = world.spawn((
        Vehicle {
            position,
            heading,
            ..Vehicle::default()
        },
        route.clone(),
        Locked,
        VEHICLE,
        Label::default(),
    ));
    for &(whisker, side) in whiskers {
        let _ = world.insert_one(whisker, Whisker::new(vehicle, side));
    }
    let _ = world.insert_one(muscle, Tuck { vehicle });
    let mut leg_start = 0.0;
    for (number, (leg, obstacles)) in legs.iter().zip(obstacles).enumerate() {
        let lead = if number == 0 { FIRST_LEAD } else { 0.0 };
        for &(into, obstacle) in obstacles {
            let touched = leg_start + lead + into;
            match obstacle {
                Obstacle::Gate => {
                    for side in [Side::Left, Side::Right] {
                        world.spawn((Post {
                            position: route.touched_beside(side, GATE_OFFSET, touched),
                            ..Post::default()
                        },));
                    }
                }
                Obstacle::Left => spawn_reed(world, &route, Side::Left, touched),
                Obstacle::Right => spawn_reed(world, &route, Side::Right, touched),
            }
        }
        leg_start += leg.straight + leg.turn.abs() * TURN_RADIUS;
    }
}

fn spawn_reed(world: &mut World, route: &Route, side: Side, touched: f32) {
    let position = route.touched_beside(side, POST_OFFSET, touched);
    let ahead = route.direction_near(position);
    let inward = -ahead.perp() * side.leftward();
    let tip = (inward + ahead * REED_FORWARD).normalize() * REED_LENGTH;
    world.spawn((
        Post {
            position,
            ..Post::default()
        },
        Reed { tip, flat: None },
    ));
}

fn both_at_once() -> World {
    let (mut world, _) = coincidence();
    given_source(&mut world, at(-5.0, 1.0));
    world
}

fn only_together() -> World {
    let (mut world, position) = coincidence();
    let firing = driven(&mut world, Element::ExcitatoryNeuron, position);
    lock(&mut world, firing, ALWAYS_ON, "Pacemaker");
    world
}

fn keep_the_beat() -> World {
    let mut world = World::new();
    place(
        &mut world,
        Element::Stimulus(Stimulus::TouchSensor),
        at(0.0, -8.0),
        START,
        "Start",
    );
    let muscle = place(
        &mut world,
        Element::ExcitatoryNeuron,
        at(0.0, 8.0),
        MUSCLE,
        "Muscle",
    );
    world.spawn((Arena {
        half_width: BELT_ARENA,
    },));
    world.spawn((Treadmill {
        back: BELT_BACK,
        front: BELT_FRONT,
        speed: STRIDE * BEAT_RATE.0 as f32,
        ..Treadmill::default()
    },));
    let vehicle = world.spawn((
        Vehicle::default(),
        Walker {
            stride: STRIDE,
            ..Walker::default()
        },
        Locked,
        VEHICLE,
        Label::default(),
    ));
    let _ = world.insert_one(muscle, Stride { vehicle });
    world
}

fn fire_together() -> World {
    let mut world = World::new();
    let sensor = poisson_part(&mut world, at(0.0, -10.0), Hertz(20.0), SENSOR, "Sensor");
    let learner = place(
        &mut world,
        Element::ExcitatoryNeuron,
        at(0.0, 10.0),
        LEARNER,
        "Learner",
    );
    learning_synapse(&mut world, sensor, learner);
    gauge(&mut world, learner, at(0.0, 10.0 + GAUGE_BESIDE));
    world
}

fn gauge(world: &mut World, neuron: Entity, position: Vec3) {
    let meter = Meter::Voltmeter.spawn(world, position);
    let wire = Meter::Voltmeter.wire(world, neuron, meter);
    for entity in [meter, wire] {
        let _ = world.remove_one::<Deletable>(entity);
        let _ = world.insert_one(entity, Locked);
    }
    let _ = world.insert(
        meter,
        (
            ThresholdLine,
            VoltmeterRange {
                minimum: GAUGE_LOWEST,
                maximum: GAUGE_HIGHEST,
            },
        ),
    );
}

pub fn spawn_creature(world: &mut World) {
    world.spawn((Arena {
        half_width: CREATURE_ARENA,
    },));
    let vehicle = world.spawn((
        Vehicle::default(),
        Meals::default(),
        Locked,
        VEHICLE,
        Label::default(),
    ));
    let sides = [
        (Side::Left, -6.0, 0u32, "Left"),
        (Side::Right, 6.0, 1u32, "Right"),
    ];
    for (side, right, offset, name) in sides {
        let eye = spawn_light_sensor(world, vehicle, side, at(9.0, right));
        lock(world, eye, ChallengePart(offset), &format!("{name} eye"));
        let motor = place(
            world,
            Element::ExcitatoryNeuron,
            at(-3.0, right),
            ChallengePart(2 + offset),
            &format!("{name} motor"),
        );
        let wheel = spawn_wheel(world, vehicle, side, at(-10.0, right));
        lock(
            world,
            wheel,
            ChallengePart(4 + offset),
            &format!("{name} wheel"),
        );
        let wire = spawn_wheel_wire(world, motor, wheel);
        let _ = world.remove_one::<Deletable>(wire);
        let _ = world.insert_one(wire, Locked);
    }
}

fn find_the_food() -> World {
    let mut world = World::new();
    spawn_creature(&mut world);
    scatter_food(&mut world, 1, false, 1);
    world
}

fn forage() -> World {
    let mut world = World::new();
    spawn_creature(&mut world);
    scatter_food(&mut world, 6, true, 1);
    world
}
