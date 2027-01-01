use std::collections::{HashMap, HashSet};

use hecs::{Component, Entity, EntityBuilder, EntityRef, World};

use crate::components::*;
use crate::measurement::firing_rate::RatePlot;
use crate::measurement::frame::RowOrder;
use crate::measurement::loudspeaker::Loudspeaker;
use crate::measurement::spike_detector::SpikeDetector;
use crate::measurement::voltmeter::VoltmeterRange;
use crate::note::{Annotation, NoteSize};
use crate::serialization::ComponentId;
use crate::stimuli::alternating_current::AlternatingCurrent;
use crate::stimuli::poisson_generator::PoissonGenerator;
use crate::stimuli::receptive_field::ReceptiveFieldCell;
use crate::stimuli::regular_spike_generator::RegularSpikeGenerator;
use crate::stimuli::visual_input::VisualInput;
use crate::stimuli::CurrentClamp;

enum State {
    Absent,
    Whole(EntityBuilder),
    Edited(EntityBuilder),
}

type Change = Vec<(Entity, State)>;

pub fn copy_edited(entity: EntityRef) -> EntityBuilder {
    let mut edited = EntityBuilder::new();
    for id in ComponentId::ALL {
        let copy: fn(EntityRef, &mut EntityBuilder) = match id {
            ComponentId::Position => copy::<Position>,
            ComponentId::LeakyNeuron => copy::<LeakyNeuron>,
            ComponentId::LeakCurrent => copy::<LeakCurrent>,
            ComponentId::AdaptationCurrent => copy::<AdaptationCurrent>,
            ComponentId::CurrentClamp => copy::<CurrentClamp>,
            ComponentId::CurrentSynapse => copy::<CurrentSynapse>,
            ComponentId::RegularSpikeGenerator => copy::<RegularSpikeGenerator>,
            ComponentId::PoissonGenerator => copy::<PoissonGenerator>,
            ComponentId::MeterSize => copy::<MeterSize>,
            ComponentId::Annotation => copy::<Annotation>,
            ComponentId::NoteSize => copy::<NoteSize>,
            ComponentId::Connection => copy::<Connection>,
            ComponentId::NeuronType => copy::<NeuronType>,
            ComponentId::VoltmeterRange => copy::<VoltmeterRange>,
            ComponentId::Label => copy::<Label>,
            ComponentId::AlternatingCurrent => copy::<AlternatingCurrent>,
            ComponentId::SpikeDetector => copy::<SpikeDetector>,
            ComponentId::RatePlot => copy::<RatePlot>,
            ComponentId::Loudspeaker => copy::<Loudspeaker>,
            ComponentId::VisualInput => copy::<VisualInput>,
            ComponentId::Cable => copy::<Cable>,
            ComponentId::Membrane => copy::<Membrane>,
            ComponentId::ConductanceSynapse => copy::<ConductanceSynapse>,
            ComponentId::Temperature => copy::<Temperature>,
            ComponentId::Preparation => copy::<Preparation>,
            ComponentId::RowOrder => copy::<RowOrder>,
            ComponentId::CompartmentSoma => copy::<CompartmentSoma>,
            ComponentId::ReceptiveFieldCell => copy::<ReceptiveFieldCell>,
            ComponentId::NodeState
            | ComponentId::ImmediateFireSynapse
            | ComponentId::TouchSensor
            | ComponentId::GeneratorDynamics
            | ComponentId::StaticConnectionSource
            | ComponentId::Deletable
            | ComponentId::Selectable
            | ComponentId::Voltmeter
            | ComponentId::VoltageSeries
            | ComponentId::Compartment
            | ComponentId::SpatialDynamics
            | ComponentId::Dendrite
            | ComponentId::BurstCurrent
            | ComponentId::Link
            | ComponentId::NeuronDisplay
            | ComponentId::SpikeTrain
            | ComponentId::RateSeries
            | ComponentId::Myelin
            | ComponentId::CableState
            | ComponentId::SynapseState
            | ComponentId::Randomness
            | ComponentId::ConnectionView
            | ComponentId::Selected
            | ComponentId::PendingEvents
            | ComponentId::ConnectionMode
            | ComponentId::ConnectionDirection
            | ComponentId::Script
            | ComponentId::LingeringConductance
            | ComponentId::CalciumPlateau
            | ComponentId::LowThresholdCalcium
            | ComponentId::Plasticity => continue,
        };
        copy(entity, &mut edited);
    }
    edited
}

