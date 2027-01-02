use glam::Vec3;
use hecs::{Entity, World};

use neuronify_core::constants::DEFAULT_SPEED;
use neuronify_core::dendrites::{compartment_tree, spawn_dendrites};
use neuronify_core::elements::{
    spawn_cable, spawn_compartment, spawn_ending, spawn_synapse, Element,
};
use neuronify_core::measurement::firing_rate::RatePlot;
use neuronify_core::measurement::voltmeter::VoltmeterRange;
use neuronify_core::measurement::Meter;
use neuronify_core::note::drawing::{NOTE_FONT_DATA, NOTE_MARGIN, NOTE_TEXT_HEIGHT};
use neuronify_core::note::{Annotation, NoteSize};
use neuronify_core::simulation::model::prepare;
use neuronify_core::simulation::settle_physics;
use neuronify_core::stimuli::poisson_generator::PoissonGenerator;
use neuronify_core::stimuli::receptive_field::{ReceptiveField, ReceptiveFieldCell};
use neuronify_core::stimuli::regular_spike_generator::RegularSpikeGenerator;
use neuronify_core::stimuli::visual_input::{spawn_picture_wire, Pattern, VisualInput};
use neuronify_core::stimuli::{CurrentClamp, Stimulus};
use neuronify_core::{
    AdaptationCurrent, Connection, CurrentSynapse, Hertz, Label, LeakCurrent, LeakyNeuron,
    LowThresholdCalcium, MeterSize, Microsiemens, Milliseconds, Millivolts, Nanoamperes,
    NeuronDisplay, NeuronType, NodeState, Plasticity, Position, Preparation, Setting,
    SEGMENT_LENGTH,
};

const CURRENT_DRAWN_AT_FULL_STRENGTH: Nanoamperes = Nanoamperes(6.0);
const WIDTH: f32 = 24.0;
const GAP: f32 = 1.2;

struct Sheet {
    world: World,
    top: f32,
}

impl Sheet {
    fn new() -> Sheet {
        Sheet {
            world: World::new(),
            top: 0.0,
        }
    }

    fn at(right: f32, up: f32) -> Vec3 {
        Vec3::new(up, 0.0, right)
    }

    fn text(&mut self, text: &str) {
        let wrapped = visula::text::tessellate_text_wrapped(
            NOTE_FONT_DATA,
            text,
            NOTE_TEXT_HEIGHT,
            WIDTH - 2.0 * NOTE_MARGIN,
        )
        .expect("the note font should lay out text");
        let height = wrapped.height + 2.0 * NOTE_MARGIN;
        note(
            &mut self.world,
            Sheet::at(WIDTH / 2.0, self.top - height / 2.0),
            WIDTH,
            height,
            text,
        );
        self.top -= height + GAP;
    }

    fn row(&mut self, height: f32) -> f32 {
        let middle = self.top - height / 2.0;
        self.top -= height + GAP;
        middle
    }

    fn add(&mut self, element: Element, right: f32, up: f32) -> Entity {
        element.spawn(&mut self.world, Sheet::at(right, up))
    }

    fn label(&mut self, entity: Entity, text: &str) {
        label(&mut self.world, entity, text);
    }

    fn inhibitory(&mut self, neuron: Entity) {
        *self
            .world
            .get::<&mut NeuronType>(neuron)
            .expect("neurons and generators spawn with a NeuronType") = NeuronType::Inhibitory;
    }

    fn slow_inhibition(&mut self, from: Entity, to: Entity) -> Entity {
        let synapse = self.lasting_inhibition(from, to);
        self.world
            .get::<&mut CurrentSynapse>(synapse)
            .expect("synapses spawn with a CurrentSynapse")
            .tau = Milliseconds(50.0);
        synapse
    }

    fn lasting_inhibition(&mut self, from: Entity, to: Entity) -> Entity {
        let synapse = self.synapse(from, to, Nanoamperes(3.0));
        let mut current = self
            .world
            .get::<&mut CurrentSynapse>(synapse)
            .expect("synapses spawn with a CurrentSynapse");
        current.tau = Milliseconds(10.0);
        current.delay = Milliseconds(1.0);
        drop(current);
        synapse
    }

    fn connect(&mut self, from: Entity, to: Entity) -> Entity {
        spawn_synapse(&mut self.world, from, to)
    }

    fn synapse(&mut self, from: Entity, to: Entity, maximum_current: Nanoamperes) -> Entity {
        let synapse = self.connect(from, to);
        let mut current = self
            .world
            .get::<&mut CurrentSynapse>(synapse)
            .expect("synapses spawn with a CurrentSynapse");
        current.maximum_current = maximum_current;
        let charge =
            maximum_current * current.tau / (CURRENT_DRAWN_AT_FULL_STRENGTH * Milliseconds(2.0));
        self.world
            .get::<&mut Connection>(synapse)
            .expect("synapses and cables spawn with a Connection")
            .strength = charge.clamp(0.4, 1.5);
        synapse
    }

