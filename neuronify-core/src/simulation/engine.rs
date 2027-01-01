use std::collections::HashMap;

use hecs::{Entity, World};
use neuronify_engine::units::{
    Celsius, Hertz, Micrometres, Microsiemens, Milliseconds, Millivolts, Nanoamperes, Quantity,
};
use neuronify_engine::{
    Adaptation, Alternating, BuildError, Burst, ConductanceSynapse as Conductance,
    CurrentSynapse as Current, LowThresholdCalcium as Calcium, Membrane, Morphology, Network,
    NodeMembrane, Plateau, Rhythm, Site, Spiking, Target, Tree,
};

use super::model::*;
use crate::components::*;
use crate::constants::*;
use crate::measurement::voltmeter::VoltageSeries;
use crate::stimuli::alternating_current::AlternatingCurrent;
use crate::stimuli::poisson_generator::PoissonGenerator;
use crate::stimuli::receptive_field::ReceptiveFieldCell;
use crate::stimuli::regular_spike_generator::RegularSpikeGenerator;
use crate::stimuli::touch_sensor::TouchSensor;
use crate::stimuli::{CurrentClamp, GeneratorDynamics};

const D_LAMBDA: f64 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spike {
    pub entity: Entity,
    pub time: Milliseconds,
}

pub struct ProbeSamples {
    pub wire: Entity,
    pub target: Entity,
    pub samples: Vec<(Milliseconds, Millivolts)>,
}

#[derive(Clone, Copy, Debug)]
enum Firing {
    Rule(usize),
    Crossing(usize),
}

impl Firing {
    fn rule(self) -> Option<usize> {
        match self {
            Firing::Rule(soma) => Some(soma),
            Firing::Crossing(_) => None,
        }
    }

    fn since(self, tree: &Tree) -> Milliseconds {
        match self {
            Firing::Rule(soma) => tree.since_spike(soma),
            Firing::Crossing(detector) => tree.since_crossing(detector),
        }
    }

