use std::f64::consts::TAU;
use std::ops::RangeInclusive;

use glam::{Vec2, Vec3};
use hecs::World;

use crate::arena::{
    Arena, Light, LightSensor, Post, Reed, Route, Treadmill, Vehicle, Walker, Wheel,
    ARENA_HALF_WIDTH, FULL_LIGHT_RATE,
};
use crate::components::*;
use crate::constants::RESTING_POTENTIAL;
use crate::simulation::script::Script;
use crate::stimuli::SPIKE_RATES;

pub const POSITIONS: RangeInclusive<f32> = -1e6..=1e6;
pub const MOTIONS: RangeInclusive<f32> = -1e6..=1e6;
pub const FRAME_SIZES: RangeInclusive<f32> = 0.1..=1000.0;
pub const POTENTIALS: RangeInclusive<Millivolts> = Millivolts(-200.0)..=Millivolts(200.0);
pub const VOLTAGES: RangeInclusive<Millivolts> = Millivolts(-1000.0)..=Millivolts(1000.0);
pub const GATES: RangeInclusive<f64> = 0.0..=1.0;
pub const REFRACTORY_PERIODS: RangeInclusive<Milliseconds> =
    Milliseconds(0.0)..=Milliseconds(1000.0);
pub const SOMA_DIAMETERS: RangeInclusive<Micrometres> = Micrometres(1.0)..=Micrometres(1000.0);
pub const CAPACITANCES: RangeInclusive<Nanofarads> = Nanofarads(0.001)..=Nanofarads(10_000.0);
pub const RESISTANCES: RangeInclusive<Megaohms> = Megaohms(0.01)..=Megaohms(100_000.0);
pub const ADAPTATIONS: RangeInclusive<Microsiemens> = Microsiemens(0.0)..=Microsiemens(10.0);
pub const ADAPTATION_TIME_CONSTANTS: RangeInclusive<Milliseconds> =
    Milliseconds(0.0)..=Milliseconds(100_000.0);
pub const CONDUCTANCES: RangeInclusive<Microsiemens> = Microsiemens(0.0)..=Microsiemens(1e9);
pub const BURST_CURRENTS: RangeInclusive<Nanoamperes> = Nanoamperes(0.0)..=Nanoamperes(1000.0);
pub const BURST_DRAINS: RangeInclusive<NanoamperesPerMillisecond> =
    NanoamperesPerMillisecond(0.0)..=NanoamperesPerMillisecond(1000.0);
pub const SYNAPSE_CURRENTS: RangeInclusive<Nanoamperes> =
    Nanoamperes(-1000.0)..=Nanoamperes(1000.0);
pub const SYNAPSE_TIME_CONSTANTS: RangeInclusive<Milliseconds> =
    Milliseconds(0.01)..=Milliseconds(100_000.0);
pub const SYNAPSE_CONDUCTANCES: RangeInclusive<Microsiemens> =
    Microsiemens(0.0)..=Microsiemens(1000.0);
pub const DELAYS: RangeInclusive<Milliseconds> = Milliseconds(0.0)..=Milliseconds(100_000.0);
pub const SYNAPSE_STATES: RangeInclusive<f64> = -1e9..=1e9;
pub const STRENGTHS: RangeInclusive<f64> = 0.0..=100.0;
pub const CABLE_LENGTHS: RangeInclusive<Micrometres> = Micrometres(0.01)..=Micrometres(1e6);
pub const CABLE_DIAMETERS: RangeInclusive<Micrometres> = Micrometres(0.01)..=Micrometres(10_000.0);
pub const SPECIFIC_CAPACITANCES: RangeInclusive<MicrofaradsPerSquareCentimetre> =
    MicrofaradsPerSquareCentimetre(0.01)..=MicrofaradsPerSquareCentimetre(100.0);
pub const AXIAL_RESISTIVITIES: RangeInclusive<OhmCentimetres> =
    OhmCentimetres(1.0)..=OhmCentimetres(1e6);
pub const CONDUCTANCE_DENSITIES: RangeInclusive<SiemensPerSquareCentimetre> =
    SiemensPerSquareCentimetre(0.0)..=SiemensPerSquareCentimetre(10.0);
