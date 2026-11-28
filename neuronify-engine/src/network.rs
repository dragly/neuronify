use std::cmp::Ordering;
use std::collections::binary_heap::{BinaryHeap, PeekMut};
use std::f64::consts::TAU;

use crate::table::Tables;
use crate::tree::Tree;
use crate::units::{
    Celsius, Hertz, Kilohertz, Microsiemens, Milliseconds, Millivolts, Nanoamperes,
    NanoamperesPerMillisecond,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Site {
    pub tree: usize,
    pub point: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Conductance(usize),
    Current(usize),
    Adaptation(usize),
    Burst(usize),
    Plateau(usize),
    Fire { tree: usize, soma: usize },
    Learn(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub source: usize,
    pub time: Milliseconds,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConductanceSynapse {
    pub site: Site,
    pub weight: Microsiemens,
    pub tau: Milliseconds,
    pub reversal: Millivolts,
    pub open: Microsiemens,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CurrentSynapse {
    pub site: Site,
    pub maximum: Nanoamperes,
    pub tau: Milliseconds,
    pub alpha: bool,
    pub exponential: f64,
    pub linear: f64,
    pub learning: Option<Learning>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stdp {
    pub potentiation: f64,
    pub depression: f64,
    pub potentiation_window: Milliseconds,
    pub depression_window: Milliseconds,
    pub ceiling: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trace {
    pub value: f64,
    pub at: Milliseconds,
}

impl Default for Trace {
    fn default() -> Self {
        Trace {
            value: 0.0,
            at: Milliseconds::ZERO,
        }
    }
}

impl Trace {
    pub fn at(self, time: Milliseconds, window: Milliseconds) -> f64 {
        self.value * (-((time - self.at) / window).max(0.0)).exp()
    }

    fn bump(&mut self, time: Milliseconds, window: Milliseconds) {
        self.value = self.at(time, window) + 1.0;
        self.at = time;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Learning {
    pub rule: Stdp,
    pub weight: f64,
    pub arrivals: Trace,
    pub firings: Trace,
}

impl Learning {
    pub fn new(rule: Stdp, weight: f64) -> Learning {
        Learning {
            rule,
            weight: weight.clamp(0.0, rule.ceiling),
            arrivals: Trace::default(),
            firings: Trace::default(),
        }
    }

    fn arrive(&mut self, time: Milliseconds) {
        let rule = self.rule;
        let change = rule.depression * self.firings.at(time, rule.depression_window);
        self.weight = (self.weight - change).clamp(0.0, rule.ceiling);
        self.arrivals.bump(time, rule.potentiation_window);
    }

    fn fire(&mut self, time: Milliseconds) {
        let rule = self.rule;
        let change = rule.potentiation * self.arrivals.at(time, rule.potentiation_window);
        self.weight = (self.weight + change).clamp(0.0, rule.ceiling);
        self.firings.bump(time, rule.depression_window);
    }
}

impl CurrentSynapse {
    fn current(&self) -> Nanoamperes {
        let weight = self.learning.map_or(1.0, |learning| learning.weight);
        match self.alpha {
            true => self.maximum * weight * self.linear * self.exponential,
            false => self.maximum * weight * self.exponential,
        }
    }

    fn trigger(&mut self) {
        match self.alpha {
            true => {
                self.linear = 0.0;
                self.exponential = std::f64::consts::E;
            }
            false => self.exponential = 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Alternating {
    pub site: Site,
    pub amplitude: Nanoamperes,
    pub frequency: Hertz,
}

impl Alternating {
    pub fn at(&self, time: Milliseconds) -> Nanoamperes {
        self.amplitude * (TAU * self.frequency.cycles_in(time)).sin()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Adaptation {
    pub site: Site,
    pub increment: Microsiemens,
    pub tau: Milliseconds,
    pub reversal: Millivolts,
    pub conductance: Microsiemens,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Burst {
    pub site: Site,
    pub peak: Nanoamperes,
    pub drain: NanoamperesPerMillisecond,
    pub boost: Nanoamperes,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plateau {
    pub site: Site,
    pub peak: Nanoamperes,
    pub decay: Milliseconds,
    pub recovery: Milliseconds,
    pub current: Nanoamperes,
    pub available: f64,
    pub potassium: Microsiemens,
    pub potassium_decay: Milliseconds,
    pub potassium_reversal: Millivolts,
    pub potassium_open: Microsiemens,
}

impl Plateau {
    const SPENT: f64 = 0.05;

    fn trigger(&mut self) {
        if self.available > 0.0 && self.current < self.peak * Self::SPENT {
            self.current = self.peak * self.available;
            self.available = 0.0;
        }
        self.potassium_open += self.potassium;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LowThresholdCalcium {
    pub site: Site,
    pub conductance: Microsiemens,
    pub reversal: Millivolts,
    pub threshold: Millivolts,
    pub inactivation: Milliseconds,
    pub recovery: Milliseconds,
    pub available: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct PlateauDecay {
    current: f64,
    recovery: f64,
    potassium: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct CalciumDecay {
    inactivation: f64,
    recovery: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rhythm {
    Regular { interval: Milliseconds },
    Poisson { rate: Kilohertz },
    Manual,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Generator {
    pub source: usize,
    pub rhythm: Rhythm,
    pub since: Milliseconds,
    forced: bool,
}

impl Generator {
    pub fn fire(&mut self) {
        self.forced = true;
    }
}

struct Pending {
    time: Milliseconds,
    order: u64,
    target: Target,
}

impl PartialEq for Pending {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Pending {}

impl PartialOrd for Pending {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Pending {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .time
            .total_cmp(&self.time)
            .then(other.order.cmp(&self.order))
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Pulses {
    sites: Vec<(Site, Nanoamperes)>,
    interval: Milliseconds,
    duration: Milliseconds,
    since: Milliseconds,
}

struct Probe {
    site: Site,
    every: u64,
    samples: Vec<(Milliseconds, Millivolts)>,
}

pub struct Network {
    tables: Tables,
    trees: Vec<Tree>,
    steps: u64,
    sources: usize,
    outgoing: Vec<Vec<(Target, Milliseconds)>>,
    pub conductances: Vec<ConductanceSynapse>,
    pub currents: Vec<CurrentSynapse>,
    pub alternating: Vec<Alternating>,
    pub adaptations: Vec<Adaptation>,
    pub bursts: Vec<Burst>,
    pub plateaus: Vec<Plateau>,
    pub calcium: Vec<LowThresholdCalcium>,
    pub generators: Vec<Generator>,
    decays: Decays,
    queue: BinaryHeap<Pending>,
    order: u64,
    random: u64,
    events: Vec<Event>,
    probes: Vec<Probe>,
    pulses: Option<Pulses>,
}

#[derive(Default)]
struct Decays {
    conductances: Vec<f64>,
    currents: Vec<f64>,
    adaptations: Vec<f64>,
    plateaus: Vec<PlateauDecay>,
    calcium: Vec<CalciumDecay>,
}

impl Network {
    pub fn new(dt: Milliseconds, celsius: Celsius) -> Network {
        Network {
            tables: Tables::new(dt, celsius),
            trees: Vec::new(),
            steps: 0,
            sources: 0,
            outgoing: Vec::new(),
            conductances: Vec::new(),
            currents: Vec::new(),
            alternating: Vec::new(),
            adaptations: Vec::new(),
            bursts: Vec::new(),
            plateaus: Vec::new(),
            calcium: Vec::new(),
            generators: Vec::new(),
            decays: Decays::default(),
            queue: BinaryHeap::new(),
            order: 0,
            random: 0x9e37_79b9_7f4a_7c15,
            events: Vec::new(),
            probes: Vec::new(),
            pulses: None,
        }
    }

    pub fn clear(&mut self) {
        let Network {
            tables: _,
            trees,
            steps: _,
            sources,
            outgoing,
            conductances,
            currents,
            alternating,
            adaptations,
            bursts,
            plateaus,
            calcium,
            generators,
            decays,
            queue,
            order: _,
            random: _,
            events,
            probes,
            pulses,
        } = self;
        trees.clear();
        *sources = 0;
        outgoing.clear();
        conductances.clear();
        currents.clear();
        alternating.clear();
        adaptations.clear();
        bursts.clear();
        plateaus.clear();
        calcium.clear();
        generators.clear();
        *decays = Decays::default();
        queue.clear();
        events.clear();
        probes.clear();
        if let Some(pulses) = pulses {
            pulses.sites.clear();
        }
    }

    pub fn set_pulses(
        &mut self,
        sites: &[(Site, Nanoamperes)],
        interval: Milliseconds,
        duration: Milliseconds,
    ) {
        let since = self
            .pulses
            .as_ref()
            .map_or(Milliseconds::ZERO, |pulses| pulses.since);
        self.pulses = Some(Pulses {
            sites: sites.to_vec(),
            interval,
            duration,
            since,
        });
    }

    pub fn stop_pulses(&mut self) {
        self.pulses = None;
    }

    pub fn dt(&self) -> Milliseconds {
        self.tables.dt()
    }

    pub fn celsius(&self) -> Celsius {
        self.tables.celsius()
    }

    pub fn set_celsius(&mut self, celsius: Celsius) {
        if celsius != self.tables.celsius() {
            self.tables = Tables::new(self.tables.dt(), celsius);
        }
    }

    pub fn time(&self) -> Milliseconds {
        self.steps as f64 * self.tables.dt()
    }

    pub fn set_time(&mut self, time: Milliseconds) {
        self.steps = (time / self.tables.dt()).round().max(0.0) as u64;
    }

    pub fn random_state(&self) -> u64 {
        self.random
    }

    pub fn set_random_state(&mut self, state: u64) {
        self.random = state;
    }

    fn uniform(&mut self) -> f64 {
        self.random = self.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.random;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn source(&mut self) -> usize {
        self.sources += 1;
        self.outgoing.push(Vec::new());
        self.sources - 1
    }

    pub fn add_tree(&mut self, tree: Tree) -> usize {
        self.trees.push(tree);
        self.trees.len() - 1
    }

    pub fn tree(&self, index: usize) -> &Tree {
        &self.trees[index]
    }

    pub fn tree_mut(&mut self, index: usize) -> &mut Tree {
        &mut self.trees[index]
    }

    pub fn trees(&self) -> &[Tree] {
        &self.trees
    }

    pub fn points(&self) -> usize {
        self.trees.iter().map(Tree::points).sum()
    }

    pub fn voltage(&self, site: Site) -> Millivolts {
        self.trees[site.tree].voltage(site.point)
    }

    pub fn connect(&mut self, source: usize, target: Target, delay: Milliseconds) {
        self.outgoing[source].push((target, delay));
    }

    pub fn add_conductance(&mut self, synapse: ConductanceSynapse) -> usize {
        self.decays
            .conductances
            .push((-self.tables.dt() / synapse.tau).exp());
        self.conductances.push(synapse);
        self.conductances.len() - 1
    }

    pub fn add_current(&mut self, synapse: CurrentSynapse) -> usize {
        self.decays
            .currents
            .push((-self.tables.dt() / synapse.tau).exp());
        self.currents.push(synapse);
        self.currents.len() - 1
    }

    pub fn add_alternating(&mut self, source: Alternating) -> usize {
        self.alternating.push(source);
        self.alternating.len() - 1
    }

    pub fn add_adaptation(&mut self, adaptation: Adaptation) -> usize {
        self.decays
            .adaptations
            .push((-self.tables.dt() / adaptation.tau).exp());
        self.adaptations.push(adaptation);
        self.adaptations.len() - 1
    }

    pub fn add_burst(&mut self, burst: Burst) -> usize {
        self.bursts.push(burst);
        self.bursts.len() - 1
    }

    pub fn add_plateau(&mut self, plateau: Plateau) -> usize {
        let dt = self.tables.dt();
        self.decays.plateaus.push(PlateauDecay {
            current: (-dt / plateau.decay).exp(),
            recovery: (-dt / plateau.recovery).exp(),
            potassium: (-dt / plateau.potassium_decay).exp(),
        });
        self.plateaus.push(plateau);
        self.plateaus.len() - 1
    }

    pub fn add_calcium(&mut self, calcium: LowThresholdCalcium) -> usize {
        let dt = self.tables.dt();
        self.decays.calcium.push(CalciumDecay {
            inactivation: (-dt / calcium.inactivation).exp(),
            recovery: (-dt / calcium.recovery).exp(),
        });
        self.calcium.push(calcium);
        self.calcium.len() - 1
    }

    pub fn add_generator(&mut self, source: usize, rhythm: Rhythm, since: Milliseconds) -> usize {
        self.generators.push(Generator {
            source,
            rhythm,
            since,
            forced: false,
        });
        self.generators.len() - 1
    }

    pub fn add_probe(&mut self, site: Site, every: u64) -> usize {
        self.probes.push(Probe {
            site,
            every: every.max(1),
            samples: Vec::new(),
        });
        self.probes.len() - 1
    }

    pub fn samples(&mut self, probe: usize) -> std::vec::Drain<'_, (Milliseconds, Millivolts)> {
        self.probes[probe].samples.drain(..)
    }

    pub fn schedule(&mut self, time: Milliseconds, target: Target) {
        self.order += 1;
        self.queue.push(Pending {
            time,
            order: self.order,
            target,
        });
    }

    pub fn pending(&self, target: Target) -> Vec<Milliseconds> {
        let mut times: Vec<(Milliseconds, u64)> = self
            .queue
            .iter()
            .filter(|pending| pending.target == target)
            .map(|pending| (pending.time, pending.order))
            .collect();
        times.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        times.into_iter().map(|(time, _)| time).collect()
    }

    pub fn pending_all(&self) -> Vec<(Target, Milliseconds)> {
        let mut pending: Vec<(Target, Milliseconds, u64)> = self
            .queue
            .iter()
            .map(|pending| (pending.target, pending.time, pending.order))
            .collect();
        pending.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.cmp(&b.2)));
        pending
            .into_iter()
            .map(|(target, time, _)| (target, time))
            .collect()
    }

    pub fn events(&mut self) -> std::vec::Drain<'_, Event> {
        self.events.drain(..)
    }

    fn emit(&mut self, source: usize, time: Milliseconds) {
        self.events.push(Event { source, time });
        for index in 0..self.outgoing[source].len() {
            let (target, delay) = self.outgoing[source][index];
            self.schedule(time + delay, target);
        }
    }

    fn deliver(&mut self, target: Target, time: Milliseconds) {
        match target {
            Target::Conductance(index) => {
                let synapse = &mut self.conductances[index];
                synapse.open += synapse.weight;
            }
            Target::Current(index) => {
                let synapse = &mut self.currents[index];
                if let Some(learning) = &mut synapse.learning {
                    learning.arrive(time);
                }
                synapse.trigger();
            }
            Target::Learn(index) => {
                if let Some(learning) = &mut self.currents[index].learning {
                    learning.fire(time);
                }
            }
            Target::Adaptation(index) => {
                let adaptation = &mut self.adaptations[index];
                adaptation.conductance += adaptation.increment;
            }
            Target::Burst(index) => {
                let burst = &mut self.bursts[index];
                if burst.boost < Nanoamperes(1e-12) {
                    burst.boost = burst.peak;
                }
            }
            Target::Plateau(index) => self.plateaus[index].trigger(),
            Target::Fire { tree, soma } => self.trees[tree].fire(soma),
        }
    }

    fn decay(&mut self) {
        let dt = self.tables.dt();
        for (synapse, decay) in self.conductances.iter_mut().zip(&self.decays.conductances) {
            synapse.open *= *decay;
        }
        for (synapse, decay) in self.currents.iter_mut().zip(&self.decays.currents) {
            if synapse.exponential > 0.0 {
                synapse.exponential *= decay;
                if synapse.alpha {
                    synapse.linear += dt / synapse.tau;
                }
            }
        }
        for (adaptation, decay) in self.adaptations.iter_mut().zip(&self.decays.adaptations) {
            adaptation.conductance *= *decay;
        }
        for burst in &mut self.bursts {
            burst.boost = (burst.boost - burst.drain * dt).max(Nanoamperes::ZERO);
        }
        for (plateau, decay) in self.plateaus.iter_mut().zip(&self.decays.plateaus) {
            plateau.current *= decay.current;
            plateau.available = 1.0 + (plateau.available - 1.0) * decay.recovery;
            plateau.potassium_open *= decay.potassium;
        }
    }

    pub fn step(&mut self) {
        let dt = self.tables.dt();
        let time = self.time();
        self.decay();
        while let Some(pending) = self
            .queue
            .peek_mut()
            .filter(|next| next.time <= time)
            .map(PeekMut::pop)
        {
            self.deliver(pending.target, pending.time);
        }
        for index in 0..self.generators.len() {
            let generator = &mut self.generators[index];
            generator.since += dt;
            let forced = std::mem::take(&mut generator.forced);
            let fired = forced
                || match generator.rhythm {
                    Rhythm::Regular { interval } => generator.since >= interval,
                    Rhythm::Poisson { rate } => {
                        rate > Kilohertz::ZERO && self.uniform() < rate * dt
                    }
                    Rhythm::Manual => false,
                };
            if fired {
                let generator = &mut self.generators[index];
                let fired_at = match generator.rhythm {
                    Rhythm::Regular { interval } if !forced => {
                        let overshoot = generator.since - interval;
                        if overshoot < dt {
                            generator.since = overshoot;
                            time + dt - overshoot
                        } else {
                            generator.since = Milliseconds::ZERO;
                            time + dt
                        }
                    }
                    Rhythm::Regular { .. } | Rhythm::Poisson { .. } | Rhythm::Manual => {
                        generator.since = Milliseconds::ZERO;
                        time
                    }
                };
                let source = generator.source;
                self.emit(source, fired_at);
            }
        }

        let pulsing = self.pulses.as_mut().is_some_and(|pulses| {
            pulses.since += dt;
            if pulses.since >= pulses.interval {
                pulses.since -= pulses.interval;
            }
            pulses.since < pulses.duration
        });
        for tree in &mut self.trees {
            tree.begin(&self.tables);
        }
        if let Some(pulses) = self.pulses.as_ref().filter(|_| pulsing) {
            for &(site, current) in &pulses.sites {
                self.trees[site.tree].add(site.point, Microsiemens::ZERO, current);
            }
        }
        for synapse in &self.conductances {
            if synapse.open > Microsiemens::ZERO {
                let tree = &mut self.trees[synapse.site.tree];
                tree.add(
                    synapse.site.point,
                    synapse.open,
                    synapse.open * synapse.reversal,
                );
            }
        }
        for synapse in &self.currents {
            if synapse.exponential > 0.0 {
                let tree = &mut self.trees[synapse.site.tree];
                tree.add(synapse.site.point, Microsiemens::ZERO, synapse.current());
            }
        }
        for source in &self.alternating {
            let tree = &mut self.trees[source.site.tree];
            tree.add(source.site.point, Microsiemens::ZERO, source.at(time + dt));
        }
        for adaptation in &self.adaptations {
            let tree = &mut self.trees[adaptation.site.tree];
            tree.add(
                adaptation.site.point,
                adaptation.conductance,
                adaptation.conductance * adaptation.reversal,
            );
        }
        for burst in &self.bursts {
            if burst.boost > Nanoamperes::ZERO {
                let tree = &mut self.trees[burst.site.tree];
                tree.add(burst.site.point, Microsiemens::ZERO, burst.boost);
            }
        }
        for plateau in &self.plateaus {
            let tree = &mut self.trees[plateau.site.tree];
            tree.add(
                plateau.site.point,
                plateau.potassium_open,
                plateau.potassium_open * plateau.potassium_reversal + plateau.current,
            );
        }
        for (calcium, decay) in self.calcium.iter_mut().zip(&self.decays.calcium) {
            let tree = &mut self.trees[calcium.site.tree];
            if tree.voltage(calcium.site.point) > calcium.threshold {
                calcium.available *= decay.inactivation;
                let open = calcium.conductance * calcium.available;
                tree.add(calcium.site.point, open, open * calcium.reversal);
            } else {
                calcium.available = 1.0 + (calcium.available - 1.0) * decay.recovery;
            }
        }
        for index in 0..self.trees.len() {
            self.trees[index].finish(&self.tables);
            let crossings: Vec<_> = self.trees[index].crossings().collect();
            for crossing in crossings {
                self.emit(crossing.source, time + crossing.fraction * dt);
            }
        }
        self.steps += 1;
        let steps = self.steps;
        for probe in &mut self.probes {
            if steps.is_multiple_of(probe.every) {
                let voltage = self.trees[probe.site.tree].voltage(probe.site.point);
                probe.samples.push((steps as f64 * dt, voltage));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::Nanofarads;
    use crate::{Morphology, NodeMembrane, Spiking};

    const DT: Milliseconds = Milliseconds(0.025);
    const CELSIUS: Celsius = Celsius(16.3);

    fn point_neuron(network: &mut Network) -> (Site, usize) {
        point_neuron_resetting_to(network, Millivolts(-80.0))
    }

    fn point_neuron_resetting_to(network: &mut Network, reset: Millivolts) -> (Site, usize) {
        let mut morphology = Morphology::default();
        morphology.node(NodeMembrane::Lumped {
            capacitance: Nanofarads(0.2),
            conductance: Microsiemens(0.01),
            reversal: Millivolts(-70.0),
        });
        let mut tree = Tree::build(&morphology, 0.1, Millivolts(-70.0), CELSIUS).unwrap();
        let source = network.source();
        tree.add_soma(
            0,
            Spiking {
                threshold: Millivolts(-55.0),
                reset,
                refractory: Milliseconds(2.0),
                bounds: Some((Millivolts(-90.0), Millivolts(60.0))),
            },
            source,
        );
        let tree = network.add_tree(tree);
        (Site { tree, point: 0 }, source)
    }

    fn run(network: &mut Network, duration: f64) -> Vec<Event> {
        let mut events = Vec::new();
        for _ in 0..(Milliseconds(duration) / DT).round() as usize {
            network.step();
            events.extend(network.events());
        }
        events
    }

    #[test]
    fn a_current_above_rheobase_fires_a_point_neuron_regularly() {
        let mut network = Network::new(DT, CELSIUS);
        let (site, _) = point_neuron(&mut network);
        network
            .tree_mut(site.tree)
            .inject(site.point, Nanoamperes(0.3));
        let events = run(&mut network, 1000.0);
        assert!((15..80).contains(&events.len()), "{} spikes", events.len());
        let intervals: Vec<Milliseconds> =
            events.windows(2).map(|w| w[1].time - w[0].time).collect();
        let spread = intervals
            .iter()
            .copied()
            .fold(Milliseconds::NEG_INFINITY, Milliseconds::max)
            - intervals
                .iter()
                .copied()
                .fold(Milliseconds::INFINITY, Milliseconds::min);
        assert!(spread < 2.0 * DT, "{intervals:?}");
    }

    fn spikes_of(neuron: usize, events: &[Event]) -> usize {
        events.iter().filter(|event| event.source == neuron).count()
    }

    #[test]
    fn a_plateau_fires_a_short_burst_and_needs_a_rest_before_the_next() {
        let mut network = Network::new(DT, CELSIUS);
        let (site, neuron) = point_neuron(&mut network);
        let plateau = network.add_plateau(Plateau {
            site,
            peak: Nanoamperes(3.0),
            decay: Milliseconds(20.0),
            recovery: Milliseconds(150.0),
            current: Nanoamperes::ZERO,
            available: 1.0,
            potassium: Microsiemens(0.003),
            potassium_decay: Milliseconds(150.0),
            potassium_reversal: Millivolts(-90.0),
            potassium_open: Microsiemens::ZERO,
        });
        network.connect(neuron, Target::Plateau(plateau), Milliseconds::ZERO);
        let burst = |network: &mut Network| {
            let fire = Target::Fire {
                tree: site.tree,
                soma: 0,
            };
            network.schedule(network.time(), fire);
            spikes_of(neuron, &run(network, 100.0))
        };
        let first = burst(&mut network);
        let soon_after = burst(&mut network);
        run(&mut network, 500.0);
        let rested = burst(&mut network);
        assert!((3..8).contains(&first), "{first} spikes");
        assert!(soon_after < first, "{soon_after} spikes after {first}");
        assert_eq!(rested, first);
    }

    #[test]
    fn low_threshold_calcium_fires_a_burst_on_release_from_inhibition() {
        let rebound = |calcium: bool| {
            let mut network = Network::new(DT, CELSIUS);
            let (site, neuron) = point_neuron_resetting_to(&mut network, Millivolts(-60.0));
            if calcium {
                network.add_calcium(LowThresholdCalcium {
                    site,
                    conductance: Microsiemens(0.005),
                    reversal: Millivolts(120.0),
                    threshold: Millivolts(-65.0),
                    inactivation: Milliseconds(20.0),
                    recovery: Milliseconds(100.0),
                    available: 1.0,
                });
            }
            let hold = |network: &mut Network, current: f64, duration: f64| {
                let tree = network.tree_mut(site.tree);
                tree.inject(site.point, Nanoamperes(current));
                spikes_of(neuron, &run(network, duration))
            };
            hold(&mut network, 0.12, 200.0);
            hold(&mut network, -0.3, 200.0);
            hold(&mut network, 0.12, 100.0)
        };
        assert!(rebound(true) >= 3, "{} spikes", rebound(true));
        assert_eq!(rebound(false), 0);
    }

    #[test]
    fn a_regular_generator_fires_a_neuron_through_a_delayed_synapse() {
        let mut network = Network::new(DT, CELSIUS);
        let (site, neuron) = point_neuron(&mut network);
        let generator = network.source();
        let interval = Milliseconds(50.0);
        network.add_generator(generator, Rhythm::Regular { interval }, Milliseconds::ZERO);
        let synapse = network.add_current(CurrentSynapse {
            site,
            maximum: Nanoamperes(6.0),
            tau: Milliseconds(2.0),
            alpha: false,
            exponential: 0.0,
            linear: 0.0,
            learning: None,
        });
        network.connect(generator, Target::Current(synapse), Milliseconds(5.0));
        let events = run(&mut network, 160.0);
        let times = |source| {
            events
                .iter()
                .filter(|event| event.source == source)
                .map(|event| event.time.0)
                .collect::<Vec<_>>()
        };
        let (sent, fired) = (times(generator), times(neuron));
        assert_eq!(sent.len(), 3, "{sent:?}");
        assert_eq!(fired.len(), 3, "{fired:?}");
        for (sent, fired) in sent.iter().zip(&fired) {
            assert!((5.0..7.0).contains(&(fired - sent)), "{sent} {fired}");
        }
    }

    #[test]
    fn a_regular_generator_keeps_its_frequency_and_fires_evenly() {
        for (interval, since) in [(20.0, 0.0), (3.33, 0.0), (1.0, 0.0), (20.0, f64::INFINITY)] {
            let mut network = Network::new(DT, CELSIUS);
            let generator = network.source();
            let rhythm = Rhythm::Regular {
                interval: Milliseconds(interval),
            };
            network.add_generator(generator, rhythm, Milliseconds(since));
            let duration = 1000.0 + interval / 2.0;
            let times: Vec<f64> = run(&mut network, duration)
                .iter()
                .map(|event| event.time.0)
                .collect();
            let first = if since.is_infinite() { 1 } else { 0 };
            assert_eq!(
                times.len(),
                first + (duration / interval) as usize,
                "{interval}"
            );
            for pair in times.windows(2) {
                assert!((pair[1] - pair[0] - interval).abs() < 1e-6, "{pair:?}");
            }
        }
    }

    #[test]
    fn a_forced_spike_waits_out_the_refractory_period() {
        let mut network = Network::new(DT, CELSIUS);
        let (site, neuron) = point_neuron(&mut network);
        for time in [1.0, 2.0, 4.0] {
            network.schedule(Milliseconds(time), Target::Fire { tree: 0, soma: 0 });
        }
        let events = run(&mut network, 10.0);
        let times: Vec<f64> = events
            .iter()
            .filter(|event| event.source == neuron)
            .map(|event| event.time.0)
            .collect();
        assert_eq!(times, vec![1.0, 4.0]);
        assert!(network.voltage(site) < Millivolts(-60.0));
    }

    #[test]
    fn an_inhibitory_conductance_shunts_towards_its_reversal() {
        let mut network = Network::new(DT, CELSIUS);
        let (site, _) = point_neuron(&mut network);
        network
            .tree_mut(site.tree)
            .inject(site.point, Nanoamperes(0.1));
        run(&mut network, 200.0);
        let depolarized = network.voltage(site);
        let synapse = network.add_conductance(ConductanceSynapse {
            site,
            weight: Microsiemens(0.05),
            tau: Milliseconds(6.0),
            reversal: Millivolts(-70.0),
            open: Microsiemens::ZERO,
        });
        network.schedule(network.time(), Target::Conductance(synapse));
        run(&mut network, 2.0);
        let shunted = network.voltage(site);
        assert!(
            shunted < depolarized - Millivolts(1.0),
            "{shunted:?} vs {depolarized:?}"
        );
        assert!(shunted > Millivolts(-70.0), "{shunted:?}");
    }

    #[test]
    fn pending_events_survive_a_rebuild_bit_for_bit() {
        let build = || {
            let mut network = Network::new(DT, CELSIUS);
            let (site, _) = point_neuron(&mut network);
            let generator = network.source();
            let rhythm = Rhythm::Poisson {
                rate: Kilohertz(0.2),
            };
            network.add_generator(generator, rhythm, Milliseconds::ZERO);
            let synapse = network.add_current(CurrentSynapse {
                site,
                maximum: Nanoamperes(4.0),
                tau: Milliseconds(2.0),
                alpha: true,
                exponential: 0.0,
                linear: 0.0,
                learning: None,
            });
            network.connect(generator, Target::Current(synapse), Milliseconds(3.0));
            (network, site)
        };
        let (mut original, site) = build();
        run(&mut original, 37.3);
        let (mut copy, _) = build();
        copy.set_time(original.time());
        copy.set_random_state(original.random_state());
        copy.currents[0] = original.currents[0].clone();
        copy.generators[0].since = original.generators[0].since;
        for time in original.pending(Target::Current(0)) {
            copy.schedule(time, Target::Current(0));
        }
        let tree = original.tree(site.tree);
        let gates: Vec<f64> = tree.gates(site.point).collect();
        let (voltage, since) = (tree.voltage(site.point), tree.since_spike(0));
        copy.tree_mut(site.tree)
            .set_state(site.point, voltage, &gates, CELSIUS);
        copy.tree_mut(site.tree).set_since_spike(0, since);
        let (a, b) = (run(&mut original, 300.0), run(&mut copy, 300.0));
        assert!(a.len() > 10);
        assert_eq!(a, b);
        assert_eq!(original.voltage(site), copy.voltage(site));
    }

    const RULE: Stdp = Stdp {
        potentiation: 0.05,
        depression: 0.0525,
        potentiation_window: Milliseconds(20.0),
        depression_window: Milliseconds(20.0),
        ceiling: 1.0,
    };

    fn paired_weight(lead: f64, start: f64) -> f64 {
        let mut network = Network::new(DT, CELSIUS);
        let (site, neuron) = point_neuron(&mut network);
        let interval = Milliseconds(100.0);
        let pre = network.source();
        network.add_generator(pre, Rhythm::Regular { interval }, Milliseconds::ZERO);
        let teacher = network.source();
        let teacher_since = Milliseconds(-lead);
        network.add_generator(teacher, Rhythm::Regular { interval }, teacher_since);
        let silent = |learning| CurrentSynapse {
            site,
            maximum: Nanoamperes(6.0),
            tau: Milliseconds(2.0),
            alpha: false,
            exponential: 0.0,
            linear: 0.0,
            learning,
        };
        let plastic = network.add_current(silent(Some(Learning::new(RULE, start))));
        network.currents[plastic].maximum = Nanoamperes(0.01);
        let teaching = network.add_current(silent(None));
        network.connect(pre, Target::Current(plastic), Milliseconds(1.0));
        network.connect(teacher, Target::Current(teaching), Milliseconds(1.0));
        network.connect(neuron, Target::Learn(plastic), Milliseconds::ZERO);
        run(&mut network, 1000.0);
        network.currents[plastic].learning.unwrap().weight
    }

    #[test]
    fn arrivals_just_before_the_neuron_fires_strengthen_the_synapse() {
        let weight = paired_weight(5.0, 0.3);
        assert!(weight > 0.6, "{weight}");
    }

    #[test]
    fn arrivals_just_after_the_neuron_fired_weaken_the_synapse() {
        let weight = paired_weight(-8.0, 0.7);
        assert!(weight < 0.4, "{weight}");
    }

    #[test]
    fn arrivals_far_from_any_firing_leave_the_synapse_almost_unchanged() {
        let weight = paired_weight(50.0, 0.5);
        assert!((weight - 0.5).abs() < 0.05, "{weight}");
    }

    #[test]
    fn learning_keeps_the_weight_between_zero_and_its_ceiling() {
        assert_eq!(paired_weight(3.0, 0.95), RULE.ceiling);
        let depressed = paired_weight(-3.0, 0.05);
        assert!((0.0..0.01).contains(&depressed), "{depressed}");
    }

    #[test]
    fn the_learned_weight_scales_the_synaptic_current() {
        let mut network = Network::new(DT, CELSIUS);
        let (site, _) = point_neuron(&mut network);
        let synapse = |weight| CurrentSynapse {
            site,
            maximum: Nanoamperes(2.0),
            tau: Milliseconds(2.0),
            alpha: false,
            exponential: 1.0,
            linear: 0.0,
            learning: Some(Learning::new(RULE, weight)),
        };
        assert_eq!(synapse(0.25).current(), Nanoamperes(0.5));
        assert_eq!(synapse(5.0).current(), Nanoamperes(2.0));
    }
}