    fn current(&mut self, to: Entity, current: Nanoamperes, right: f32, up: f32) -> Entity {
        let source = self.add(Element::Stimulus(Stimulus::CurrentSource), right, up);
        self.world
            .get::<&mut CurrentClamp>(source)
            .expect("current sources spawn with a CurrentClamp")
            .current_output = current;
        self.connect(source, to);
        source
    }

    fn hold_up(&mut self, neuron: Entity, current: Nanoamperes) {
        let held = {
            let leaky = self
                .world
                .get::<&LeakyNeuron>(neuron)
                .expect("neurons spawn with a LeakyNeuron");
            let leak = self
                .world
                .get::<&LeakCurrent>(neuron)
                .expect("neurons spawn with a LeakCurrent");
            leaky.resting_potential + leak.resistance * current
        };
        self.world
            .get::<&mut NodeState>(neuron)
            .expect("neurons spawn with a NodeState")
            .voltage = held;
        self.world
            .get::<&mut LowThresholdCalcium>(neuron)
            .expect("thalamic neurons spawn with a LowThresholdCalcium")
            .available = 0.0;
    }

    fn refractory_period(&mut self, neuron: Entity, period: Milliseconds) {
        self.world
            .get::<&mut LeakyNeuron>(neuron)
            .expect("neurons spawn with a LeakyNeuron")
            .refractory_period = period;
    }

    fn rate_plot(&mut self, target: Entity, left: f32, up: f32, maximum: Hertz) {
        let plot = Meter::RatePlot.spawn_measuring(&mut self.world, target, Sheet::at(left, up));
        *self
            .world
            .get::<&mut RatePlot>(plot)
            .expect("rate plots spawn with a RatePlot") = RatePlot {
            kernel_width: Milliseconds(100.0),
            maximum,
            ..Default::default()
        };
        *self
            .world
            .get::<&mut MeterSize>(plot)
            .expect("meters spawn with a MeterSize") = MeterSize {
            width: 14.5,
            height: 4.0,
        };
    }

    fn spike_detector(&mut self, targets: &[Entity], left: f32, up: f32, width: f32, height: f32) {
        let detector =
            Meter::SpikeDetector.spawn_measuring(&mut self.world, targets[0], Sheet::at(left, up));
        for &target in &targets[1..] {
            Meter::SpikeDetector.wire(&mut self.world, target, detector);
        }
        *self
            .world
            .get::<&mut MeterSize>(detector)
            .expect("meters spawn with a MeterSize") = MeterSize { width, height };
    }

    fn pressed(&mut self, element: Element, name: &str, up: f32) -> Entity {
        let sensor = self.add(Element::Stimulus(Stimulus::TouchSensor), 1.5, up);
        let neuron = self.add(element, 6.5, up);
        self.label(neuron, name);
        self.connect(sensor, neuron);
        neuron
    }

    fn learning_synapse(
        &mut self,
        from: Entity,
        to: Entity,
        maximum_current: Nanoamperes,
        plasticity: Plasticity,
    ) {
        let synapse = self.synapse(from, to, maximum_current);
        self.world
            .get::<&mut Connection>(synapse)
            .expect("synapses and cables spawn with a Connection")
            .strength = 2.0;
        self.world
            .insert_one(synapse, plasticity)
            .expect("the synapse was just spawned");
    }

    fn threshold_voltmeter(&mut self, target: Entity, up: f32) {
        let voltmeter = self.voltmeter(target, 16.0, up, 8.0, 5.0);
        *self
            .world
            .get::<&mut VoltmeterRange>(voltmeter)
            .expect("voltmeters spawn with a VoltmeterRange") = VoltmeterRange {
            minimum: Millivolts(-80.0),
            maximum: Millivolts(-40.0),
        };
    }

    fn position(&self, entity: Entity) -> Vec3 {
        self.world
            .get::<&Position>(entity)
            .expect("elements spawn with a Position")
            .position
    }

    fn axon(&mut self, from: Entity, to: Entity) -> Vec<Entity> {
        let (start, end) = (self.position(from), self.position(to));
        let neuron_type = *self
            .world
            .get::<&NeuronType>(from)
            .expect("neurons and generators spawn with a NeuronType");
        let pieces = (start.distance(end) / SEGMENT_LENGTH).round().max(1.0) as usize;
        let mut previous = from;
        let mut compartments = Vec::new();
        for piece in 1..pieces {
            let at = start.lerp(end, piece as f32 / pieces as f32);
            let compartment = spawn_compartment(&mut self.world, at, neuron_type);
            spawn_cable(&mut self.world, previous, compartment);
            compartments.push(compartment);
            previous = compartment;
        }
        spawn_ending(&mut self.world, previous, to);
        compartments
    }

    fn branch_near(&self, neuron: Entity, right: f32, up: f32) -> Entity {
        let target = Sheet::at(right, up);
        compartment_tree(&self.world, neuron)
            .into_iter()
            .min_by(|a, b| {
                let distance = |entity: &Entity| self.position(*entity).distance(target);
                distance(a).total_cmp(&distance(b))
            })
            .expect("the neuron should have grown dendrites")
    }

