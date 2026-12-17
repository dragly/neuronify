use std::ops::RangeInclusive;

use hecs::{CommandBuffer, Component, Entity, World};
use neuronify_engine::units::{
    Celsius, MicrofaradsPerSquareCentimetre, Micrometres, Microsiemens, Milliseconds, Millivolts,
    Nanoamperes, OhmCentimetres, OhmSquareCentimetres, SiemensPerSquareCentimetre,
};
use neuronify_engine::{ChannelId, Density, Membrane};

use super::mammal;
use crate::components::*;
use crate::constants::*;
use crate::serialization::bounds;

pub const AXON_DIAMETER: Micrometres = Micrometres(0.15);
pub const INTERNODE_DIAMETER: Micrometres = Micrometres(1.0);
pub const SOMA_MEMBRANE_RESISTANCE: OhmSquareCentimetres = OhmSquareCentimetres(20_000.0);
pub const DENDRITE_AXIAL_RESISTIVITY: OhmCentimetres = OhmCentimetres(250.0);
pub const DENDRITE_CAPACITANCE: MicrofaradsPerSquareCentimetre =
    MicrofaradsPerSquareCentimetre(1.0);
pub const DENDRITE_SODIUM: SiemensPerSquareCentimetre = SiemensPerSquareCentimetre(0.06);
pub const DENDRITE_POTASSIUM: SiemensPerSquareCentimetre = SiemensPerSquareCentimetre(0.018);
pub const MYELIN_CAPACITANCE: MicrofaradsPerSquareCentimetre = MicrofaradsPerSquareCentimetre(0.02);
pub const MYELIN_LEAK: SiemensPerSquareCentimetre = SiemensPerSquareCentimetre(1e-6);
pub const RANVIER_LENGTH: Micrometres = Micrometres(1.0);
pub const RANVIER_SODIUM: SiemensPerSquareCentimetre = SiemensPerSquareCentimetre(1.2);
pub const RANVIER_POTASSIUM: SiemensPerSquareCentimetre = SiemensPerSquareCentimetre(0.36);
pub const RANVIER_LEAK: SiemensPerSquareCentimetre = SiemensPerSquareCentimetre(0.003);
pub const ENDING_CONDUCTANCE: Microsiemens = Microsiemens(0.0055);
pub const SOMA_ENDING_SCALE: f64 = 8.0;
pub const INHIBITORY_ENDING_SCALE: f64 = 40.0;
pub const ENDING_DELAY: Milliseconds = Milliseconds(1.5);
pub const EXCITATORY_TAU: Milliseconds = Milliseconds(2.0);
pub const INHIBITORY_TAU: Milliseconds = Milliseconds(6.0);
pub const EXCITATORY_REVERSAL: Millivolts = Millivolts(0.0);
pub const INHIBITORY_REVERSAL: Millivolts = Millivolts(-70.0);
pub const PULSE_CURRENT: Nanoamperes = Nanoamperes(2.0);
pub const PULSE_DURATION: Milliseconds = Milliseconds(0.25);
pub const AXON_PULSE_FACTOR: f64 = 3.0;
pub const SHORTEST_PULSE_INTERVAL: Milliseconds = Milliseconds(4.0);
pub const RANVIER_PULSE_SCALE: f64 = 0.1;
pub const DRAWN_RADIUS_PER_ROOT_MICROMETRE: f32 = 0.173;
pub const MYELIN_G_RATIO: f64 = 0.7;
const ROOT_DRAWN_RADIUS: f32 = 0.30;
const TAPER: f32 = 0.85;
const TIP_DRAWN_RADIUS: f32 = 0.16;
const THINNEST_DRAWN_RADIUS: f32 = 0.11;

impl Default for ConductanceSynapse {
    fn default() -> Self {
        ConductanceSynapse {
            conductance: ENDING_CONDUCTANCE,
            delay: ENDING_DELAY,
        }
    }
}

fn sodium_and_potassium(
    [sodium, potassium]: [ChannelId; 2],
    sodium_density: SiemensPerSquareCentimetre,
    potassium_density: SiemensPerSquareCentimetre,
) -> Vec<Density> {
    vec![
        Density {
            channel: sodium,
            conductance: sodium_density,
            reversal: Millivolts(50.0),
        },
        Density {
            channel: potassium,
            conductance: potassium_density,
            reversal: Millivolts(-77.0),
        },
    ]
}

const SQUID: [ChannelId; 2] = [ChannelId::SquidSodium, ChannelId::SquidPotassium];
const SLOW: [ChannelId; 2] = [ChannelId::SlowSodium, ChannelId::SlowPotassium];

