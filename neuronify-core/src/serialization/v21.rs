use hecs::{ComponentError, World};
use neuronify_engine::units::Microsiemens;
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
    LingeringConductance,
);

#[derive(Clone, Deserialize, Serialize)]
pub struct LingeringConductance {
    pub excitatory: Microsiemens,
    pub inhibitory: Microsiemens,
}

pub fn upgrade_from_v20(_world: &mut World) -> Result<(), ComponentError> {
    Ok(())
}