    fn voltmeter(&mut self, target: Entity, left: f32, up: f32, width: f32, height: f32) -> Entity {
        let voltmeter =
            Meter::Voltmeter.spawn_measuring(&mut self.world, target, Sheet::at(left, up));
        *self
            .world
            .get::<&mut MeterSize>(voltmeter)
            .expect("meters spawn with a MeterSize") = MeterSize { width, height };
        voltmeter
    }
}

fn at(up: f32, right: f32) -> Vec3 {
    Vec3::new(up, 0.0, right)
}

fn note(world: &mut World, position: Vec3, width: f32, height: f32, text: &str) {
    let note = Element::Note.spawn(world, position);
    world
        .get::<&mut Annotation>(note)
        .expect("notes spawn with an Annotation")
        .text = text.to_string();
    *world
        .get::<&mut NoteSize>(note)
        .expect("notes spawn with a NoteSize") = NoteSize { width, height };
}

fn label(world: &mut World, entity: Entity, text: &str) {
    world
        .get::<&mut Label>(entity)
        .expect("neurons spawn with a Label")
        .text = text.to_string();
}

fn synapse(world: &mut World, from: Entity, to: Entity, maximum_current: Nanoamperes) {
    let synapse = spawn_synapse(world, from, to);
    world
        .get::<&mut CurrentSynapse>(synapse)
        .expect("synapses spawn with a CurrentSynapse")
        .maximum_current = maximum_current;
}

pub fn listening_to_a_neuron() -> World {
    let mut world = World::new();
    let picture = Stimulus::VisualInput.spawn(&mut world, at(0.0, -9.0));
    *world
        .get::<&mut VisualInput>(picture)
        .expect("visual inputs spawn with a VisualInput") = VisualInput {
        pattern: Pattern::Grating,
        phase: 0.75,
        ..Default::default()
    };
    let field = Stimulus::ReceptiveField.spawn(&mut world, at(-7.5, -9.0));
    *world
        .get::<&mut ReceptiveFieldCell>(field)
        .expect("receptive fields spawn with a ReceptiveFieldCell") = ReceptiveFieldCell {
        field: ReceptiveField::Orientation {
            angle: 0.0,
            x: 0.0,
            y: 0.0,
        },
        sensitivity: Hertz(10000.0),
        ..Default::default()
    };
    spawn_picture_wire(&mut world, picture, field);
    let neuron = Element::ExcitatoryNeuron.spawn(&mut world, at(0.0, 0.0));
    label(&mut world, neuron, "Cortex");
    synapse(&mut world, field, neuron, Nanoamperes(1.5));
    Meter::Loudspeaker.spawn_measuring(&mut world, neuron, at(3.0, 4.0));
    Meter::SpikeDetector.spawn_measuring(&mut world, neuron, at(-5.0, 3.0));
    note(
        &mut world,
        at(9.0, -1.0),
        22.0,
        5.0,
        "Hubel and Wiesel found the neurons that see edges by listening to their spikes \
         as clicks. This neuron fires as the stripes pass when they lie at the angle \
         its receptive field prefers. Turn the picture angle and listen to the clicks fade.",
    );
    world
}

pub fn adaptive_inhibition() -> World {
    let mut world = World::new();
    let drive = Stimulus::RegularSpikeGenerator.spawn(&mut world, at(0.0, -11.0));
    world
        .get::<&mut RegularSpikeGenerator>(drive)
        .expect("regular generators spawn with a RegularSpikeGenerator")
        .frequency = Hertz(400.0);
    let output = Element::ExcitatoryNeuron.spawn(&mut world, at(0.0, 0.0));
    label(&mut world, output, "Output");
    let adaptive = Element::AdaptiveNeuron.spawn(&mut world, at(5.0, -5.0));
    *world
        .get::<&mut NeuronType>(adaptive)
        .expect("neurons and generators spawn with a NeuronType") = NeuronType::Inhibitory;
    *world
        .get::<&mut AdaptationCurrent>(adaptive)
        .expect("adaptive neurons spawn with an AdaptationCurrent") = AdaptationCurrent {
        adaptation: Microsiemens(0.008),
        time_constant: Milliseconds(400.0),
        ..Default::default()
    };
    label(&mut world, adaptive, "Adaptive");
    let noise = Stimulus::PoissonGenerator.spawn(&mut world, at(-6.0, -6.0));
    *world
        .get::<&mut NeuronType>(noise)
        .expect("neurons and generators spawn with a NeuronType") = NeuronType::Inhibitory;
    world
        .get::<&mut PoissonGenerator>(noise)
        .expect("Poisson generators spawn with a PoissonGenerator")
        .rate = Hertz(30.0);
    synapse(&mut world, drive, output, Nanoamperes(3.0));
    synapse(&mut world, drive, adaptive, Nanoamperes(6.0));
    synapse(&mut world, adaptive, output, Nanoamperes(4.0));
    synapse(&mut world, noise, output, Nanoamperes(2.0));
    Meter::Voltmeter.spawn_measuring(&mut world, output, at(-2.0, 5.0));
    let plot = Meter::RatePlot.spawn_measuring(&mut world, output, at(-9.0, 5.0));
    *world
        .get::<&mut RatePlot>(plot)
        .expect("rate plots spawn with a RatePlot") = RatePlot {
        window: Milliseconds(150.0),
        kernel_width: Milliseconds(50.0),
        maximum: Hertz(200.0),
        ..Default::default()
    };
    note(
        &mut world,
        at(12.5, 2.0),
        22.0,
        5.0,
        "The adaptive neuron is inhibitory. At first it holds the output back, \
         but as it adapts the output fires more and more. The random spikes from the \
         inhibitory generator below keep the output from firing like clockwork.",
    );
    world
}

