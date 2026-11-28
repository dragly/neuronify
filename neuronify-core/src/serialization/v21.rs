use glam::Vec2;
use hecs::{ComponentError, Entity, World};
use neuronify_engine::units::{Hertz, Milliseconds};
use serde::{Deserialize, Serialize};

pub use super::v20::{
    AdaptationCurrent, AlternatingCurrent, Annotation, BurstCurrent, Cable, CableState, ChannelId,
    Compartment, CompartmentSoma, ConductanceSynapse, Connection, ConnectionDirection,
    ConnectionMode, ConnectionView, CurrentClamp, CurrentSynapse, Deletable, Dendrite, Density,
    GeneratorDynamics, ImmediateFireSynapse, Label, LeakCurrent, LeakyNeuron, Link, Loudspeaker,
    Membrane, MeterSize, Myelin, NeuronDisplay, NeuronType, NodeState, NoteSize, Pattern,
    PendingEvents, PoissonGenerator, Position, Preparation, Randomness, RatePlot, RateSeries,
    ReceptiveField, ReceptiveFieldCell, RegularSpikeGenerator, RollingWindow, RowOrder, Script,
    Selectable, Selected, Sound, SpatialDynamics, SpikeDetector, SpikeTrain,
    StaticConnectionSource, SynapseState, Temperature, TouchSensor, VisualInput,
    VoltageMeasurement, VoltageSeries, Voltmeter, VoltmeterRange,
};

#[cfg(test)]
schema!(
    Position,
    LeakyNeuron,
    NodeState,
    LeakCurrent,
    AdaptationCurrent,
    CurrentClamp,
    CurrentSynapse,
    ImmediateFireSynapse,
    TouchSensor,
    GeneratorDynamics,
    RegularSpikeGenerator,
    PoissonGenerator,
    MeterSize,
    Annotation,
    NoteSize,
    StaticConnectionSource,
    Deletable,
    Selectable,
    Voltmeter,
    VoltageSeries,
    Connection,
    Compartment,
    SpatialDynamics,
    NeuronType,
    Dendrite,
    BurstCurrent,
    Link,
    NeuronDisplay,
    VoltmeterRange,
    Label,
    AlternatingCurrent,
    SpikeDetector,
    SpikeTrain,
    RatePlot,
    RateSeries,
    Loudspeaker,
    VisualInput,
    Myelin,
    Cable,
    Membrane,
    CableState,
    ConductanceSynapse,
    SynapseState,
    Temperature,
    Randomness,
    Preparation,
    ConnectionView,
    Selected,
    RowOrder,
    PendingEvents,
    CompartmentSoma,
    ConnectionMode,
    ReceptiveFieldCell,
    ConnectionDirection,
    Script,
    Plasticity,
    Locked,
    ChallengePart,
    ChallengeKey,
    Arena,
    Light,
    Food,
    Vehicle,
    Meals,
    LightSensor,
    Wheel,
    ChallengeRules,
    Route,
    Post,
    Whisker,
    Tuck,
    Reed,
    ThresholdLine,
    Treadmill,
    Walker,
    Stride,
);

#[derive(Clone, Deserialize, Serialize)]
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

#[derive(Clone, Deserialize, Serialize)]
pub struct Locked;

#[derive(Clone, Deserialize, Serialize)]
pub struct ChallengePart(pub u32);

#[derive(Clone, Deserialize, Serialize)]
pub struct ChallengeKey {
    pub id: u32,
    pub version: u32,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct ChallengeRules(pub Rules);

#[derive(Clone, Deserialize, Serialize)]
pub struct Rules {
    pub name: String,
    pub goal: String,
    pub task: Task,
    pub duration: Milliseconds,
    pub stars: [f64; 2],
    pub elements: Vec<Element>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub enum Task {
    Relay,
    Coincidence,
    Rhythm { rate: Hertz },
    Learning,
    FindFood,
    Forage { food: u32 },
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub enum Element {
    ExcitatoryNeuron,
    InhibitoryNeuron,
    AdaptiveNeuron,
    BurstNeuron,
    Stimulus(Stimulus),
    Note,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub enum Stimulus {
    CurrentSource,
    AlternatingCurrentSource,
    TouchSensor,
    RegularSpikeGenerator,
    PoissonGenerator,
    VisualInput,
    ReceptiveField,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Arena {
    pub half_width: f32,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Light {
    pub position: Vec2,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Food {
    pub grows_back: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Vehicle {
    pub position: Vec2,
    pub heading: f32,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Meals {
    pub eaten: u32,
    pub random: u64,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct LightSensor {
    pub vehicle: Entity,
    pub side: Side,
    pub full_light_rate: Hertz,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Wheel {
    pub vehicle: Entity,
    pub side: Side,
    pub rate: Hertz,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Route {
    pub start: Vec2,
    pub heading: f32,
    pub legs: Vec<Leg>,
    pub speed: f32,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub struct Leg {
    pub straight: f32,
    pub turn: f32,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Post {
    pub position: Vec2,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Whisker {
    pub vehicle: Entity,
    pub side: Side,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Tuck {
    pub vehicle: Entity,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Reed {
    pub tip: Vec2,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct ThresholdLine;

#[derive(Clone, Deserialize, Serialize)]
pub struct Treadmill {
    pub back: f32,
    pub front: f32,
    pub speed: f32,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Walker {
    pub stride: f32,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Stride {
    pub vehicle: Entity,
}

pub fn upgrade_from_v20(_world: &mut World) -> Result<(), ComponentError> {
    Ok(())
}
