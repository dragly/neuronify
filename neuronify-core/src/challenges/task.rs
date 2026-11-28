use glam::Vec2;
use hecs::{Entity, World};
use serde::{Deserialize, Serialize};

use super::trial::{Dice, Record};
use super::{median, Better, Mark, Outcome, Score};
use crate::arena::{scatter_food, Arena, Food, Light, Meals, Vehicle};
use crate::components::*;
use crate::elements::Element;
use crate::stimuli::Stimulus;

pub const SENSOR: ChallengePart = ChallengePart(0);
pub const MUSCLE: ChallengePart = ChallengePart(1);
pub const LEFT: ChallengePart = ChallengePart(0);
pub const RIGHT: ChallengePart = ChallengePart(1);
pub const BOTH_MUSCLE: ChallengePart = ChallengePart(3);
pub const ALWAYS_ON: ChallengePart = ChallengePart(4);
pub const START: ChallengePart = ChallengePart(0);
pub const LEARNER: ChallengePart = ChallengePart(1);
pub const LEARNED: ChallengePart = ChallengePart(2);
pub const VEHICLE: ChallengePart = ChallengePart(10);

const RELAY_WINDOW: Milliseconds = Milliseconds(15.0);
const RELAY_HITS: f64 = 0.8;
const RELAY_EXTRAS: f64 = 0.2;
const COINCIDENCE: Milliseconds = Milliseconds(3.0);
const RESPONSE_WINDOW: Milliseconds = Milliseconds(15.0);
const COINCIDENCE_PASS: f64 = 80.0;
const MISHAP_SHOWN: Milliseconds = Milliseconds(100.0);
const BEAT_SETTLING: Milliseconds = Milliseconds(200.0);
const BEAT_TOLERANCE: f64 = 0.25;
const KICK_AT: Milliseconds = Milliseconds(20.0);
const LEARNED_WEIGHT: f64 = 0.9;
const STALLED: Milliseconds = Milliseconds(500.0);
pub const STARTING_WEIGHT: f64 = 0.1;
const FOOD_DISTANCE: f32 = 6.0;
const DEFAULT_ARENA: f32 = 8.0;
const RUNS: usize = 15;
const CREATURE_RUNS: usize = 31;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleKind {
    Element,
    Synapse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Role {
    pub part: ChallengePart,
    pub name: &'static str,
    pub kind: RoleKind,
}

const fn role(part: ChallengePart, name: &'static str) -> Role {
    Role {
        part,
        name,
        kind: RoleKind::Element,
    }
}

const RELAY_ROLES: [Role; 2] = [role(SENSOR, "Sensor"), role(MUSCLE, "Muscle")];
const COINCIDENCE_ROLES: [Role; 3] = [
    role(LEFT, "A"),
    role(RIGHT, "B"),
    role(BOTH_MUSCLE, "Muscle"),
];
const RHYTHM_ROLES: [Role; 2] = [role(START, "Start"), role(MUSCLE, "Muscle")];
const LEARNING_ROLES: [Role; 3] = [
    role(SENSOR, "Sensor"),
    role(LEARNER, "Learner"),
    Role {
        part: LEARNED,
        name: "Learning synapse",
        kind: RoleKind::Synapse,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub enum Task {
    Relay,
    Coincidence,
    Rhythm { rate: Hertz },
    Learning,
    FindFood,
    Forage { food: u32 },
}

impl Task {
    pub const KINDS: [Task; 6] = [
        Task::Relay,
        Task::Coincidence,
        Task::Rhythm { rate: Hertz(30.0) },
        Task::Learning,
        Task::FindFood,
        Task::Forage { food: 6 },
    ];

    pub fn kind_name(self) -> &'static str {
        match self {
            Task::Relay => "Pass spikes on",
            Task::Coincidence => "Detect coincidences",
            Task::Rhythm { .. } => "Keep a rhythm",
            Task::Learning => "Learn by firing together",
            Task::FindFood => "Find food",
            Task::Forage { .. } => "Forage",
        }
    }

    pub fn is_kind_of(self, other: Task) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    pub fn roles(self) -> &'static [Role] {
        match self {
            Task::Relay => &RELAY_ROLES,
            Task::Coincidence => &COINCIDENCE_ROLES,
            Task::Rhythm { .. } => &RHYTHM_ROLES,
            Task::Learning => &LEARNING_ROLES,
            Task::FindFood | Task::Forage { .. } => &[],
        }
    }

    pub fn needs_creature(self) -> bool {
        matches!(self, Task::FindFood | Task::Forage { .. })
    }

    pub fn default_duration(self) -> Milliseconds {
        match self {
            Task::Relay => Milliseconds(2000.0),
            Task::Coincidence => Milliseconds(4000.0),
            Task::Rhythm { .. } => Milliseconds(1500.0),
            Task::Learning => Milliseconds(3000.0),
            Task::FindFood => Milliseconds(8000.0),
            Task::Forage { .. } => Milliseconds(6000.0),
        }
    }

    pub fn default_stars(self) -> [f64; 2] {
        match self {
            Task::Relay => [9.0, 7.0],
            Task::Coincidence => [87.0, 94.0],
            Task::Rhythm { .. } => [1.2, 0.6],
            Task::Learning => [1500.0, 900.0],
            Task::FindFood => [1.6, 1.25],
            Task::Forage { .. } => [10.0, 12.0],
        }
    }

    pub fn marks(self, duration: Milliseconds) -> std::ops::RangeInclusive<f64> {
        match self {
            Task::Relay => 0.5..=RELAY_WINDOW.0,
            Task::Coincidence => COINCIDENCE_PASS..=100.0,
            Task::Rhythm { .. } => 0.05..=5.0,
            Task::Learning => 0.0..=duration.0,
            Task::FindFood => 0.0..=duration.to_seconds().0,
            Task::Forage { .. } => 1.0..=40.0,
        }
    }

    pub fn default_elements(self) -> Vec<Element> {
        let neurons = [Element::ExcitatoryNeuron, Element::InhibitoryNeuron];
        match self {
            Task::Relay | Task::Coincidence | Task::Learning => neurons.to_vec(),
            Task::Rhythm { .. } | Task::FindFood | Task::Forage { .. } => neurons
                .into_iter()
                .chain([
                    Element::AdaptiveNeuron,
                    Element::Stimulus(Stimulus::CurrentSource),
                ])
                .collect(),
        }
    }

    pub fn score(self, stars: [f64; 2]) -> Score {
        let (unit, better, decimals, spread) = match self {
            Task::Relay => ("ms", Better::Lower, 1, false),
            Task::Coincidence => ("%", Better::Higher, 0, false),
            Task::Rhythm { .. } => ("Hz", Better::Lower, 2, true),
            Task::Learning => ("ms", Better::Lower, 0, false),
            Task::FindFood => ("s", Better::Lower, 2, false),
            Task::Forage { .. } => ("", Better::Higher, 0, false),
        };
        Score {
            unit,
            better,
            stars,
            decimals,
            spread,
        }
    }

    pub fn requirement(self, duration: Milliseconds) -> String {
        let seconds = short(duration.to_seconds().0);
        match self {
            Task::Relay => format!(
                "Fire the muscle within {} ms of at least {:.0} % of the sensor's spikes, \
                 with at most {:.0} % extra spikes.",
                short(RELAY_WINDOW.0),
                100.0 * RELAY_HITS,
                100.0 * RELAY_EXTRAS,
            ),
            Task::Coincidence => format!(
                "When A and B spike within {} ms of each other, fire the muscle within {} ms. \
                 Stay quiet after a lone spike. Pass with {:.0} % right.",
                short(COINCIDENCE.0),
                short(RESPONSE_WINDOW.0),
                COINCIDENCE_PASS,
            ),
            Task::Rhythm { rate } => {
                let beat = rate.period();
                format!(
                    "From {} s on, fire the muscle {} times a second, \
                     with every gap between {:.0} and {:.0} ms.",
                    short(BEAT_SETTLING.to_seconds().0),
                    short(rate.0),
                    (beat * (1.0 - BEAT_TOLERANCE)).0,
                    (beat * (1.0 + BEAT_TOLERANCE)).0,
                )
            }
            Task::Learning => format!(
                "Strengthen the learning synapse from {:.0} % to {:.0} % within {seconds} s.",
                100.0 * STARTING_WEIGHT,
                100.0 * LEARNED_WEIGHT,
            ),
            Task::FindFood => format!("Reach the food within {seconds} s."),
            Task::Forage { food } => format!(
                "Eat at least once in {seconds} s. {food} pieces of food are out at a time."
            ),
        }
    }

    pub fn measure(self) -> &'static str {
        match self {
            Task::Relay => "Median delay",
            Task::Coincidence => "Right answers",
            Task::Rhythm { .. } => "Rate error",
            Task::Learning => "Time to learn",
            Task::FindFood => "Time to the food",
            Task::Forage { .. } => "Meals",
        }
    }

    pub fn runs(self) -> usize {
        match self.needs_creature() {
            true => CREATURE_RUNS,
            false => RUNS,
        }
    }

    pub fn kick(self) -> Option<(ChallengePart, Milliseconds)> {
        match self {
            Task::Rhythm { .. } => Some((START, KICK_AT)),
            _ => None,
        }
    }

    pub fn reset(self, world: &mut World) {
        if self != Task::Learning {
            return;
        }
        for (part, plasticity) in world.query_mut::<(&ChallengePart, &mut Plasticity)>() {
            if *part == LEARNED {
                plasticity.weight = STARTING_WEIGHT * plasticity.ceiling;
            }
        }
    }

    pub fn vary(self, world: &mut World, dice: &mut Dice) {
        match self {
            Task::FindFood => one_food(world, dice),
            Task::Forage { food } => food_that_grows_back(world, dice, food),
            _ => {}
        }
    }

    pub fn finished(self, record: &Record) -> bool {
        let shown = record
            .mishap
            .is_some_and(|at| record.duration >= at + MISHAP_SHOWN);
        shown
            || match self {
                Task::Learning => learned_at(record).is_some() || stalled(record),
                Task::FindFood => !record.meals.is_empty(),
                _ => false,
            }
    }

    pub fn events(self, record: &Record) -> Vec<Mark> {
        let mut marks = match self {
            Task::Relay => relay_marks(record),
            Task::Coincidence => coincidence_events(record)
                .into_iter()
                .map(|event| Mark {
                    time: event.time,
                    right: event.answered == event.together,
                })
                .collect(),
            Task::Rhythm { rate } => beat_marks(record, rate),
            Task::Learning => learned_at(record)
                .map(|time| Mark { time, right: true })
                .into_iter()
                .collect(),
            Task::FindFood | Task::Forage { .. } => record
                .meals
                .iter()
                .map(|&time| Mark { time, right: true })
                .collect(),
        };
        marks.sort_by(|a, b| a.time.0.total_cmp(&b.time.0));
        marks
    }

    pub fn judge(self, record: &Record) -> Outcome {
        let outcome = match self {
            Task::Relay => judge_relay(record),
            Task::Coincidence => judge_coincidence(record),
            Task::Rhythm { rate } => judge_beat(record, rate),
            Task::Learning => judge_learning(record),
            Task::FindFood => judge_first_meal(record),
            Task::Forage { .. } => judge_meals(record),
        };
        Outcome {
            succeeded: outcome.succeeded && record.mishap.is_none(),
            ..outcome
        }
    }
}