pub fn adaptation() -> World {
    let mut sheet = Sheet::new();
    sheet.text(
        "The neuron on the right adapts: each spike makes the next one harder. \
         Press the touch sensor a few times in a row and watch it start to skip.",
    );
    let up = sheet.row(5.0);
    let sensor = sheet.add(Element::Stimulus(Stimulus::TouchSensor), 1.5, up);
    let regular = sheet.add(Element::ExcitatoryNeuron, 6.5, up);
    let adaptive = sheet.add(Element::AdaptiveNeuron, 11.5, up);
    sheet.label(adaptive, "Adaptive");
    sheet.connect(sensor, regular);
    sheet.synapse(regular, adaptive, Nanoamperes(3.0));
    sheet.voltmeter(adaptive, 14.5, up, 9.5, 5.0);
    sheet.text(
        "Leave it alone for a while and it recovers, \
         firing on every press again.",
    );
    sheet.world
}

pub fn bursting() -> World {
    let mut sheet = Sheet::new();
    sheet.text(
        "A bursting neuron fires a burst of spikes when triggered. \
         Press the touch sensor once.",
    );
    let up = sheet.row(5.0);
    let sensor = sheet.add(Element::Stimulus(Stimulus::TouchSensor), 1.5, up);
    let bursting = sheet.add(Element::BurstNeuron, 7.0, up);
    sheet.label(bursting, "Bursting");
    sheet.connect(sensor, bursting);
    sheet.voltmeter(bursting, 10.5, up, 13.5, 5.0);
    sheet.text(
        "The first spike switches on a current inside the neuron. \
         It keeps the neuron firing until it fades a moment later. \
         Press again right away and the burst is shorter, \
         since the current needs a while to recover.",
    );
    sheet.world
}

pub fn thalamic_neuron() -> World {
    let mut sheet = Sheet::new();
    sheet.text(
        "This thalamic neuron is at rest. \
         Press its touch sensor: a small push sets off a burst of spikes.",
    );
    let up = sheet.row(5.0);
    let sensor = sheet.add(Element::Stimulus(Stimulus::TouchSensor), 1.5, up);
    let resting = sheet.add(Element::ThalamicNeuron, 7.0, up);
    sheet.label(resting, "Resting");
    sheet.synapse(sensor, resting, PRESS);
    sheet.voltmeter(resting, 10.5, up, 13.5, 5.0);
    sheet.text(
        "The same kind of neuron, held up by a weak current. \
         Press its sensor: the same push now fires a single spike.",
    );
    let held_up = sheet.row(9.0) - 2.0;
    let sensor = sheet.add(Element::Stimulus(Stimulus::TouchSensor), 1.5, held_up);
    let held = sheet.add(Element::ThalamicNeuron, 7.0, held_up);
    sheet.label(held, "Held up");
    sheet.synapse(sensor, held, PRESS);
    sheet.current(held, HOLDING_CURRENT, 7.0, held_up + 5.0);
    sheet.voltmeter(held, 10.5, held_up, 13.5, 5.0);
    sheet.hold_up(held, HOLDING_CURRENT);
    sheet.text(
        "Calcium channels carry the burst. Holding the neuron up closes them, \
         and they only open again after a rest at a low voltage. \
         The thalamus fires in both ways, with more bursts during sleep.",
    );
    sheet.world
}

const HOLDING_CURRENT: Nanoamperes = Nanoamperes(0.12);
const PRESS: Nanoamperes = Nanoamperes(1.2);

pub fn firing_threshold() -> World {
    let mut sheet = Sheet::new();
    sheet.text("Each neuron gets a steady current from its source, the weakest at the top.");
    for current in [0.14, 0.2, 0.4] {
        let up = sheet.row(4.0);
        let neuron = sheet.add(Element::ExcitatoryNeuron, 6.5, up);
        sheet.current(neuron, Nanoamperes(current), 1.5, up);
        sheet.voltmeter(neuron, 9.5, up, 14.5, 4.0);
    }
    sheet.text(
        "The weakest current never lifts the top neuron to its threshold at −55 mV, \
         so it never fires. Above the threshold, a stronger current makes a neuron fire faster.",
    );
    sheet.text(
        "Select a current source and change its current \
         to find the weakest one that makes the neuron fire.",
    );
    sheet.text(
        "Based on figure 8.5a in Principles of Computational Modelling in Neuroscience \
         by David Sterratt and others (Cambridge University Press, 2011).",
    );
    sheet.world
}

