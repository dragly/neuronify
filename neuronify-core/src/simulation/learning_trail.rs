use hecs::{CommandBuffer, Entity, World};
use neuronify_engine::units::Milliseconds;

use crate::components::*;

const CATCHES_UP: Milliseconds = Milliseconds(20.0);

/// Lets the trail of each learning synapse catch up with its strength.
pub fn update_learning_trails(world: &mut World, duration: Milliseconds) {
    let mut commands = CommandBuffer::new();
    for (entity, plasticity) in world
        .query_mut::<(Entity, &Plasticity)>()
        .without::<&LearningTrail>()
    {
        let relative = plasticity.relative();
        commands.insert_one(entity, LearningTrail { relative });
    }
    commands.run_on(world);
    let left = (-duration / CATCHES_UP).exp();
    for (plasticity, trail) in world.query_mut::<(&Plasticity, &mut LearningTrail)>() {
        let relative = plasticity.relative();
        trail.relative = relative + (trail.relative - relative) * left;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trail_starts_at_the_strength_and_follows_a_change_gradually() {
        let mut world = World::new();
        let synapse = world.spawn((Plasticity::starting_at(0.2),));
        update_learning_trails(&mut world, Milliseconds(1.0));
        let trail = |world: &World| world.get::<&LearningTrail>(synapse).unwrap().relative;
        assert_eq!(trail(&world), 0.2);
        world.get::<&mut Plasticity>(synapse).unwrap().weight = 0.4;
        update_learning_trails(&mut world, Milliseconds(1.0));
        assert!((0.2..0.25).contains(&trail(&world)));
        update_learning_trails(&mut world, Milliseconds(200.0));
        assert!((trail(&world) - 0.4).abs() < 0.01);
    }
}
