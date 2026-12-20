use glam::Vec3;
use hecs::Entity;
use serde::{Deserialize, Serialize};

use crate::components::{Nanoamperes, Seconds, Setting};
use crate::constants::STIMULATION_CURRENT;
use crate::elements::Element;
use crate::input::{FirstFinger, DWELL};
use crate::measurement::Meter;
use crate::note;
use crate::stimuli::Stimulus;

const METER_TOOLS: [Tool; Meter::ALL.len()] = {
    let mut tools = [Tool::View; Meter::ALL.len()];
    let mut index = 0;
    while index < tools.len() {
        tools[index] = Tool::Meter(Meter::ALL[index]);
        index += 1;
    }
    tools
};

const STIMULUS_TOOLS: [Tool; Stimulus::ALL.len()] = {
    let mut tools = [Tool::View; Stimulus::ALL.len()];
    let mut index = 0;
    while index < tools.len() {
        tools[index] = Tool::Place(Element::Stimulus(Stimulus::ALL[index]));
        index += 1;
    }
    tools
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tool {
    #[default]
    View,
    Edit,
    Place(Element),
    Meter(Meter),
    StaticConnection,
    Axon,
    MyelinatedAxon,
    Dendrite,
    Erase,
    Stimulate,
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::View => "View",
            Tool::Edit => "Edit",
            Tool::Stimulate => "Stimulate",
            Tool::Erase => "Erase",
            Tool::Place(Element::ExcitatoryNeuron) => "Excitatory neuron",
            Tool::Place(Element::InhibitoryNeuron) => "Inhibitory neuron",
            Tool::Place(Element::AdaptiveNeuron) => "Adaptive neuron",
            Tool::Place(Element::BurstNeuron) => "Bursting neuron",
            Tool::Place(Element::ThalamicNeuron) => "Thalamic neuron",
            Tool::Place(Element::DeprecatedBurstNeuron) => "Older bursting neuron",
            Tool::Place(Element::Stimulus(stimulus)) => stimulus.about().name,
            Tool::Place(Element::Note) => note::NAME,
            Tool::Meter(meter) => meter.about().name,
            Tool::StaticConnection => "Connection",
            Tool::Axon => "Axon",
            Tool::MyelinatedAxon => "Myelinated axon",
            Tool::Dendrite => "Dendrite",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Tool::View => "Watch the circuit, press touch sensors and tap things to inspect them.",
            Tool::Edit => "Select things to change them, and drag them around.",
            Tool::Stimulate => {
                "Press a neuron to make it fire. Hold to keep it firing. \
                 Click again to set the current."
            }
            Tool::Erase => "Drag over things and connections to erase them.",
            Tool::Place(Element::ExcitatoryNeuron) => {
                "Blue. Its spikes push the neurons it connects to toward firing."
            }
            Tool::Place(Element::InhibitoryNeuron) => {
                "Red. Its spikes pull the neurons it connects to away from firing."
            }
            Tool::Place(Element::AdaptiveNeuron) => {
                "Fires less and less while it is driven, and recovers when left alone."
            }
            Tool::Place(Element::BurstNeuron) => {
                "Once it fires after a rest, it keeps firing for a short burst."
            }
            Tool::Place(Element::ThalamicNeuron) => {
                "Fires a burst when pushed up from rest, and single spikes when held up."
            }
            Tool::Place(Element::DeprecatedBurstNeuron) => {
                "The bursting neuron of earlier versions. It bursts again as soon as a burst fades."
            }
            Tool::Place(Element::Stimulus(stimulus)) => stimulus.about().description,
            Tool::Meter(meter) => meter.about().description,
            Tool::Place(Element::Note) => note::DESCRIPTION,
            Tool::StaticConnection => {
                "Drag from a neuron or a stimulus to the neuron it should reach."
            }
            Tool::Axon => "Drag from a neuron to grow an axon to another neuron or its dendrites.",
            Tool::MyelinatedAxon => {
                "Like an axon, but wrapped in myelin. Spikes jump from gap to gap and travel faster."
            }
            Tool::Dendrite => {
                "Drag from a neuron or one of its dendrites to grow a branch that axons can end on."
            }
        }
    }

    pub fn edits(self) -> bool {
        self != Tool::View
    }

    pub fn offered(self, morphology: Morphology) -> bool {
        match self {
            Tool::Place(Element::BurstNeuron | Element::ThalamicNeuron) => {
                morphology == Morphology::Point
            }
            Tool::Place(
                Element::ExcitatoryNeuron
                | Element::InhibitoryNeuron
                | Element::AdaptiveNeuron
                | Element::DeprecatedBurstNeuron
                | Element::Stimulus(_)
                | Element::Note,
            )
            | Tool::View
            | Tool::Edit
            | Tool::Meter(_)
            | Tool::StaticConnection
            | Tool::Axon
            | Tool::MyelinatedAxon
            | Tool::Dendrite
            | Tool::Erase
            | Tool::Stimulate => true,
        }
    }

    pub fn meter(self) -> Option<Meter> {
        match self {
            Tool::Meter(meter) => Some(meter),
            _ => None,
        }
    }

    pub fn adds(self) -> bool {
        match self {
            Tool::Place(_)
            | Tool::Meter(_)
            | Tool::StaticConnection
            | Tool::Axon
            | Tool::MyelinatedAxon
            | Tool::Dendrite => true,
            Tool::View | Tool::Edit | Tool::Erase | Tool::Stimulate => false,
        }
    }

    pub fn connects(self) -> bool {
        match self {
            Tool::StaticConnection | Tool::Axon | Tool::MyelinatedAxon => true,
            Tool::Place(element) => element.is_neuron() || element.is_stimulus(),
            Tool::View
            | Tool::Edit
            | Tool::Meter(_)
            | Tool::Dendrite
            | Tool::Erase
            | Tool::Stimulate => false,
        }
    }

    pub fn first_finger(self) -> FirstFinger {
        match self {
            Tool::View | Tool::Edit | Tool::Stimulate => FirstFinger::Press,
            Tool::Place(_)
            | Tool::Meter(_)
            | Tool::StaticConnection
            | Tool::Axon
            | Tool::MyelinatedAxon
            | Tool::Dendrite
            | Tool::Erase => FirstFinger::Wait,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub enum ConnectionMode {
    One,
    #[default]
    Chain,
    FanOut,
}

impl Setting for ConnectionMode {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Morphology {
    #[default]
    Point,
    Compartmental,
}

impl Morphology {
    pub const ALL: [Morphology; 2] = [Morphology::Point, Morphology::Compartmental];

    pub fn name(self) -> &'static str {
        match self {
            Morphology::Point => "Point neurons",
            Morphology::Compartmental => "Compartmental neurons",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Morphology::Point => "Drag from a neuron to connect it to another.",
            Morphology::Compartmental => "Drag from a neuron or dendrite to grow an axon.",
        }
    }
}

impl ConnectionMode {
    pub fn dwell(self) -> Seconds {
        match self {
            ConnectionMode::Chain => 2.0 * DWELL,
            ConnectionMode::One | ConnectionMode::FanOut => DWELL,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolGroup {
    Neurons,
    Stimuli,
    Connections,
    Meters,
}

impl ToolGroup {
    pub fn label(self) -> &'static str {
        match self {
            ToolGroup::Neurons => "Neurons",
            ToolGroup::Stimuli => "Stimuli",
            ToolGroup::Connections => "Connect",
            ToolGroup::Meters => "Measure",
        }
    }

    pub fn tools(self) -> &'static [Tool] {
        match self {
            ToolGroup::Neurons => &[
                Tool::Place(Element::ExcitatoryNeuron),
                Tool::Place(Element::InhibitoryNeuron),
                Tool::Place(Element::AdaptiveNeuron),
                Tool::Place(Element::BurstNeuron),
                Tool::Place(Element::ThalamicNeuron),
            ],
            ToolGroup::Stimuli => &STIMULUS_TOOLS,
            ToolGroup::Connections => &[
                Tool::StaticConnection,
                Tool::Axon,
                Tool::MyelinatedAxon,
                Tool::Dendrite,
            ],
            ToolGroup::Meters => &METER_TOOLS,
        }
    }

    pub fn deprecated(self) -> &'static [Tool] {
        match self {
            ToolGroup::Neurons => &[Tool::Place(Element::DeprecatedBurstNeuron)],
            ToolGroup::Stimuli | ToolGroup::Connections | ToolGroup::Meters => &[],
        }
    }

    pub fn offered(self, morphology: Morphology) -> impl Iterator<Item = Tool> {
        self.tools()
            .iter()
            .copied()
            .filter(move |tool| tool.offered(morphology))
    }

    pub fn holds(self, tool: Tool) -> bool {
        self.tools().contains(&tool) || self.deprecated().contains(&tool)
    }
}

#[derive(Clone, Debug)]
pub struct ConnectionTool {
    pub start: Vec3,
    pub end: Vec3,
    pub from: Entity,
}

#[derive(Clone, Debug)]
pub struct ConnectionOffer {
    pub from: Entity,
    pub since: Seconds,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConnectionHint {
    pub from: Entity,
    pub string: Vec<Vec3>,
    pub label: Vec3,
    pub shown: f32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct StimulationTool {
    pub position: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stimulation {
    pub current: Nanoamperes,
}

impl Default for Stimulation {
    fn default() -> Self {
        Stimulation {
            current: STIMULATION_CURRENT,
        }
    }
}