pub fn refractory_period() -> World {
    let mut sheet = Sheet::new();
    sheet.text(
        "Both neurons get the same current. After each spike, the top neuron rests for 2 ms \
         and the bottom one for 10 ms before it can fire again.",
    );
    let top = sheet.row(4.0);
    let bottom = sheet.row(4.0);
    let short = sheet.add(Element::ExcitatoryNeuron, 6.5, top);
    let long = sheet.add(Element::ExcitatoryNeuron, 6.5, bottom);
    sheet.label(short, "2 ms");
    sheet.label(long, "10 ms");
    sheet.refractory_period(short, Milliseconds(2.0));
    sheet.refractory_period(long, Milliseconds(10.0));
    let source = sheet.current(short, Nanoamperes(1.0), 1.5, (top + bottom) / 2.0);
    sheet.connect(source, long);
    sheet.rate_plot(short, 9.5, top, Hertz(300.0));
    sheet.rate_plot(long, 9.5, bottom, Hertz(300.0));
    sheet.text(
        "Select the current source and raise the current. The top neuron fires faster and faster, \
         but the bottom one never passes 100 spikes per second, one every 10 ms.",
    );
    sheet.text(
        "Based on figure 8.5b in Principles of Computational Modelling in Neuroscience \
         by David Sterratt and others (Cambridge University Press, 2011).",
    );
    sheet.world
}

pub fn body_temperature() -> World {
    let mut sheet = Sheet::new();
    prepare(&mut sheet.world, Preparation::Mammal);
    sheet.text(
        "By default we simulate squid neurons in Neuronify. \
         In this simulation, we have added more ion channels to the axons and dendrites. \
         These allow us to simulate mammalian neurons at body temperature.",
    );
    let up = sheet.row(25.0);
    let receiver = sheet.add(Element::ExcitatoryNeuron, 18.0, up - 4.5);
    spawn_dendrites(&mut sheet.world, receiver);
    let branch = sheet.branch_near(receiver, 12.0, up);
    let meeting = sheet.position(branch);
    let sender = sheet.add(Element::ExcitatoryNeuron, 4.5, meeting.x);
    let sensor = sheet.add(Element::Stimulus(Stimulus::TouchSensor), 1.0, meeting.x);
    sheet.connect(sensor, sender);
    let axon = sheet.axon(sender, branch);
    let below = sheet.row(5.0);
    sheet.voltmeter(axon[axon.len() / 2], 0.0, below, 11.5, 5.0);
    sheet.voltmeter(branch, 12.5, below, 11.5, 5.0);
    sheet.text(
        "Press the touch sensor to watch the action potential. \
         Then change to squid neurons in the menu and try again. \
         Notice how the spike is slower and lasts longer in squids.",
    );
    sheet.text(
        "Warm each kind with the temperature slider. \
         Squid axons stop carrying spikes above about 30 °C. \
         Mammalian axons keep going, but the spike in the dendrite shrinks, \
         and at 42 °C it no longer makes the neuron fire.",
    );
    sheet.world
}

pub fn summation() -> World {
    let mut sheet = Sheet::new();
    sheet.text(
        "Each neuron on the left fires once when you press its touch sensor. \
         One spike alone is too weak to make the output neuron fire.",
    );
    let middle = sheet.row(12.0);
    let output = sheet.add(Element::ExcitatoryNeuron, 13.5, middle);
    sheet.label(output, "Output");
    for offset in [4.5, 0.0, -4.5] {
        let up = middle + offset;
        let sensor = sheet.add(Element::Stimulus(Stimulus::TouchSensor), 1.5, up);
        let input = sheet.add(Element::ExcitatoryNeuron, 6.5, up);
        sheet.connect(sensor, input);
        sheet.synapse(input, output, Nanoamperes(1.4));
    }
    sheet.voltmeter(output, 16.0, middle, 8.0, 5.0);
    sheet.text(
        "Press two sensors right after each other: \
         the two inputs add up and lift the output over its threshold. \
         Pressing one sensor twice in quick succession works too, \
         because the second spike arrives before the first has leaked away.",
    );
    sheet.world
}

pub fn reverberation() -> World {
    let mut sheet = Sheet::new();
    sheet.text(
        "These four neurons form a loop, as in tutorial 5, but the one on the left adapts. \
         Press the touch sensor to send a spike around the loop.",
    );
    let middle = sheet.row(10.0);
    let sensor = sheet.add(Element::Stimulus(Stimulus::TouchSensor), 1.5, middle);
    let adaptive = sheet.add(Element::AdaptiveNeuron, 6.0, middle);
    sheet.label(adaptive, "Adaptive");
    let top = sheet.add(Element::ExcitatoryNeuron, 10.0, middle + 4.0);
    let right = sheet.add(Element::ExcitatoryNeuron, 14.0, middle);
    let bottom = sheet.add(Element::ExcitatoryNeuron, 10.0, middle - 4.0);
    sheet.connect(sensor, adaptive);
    let ring = [adaptive, top, right, bottom];
    for (index, &from) in ring.iter().enumerate() {
        sheet.synapse(from, ring[(index + 1) % ring.len()], Nanoamperes(3.0));
    }
    sheet.voltmeter(right, 16.5, middle, 7.5, 4.0);
    sheet.text(
        "The spikes keep circling long after your press, until the adaptive neuron \
         grows too tired to pass them on. Activity that outlasts its input like this \
         is called reverberation.",
    );
    sheet.world
}