pub const SQUID_TEMPERATURES: RangeInclusive<Celsius> = Celsius(0.0)..=Celsius(35.0);
pub const MAMMAL_TEMPERATURES: RangeInclusive<Celsius> = Celsius(20.0)..=Celsius(42.0);
pub const ANGLES: RangeInclusive<f64> = 0.0..=TAU;
pub const PRESS_TIMES: RangeInclusive<Milliseconds> = Milliseconds(0.0)..=Milliseconds(1e9);
pub const ARENA_HALF_WIDTHS: RangeInclusive<f32> = 1.0..=100.0;
pub const ROUTE_SPEEDS: RangeInclusive<f32> = 0.0..=200.0;
pub const MOST_LEGS: usize = 64;
pub const REED_TIPS: RangeInclusive<f32> = -2.0..=2.0;
pub const STRIDES: RangeInclusive<f32> = 0.0..=2.0;
pub const LEARNING_STEPS: RangeInclusive<f64> = 0.0..=1.0;
pub const LEARNING_WINDOWS: RangeInclusive<Milliseconds> = Milliseconds(0.1)..=Milliseconds(1000.0);
pub const WEIGHT_CEILINGS: RangeInclusive<f64> = 0.0..=10.0;
pub const TRACES: RangeInclusive<f64> = 0.0..=1e6;
pub const CHALLENGE_RATES: RangeInclusive<Hertz> = Hertz(1.0)..=Hertz(200.0);
pub const MOST_ELEMENTS: usize = 16;

