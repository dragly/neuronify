use std::f32::consts::PI;

use glam::Vec3;
use hecs::World;

use crate::arena::{LightSensor, Wheel};
use crate::components::{Hertz, NeuronType, Position};
use crate::constants::NODE_RADIUS;
use crate::rendering::colors::{speaker_color, Palette};
use crate::rendering::scene::Scene;
use crate::rendering::shapes::{
    generator_color, glyph_color, pad, FLASH_BRIGHTNESS, GLYPH_HEIGHT, SCREEN_RIGHT, SCREEN_UP,
};
use crate::stimuli::GeneratorDynamics;

const EYE_STEPS: usize = 12;
const WHEEL_SPOKES: usize = 4;
const WHEEL_RIM_STEPS: usize = 24;
const WHEEL_RADIUS_IN_BODY_LENGTHS: f32 = 0.1;
const WHEEL_GLOW_RATE: Hertz = Hertz(80.0);
const WHEEL_GLOW: f32 = 0.45;

pub fn shapes(world: &World, palette: &Palette, scene: &mut Scene) {
    light_sensors(world, palette, scene);
    wheels(world, palette, scene);
}

fn glyph_point(center: Vec3, x: f32, y: f32) -> Vec3 {
    center + Vec3::Y * GLYPH_HEIGHT + (SCREEN_RIGHT * x + SCREEN_UP * y) * 0.85 * NODE_RADIUS
}

fn light_sensors(world: &World, palette: &Palette, scene: &mut Scene) {
    for (dynamics, position) in world
        .query::<(&GeneratorDynamics, &Position)>()
        .with::<&LightSensor>()
        .iter()
    {
        let center = position.position;
        pad(
            scene,
            center,
            generator_color(dynamics, NeuronType::Excitatory, palette),
        );
        let lid = |sign: f32| -> Vec<Vec3> {
            (0..=EYE_STEPS)
                .map(|step| {
                    let x = 2.0 * step as f32 / EYE_STEPS as f32 - 1.0;
                    glyph_point(center, 0.62 * x, sign * 0.34 * (1.0 - x * x))
                })
                .collect()
        };
        scene.stroke(&lid(1.0), 0.07 * NODE_RADIUS, glyph_color());
        scene.stroke(&lid(-1.0), 0.07 * NODE_RADIUS, glyph_color());
        let pupil: Vec<Vec3> = (0..=EYE_STEPS)
            .map(|step| {
                let angle = 2.0 * PI * step as f32 / EYE_STEPS as f32;
                glyph_point(center, 0.14 * angle.cos(), 0.14 * angle.sin())
            })
            .collect();
        scene.stroke(&pupil, 0.07 * NODE_RADIUS, glyph_color());
    }
}

fn wheels(world: &World, palette: &Palette, scene: &mut Scene) {
    for (wheel, position) in world.query::<(&Wheel, &Position)>().iter() {
        let center = position.position;
        let glow = WHEEL_GLOW * (wheel.rate / WHEEL_GLOW_RATE).min(1.0) as f32;
        pad(
            scene,
            center,
            speaker_color().lerp(palette.flash * FLASH_BRIGHTNESS, glow),
        );
        let rim: Vec<Vec3> = (0..=WHEEL_RIM_STEPS)
            .map(|step| {
                let angle = 2.0 * PI * step as f32 / WHEEL_RIM_STEPS as f32;
                glyph_point(center, 0.5 * angle.cos(), 0.5 * angle.sin())
            })
            .collect();
        scene.stroke(&rim, 0.07 * NODE_RADIUS, glyph_color());
        let spin = wheel.turned / WHEEL_RADIUS_IN_BODY_LENGTHS;
        for spoke in 0..WHEEL_SPOKES {
            let angle = spin + PI * spoke as f32 / WHEEL_SPOKES as f32;
            let (y, x) = angle.sin_cos();
            scene.stroke(
                &[
                    glyph_point(center, -0.5 * x, -0.5 * y),
                    glyph_point(center, 0.5 * x, 0.5 * y),
                ],
                0.06 * NODE_RADIUS,
                glyph_color(),
            );
        }
    }
}
