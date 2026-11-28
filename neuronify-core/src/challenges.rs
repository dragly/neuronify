pub(crate) mod answers;
mod authoring;
mod ladder;
mod progress;
mod replay;
mod session;
mod task;
mod trial;

use std::sync::LazyLock;

use hecs::World;
use serde::{Deserialize, Serialize};

use crate::components::{ChallengeKey, ChallengePart, ChallengeRules, Milliseconds, Setting};
use crate::elements::Element;
use crate::tools::Tool;

pub use answers::reference;
pub use authoring::{
    add_missing_parts, assign, given, is_complete, is_custom_id, lock_all, missing_roles,
    new_custom, new_custom_id, part_holder, rules_of, set_rules, unlock_all,
};
pub use progress::{Best, Progress};
pub use replay::Replay;
pub use session::Session;
pub use task::{Role, RoleKind, Task, BOTH_MUSCLE, LEFT, RIGHT};
pub use trial::{prepare, restart, setup, Dice, Record, Run, Trial, Verdict};

pub const LONGEST_NAME: usize = 50;
pub const LONGEST_GOAL: usize = 300;
pub const SHORTEST_DURATION: Milliseconds = Milliseconds(500.0);
pub const LONGEST_DURATION: Milliseconds = Milliseconds(20000.0);
pub const MOST_FOOD: u32 = 20;
const PASS: &str = "Pass";
const PASS_EVERY_RUN: &str = "Pass every run";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Better {
    Lower,
    Higher,
}

#[derive(Clone, Copy, Debug)]
pub struct Score {
    pub unit: &'static str,
    pub better: Better,
    pub stars: [f64; 2],
    pub decimals: usize,
    pub spread: bool,
}

impl Score {
    pub fn beats(&self, score: f64, other: f64) -> bool {
        match self.better {
            Better::Lower => score < other,
            Better::Higher => score > other,
        }
    }

    pub fn reaches(&self, score: f64, mark: f64) -> bool {
        match self.better {
            Better::Lower => score <= mark,
            Better::Higher => score >= mark,
        }
    }

    pub fn stars(&self, passed: bool, score: f64) -> u8 {
        if !passed || !score.is_finite() {
            return 0;
        }
        1 + self
            .stars
            .iter()
            .filter(|&&mark| self.reaches(score, mark))
            .count() as u8
    }

    pub fn mark(&self, mark: f64) -> String {
        match self.better {
            Better::Lower => format!("{} or less", self.format(mark)),
            Better::Higher => format!("{} or more", self.format(mark)),
        }
    }

    pub fn short_mark(&self, mark: f64) -> String {
        match self.better {
            Better::Lower => format!("≤ {}", self.format(mark)),
            Better::Higher => format!("≥ {}", self.format(mark)),
        }
    }

