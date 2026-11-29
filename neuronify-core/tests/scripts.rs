use glam::Vec3;
use hecs::{Entity, World};
use neuronify_core::constants::DEFAULT_SPEED;
use neuronify_core::elements::{spawn_connection, Element};
use neuronify_core::serialization::{load, save, Meta};
use neuronify_core::simulation::script::Script;
use neuronify_core::simulation::{step_simulation, Engine};
use neuronify_core::stimuli::Stimulus;
use neuronify_core::Milliseconds;

const PRESS: Milliseconds = Milliseconds(30.0);
const UNTIL: Milliseconds = Milliseconds(60.0);

fn pressed_neuron() -> (World, Entity) {
    let mut world = World::new();
    let sensor = Element::Stimulus(Stimulus::TouchSensor).spawn(&mut world, Vec3::ZERO);
    let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::X * 3.0);
    spawn_connection(&mut world, sensor, neuron);
    world
        .insert_one(
            sensor,
            Script {
                presses: vec![PRESS],
            },
        )
        .unwrap();
    (world, neuron)
}

fn spikes_of(world: &mut World, neuron: Entity, steps_per_call: u32) -> Vec<Milliseconds> {
    let (mut engine, mut time) = (Engine::default(), Milliseconds::ZERO);
    let mut spikes = Vec::new();
    while time < UNTIL {
        step_simulation(world, &mut engine, &mut time, steps_per_call, None);
        spikes.extend(
            engine
                .spikes()
                .iter()
                .filter(|spike| spike.entity == neuron)
                .map(|spike| spike.time),
        );
    }
    spikes
}

#[test]
fn a_scripted_press_makes_a_connected_neuron_fire_once_soon_after_the_press() {
    let (mut world, neuron) = pressed_neuron();
    let spikes = spikes_of(&mut world, neuron, 40);
    assert_eq!(spikes.len(), 1, "{spikes:?}");
    assert!(spikes[0] >= PRESS && spikes[0] < PRESS + Milliseconds(5.0));
}

#[test]
fn a_scripted_press_lands_on_the_same_step_however_the_steps_are_split() {
    let (mut world, neuron) = pressed_neuron();
    let together = spikes_of(&mut world, neuron, 1000);
    for steps_per_call in [1, 7, 40] {
        let (mut world, neuron) = pressed_neuron();
        assert_eq!(spikes_of(&mut world, neuron, steps_per_call), together);
    }
    assert_eq!(together.len(), 1);
}

#[test]
fn a_saved_simulation_keeps_its_script() {
    let (world, neuron) = pressed_neuron();
    let bytes = save(&world, Milliseconds::ZERO, DEFAULT_SPEED, &Meta::default()).unwrap();
    let mut loaded = load(&bytes).unwrap().world;
    let scripts: Vec<Script> = loaded.query::<&Script>().iter().cloned().collect();
    assert_eq!(
        scripts,
        [Script {
            presses: vec![PRESS]
        }]
    );
    assert_eq!(spikes_of(&mut loaded, neuron, 40).len(), 1);
}