pub fn cable_conductance(diameter: Micrometres) -> f64 {
    diameter.0.powf(1.5) / 2.0
}

fn axon_membrane() -> Membrane {
    Membrane::squid()
}

fn dendrite_membrane() -> Membrane {
    Membrane {
        capacitance: DENDRITE_CAPACITANCE,
        axial_resistivity: DENDRITE_AXIAL_RESISTIVITY,
        leak: 1.0 / SOMA_MEMBRANE_RESISTANCE,
        leak_reversal: Millivolts(-70.0),
        channels: sodium_and_potassium(SLOW, DENDRITE_SODIUM, DENDRITE_POTASSIUM),
    }
}

fn myelin_membrane() -> Membrane {
    Membrane {
        capacitance: MYELIN_CAPACITANCE,
        axial_resistivity: OhmCentimetres(35.4),
        leak: MYELIN_LEAK,
        leak_reversal: RESTING_POTENTIAL,
        channels: Vec::new(),
    }
}

fn ranvier_membrane() -> Membrane {
    Membrane {
        capacitance: MicrofaradsPerSquareCentimetre(1.0),
        axial_resistivity: OhmCentimetres(35.4),
        leak: RANVIER_LEAK,
        leak_reversal: Millivolts(-54.3),
        channels: sodium_and_potassium(SQUID, RANVIER_SODIUM, RANVIER_POTASSIUM),
    }
}

impl Preparation {
    pub fn celsius(self) -> Celsius {
        match self {
            Preparation::Squid => DEFAULT_TEMPERATURE,
            Preparation::Mammal => mammal::CELSIUS,
        }
    }

    pub fn temperatures(self) -> RangeInclusive<Celsius> {
        match self {
            Preparation::Squid => bounds::SQUID_TEMPERATURES,
            Preparation::Mammal => bounds::MAMMAL_TEMPERATURES,
        }
    }

    pub fn resting_potential(self) -> Millivolts {
        match self {
            Preparation::Squid => RESTING_POTENTIAL,
            Preparation::Mammal => mammal::RESTING_POTENTIAL,
        }
    }

    pub fn axon_diameter(self) -> Micrometres {
        match self {
            Preparation::Squid => AXON_DIAMETER,
            Preparation::Mammal => mammal::AXON_DIAMETER,
        }
    }

    fn membrane(self, role: Role) -> Membrane {
        match (self, role) {
            (Preparation::Squid, Role::Axon) => axon_membrane(),
            (Preparation::Squid, Role::Dendrite) => dendrite_membrane(),
            (Preparation::Squid, Role::Myelin) => myelin_membrane(),
            (Preparation::Mammal, Role::Axon) => mammal::axon_membrane(),
            (Preparation::Mammal, Role::Dendrite) => mammal::dendrite_membrane(),
            (Preparation::Mammal, Role::Myelin) => mammal::myelin_membrane(),
        }
    }

    pub fn ranvier_membrane(self) -> Membrane {
        match self {
            Preparation::Squid => ranvier_membrane(),
            Preparation::Mammal => mammal::ranvier_membrane(),
        }
    }

    pub fn ending_delay(self) -> Milliseconds {
        match self {
            Preparation::Squid => ENDING_DELAY,
            Preparation::Mammal => mammal::ENDING_DELAY,
        }
    }

    pub fn cable_ending_scale(self) -> f64 {
        match self {
            Preparation::Squid => 1.0,
            Preparation::Mammal => mammal::ENDING_CONDUCTANCE / ENDING_CONDUCTANCE,
        }
    }

    pub fn shortest_dendrite_pulse_interval(self) -> Milliseconds {
        match self {
            Preparation::Squid => Milliseconds::ZERO,
            Preparation::Mammal => mammal::SHORTEST_DENDRITE_PULSE_INTERVAL,
        }
    }
}

pub fn prepare(world: &mut World, preparation: Preparation) {
    preparation.set_in(world);
    Temperature {
        celsius: preparation.celsius(),
    }
    .set_in(world);
    let links: Vec<(Entity, Entity, Entity)> = world
        .query::<(Entity, &Connection)>()
        .with::<&Cable>()
        .iter()
        .map(|(link, connection)| (link, connection.from, connection.to))
        .collect();
    let mut commands = CommandBuffer::new();
    for (link, from, to) in links {
        let role = role(world, from, to, Myelination::of(world, link));
        commands.insert_one(link, preparation.membrane(role));
        if let Role::Axon = role {
            if let Ok(mut cable) = world.get::<&mut Cable>(link) {
                cable.diameter = preparation.axon_diameter();
            }
        }
    }
    commands.run_on(world);
    for ending in world.query_mut::<&mut ConductanceSynapse>() {
        ending.delay = preparation.ending_delay();
    }
    rest(world, preparation);
}

