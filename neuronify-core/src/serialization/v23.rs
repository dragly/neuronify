use hecs::{ComponentError, Entity, World};
use neuronify_engine::units::{Hertz, Milliseconds};
use serde::{Deserialize, Serialize};

pub use super::v22::{
    AdaptationCurrent, AlternatingCurrent, Annotation, BurstCurrent, Cable, CableState,
    CalciumPlateau, ChannelId, Compartment, CompartmentSoma, ConductanceSynapse, Connection,
    ConnectionDirection, ConnectionMode, ConnectionView, CurrentClamp, CurrentSynapse, Deletable,
    Dendrite, Density, GeneratorDynamics, ImmediateFireSynapse, Label, LeakCurrent, LeakyNeuron,
    LingeringConductance, Link, Loudspeaker, LowThresholdCalcium, Membrane, MeterSize, Myelin,
    NeuronDisplay, NeuronType, NodeState, NoteSize, Pattern, PendingEvents, PoissonGenerator,
    Position, Preparation, Randomness, RatePlot, RateSeries, ReceptiveField, ReceptiveFieldCell,
    RegularSpikeGenerator, RollingWindow, RowOrder, Script, Selectable, Selected, Sound,
    SpatialDynamics, SpikeDetector, SpikeTrain, StaticConnectionSource, SynapseState, Temperature,
    TouchSensor, VoltageMeasurement, VoltageSeries, Voltmeter, VoltmeterRange,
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
    LingeringConductance,
    CalciumPlateau,
    LowThresholdCalcium,
    Plasticity,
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
pub struct VisualInput {
    pub pattern: Pattern,
    pub pattern_angle: f64,
    pub speed: Hertz,
    pub phase: f64,
    pub stopped: bool,
}

pub fn upgrade_from_v22(world: &mut World) -> Result<(), ComponentError> {
    let pictures: Vec<Entity> = world
        .query::<Entity>()
        .with::<&super::v22::VisualInput>()
        .iter()
        .collect();
    for picture in pictures {
        let old = world.remove_one::<super::v22::VisualInput>(picture)?;
        let input = VisualInput {
            pattern: old.pattern,
            pattern_angle: old.pattern_angle,
            speed: old.speed,
            phase: old.phase,
            stopped: false,
        };
        world
            .insert_one(picture, input)
            .expect("the picture was just found");
    }
    Ok(())
}
