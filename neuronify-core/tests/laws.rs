use glam::Vec3;
use hecs::World;
use neuronify_core::dendrites::spawn_dendrites;
use neuronify_core::elements::{
    spawn_cable, spawn_compartment, spawn_connection, spawn_dendrite_compartment, spawn_ending,
    Element,
};
use neuronify_core::simulation::model::prepare;
use neuronify_core::simulation::{step_simulation, Engine};
use neuronify_core::stimuli::{CurrentClamp, Stimulus};
use neuronify_core::{
    Milliseconds, Millivolts, Nanoamperes, NeuronType, NodeState, Preparation, Seconds,
    DEFAULT_SPEED, SEGMENT_LENGTH, SIMULATION_STEPS_PER_SECOND, TERMINAL_THRESHOLD,
};

const STEPS_PER_CALL: u32 = 20;
const NANOAMPERES: [f64; 9] = [0.0, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 30.0];
const BEFORE_BLOCK: [f64; 6] = [0.0, 0.25, 0.5, 1.0, 2.0, 3.0];

const NEURONS: [(&str, Element, bool); 8] = [
    ("excitatory neuron", Element::ExcitatoryNeuron, false),
    ("inhibitory neuron", Element::InhibitoryNeuron, false),
    ("adaptive neuron", Element::AdaptiveNeuron, false),
    ("burst neuron", Element::BurstNeuron, false),
    ("thalamic neuron", Element::ThalamicNeuron, false),
    (
        "deprecated burst neuron",
        Element::DeprecatedBurstNeuron,
        false,
    ),
    (
        "compartmental excitatory neuron",
        Element::ExcitatoryNeuron,
        true,
    ),
    (
        "compartmental inhibitory neuron",
        Element::InhibitoryNeuron,
        true,
    ),
];

fn spikes_in_ten_seconds(neuron: Element, dendrites: bool, nanoamperes: f64) -> usize {
    spike_times_in_ten_seconds(neuron, dendrites, nanoamperes)
        .0
        .len()
}

fn spike_times_in_ten_seconds(
    neuron: Element,
    dendrites: bool,
    nanoamperes: f64,
) -> (Vec<Milliseconds>, Milliseconds) {
    let mut world = World::new();
    let neuron = neuron.spawn(&mut world, Vec3::ZERO);
    if dendrites {
        spawn_dendrites(&mut world, neuron);
    }
    let source = Stimulus::CurrentSource.spawn(&mut world, Vec3::new(0.0, 0.0, -4.0));
    world
        .get::<&mut CurrentClamp>(source)
        .unwrap()
        .current_output = Nanoamperes(nanoamperes);
    spawn_connection(&mut world, source, neuron);
    let (mut engine, mut time) = (Engine::default(), Milliseconds::ZERO);
    let steps = (Seconds(10.0) * DEFAULT_SPEED * SIMULATION_STEPS_PER_SECOND).round() as u32;
    let mut spikes = Vec::new();
    for _ in 0..steps / STEPS_PER_CALL {
        step_simulation(&mut world, &mut engine, &mut time, STEPS_PER_CALL, None);
        spikes.extend(
            engine
                .spikes()
                .iter()
                .filter(|spike| spike.entity == neuron)
                .map(|spike| spike.time),
        );
    }
    (spikes, time)
}

#[test]
fn a_stronger_current_makes_every_kind_of_neuron_fire_harder() {
    for (name, neuron, dendrites) in NEURONS {
        let currents: &[f64] = match dendrites {
            true => &BEFORE_BLOCK,
            false => &NANOAMPERES,
        };
        let spikes: Vec<usize> = currents
            .iter()
            .map(|nanoamperes| spikes_in_ten_seconds(neuron, dendrites, *nanoamperes))
            .collect();
        let sweep = currents
            .iter()
            .zip(&spikes)
            .map(|(nanoamperes, spikes)| format!("{nanoamperes} nA: {spikes}"))
            .collect::<Vec<_>>()
            .join(", ");
        assert_eq!(spikes[0], 0, "a {name} fires without current ({sweep})");
        assert!(
            spikes.windows(2).all(|pair| pair[0] <= pair[1]),
            "a {name} fires less with more current ({sweep})"
        );
        assert!(
            spikes[currents.len() - 1] > spikes[3],
            "a {name} fires no harder at {} nA than at 1 nA ({sweep})",
            currents[currents.len() - 1]
        );
    }
}

#[test]
fn a_compartmental_neuron_falls_silent_under_a_current_far_above_what_it_can_follow() {
    let late_spikes = |neuron, nanoamperes| {
        let (times, end) = spike_times_in_ten_seconds(neuron, true, nanoamperes);
        times.into_iter().filter(|&time| time > end * 0.5).count()
    };
    for (name, neuron, _) in NEURONS.into_iter().filter(|(_, _, dendrites)| *dendrites) {
        let following = late_spikes(neuron, 3.0);
        let flooded = late_spikes(neuron, 30.0);
        assert!(
            following > 0 && flooded == 0,
            "a {name} fires {flooded} times late at 30 nA and {following} at 3 nA"
        );
    }
}

fn spike_passes_where_an_inhibitory_axon_was_removed(
    preparation: Preparation,
    after: Milliseconds,
) -> bool {
    const LENGTH: usize = 9;
    let mut world = World::new();
    let branch: Vec<_> = (1..=LENGTH)
        .map(|step| {
            let position = Vec3::Z * SEGMENT_LENGTH * step as f32;
            spawn_dendrite_compartment(&mut world, position, NeuronType::Excitatory)
        })
        .collect();
    for pair in branch.windows(2) {
        spawn_cable(&mut world, pair[0], pair[1]);
    }
    let axon = spawn_compartment(&mut world, 30.0 * Vec3::X, NeuronType::Inhibitory);
    let tip = spawn_compartment(&mut world, 28.0 * Vec3::X, NeuronType::Inhibitory);
    spawn_cable(&mut world, axon, tip);
    let ending = spawn_ending(&mut world, tip, branch[LENGTH / 2]);
    prepare(&mut world, preparation);
    let (mut engine, mut time) = (Engine::default(), Milliseconds::ZERO);
    let mut wait = |world: &mut World, engine: &mut Engine, duration: Milliseconds| {
        let end = time + duration;
        let mut peak = Millivolts::NEG_INFINITY;
        while time < end {
            step_simulation(world, engine, &mut time, 1, None);
            let far = world.get::<&NodeState>(branch[LENGTH - 1]).unwrap().voltage;
            peak = peak.max(far);
        }
        peak
    };
    wait(&mut world, &mut engine, Milliseconds(50.0));
    engine.fire(&world, axon);
    wait(&mut world, &mut engine, Milliseconds(5.0));
    world.despawn(ending).unwrap();
    wait(&mut world, &mut engine, after);
    engine.fire(&world, branch[0]);
    wait(&mut world, &mut engine, Milliseconds(30.0)) > TERMINAL_THRESHOLD
}

#[test]
fn an_inhibitory_axon_keeps_stopping_spikes_for_a_moment_after_it_is_removed() {
    for preparation in [Preparation::Squid, Preparation::Mammal] {
        let removed_just_now = Milliseconds(1.0);
        assert!(!spike_passes_where_an_inhibitory_axon_was_removed(
            preparation,
            removed_just_now
        ));
        let removed_long_ago = Milliseconds(60.0);
        assert!(spike_passes_where_an_inhibitory_axon_was_removed(
            preparation,
            removed_long_ago
        ));
    }
}
