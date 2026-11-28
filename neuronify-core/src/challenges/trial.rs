use std::collections::HashMap;

use hecs::{Entity, World};

use super::{median, Challenge, Outcome};
use crate::arena::{set_off, start_creatures, Meals, Post, Route, Vehicle, Wheel};
use crate::components::*;
use crate::constants::{DEFAULT_SPEED, DT};
use crate::serialization::{load, save, Meta};
use crate::simulation::{step_simulation, Engine};
use crate::stimuli::regular_spike_generator::RegularSpikeGenerator;
use crate::stimuli::GeneratorDynamics;

const CHUNK: u32 = 400;
const ARENA_CHUNK: u32 = 40;
const VOLTAGE_SCATTER: Millivolts = Millivolts(5.0);
const RESISTANCE_SCATTER: f64 = 0.02;
const DELAY_SCATTER: Milliseconds = Milliseconds(0.25);
const ROUTE_SCATTER: f32 = 0.05;
const POST_SCATTER: f32 = 0.025;

#[derive(Clone, Copy, Debug)]
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed)
    }

    pub fn fresh() -> Dice {
        Dice::new(fresh_seed())
    }

    pub fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn uniform(&mut self) -> f64 {
        (self.roll() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.uniform()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn fresh_seed() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos() as u64);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    Dice::new(nanos ^ count.rotate_left(32)).roll()
}

#[cfg(target_arch = "wasm32")]
fn fresh_seed() -> u64 {
    let high = (js_sys::Math::random() * u32::MAX as f64) as u64;
    let low = (js_sys::Math::random() * u32::MAX as f64) as u64;
    Dice::new((high << 32) ^ low ^ js_sys::Date::now() as u64).roll()
}

#[derive(Clone, Debug, Default)]
pub struct Record {
    pub duration: Milliseconds,
    pub spikes: Vec<(ChallengePart, Milliseconds)>,
    pub weights: Vec<(Milliseconds, f64)>,
    pub meals: Vec<Milliseconds>,
    pub mishap: Option<Milliseconds>,
}

impl Record {
    pub fn spikes_of(&self, part: ChallengePart) -> Vec<Milliseconds> {
        self.spikes
            .iter()
            .filter(|(of, _)| *of == part)
            .map(|&(_, time)| time)
            .collect()
    }

    pub fn weight(&self) -> f64 {
        self.weights.last().map_or(0.0, |&(_, weight)| weight)
    }
}

pub struct Run {
    world: World,
    engine: Engine,
    time: Milliseconds,
    parts: HashMap<Entity, ChallengePart>,
    plastic: Option<Entity>,
    vehicle: Option<Entity>,
    script: Vec<(Entity, Milliseconds)>,
    fired: usize,
    steps: u64,
    eaten: u32,
    pub record: Record,
    pub done: bool,
}

