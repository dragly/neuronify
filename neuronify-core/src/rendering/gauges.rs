//! Gauges for how strongly adaptation acts on a neuron right now, and how ready it is to burst:
//! a ring around the soma that fills, in its own colour for each current.
//! They face the camera and cast no shadows.

use glam::{Quat, Vec3};
use visula::{
    CylinderGeometry, CylinderMaterial, Cylinders, Expression, InstanceBuffer, RenderData,
    Renderable, SphereGeometry, SphereMaterial, Spheres, Torus, TorusGeometry, TorusMaterial,
};

use crate::components::*;
use crate::constants::NODE_RADIUS;
use crate::rendering::colors::*;
use crate::rendering::gpu_types::{CylinderData, Sphere, TorusData};
use crate::rendering::lighting::shaded;
use crate::rendering::scene::Scene;
use hecs::Entity;

/// Adaptation conductance, in spikes' worth, at which the ring is about two thirds full.
const ADAPTATION_SCALE: f64 = 2.0;
/// How far the empty part of a gauge goes from the colour of the neuron towards the floor.
const TRACK_MIX: f32 = 0.7;
/// Gauges float this far towards the camera, above the tubes around the soma.
const LIFT: f32 = 0.5 * NODE_RADIUS;
const RING_RADIUS: f32 = 1.32 * NODE_RADIUS;
const RING_THICKNESS: f32 = 0.075 * NODE_RADIUS;
const RING_STEP: f32 = 0.22 * NODE_RADIUS;

pub struct GaugeRenderer {
    spheres: Spheres,
    sphere_buffer: InstanceBuffer<Sphere>,
    cylinders: Cylinders,
    cylinder_buffer: InstanceBuffer<CylinderData>,
    rings: Torus,
    ring_buffer: InstanceBuffer<TorusData>,
}

impl GaugeRenderer {
    pub fn new(application: &visula::Application) -> Result<Self, visula_core::ShaderError> {
        let sphere_buffer = InstanceBuffer::<Sphere>::new(&application.device);
        let sphere = sphere_buffer.instance();
        let spheres = Spheres::new(
            &application.rendering_descriptor(),
            &SphereGeometry {
                position: sphere.position,
                radius: sphere.radius,
                color: sphere.color,
            },
            &SphereMaterial {
                color: shaded(Expression::InputColor),
            },
        )?;

        let cylinder_buffer = InstanceBuffer::<CylinderData>::new(&application.device);
        let cylinder = cylinder_buffer.instance();
        let cylinders = Cylinders::new(
            &application.rendering_descriptor(),
            &CylinderGeometry {
                start: cylinder.start,
                end: cylinder.end,
                start_radius: cylinder.start_radius,
                end_radius: cylinder.end_radius,
                start_color: cylinder.start_color,
                end_color: cylinder.end_color,
            },
            &CylinderMaterial {
                color: shaded(Expression::InputColor),
            },
        )?;

        let ring_buffer = InstanceBuffer::<TorusData>::new(&application.device);
        let ring = ring_buffer.instance();
        let rings = Torus::new(
            &application.rendering_descriptor(),
            &TorusGeometry {
                position: ring.position,
                major_radius: ring.major_radius,
                minor_radius: ring.minor_radius,
                rotation: ring.rotation,
                color: ring.color,
            },
            &TorusMaterial {
                color: shaded(Expression::InputColor),
            },
        )?;

        Ok(Self {
            spheres,
            sphere_buffer,
            cylinders,
            cylinder_buffer,
            rings,
            ring_buffer,
        })
    }

    pub fn update(
        &mut self,
        application: &visula::Application,
        world: &hecs::World,
        palette: &Palette,
    ) {
        let camera = &application.camera_controller.current_transform;
        let gauges = collect_gauges(world, palette, camera.position(), camera.forward, camera.up);
        self.sphere_buffer
            .update(&application.device, &application.queue, &gauges.spheres);
        self.cylinder_buffer
            .update(&application.device, &application.queue, &gauges.cylinders);
        self.ring_buffer
            .update(&application.device, &application.queue, &gauges.rings);
    }