pub fn half_center_oscillator() -> World {
    let mut sheet = Sheet::new();
    sheet.text(
        "Each inhibitory neuron gets a steady current and holds the other one back, \
         so only one of them fires at a time. Both adapt, so the one that fires slowly tires \
         until the other breaks free.",
    );
    let middle = sheet.row(9.0);
    let top = sheet.add(Element::AdaptiveNeuron, 7.0, middle + 3.0);
    let bottom = sheet.add(Element::AdaptiveNeuron, 7.0, middle - 3.0);
    for (neuron, up) in [(top, middle + 3.0), (bottom, middle - 3.0)] {
        sheet.inhibitory(neuron);
        sheet.current(neuron, Nanoamperes(0.5), 1.5, up);
    }
    sheet.lasting_inhibition(top, bottom);
    sheet.lasting_inhibition(bottom, top);
    sheet
        .world
        .get::<&mut NodeState>(bottom)
        .expect("neurons spawn with a NodeState")
        .voltage = Millivolts(-75.0);
    sheet.spike_detector(&[top, bottom], 10.5, middle, 13.5, 9.0);
    sheet.text(
        "Pairs like this take turns in the circuits that drive walking and swimming, \
         and in the heartbeat of leeches. Such a pair is called a half-center oscillator.",
    );
    sheet.world
}

pub fn feedback_loops() -> World {
    let mut sheet = Sheet::new();
    sheet.text(
        "Both chains get the same steady input. In the top chain the output excites a partner \
         that excites it back. In the bottom chain the partner is inhibitory and holds it back.",
    );
    for (name, partner_element) in [
        ("Faster", Element::ExcitatoryNeuron),
        ("Slower", Element::InhibitoryNeuron),
    ] {
        let up = sheet.row(4.0);
        let input = sheet.add(Element::ExcitatoryNeuron, 7.5, up);
        sheet.current(input, Nanoamperes(0.3), 1.5, up);
        let output = sheet.add(Element::ExcitatoryNeuron, 14.5, up);
        let partner = sheet.add(partner_element, 21.5, up);
        sheet.label(input, "Input");
        sheet.label(output, name);
        sheet.synapse(input, output, Nanoamperes(3.0));
        sheet.synapse(output, partner, Nanoamperes(3.0));
        sheet.synapse(partner, output, Nanoamperes(3.0));
        let below = sheet.row(5.0);
        sheet.spike_detector(&[input, output], 9.5, below, 13.5, 5.0);
    }
    sheet.text(
        "The excitatory loop keeps itself going and fires much faster than its input. \
         The inhibitory loop slows its output down. \
         These are positive and negative feedback loops.",
    );
    sheet.world
}

pub fn disinhibition() -> World {
    let mut sheet = Sheet::new();
    sheet.text(
        "The output neuron gets a steady current and would fire on its own, \
         but the inhibitory neuron next to it holds it back like a brake.",
    );
    let up = sheet.row(9.0) - 3.0;
    let sensor = sheet.add(Element::Stimulus(Stimulus::TouchSensor), 1.5, up);
    let release = sheet.add(Element::BurstNeuron, 7.5, up);
    let brake = sheet.add(Element::InhibitoryNeuron, 14.0, up);
    let output = sheet.add(Element::ExcitatoryNeuron, 20.5, up);
    sheet.inhibitory(release);
    sheet.label(brake, "Brake");
    sheet.label(output, "Output");
    sheet.current(brake, Nanoamperes(0.3), 14.0, up + 6.0);
    sheet.current(output, Nanoamperes(0.3), 20.5, up + 6.0);
    sheet.connect(sensor, release);
    sheet.slow_inhibition(release, brake);
    sheet.lasting_inhibition(brake, output);
    let below = sheet.row(5.0);
    sheet.voltmeter(output, 2.5, below, 16.0, 5.0);
    sheet.text(
        "Press the touch sensor. Its neuron fires a burst that holds back the brake, \
         and the output fires for a while. Holding back a neuron that holds back another \
         is called disinhibition.",
    );
    sheet.text(
        "Disinhibition is common in the brain. In the cortex it helps with learning \
         (Letzkus, Wolff and Lüthi, Neuron, 2015).",
    );
    sheet.world
}