impl Run {
    pub fn new(world: World, script: &[(ChallengePart, Milliseconds)]) -> Run {
        let parts: HashMap<Entity, ChallengePart> = world
            .query::<(Entity, &ChallengePart)>()
            .iter()
            .map(|(entity, part)| (entity, *part))
            .collect();
        let plastic = world
            .query::<(Entity, &ChallengePart)>()
            .with::<&Plasticity>()
            .iter()
            .min_by_key(|(_, part)| part.0)
            .map(|(entity, _)| entity);
        let vehicle = world
            .query::<(Entity, &Vehicle)>()
            .iter()
            .next()
            .map(|(entity, _)| entity);
        let script = script
            .iter()
            .filter_map(|&(part, at)| {
                parts
                    .iter()
                    .find(|(_, &of)| of == part)
                    .map(|(&entity, _)| (entity, at))
            })
            .collect();
        let mut run = Run {
            world,
            engine: Engine::default(),
            time: Milliseconds::ZERO,
            parts,
            plastic,
            vehicle,
            script,
            fired: 0,
            steps: 0,
            eaten: 0,
            record: Record::default(),
            done: false,
        };
        run.sample();
        run
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn time(&self) -> Milliseconds {
        self.time
    }

    fn chunk(&self) -> u32 {
        match self.vehicle {
            Some(_) => ARENA_CHUNK,
            None => CHUNK,
        }
    }

    fn room(&self) -> u32 {
        let chunk = self.chunk();
        chunk - (self.steps % u64::from(chunk)) as u32
    }

    pub fn step(&mut self, challenge: &Challenge) -> u32 {
        self.step_at_most(challenge, u32::MAX)
    }

    pub fn step_at_most(&mut self, challenge: &Challenge, most: u32) -> u32 {
        if self.done {
            return 0;
        }
        let duration = challenge.duration();
        let left = ((duration - self.time) / DT).round().max(0.0) as u32;
        if left == 0 {
            self.done = true;
            return 0;
        }
        let mut steps = left.min(most).min(self.room());
        while let Some(&(entity, at)) = self.script.get(self.fired) {
            if self.time >= at {
                self.engine.sync(&mut self.world);
                self.engine.fire(&self.world, entity);
                self.fired += 1;
            } else {
                steps = steps.min(((at - self.time) / DT).ceil().max(1.0) as u32);
                break;
            }
        }
        if steps == 0 {
            return 0;
        }
        step_simulation(
            &mut self.world,
            &mut self.engine,
            &mut self.time,
            steps,
            None,
        );
        self.steps += u64::from(steps);
        for spike in self.engine.spikes() {
            if let Some(&part) = self.parts.get(&spike.entity) {
                self.record.spikes.push((part, spike.time));
            }
        }
        self.sample();
        self.record.duration = self.time;
        if self.time >= duration || challenge.task().finished(&self.record) {
            self.done = true;
        }
        steps
    }

    fn sample(&mut self) {
        if let Some(plastic) = self.plastic {
            if let Ok(plasticity) = self.world.get::<&Plasticity>(plastic) {
                self.record.weights.push((self.time, plasticity.relative()));
            }
        }
        if let Some(vehicle) = self.vehicle {
            if let Ok(meals) = self.world.get::<&Meals>(vehicle) {
                for _ in self.eaten..meals.eaten {
                    self.record.meals.push(self.time);
                }
                self.eaten = meals.eaten;
            }
            if let Ok(creature) = self.world.get::<&Vehicle>(vehicle) {
                self.record.mishap = creature.mishap.map(|mishap| mishap.at);
            }
        }
    }
}

pub struct Trial {
    pub challenge: Challenge,
    pub runs: Vec<Run>,
    seeds: Vec<Dice>,
    outcomes: Vec<Option<Outcome>>,
}

#[derive(Clone, Debug)]
pub struct Verdict {
    pub outcomes: Vec<Outcome>,
    pub records: Vec<Record>,
    pub seeds: Vec<Dice>,
    pub passed: bool,
    pub score: f64,
    pub stars: u8,
}

impl Verdict {
    pub fn shown(&self) -> usize {
        if let Some(failed) = self.outcomes.iter().position(|outcome| !outcome.succeeded) {
            return failed;
        }
        let mut order: Vec<usize> = (0..self.outcomes.len()).collect();
        order.sort_by(|&a, &b| {
            self.outcomes[a]
                .score
                .total_cmp(&self.outcomes[b].score)
                .then(a.cmp(&b))
        });
        order.get(order.len() / 2).copied().unwrap_or(0)
    }
}

impl Trial {
    pub fn new(challenge: &Challenge, circuit: &World, dice: &mut Dice) -> Result<Trial, String> {
        let mut seeds = Vec::new();
        let mut runs = Vec::new();
        for _ in 0..challenge.runs() {
            seeds.push(*dice);
            runs.push(setup(challenge, circuit, dice)?);
        }
        Ok(Trial {
            challenge: challenge.clone(),
            outcomes: vec![None; runs.len()],
            runs,
            seeds,
        })
    }

    pub fn is_done(&self) -> bool {
        self.runs.iter().all(|run| run.done)
    }

    pub fn progress(&self) -> f32 {
        let duration = self.challenge.duration();
        let total = duration * self.runs.len() as f64;
        let done: Milliseconds = self
            .runs
            .iter()
            .map(|run| match run.done {
                true => duration,
                false => run.time,
            })
            .fold(Milliseconds::ZERO, |sum, time| sum + time);
        (done / total).clamp(0.0, 1.0) as f32
    }

    pub fn advance_steps(&mut self, mut steps: u64) {
        while steps > 0 && !self.is_done() {
            steps = steps.saturating_sub(u64::from(self.step_one()));
        }
    }

    pub fn advance_for(&mut self, seconds: Seconds, now: impl Fn() -> Seconds) {
        let start = now();
        while !self.is_done() && now() - start < seconds {
            self.step_one();
        }
    }

    fn step_one(&mut self) -> u32 {
        let Some(index) = self.runs.iter().position(|run| !run.done) else {
            return 0;
        };
        let steps = self.runs[index].step(&self.challenge);
        if self.runs[index].done {
            self.outcomes[index] = Some(self.challenge.task().judge(&self.runs[index].record));
        }
        steps.max(1)
    }

    pub fn run_to_end(&mut self) -> Verdict {
        while !self.is_done() {
            self.step_one();
        }
        self.verdict()
    }