    /// There is no `render_shadow`, so gauges cast no shadows.
    pub fn render(&mut self, data: &mut RenderData) {
        self.spheres.render(data);
        self.cylinders.render(data);
        self.rings.render(data);
    }
}

fn adaptation_level(adaptation: &AdaptationCurrent) -> f32 {
    let scale = ADAPTATION_SCALE * adaptation.adaptation.max(Microsiemens(f64::MIN_POSITIVE));
    (1.0 - (-adaptation.conductance / scale).exp()) as f32
}

fn burst_readiness(burst: &BurstCurrent) -> f32 {
    1.0 - (burst.boost / burst.peak.max(Nanoamperes(f64::MIN_POSITIVE))).clamp(0.0, 1.0) as f32
}

fn plateau_readiness(plateau: &CalciumPlateau) -> f32 {
    plateau.available.clamp(0.0, 1.0) as f32
}

fn calcium_readiness(calcium: &LowThresholdCalcium) -> f32 {
    calcium.available.clamp(0.0, 1.0) as f32
}

fn levels(world: &hecs::World, neuron: Entity) -> Vec<(f32, Vec3)> {
    let adaptation = world
        .get::<&AdaptationCurrent>(neuron)
        .ok()
        .map(|adaptation| (adaptation_level(&adaptation), adaptation_gauge_color()));
    let burst = world
        .get::<&BurstCurrent>(neuron)
        .ok()
        .map(|burst| (burst_readiness(&burst), burst_gauge_color()));
    let plateau = world
        .get::<&CalciumPlateau>(neuron)
        .ok()
        .map(|plateau| (plateau_readiness(&plateau), burst_gauge_color()));
    let calcium = world
        .get::<&LowThresholdCalcium>(neuron)
        .ok()
        .map(|calcium| (calcium_readiness(&calcium), calcium_gauge_color()));
    adaptation
        .into_iter()
        .chain(burst)
        .chain(plateau)
        .chain(calcium)
        .collect()
}

fn ring_radius(index: usize) -> f32 {
    RING_RADIUS + RING_STEP * index as f32
}

fn collect_gauges(
    world: &hecs::World,
    palette: &Palette,
    eye: Vec3,
    forward: Vec3,
    view_up: Vec3,
) -> Scene {
    let screen_right = forward.cross(view_up).normalize();
    let mut gauges = Scene::default();
    for (entity, position) in world
        .query::<(Entity, &Position)>()
        .with::<&LeakyNeuron>()
        .iter()
    {
        let levels = levels(world, entity);
        if levels.is_empty() {
            continue;
        }
        let track = palette
            .soma(&neuron_type(world, entity), 0.0)
            .lerp(palette.floor, TRACK_MIX);
        let normal = (eye - position.position).normalize();
        let right = (screen_right - normal * screen_right.dot(normal)).normalize();
        let up = normal.cross(right);
        let center = position.position + normal * LIFT;
        let front = normal * 0.04;

        for (index, (level, color)) in levels.into_iter().enumerate() {
            let radius = ring_radius(index);
            gauges.rings.push(TorusData {
                position: center,
                major_radius: radius,
                rotation: Quat::from_rotation_arc(Vec3::Y, normal),
                color: track,
                minor_radius: RING_THICKNESS,
            });
            if level > 0.005 {
                let steps = (64.0 * level).ceil() as usize;
                let points: Vec<Vec3> = (0..=steps)
                    .map(|step| {
                        let angle = std::f32::consts::TAU * level * step as f32 / steps as f32;
                        center + front + (up * angle.cos() + right * angle.sin()) * radius
                    })
                    .collect();
                gauges.stroke(&points, 1.3 * RING_THICKNESS, color);
            }
        }
    }
    gauges
}