    pub fn format(&self, score: f64) -> String {
        if !score.is_finite() {
            return "–".to_owned();
        }
        let sign = if self.spread { "±" } else { "" };
        match self.unit {
            "" => format!("{sign}{score:.*}", self.decimals),
            unit => format!("{sign}{score:.*} {unit}", self.decimals),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    pub succeeded: bool,
    pub score: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub time: Milliseconds,
    pub right: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Rules {
    pub name: String,
    pub goal: String,
    pub task: Task,
    pub duration: Milliseconds,
    pub stars: [f64; 2],
    pub elements: Vec<Element>,
}

impl Rules {
    pub fn new(name: &str, task: Task) -> Rules {
        Rules {
            name: name.to_owned(),
            goal: String::new(),
            task,
            duration: task.default_duration(),
            stars: task.default_stars(),
            elements: task.default_elements(),
        }
    }

    pub fn with_task(&self, task: Task) -> Rules {
        match self.task.is_kind_of(task) {
            true => Rules {
                task,
                ..self.clone()
            },
            false => Rules {
                task,
                duration: task.default_duration(),
                stars: task.default_stars(),
                ..self.clone()
            },
        }
    }

    pub fn version(&self) -> u32 {
        let bytes = postcard::to_allocvec(self).unwrap_or_default();
        bytes.iter().fold(0x811c_9dc5_u32, |hash, &byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        })
    }
}

#[derive(Clone, Debug)]
pub struct Challenge {
    pub id: u32,
    pub version: u32,
    pub rules: Rules,
    pub built_in: Option<usize>,
}

impl Challenge {
    pub fn custom(id: u32, rules: Rules) -> Challenge {
        Challenge {
            id,
            version: rules.version(),
            rules,
            built_in: None,
        }
    }

    pub fn script(&self) -> Vec<(ChallengePart, Milliseconds)> {
        self.rules.task.kick().into_iter().collect()
    }

    pub fn key(&self) -> ChallengeKey {
        ChallengeKey {
            id: self.id,
            version: self.version,
        }
    }

    pub fn name(&self) -> &str {
        &self.rules.name
    }

    pub fn goal(&self) -> &str {
        &self.rules.goal
    }

    pub fn task(&self) -> Task {
        self.rules.task
    }

    pub fn duration(&self) -> Milliseconds {
        self.rules.duration
    }

    pub fn score(&self) -> Score {
        self.rules.task.score(self.rules.stars)
    }

    pub fn requirement(&self) -> String {
        self.rules.task.requirement(self.rules.duration)
    }

    pub fn star_goals(&self) -> [String; 3] {
        let score = self.score();
        let measure = self.rules.task.measure();
        [
            PASS_EVERY_RUN.to_owned(),
            format!("{measure} {}", score.mark(score.stars[0])),
            format!("{measure} {}", score.mark(score.stars[1])),
        ]
    }

    pub fn short_star_goals(&self) -> [String; 3] {
        let score = self.score();
        [
            PASS.to_owned(),
            score.short_mark(score.stars[0]),
            score.short_mark(score.stars[1]),
        ]
    }

    pub fn counting(&self) -> String {
        format!(
            "Your circuit runs {} times, each a little different. Every run has to pass, and the median counts.",
            self.runs()
        )
    }

    pub fn runs(&self) -> usize {
        self.rules.task.runs()
    }

    pub fn is_custom(&self) -> bool {
        self.built_in.is_none()
    }

    pub fn tools(&self) -> Vec<Tool> {
        [
            Tool::View,
            Tool::Edit,
            Tool::Stimulate,
            Tool::Erase,
            Tool::StaticConnection,
        ]
        .into_iter()
        .chain(
            self.rules
                .elements
                .iter()
                .map(|&element| Tool::Place(element)),
        )
        .collect()
    }

    pub fn world(&self) -> Option<World> {
        let mut world = ladder::build(self.built_in?);
        self.key().set_in(&mut world);
        Some(world)
    }
}

pub static LADDER: LazyLock<Vec<Challenge>> = LazyLock::new(ladder::challenges);

pub fn built_in(id: u32) -> Option<&'static Challenge> {
    LADDER.iter().find(|challenge| challenge.id == id)
}

pub fn of(world: &World) -> Option<Challenge> {
    let key = *world.query::<&ChallengeKey>().iter().next()?;
    if let Some(rules) = world.query::<&ChallengeRules>().iter().next() {
        return Some(Challenge::custom(key.id, rules.0.clone()));
    }
    built_in(key.id).cloned()
}

pub fn unlocked(stars: &[u8]) -> Vec<bool> {
    (0..stars.len())
        .map(|level| {
            level == 0 || (0..level).any(|earlier| usize::from(stars[earlier]) >= level - earlier)
        })
        .collect()
}

pub fn median(scores: &[f64]) -> f64 {
    let mut sorted: Vec<f64> = scores.iter().copied().filter(|s| !s.is_nan()).collect();
    if sorted.is_empty() {
        return f64::NAN;
    }
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    match sorted.len() % 2 {
        1 => sorted[middle],
        _ => (sorted[middle - 1] + sorted[middle]) / 2.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Hertz;

    #[test]
    fn the_first_challenge_is_always_open() {
        assert_eq!(unlocked(&[0, 0, 0]), [true, false, false]);
    }

    #[test]
    fn each_star_opens_one_more_challenge_ahead() {
        assert_eq!(
            unlocked(&[1, 0, 0, 0, 0]),
            [true, true, false, false, false]
        );
        assert_eq!(unlocked(&[2, 0, 0, 0, 0]), [true, true, true, false, false]);
        assert_eq!(unlocked(&[3, 0, 0, 0, 0]), [true, true, true, true, false]);
        assert_eq!(unlocked(&[1, 3, 0, 0, 0]), [true, true, true, true, true]);
    }

    fn score(unit: &'static str, better: Better, stars: [f64; 2], decimals: usize) -> Score {
        Score {
            unit,
            better,
            stars,
            decimals,
            spread: false,
        }
    }

    #[test]
    fn stars_need_every_run_to_succeed() {
        let score = score("ms", Better::Lower, [10.0, 5.0], 1);
        assert_eq!(score.stars(false, 1.0), 0);
        assert_eq!(score.stars(true, 20.0), 1);
        assert_eq!(score.stars(true, 10.0), 2);
        assert_eq!(score.stars(true, 4.0), 3);
    }

    #[test]
    fn a_higher_is_better_score_counts_up() {
        let score = score("", Better::Higher, [5.0, 9.0], 0);
        assert_eq!(score.stars(true, 4.0), 1);
        assert_eq!(score.stars(true, 9.0), 3);
    }

    #[test]
    fn a_slow_answer_to_together_is_not_blamed_on_a_lone_spike_in_between() {
        let spikes = [
            (task::LEFT, 10.0),
            (task::RIGHT, 11.0),
            (task::LEFT, 15.0),
            (task::BOTH_MUSCLE, 20.0),
            (task::RIGHT, 60.0),
        ];
        let record = Record {
            duration: Milliseconds(100.0),
            spikes: spikes
                .iter()
                .map(|&(part, time)| (part, Milliseconds(time)))
                .collect(),
            ..Record::default()
        };
        let outcome = Task::Coincidence.judge(&record);
        assert!(outcome.succeeded);
        assert_eq!(outcome.score, 100.0);
    }

    #[test]
    fn a_rhythm_reports_its_spread_as_a_rate() {
        let score = Task::Rhythm { rate: Hertz(25.0) }.score([1.2, 0.5]);
        assert_eq!(score.format(0.314), "±0.31 Hz");
    }

    #[test]
    fn each_goal_states_its_numbers_and_each_star_its_mark() {
        let relay = &LADDER[0];
        assert!(relay.requirement().contains("within 15 ms"));
        assert_eq!(
            relay.star_goals(),
            [
                "Pass every run",
                "Median delay 9.0 ms or less",
                "Median delay 7.0 ms or less"
            ]
        );
        assert_eq!(relay.short_star_goals(), ["Pass", "≤ 9.0 ms", "≤ 7.0 ms"]);
        let beat = Task::Rhythm { rate: Hertz(25.0) }.requirement(Milliseconds(1500.0));
        assert!(beat.contains("25 times a second"), "{beat}");
        assert!(beat.contains("between 30 and 50 ms"), "{beat}");
    }

    #[test]
    fn the_median_of_an_even_count_is_the_mean_of_the_middle_two() {
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), 2.5);
        assert_eq!(median(&[5.0, 1.0, 3.0]), 3.0);
    }