    fn set_since(self, tree: &mut Tree, since: Milliseconds) {
        match self {
            Firing::Rule(soma) => tree.set_since_spike(soma, since),
            Firing::Crossing(detector) => tree.set_since_crossing(detector, since),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Place {
    entity: Entity,
    tree: usize,
    point: usize,
    soma: Option<Firing>,
}

impl Place {
    fn site(self) -> Site {
        Site {
            tree: self.tree,
            point: self.point,
        }
    }
}

struct BuiltCable {
    entity: Entity,
    tree: usize,
    cable: usize,
}

struct WireProbe {
    wire: Entity,
    target: Entity,
    probe: usize,
}

struct CableLink {
    entity: Entity,
    from: Entity,
    to: Entity,
    cable: Cable,
    membrane: Membrane,
    myelinated: bool,
}

#[derive(Clone, Copy)]
struct BuiltEnding {
    entity: Entity,
    target: Entity,
    source: NeuronType,
}

struct BuiltLingering {
    entity: Entity,
    source: NeuronType,
    index: usize,
}

const FAINTEST_LINGERING: Microsiemens = Microsiemens(1e-6);

pub struct Engine {
    network: Network,
    built_from: Option<u64>,
    preparation: Preparation,
    places: Vec<Option<Place>>,
    nodes: Vec<Place>,
    cables: Vec<BuiltCable>,
    sources: Vec<Entity>,
    source_index: HashMap<Entity, usize>,
    generators: Vec<Entity>,
    conductances: Vec<BuiltEnding>,
    lingering: Vec<BuiltLingering>,
    currents: Vec<Entity>,
    adaptations: Vec<Entity>,
    bursts: Vec<Entity>,
    plateaus: Vec<Entity>,
    calcium: Vec<Entity>,
    clamps: HashMap<Site, Nanoamperes>,
    cable_conductances: HashMap<Entity, f64>,
    probes: Vec<WireProbe>,
    touched: Vec<Site>,
    spikes: Vec<Spike>,
}

impl Default for Engine {
    fn default() -> Self {
        Engine::starting_at(Milliseconds::ZERO)
    }
}

fn soma(world: &World, entity: Entity) -> bool {
    world.satisfies::<&LeakyNeuron>(entity)
}

fn compartment(world: &World, entity: Entity) -> bool {
    world.satisfies::<&Compartment>(entity)
}

fn node(world: &World, entity: Entity) -> bool {
    soma(world, entity) || compartment(world, entity)
}

fn dendritic(world: &World, entity: Entity) -> bool {
    world.satisfies::<&Dendrite>(entity)
}

fn positive_or<T: Quantity>(value: T, fallback: T) -> T {
    if value.value().is_finite() && value.value() > 0.0 {
        value
    } else {
        fallback
    }
}

fn non_negative_or<T: Quantity>(mut value: T, fallback: T) -> T {
    if value.value().is_finite() && value.value() >= 0.0 {
        *value.value_mut() = value.value().abs();
        value
    } else {
        fallback
    }
}

fn bounded_cable(cable: &Cable) -> Cable {
    Cable {
        length: positive_or(cable.length, SEGMENT_LENGTH as f64 * MICROMETRES_PER_UNIT),
        diameter: positive_or(cable.diameter, Preparation::Squid.axon_diameter()),
    }
}

fn bounded_membrane(membrane: &Membrane) -> Membrane {
    let squid = Membrane::squid();
    Membrane {
        capacitance: positive_or(membrane.capacitance, squid.capacitance),
        axial_resistivity: positive_or(membrane.axial_resistivity, squid.axial_resistivity),
        leak: non_negative_or(membrane.leak, squid.leak),
        ..membrane.clone()
    }
}

fn bounded_celsius(world: &World) -> Celsius {
    let preparation = Preparation::of(world);
    let celsius = Temperature::of(world).celsius;
    if celsius.is_finite() {
        celsius.clamp(
            *preparation.temperatures().start(),
            *preparation.temperatures().end(),
        )
    } else {
        preparation.celsius()
    }
}

fn root(parents: &mut [usize], mut index: usize) -> usize {
    while parents[index] != index {
        parents[index] = parents[parents[index]];
        index = parents[index];
    }
    index
}

fn node_membrane(world: &World, entity: Entity, links: &[&CableLink]) -> NodeMembrane {
    let touching = || {
        links
            .iter()
            .filter(move |link| link.from == entity || link.to == entity)
    };
    let Ok(neuron) = world.get::<&LeakyNeuron>(entity) else {
        if touching().any(|link| link.myelinated) {
            let diameter = touching()
                .filter(|link| link.myelinated)
                .map(|link| link.cable.diameter)
                .fold(Micrometres::ZERO, Micrometres::max);
            return NodeMembrane::Patch {
                area: std::f64::consts::PI * diameter * RANVIER_LENGTH,
                membrane: Preparation::of(world).ranvier_membrane(),
            };
        }
        return NodeMembrane::Point;
    };
    if world.satisfies::<&CompartmentSoma>(entity) {
        return NodeMembrane::Patch {
            area: std::f64::consts::PI * neuron.soma_diameter * neuron.soma_diameter,
            membrane: super::mammal::soma_membrane(
                neuron.resting_potential,
                Preparation::of(world).celsius(),
            ),
        };
    }
    if touching().any(|link| dendritic(world, link.from) || dendritic(world, link.to)) {
        return NodeMembrane::Patch {
            area: std::f64::consts::PI * neuron.soma_diameter * neuron.soma_diameter,
            membrane: soma_membrane(neuron.resting_potential),
        };
    }
    let conductance = world
        .get::<&LeakCurrent>(entity)
        .map_or(Microsiemens::ZERO, |leak| 1.0 / leak.resistance);
    NodeMembrane::Lumped {
        capacitance: neuron.capacitance,
        conductance,
        reversal: neuron.resting_potential,
    }
}

struct Fingerprint {
    total: u64,
    entry: u64,
    kind: u64,
}

impl Fingerprint {
    fn add(&mut self, value: u64) {
        self.entry = (self.entry ^ value)
            .wrapping_mul(0x100_0000_01b3)
            .rotate_left(29);
    }

    fn float(&mut self, value: impl Quantity) {
        self.add(value.value().to_bits());
    }

    fn entity(&mut self, entity: Entity) {
        self.add(entity.to_bits().get());
    }

    fn components<T: hecs::Component>(
        &mut self,
        world: &World,
        mut each: impl FnMut(&mut Self, &T),
    ) {
        self.kind += 1;
        for (entity, component) in world.query::<(Entity, &T)>().iter() {
            self.entry = 0xcbf2_9ce4_8422_2325 ^ self.kind;
            self.entity(entity);
            each(self, component);
            self.total = self.total.wrapping_add(self.entry);
        }
    }

    fn of(world: &World) -> u64 {
        let mut hash = Fingerprint {
            total: 0,
            entry: 0,
            kind: 0,
        };
        hash.components(world, |hash, connection: &Connection| {
            hash.entity(connection.from);
            hash.entity(connection.to);
            hash.add(connection.directional as u64);
            hash.float(connection.strength);
        });
        hash.components(world, |hash, cable: &Cable| {
            hash.float(cable.length);
            hash.float(cable.diameter);
        });
        hash.components(world, |hash, membrane: &Membrane| {
            hash.float(membrane.capacitance);
            hash.float(membrane.axial_resistivity);
            hash.float(membrane.leak);
            hash.float(membrane.leak_reversal);
            for density in &membrane.channels {
                hash.add(density.channel.index() as u64);
                hash.float(density.conductance);
                hash.float(density.reversal);
            }
        });
        hash.components(world, |_, _: &Myelin| {});
        hash.components(world, |hash, preparation: &Preparation| {
            hash.add(*preparation as u64)
        });
        hash.components(world, |hash, neuron: &LeakyNeuron| {
            hash.float(neuron.capacitance);
            for value in [
                neuron.resting_potential,
                neuron.threshold,
                neuron.initial_potential,
                neuron.minimum_voltage,
                neuron.maximum_voltage,
            ] {
                hash.float(value);
            }
            hash.float(neuron.refractory_period);
            hash.float(neuron.soma_diameter);
            hash.add(neuron.voltage_clamped as u64);
        });
        hash.components(world, |hash, soma: &CompartmentSoma| {
            hash.float(soma.threshold)
        });
        hash.components(world, |hash, leak: &LeakCurrent| {
            hash.float(leak.resistance)
        });
        hash.components(world, |hash, adaptation: &AdaptationCurrent| {
            hash.float(adaptation.adaptation);
            hash.float(adaptation.time_constant);
        });
        hash.components(world, |hash, burst: &BurstCurrent| {
            hash.float(burst.peak);
            hash.float(burst.drain);
        });
        hash.components(world, |hash, plateau: &CalciumPlateau| {
            hash.float(plateau.peak);
            hash.float(plateau.decay);
            hash.float(plateau.recovery);
            hash.float(plateau.potassium);
            hash.float(plateau.potassium_decay);
            hash.float(plateau.potassium_reversal);
        });
        hash.components(world, |hash, calcium: &LowThresholdCalcium| {
            hash.float(calcium.conductance);
            hash.float(calcium.reversal);
            hash.float(calcium.threshold);
            hash.float(calcium.inactivation);
            hash.float(calcium.recovery);
        });
        hash.components(world, |hash, neuron_type: &NeuronType| {
            hash.add(*neuron_type as u64)
        });
        hash.components(world, |_, _: &Dendrite| {});
        hash.components(world, |_, _: &Compartment| {});
        hash.components(world, |hash, clamp: &CurrentClamp| {
            hash.float(clamp.current_output)
        });
        hash.components(world, |hash, alternating: &AlternatingCurrent| {
            hash.float(alternating.amplitude);
            hash.float(alternating.frequency);
        });
        hash.components(world, |hash, synapse: &CurrentSynapse| {
            hash.float(synapse.tau);
            hash.float(synapse.maximum_current);
            hash.float(synapse.delay);
            hash.add(synapse.alpha_function as u64);
        });
        hash.components(world, |hash, plasticity: &Plasticity| {
            hash.float(plasticity.potentiation);
            hash.float(plasticity.depression);
            hash.float(plasticity.potentiation_window);
            hash.float(plasticity.depression_window);
            hash.float(plasticity.ceiling);
        });
        hash.components(world, |_, _: &ImmediateFireSynapse| {});
        hash.components(world, |hash, synapse: &ConductanceSynapse| {
            hash.float(synapse.conductance);
            hash.float(synapse.delay);
        });
        hash.components(world, |hash, generator: &RegularSpikeGenerator| {
            hash.float(generator.frequency)
        });
        hash.components(world, |hash, generator: &PoissonGenerator| {
            hash.float(generator.rate)
        });
        hash.components(world, |_, _: &TouchSensor| {});
        hash.components(world, |_, _: &ReceptiveFieldCell| {});
        hash.components(world, |_, _: &VoltageSeries| {});
        hash.total
    }
}

impl Engine {
    pub fn starting_at(time: Milliseconds) -> Engine {
        let mut network = Network::new(DT, DEFAULT_TEMPERATURE);
        network.set_time(time);
        Engine {
            network,
            built_from: None,
            preparation: Preparation::default(),
            places: Vec::new(),
            nodes: Vec::new(),
            cables: Vec::new(),
            sources: Vec::new(),
            source_index: HashMap::new(),
            generators: Vec::new(),
            conductances: Vec::new(),
            lingering: Vec::new(),
            currents: Vec::new(),
            adaptations: Vec::new(),
            bursts: Vec::new(),
            plateaus: Vec::new(),
            calcium: Vec::new(),
            clamps: HashMap::new(),
            cable_conductances: HashMap::new(),
            probes: Vec::new(),
            touched: Vec::new(),
            spikes: Vec::new(),
        }
    }

    pub fn build(world: &World) -> Engine {
        let mut engine = Engine::default();
        engine.rebuild(world);
        engine.built_from = Some(Fingerprint::of(world));
        engine
    }

    pub fn time(&self) -> Milliseconds {
        self.network.time()
    }

    pub fn points(&self) -> usize {
        self.network.points()
    }

    pub fn spikes(&self) -> &[Spike] {
        &self.spikes
    }

    pub fn fired(&self, entity: Entity) -> bool {
        self.spikes.iter().any(|spike| spike.entity == entity)
    }

    pub fn sync(&mut self, world: &mut World) -> bool {
        self.network.set_celsius(bounded_celsius(world));
        let fingerprint = Fingerprint::of(world);
        match self.built_from {
            Some(built_from) if built_from == fingerprint => return false,
            Some(_) => self.store(world),
            None => {}
        }
        self.rebuild(world);
        self.built_from = Some(fingerprint);
        true
    }

    fn place(&self, entity: Entity) -> Option<Place> {
        match self.places.get(entity.id() as usize) {
            Some(&Some(place)) if place.entity == entity => Some(place),
            _ => None,
        }
    }

    pub fn voltage(&self, entity: Entity) -> Option<Millivolts> {
        self.place(entity)
            .map(|place| self.network.voltage(place.site()))
    }

    pub fn cable_voltages(&self, cable: Entity) -> Option<Vec<Millivolts>> {
        let built = self.cables.iter().find(|built| built.entity == cable)?;
        let tree = self.network.tree(built.tree);
        Some(
            tree.cable_points(built.cable)
                .iter()
                .map(|&point| tree.voltage(point))
                .collect(),
        )
    }

    pub fn inject(&mut self, entity: Entity, current: Nanoamperes) {
        if let Some(place) = self.place(entity) {
            let base = self.clamps.get(&place.site()).copied();
            let tree = self.network.tree_mut(place.tree);
            tree.inject(place.point, base.unwrap_or(Nanoamperes::ZERO) + current);
        }
    }

    pub fn fire(&mut self, world: &World, entity: Entity) {
        if let Some(generator) = self.generators.iter().position(|&e| e == entity) {
            if world.satisfies::<&TouchSensor>(entity) {
                self.network.generators[generator].fire();
            }
            return;
        }
        let Some(place) = self.place(entity) else {
            return;
        };
        let tree = self.network.tree_mut(place.tree);
        match place.soma {
            Some(Firing::Rule(soma)) => tree.fire(soma),
            Some(Firing::Crossing(_)) | None => {
                tree.kick(place.point, neuronify_engine::KICK_DURATION)
            }
        }
    }

    pub fn touch(&mut self, world: &World, sites: Vec<(Entity, Nanoamperes)>) {
        for site in std::mem::take(&mut self.touched) {
            let base = self.clamps.get(&site).copied();
            self.network
                .tree_mut(site.tree)
                .inject(site.point, base.unwrap_or(Nanoamperes::ZERO));
        }
        let mut pulses = Vec::new();
        let mut interval = None;
        for (entity, current) in sites {
            let Some(place) = self.place(entity) else {
                continue;
            };
            if let Some(Firing::Rule(_)) = place.soma {
                self.inject(entity, current);
                self.touched.push(place.site());
                continue;
            }
            let Some(rhythm) = pulse_interval(current) else {
                continue;
            };
            let rhythm = match dendritic(world, entity) || place.soma.is_some() {
                true => rhythm.max(Preparation::of(world).shortest_dendrite_pulse_interval()),
                false => (rhythm / AXON_PULSE_FACTOR).max(SHORTEST_PULSE_INTERVAL),
            };
            interval = Some(interval.map_or(rhythm, |interval: Milliseconds| interval.min(rhythm)));
            pulses.push((place.site(), PULSE_CURRENT * pulse_size(world, entity)));
        }
        match interval {
            Some(interval) => self.network.set_pulses(&pulses, interval, PULSE_DURATION),
            None => self.network.stop_pulses(),
        }
    }

    pub fn set_rate(&mut self, generator: Entity, rate: Hertz) {
        if let Some(index) = self.generators.iter().position(|&e| e == generator) {
            self.network.generators[index].rhythm = Rhythm::Poisson {
                rate: rate.to_kilohertz(),
            };
        }
    }

    pub fn run(&mut self, steps: u32) {
        self.spikes.clear();
        self.run_more(steps);
    }

    pub fn run_more(&mut self, steps: u32) {
        for _ in 0..steps {
            self.network.step();
        }
        let sources = &self.sources;
        self.spikes.extend(self.network.events().map(|event| Spike {
            entity: sources[event.source],
            time: event.time,
        }));
    }

    pub fn run_cut(&mut self, steps: u32, cuts: &[u32], mut at_cut: impl FnMut(&mut Engine, u32)) {
        self.spikes.clear();
        let mut done = 0;
        for &cut in cuts.iter().take_while(|&&cut| cut < steps) {
            self.run_more(cut - done);
            done = cut;
            at_cut(self, cut);
        }
        self.run_more(steps - done);
    }

    fn rebuild(&mut self, world: &World) {
        self.network.clear();
        self.preparation = Preparation::of(world);
        self.network.set_celsius(bounded_celsius(world));
        self.network.set_random_state(Randomness::of(world).state);
        self.places.clear();
        self.nodes.clear();
        self.cables.clear();
        self.sources.clear();
        self.source_index.clear();
        self.generators.clear();
        self.conductances.clear();
        self.lingering.clear();
        self.currents.clear();
        self.adaptations.clear();
        self.bursts.clear();
        self.plateaus.clear();
        self.calcium.clear();
        self.clamps.clear();
        self.cable_conductances.clear();
        self.probes.clear();
        self.touched.clear();

        let mut links: Vec<CableLink> = world
            .query::<(Entity, (&Connection, &Cable, &Membrane, Option<&Myelin>))>()
            .iter()
            .filter(|(_, (connection, ..))| {
                !connection.directional
                    && node(world, connection.from)
                    && node(world, connection.to)
            })
            .map(
                |(entity, (connection, cable, membrane, myelin))| CableLink {
                    entity,
                    from: connection.from,
                    to: connection.to,
                    cable: bounded_cable(cable),
                    membrane: bounded_membrane(membrane),
                    myelinated: myelin.is_some(),
                },
            )
            .collect();
        links.sort_by_key(|link| link.entity.id());

        let mut entities: Vec<Entity> = world
            .query::<Entity>()
            .with::<hecs::Or<&LeakyNeuron, &Compartment>>()
            .iter()
            .collect();
        entities.sort_by_key(|entity| entity.id());
        let index: HashMap<Entity, usize> = entities
            .iter()
            .enumerate()
            .map(|(index, &entity)| (entity, index))
            .collect();
        let mut parents: Vec<usize> = (0..entities.len()).collect();
        for link in &links {
            let (a, b) = (
                root(&mut parents, index[&link.from]),
                root(&mut parents, index[&link.to]),
            );
            parents[a.max(b)] = a.min(b);
        }
        let mut groups: Vec<(Vec<Entity>, Vec<&CableLink>)> = Vec::new();
        let mut group_of = vec![usize::MAX; entities.len()];
        for (member, &entity) in entities.iter().enumerate() {
            let top = root(&mut parents, member);
            if group_of[top] == usize::MAX {
                group_of[top] = groups.len();
                groups.push((Vec::new(), Vec::new()));
            }
            groups[group_of[top]].0.push(entity);
        }
        for link in &links {
            let top = root(&mut parents, index[&link.from]);
            groups[group_of[top]].1.push(link);
        }

        let mut terminals: Vec<Entity> = world
            .query::<&Connection>()
            .with::<&ConductanceSynapse>()
            .iter()
            .map(|connection| connection.from)
            .filter(|&from| compartment(world, from))
            .collect();
        terminals.sort_by_key(|entity| entity.id());
        terminals.dedup();

        for (mut order, tree_links) in groups {
            if let Some(first_soma) = order.iter().position(|&e| soma(world, e)) {
                let soma = order.remove(first_soma);
                order.insert(0, soma);
            }
            self.add_tree(world, &order, tree_links, &terminals);
        }
        self.add_mechanisms(world);
    }

    fn add_tree(
        &mut self,
        world: &World,
        order: &[Entity],
        mut tree_links: Vec<&CableLink>,
        terminals: &[Entity],
    ) {
        let local: HashMap<Entity, usize> = order
            .iter()
            .enumerate()
            .map(|(index, &entity)| (entity, index))
            .collect();
        let mut tree = loop {
            let mut morphology = Morphology::default();
            for &entity in order {
                morphology.node(node_membrane(world, entity, &tree_links));
            }
            if morphology.cables.is_empty() && morphology.nodes == [NodeMembrane::Point] {
                return;
            }
            for link in &tree_links {
                morphology.cable(
                    local[&link.from],
                    local[&link.to],
                    link.cable.length,
                    link.cable.diameter,
                    link.membrane.clone(),
                );
            }
            match Tree::build(
                &morphology,
                D_LAMBDA,
                self.preparation.resting_potential(),
                self.network.celsius(),
            ) {
                Ok(tree) => break tree,
                Err(BuildError::Loop { cable }) => {
                    tree_links.remove(cable);
                }
                Err(error) => {
                    log::error!("Left out a cell that could not be built: {error:?}");
                    return;
                }
            }
        };
        let index = self.network.trees().len();
        let mut places = Vec::with_capacity(order.len());
        for (node, &entity) in order.iter().enumerate() {
            let point = tree.node_point(node);
            let soma = world.get::<&LeakyNeuron>(entity).ok().map(|neuron| {
                let source = self.source(entity);
                if let Ok(soma) = world.get::<&CompartmentSoma>(entity) {
                    return Firing::Crossing(tree.detect(node, soma.threshold, source));
                }
                let spiking = Spiking {
                    threshold: neuron.threshold,
                    reset: neuron.initial_potential,
                    refractory: neuron.refractory_period,
                    bounds: neuron
                        .voltage_clamped
                        .then_some((neuron.minimum_voltage, neuron.maximum_voltage)),
                };
                Firing::Rule(tree.add_soma(node, spiking, source))
            });
            if soma.is_none()
                && terminals
                    .binary_search_by_key(&entity.id(), |e| e.id())
                    .is_ok()
            {
                let source = self.source(entity);
                tree.detect(node, TERMINAL_THRESHOLD, source);
            }
            places.push(Place {
                entity,
                tree: index,
                point,
                soma,
            });
        }
        let mut hillocks = Vec::new();
        for link in &tree_links {
            for (soma_end, other) in [(link.from, link.to), (link.to, link.from)] {
                let (Some(fired), false) = (
                    places[local[&soma_end]].soma.and_then(Firing::rule),
                    dendritic(world, other),
                ) else {
                    continue;
                };
                if soma(world, other) {
                    continue;
                }
                let source = self.network.source();
                self.sources.push(other);
                tree.detect(local[&other], TERMINAL_THRESHOLD, source);
                hillocks.push((source, fired));
            }
        }
        let index = self.network.add_tree(tree);
        for (source, fired) in hillocks {
            self.network.connect(
                source,
                Target::Fire {
                    tree: index,
                    soma: fired,
                },
                Milliseconds::ZERO,
            );
        }
        let first_cable = self.cables.len();
        for place in places {
            self.nodes.push(place);
            let slot = place.entity.id() as usize;
            if self.places.len() <= slot {
                self.places.resize(slot + 1, None);
            }
            self.places[slot] = Some(place);
        }
        for (cable, link) in tree_links.iter().enumerate() {
            self.cables.push(BuiltCable {
                entity: link.entity,
                tree: index,
                cable,
            });
            for end in [link.from, link.to] {
                *self.cable_conductances.entry(end).or_default() +=
                    cable_conductance(link.cable.diameter);
            }
        }
        self.restore(world, index, first_cable);
    }

    fn source(&mut self, entity: Entity) -> usize {
        let source = self.network.source();
        self.sources.push(entity);
        self.source_index.insert(entity, source);
        source
    }

    fn source_of(&self, entity: Entity) -> Option<usize> {
        self.source_index.get(&entity).copied()
    }

    fn restore(&mut self, world: &World, index: usize, first_cable: usize) {
        let celsius = self.network.celsius();
        let tree = self.network.tree_mut(index);
        for &place in self.nodes.iter().rev() {
            if place.tree != index {
                break;
            }
            let entity = place.entity;
            let rest = world
                .get::<&LeakyNeuron>(entity)
                .map_or(self.preparation.resting_potential(), |neuron| {
                    neuron.resting_potential
                });
            match world.get::<&NodeState>(entity) {
                Ok(state) => {
                    tree.set_state(place.point, state.voltage, &state.gates, celsius);
                    if let Some(firing) = place.soma {
                        firing.set_since(tree, state.since_spike);
                    }
                }
                Err(_) => tree.set_state(place.point, rest, &[], celsius),
            }
        }
        for built in &self.cables[first_cable..] {
            let points = tree.cable_points(built.cable).to_vec();
            let [first, ref inner @ .., last] = points[..] else {
                continue;
            };
            let state = world.get::<&CableState>(built.entity);
            match state {
                Ok(state) if state.voltage.len() == inner.len() => {
                    let stride = state.gates.len() / inner.len().max(1);
                    for (k, &point) in inner.iter().enumerate() {
                        let gates = &state.gates[k * stride..(k + 1) * stride];
                        tree.set_state(point, state.voltage[k], gates, celsius);
                    }
                }
                state => {
                    let mut stored = vec![tree.voltage(first)];
                    if let Ok(state) = state {
                        stored.extend(&state.voltage);
                    }
                    stored.push(tree.voltage(last));
                    for (k, &point) in inner.iter().enumerate() {
                        let x =
                            (k + 1) as f64 / (inner.len() + 1) as f64 * (stored.len() - 1) as f64;
                        let below = (x as usize).min(stored.len() - 2);
                        let f = x - below as f64;
                        let voltage = stored[below] + f * (stored[below + 1] - stored[below]);
                        tree.set_state(point, voltage, &[], celsius);
                    }
                }
            }
        }
    }

    fn add_mechanisms(&mut self, world: &World) {
        let generators: Vec<(Entity, Rhythm, Milliseconds)> = world
            .query::<(
                Entity,
                (
                    &GeneratorDynamics,
                    Option<&RegularSpikeGenerator>,
                    Option<&PoissonGenerator>,
                ),
            )>()
            .iter()
            .map(|(entity, (dynamics, regular, poisson))| {
                let rhythm = match (regular, poisson) {
                    (Some(regular), _) if regular.frequency > Hertz::ZERO => Rhythm::Regular {
                        interval: regular.frequency.period(),
                    },
                    (_, Some(poisson)) => Rhythm::Poisson {
                        rate: poisson.rate.to_kilohertz(),
                    },
                    _ => Rhythm::Manual,
                };
                (entity, rhythm, dynamics.time_since_fire)
            })
            .collect();
        for (entity, rhythm, since) in generators {
            let source = self.source(entity);
            self.network.add_generator(source, rhythm, since);
            self.generators.push(entity);
        }

        let mut connections: Vec<(Entity, Connection)> = world
            .query::<(Entity, &Connection)>()
            .iter()
            .filter(|(_, connection)| connection.directional)
            .map(|(entity, connection)| (entity, connection.clone()))
            .collect();
        connections.sort_by_key(|(entity, _)| entity.id());
        for (entity, connection) in connections {
            let Some(target) = self.place(connection.to) else {
                continue;
            };
            let sign = neuron_type(world, connection.from).sign();
            if let Ok(clamp) = world.get::<&CurrentClamp>(connection.from) {
                match world.get::<&AlternatingCurrent>(connection.from) {
                    Ok(alternating) => {
                        self.network.add_alternating(Alternating {
                            site: target.site(),
                            amplitude: sign * alternating.amplitude,
                            frequency: alternating.frequency,
                        });
                    }
                    Err(_) => {
                        *self.clamps.entry(target.site()).or_default() +=
                            sign * clamp.current_output;
                    }
                }
            } else if let Ok(ending) = world.get::<&ConductanceSynapse>(entity) {
                let Some(source) = self.source_of(connection.from) else {
                    continue;
                };
                let kinetics = ending_kinetics(world, connection.from);
                let state = world
                    .get::<&SynapseState>(entity)
                    .map(|state| (*state).clone())
                    .unwrap_or_default();
                let scale = match target.soma {
                    Some(_) => SOMA_ENDING_SCALE,
                    None => {
                        self.cable_conductances
                            .get(&connection.to)
                            .copied()
                            .unwrap_or(0.0)
                            * self.preparation.cable_ending_scale()
                    }
                };
                let synapse = self.network.add_conductance(Conductance {
                    site: target.site(),
                    weight: ending.conductance * connection.strength * scale * kinetics.scale,
                    tau: kinetics.tau,
                    reversal: kinetics.reversal,
                    open: state.open,
                });
                self.network
                    .connect(source, Target::Conductance(synapse), ending.delay.max(DT));
                for time in state.pending {
                    self.network.schedule(time, Target::Conductance(synapse));
                }
                self.conductances.push(BuiltEnding {
                    entity,
                    target: connection.to,
                    source: neuron_type(world, connection.from),
                });
            } else if let Ok(synapse) = world.get::<&CurrentSynapse>(entity) {
                let Some(source) = self.source_of(connection.from) else {
                    continue;
                };
                let learning = world
                    .get::<&Plasticity>(entity)
                    .ok()
                    .map(|plasticity| plasticity.learning());
                let index = self.network.add_current(Current {
                    site: target.site(),
                    maximum: sign * synapse.maximum_current,
                    tau: positive_or(synapse.tau, CurrentSynapse::default().tau),
                    alpha: synapse.alpha_function,
                    exponential: synapse.exponential,
                    linear: synapse.linear,
                    learning,
                });
                self.network
                    .connect(source, Target::Current(index), synapse.delay);
                if let (Some(_), Some(target)) = (learning, self.source_of(connection.to)) {
                    self.network
                        .connect(target, Target::Learn(index), Milliseconds::ZERO);
                }
                for &time in &synapse.triggers {
                    self.network.schedule(time, Target::Current(index));
                }
                self.currents.push(entity);
            } else if world.satisfies::<&ImmediateFireSynapse>(entity) {
                let (Some(source), Some(soma)) = (
                    self.source_of(connection.from),
                    target.soma.and_then(Firing::rule),
                ) else {
                    continue;
                };
                self.network.connect(
                    source,
                    Target::Fire {
                        tree: target.tree,
                        soma,
                    },
                    Milliseconds::ZERO,
                );
            }
        }
        let mut lingering: Vec<(Entity, LingeringConductance)> = world
            .query::<(Entity, &LingeringConductance)>()
            .iter()
            .map(|(entity, lingering)| (entity, *lingering))
            .collect();
        lingering.sort_by_key(|(entity, _)| entity.id());
        for (entity, lingering) in lingering {
            let Some(target) = self.place(entity) else {
                continue;
            };
            for source in [NeuronType::Excitatory, NeuronType::Inhibitory] {
                let open = lingering.of(source);
                if open > Microsiemens::ZERO {
                    self.add_lingering(target.site(), entity, source, open);
                }
            }
        }
        let clamps: Vec<(Site, Nanoamperes)> = self
            .clamps
            .iter()
            .map(|(&site, &current)| (site, current))
            .collect();
        for (site, current) in clamps {
            self.network.tree_mut(site.tree).inject(site.point, current);
        }
        let wired: Vec<(Entity, Entity)> = world
            .query::<(Entity, &Connection)>()
            .with::<&VoltageSeries>()
            .iter()
            .map(|(entity, connection)| (entity, connection.from))
            .collect();
        for (wire, from) in wired {
            if let Some(place) = self.place(from) {
                let probe = self.network.add_probe(place.site(), PROBE_EVERY);
                self.probes.push(WireProbe {
                    wire,
                    target: from,
                    probe,
                });
            }
        }

        let somas: Vec<Place> = self
            .nodes
            .iter()
            .filter(|place| place.soma.is_some())
            .copied()
            .collect();
        for place in somas {
            let entity = place.entity;
            let Some(source) = self.source_of(entity) else {
                continue;
            };
            let pending = world
                .get::<&PendingEvents>(entity)
                .map_or_else(|_| PendingEvents::default(), |events| (*events).clone());
            if let Ok(adaptation) = world.get::<&AdaptationCurrent>(entity) {
                let rest = world
                    .get::<&LeakyNeuron>(entity)
                    .map_or(self.preparation.resting_potential(), |neuron| {
                        neuron.resting_potential
                    });
                let index = self.network.add_adaptation(Adaptation {
                    site: place.site(),
                    increment: adaptation.adaptation,
                    tau: non_negative_or(
                        adaptation.time_constant,
                        AdaptationCurrent::default().time_constant,
                    ),
                    reversal: rest,
                    conductance: adaptation.conductance,
                });
                self.network
                    .connect(source, Target::Adaptation(index), Milliseconds::ZERO);
                for &time in &pending.adaptation {
                    self.network.schedule(time, Target::Adaptation(index));
                }
                self.adaptations.push(entity);
            }
            if let Ok(burst) = world.get::<&BurstCurrent>(entity) {
                let index = self.network.add_burst(Burst {
                    site: place.site(),
                    peak: burst.peak,
                    drain: burst.drain,
                    boost: burst.boost,
                });
                self.network
                    .connect(source, Target::Burst(index), Milliseconds::ZERO);
                for &time in &pending.burst {
                    self.network.schedule(time, Target::Burst(index));
                }
                self.bursts.push(entity);
            }
            if let Ok(plateau) = world.get::<&CalciumPlateau>(entity) {
                let index = self.network.add_plateau(Plateau {
                    site: place.site(),
                    peak: plateau.peak,
                    decay: plateau.decay,
                    recovery: plateau.recovery,
                    current: plateau.current,
                    available: plateau.available,
                    potassium: plateau.potassium,
                    potassium_decay: plateau.potassium_decay,
                    potassium_reversal: plateau.potassium_reversal,
                    potassium_open: plateau.potassium_open,
                });
                self.network
                    .connect(source, Target::Plateau(index), Milliseconds::ZERO);
                for &time in &pending.burst {
                    self.network.schedule(time, Target::Plateau(index));
                }
                self.plateaus.push(entity);
            }
            if let Ok(calcium) = world.get::<&LowThresholdCalcium>(entity) {
                self.network.add_calcium(Calcium {
                    site: place.site(),
                    conductance: calcium.conductance,
                    reversal: calcium.reversal,
                    threshold: calcium.threshold,
                    inactivation: calcium.inactivation,
                    recovery: calcium.recovery,
                    available: calcium.available,
                });
                self.calcium.push(entity);
            }
            if let Some(soma) = place.soma.and_then(Firing::rule) {
                let tree = place.tree;
                for &time in &pending.fire {
                    self.network.schedule(time, Target::Fire { tree, soma });
                }
            }
        }
    }

    pub fn reflect(&self, world: &mut World) {
        for (entity, state) in world.query_mut::<(Entity, &mut NodeState)>() {
            if let Some(place) = self.place(entity) {
                let tree = self.network.tree(place.tree);
                state.voltage = tree.voltage(place.point);
                state.gates.clear();
                state.gates.extend(tree.gates(place.point));
                if let Some(firing) = place.soma {
                    state.since_spike = firing.since(tree);
                }
            }
        }
        let mut missing = Vec::new();
        for built in &self.cables {
            let tree = self.network.tree(built.tree);
            let points = tree.cable_points(built.cable);
            let inner = &points[1..points.len() - 1];
            if inner.is_empty() {
                continue;
            }
            let voltages = inner.iter().map(|&point| tree.voltage(point));
            match world.get::<&mut CableState>(built.entity) {
                Ok(mut state) => {
                    state.voltage.clear();
                    state.voltage.extend(voltages);
                }
                Err(_) => missing.push((
                    built.entity,
                    CableState {
                        voltage: voltages.collect(),
                        gates: inner.iter().flat_map(|&point| tree.gates(point)).collect(),
                    },
                )),
            }
        }
        for (entity, state) in missing {
            let _ = world.insert_one(entity, state);
        }
        for (generator, &entity) in self.generators.iter().enumerate() {
            if let Ok(mut dynamics) = world.get::<&mut GeneratorDynamics>(entity) {
                dynamics.time_since_fire = self.network.generators[generator].since;
            }
        }
        self.store_adaptations(world);
        self.store_lingering(world);
        if self.conductances.is_empty() && self.currents.is_empty() {
            return;
        }
        let mut pending: HashMap<Target, Vec<Milliseconds>> = HashMap::new();
        for (target, time) in self.network.pending_all() {
            if let Target::Conductance(_) | Target::Current(_) = target {
                pending.entry(target).or_default().push(time);
            }
        }
        let pending_for = |target| pending.get(&target).into_iter().flatten().copied();
        for (index, ending) in self.conductances.iter().enumerate() {
            if let Ok(mut state) = world.get::<&mut SynapseState>(ending.entity) {
                state.open = self.network.conductances[index].open;
                state.pending.clear();
                state
                    .pending
                    .extend(pending_for(Target::Conductance(index)));
            }
        }
        for (index, &entity) in self.currents.iter().enumerate() {
            let state = &self.network.currents[index];
            if let Ok(mut synapse) = world.get::<&mut CurrentSynapse>(entity) {
                synapse.exponential = state.exponential;
                synapse.linear = state.linear;
                synapse.triggers.clear();
                synapse.triggers.extend(pending_for(Target::Current(index)));
            }
            if let (Some(learning), Ok(mut plasticity)) =
                (&state.learning, world.get::<&mut Plasticity>(entity))
            {
                plasticity.learned(learning);
            }
        }
    }

    pub fn samples(&mut self) -> Vec<ProbeSamples> {
        self.probes
            .iter()
            .map(|probe| ProbeSamples {
                wire: probe.wire,
                target: probe.target,
                samples: self.network.samples(probe.probe).collect(),
            })
            .collect()
    }

    pub fn store(&mut self, world: &mut World) {
        let preparation = Preparation::of(world);
        if self.built_from.is_some() && preparation != self.preparation {
            rest(world, preparation);
        } else {
            self.store_cells(world);
        }
        self.hand_over(world);
        self.store_lingering(world);
        for (index, ending) in self.conductances.iter().enumerate() {
            let state = SynapseState {
                open: self.network.conductances[index].open,
                pending: self.network.pending(Target::Conductance(index)),
            };
            let _ = world.insert_one(ending.entity, state);
        }
        for (index, &entity) in self.currents.iter().enumerate() {
            let state = &self.network.currents[index];
            if let Ok(mut synapse) = world.get::<&mut CurrentSynapse>(entity) {
                synapse.exponential = state.exponential;
                synapse.linear = state.linear;
                synapse.triggers = self.network.pending(Target::Current(index));
            }
            if let (Some(learning), Ok(mut plasticity)) =
                (&state.learning, world.get::<&mut Plasticity>(entity))
            {
                plasticity.learned(learning);
            }
        }
        self.store_adaptations(world);
        for (generator, &entity) in self.generators.iter().enumerate() {
            if let Ok(mut dynamics) = world.get::<&mut GeneratorDynamics>(entity) {
                dynamics.time_since_fire = self.network.generators[generator].since;
            }
        }
        self.store_pending_events(world);
        Randomness {
            state: self.network.random_state(),
        }
        .set_in(world);
    }

    fn hand_over(&mut self, world: &World) {
        for index in 0..self.conductances.len() {
            let BuiltEnding {
                entity,
                target,
                source,
            } = self.conductances[index];
            let attached = world.satisfies::<&ConductanceSynapse>(entity)
                && world
                    .get::<&Connection>(entity)
                    .is_ok_and(|connection| connection.to == target);
            if attached {
                continue;
            }
            let open = std::mem::take(&mut self.network.conductances[index].open);
            let Some(place) = self.place(target) else {
                continue;
            };
            if open < FAINTEST_LINGERING || !world.contains(target) {
                continue;
            }
            let existing = self
                .lingering
                .iter()
                .find(|built| built.entity == target && built.source == source)
                .map(|built| built.index);
            match existing {
                Some(index) => self.network.conductances[index].open += open,
                None => self.add_lingering(place.site(), target, source, open),
            }
        }
    }

    fn add_lingering(
        &mut self,
        site: Site,
        entity: Entity,
        source: NeuronType,
        open: Microsiemens,
    ) {
        let kinetics = kinetics(source);
        let index = self.network.add_conductance(Conductance {
            site,
            weight: Microsiemens::ZERO,
            tau: kinetics.tau,
            reversal: kinetics.reversal,
            open,
        });
        self.lingering.push(BuiltLingering {
            entity,
            source,
            index,
        });
    }

    fn store_lingering(&self, world: &mut World) {
        let mut totals: HashMap<Entity, LingeringConductance> = HashMap::new();
        for built in &self.lingering {
            *totals.entry(built.entity).or_default().of_mut(built.source) +=
                self.network.conductances[built.index].open;
        }
        for (entity, lingering) in totals {
            let faded = lingering.excitatory < FAINTEST_LINGERING
                && lingering.inhibitory < FAINTEST_LINGERING;
            match faded {
                true => {
                    let _ = world.remove_one::<LingeringConductance>(entity);
                }
                false => {
                    let _ = world.insert_one(entity, lingering);
                }
            }
        }
    }

    fn store_adaptations(&self, world: &mut World) {
        for (index, &entity) in self.adaptations.iter().enumerate() {
            if let Ok(mut adaptation) = world.get::<&mut AdaptationCurrent>(entity) {
                adaptation.conductance = self.network.adaptations[index].conductance;
            }
        }
        for (index, &entity) in self.bursts.iter().enumerate() {
            if let Ok(mut burst) = world.get::<&mut BurstCurrent>(entity) {
                burst.boost = self.network.bursts[index].boost;
            }
        }
        for (index, &entity) in self.plateaus.iter().enumerate() {
            if let Ok(mut plateau) = world.get::<&mut CalciumPlateau>(entity) {
                let running = &self.network.plateaus[index];
                plateau.current = running.current;
                plateau.available = running.available;
                plateau.potassium_open = running.potassium_open;
            }
        }
        for (index, &entity) in self.calcium.iter().enumerate() {
            if let Ok(mut calcium) = world.get::<&mut LowThresholdCalcium>(entity) {
                calcium.available = self.network.calcium[index].available;
            }
        }
    }

    fn store_pending_events(&self, world: &mut World) {
        let somas: HashMap<Target, Entity> = self
            .nodes
            .iter()
            .filter_map(|place| {
                let fire = Target::Fire {
                    tree: place.tree,
                    soma: place.soma?.rule()?,
                };
                Some((fire, place.entity))
            })
            .collect();
        let mut pending: HashMap<Entity, PendingEvents> = HashMap::new();
        for (target, time) in self.network.pending_all() {
            match target {
                Target::Adaptation(index) => {
                    if let Some(&entity) = self.adaptations.get(index) {
                        pending.entry(entity).or_default().adaptation.push(time);
                    }
                }
                Target::Burst(index) => {
                    if let Some(&entity) = self.bursts.get(index) {
                        pending.entry(entity).or_default().burst.push(time);
                    }
                }
                Target::Plateau(index) => {
                    if let Some(&entity) = self.plateaus.get(index) {
                        pending.entry(entity).or_default().burst.push(time);
                    }
                }
                Target::Fire { .. } => {
                    if let Some(&entity) = somas.get(&target) {
                        pending.entry(entity).or_default().fire.push(time);
                    }
                }
                Target::Conductance(_) | Target::Current(_) | Target::Learn(_) => {}
            }
        }
        for place in &self.nodes {
            if place.soma.is_none() {
                continue;
            }
            match pending.remove(&place.entity) {
                Some(events) => {
                    let _ = world.insert_one(place.entity, events);
                }
                None => {
                    let _ = world.remove_one::<PendingEvents>(place.entity);
                }
            }
        }
    }

    fn store_cells(&self, world: &mut World) {
        let mut missing_nodes = Vec::new();
        for place in &self.nodes {
            let tree = self.network.tree(place.tree);
            let state = NodeState {
                voltage: tree.voltage(place.point),
                gates: tree.gates(place.point).collect(),
                since_spike: place
                    .soma
                    .map_or(Milliseconds::INFINITY, |firing| firing.since(tree)),
            };
            match world.get::<&mut NodeState>(place.entity) {
                Ok(mut stored) => *stored = state,
                Err(_) => missing_nodes.push((place.entity, state)),
            }
        }
        let mut missing_cables = Vec::new();
        for built in &self.cables {
            let tree = self.network.tree(built.tree);
            let points = tree.cable_points(built.cable);
            let inner = &points[1..points.len() - 1];
            let mut state = CableState::default();
            for &point in inner {
                state.voltage.push(tree.voltage(point));
                state.gates.extend(tree.gates(point));
            }
            match world.get::<&mut CableState>(built.entity) {
                Ok(mut stored) => *stored = state,
                Err(_) => missing_cables.push((built.entity, state)),
            }
        }
        for (entity, state) in missing_nodes {
            let _ = world.insert_one(entity, state);
        }
        for (entity, state) in missing_cables {
            let _ = world.insert_one(entity, state);
        }
    }
}

pub fn pulse_interval(current: Nanoamperes) -> Option<Milliseconds> {
    let neuron = LeakyNeuron::default();
    let resistance = LeakCurrent::default().resistance;
    let settled = neuron.resting_potential + current * resistance;
    if settled <= neuron.threshold {
        return None;
    }
    let time_constant = resistance * neuron.capacitance;
    let rise = ((settled - neuron.initial_potential) / (settled - neuron.threshold)).ln();
    Some(neuron.refractory_period + time_constant * rise)
}

pub fn run_headless(world: &mut World, duration: Milliseconds) -> Vec<Spike> {
    let mut engine = Engine::default();
    let mut time = Milliseconds::ZERO;
    let mut spikes = Vec::new();
    let mut remaining = (duration / DT).round() as u32;
    while remaining > 0 {
        let chunk = remaining.min(400);
        super::step_simulation(world, &mut engine, &mut time, chunk, None);
        spikes.extend_from_slice(engine.spikes());
        remaining -= chunk;
    }
    spikes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elements::{spawn_cable, spawn_compartment, spawn_ending, spawn_internode, Element};
    use crate::examples::EXAMPLE_CATEGORIES;
    use crate::simulation::step_simulation;
    use crate::stimuli::Stimulus;
    use glam::Vec3;

    const WEAK: f64 = 0.25;
    const EXCITATORY: NeuronType = NeuronType::Excitatory;
    const INHIBITORY: NeuronType = NeuronType::Inhibitory;
    const DENDRITE_LENGTH: usize = 8;

    fn chain(world: &mut World, neuron_type: NeuronType, at: Vec3, length: usize) -> Vec<Entity> {
        let nodes: Vec<Entity> = (0..length)
            .map(|step| {
                let position = at + Vec3::Z * SEGMENT_LENGTH * step as f32;
                spawn_compartment(world, position, neuron_type)
            })
            .collect();
        for pair in nodes.windows(2) {
            spawn_cable(world, pair[0], pair[1]);
        }
        nodes
    }

    fn dendrite(world: &mut World) -> Vec<Entity> {
        let nodes: Vec<Entity> = (0..DENDRITE_LENGTH)
            .map(|step| {
                let position = Vec3::Z * SEGMENT_LENGTH * step as f32;
                let node = spawn_compartment(world, position, EXCITATORY);
                world.insert_one(node, Dendrite).unwrap();
                node
            })
            .collect();
        for pair in nodes.windows(2) {
            spawn_cable(world, pair[0], pair[1]);
        }
        nodes
    }

    fn axon_onto(
        world: &mut World,
        neuron_type: NeuronType,
        target: Entity,
        strength: f64,
    ) -> Entity {
        let axon = chain(world, neuron_type, Vec3::new(20.0, 0.0, 0.0), 3);
        let ending = spawn_ending(world, axon[2], target);
        world.get::<&mut Connection>(ending).unwrap().strength = strength;
        axon[0]
    }

    struct Run {
        world: World,
        engine: Engine,
        time: Milliseconds,
    }

    impl Run {
        fn new(world: World) -> Run {
            Run {
                world,
                engine: Engine::default(),
                time: Milliseconds::ZERO,
            }
        }

        fn now(&self) -> Milliseconds {
            self.time
        }

        fn step(&mut self) -> Vec<Spike> {
            step_simulation(&mut self.world, &mut self.engine, &mut self.time, 1, None);
            self.engine.spikes().to_vec()
        }

        fn fire(&mut self, entity: Entity) {
            self.engine.sync(&mut self.world);
            self.engine.fire(&self.world, entity);
        }

        fn voltage(&self, entity: Entity) -> Millivolts {
            self.world.get::<&NodeState>(entity).unwrap().voltage
        }
    }

    fn voltage_ranges(
        world: World,
        fired: &[(Entity, Milliseconds)],
        watched: &[Entity],
        duration: Milliseconds,
    ) -> Vec<(Millivolts, Millivolts)> {
        let mut run = Run::new(world);
        let mut ranges = vec![(Millivolts::INFINITY, Millivolts::NEG_INFINITY); watched.len()];
        while run.now() < duration {
            for &(entity, at) in fired {
                if (run.now()..run.now() + DT).contains(&at) {
                    run.fire(entity);
                }
            }
            run.step();
            for (range, &node) in ranges.iter_mut().zip(watched) {
                let voltage = run.voltage(node);
                *range = (range.0.min(voltage), range.1.max(voltage));
            }
        }
        ranges
    }

    fn dendrite_receiving(
        endings: &[(NeuronType, usize, f64, f64)],
    ) -> Vec<(Millivolts, Millivolts)> {
        let mut world = World::new();
        let dendrite = dendrite(&mut world);
        let fired: Vec<(Entity, Milliseconds)> = endings
            .iter()
            .map(|&(axon_type, site, strength, at)| {
                (
                    axon_onto(&mut world, axon_type, dendrite[site], strength),
                    Milliseconds(at),
                )
            })
            .collect();
        voltage_ranges(world, &fired, &dendrite, Milliseconds(80.0))
    }

    fn spiked_along(ranges: &[(Millivolts, Millivolts)]) -> bool {
        ranges.iter().all(|range| range.1 > TERMINAL_THRESHOLD)
    }

    fn stayed_below_threshold(ranges: &[(Millivolts, Millivolts)]) -> bool {
        ranges.iter().all(|range| range.1 < TERMINAL_THRESHOLD)
    }

    fn resting_dendrite() -> Millivolts {
        dendrite_receiving(&[])[0].1
    }

    struct Inhibited {
        run: Run,
        dendrite: Vec<Entity>,
        ending: Entity,
        open: Microsiemens,
    }

    const SITE: usize = 4;

    fn inhibited_dendrite() -> Inhibited {
        let mut world = World::new();
        let dendrite = dendrite(&mut world);
        let axon = axon_onto(&mut world, INHIBITORY, dendrite[SITE], 1.0);
        let (ending, _) = world
            .query::<(Entity, &Connection)>()
            .with::<&ConductanceSynapse>()
            .iter()
            .next()
            .unwrap();
        let mut run = Run::new(world);
        run.fire(axon);
        let open = |run: &Run| run.world.get::<&SynapseState>(ending).unwrap().open;
        while open(&run) == Microsiemens::ZERO && run.now() < Milliseconds(20.0) {
            run.step();
        }
        let open = open(&run);
        assert!(open > Microsiemens::ZERO);
        Inhibited {
            run,
            dendrite,
            ending,
            open,
        }
    }

    fn lingering(world: &World, node: Entity) -> Option<LingeringConductance> {
        world
            .get::<&LingeringConductance>(node)
            .ok()
            .map(|lingering| *lingering)
    }

    #[test]
    fn a_removed_axon_ending_leaves_its_open_conductance_on_the_dendrite_once() {
        let Inhibited {
            mut run,
            dendrite,
            ending,
            open,
        } = inhibited_dendrite();
        run.world.despawn(ending).unwrap();
        run.engine.store(&mut run.world);
        run.engine.store(&mut run.world);
        assert_eq!(
            lingering(&run.world, dendrite[SITE]),
            Some(LingeringConductance {
                excitatory: Microsiemens::ZERO,
                inhibitory: open,
            })
        );
        run.step();
        let closing = lingering(&run.world, dendrite[SITE]).unwrap().inhibitory;
        let decay = (-DT / INHIBITORY_TAU).exp();
        assert!(
            (closing - open * decay).abs() < open * 1e-9,
            "{closing:?} {open:?}"
        );
    }

    #[test]
    fn an_axon_ending_moved_along_a_dendrite_leaves_its_open_conductance_behind() {
        let Inhibited {
            mut run,
            dendrite,
            ending,
            open,
        } = inhibited_dendrite();
        run.world.get::<&mut Connection>(ending).unwrap().to = dendrite[SITE + 2];
        run.step();
        let left = lingering(&run.world, dendrite[SITE]).unwrap().inhibitory;
        assert!(left > 0.99 * open && left < open);
        assert_eq!(lingering(&run.world, dendrite[SITE + 2]), None);
        let moved = run.world.get::<&SynapseState>(ending).unwrap().open;
        assert_eq!(moved, Microsiemens::ZERO);
    }

    #[test]
    fn a_lingering_conductance_is_gone_once_it_has_closed() {
        let Inhibited {
            mut run,
            dendrite,
            ending,
            ..
        } = inhibited_dendrite();
        run.world.despawn(ending).unwrap();
        run.step();
        assert!(lingering(&run.world, dendrite[SITE]).is_some());
        let end = run.now() + Milliseconds(200.0);
        while run.now() < end {
            run.step();
        }
        assert_eq!(lingering(&run.world, dendrite[SITE]), None);
    }

    #[test]
    fn one_axon_ending_starts_a_dendritic_spike() {
        let ranges = dendrite_receiving(&[(EXCITATORY, 0, 1.0, 1.0)]);
        assert!(spiked_along(&ranges), "{ranges:?}");
    }

    #[test]
    fn a_weak_axon_ending_only_stirs_the_dendrite_where_it_ends() {
        let rest = resting_dendrite();
        let ranges = dendrite_receiving(&[(EXCITATORY, 0, WEAK, 1.0)]);
        assert!(
            ranges[0].1 > rest + Millivolts(5.0),
            "the ending reached {}",
            ranges[0].1
        );
        assert!(stayed_below_threshold(&ranges), "{ranges:?}");
    }

    #[test]
    fn two_weak_axon_endings_arriving_together_start_a_dendritic_spike() {
        let ranges = dendrite_receiving(&[(EXCITATORY, 0, WEAK, 1.0), (EXCITATORY, 0, WEAK, 1.0)]);
        assert!(spiked_along(&ranges), "{ranges:?}");
    }

    #[test]
    fn two_weak_axon_endings_a_few_compartments_apart_add_up() {
        let ranges = dendrite_receiving(&[(EXCITATORY, 1, WEAK, 1.0), (EXCITATORY, 3, WEAK, 1.0)]);
        assert!(spiked_along(&ranges), "{ranges:?}");
    }

    #[test]
    fn weak_axon_endings_far_apart_do_not_add_up() {
        let endings = [
            (EXCITATORY, 1, WEAK, 1.0),
            (EXCITATORY, DENDRITE_LENGTH - 2, WEAK, 1.0),
        ];
        assert!(stayed_below_threshold(&dendrite_receiving(&endings)));
    }

    #[test]
    fn weak_axon_endings_two_milliseconds_apart_add_up() {
        let endings = [(EXCITATORY, 0, WEAK, 1.0), (EXCITATORY, 0, WEAK, 3.0)];
        assert!(spiked_along(&dendrite_receiving(&endings)));
    }

    #[test]
    fn weak_axon_endings_ten_milliseconds_apart_do_not_add_up() {
        let endings = [(EXCITATORY, 0, WEAK, 1.0), (EXCITATORY, 0, WEAK, 11.0)];
        assert!(stayed_below_threshold(&dendrite_receiving(&endings)));
    }

    #[test]
    fn an_inhibitory_axon_ending_barely_moves_a_resting_dendrite() {
        let mut world = World::new();
        let dendrite = dendrite(&mut world);
        let start = axon_onto(&mut world, INHIBITORY, dendrite[0], 1.0);
        let mut run = Run::new(world);
        while run.now() < Milliseconds(50.0) {
            run.step();
        }
        let rest = run.voltage(dendrite[0]);
        run.fire(start);
        while run.now() < Milliseconds(80.0) {
            run.step();
            let moved = run.voltage(dendrite[0]) - rest;
            assert!(moved.abs() < Millivolts(3.0), "moved {moved} from {rest}");
        }
    }

    #[test]
    fn an_inhibitory_axon_ending_blocks_spikes_passing_it_for_several_milliseconds() {
        let passing = |after: f64| {
            let endings = [
                (INHIBITORY, DENDRITE_LENGTH / 2, 1.0, 1.0),
                (EXCITATORY, 0, 1.0, 1.0 + after),
            ];
            dendrite_receiving(&endings)[DENDRITE_LENGTH - 1].1 > TERMINAL_THRESHOLD
        };
        assert!(!passing(5.0));
        assert!(passing(40.0));
    }

    #[test]
    fn an_inhibitory_axon_ending_vetoes_an_excitatory_one_arriving_with_it() {
        let endings = [(EXCITATORY, 0, 1.0, 1.0), (INHIBITORY, 0, 1.0, 1.0)];
        assert!(stayed_below_threshold(&dendrite_receiving(&endings)));
    }

    #[test]
    fn spikes_do_not_travel_back_into_an_axon_ending() {
        let mut world = World::new();
        let dendrite = dendrite(&mut world);
        let start = axon_onto(&mut world, EXCITATORY, dendrite[0], 1.0);
        let fired = [(dendrite[DENDRITE_LENGTH - 1], Milliseconds(1.0))];
        let ranges = voltage_ranges(world, &fired, &[start], Milliseconds(40.0));
        assert!(
            ranges[0].1 < TERMINAL_THRESHOLD,
            "the axon reached {}",
            ranges[0].1
        );
    }

    fn crossing_time(mut run: Run, nodes: &[Entity]) -> Milliseconds {
        let start = run.now();
        run.fire(nodes[0]);
        let far = nodes[nodes.len() - 1];
        while run.voltage(far) < TERMINAL_THRESHOLD {
            run.step();
            assert!(run.now() < start + Milliseconds(100.0));
        }
        run.now() - start
    }

    #[test]
    fn spikes_cross_a_dendrite_more_slowly_than_an_axon() {
        let mut world = World::new();
        let axon = chain(&mut world, EXCITATORY, Vec3::ZERO, DENDRITE_LENGTH);
        let through_axon = crossing_time(Run::new(world), &axon);
        let mut world = World::new();
        let dendrite = dendrite(&mut world);
        let through_dendrite = crossing_time(Run::new(world), &dendrite);
        assert!(
            through_dendrite > 1.4 * through_axon,
            "{through_dendrite} against {through_axon}"
        );
    }

    #[test]
    fn warming_a_running_axon_speeds_its_spikes_without_a_rebuild() {
        let crossing = |celsius: Celsius| {
            let mut world = World::new();
            let axon = chain(&mut world, EXCITATORY, Vec3::ZERO, DENDRITE_LENGTH);
            let mut run = Run::new(world);
            run.step();
            Temperature { celsius }.set_in(&mut run.world);
            assert!(!run.engine.sync(&mut run.world));
            crossing_time(run, &axon)
        };
        let (cold, warm) = (crossing(DEFAULT_TEMPERATURE), crossing(Celsius(26.3)));
        assert!(warm < 0.85 * cold, "{warm} against {cold}");
    }

    #[test]
    fn a_cable_without_thickness_or_with_an_absurd_length_still_runs() {
        let mut world = World::new();
        let axon = chain(&mut world, EXCITATORY, Vec3::ZERO, 4);
        let cables: Vec<Entity> = world.query::<Entity>().with::<&Cable>().iter().collect();
        for (index, &cable) in cables.iter().enumerate() {
            let mut cable = world.get::<&mut Cable>(cable).unwrap();
            match index {
                0 => cable.diameter = Micrometres(0.0),
                1 => cable.length = Micrometres(1e15),
                _ => cable.diameter = Micrometres(f64::NAN),
            }
        }
        let mut run = Run::new(world);
        for _ in 0..10 {
            run.step();
        }
        assert!(axon.iter().all(|&node| run.voltage(node).is_finite()));
    }

    #[test]
    fn a_neuron_whose_lowest_voltage_is_above_its_highest_still_runs() {
        let mut world = World::new();
        let neuron = soma(&mut world, Vec3::ZERO);
        {
            let mut leaky = world.get::<&mut LeakyNeuron>(neuron).unwrap();
            leaky.voltage_clamped = true;
            leaky.minimum_voltage = Millivolts(10.0);
            leaky.maximum_voltage = Millivolts(-10.0);
        }
        let mut run = Run::new(world);
        run.step();
        assert!((Millivolts(-10.0)..=Millivolts(10.0)).contains(&run.voltage(neuron)));
    }

    #[test]
    fn a_synapse_time_constant_below_zero_falls_back_to_the_default() {
        let mut world = World::new();
        let from = soma(&mut world, Vec3::ZERO);
        let to = soma(&mut world, Vec3::Z * 10.0);
        let synapse = crate::elements::spawn_synapse(&mut world, from, to);
        world.get::<&mut CurrentSynapse>(synapse).unwrap().tau = Milliseconds(-1.0);
        let mut run = Run::new(world);
        run.fire(from);
        for _ in 0..400 {
            run.step();
        }
        assert!(run.voltage(to).is_finite());
    }

    #[test]
    fn a_temperature_that_is_not_a_number_runs_at_the_preparations_own() {
        let mut world = World::new();
        soma(&mut world, Vec3::ZERO);
        Temperature {
            celsius: Celsius(f64::NAN),
        }
        .set_in(&mut world);
        let mut run = Run::new(world);
        run.step();
        assert_eq!(run.engine.network.celsius(), Preparation::Squid.celsius());
    }

    #[test]
    fn a_recovery_time_of_zero_lets_an_adaptive_neuron_recover_at_once() {
        let spikes = |adaptation: Option<Milliseconds>| {
            let mut world = World::new();
            let neuron = Element::AdaptiveNeuron.spawn(&mut world, Vec3::ZERO);
            match adaptation {
                Some(time_constant) => {
                    world
                        .get::<&mut AdaptationCurrent>(neuron)
                        .unwrap()
                        .time_constant = time_constant;
                }
                None => {
                    world.remove_one::<AdaptationCurrent>(neuron).unwrap();
                }
            }
            let source = Stimulus::CurrentSource.spawn(&mut world, Vec3::Z * -5.0);
            crate::elements::spawn_connection(&mut world, source, neuron);
            run_headless(&mut world, Milliseconds(500.0))
                .iter()
                .filter(|spike| spike.entity == neuron)
                .count()
        };
        let recovering = spikes(Some(Milliseconds::ZERO));
        assert!(recovering > spikes(Some(AdaptationCurrent::default().time_constant)));
        assert!(recovering.abs_diff(spikes(None)) <= 1);
        assert_eq!(spikes(Some(Milliseconds(-0.0))), recovering);
    }

    #[test]
    fn a_smaller_soma_fires_more_on_the_same_current_when_the_neuron_has_dendrites() {
        let spikes = |diameter: Micrometres| {
            let mut world = World::new();
            let neuron = soma(&mut world, Vec3::ZERO);
            crate::dendrites::spawn_dendrites(&mut world, neuron);
            world.get::<&mut LeakyNeuron>(neuron).unwrap().soma_diameter = diameter;
            let source = Stimulus::CurrentSource.spawn(&mut world, Vec3::Z * -5.0);
            crate::elements::spawn_connection(&mut world, source, neuron);
            run_headless(&mut world, Milliseconds(200.0))
                .iter()
                .filter(|spike| spike.entity == neuron)
                .count()
        };
        let (small, usual, large) = (
            spikes(Micrometres(10.0)),
            spikes(Micrometres(20.0)),
            spikes(Micrometres(40.0)),
        );
        assert!(small > usual && usual > large, "{small} {usual} {large}");
    }

    fn drive(world: &mut World, neuron: Entity) {
        let at = world.get::<&Position>(neuron).unwrap().position;
        let source = Stimulus::CurrentSource.spawn(world, at + Vec3::Z * -5.0);
        crate::elements::spawn_connection(world, source, neuron);
    }

    fn compartmental(world: &mut World, at: Vec3) -> Entity {
        let neuron = soma(world, at);
        crate::dendrites::spawn_dendrites(world, neuron);
        neuron
    }

    fn spikes_of(run: &mut Run, neuron: Entity, duration: Milliseconds) -> usize {
        let end = run.now() + duration;
        let mut spikes = 0;
        while run.now() < end {
            spikes += run
                .step()
                .iter()
                .filter(|spike| spike.entity == neuron)
                .count();
        }
        spikes
    }

    #[test]
    fn a_compartment_soma_spikes_through_its_channels_and_flashes_with_each_spike() {
        let mut world = World::new();
        let neuron = compartmental(&mut world, Vec3::ZERO);
        drive(&mut world, neuron);
        let mut run = Run::new(world);
        let (mut spikes, mut flashes, mut peak) = (0, 0, Millivolts(f64::MIN));
        while run.now() < Milliseconds(200.0) {
            spikes += run
                .step()
                .iter()
                .filter(|spike| spike.entity == neuron)
                .count();
            let state = run.world.get::<&NodeState>(neuron).unwrap().clone();
            flashes += usize::from(state.since_spike < DT);
            peak = peak.max(state.voltage);
        }
        assert!(spikes >= 3, "{spikes} spikes");
        assert_eq!(flashes, spikes);
        assert!(
            peak > Millivolts(0.0) && peak != neuronify_engine::SPIKE_PEAK,
            "peak {peak:?}"
        );
    }

    #[test]
    fn a_compartment_soma_counts_spikes_at_its_spike_threshold() {
        let spikes = |threshold: Millivolts| {
            let mut world = World::new();
            let neuron = compartmental(&mut world, Vec3::ZERO);
            world.get::<&mut CompartmentSoma>(neuron).unwrap().threshold = threshold;
            drive(&mut world, neuron);
            spikes_of(&mut Run::new(world), neuron, Milliseconds(200.0))
        };
        assert!(spikes(Millivolts(-20.0)) >= 3);
        assert_eq!(spikes(Millivolts(80.0)), 0);
    }

    #[test]
    fn point_and_compartmental_neurons_fire_each_other() {
        for (from_compartments, to_compartments) in [(true, false), (false, true)] {
            let mut world = World::new();
            let make = |world: &mut World, compartments: bool, at: Vec3| match compartments {
                true => compartmental(world, at),
                false => soma(world, at),
            };
            let from = make(&mut world, from_compartments, Vec3::ZERO);
            let to = make(&mut world, to_compartments, Vec3::X * 30.0);
            drive(&mut world, from);
            crate::elements::spawn_connection(&mut world, from, to);
            let fired = spikes_of(&mut Run::new(world), to, Milliseconds(300.0));
            assert!(
                fired > 0,
                "compartments in the sender {from_compartments}, receiver {to_compartments}"
            );
        }
    }

    #[test]
    fn tapping_a_compartment_soma_fires_it_once() {
        let mut world = World::new();
        let neuron = compartmental(&mut world, Vec3::ZERO);
        let mut run = Run::new(world);
        run.fire(neuron);
        assert_eq!(spikes_of(&mut run, neuron, Milliseconds(100.0)), 1);
    }

    fn soma(world: &mut World, at: Vec3) -> Entity {
        Element::ExcitatoryNeuron.spawn(world, at)
    }

    fn soma_fired_by_an_ending_of_strength(strength: f64) -> bool {
        let mut world = World::new();
        let neuron = soma(&mut world, Vec3::ZERO);
        let start = axon_onto(&mut world, EXCITATORY, neuron, strength);
        let mut run = Run::new(world);
        run.fire(start);
        (0..1000).any(|_| run.step().iter().any(|spike| spike.entity == neuron))
    }

    #[test]
    fn a_weak_axon_ending_on_a_soma_does_not_fire_it_alone() {
        assert!(soma_fired_by_an_ending_of_strength(1.0));
        assert!(!soma_fired_by_an_ending_of_strength(WEAK));
    }

    fn decay_once_open<Q: Quantity>(run: &mut Run, value: impl Fn(&World) -> Q) -> f64 {
        while value(&run.world).value() <= 0.0 {
            run.step();
        }
        run.step();
        let before = value(&run.world);
        run.step();
        value(&run.world).value() / before.value()
    }

    #[test]
    fn an_ending_decays_with_the_inhibitory_time_constant_once_its_neuron_turns_inhibitory() {
        let mut world = World::new();
        let neuron = soma(&mut world, Vec3::ZERO);
        let start = axon_onto(&mut world, EXCITATORY, neuron, WEAK);
        let mut run = Run::new(world);
        run.step();
        let axon: Vec<Entity> = run
            .world
            .query::<Entity>()
            .with::<&Compartment>()
            .iter()
            .collect();
        for compartment in axon {
            *run.world.get::<&mut NeuronType>(compartment).unwrap() = NeuronType::Inhibitory;
        }
        run.fire(start);

        let open = |world: &World| {
            world
                .query::<&SynapseState>()
                .iter()
                .map(|state| state.open)
                .sum::<Microsiemens>()
        };
        let decay = decay_once_open(&mut run, open);

        assert!(
            (decay - (-DT / INHIBITORY_TAU).exp()).abs() < 1e-9,
            "{decay}"
        );
    }

    #[test]
    fn a_synapse_decays_with_its_new_time_constant_after_an_edit() {
        let mut world = World::new();
        let from = soma(&mut world, Vec3::ZERO);
        let to = soma(&mut world, Vec3::Z * 10.0);
        let synapse = crate::elements::spawn_synapse(&mut world, from, to);
        let mut run = Run::new(world);
        run.step();
        run.world.get::<&mut CurrentSynapse>(synapse).unwrap().tau = Milliseconds(8.0);
        run.fire(from);

        let exponential =
            |world: &World| world.get::<&CurrentSynapse>(synapse).unwrap().exponential;
        let decay = decay_once_open(&mut run, exponential);

        assert!(
            (decay - (-DT / Milliseconds(8.0)).exp()).abs() < 1e-9,
            "{decay}"
        );
    }

    fn myelinated(world: &mut World, xs: &[f32]) -> Vec<Entity> {
        let nodes: Vec<Entity> = xs
            .iter()
            .map(|&x| spawn_compartment(world, Vec3::new(x, 0.0, 0.0), EXCITATORY))
            .collect();
        for pair in nodes.windows(2) {
            spawn_internode(world, pair[0], pair[1]);
        }
        nodes
    }

    fn first_spikes(world: World, first: Entity, nodes: &[Entity]) -> Vec<Vec<Milliseconds>> {
        let mut run = Run::new(world);
        run.fire(first);
        let mut spikes = vec![Vec::new(); nodes.len()];
        let mut above = vec![false; nodes.len()];
        while run.now() < Milliseconds(20.0) {
            run.step();
            for (index, &node) in nodes.iter().enumerate() {
                let now_above = run.voltage(node) > TERMINAL_THRESHOLD;
                if now_above && !above[index] {
                    spikes[index].push(run.now());
                }
                above[index] = now_above;
            }
        }
        spikes
    }

    #[test]
    fn spikes_jump_along_internodes_far_faster_than_along_a_plain_axon() {
        let mut world = World::new();
        let nodes = myelinated(&mut world, &[0.0, 5.6, 11.2, 16.8, 22.4, 28.0, 33.6]);
        let spikes = first_spikes(world, nodes[0], &nodes);
        let arrivals: Vec<Milliseconds> = spikes.iter().map(|spikes| spikes[0]).collect();
        assert!(
            arrivals.windows(2).all(|pair| pair[1] >= pair[0]),
            "{arrivals:?}"
        );
        let distance = 5.0 * INTERNODE_LENGTH as f64 * MICROMETRES_PER_UNIT;
        let speed = distance.0 / (arrivals[6] - arrivals[1]).0 * 1e-3;
        assert!((3.0..10.0).contains(&speed), "{speed} m/s");
    }

    #[test]
    fn spikes_fire_every_node_once_however_many_internodes_branch_from_one() {
        for branches in 2..6 {
            let mut world = World::new();
            let hub = spawn_compartment(&mut world, Vec3::ZERO, EXCITATORY);
            let mut nodes = vec![hub];
            for branch in 0..branches {
                let mut previous = hub;
                for step in 1..4 {
                    let angle = branch as f32 * std::f32::consts::TAU / branches as f32;
                    let at =
                        Vec3::new(angle.cos(), 0.0, angle.sin()) * INTERNODE_LENGTH * step as f32;
                    let next = spawn_compartment(&mut world, at, EXCITATORY);
                    spawn_internode(&mut world, previous, next);
                    nodes.push(next);
                    previous = next;
                }
            }
            let spikes = first_spikes(world, hub, &nodes);
            assert!(spikes.iter().all(|spikes| spikes.len() == 1), "{spikes:?}");
        }
    }

    fn neuron_with_axon(world: &mut World, compartments: usize) -> (Entity, Vec<Entity>, Entity) {
        let neuron = soma(world, Vec3::ZERO);
        let axon = chain(world, EXCITATORY, Vec3::Z * SEGMENT_LENGTH, compartments);
        spawn_cable(world, neuron, axon[0]);
        let target = soma(world, Vec3::Z * SEGMENT_LENGTH * (compartments + 1) as f32);
        spawn_ending(world, axon[compartments - 1], target);
        (neuron, axon, target)
    }

    #[test]
    fn every_bundled_example_builds_and_rests() {
        for example in EXAMPLE_CATEGORIES.iter().flat_map(|c| c.examples) {
            let mut world = example.spawn().unwrap();
            let (mut engine, mut time) = (Engine::default(), Milliseconds::ZERO);
            step_simulation(&mut world, &mut engine, &mut time, 40, None);
            for (_, state) in world
                .query::<(Entity, &NodeState)>()
                .with::<&Compartment>()
                .iter()
            {
                assert!(
                    (Millivolts(-90.0)..Millivolts(-40.0)).contains(&state.voltage),
                    "{}: {}",
                    example.file(),
                    state.voltage
                );
            }
        }
    }

    #[test]
    fn a_soma_spike_reaches_its_target_through_the_axon_and_ending() {
        let mut world = World::new();
        let (neuron, axon, target) = neuron_with_axon(&mut world, 12);
        let mut run = Run::new(world);
        run.fire(neuron);
        let mut spikes = Vec::new();
        while run.now() < Milliseconds(20.0) {
            spikes.extend(run.step());
        }
        let time_of = |entity| {
            spikes
                .iter()
                .find(|spike| spike.entity == entity)
                .map(|spike| spike.time)
        };
        let (sent, arrived, fired) = (
            time_of(neuron).unwrap(),
            time_of(*axon.last().unwrap()).unwrap(),
            time_of(target).unwrap(),
        );
        let travel = arrived - sent;
        assert!(
            (Milliseconds(3.0)..Milliseconds(6.0)).contains(&travel),
            "{travel} down the axon"
        );
        assert!(fired > arrived + ENDING_DELAY, "{arrived} {fired}");
    }

    fn busy_circuit() -> (World, Vec<Entity>) {
        let mut world = World::new();
        let (neuron, axon, target) = neuron_with_axon(&mut world, 12);
        let poisson = Stimulus::PoissonGenerator.spawn(&mut world, Vec3::X * -5.0);
        world.get::<&mut PoissonGenerator>(poisson).unwrap().rate = Hertz(200.0);
        let learning = crate::elements::spawn_synapse(&mut world, poisson, neuron);
        world.insert_one(learning, Plasticity::default()).unwrap();
        let adaptive = Element::AdaptiveNeuron.spawn(&mut world, Vec3::X * 5.0);
        crate::elements::spawn_synapse(&mut world, target, adaptive);
        let mut watched = vec![neuron, target, adaptive];
        watched.extend(axon);
        (world, watched)
    }

    #[test]
    fn saving_and_loading_mid_spike_continues_exactly_as_an_unbroken_run() {
        let (world, watched) = busy_circuit();
        let mut unbroken = Run::new(world);
        unbroken.fire(watched[0]);
        while unbroken.now() < Milliseconds(3.0) {
            unbroken.step();
        }
        assert!(watched[3..]
            .iter()
            .any(|&node| unbroken.voltage(node) > Millivolts::ZERO));
        unbroken.engine.store(&mut unbroken.world);
        let bytes = crate::serialization::save(
            &unbroken.world,
            unbroken.time,
            1.0,
            &crate::serialization::Meta::default(),
        )
        .unwrap();
        let saved = crate::serialization::load(&bytes).unwrap();
        let mut loaded = Run {
            world: saved.world,
            engine: Engine::starting_at(saved.time),
            time: saved.time,
        };
        let entities: Vec<Entity> = {
            let mut loaded_entities: Vec<Entity> =
                loaded.world.iter().map(|e| e.entity()).collect();
            loaded_entities.sort_by_key(|e| e.id());
            let mut original: Vec<Entity> = unbroken.world.iter().map(|e| e.entity()).collect();
            original.sort_by_key(|e| e.id());
            watched
                .iter()
                .map(|w| loaded_entities[original.iter().position(|o| o == w).unwrap()])
                .collect()
        };
        let (mut traces, mut spikes) = ((Vec::new(), Vec::new()), (Vec::new(), Vec::new()));
        for _ in 0..4000 {
            spikes
                .0
                .extend(unbroken.step().iter().map(|spike| spike.time));
            spikes
                .1
                .extend(loaded.step().iter().map(|spike| spike.time));
            traces
                .0
                .extend(watched.iter().map(|&node| unbroken.voltage(node)));
            traces
                .1
                .extend(entities.iter().map(|&node| loaded.voltage(node)));
        }
        assert!(spikes.0.len() > 10, "{} spikes", spikes.0.len());
        assert_eq!(spikes.0, spikes.1);
        assert_eq!(traces.0, traces.1);
    }

    fn continues_unbroken_when_saved_while_pending(
        world: World,
        fired: Option<Entity>,
        pending: impl Fn(Target) -> bool,
    ) {
        continues_unbroken_when_saved_once(world, fired, |run| {
            run.engine
                .network
                .pending_all()
                .into_iter()
                .any(|(target, _)| pending(target))
        });
    }

    fn continues_unbroken_when_saved_once(
        world: World,
        fired: Option<Entity>,
        ready: impl Fn(&Run) -> bool,
    ) {
        let mut unbroken = Run::new(world);
        if let Some(entity) = fired {
            unbroken.fire(entity);
        }
        while !ready(&unbroken) {
            unbroken.step();
            assert!(unbroken.now() < Milliseconds(500.0));
        }
        unbroken.engine.store(&mut unbroken.world);
        let bytes = crate::serialization::save(
            &unbroken.world,
            unbroken.time,
            1.0,
            &crate::serialization::Meta::default(),
        )
        .unwrap();
        let saved = crate::serialization::load(&bytes).unwrap();
        let mut loaded = Run {
            world: saved.world,
            engine: Engine::starting_at(saved.time),
            time: saved.time,
        };
        let (mut kept, mut continued) = (Vec::new(), Vec::new());
        for _ in 0..4000 {
            kept.extend(unbroken.step().iter().map(|spike| spike.time));
            continued.extend(loaded.step().iter().map(|spike| spike.time));
        }
        assert!(kept.len() > 1, "{} spikes", kept.len());
        assert_eq!(kept, continued);
    }

    fn driven(element: Element) -> World {
        let mut world = World::new();
        let neuron = element.spawn(&mut world, Vec3::ZERO);
        let source = Stimulus::CurrentSource.spawn(&mut world, Vec3::Z * -5.0);
        crate::elements::spawn_connection(&mut world, source, neuron);
        world
    }

    #[test]
    fn saving_right_after_a_spike_keeps_its_adaptation() {
        continues_unbroken_when_saved_while_pending(
            driven(Element::AdaptiveNeuron),
            None,
            |target| matches!(target, Target::Adaptation(_)),
        );
    }

    #[test]
    fn saving_right_after_a_spike_keeps_its_burst() {
        continues_unbroken_when_saved_while_pending(driven(Element::BurstNeuron), None, |target| {
            matches!(target, Target::Plateau(_))
        });
    }

    #[test]
    fn saving_right_after_a_spike_keeps_the_burst_of_an_older_bursting_neuron() {
        let mut world = driven(Element::ExcitatoryNeuron);
        let neuron = world
            .query::<(Entity, &LeakyNeuron)>()
            .iter()
            .next()
            .unwrap()
            .0;
        world.insert_one(neuron, BurstCurrent::default()).unwrap();
        continues_unbroken_when_saved_while_pending(world, None, |target| {
            matches!(target, Target::Burst(_))
        });
    }

    #[test]
    fn saving_during_the_burst_of_a_thalamic_neuron_keeps_its_calcium() {
        continues_unbroken_when_saved_once(driven(Element::ThalamicNeuron), None, |run| {
            run.engine
                .network
                .calcium
                .first()
                .is_some_and(|calcium| calcium.available < 0.5)
        });
    }

    #[test]
    fn saving_right_after_a_touch_keeps_the_spike_it_fires() {
        let mut world = driven(Element::ExcitatoryNeuron);
        let neuron = world
            .query::<(Entity, &LeakyNeuron)>()
            .iter()
            .next()
            .unwrap()
            .0;
        let sensor = Stimulus::TouchSensor.spawn(&mut world, Vec3::X * -5.0);
        crate::elements::spawn_connection(&mut world, sensor, neuron);
        continues_unbroken_when_saved_while_pending(world, Some(sensor), |target| {
            matches!(target, Target::Fire { .. })
        });
    }

    #[test]
    fn saving_right_after_an_axon_reaches_a_neuron_keeps_the_spike_it_fires() {
        let mut world = World::new();
        let (neuron, _, _) = neuron_with_axon(&mut world, 12);
        continues_unbroken_when_saved_while_pending(world, Some(neuron), |target| {
            matches!(target, Target::Fire { .. })
        });
    }

    #[test]
    fn an_edit_elsewhere_keeps_a_spike_in_flight() {
        let mut world = World::new();
        let (neuron, axon, _) = neuron_with_axon(&mut world, 12);
        let mut run = Run::new(world);
        run.fire(neuron);
        while run.now() < Milliseconds(2.0) {
            run.step();
        }
        Element::ExcitatoryNeuron.spawn(&mut run.world, Vec3::X * 30.0);
        let mut reached = false;
        while run.now() < Milliseconds(10.0) {
            run.step();
            reached |= run.voltage(*axon.last().unwrap()) > TERMINAL_THRESHOLD;
        }
        assert!(reached);
    }

    #[test]
    fn a_lookup_misses_an_entity_that_reused_an_erased_slot() {
        let mut world = World::new();
        let (_, axon, _) = neuron_with_axon(&mut world, 3);
        let engine = Engine::build(&world);
        let last = *axon.last().unwrap();
        world.despawn(last).unwrap();
        let reused = world.spawn((Compartment,));
        assert_eq!(reused.id(), last.id());
        assert!(engine.voltage(reused).is_none());
        assert!(engine.voltage(axon[0]).is_some());
    }
}
