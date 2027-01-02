use std::collections::HashSet;

use glam::Vec3;
use hecs::{CommandBuffer, Entity, World};
use serde::{Deserialize, Serialize};

pub use neuronify_engine::units::*;

use crate::measurement::voltmeter::VoltageSeries;
use crate::stimuli::visual_input::is_picture_wire;

pub trait Setting: hecs::Component + Copy + Default {
    fn of(world: &World) -> Self {
        world
            .query::<(Entity, &Self)>()
            .iter()
            .next()
            .map(|(_, setting)| *setting)
            .unwrap_or_default()
    }

    fn set_in(self, world: &mut World) {
        let existing = world.query_mut::<(Entity, &mut Self)>().into_iter().next();
        match existing {
            Some((_, setting)) => *setting = self,
            None => {
                world.spawn((self,));
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct NeuronDisplay {
    pub voltage: bool,
    pub firing_rate: bool,
    pub true_proportions: bool,
}

impl Default for NeuronDisplay {
    fn default() -> Self {
        Self {
            voltage: true,
            firing_rate: false,
            true_proportions: false,
        }
    }
}

impl Setting for NeuronDisplay {}

#[derive(Clone, Debug, Default)]
pub struct FiringRate {
    pub rate: Hertz,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LeakyNeuron {
    pub capacitance: Nanofarads,
    pub resting_potential: Millivolts,
    pub threshold: Millivolts,
    pub initial_potential: Millivolts,
    pub voltage_clamped: bool,
    pub minimum_voltage: Millivolts,
    pub maximum_voltage: Millivolts,
    pub refractory_period: Milliseconds,
    pub soma_diameter: Micrometres,
}

impl Default for LeakyNeuron {
    fn default() -> Self {
        Self {
            capacitance: Nanofarads(0.2),
            resting_potential: Millivolts(-70.0),
            threshold: Millivolts(-55.0),
            initial_potential: Millivolts(-80.0),
            voltage_clamped: true,
            minimum_voltage: Millivolts(-90.0),
            maximum_voltage: Millivolts(60.0),
            refractory_period: Milliseconds(2.0),
            soma_diameter: Micrometres(20.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct CompartmentSoma {
    pub threshold: Millivolts,
}

impl Default for CompartmentSoma {
    fn default() -> Self {
        CompartmentSoma {
            threshold: Millivolts(-20.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct NodeState {
    pub voltage: Millivolts,
    pub gates: Vec<f64>,
    pub since_spike: Milliseconds,
}

impl NodeState {
    pub fn at(voltage: Millivolts) -> NodeState {
        NodeState {
            voltage,
            gates: Vec::new(),
            since_spike: Milliseconds::INFINITY,
        }
    }

    pub fn fired_within(&self, duration: Milliseconds) -> bool {
        self.since_spike < duration
    }
}

impl Default for NodeState {
    fn default() -> Self {
        NodeState::at(crate::constants::RESTING_POTENTIAL)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct CableState {
    pub voltage: Vec<Millivolts>,
    pub gates: Vec<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LeakCurrent {
    pub resistance: Megaohms,
}

impl Default for LeakCurrent {
    fn default() -> Self {
        Self {
            resistance: Megaohms(100.0),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AdaptationCurrent {
    pub adaptation: Microsiemens,
    pub conductance: Microsiemens,
    pub time_constant: Milliseconds,
}

impl Default for AdaptationCurrent {
    fn default() -> Self {
        Self {
            adaptation: Microsiemens(0.01),
            conductance: Microsiemens::ZERO,
            time_constant: Milliseconds(150.0),
        }
    }
}

/// Neuronify 1's burst neuron. A spike after a quiet spell starts a boost current
/// that drains linearly and keeps the neuron firing until it runs out.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BurstCurrent {
    /// The current at the start of a burst
    pub peak: Nanoamperes,
    pub drain: NanoamperesPerMillisecond,
    pub boost: Nanoamperes,
}

impl Default for BurstCurrent {
    fn default() -> Self {
        Self {
            peak: Nanoamperes(1.2),
            drain: NanoamperesPerMillisecond(0.006),
            boost: Nanoamperes::ZERO,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct CalciumPlateau {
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

impl Default for CalciumPlateau {
    fn default() -> Self {
        Self {
            peak: Nanoamperes(3.0),
            decay: Milliseconds(20.0),
            recovery: Milliseconds(150.0),
            current: Nanoamperes::ZERO,
            available: 1.0,
            potassium: Microsiemens(0.003),
            potassium_decay: Milliseconds(150.0),
            potassium_reversal: Millivolts(-90.0),
            potassium_open: Microsiemens::ZERO,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct LowThresholdCalcium {
    pub conductance: Microsiemens,
    pub reversal: Millivolts,
    pub threshold: Millivolts,
    pub inactivation: Milliseconds,
    pub recovery: Milliseconds,
    pub available: f64,
}

impl Default for LowThresholdCalcium {
    fn default() -> Self {
        Self {
            conductance: Microsiemens(0.005),
            reversal: Millivolts(120.0),
            threshold: Millivolts(-65.0),
            inactivation: Milliseconds(20.0),
            recovery: Milliseconds(100.0),
            available: 1.0,
        }
    }
}

pub const THALAMIC_RESET: Millivolts = Millivolts(-60.0);

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CurrentSynapse {
    pub tau: Milliseconds,
    pub maximum_current: Nanoamperes,
    pub delay: Milliseconds,
    pub alpha_function: bool,
    pub exponential: f64,
    pub linear: f64,
    pub triggers: Vec<Milliseconds>,
}

impl Default for CurrentSynapse {
    fn default() -> Self {
        Self {
            tau: Milliseconds(2.0),
            maximum_current: Nanoamperes(6.0),
            delay: Milliseconds(5.0),
            alpha_function: false,
            exponential: 0.0,
            linear: 0.0,
            triggers: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct Plasticity {
    pub potentiation: f64,
    pub depression: f64,
    pub potentiation_window: Milliseconds,
    pub depression_window: Milliseconds,
    pub ceiling: f64,
    pub weight: f64,
    pub arrivals: f64,
    pub arrived_at: Milliseconds,
    pub firings: f64,
    pub fired_at: Milliseconds,
}

impl Default for Plasticity {
    fn default() -> Self {
        Self {
            potentiation: 0.03,
            depression: 0.0315,
            potentiation_window: Milliseconds(20.0),
            depression_window: Milliseconds(20.0),
            ceiling: 1.0,
            weight: 0.25,
            arrivals: 0.0,
            arrived_at: Milliseconds::ZERO,
            firings: 0.0,
            fired_at: Milliseconds::ZERO,
        }
    }
}

impl Plasticity {
    pub fn starting_at(weight: f64) -> Plasticity {
        Plasticity {
            weight,
            ..Default::default()
        }
    }

    pub fn learning(&self) -> neuronify_engine::Learning {
        let rule = neuronify_engine::Stdp {
            potentiation: self.potentiation,
            depression: self.depression,
            potentiation_window: self.potentiation_window,
            depression_window: self.depression_window,
            ceiling: self.ceiling,
        };
        neuronify_engine::Learning {
            arrivals: neuronify_engine::Trace {
                value: self.arrivals,
                at: self.arrived_at,
            },
            firings: neuronify_engine::Trace {
                value: self.firings,
                at: self.fired_at,
            },
            ..neuronify_engine::Learning::new(rule, self.weight)
        }
    }

    pub fn learned(&mut self, learning: &neuronify_engine::Learning) {
        self.weight = learning.weight;
        self.arrivals = learning.arrivals.value;
        self.arrived_at = learning.arrivals.at;
        self.firings = learning.firings.value;
        self.fired_at = learning.firings.at;
    }

    pub fn relative(&self) -> f64 {
        match self.ceiling > 0.0 {
            true => self.weight / self.ceiling,
            false => 0.0,
        }
    }
}

/// Where the strength of a learning synapse was a moment ago, so a change can be shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LearningTrail {
    pub relative: f64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct ImmediateFireSynapse;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ConductanceSynapse {
    pub conductance: Microsiemens,
    pub delay: Milliseconds,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct LingeringConductance {
    pub excitatory: Microsiemens,
    pub inhibitory: Microsiemens,
}

impl LingeringConductance {
    pub fn of(&self, source: NeuronType) -> Microsiemens {
        match source {
            NeuronType::Excitatory => self.excitatory,
            NeuronType::Inhibitory => self.inhibitory,
        }
    }

    pub fn of_mut(&mut self, source: NeuronType) -> &mut Microsiemens {
        match source {
            NeuronType::Excitatory => &mut self.excitatory,
            NeuronType::Inhibitory => &mut self.inhibitory,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct SynapseState {
    pub open: Microsiemens,
    pub pending: Vec<Milliseconds>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct PendingEvents {
    pub adaptation: Vec<Milliseconds>,
    pub burst: Vec<Milliseconds>,
    pub fire: Vec<Milliseconds>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct MeterSize {
    pub width: f32,
    pub height: f32,
}

impl MeterSize {
    pub const DEFAULT: MeterSize = MeterSize {
        width: 8.0,
        height: 4.0,
    };
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Label {
    pub text: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum NeuronType {
    #[default]
    Excitatory,
    Inhibitory,
}

impl NeuronType {
    pub fn sign(self) -> f64 {
        match self {
            NeuronType::Excitatory => 1.0,
            NeuronType::Inhibitory => -1.0,
        }
    }
}

pub fn neuron_type(world: &hecs::World, entity: Entity) -> NeuronType {
    world
        .get::<&NeuronType>(entity)
        .map(|neuron_type| *neuron_type)
        .unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Cable {
    pub length: Micrometres,
    pub diameter: Micrometres,
}

pub use neuronify_engine::Membrane;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Selectable {
    pub selected: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct StaticConnectionSource {}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Deletable {}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Dendrite;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Myelin;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gliding {
    pub from: Vec3,
    pub since: Seconds,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Position {
    pub position: Vec3,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct SpatialDynamics {
    pub velocity: Vec3,
    pub acceleration: Vec3,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Connection {
    pub from: Entity,
    pub to: Entity,
    pub strength: f64,
    pub directional: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Selected;

impl Selected {
    pub fn entity(world: &World) -> Option<Entity> {
        world.query::<Entity>().with::<&Selected>().iter().next()
    }

    pub fn set(world: &mut World, entity: Option<Entity>) {
        let mut commands = CommandBuffer::new();
        for previous in world.query_mut::<Entity>().with::<&Selected>() {
            commands.remove_one::<Selected>(previous);
        }
        commands.run_on(world);
        if let Some(entity) = entity {
            let _ = world.insert_one(entity, Selected);
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub enum ConnectionView {
    #[default]
    All,
    LastSelected,
    None,
    Rings,
}

impl Setting for ConnectionView {}

impl ConnectionView {
    pub fn follows_selection(self) -> bool {
        match self {
            ConnectionView::LastSelected | ConnectionView::Rings => true,
            ConnectionView::All | ConnectionView::None => false,
        }
    }

    pub fn shows(
        &self,
        connection: &Connection,
        selected: Option<Entity>,
        direction: ConnectionDirection,
    ) -> bool {
        match self {
            ConnectionView::All => true,
            ConnectionView::LastSelected | ConnectionView::Rings => {
                selected.is_some_and(|entity| direction.includes(connection, entity))
            }
            ConnectionView::None => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub enum ConnectionDirection {
    #[default]
    Both,
    Inputs,
    Outputs,
}

impl Setting for ConnectionDirection {}

impl ConnectionDirection {
    pub fn includes(&self, connection: &Connection, selected: Entity) -> bool {
        match self {
            ConnectionDirection::Both => connection.from == selected || connection.to == selected,
            ConnectionDirection::Inputs => connection.to == selected,
            ConnectionDirection::Outputs => connection.from == selected,
        }
    }
}

fn viewed_connections(world: &World) -> Vec<(Entity, Connection)> {
    world
        .query::<(Entity, &Connection)>()
        .without::<hecs::Or<&Cable, &ConductanceSynapse>>()
        .without::<&VoltageSeries>()
        .iter()
        .filter(|(_, connection)| !is_picture_wire(world, connection))
        .map(|(entity, connection)| (entity, connection.clone()))
        .collect()
}

fn ringed_neighbour(world: &World, connection: &Connection, selected: Entity) -> Option<Entity> {
    let neighbour = if connection.from == selected {
        connection.to
    } else {
        connection.from
    };
    (neighbour != selected && is_neuron(world, neighbour)).then_some(neighbour)
}

pub fn is_neuron(world: &World, entity: Entity) -> bool {
    world.satisfies::<hecs::Or<&LeakyNeuron, &Compartment>>(entity)
}

pub fn hidden_connections(world: &World) -> HashSet<Entity> {
    let view = ConnectionView::of(world);
    let direction = ConnectionDirection::of(world);
    let selected = Selected::entity(world);
    viewed_connections(world)
        .into_iter()
        .filter(|(entity, _)| Some(*entity) != selected)
        .filter(|(_, connection)| {
            !view.shows(connection, selected, direction)
                || (view == ConnectionView::Rings
                    && selected
                        .and_then(|selected| ringed_neighbour(world, connection, selected))
                        .is_some())
        })
        .map(|(entity, _)| entity)
        .collect()
}

pub fn ringed_connections(world: &World) -> Vec<(Connection, Entity)> {
    let Some(selected) = Selected::entity(world) else {
        return Vec::new();
    };
    if ConnectionView::of(world) != ConnectionView::Rings {
        return Vec::new();
    }
    let direction = ConnectionDirection::of(world);
    viewed_connections(world)
        .into_iter()
        .filter(|(_, connection)| direction.includes(connection, selected))
        .filter_map(|(_, connection)| {
            ringed_neighbour(world, &connection, selected).map(|neighbour| (connection, neighbour))
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Compartment;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Temperature {
    pub celsius: Celsius,
}

impl Default for Temperature {
    fn default() -> Self {
        Temperature {
            celsius: crate::constants::DEFAULT_TEMPERATURE,
        }
    }
}

impl Setting for Temperature {}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub enum Preparation {
    #[default]
    Squid,
    Mammal,
}

impl Setting for Preparation {}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Randomness {
    pub state: u64,
}

impl Default for Randomness {
    fn default() -> Self {
        Randomness {
            state: 0x5eed_0fce_1100,
        }
    }
}

impl Setting for Randomness {}