    #[test]
    fn changing_the_rules_changes_the_version() {
        let rules = Rules::new("Mine", Task::Relay);
        let stricter = Rules {
            stars: [8.0, 6.0],
            ..rules.clone()
        };
        assert_eq!(rules.version(), rules.clone().version());
        assert_ne!(rules.version(), stricter.version());
    }

    #[test]
    fn switching_the_goal_kind_resets_the_numbers_that_change_unit() {
        let rules = Rules::new("Mine", Task::Relay);
        let rhythm = rules.with_task(Task::Rhythm { rate: Hertz(25.0) });
        assert_eq!(rhythm.stars, [1.2, 0.6]);
        let faster = rhythm.with_task(Task::Rhythm { rate: Hertz(40.0) });
        assert_eq!(faster.stars, rhythm.stars);
    }

    fn final_trial(world: &World) -> Verdict {
        final_trial_with(world, 7)
    }

    fn final_trial_with(world: &World, seed: u64) -> Verdict {
        let challenge = of(world).unwrap();
        let mut dice = Dice::new(seed);
        Trial::new(&challenge, world, &mut dice)
            .unwrap()
            .run_to_end()
    }

    fn show(name: &str, world: &World) {
        let challenge = of(world).unwrap();
        let score = challenge.score();
        let verdict = final_trial(world);
        let scores: Vec<String> = verdict
            .outcomes
            .iter()
            .map(|outcome| {
                format!(
                    "{}{}",
                    score.format(outcome.score),
                    if outcome.succeeded { "" } else { "!" }
                )
            })
            .collect();
        let medians: Vec<f64> = (1..=8)
            .map(|seed| final_trial_with(world, 100 + seed).score)
            .collect();
        let low = medians.iter().copied().fold(f64::INFINITY, f64::min);
        let high = medians.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        println!(
            "{name}: passed {} median {} stars {} medians {}..{} [{}]",
            verdict.passed,
            score.format(verdict.score),
            verdict.stars,
            score.format(low),
            score.format(high),
            scores.join(", ")
        );
    }

