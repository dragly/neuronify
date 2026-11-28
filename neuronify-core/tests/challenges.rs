use glam::Vec3;
use hecs::{Entity, World};
use neuronify_core::challenges::{
    self, new_custom, set_rules, unlocked, Dice, Rules, Task, Trial, Verdict, LADDER,
};
use neuronify_core::elements::{spawn_connection, Element};
use neuronify_core::serialization::{load, save, Meta};
use neuronify_core::stimuli::Stimulus;
use neuronify_core::{ChallengeKey, ChallengePart, Milliseconds, Setting, DEFAULT_SPEED};

fn part(world: &World, index: u32) -> Entity {
    world
        .query::<(Entity, &ChallengePart)>()
        .iter()
        .find(|(_, part)| part.0 == index)
        .map(|(entity, _)| entity)
        .unwrap()
}

fn neuron(world: &mut World, up: f32, right: f32) -> Entity {
    Element::ExcitatoryNeuron.spawn(world, Vec3::new(up, 0.0, right))
}

fn chain(world: &mut World, from: Entity, to: Entity, relays: usize, up: f32) {
    let mut previous = from;
    for index in 0..relays {
        let next = neuron(world, up, 3.0 * index as f32);
        spawn_connection(world, previous, next);
        previous = next;
    }
    spawn_connection(world, previous, to);
}

fn final_trial(world: &World, seed: u64) -> Verdict {
    let challenge = challenges::of(world).unwrap();
    Trial::new(&challenge, world, &mut Dice::new(seed))
        .unwrap()
        .run_to_end()
}

fn relay() -> World {
    let mut world = LADDER[0].world().unwrap();
    let (sensor, muscle) = (part(&world, 0), part(&world, 1));
    spawn_connection(&mut world, sensor, muscle);
    world
}

fn both_inputs(challenge: usize) -> World {
    let mut world = LADDER[challenge].world().unwrap();
    let (a, b, muscle) = (part(&world, 0), part(&world, 1), part(&world, 3));
    spawn_connection(&mut world, a, muscle);
    spawn_connection(&mut world, b, muscle);
    world
}

fn held_back(challenge: usize, inputs: &[u32]) -> World {
    let mut world = LADDER[challenge].world().unwrap();
    let (always_on, muscle) = (part(&world, 4), part(&world, 3));
    let inhibitor = Element::InhibitoryNeuron.spawn(&mut world, Vec3::new(-2.5, 0.0, 6.0));
    spawn_connection(&mut world, always_on, inhibitor);
    spawn_connection(&mut world, inhibitor, muscle);
    for &input in inputs {
        let input = part(&world, input);
        spawn_connection(&mut world, input, muscle);
    }
    world
}

fn loop_of_six() -> World {
    let mut world = LADDER[2].world().unwrap();
    let (start, muscle) = (part(&world, 0), part(&world, 1));
    spawn_connection(&mut world, start, muscle);
    chain(&mut world, muscle, muscle, 5, 6.0);
    world
}

fn teacher(paths: &[usize]) -> World {
    let mut world = LADDER[3].world().unwrap();
    let (sensor, learner) = (part(&world, 0), part(&world, 1));
    for (row, &relays) in paths.iter().enumerate() {
        chain(&mut world, sensor, learner, relays, 6.0 - 4.0 * row as f32);
    }
    world
}

fn crossed(challenge: usize, relays: usize, drive: bool) -> World {
    let mut world = LADDER[challenge].world().unwrap();
    let eyes = [part(&world, 0), part(&world, 1)];
    let motors = [part(&world, 2), part(&world, 3)];
    for side in 0..2 {
        let right = 3.0 - 6.0 * side as f32;
        spawn_connection(&mut world, eyes[side], motors[1 - side]);
        for relay in 0..relays {
            let middle = neuron(&mut world, 4.0 - 2.0 * relay as f32, right);
            spawn_connection(&mut world, eyes[side], middle);
            spawn_connection(&mut world, middle, motors[1 - side]);
        }
        if drive {
            let source = Element::Stimulus(Stimulus::CurrentSource)
                .spawn(&mut world, Vec3::new(-6.0, 0.0, right));
            spawn_connection(&mut world, source, motors[side]);
        }
    }
    world
}

fn answers() -> Vec<World> {
    vec![
        relay(),
        held_back(1, &[0, 1]),
        loop_of_six(),
        teacher(&[1, 2]),
        held_back(4, &[0, 1]),
        crossed(5, 0, false),
        crossed(6, 1, true),
    ]
}