pub fn bound(world: &mut World) {
    let preparation = Preparation::of(world);
    for position in world.query_mut::<&mut Position>() {
        position.position = bounded_vector(position.position, POSITIONS);
    }
    for dynamics in world.query_mut::<&mut SpatialDynamics>() {
        dynamics.velocity = bounded_vector(dynamics.velocity, MOTIONS);
        dynamics.acceleration = bounded_vector(dynamics.acceleration, MOTIONS);
    }
    for size in world.query_mut::<&mut MeterSize>() {
        let default = MeterSize::DEFAULT;
        size.width = bounded_f32(size.width, FRAME_SIZES, default.width);
        size.height = bounded_f32(size.height, FRAME_SIZES, default.height);
    }
    for neuron in world.query_mut::<&mut LeakyNeuron>() {
        bound_neuron(neuron);
    }
    for soma in world.query_mut::<&mut CompartmentSoma>() {
        within(
            &mut soma.threshold,
            POTENTIALS,
            CompartmentSoma::default().threshold,
        );
    }
    for state in world.query_mut::<&mut NodeState>() {
        within(&mut state.voltage, VOLTAGES, RESTING_POTENTIAL);
        bound_gates(&mut state.gates);
        state.since_spike = elapsed(state.since_spike);
    }
    for state in world.query_mut::<&mut CableState>() {
        for voltage in &mut state.voltage {
            within(voltage, VOLTAGES, RESTING_POTENTIAL);
        }
        bound_gates(&mut state.gates);
    }
    for leak in world.query_mut::<&mut LeakCurrent>() {
        let default = LeakCurrent::default();
        within(&mut leak.resistance, RESISTANCES, default.resistance);
    }
    for adaptation in world.query_mut::<&mut AdaptationCurrent>() {
        let default = AdaptationCurrent::default();
        within(&mut adaptation.adaptation, ADAPTATIONS, default.adaptation);
        within(
            &mut adaptation.conductance,
            CONDUCTANCES,
            Microsiemens::ZERO,
        );
        within(
            &mut adaptation.time_constant,
            ADAPTATION_TIME_CONSTANTS,
            default.time_constant,
        );
    }
    for burst in world.query_mut::<&mut BurstCurrent>() {
        let default = BurstCurrent::default();
        within(&mut burst.peak, BURST_CURRENTS, default.peak);
        within(&mut burst.drain, BURST_DRAINS, default.drain);
        within(&mut burst.boost, BURST_CURRENTS, Nanoamperes::ZERO);
    }
    for synapse in world.query_mut::<&mut CurrentSynapse>() {
        let default = CurrentSynapse::default();
        within(&mut synapse.tau, SYNAPSE_TIME_CONSTANTS, default.tau);
        within(
            &mut synapse.maximum_current,
            SYNAPSE_CURRENTS,
            default.maximum_current,
        );
        within(&mut synapse.delay, DELAYS, default.delay);
        within(&mut synapse.exponential, SYNAPSE_STATES, 0.0);
        within(&mut synapse.linear, SYNAPSE_STATES, 0.0);
        synapse.triggers.retain(|time| time.is_finite());
    }
    for synapse in world.query_mut::<&mut ConductanceSynapse>() {
        within(
            &mut synapse.conductance,
            SYNAPSE_CONDUCTANCES,
            Microsiemens::ZERO,
        );
        within(&mut synapse.delay, DELAYS, Milliseconds::ZERO);
    }
    for state in world.query_mut::<&mut SynapseState>() {
        within(&mut state.open, CONDUCTANCES, Microsiemens::ZERO);
        state.pending.retain(|time| time.is_finite());
    }
    for events in world.query_mut::<&mut PendingEvents>() {
        for list in [&mut events.adaptation, &mut events.burst, &mut events.fire] {
            list.retain(|time| time.is_finite());
        }
    }
    for script in world.query_mut::<&mut Script>() {
        script.presses.retain(|time| PRESS_TIMES.contains(time));
        script.presses.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    for connection in world.query_mut::<&mut Connection>() {
        within(&mut connection.strength, STRENGTHS, 1.0);
    }
    for cable in world.query_mut::<&mut Cable>() {
        within(&mut cable.length, CABLE_LENGTHS, *CABLE_LENGTHS.start());
        within(
            &mut cable.diameter,
            CABLE_DIAMETERS,
            *CABLE_DIAMETERS.start(),
        );
    }
    for membrane in world.query_mut::<&mut Membrane>() {
        bound_membrane(membrane);
    }
    for temperature in world.query_mut::<&mut Temperature>() {
        within(
            &mut temperature.celsius,
            preparation.temperatures(),
            preparation.celsius(),
        );
    }
    crate::note::bound(world);
    crate::stimuli::bound(world);
    crate::measurement::bound(world);
    for plasticity in world.query_mut::<&mut Plasticity>() {
        bound_plasticity(plasticity);
    }
    bound_arena(world);
    for rules in world.query_mut::<&mut ChallengeRules>() {
        bound_rules(&mut rules.0);
    }
}

fn bound_rules(rules: &mut crate::challenges::Rules) {
    use crate::challenges::{
        Task, LONGEST_DURATION, LONGEST_GOAL, LONGEST_NAME, MOST_FOOD, SHORTEST_DURATION,
    };
    rules.name = rules.name.chars().take(LONGEST_NAME).collect();
    rules.goal = rules.goal.chars().take(LONGEST_GOAL).collect();
    within(
        &mut rules.duration,
        SHORTEST_DURATION..=LONGEST_DURATION,
        rules.task.default_duration(),
    );
    match &mut rules.task {
        Task::Rhythm { rate } => within(rate, CHALLENGE_RATES, Hertz(30.0)),
        Task::Forage { food } => *food = (*food).clamp(1, MOST_FOOD),
        _ => {}
    }
    let defaults = rules.task.default_stars();
    for (mark, default) in rules.stars.iter_mut().zip(defaults) {
        if !mark.is_finite() {
            *mark = default;
        }
    }
    rules.elements.truncate(MOST_ELEMENTS);
}

fn bound_plasticity(plasticity: &mut Plasticity) {
    let default = Plasticity::default();
    within(
        &mut plasticity.potentiation,
        LEARNING_STEPS,
        default.potentiation,
    );
    within(
        &mut plasticity.depression,
        LEARNING_STEPS,
        default.depression,
    );
    within(
        &mut plasticity.potentiation_window,
        LEARNING_WINDOWS,
        default.potentiation_window,
    );
    within(
        &mut plasticity.depression_window,
        LEARNING_WINDOWS,
        default.depression_window,
    );
    within(&mut plasticity.ceiling, WEIGHT_CEILINGS, default.ceiling);
    within(&mut plasticity.weight, 0.0..=plasticity.ceiling, 0.0);
    within(&mut plasticity.arrivals, TRACES, 0.0);
    within(&mut plasticity.firings, TRACES, 0.0);
    for time in [&mut plasticity.arrived_at, &mut plasticity.fired_at] {
        if !time.is_finite() {
            *time = Milliseconds::ZERO;
        }
    }
}

fn bound_arena(world: &mut World) {
    let mut half_width = ARENA_HALF_WIDTH;
    for arena in world.query_mut::<&mut Arena>() {
        arena.half_width = bounded_f32(arena.half_width, ARENA_HALF_WIDTHS, ARENA_HALF_WIDTH);
        half_width = arena.half_width;
    }
    let inside = -half_width..=half_width;
    for light in world.query_mut::<&mut Light>() {
        light.position = bounded_point(light.position, inside.clone());
    }
    for vehicle in world.query_mut::<&mut Vehicle>() {
        vehicle.position = bounded_point(vehicle.position, inside.clone());
        vehicle.heading = match vehicle.heading.is_finite() {
            true => Vec2::from_angle(vehicle.heading).to_angle(),
            false => 0.0,
        };
    }
    for sensor in world.query_mut::<&mut LightSensor>() {
        within(&mut sensor.full_light_rate, SPIKE_RATES, FULL_LIGHT_RATE);
    }
    for wheel in world.query_mut::<&mut Wheel>() {
        within(&mut wheel.rate, SPIKE_RATES, Hertz::ZERO);
    }
    for route in world.query_mut::<&mut Route>() {
        route.start = bounded_point(route.start, inside.clone());
        route.heading = match route.heading.is_finite() {
            true => Vec2::from_angle(route.heading).to_angle(),
            false => 0.0,
        };
        route.speed = bounded_f32(route.speed, ROUTE_SPEEDS, 0.0);
        route.legs.truncate(MOST_LEGS);
        for leg in &mut route.legs {
            leg.straight = bounded_f32(leg.straight, 0.0..=4.0 * half_width, 0.0);
            leg.turn = bounded_f32(leg.turn, -TAU as f32..=TAU as f32, 0.0);
        }
    }
    for post in world.query_mut::<&mut Post>() {
        post.position = bounded_point(post.position, inside.clone());
    }
    for reed in world.query_mut::<&mut Reed>() {
        reed.tip = bounded_point(reed.tip, REED_TIPS);
    }
    for treadmill in world.query_mut::<&mut Treadmill>() {
        treadmill.back = bounded_f32(treadmill.back, -half_width..=0.0, 0.0);
        treadmill.front = bounded_f32(treadmill.front, 0.0..=half_width, 0.0);
        treadmill.speed = bounded_f32(treadmill.speed, ROUTE_SPEEDS, 0.0);
    }
    for walker in world.query_mut::<&mut Walker>() {
        walker.stride = bounded_f32(walker.stride, STRIDES, 0.0);
    }
}

fn bound_neuron(neuron: &mut LeakyNeuron) {
    let default = LeakyNeuron::default();
    within(&mut neuron.capacitance, CAPACITANCES, default.capacitance);
    within(
        &mut neuron.resting_potential,
        POTENTIALS,
        default.resting_potential,
    );
    within(&mut neuron.threshold, POTENTIALS, default.threshold);
    within(
        &mut neuron.initial_potential,
        POTENTIALS,
        default.initial_potential,
    );
    within(
        &mut neuron.minimum_voltage,
        VOLTAGES,
        default.minimum_voltage,
    );
    within(
        &mut neuron.maximum_voltage,
        VOLTAGES,
        default.maximum_voltage,
    );
    if neuron.minimum_voltage >= neuron.maximum_voltage {
        (neuron.minimum_voltage, neuron.maximum_voltage) =
            (default.minimum_voltage, default.maximum_voltage);
    }
    within(
        &mut neuron.refractory_period,
        REFRACTORY_PERIODS,
        default.refractory_period,
    );
    within(
        &mut neuron.soma_diameter,
        SOMA_DIAMETERS,
        default.soma_diameter,
    );
}

fn bound_membrane(membrane: &mut Membrane) {
    let squid = Membrane::squid();
    within(
        &mut membrane.capacitance,
        SPECIFIC_CAPACITANCES,
        squid.capacitance,
    );
    within(
        &mut membrane.axial_resistivity,
        AXIAL_RESISTIVITIES,
        squid.axial_resistivity,
    );
    within(&mut membrane.leak, CONDUCTANCE_DENSITIES, squid.leak);
    within(&mut membrane.leak_reversal, POTENTIALS, squid.leak_reversal);
    for density in &mut membrane.channels {
        within(
            &mut density.conductance,
            CONDUCTANCE_DENSITIES,
            SiemensPerSquareCentimetre::ZERO,
        );
        within(&mut density.reversal, POTENTIALS, RESTING_POTENTIAL);
    }
}

fn bound_gates(gates: &mut [f64]) {
    for gate in gates {
        within(gate, GATES, 0.0);
    }
}

pub fn within<Q: Quantity>(value: &mut Q, range: RangeInclusive<Q>, fallback: Q) {
    if value.value().is_nan() {
        *value = fallback;
    } else {
        *value.value_mut() = without_negative_zero(
            value
                .value()
                .clamp(range.start().value(), range.end().value()),
        );
    }
}

fn without_negative_zero(value: f64) -> f64 {
    value + 0.0
}

pub fn bounded_f32(value: f32, range: RangeInclusive<f32>, fallback: f32) -> f32 {
    if value.is_nan() {
        fallback
    } else {
        value.clamp(*range.start(), *range.end())
    }
}

fn bounded_vector(vector: Vec3, range: RangeInclusive<f32>) -> Vec3 {
    Vec3::from_array(
        vector
            .to_array()
            .map(|value| bounded_f32(value, range.clone(), 0.0)),
    )
}

fn bounded_point(point: Vec2, range: RangeInclusive<f32>) -> Vec2 {
    Vec2::from_array(
        point
            .to_array()
            .map(|value| bounded_f32(value, range.clone(), 0.0)),
    )
}

pub fn elapsed(time: Milliseconds) -> Milliseconds {
    if time.0.is_nan() {
        Milliseconds::INFINITY
    } else {
        time.max(Milliseconds::ZERO)
    }
}

pub fn turned(angle: f64) -> f64 {
    if angle.is_finite() {
        angle.rem_euclid(*ANGLES.end())
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use crate::stimuli::visual_input::VisualInput;
    use crate::stimuli::Stimulus;
    use std::path::Path;

    use super::*;
    use crate::constants::DEFAULT_SPEED;
    use crate::constants::{DT, VOLTMETER_MEASUREMENTS};
    use crate::elements::Element;
    use crate::measurement::firing_rate::{RateSeries, RATE_HISTORY};
    use crate::measurement::frame::measured;
    use crate::measurement::spike_detector::SpikeDetector;
    use crate::measurement::voltmeter::{
        RollingWindow, VoltageMeasurement, VoltageSeries, VoltmeterRange,
    };
    use crate::measurement::Meter;
    use crate::measurement::SpikeTrain;
    use crate::serialization::{load, read, save, Meta};
    use hecs::Entity;

    fn saved(world: &World) -> Vec<u8> {
        save(world, Milliseconds::ZERO, DEFAULT_SPEED, &Meta::default()).unwrap()
    }

    fn files_in(folder: &Path, extension: &str) -> Vec<std::path::PathBuf> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files.extend(files_in(&path, extension));
            } else if path.extension().is_some_and(|found| found == extension) {
                files.push(path);
            }
        }
        files
    }

    #[test]
    fn the_bounds_leave_every_bundled_simulation_and_neuronify_1_file_as_it_is() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let bundled = files_in(&root.join("examples"), "neuronify");
        let legacy = files_in(&root.join("src/legacy/fixtures"), "nfy");
        assert!(bundled.len() > 20 && legacy.len() > 20);
        for file in &bundled {
            let mut world = read(&std::fs::read(file).unwrap()).unwrap().world;
            let before = saved(&world);
            bound(&mut world);
            assert!(before == saved(&world), "{}", file.display());
        }
        for file in &legacy {
            let contents = std::fs::read_to_string(file).unwrap();
            let simulation = crate::legacy::parse_legacy_nfy(&contents).unwrap();
            let mut world = World::new();
            crate::legacy::convert::spawn_legacy_simulation(&mut world, &simulation);
            let before = saved(&world);
            bound(&mut world);
            assert!(before == saved(&world), "{}", file.display());
        }
    }

    #[test]
    fn a_reversed_picture_still_moves_backwards_after_loading() {
        let mut world = World::new();
        let picture = Stimulus::VisualInput.spawn(&mut world, Vec3::ZERO);
        world.get::<&mut VisualInput>(picture).unwrap().reverse();
        let speed = world.get::<&VisualInput>(picture).unwrap().speed;
        assert!(speed < Hertz::ZERO);

        let loaded = load(&saved(&world)).unwrap().world;

        assert_eq!(loaded.get::<&VisualInput>(picture).unwrap().speed, speed);
    }

    #[test]
    fn a_crafted_file_loads_with_every_value_inside_the_bounds() {
        let mut world = World::new();
        let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
        {
            let mut leaky = world.get::<&mut LeakyNeuron>(neuron).unwrap();
            leaky.capacitance = Nanofarads(f64::NAN);
            leaky.threshold = Millivolts(f64::INFINITY);
            leaky.refractory_period = Milliseconds(-3.0);
            (leaky.minimum_voltage, leaky.maximum_voltage) = (Millivolts(40.0), Millivolts(-40.0));
        }
        world.get::<&mut Position>(neuron).unwrap().position = Vec3::new(f32::NAN, 1.0, 1e30);
        let voltmeter =
            Meter::Voltmeter.spawn_measuring(&mut world, neuron, Vec3::new(10.0, 0.0, 0.0));
        *world.get::<&mut VoltmeterRange>(voltmeter).unwrap() = VoltmeterRange {
            minimum: Millivolts(-60.0),
            maximum: Millivolts(-60.0),
        };
        world.spawn((Temperature {
            celsius: Celsius(1000.0),
        },));
        let branched = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::new(0.0, 0.0, 20.0));
        world
            .insert_one(
                branched,
                CompartmentSoma {
                    threshold: Millivolts(f64::NAN),
                },
            )
            .unwrap();

        let loaded = load(&saved(&world)).unwrap().world;

        let leaky = loaded.get::<&LeakyNeuron>(neuron).unwrap();
        let default = LeakyNeuron::default();
        assert_eq!(leaky.capacitance, default.capacitance);
        assert_eq!(leaky.threshold, *POTENTIALS.end());
        assert_eq!(leaky.refractory_period, Milliseconds::ZERO);
        assert_eq!(
            (leaky.minimum_voltage, leaky.maximum_voltage),
            (default.minimum_voltage, default.maximum_voltage)
        );
        assert_eq!(
            loaded.get::<&Position>(neuron).unwrap().position,
            Vec3::new(0.0, 1.0, *POSITIONS.end())
        );
        assert_eq!(
            *loaded.get::<&VoltmeterRange>(voltmeter).unwrap(),
            VoltmeterRange::default()
        );
        assert_eq!(Temperature::of(&loaded).celsius, *SQUID_TEMPERATURES.end());
        assert_eq!(
            *loaded.get::<&CompartmentSoma>(branched).unwrap(),
            CompartmentSoma::default()
        );
    }

    #[test]
    fn a_long_rate_history_keeps_the_second_the_plot_shows() {
        let mut world = World::new();
        let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
        let plot = Meter::RatePlot.spawn_measuring(&mut world, neuron, Vec3::new(10.0, 0.0, 0.0));
        let samples = (0..100_000).map(|step| (Milliseconds(step as f64), Hertz(10.0)));
        world.get::<&mut RateSeries>(plot).unwrap().samples = samples.collect();

        let loaded = load(&saved(&world)).unwrap().world;

        let series = loaded.get::<&RateSeries>(plot).unwrap();
        let newest = Milliseconds(99_999.0);
        assert_eq!(series.samples.back().unwrap().0, newest);
        assert!(series.samples.len() <= 1001);
        assert!(series
            .samples
            .iter()
            .all(|&(time, _)| time >= newest - RATE_HISTORY));
    }

    #[test]
    fn a_long_spike_train_keeps_the_spikes_its_meter_shows() {
        let mut world = World::new();
        let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
        let detector =
            Meter::SpikeDetector.spawn_measuring(&mut world, neuron, Vec3::new(10.0, 0.0, 0.0));
        let range = world.get::<&SpikeDetector>(detector).unwrap().time_range;
        let wire = world
            .query::<(Entity, &Connection)>()
            .with::<&SpikeTrain>()
            .iter()
            .find(|(_, connection)| connection.to == detector)
            .map(|(wire, _)| wire)
            .unwrap();
        let spikes = (0..100_000).map(|spike| Milliseconds(spike as f64 / 10.0));
        world.get::<&mut SpikeTrain>(wire).unwrap().times = spikes.collect();

        let loaded = load(&saved(&world)).unwrap().world;

        let train = loaded.get::<&SpikeTrain>(wire).unwrap();
        let newest = Milliseconds(9_999.9);
        assert_eq!(*train.times.back().unwrap(), newest);
        assert!(train.times.iter().all(|&time| time >= newest - range));
        assert!(train.times.len() <= (range / DT) as usize + 1);
    }

    #[test]
    fn a_negative_zero_loads_as_zero() {
        let mut world = World::new();
        let neuron = Element::AdaptiveNeuron.spawn(&mut world, Vec3::ZERO);
        world
            .get::<&mut AdaptationCurrent>(neuron)
            .unwrap()
            .time_constant = Milliseconds(-0.0);
        let loaded = load(&saved(&world)).unwrap().world;
        let time_constant = loaded
            .get::<&AdaptationCurrent>(neuron)
            .unwrap()
            .time_constant;
        assert!(time_constant.0 == 0.0 && time_constant.0.is_sign_positive());
    }

    #[test]
    fn a_crafted_challenge_cannot_run_for_hours_or_carry_a_book() {
        use crate::challenges::{Rules, Task, LONGEST_DURATION, LONGEST_GOAL, MOST_FOOD};
        let mut world = World::new();
        world.spawn((ChallengeRules(Rules {
            goal: "word ".repeat(10_000),
            duration: Milliseconds(1e12),
            stars: [f64::NAN, 3.0],
            ..Rules::new("Forever", Task::Forage { food: 1_000_000 })
        }),));
        let loaded = load(&saved(&world)).unwrap().world;
        let rules = loaded
            .query::<&ChallengeRules>()
            .iter()
            .next()
            .unwrap()
            .0
            .clone();
        assert_eq!(rules.duration, LONGEST_DURATION);
        assert_eq!(rules.goal.chars().count(), LONGEST_GOAL);
        assert_eq!(rules.task, Task::Forage { food: MOST_FOOD });
        assert!(rules.stars.iter().all(|mark| mark.is_finite()));
    }

    #[test]
    fn a_long_history_keeps_its_newest_voltages_and_the_spikes_among_them() {
        let mut world = World::new();
        let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::ZERO);
        let voltmeter =
            Meter::Voltmeter.spawn_measuring(&mut world, neuron, Vec3::new(10.0, 0.0, 0.0));
        let (wire, _) = measured(&world, voltmeter)[0];
        let spacing = Milliseconds(0.1);
        let samples = 5 * VOLTMETER_MEASUREMENTS;
        let mut long = VoltageSeries {
            measurements: RollingWindow::new(samples),
            spike_times: Vec::new(),
        };
        for sample in 0..samples {
            long.measurements.push(VoltageMeasurement {
                voltage: Millivolts(-65.0),
                time: spacing * sample as f64,
            });
        }
        long.spike_times = vec![Milliseconds(1.0), spacing * (samples - 10) as f64];
        *world.get::<&mut VoltageSeries>(wire).unwrap() = long;

        let loaded = load(&saved(&world)).unwrap().world;

        let series = loaded.get::<&VoltageSeries>(wire).unwrap();
        assert_eq!(series.measurements.len(), VOLTMETER_MEASUREMENTS);
        assert_eq!(
            series.measurements.last().unwrap().time,
            spacing * (samples - 1) as f64
        );
        assert_eq!(series.spike_times, [spacing * (samples - 10) as f64]);
    }
}
