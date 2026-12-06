use std::cell::Cell;
use std::collections::HashSet;
use std::fmt;

use hecs::serialize::column::DeserializeContext;
use hecs::{ColumnBatch, ColumnBatchType, Entity, World};
use serde::de::{self, DeserializeSeed, Deserializer, SeqAccess, Visitor};

pub const MAXIMUM_ENTITY_ID: u32 = 1 << 20;
const SMALLEST_HANDLE: usize = 5;

pub trait Columns: DeserializeContext {
    fn components_with_data(&self) -> usize;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    ComponentTwice,
    MoreEntitiesThanHeld,
    TooManyComponents,
    IncompleteArchetype,
    IdTooLarge,
    EntityTwice,
}

impl fmt::Display for Rejection {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(match self {
            Rejection::ComponentTwice => "a component appears twice",
            Rejection::MoreEntitiesThanHeld => "it lists more entities than it holds",
            Rejection::TooManyComponents => "an archetype has too many components",
            Rejection::IncompleteArchetype => "an archetype is incomplete",
            Rejection::IdTooLarge => "an entity id is too large",
            Rejection::EntityTwice => "an entity appears twice",
        })
    }
}

#[derive(Debug)]
pub enum ColumnError {
    Rejected(Rejection),
    Malformed(postcard::Error),
}

impl fmt::Display for ColumnError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            ColumnError::Rejected(rejection) => rejection.fmt(formatter),
            ColumnError::Malformed(error) => error.fmt(formatter),
        }
    }
}

thread_local! {
    static REJECTION: Cell<Option<Rejection>> = const { Cell::new(None) };
}

pub fn reject<E: de::Error>(reason: Rejection) -> E {
    REJECTION.set(Some(reason));
    E::custom(reason)
}

pub fn deserialize<C: Columns>(context: &mut C, bytes: &[u8]) -> Result<World, ColumnError> {
    REJECTION.set(None);
    let mut deserializer = postcard::Deserializer::from_bytes(bytes);
    let world = (&mut deserializer).deserialize_seq(WorldVisitor {
        context,
        room: bytes.len(),
        seen: HashSet::new(),
    });
    world.map_err(|error| match REJECTION.take() {
        Some(rejection) => ColumnError::Rejected(rejection),
        None => ColumnError::Malformed(error),
    })
}

struct WorldVisitor<'a, C> {
    context: &'a mut C,
    room: usize,
    seen: HashSet<u32>,
}

impl<'de, C: Columns> Visitor<'de> for WorldVisitor<'_, C> {
    type Value = World;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a sequence of archetypes")
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<World, A::Error> {
        let mut archetypes = Vec::new();
        let mut handles = Vec::new();
        while let Some(batch) = seq.next_element_seed(Archetype {
            context: &mut *self.context,
            room: &mut self.room,
            seen: &mut self.seen,
            handles: &mut handles,
        })? {
            archetypes.push((std::mem::take(&mut handles), batch));
        }
        let highest = archetypes
            .iter()
            .flat_map(|(handles, _)| handles.iter().map(|handle| handle.id() as usize + 1))
            .max()
            .unwrap_or(0);
        let mut by_id: Vec<Option<Entity>> = vec![None; highest];
        for &handle in archetypes.iter().flat_map(|(handles, _)| handles) {
            by_id[handle.id() as usize] = Some(handle);
        }
        let mut world = World::new();
        let mut fillers = Vec::new();
        for (id, handle) in by_id.into_iter().enumerate() {
            match handle {
                Some(handle) => world.spawn_at(handle, ()),
                None => {
                    if let Some(filler) = Entity::from_bits(1 << 32 | id as u64) {
                        world.spawn_at(filler, ());
                        fillers.push(filler);
                    }
                }
            }
        }
        for (handles, batch) in archetypes {
            world.spawn_column_batch_at(&handles, batch);
        }
        for filler in fillers {
            let _ = world.despawn(filler);
        }
        Ok(world)
    }
}

struct Archetype<'a, C> {
    context: &'a mut C,
    room: &'a mut usize,
    seen: &'a mut HashSet<u32>,
    handles: &'a mut Vec<Entity>,
}

impl<'de, C: Columns> DeserializeSeed<'de> for Archetype<'_, C> {
    type Value = ColumnBatch;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<ColumnBatch, D::Error> {
        deserializer.deserialize_tuple(4, self)
    }
}