pub fn feedback_inhibition() -> World {
    let mut sheet = Sheet::new();
    sheet.text(
        "A steady current makes the input neuron fire, \
         and the signal passes down the chain to the output.",
    );
    let middle = sheet.row(13.0) - 0.5;
    let input = sheet.add(Element::ExcitatoryNeuron, 6.0, middle + 5.0);
    sheet.current(input, Nanoamperes(0.3), 1.5, middle + 5.0);
    let relay = sheet.add(Element::ExcitatoryNeuron, 6.0, middle);
    let output = sheet.add(Element::ExcitatoryNeuron, 6.0, middle - 5.0);
    let feedback = sheet.add(Element::InhibitoryNeuron, 10.0, middle);
    sheet.label(input, "Input");
    sheet.synapse(input, relay, Nanoamperes(3.0));
    sheet.synapse(relay, output, Nanoamperes(3.0));
    sheet.synapse(output, feedback, Nanoamperes(3.0));
    sheet.synapse(feedback, relay, Nanoamperes(3.0));
    sheet.spike_detector(&[input, output], 13.0, middle, 11.0, 8.0);
    sheet.text(
        "Each time the output fires, it wakes the inhibitory neuron, \
         which reaches back and holds the chain down for a moment. \
         The output fires about half as often as the input. \
         This is called feedback inhibition.",
    );
    sheet.world
}

const PRESSURE: [f64; 5] = [0.18, 0.25, 0.4, 0.25, 0.18];
const SIDEWAYS_PULL: Nanoamperes = Nanoamperes(1.5);

pub fn lateral_inhibition() -> World {
    let mut sheet = Sheet::new();
    NeuronDisplay {
        firing_rate: true,
        ..Default::default()
    }
    .set_in(&mut sheet.world);
    sheet.text(
        "A pencil pressing on the skin pushes hardest under its tip. \
         The current sources stand for the pressure on five spots of skin, \
         strongest in the middle.",
    );
    let up = sheet.row(17.0) - 0.5;
    let spacing = WIDTH / PRESSURE.len() as f32;
    let right_of = |index: usize| spacing * (index as f32 + 0.5);
    let skin: Vec<Entity> = (0..PRESSURE.len())
        .map(|index| sheet.add(Element::ExcitatoryNeuron, right_of(index), up + 3.5))
        .collect();
    let partners: Vec<Entity> = (0..PRESSURE.len())
        .map(|index| sheet.add(Element::InhibitoryNeuron, right_of(index), up - 1.5))
        .collect();
    let outputs: Vec<Entity> = (0..PRESSURE.len())
        .map(|index| sheet.add(Element::ExcitatoryNeuron, right_of(index), up - 6.5))
        .collect();
    for (index, &pressure) in PRESSURE.iter().enumerate() {
        sheet.current(
            skin[index],
            Nanoamperes(pressure),
            right_of(index),
            up + 8.0,
        );
        sheet.synapse(skin[index], outputs[index], Nanoamperes(3.0));
        sheet.synapse(skin[index], partners[index], Nanoamperes(3.0));
        for neighbour in [index.wrapping_sub(1), index + 1] {
            if neighbour < PRESSURE.len() {
                sheet.synapse(partners[index], outputs[neighbour], SIDEWAYS_PULL);
            }
        }
    }
    sheet.text(
        "Each sensory neuron passes its spikes to the output neuron below it, \
         and through an inhibitory neuron it holds back the outputs next to it. \
         The glow under each neuron shows how often it fires. \
         The middle output stands out much more than the middle of the skin.",
    );
    sheet.text(
        "This is called lateral inhibition, and it makes it easier to tell where the pencil is. \
         Select a current source and change its current to press somewhere else.",
    );
    sheet.world
}

const RECEPTIVE_FIELD_SENSITIVITY: Hertz = Hertz(10000.0);
const RECEPTIVE_FIELD_SYNAPSE: Nanoamperes = Nanoamperes(2.0);

pub fn receptive_fields() -> World {
    let mut sheet = Sheet::new();
    sheet.text(
        "Both receptive fields watch the same picture, a dot moving in a circle. \
         Each field is a small spot inside a ring: \
         light on the spot excites it, and light on the ring holds it back. \
         The colors on a field light up where the dot falls on it.",
    );
    let up = sheet.row(11.0);
    let picture = sheet.add(Element::Stimulus(Stimulus::VisualInput), 4.5, up);
    *sheet
        .world
        .get::<&mut VisualInput>(picture)
        .expect("visual inputs spawn with a VisualInput") = VisualInput {
        pattern: Pattern::Dot,
        ..Default::default()
    };
    let mut neurons = Vec::new();
    for (spot, offset) in [(0.25, 2.8), (-0.25, -2.8)] {
        let field = sheet.add(
            Element::Stimulus(Stimulus::ReceptiveField),
            12.5,
            up + offset,
        );
        *sheet
            .world
            .get::<&mut ReceptiveFieldCell>(field)
            .expect("receptive fields spawn with a ReceptiveFieldCell") = ReceptiveFieldCell {
            field: ReceptiveField::CenterSurround {
                off_center: false,
                x: spot,
                y: 0.0,
            },
            sensitivity: RECEPTIVE_FIELD_SENSITIVITY,
            ..Default::default()
        };
        spawn_picture_wire(&mut sheet.world, picture, field);
        let neuron = sheet.add(Element::ExcitatoryNeuron, 19.0, up + offset);
        sheet.synapse(field, neuron, RECEPTIVE_FIELD_SYNAPSE);
        neurons.push(neuron);
    }
    let detector = sheet.row(6.0);
    sheet.spike_detector(&neurons, 2.0, detector, 20.0, 6.0);
    sheet.text(
        "Each neuron fires when the dot crosses its own spot, \
         so the two take turns. Cells like these in the retina are the first step of seeing.",
    );
    sheet.text(
        "Select the picture to change it or its speed, or a receptive field to move its spot.",
    );
    sheet.world
}