fn copy<T: Component + Clone>(entity: EntityRef, edited: &mut EntityBuilder) {
    if let Some(component) = entity.get::<&T>() {
        edited.add((*component).clone());
    }
}

fn put_back(world: &mut World, entity: Entity, mut edited: EntityBuilder) {
    let Ok(now) = world.entity(entity) else {
        return;
    };
    keep_simulated(now, &mut edited);
    let _ = world.insert(entity, edited.build());
}

pub fn keep_simulated(now: EntityRef, edited: &mut EntityBuilder) {
    if let (Some(now), Some(set)) = (
        now.get::<&AdaptationCurrent>(),
        edited.get_mut::<&mut AdaptationCurrent>(),
    ) {
        *set = AdaptationCurrent {
            adaptation: set.adaptation,
            time_constant: set.time_constant,
            ..(*now).clone()
        };
    }
    if let (Some(now), Some(set)) = (
        now.get::<&CurrentSynapse>(),
        edited.get_mut::<&mut CurrentSynapse>(),
    ) {
        *set = CurrentSynapse {
            maximum_current: set.maximum_current,
            tau: set.tau,
            delay: set.delay,
            ..(*now).clone()
        };
    }
    if let (Some(now), Some(set)) = (
        now.get::<&SpikeDetector>(),
        edited.get_mut::<&mut SpikeDetector>(),
    ) {
        *set = SpikeDetector {
            time_range: set.time_range,
            ..(*now).clone()
        };
    }
    if let (Some(now), Some(set)) = (
        now.get::<&VisualInput>(),
        edited.get_mut::<&mut VisualInput>(),
    ) {
        if set.speed != Hertz(0.0) {
            set.phase = now.phase;
        }
    }
}

fn take(world: &mut World, entity: Entity) -> Option<EntityBuilder> {
    let mut components = EntityBuilder::new();
    components.add_bundle(world.take(entity).ok()?);
    Some(components)
}

pub struct Recording {
    alive: HashSet<Entity>,
    before: HashMap<Entity, State>,
}

impl Recording {
    pub fn start(world: &World) -> Self {
        Recording {
            alive: world.iter().map(|entity| entity.entity()).collect(),
            before: HashMap::new(),
        }
    }

    pub fn edit(&mut self, world: &World, entity: Entity) {
        if !self.alive.contains(&entity) || self.before.contains_key(&entity) {
            return;
        }
        if let Ok(current) = world.entity(entity) {
            self.before
                .insert(entity, State::Edited(copy_edited(current)));
        }
    }

    pub fn take(&mut self, world: &mut World, entity: Entity) {
        if !world.contains(entity) {
            return;
        }
        if let Some(State::Edited(edited)) = self.before.remove(&entity) {
            put_back(world, entity, edited);
        }
        let Some(components) = take(world, entity) else {
            return;
        };
        if self.alive.contains(&entity) {
            self.before.insert(entity, State::Whole(components));
        }
    }

    pub fn is_new(&self, entity: Entity) -> bool {
        !self.alive.contains(&entity)
    }

    pub fn spawned<'a>(&'a self, world: &'a World) -> impl Iterator<Item = Entity> + 'a {
        world
            .iter()
            .map(|entity| entity.entity())
            .filter(|&entity| self.is_new(entity))
    }

    fn finish(mut self, world: &World) -> Change {
        let spawned: Vec<Entity> = self.spawned(world).collect();
        for entity in spawned {
            self.before.insert(entity, State::Absent);
        }
        self.before.into_iter().collect()
    }
}