impl<'de, C: Columns> Visitor<'de> for Archetype<'_, C> {
    type Value = ColumnBatch;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("an entity count, a component count, component ids and components")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<ColumnBatch, A::Error> {
        let missing = |index| de::Error::invalid_length(index, &"an archetype of four parts");
        let entity_count: u32 = seq.next_element()?.ok_or_else(|| missing(0))?;
        let component_count: u32 = seq.next_element()?.ok_or_else(|| missing(1))?;
        *self.room = self
            .room
            .checked_sub(entity_count as usize)
            .ok_or_else(|| reject(Rejection::MoreEntitiesThanHeld))?;
        let ty = seq
            .next_element_seed(ComponentIds {
                context: &mut *self.context,
                count: component_count,
            })?
            .ok_or_else(|| missing(2))?;
        seq.next_element_seed(Components {
            context: self.context,
            entity_count,
            component_count,
            room: self.room,
            seen: self.seen,
            handles: self.handles,
            ty,
        })?
        .ok_or_else(|| missing(3))
    }
}

struct ComponentIds<'a, C> {
    context: &'a mut C,
    count: u32,
}

impl<'de, C: DeserializeContext> DeserializeSeed<'de> for ComponentIds<'_, C> {
    type Value = ColumnBatchType;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<ColumnBatchType, D::Error> {
        deserializer.deserialize_tuple(self.count as usize, self)
    }
}

impl<'de, C: DeserializeContext> Visitor<'de> for ComponentIds<'_, C> {
    type Value = ColumnBatchType;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{} component ids", self.count)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<ColumnBatchType, A::Error> {
        self.context.deserialize_component_ids(seq)
    }
}

struct Components<'a, C> {
    context: &'a mut C,
    entity_count: u32,
    component_count: u32,
    room: &'a mut usize,
    seen: &'a mut HashSet<u32>,
    handles: &'a mut Vec<Entity>,
    ty: ColumnBatchType,
}

impl<'de, C: Columns> DeserializeSeed<'de> for Components<'_, C> {
    type Value = ColumnBatch;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<ColumnBatch, D::Error> {
        let parts = (self.component_count as usize)
            .checked_add(1)
            .ok_or_else(|| reject(Rejection::TooManyComponents))?;
        deserializer.deserialize_tuple(parts, self)
    }
}

impl<'de, C: Columns> Visitor<'de> for Components<'_, C> {
    type Value = ColumnBatch;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the entities and components of {} entities",
            self.entity_count
        )
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<ColumnBatch, A::Error> {
        seq.next_element_seed(Entities {
            count: self.entity_count,
            seen: self.seen,
            out: self.handles,
        })?
        .ok_or_else(|| de::Error::invalid_length(0, &"the entities of an archetype"))?;
        let per_entity = SMALLEST_HANDLE - 1 + self.context.components_with_data();
        *self.room = (self.entity_count as usize)
            .checked_mul(per_entity)
            .and_then(|needed| self.room.checked_sub(needed))
            .ok_or_else(|| reject(Rejection::MoreEntitiesThanHeld))?;
        let mut batch = self.ty.into_batch(self.entity_count);
        self.context
            .deserialize_components(self.entity_count, seq, &mut batch)?;
        batch
            .build()
            .map_err(|_| reject(Rejection::IncompleteArchetype))
    }
}

struct Entities<'a> {
    count: u32,
    seen: &'a mut HashSet<u32>,
    out: &'a mut Vec<Entity>,
}

impl<'de> DeserializeSeed<'de> for Entities<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_tuple(self.count as usize, self)
    }
}

impl<'de> Visitor<'de> for Entities<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{} entities", self.count)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        self.out.reserve(self.count as usize);
        while let Some(entity) = seq.next_element::<Entity>()? {
            if entity.id() >= MAXIMUM_ENTITY_ID {
                return Err(reject(Rejection::IdTooLarge));
            }
            if !self.seen.insert(entity.id()) {
                return Err(reject(Rejection::EntityTwice));
            }
            self.out.push(entity);
        }
        if self.out.len() != self.count as usize {
            return Err(de::Error::invalid_length(self.out.len(), &self));
        }
        Ok(())
    }
}