    pub fn verdict(&self) -> Verdict {
        let outcomes: Vec<Outcome> = self
            .runs
            .iter()
            .zip(&self.outcomes)
            .map(|(run, outcome)| {
                outcome.unwrap_or_else(|| self.challenge.task().judge(&run.record))
            })
            .collect();
        let passed = outcomes.iter().all(|outcome| outcome.succeeded);
        let scores: Vec<f64> = outcomes.iter().map(|outcome| outcome.score).collect();
        let score = median(&scores);
        Verdict {
            stars: self.challenge.score().stars(passed, score),
            records: self.runs.iter().map(|run| run.record.clone()).collect(),
            seeds: self.seeds.clone(),
            outcomes,
            passed,
            score,
        }
    }
}

pub fn setup(challenge: &Challenge, circuit: &World, dice: &mut Dice) -> Result<Run, String> {
    let mut world = prepare(challenge, circuit, dice)?;
    set_off(&mut world);
    let script = challenge.script();
    Ok(Run::new(world, &script))
}

pub fn prepare(challenge: &Challenge, circuit: &World, dice: &mut Dice) -> Result<World, String> {
    let bytes = save(circuit, Milliseconds::ZERO, DEFAULT_SPEED, &Meta::default())?;
    let mut world = load(&bytes)?.world;
    restart(challenge, &mut world, dice);
    Ok(world)
}

pub fn restart(challenge: &Challenge, world: &mut World, dice: &mut Dice) {
    reset(world);
    challenge.task().reset(world);
    vary(world, dice);
    challenge.task().vary(world, dice);
    start_creatures(world);
}

fn reset(world: &mut World) {
    let entities: Vec<Entity> = world.iter().map(|entity| entity.entity()).collect();
    for entity in entities {
        let _ = world.remove_one::<NodeState>(entity);
        let _ = world.remove_one::<CableState>(entity);
        let _ = world.remove_one::<SynapseState>(entity);
        let _ = world.remove_one::<PendingEvents>(entity);
    }
    for synapse in world.query_mut::<&mut CurrentSynapse>() {
        synapse.exponential = 0.0;
        synapse.linear = 0.0;
        synapse.triggers.clear();
    }
    for dynamics in world.query_mut::<&mut GeneratorDynamics>() {
        *dynamics = GeneratorDynamics::default();
    }
    for adaptation in world.query_mut::<&mut AdaptationCurrent>() {
        adaptation.conductance = Microsiemens::ZERO;
    }
    for burst in world.query_mut::<&mut BurstCurrent>() {
        burst.boost = Nanoamperes::ZERO;
    }
    for plasticity in world.query_mut::<&mut Plasticity>() {
        *plasticity = Plasticity {
            arrivals: 0.0,
            arrived_at: Milliseconds::ZERO,
            firings: 0.0,
            fired_at: Milliseconds::ZERO,
            ..*plasticity
        };
    }
    for wheel in world.query_mut::<&mut Wheel>() {
        wheel.rate = Hertz::ZERO;
        wheel.turned = 0.0;
        wheel.heard = 0;
    }
    for vehicle in world.query_mut::<&mut Vehicle>() {
        vehicle.trail.clear();
        vehicle.since_trail = Milliseconds::ZERO;
    }
    for meals in world.query_mut::<&mut Meals>() {
        meals.eaten = 0;
    }
}

fn vary(world: &mut World, dice: &mut Dice) {
    Randomness { state: dice.roll() }.set_in(world);
    let neurons: Vec<(Entity, Millivolts)> = world
        .query::<(Entity, &LeakyNeuron)>()
        .iter()
        .map(|(entity, neuron)| (entity, neuron.resting_potential))
        .collect();
    for (entity, rest) in neurons {
        let offset = VOLTAGE_SCATTER * dice.between(-1.0, 1.0);
        let _ = world.insert_one(entity, NodeState::at(rest + offset));
    }
    for leak in world.query_mut::<&mut LeakCurrent>() {
        leak.resistance *= 1.0 + RESISTANCE_SCATTER * dice.between(-1.0, 1.0);
    }
    for synapse in world.query_mut::<&mut CurrentSynapse>() {
        let jitter = DELAY_SCATTER * dice.between(-1.0, 1.0);
        synapse.delay = (synapse.delay + jitter).max(Milliseconds::ZERO);
    }
    for (generator, dynamics) in world
        .query_mut::<(&RegularSpikeGenerator, &mut GeneratorDynamics)>()
        .with::<&Locked>()
    {
        if generator.frequency > Hertz::ZERO {
            dynamics.time_since_fire = generator.frequency.period() * dice.uniform();
        }
    }
    scatter_course(world, dice);
}

fn scatter_course(world: &mut World, dice: &mut Dice) {
    let Some(route) = world.query_mut::<&Route>().into_iter().next().cloned() else {
        return;
    };
    for route in world.query_mut::<&mut Route>() {
        route.shift = ROUTE_SCATTER * dice.between(-1.0, 1.0) as f32;
    }
    for post in world.query_mut::<&mut Post>() {
        let along = route.direction_near(post.position);
        post.position += along * POST_SCATTER * dice.between(-1.0, 1.0) as f32;
    }
}