pub fn rest(world: &mut World, preparation: Preparation) {
    let mut commands = CommandBuffer::new();
    for cable in world.query_mut::<Entity>().with::<&CableState>() {
        commands.remove_one::<CableState>(cable);
    }
    commands.run_on(world);
    for (state, soma) in world.query_mut::<(&mut NodeState, Option<&LeakyNeuron>)>() {
        match soma {
            Some(_) => state.gates.clear(),
            None => *state = NodeState::at(preparation.resting_potential()),
        }
    }
}

pub fn soma_membrane(resting_potential: Millivolts) -> Membrane {
    Membrane::passive(
        SOMA_MEMBRANE_RESISTANCE,
        resting_potential,
        DENDRITE_AXIAL_RESISTIVITY,
    )
}

pub fn diameter_of_drawn_radius(radius: f32) -> Micrometres {
    Micrometres((radius / DRAWN_RADIUS_PER_ROOT_MICROMETRE).powi(2) as f64)
}

fn dendrite_drawn_radius(soma_distance: f32) -> f32 {
    (ROOT_DRAWN_RADIUS * TAPER.powf(soma_distance / 3.0)).max(TIP_DRAWN_RADIUS)
}

pub fn drawn_radius(diameter: Micrometres, display: &NeuronDisplay) -> f32 {
    match display.true_proportions {
        true => (diameter / 2.0 / MICROMETRES_PER_UNIT) as f32,
        false => (DRAWN_RADIUS_PER_ROOT_MICROMETRE * (diameter.0 as f32).sqrt())
            .max(THINNEST_DRAWN_RADIUS),
    }
}

pub fn soma_end_radius(diameter: Micrometres, display: &NeuronDisplay) -> f32 {
    match display.true_proportions {
        true => drawn_radius(diameter, display),
        false => ROOT_DRAWN_RADIUS,
    }
}

pub fn has_dendrites(world: &World, soma: Entity) -> bool {
    world
        .query::<&Connection>()
        .with::<&Cable>()
        .iter()
        .filter(|cable| cable.from == soma || cable.to == soma)
        .any(|cable| dendritic(world, cable.from) || dendritic(world, cable.to))
}

pub fn soma_diameter(world: &World, soma: Entity) -> Micrometres {
    let neuron = world
        .get::<&LeakyNeuron>(soma)
        .map_or_else(|_| LeakyNeuron::default(), |neuron| (*neuron).clone());
    if has_dendrites(world, soma) {
        return neuron.soma_diameter;
    }
    let area = neuron.capacitance / DENDRITE_CAPACITANCE;
    (area / std::f64::consts::PI).sqrt()
}

fn position(world: &World, entity: Entity) -> Option<glam::Vec3> {
    world.get::<&Position>(entity).ok().map(|p| p.position)
}

fn dendritic(world: &World, entity: Entity) -> bool {
    world.satisfies::<&Dendrite>(entity)
}

fn soma_distance<Soma: Component>(world: &World, at: glam::Vec3) -> f32 {
    world
        .query::<&Position>()
        .with::<&Soma>()
        .iter()
        .map(|soma| soma.position.distance(at))
        .fold(f32::MAX, f32::min)
}

pub fn dendrite_diameter(world: &World, ends: [Option<glam::Vec3>; 2]) -> Micrometres {
    dendrite_diameter_among::<LeakyNeuron>(world, ends)
}