fn short(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn answers(
    sent: &[Milliseconds],
    fired: &[Milliseconds],
    window: Milliseconds,
) -> Vec<Option<usize>> {
    let mut used = vec![false; fired.len()];
    sent.iter()
        .map(|&time| {
            let found = (0..fired.len()).find(|&index| {
                !used[index] && fired[index] > time && fired[index] <= time + window
            });
            if let Some(index) = found {
                used[index] = true;
            }
            found
        })
        .collect()
}

fn matched(
    sent: &[Milliseconds],
    fired: &[Milliseconds],
    window: Milliseconds,
) -> Vec<Milliseconds> {
    answers(sent, fired, window)
        .into_iter()
        .zip(sent)
        .filter_map(|(found, &time)| found.map(|index| fired[index] - time))
        .collect()
}

fn relay_marks(record: &Record) -> Vec<Mark> {
    let sent = record.spikes_of(SENSOR);
    let fired = record.spikes_of(MUSCLE);
    let found = answers(&sent, &fired, RELAY_WINDOW);
    let answering: Vec<usize> = found.iter().flatten().copied().collect();
    let extras = fired
        .iter()
        .enumerate()
        .filter(|(index, _)| !answering.contains(index))
        .map(|(_, &time)| Mark { time, right: false });
    sent.iter()
        .zip(&found)
        .map(|(&time, found)| Mark {
            time,
            right: found.is_some(),
        })
        .chain(extras)
        .collect()
}

fn judge_relay(record: &Record) -> Outcome {
    let sent = record.spikes_of(SENSOR);
    let fired = record.spikes_of(MUSCLE);
    let delays = matched(&sent, &fired, RELAY_WINDOW);
    let hits = delays.len() as f64 / sent.len().max(1) as f64;
    let extras = fired.len().saturating_sub(delays.len()) as f64 / sent.len().max(1) as f64;
    let delays: Vec<f64> = delays.iter().map(|delay| delay.0).collect();
    Outcome {
        succeeded: !sent.is_empty() && hits >= RELAY_HITS && extras <= RELAY_EXTRAS,
        score: median(&delays),
    }
}

struct Event {
    time: Milliseconds,
    together: bool,
    answered: bool,
}

fn coincidence_events(record: &Record) -> Vec<Event> {
    let a = record.spikes_of(LEFT);
    let b = record.spikes_of(RIGHT);
    let fired = record.spikes_of(BOTH_MUSCLE);
    let mut events: Vec<Event> = Vec::new();
    let mut b_used = vec![false; b.len()];
    let event = |time, together| Event {
        time,
        together,
        answered: false,
    };
    for &time in &a {
        let partner = b
            .iter()
            .enumerate()
            .find(|&(index, &other)| !b_used[index] && (other - time).abs() <= COINCIDENCE);
        match partner {
            Some((index, &other)) => {
                b_used[index] = true;
                events.push(event(time.max(other), true));
            }
            None => events.push(event(time, false)),
        }
    }
    for (index, &time) in b.iter().enumerate() {
        if !b_used[index] {
            events.push(event(time, false));
        }
    }
    events.sort_by(|a, b| a.time.0.total_cmp(&b.time.0));
    for &spike in &fired {
        let answers = |event: &Event| event.time < spike && spike <= event.time + RESPONSE_WINDOW;
        let together = events
            .iter()
            .rposition(|event| event.together && answers(event) && !event.answered);
        if let Some(index) = together.or_else(|| events.iter().rposition(answers)) {
            events[index].answered = true;
        }
    }
    events
}

fn judge_coincidence(record: &Record) -> Outcome {
    let events = coincidence_events(record);
    let rate = |together: bool, wanted: bool| {
        let (count, right) = events
            .iter()
            .filter(|event| event.together == together)
            .fold((0, 0), |(count, right), event| {
                (count + 1, right + usize::from(event.answered == wanted))
            });
        (count, right as f64 / count.max(1) as f64)
    };
    let (together, hits) = rate(true, true);
    let (alone, rejections) = rate(false, false);
    let accuracy = 50.0 * (hits + rejections);
    Outcome {
        succeeded: together > 0 && alone > 0 && accuracy >= COINCIDENCE_PASS,
        score: accuracy,
    }
}

fn settled_beats(record: &Record) -> Vec<Milliseconds> {
    record
        .spikes_of(MUSCLE)
        .into_iter()
        .filter(|&time| time >= BEAT_SETTLING)
        .collect()
}

fn in_time(interval: Milliseconds, beat: Milliseconds) -> bool {
    (interval - beat).abs() <= beat * BEAT_TOLERANCE
}

fn beat_marks(record: &Record, rate: Hertz) -> Vec<Mark> {
    let beat = rate.period();
    settled_beats(record)
        .windows(2)
        .map(|pair| Mark {
            time: pair[1],
            right: in_time(pair[1] - pair[0], beat),
        })
        .collect()
}

fn judge_beat(record: &Record, rate: Hertz) -> Outcome {
    let beat = rate.period();
    let spikes = settled_beats(record);
    let intervals: Vec<Milliseconds> = spikes.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let expected = ((record.duration - BEAT_SETTLING) / beat) as usize;
    let steady = intervals.iter().all(|&interval| in_time(interval, beat));
    let error = match intervals.is_empty() {
        true => f64::INFINITY,
        false => (intervals
            .iter()
            .map(|&interval| ((1.0 / interval.to_seconds()).0 - rate.0).powi(2))
            .sum::<f64>()
            / intervals.len() as f64)
            .sqrt(),
    };
    Outcome {
        succeeded: steady && intervals.len() + 3 >= expected,
        score: error,
    }
}

fn stalled(record: &Record) -> bool {
    let mut highest = f64::NEG_INFINITY;
    let mut since = Milliseconds::ZERO;
    for &(time, weight) in &record.weights {
        if weight > highest {
            highest = weight;
            since = time;
        }
    }
    record.duration - since >= STALLED
}

fn learned_at(record: &Record) -> Option<Milliseconds> {
    record
        .weights
        .iter()
        .find(|&&(_, weight)| weight >= LEARNED_WEIGHT)
        .map(|&(time, _)| time)
}

fn judge_learning(record: &Record) -> Outcome {
    match learned_at(record) {
        Some(time) => Outcome {
            succeeded: true,
            score: time.0,
        },
        None => Outcome {
            succeeded: false,
            score: f64::INFINITY,
        },
    }
}

fn judge_first_meal(record: &Record) -> Outcome {
    match record.meals.first() {
        Some(time) => Outcome {
            succeeded: true,
            score: time.to_seconds().0,
        },
        None => Outcome {
            succeeded: false,
            score: f64::INFINITY,
        },
    }
}

fn judge_meals(record: &Record) -> Outcome {
    Outcome {
        succeeded: !record.meals.is_empty(),
        score: record.meals.len() as f64,
    }
}

fn place_creature(world: &mut World, dice: &mut Dice) -> f32 {
    let half_width = world
        .query_mut::<&Arena>()
        .into_iter()
        .next()
        .map_or(DEFAULT_ARENA, |arena| arena.half_width);
    let inside = 0.5 * half_width as f64;
    for (vehicle, meals) in world.query_mut::<(&mut Vehicle, &mut Meals)>() {
        vehicle.position = Vec2::new(
            dice.between(-inside, inside) as f32,
            dice.between(-inside, inside) as f32,
        );
        vehicle.heading = dice.between(-std::f64::consts::PI, std::f64::consts::PI) as f32;
        meals.random = dice.roll();
    }
    let foods: Vec<Entity> = world
        .query_mut::<(Entity, &Food)>()
        .into_iter()
        .map(|(entity, _)| entity)
        .collect();
    for food in foods {
        let _ = world.despawn(food);
    }
    half_width
}

fn one_food(world: &mut World, dice: &mut Dice) {
    let half_width = place_creature(world, dice);
    let start = world
        .query_mut::<&Vehicle>()
        .into_iter()
        .next()
        .map_or(Vec2::ZERO, |vehicle| vehicle.position);
    let inside = 0.9 * half_width;
    let distance = FOOD_DISTANCE.min(1.4 * half_width);
    let mut position = start;
    for _ in 0..64 {
        let bearing = dice.between(-std::f64::consts::PI, std::f64::consts::PI) as f32;
        position = start + Vec2::from_angle(bearing) * distance;
        if position.abs().max_element() <= inside {
            break;
        }
    }
    world.spawn((Light { position }, Food { grows_back: false }));
}

fn food_that_grows_back(world: &mut World, dice: &mut Dice, food: u32) {
    place_creature(world, dice);
    scatter_food(world, food as usize, true, dice.roll());
}