const UNLEARNED: f64 = 0.1;

pub fn associative_learning() -> World {
    let mut sheet = Sheet::new();
    sheet.text("Press Bell, then Food. Repeat until the bell alone makes the saliva neuron fire.");
    let middle = sheet.row(11.0);
    let saliva = sheet.add(Element::ExcitatoryNeuron, 13.5, middle);
    sheet.label(saliva, "Saliva");
    let bell = sheet.pressed(Element::ExcitatoryNeuron, "Bell", middle + 3.5);
    let food = sheet.pressed(Element::ExcitatoryNeuron, "Food", middle - 3.5);
    sheet.synapse(food, saliva, Nanoamperes(3.0));
    let rule = Plasticity {
        potentiation: 0.1,
        depression: 0.05,
        ..Plasticity::starting_at(UNLEARNED)
    };
    sheet.learning_synapse(bell, saliva, Nanoamperes(6.0), rule);
    sheet.threshold_voltmeter(saliva, middle);
    sheet.text(
        "The ring fills as the synapse learns. It gets stronger each time \
         it is active just before the neuron fires.",
    );
    sheet.world
}

const ALREADY_LEARNED: f64 = 0.8;

pub fn learning_and_unlearning() -> World {
    let mut sheet = Sheet::new();
    sheet.text(
        "The neuron already knows the bell. Press Light and quickly Bell, \
         then pause for a few seconds. Repeat this and watch the two rings.",
    );
    let middle = sheet.row(12.5);
    let saliva = sheet.add(Element::ExcitatoryNeuron, 13.5, middle);
    sheet.label(saliva, "Saliva");
    sheet.refractory_period(saliva, Milliseconds(20.0));
    for (name, offset, learned) in [("Light", 4.3, UNLEARNED), ("Bell", 0.0, ALREADY_LEARNED)] {
        let cue = sheet.pressed(Element::ExcitatoryNeuron, name, middle + offset);
        let rule = Plasticity {
            potentiation: 0.15,
            depression: 0.22,
            ..Plasticity::starting_at(learned)
        };
        sheet.learning_synapse(cue, saliva, Nanoamperes(10.0), rule);
    }
    let food = sheet.pressed(Element::ExcitatoryNeuron, "Food", middle - 4.3);
    sheet.synapse(food, saliva, Nanoamperes(3.0));
    sheet.threshold_voltmeter(saliva, middle);
    sheet.text(
        "The light learns from the bell. Once the light makes the neuron fire, \
         the bell comes too late and is unlearned. Press Bell, then Food, to teach it again.",
    );
    sheet.world
}

pub fn sheets() -> Vec<(&'static str, World)> {
    vec![
        ("adaptation.neuronify", adaptation()),
        ("bursting.neuronify", bursting()),
        ("thalamic_neuron.neuronify", thalamic_neuron()),
        ("firing_threshold.neuronify", firing_threshold()),
        ("refractory_period.neuronify", refractory_period()),
        ("body_temperature.neuronify", body_temperature()),
        ("summation.neuronify", summation()),
        ("reverberation.neuronify", reverberation()),
        ("half_center_oscillator.neuronify", half_center_oscillator()),
        ("feedback_loops.neuronify", feedback_loops()),
        ("disinhibition.neuronify", disinhibition()),
        ("feedback_inhibition.neuronify", feedback_inhibition()),
        ("lateral_inhibition.neuronify", lateral_inhibition()),
        ("receptive_fields.neuronify", receptive_fields()),
        ("associative_learning.neuronify", associative_learning()),
        (
            "learning_and_unlearning.neuronify",
            learning_and_unlearning(),
        ),
    ]
}

pub fn examples() -> Vec<(&'static str, World)> {
    let mut examples = vec![
        ("listening_to_a_neuron.neuronify", listening_to_a_neuron()),
        ("adaptive_inhibition.neuronify", adaptive_inhibition()),
    ];
    examples.extend(sheets());
    for (_, world) in &mut examples {
        settle_physics(world);
    }
    examples
}

fn main() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/examples");
    for (file, world) in examples() {
        let bytes = neuronify_core::serialization::save(
            &world,
            Milliseconds::ZERO,
            DEFAULT_SPEED,
            &neuronify_core::serialization::Meta::default(),
        )
        .expect("the example should save");
        std::fs::write(format!("{folder}/{file}"), bytes)
            .expect("the examples folder should be writable");
        println!("Wrote {file}");
    }
}