    #[test]
    #[ignore]
    fn calibrate() {
        use answers::*;
        let only = std::env::var("ONLY").unwrap_or_default();
        let wanted = |level: &str| only.is_empty() || only.contains(level);
        let given = |index: usize| LADDER[index].world().unwrap();
        if wanted("1") {
            show("1 empty", &given(0));
            show("1 relay", &relay().unwrap());
            for current in [0.3, 0.4, 0.5, 0.6, 0.8, 1.0] {
                show(&format!("1 tonic {current}"), &tonic(current).unwrap());
            }
        }
        if wanted("2") {
            for wired in [&[][..], &[0], &[1], &[0, 1]] {
                show(&format!("2 inputs {wired:?}"), &inputs(1, wired).unwrap());
            }
            show("2 held back by the source", &paced(1).unwrap());
        }
        if wanted("3") {
            for relays in 3..=7 {
                show(
                    &format!("3 loop of {}", relays + 1),
                    &beat_loop(relays).unwrap(),
                );
            }
        }
        if wanted("4") {
            for paths in [&[][..], &[0], &[1], &[2], &[1, 1], &[1, 2], &[2, 3]] {
                show(
                    &format!("4 teaching paths {paths:?}"),
                    &teaching_paths(paths).unwrap(),
                );
            }
        }
        if wanted("5") {
            for wired in [&[0][..], &[0, 1]] {
                show(&format!("5 inputs {wired:?}"), &inputs(4, wired).unwrap());
            }
            for (relays, inhibitors) in [(0, 1), (1, 0), (1, 1), (1, 2), (2, 1)] {
                show(
                    &format!("5 {relays} relays, {inhibitors} inhibitors"),
                    &gated(relays, inhibitors).unwrap(),
                );
            }
            show("5 held back by the pacemaker", &paced(4).unwrap());
        }
        for (level, challenge) in [("6", 5), ("7", 6)] {
            if !wanted(level) {
                continue;
            }
            show(&format!("{level} empty"), &given(challenge));
            for relays in 0..=3 {
                for drive in [false, true] {
                    show(
                        &format!("{level} crossed, {relays} relays, drive {drive}"),
                        &crossed(challenge, relays, drive).unwrap(),
                    );
                }
            }
        }
    }