pub struct Snapshot {
    pub entity: Entity,
    edited: Vec<(Entity, EntityBuilder)>,
}

impl Snapshot {
    pub fn of(world: &World, entity: Entity, parts: Vec<Entity>) -> Option<Self> {
        let edited = std::iter::once(entity)
            .chain(parts)
            .map(|part| Some((part, copy_edited(world.entity(part).ok()?))))
            .collect::<Option<_>>()?;
        Some(Snapshot { entity, edited })
    }
}

#[derive(Default)]
pub struct History {
    undo: Vec<Change>,
    redo: Vec<Change>,
}

impl History {
    pub fn record(&mut self, recording: Recording, world: &World) -> bool {
        self.push(recording.finish(world))
    }

    pub fn revert(&mut self, recording: Recording, world: &mut World) {
        let change = recording.finish(world);
        self.apply(world, change);
    }

    pub fn record_snapshot(&mut self, snapshot: Snapshot) {
        self.push(
            snapshot
                .edited
                .into_iter()
                .map(|(entity, edited)| (entity, State::Edited(edited)))
                .collect(),
        );
    }

    fn push(&mut self, change: Change) -> bool {
        if change.is_empty() {
            return false;
        }
        self.undo.push(change);
        self.redo.clear();
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self, world: &mut World) -> bool {
        let Some(change) = self.undo.pop() else {
            return false;
        };
        let inverse = self.apply(world, change);
        self.redo.push(inverse);
        true
    }

    pub fn redo(&mut self, world: &mut World) -> bool {
        let Some(change) = self.redo.pop() else {
            return false;
        };
        let inverse = self.apply(world, change);
        self.undo.push(inverse);
        true
    }

    fn apply(&mut self, world: &mut World, change: Change) -> Change {
        let mut inverse = Change::new();
        let mut respawning = Vec::new();
        for (entity, state) in change {
            match state {
                State::Absent => {
                    if let Some(components) = take(world, entity) {
                        inverse.push((entity, State::Whole(components)));
                    }
                }
                State::Edited(edited) => {
                    if let Ok(now) = world.entity(entity) {
                        let undone = copy_edited(now);
                        put_back(world, entity, edited);
                        inverse.push((entity, State::Edited(undone)));
                    }
                }
                State::Whole(components) => respawning.push((entity, components)),
            }
        }

        let occupied: HashSet<u32> = world.iter().map(|entity| entity.entity().id()).collect();
        let (reused, free): (Vec<_>, Vec<_>) = respawning
            .into_iter()
            .partition(|(entity, _)| occupied.contains(&entity.id()));
        for (entity, mut components) in free {
            world.spawn_at(entity, components.build());
            inverse.push((entity, State::Absent));
        }
        let mut respawned = HashMap::new();
        for (entity, mut components) in reused {
            let replacement = world.spawn(components.build());
            respawned.insert(entity, replacement);
            inverse.push((replacement, State::Absent));
        }
        if !respawned.is_empty() {
            for connection in world.query_mut::<&mut Connection>() {
                reconnect(connection, &respawned);
            }
            for change in self.undo.iter_mut().chain(&mut self.redo) {
                remap(change, &respawned);
            }
            remap(&mut inverse, &respawned);
        }
        inverse
    }
}

fn remap(change: &mut Change, respawned: &HashMap<Entity, Entity>) {
    for (entity, state) in change {
        if let Some(&replacement) = respawned.get(entity) {
            *entity = replacement;
        }
        if let State::Whole(components) | State::Edited(components) = state {
            if let Some(connection) = components.get_mut::<&mut Connection>() {
                reconnect(connection, respawned);
            }
        }
    }
}

fn reconnect(connection: &mut Connection, respawned: &HashMap<Entity, Entity>) {
    for end in [&mut connection.from, &mut connection.to] {
        if let Some(&replacement) = respawned.get(&*end) {
            *end = replacement;
        }
    }
}
