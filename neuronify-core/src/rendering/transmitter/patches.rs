use std::collections::HashMap;

use glam::Vec3;
use hecs::{Entity, World};

use crate::components::*;
use crate::rendering::gpu_types::Sphere;

pub const PARTICLES: usize = 16;
const HALF_LENGTH: f32 = 0.9;
const WIDEST_ANGLE: f32 = 1.45;
const FAINTEST: f32 = 0.05;
const ALONG_STEP: f64 = 0.754_877_666_246_692_7;
const AROUND_STEP: f64 = 0.569_840_290_998_053_3;

#[derive(Default)]
pub struct Patches(HashMap<Entity, Patch>);

#[derive(Default)]
struct Patch {
    spots: u32,
    particles: Vec<Bound>,
}

struct Bound {
    spot: u32,
    landed: Milliseconds,
    closing: Milliseconds,
    color: Vec3,
    radius: f32,
}

pub struct Arrival {
    pub site: Entity,
    pub time: Milliseconds,
    pub count: usize,
    pub closing: Milliseconds,
    pub color: Vec3,
    pub radius: f32,
}

pub struct Surface {
    centre: Vec3,
    radius: f32,
    arms: [Arm; 2],
}

#[derive(Clone, Copy)]
struct Arm {
    direction: Vec3,
    side: Vec3,
    length: f32,
    reach: f32,
    end_radius: f32,
}

struct Placed {
    arm: Arm,
    along: f32,
    angle: f32,
}

pub fn site(world: &World, synapse: Entity, connection: &Connection) -> Option<Entity> {
    (world.satisfies::<&ConductanceSynapse>(synapse)
        && neuron_type(world, connection.from) == NeuronType::Inhibitory
        && world.satisfies::<&Dendrite>(connection.to))
    .then_some(connection.to)
}

pub fn surface(world: &World, radii: &HashMap<Entity, f32>, site: Entity) -> Option<Surface> {
    let centre = world.get::<&Position>(site).ok()?.position;
    let radius = radii.get(&site).copied().unwrap_or_default();
    let arm = |end: Vec3, end_radius: f32| {
        let direction = (end - centre).normalize_or(Vec3::Z);
        let length = centre.distance(end);
        Arm {
            direction,
            side: Vec3::Y.cross(direction).normalize_or(Vec3::X),
            length,
            reach: length.min(HALF_LENGTH),
            end_radius,
        }
    };
    let arms: Vec<Arm> = world
        .query::<&Connection>()
        .with::<&Cable>()
        .iter()
        .filter_map(|cable| match (cable.from == site, cable.to == site) {
            (true, _) => Some(cable.to),
            (_, true) => Some(cable.from),
            _ => None,
        })
        .filter_map(|end| {
            let position = world.get::<&Position>(end).ok()?.position;
            Some(arm(position, radii.get(&end).copied().unwrap_or(radius)))
        })
        .collect();
    let opposite = |pair: &(usize, usize)| arms[pair.0].direction.dot(arms[pair.1].direction);
    let arms = match arms.as_slice() {
        [] => [
            arm(centre - Vec3::Z * HALF_LENGTH, radius),
            arm(centre + Vec3::Z * HALF_LENGTH, radius),
        ],
        [only] => [*only, *only],
        _ => {
            let (first, second) = (0..arms.len())
                .flat_map(|first| (first + 1..arms.len()).map(move |second| (first, second)))
                .min_by(|a, b| opposite(a).total_cmp(&opposite(b)))?;
            [arms[first], arms[second]]
        }
    };
    Some(Surface {
        centre,
        radius,
        arms,
    })
}

fn spread(spot: u32, step: f64) -> f32 {
    (2.0 * (0.5 + f64::from(spot) * step).fract() - 1.0) as f32
}

impl Surface {
    fn place(&self, spot: u32) -> Placed {
        let along = spread(spot, ALONG_STEP);
        let arm = self.arms[usize::from(along >= 0.0)];
        Placed {
            arm,
            along: along.abs() * arm.reach,
            angle: WIDEST_ANGLE * spread(spot, AROUND_STEP),
        }
    }

    fn point(&self, arm: &Arm, along: f32, angle: f32, height: f32) -> Vec3 {
        let around = Vec3::Y * angle.cos() + arm.side * angle.sin();
        self.centre + arm.direction * along + around * height
    }

    fn radius_at(&self, arm: &Arm, along: f32) -> f32 {
        let share = (along / arm.length.max(f32::EPSILON)).clamp(0.0, 1.0);
        self.radius + (arm.end_radius - self.radius) * share
    }

    pub fn spot(&self, spot: u32, radius: f32) -> Vec3 {
        let placed = self.place(spot);
        let height = self.radius_at(&placed.arm, placed.along) + radius;
        self.point(&placed.arm, placed.along, placed.angle, height)
    }

    pub fn toward(&self, from: Vec3, spot: u32, radius: f32, progress: f32) -> Vec3 {
        let placed = self.place(spot);
        let arm = placed.arm;
        let offset = from - self.centre;
        let along = offset.dot(arm.direction);
        let across = offset - arm.direction * along;
        let angle = across.dot(arm.side).atan2(across.dot(Vec3::Y));
        let eased = progress * (2.0 - progress);
        let lerp = |from: f32, to: f32| from + (to - from) * eased;
        let landed = self.radius_at(&arm, placed.along) + radius;
        self.point(
            &arm,
            lerp(along, placed.along),
            lerp(angle, placed.angle),
            lerp(across.length(), landed),
        )
    }
}

impl Bound {
    fn size(&self, now: Milliseconds) -> f32 {
        (-(now - self.landed) / (2.0 * self.closing)).exp() as f32
    }
}

impl Patches {
    pub fn next_spot(&self, site: Entity) -> u32 {
        self.0.get(&site).map_or(0, |patch| patch.spots)
    }

    pub fn land(&mut self, arrival: Arrival) {
        let patch = self.0.entry(arrival.site).or_default();
        for _ in 0..arrival.count {
            patch.particles.push(Bound {
                spot: patch.spots,
                landed: arrival.time,
                closing: arrival.closing,
                color: arrival.color,
                radius: arrival.radius,
            });
            patch.spots = patch.spots.wrapping_add(1);
        }
    }

    pub fn spheres(
        &mut self,
        world: &World,
        radii: &HashMap<Entity, f32>,
        now: Milliseconds,
    ) -> Vec<Sphere> {
        self.0.retain(|&site, patch| {
            patch
                .particles
                .retain(|bound| bound.landed <= now && bound.size(now) >= FAINTEST);
            world.contains(site) && !patch.particles.is_empty()
        });
        self.0
            .iter()
            .filter_map(|(&site, patch)| Some((surface(world, radii, site)?, patch)))
            .flat_map(|(surface, patch)| {
                patch.particles.iter().map(move |bound| {
                    let radius = bound.radius * bound.size(now);
                    Sphere {
                        position: surface.spot(bound.spot, radius),
                        color: bound.color,
                        radius,
                        _padding: Default::default(),
                    }
                })
            })
            .collect()
    }
}