    #[test]
    #[ignore]
    fn reference_answers_pass_many_final_trials() {
        let only = std::env::var("ONLY").unwrap_or_default();
        for challenge in LADDER.iter() {
            if only.is_empty() || only.contains(&challenge.id.to_string()) {
                let answer = answers::reference(challenge).unwrap();
                audit(challenge.name(), &answer, 40);
            }
        }
    }

    #[test]
    fn every_built_in_challenge_has_a_reference_answer_for_itself() {
        for challenge in LADDER.iter() {
            let answer = answers::reference(challenge).unwrap();
            assert_eq!(of(&answer).map(|found| found.id), Some(challenge.id));
            let wired = answer
                .query::<&crate::components::Connection>()
                .iter()
                .count();
            let given = challenge.world().unwrap();
            let before = given
                .query::<&crate::components::Connection>()
                .iter()
                .count();
            assert!(wired > before, "{}", challenge.name());
        }
    }

    fn audit(name: &str, world: &World, trials: u64) {
        let challenge = of(world).unwrap();
        let verdicts: Vec<Verdict> = (0..trials)
            .map(|seed| final_trial_with(world, 1000 + seed))
            .collect();
        let failed = verdicts.iter().filter(|verdict| !verdict.passed).count();
        let stars = |count: u8| {
            verdicts
                .iter()
                .filter(|verdict| verdict.stars == count)
                .count()
        };
        let scores: Vec<f64> = verdicts.iter().map(|verdict| verdict.score).collect();
        println!(
            "{name}: failed {failed}/{trials} stars 3:{} 2:{} 1:{} median {}",
            stars(3),
            stars(2),
            stars(1),
            challenge.score().format(median(&scores)),
        );
    }

    #[test]
    fn gates_bend_both_whiskers_together_and_single_posts_one() {
        let circuit = answers::paced(1).unwrap();
        let challenge = of(&circuit).unwrap();
        let mut run = setup(&challenge, &circuit, &mut Dice::new(3)).unwrap();
        while !run.done {
            run.step(&challenge);
        }
        let marks = challenge.task().events(&run.record);
        assert_eq!(marks.len(), 12);
        assert!(marks.iter().all(|mark| mark.right));
        assert_eq!(run.record.mishap, None);
    }

    fn mishap_of(circuit: &World) -> (Vec<bool>, Option<crate::arena::Mishap>, Record) {
        let challenge = of(circuit).unwrap();
        let mut run = setup(&challenge, circuit, &mut Dice::new(3)).unwrap();
        while !run.done {
            run.step(&challenge);
        }
        let marks = challenge.task().events(&run.record);
        let right = marks.iter().map(|mark| mark.right).collect();
        let vehicle = run
            .world()
            .query::<&crate::arena::Vehicle>()
            .iter()
            .next()
            .unwrap()
            .clone();
        (right, vehicle.mishap, run.record)
    }

    #[test]
    fn tucking_at_every_post_tips_the_creature_over_at_the_first_reed() {
        use crate::arena::{MishapKind, Side};
        let (right, mishap, record) = mishap_of(&answers::inputs(1, &[0, 1]).unwrap());
        assert_eq!(right, [false]);
        assert_eq!(mishap.unwrap().kind, MishapKind::Tipped(Side::Right));
        let challenge = LADDER[1].clone();
        assert!(!challenge.task().judge(&record).succeeded);
    }

    #[test]
    fn the_given_creature_of_pass_it_on_jams_at_the_first_gate_and_a_relay_gets_through() {
        use crate::arena::MishapKind;
        let (right, mishap, _) = mishap_of(&LADDER[0].world().unwrap());
        assert_eq!(right, [false]);
        assert_eq!(mishap.unwrap().kind, MishapKind::Jammed);
        let (right, mishap, _) = mishap_of(&answers::relay().unwrap());
        assert_eq!(right.len(), 11);
        assert!(right.iter().all(|&right| right));
        assert_eq!(mishap, None);
    }