#[test]
fn one_star_opens_the_next_challenge_and_each_more_star_one_further() {
    assert_eq!(unlocked(&[0, 0, 0, 0]), [true, false, false, false]);
    assert_eq!(unlocked(&[1, 0, 0, 0]), [true, true, false, false]);
    assert_eq!(unlocked(&[2, 0, 0, 0]), [true, true, true, false]);
    assert_eq!(unlocked(&[3, 0, 0, 0]), [true, true, true, true]);
}

#[test]
fn an_empty_circuit_earns_no_stars() {
    for challenge in LADDER.iter() {
        let verdict = final_trial(&challenge.world().unwrap(), 1);
        assert!(!verdict.passed, "{}", challenge.name());
        assert_eq!(verdict.stars, 0, "{}", challenge.name());
    }
}

#[test]
fn listening_to_only_one_input_never_passes_both_at_once() {
    for input in [0, 1] {
        let world = held_back(1, &[input]);
        for seed in 1..4 {
            assert!(!final_trial(&world, seed).passed);
        }
    }
}

#[test]
fn wiring_both_inputs_straight_to_an_ordinary_muscle_never_passes() {
    for challenge in [1, 4] {
        for seed in 1..4 {
            assert!(!final_trial(&both_inputs(challenge), seed).passed);
        }
    }
}

#[test]
fn default_parts_can_earn_three_stars_in_every_challenge() {
    for (challenge, answer) in LADDER.iter().zip(answers()) {
        let verdict = final_trial(&answer, 1);
        assert_eq!(verdict.stars, 3, "{}: {verdict:?}", challenge.name());
    }
}

#[test]
fn new_variations_keep_a_robust_circuit_passing() {
    for seed in 10..14 {
        assert!(final_trial(&relay(), seed).passed);
        assert!(final_trial(&teacher(&[1]), seed).passed);
    }
}

#[test]
fn a_teaching_spike_before_the_learning_synapse_arrives_never_strengthens_it() {
    let mut world = LADDER[3].world().unwrap();
    let (sensor, learner) = (part(&world, 0), part(&world, 1));
    spawn_connection(&mut world, sensor, learner);
    assert!(!final_trial(&world, 1).passed);
}

#[test]
fn a_shared_circuit_opens_as_the_same_challenge() {
    for (challenge, answer) in LADDER.iter().zip(answers()) {
        let bytes = save(&answer, Milliseconds::ZERO, DEFAULT_SPEED, &Meta::default()).unwrap();
        let opened = load(&bytes).unwrap().world;
        let found = challenges::of(&opened).unwrap();
        assert_eq!(found.key(), challenge.key());
        assert!(final_trial(&opened, 3).stars >= 1, "{}", challenge.name());
    }
}

#[test]
fn a_challenge_made_in_the_app_travels_in_its_file_and_plays_by_its_own_rules() {
    let rules = Rules {
        goal: "Pass every spike on.".to_owned(),
        stars: [12.0, 10.0],
        ..Rules::new("Relay race", Task::Relay)
    };
    let mut world = new_custom(1 << 24, rules.clone());
    let (sensor, muscle) = (part(&world, 0), part(&world, 1));
    spawn_connection(&mut world, sensor, muscle);
    let bytes = save(&world, Milliseconds::ZERO, DEFAULT_SPEED, &Meta::default()).unwrap();
    let opened = load(&bytes).unwrap().world;
    let found = challenges::of(&opened).unwrap();
    assert!(found.is_custom());
    assert_eq!(found.rules, rules);
    assert_eq!(final_trial(&opened, 5).stars, 3);
}

#[test]
fn a_copy_of_a_built_in_challenge_gets_its_own_key_and_the_same_rules() {
    let original = &LADDER[0];
    let mut copy = relay();
    ChallengeKey {
        id: 1 << 24,
        version: 0,
    }
    .set_in(&mut copy);
    set_rules(&mut copy, original.rules.clone());
    let found = challenges::of(&copy).unwrap();
    assert_ne!(found.key(), original.key());
    assert_eq!(found.rules, original.rules);
    assert!(final_trial(&copy, 4).stars >= 1);
}

#[test]
fn keeping_the_beat_is_scored_as_a_rate() {
    assert_eq!(LADDER[2].score().unit, "Hz");
}