pub fn gauge_reach(world: &hecs::World, neuron: hecs::Entity) -> f32 {
    match levels(world, neuron).len() {
        0 => 0.0,
        rings => ring_radius(rings - 1) + RING_THICKNESS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn neuron(world: &mut hecs::World) -> hecs::Entity {
        world.spawn((
            Position {
                position: Vec3::ZERO,
            },
            LeakyNeuron::default(),
            NeuronType::Excitatory,
        ))
    }

    #[test]
    fn adaptation_and_bursting_each_get_a_ring_in_their_own_color() {
        let mut world = hecs::World::new();
        neuron(&mut world);
        let adaptive = neuron(&mut world);
        let adaptation = AdaptationCurrent {
            conductance: Microsiemens(0.02),
            ..Default::default()
        };
        world.insert_one(adaptive, adaptation).unwrap();
        let bursting = neuron(&mut world);
        world.insert_one(bursting, BurstCurrent::default()).unwrap();

        let gauges = collect_gauges(
            &world,
            &Theme::Dark.palette(),
            Vec3::new(0.0, 50.0, 0.0),
            Vec3::NEG_Y,
            Vec3::X,
        );
        assert_eq!(gauges.rings.len(), 2);
        for color in [adaptation_gauge_color(), burst_gauge_color()] {
            assert!(gauges
                .cylinders
                .iter()
                .any(|piece| piece.start_color == color));
        }
    }

    #[test]
    fn the_adaptation_gauge_fills_with_the_current() {
        let mut adaptation = AdaptationCurrent::default();
        assert_eq!(adaptation_level(&adaptation), 0.0);
        adaptation.conductance = 4.0 * adaptation.adaptation;
        assert!(adaptation_level(&adaptation) > 0.8);
    }

    #[test]
    fn burst_gauges_show_how_ready_a_burst_is() {
        let mut burst = BurstCurrent::default();
        assert_eq!(burst_readiness(&burst), 1.0);
        burst.boost = burst.peak;
        assert_eq!(burst_readiness(&burst), 0.0);

        let mut plateau = CalciumPlateau::default();
        assert_eq!(plateau_readiness(&plateau), 1.0);
        plateau.available = 0.25;
        assert_eq!(plateau_readiness(&plateau), 0.25);

        let mut calcium = LowThresholdCalcium::default();
        assert_eq!(calcium_readiness(&calcium), 1.0);
        calcium.available = 0.0;
        assert_eq!(calcium_readiness(&calcium), 0.0);
    }

    fn driven(element: crate::elements::Element) -> (hecs::World, Entity) {
        use crate::elements::spawn_connection;
        use crate::stimuli::Stimulus;

        let mut world = hecs::World::new();
        let neuron = element.spawn(&mut world, Vec3::ZERO);
        let source = Stimulus::CurrentSource.spawn(&mut world, Vec3::Z * -5.0);
        spawn_connection(&mut world, source, neuron);
        (world, neuron)
    }

    fn lowest_and_highest_level(element: crate::elements::Element) -> (f32, f32) {
        use crate::simulation::{step_simulation, Engine};
        use crate::Milliseconds;

        let (mut world, neuron) = driven(element);
        let mut engine = Engine::default();
        let mut time = Milliseconds::ZERO;
        let (mut lowest, mut highest) = (f32::INFINITY, f32::NEG_INFINITY);
        for _ in 0..200 {
            step_simulation(&mut world, &mut engine, &mut time, 20, None);
            for (level, _) in levels(&world, neuron) {
                lowest = lowest.min(level);
                highest = highest.max(level);
            }
        }
        (lowest, highest)
    }

    #[test]
    fn the_adaptation_gauge_fills_while_a_driven_neuron_runs() {
        let (_, highest) = lowest_and_highest_level(crate::elements::Element::AdaptiveNeuron);
        assert!(highest > 0.1, "{highest}");
    }

    #[test]
    fn burst_gauges_start_full_and_empty_while_a_driven_neuron_runs() {
        use crate::elements::Element;

        for element in [
            Element::BurstNeuron,
            Element::ThalamicNeuron,
            Element::DeprecatedBurstNeuron,
        ] {
            let (world, neuron) = driven(element);
            let resting: Vec<f32> = levels(&world, neuron)
                .into_iter()
                .map(|(level, _)| level)
                .collect();
            assert_eq!(resting, [1.0], "{element:?}");
            let (lowest, _) = lowest_and_highest_level(element);
            assert!(lowest < 0.5, "{element:?} {lowest}");
        }
    }
}