    #[test]
    fn the_given_creature_jams_at_the_first_gate_and_the_run_ends_soon_after() {
        let circuit = LADDER[1].world().unwrap();
        let challenge = of(&circuit).unwrap();
        let mut run = setup(&challenge, &circuit, &mut Dice::new(3)).unwrap();
        while !run.done {
            run.step(&challenge);
        }
        let marks = challenge.task().events(&run.record);
        let right: Vec<bool> = marks.iter().map(|mark| mark.right).collect();
        assert_eq!(right, [true, false]);
        let jammed = run.record.mishap.unwrap();
        assert!(jammed > marks[1].time && jammed < marks[1].time + Milliseconds(30.0));
        assert!(run.record.duration < challenge.duration());
        assert!(!challenge.task().judge(&run.record).succeeded);
    }

    fn walked(circuit: &World) -> (crate::arena::Vehicle, Record) {
        let challenge = of(circuit).unwrap();
        let mut run = setup(&challenge, circuit, &mut Dice::new(3)).unwrap();
        while !run.done {
            run.step(&challenge);
        }
        let vehicle = run
            .world()
            .query::<&crate::arena::Vehicle>()
            .iter()
            .next()
            .unwrap()
            .clone();
        (vehicle, run.record)
    }

    #[test]
    fn a_silent_muscle_lets_the_treadmill_carry_the_creature_off_the_back() {
        use crate::arena::MishapKind;
        let (vehicle, record) = walked(&LADDER[2].world().unwrap());
        let mishap = vehicle.mishap.unwrap();
        assert_eq!(mishap.kind, MishapKind::Fell);
        assert!(mishap.at < Milliseconds(450.0));
        assert!(record.duration < mishap.at + Milliseconds(110.0));
    }

    #[test]
    fn a_steady_beat_keeps_the_creature_in_place_and_a_fast_one_presses_the_wall() {
        use crate::arena::BODY_FRONT;
        let (steady, _) = walked(&answers::beat_loop(5).unwrap());
        assert_eq!(steady.mishap, None);
        assert!(steady.position.x.abs() < 1.5, "{}", steady.position.x);
        let (fast, _) = walked(&answers::beat_loop(4).unwrap());
        assert_eq!(fast.mishap, None);
        let treadmill = LADDER[2]
            .world()
            .unwrap()
            .query::<&crate::arena::Treadmill>()
            .iter()
            .next()
            .unwrap()
            .clone();
        assert!(fast.position.x > treadmill.front - BODY_FRONT - 0.6);
    }

    #[test]
    fn a_learning_synapse_that_stops_growing_ends_the_run_half_a_second_later() {
        let circuit = LADDER[3].world().unwrap();
        let challenge = of(&circuit).unwrap();
        let mut run = setup(&challenge, &circuit, &mut Dice::new(3)).unwrap();
        while !run.done {
            run.step(&challenge);
        }
        assert!(run.record.duration >= Milliseconds(500.0));
        assert!(run.record.duration < Milliseconds(520.0));
        assert!(!challenge.task().judge(&run.record).succeeded);
    }

    #[test]
    fn the_creature_waits_at_the_start_until_a_run_sets_it_off() {
        use crate::arena::Vehicle;
        use crate::simulation::{step_simulation, Engine};
        let circuit = answers::inputs(1, &[0, 1]).unwrap();
        let challenge = of(&circuit).unwrap();
        let mut world = prepare(&challenge, &circuit, &mut Dice::new(1)).unwrap();
        let start = world.query::<&Vehicle>().iter().next().unwrap().position;
        let mut engine = Engine::default();
        let mut time = Milliseconds::ZERO;
        for _ in 0..50 {
            step_simulation(&mut world, &mut engine, &mut time, 40, None);
        }
        let position = world.query::<&Vehicle>().iter().next().unwrap().position;
        assert_eq!(position, start);
    }

    #[test]
    fn every_challenge_has_its_own_id() {
        let mut ids: Vec<u32> = LADDER.iter().map(|challenge| challenge.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), LADDER.len());
        assert!(LADDER.iter().all(|challenge| !is_custom_id(challenge.id)));
    }
}