fn dendrite_diameter_among<Soma: Component>(
    world: &World,
    ends: [Option<glam::Vec3>; 2],
) -> Micrometres {
    let [start, end] = ends.map(|end| {
        end.map_or(ROOT_DRAWN_RADIUS, |at| {
            dendrite_drawn_radius(soma_distance::<Soma>(world, at))
        })
    });
    diameter_of_drawn_radius((start + end) / 2.0)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Myelination {
    Bare,
    Myelinated,
}

impl Myelination {
    pub fn of(world: &World, cable: Entity) -> Myelination {
        match world.satisfies::<&Myelin>(cable) {
            true => Myelination::Myelinated,
            false => Myelination::Bare,
        }
    }
}

#[derive(Clone, Copy)]
enum Role {
    Axon,
    Dendrite,
    Myelin,
}

fn role(world: &World, from: Entity, to: Entity, myelination: Myelination) -> Role {
    match myelination {
        Myelination::Myelinated => Role::Myelin,
        Myelination::Bare if dendritic(world, from) || dendritic(world, to) => Role::Dendrite,
        Myelination::Bare => Role::Axon,
    }
}

pub fn cable_between(
    world: &World,
    from: Entity,
    to: Entity,
    myelination: Myelination,
) -> (Cable, Membrane) {
    cable_between_somas::<LeakyNeuron>(world, from, to, myelination)
}

pub fn cable_between_somas<Soma: Component>(
    world: &World,
    from: Entity,
    to: Entity,
    myelination: Myelination,
) -> (Cable, Membrane) {
    let preparation = Preparation::of(world);
    let role = role(world, from, to, myelination);
    let length = SEGMENT_LENGTH as f64 * MICROMETRES_PER_UNIT;
    let cable = match role {
        Role::Myelin => Cable {
            length: INTERNODE_LENGTH as f64 * MICROMETRES_PER_UNIT,
            diameter: INTERNODE_DIAMETER,
        },
        Role::Dendrite => Cable {
            length,
            diameter: dendrite_diameter_among::<Soma>(
                world,
                [from, to].map(|end| position(world, end)),
            ),
        },
        Role::Axon => Cable {
            length,
            diameter: preparation.axon_diameter(),
        },
    };
    (cable, preparation.membrane(role))
}

pub fn pulse_size(world: &World, node: Entity) -> f64 {
    world
        .query::<(Entity, (&Connection, &Cable, Option<&Myelin>))>()
        .iter()
        .filter(|(_, (cable, ..))| cable.from == node || cable.to == node)
        .map(|(_, (_, cable, myelin))| {
            let scale = myelin.map_or(1.0, |_| RANVIER_PULSE_SCALE);
            scale * cable_conductance(cable.diameter)
        })
        .sum()
}

pub fn node_size(world: &World, node: Entity) -> f64 {
    world
        .query::<(&Connection, &Cable)>()
        .iter()
        .filter(|(cable, _)| cable.from == node || cable.to == node)
        .map(|(_, cable)| cable_conductance(cable.diameter))
        .sum()
}

pub fn ending_site_scale(world: &World, connection: &Connection) -> f64 {
    let site = match world.satisfies::<&LeakyNeuron>(connection.to) {
        true => SOMA_ENDING_SCALE,
        false => node_size(world, connection.to) * Preparation::of(world).cable_ending_scale(),
    };
    site * ending_kinetics(world, connection.from).scale
}

pub struct Kinetics {
    pub tau: Milliseconds,
    pub reversal: Millivolts,
    pub scale: f64,
}

pub fn ending_kinetics(world: &World, from: Entity) -> Kinetics {
    kinetics(neuron_type(world, from))
}

pub fn kinetics(source: NeuronType) -> Kinetics {
    match source {
        NeuronType::Excitatory => Kinetics {
            tau: EXCITATORY_TAU,
            reversal: EXCITATORY_REVERSAL,
            scale: 1.0,
        },
        NeuronType::Inhibitory => Kinetics {
            tau: INHIBITORY_TAU,
            reversal: INHIBITORY_REVERSAL,
            scale: INHIBITORY_ENDING_SCALE,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dendrites::spawn_dendrites;
    use crate::elements::{spawn_ending, Element};

    #[test]
    fn a_neuron_with_dendrites_is_drawn_as_wide_as_its_soma_diameter() {
        let mut world = World::new();
        let point = Element::ExcitatoryNeuron.spawn(&mut world, glam::Vec3::ZERO);
        let branched = Element::ExcitatoryNeuron.spawn(&mut world, glam::Vec3::X * 40.0);
        spawn_dendrites(&mut world, branched);
        for neuron in [point, branched] {
            world.get::<&mut LeakyNeuron>(neuron).unwrap().soma_diameter = Micrometres(35.0);
        }
        assert_eq!(soma_diameter(&world, branched), Micrometres(35.0));
        let capacitance = LeakyNeuron::default().capacitance;
        let point_diameter = (capacitance / DENDRITE_CAPACITANCE / std::f64::consts::PI).sqrt();
        assert_eq!(soma_diameter(&world, point), point_diameter);
    }

    #[test]
    fn an_axon_ending_waits_the_synaptic_delay_of_its_preparation() {
        let mut world = World::new();
        prepare(&mut world, Preparation::Mammal);
        let from = Element::ExcitatoryNeuron.spawn(&mut world, glam::Vec3::ZERO);
        let to = Element::ExcitatoryNeuron.spawn(&mut world, glam::Vec3::X * 10.0);
        let ending = spawn_ending(&mut world, from, to);
        let delay = |world: &World| world.get::<&ConductanceSynapse>(ending).unwrap().delay;
        assert_eq!(delay(&world), mammal::ENDING_DELAY);

        prepare(&mut world, Preparation::Squid);
        assert_eq!(delay(&world), ENDING_DELAY);
    }
}
