use std::f64::consts::TAU;

use glam::Vec3;
use hecs::{Entity, World};

use crate::components::Seconds;
use crate::note::Link;
use crate::stimuli::touch_sensor::TouchSensor;
use crate::stimuli::visual_input::badge_at;
use crate::tools::Tool;

pub const LASTS: Seconds = Seconds(3.5);
const BREATH: f64 = 1.6;
const BREATHS: f64 = 2.0;

pub fn flash(age: Option<Seconds>) -> f32 {
    age.map_or(0.0, breath)
}

fn breath(age: Seconds) -> f32 {
    let t = age.0;
    match (0.0..BREATH * BREATHS).contains(&t) {
        true => {
            let low = (-1.0f64).exp();
            let high = 1.0f64.exp();
            (((-(TAU * t / BREATH).cos()).exp() - low) / (high - low)) as f32
        }
        false => 0.0,
    }
}

#[derive(Default)]
pub struct EditHint {
    selected_at_press: Option<Entity>,
    pressed: Option<Pressed>,
}

#[derive(Clone, Copy)]
struct Pressed {
    element: Entity,
    at: Seconds,
}

impl EditHint {
    pub fn forget_world(&mut self) {
        *self = EditHint::default();
    }

    pub fn press(&mut self, selection: Option<Entity>) {
        self.selected_at_press = selection;
    }

    pub fn tap(
        &mut self,
        world: &World,
        picked: Option<Entity>,
        position: Option<Vec3>,
        tool: Tool,
        now: Seconds,
    ) -> bool {
        let badge = position
            .and_then(|position| badge_at(world, position))
            .map(|(picture, _)| picture);
        let tapped = badge.or(picked.filter(|&picked| acts_on_tap(world, picked)));
        let pressed_again =
            tapped.filter(|&tapped| tool == Tool::Edit && self.selected_at_press == Some(tapped));
        let running = self.pressed.is_some_and(|pressed| now - pressed.at < LASTS);
        if let Some(element) = pressed_again.filter(|_| !running) {
            self.pressed = Some(Pressed { element, at: now });
        }
        pressed_again.is_some()
    }

    pub fn dismiss(&mut self) {
        self.pressed = None;
    }

    pub fn shown(&self, world: &World, tool: Tool, now: Seconds) -> Option<Seconds> {
        let pressed = self.pressed.filter(|_| tool == Tool::Edit)?;
        let age = now - pressed.at;
        let fresh = age >= Seconds::ZERO && age < LASTS;
        (fresh && world.contains(pressed.element)).then_some(age)
    }
}

fn acts_on_tap(world: &World, entity: Entity) -> bool {
    world.satisfies::<&TouchSensor>(entity) || world.satisfies::<&Link>(entity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elements::Element;
    use crate::note;
    use crate::stimuli::visual_input::Badge;
    use crate::stimuli::Stimulus;

    fn sensor_and_neuron() -> (World, Entity, Entity) {
        let mut world = World::new();
        let sensor = Stimulus::TouchSensor.spawn(&mut world, Vec3::ZERO);
        let neuron = Element::ExcitatoryNeuron.spawn(&mut world, Vec3::X * 4.0);
        (world, sensor, neuron)
    }

    #[test]
    fn a_first_tap_on_a_sensor_only_selects_it() {
        let (world, sensor, neuron) = sensor_and_neuron();
        let mut hint = EditHint::default();
        hint.press(Some(neuron));
        hint.tap(&world, Some(sensor), None, Tool::Edit, Seconds(1.0));
        assert!(hint.shown(&world, Tool::Edit, Seconds(1.1)).is_none());
    }

    #[test]
    fn tapping_a_selected_sensor_while_editing_shows_the_hint() {
        let (world, sensor, _) = sensor_and_neuron();
        let mut hint = EditHint::default();
        hint.press(Some(sensor));
        hint.tap(&world, Some(sensor), None, Tool::Edit, Seconds(1.0));
        assert!(hint.shown(&world, Tool::Edit, Seconds(1.1)).is_some());
        assert!(hint.shown(&world, Tool::View, Seconds(1.1)).is_none());
        assert!(hint.shown(&world, Tool::Edit, Seconds(60.0)).is_none());
    }

    #[test]
    fn tapping_a_selected_neuron_shows_nothing() {
        let (world, _, neuron) = sensor_and_neuron();
        let mut hint = EditHint::default();
        hint.press(Some(neuron));
        hint.tap(&world, Some(neuron), None, Tool::Edit, Seconds(1.0));
        assert!(hint.shown(&world, Tool::Edit, Seconds(1.1)).is_none());
    }

    #[test]
    fn tapping_a_selected_link_while_editing_shows_the_hint() {
        let mut world = World::new();
        let link = note::spawn(&mut world, Vec3::ZERO);
        world
            .insert_one(
                link,
                Link {
                    example: "tutorial/2_leaks.neuronify".to_owned(),
                },
            )
            .unwrap();
        let mut hint = EditHint::default();
        hint.press(Some(link));
        hint.tap(&world, Some(link), None, Tool::Edit, Seconds(1.0));
        assert!(hint.shown(&world, Tool::Edit, Seconds(1.1)).is_some());
    }

    #[test]
    fn only_the_badge_of_a_selected_moving_picture_shows_the_hint() {
        let mut world = World::new();
        let picture = Stimulus::VisualInput.spawn(&mut world, Vec3::ZERO);
        let badge = Badge::Direction.on(Vec3::ZERO);
        let mut hint = EditHint::default();
        hint.press(Some(picture));
        let inside = Some(Vec3::ZERO);
        assert!(!hint.tap(&world, Some(picture), inside, Tool::Edit, Seconds(1.0)));
        assert!(hint.shown(&world, Tool::Edit, Seconds(1.1)).is_none());
        assert!(hint.tap(&world, None, Some(badge), Tool::Edit, Seconds(2.0)));
        assert!(hint.shown(&world, Tool::Edit, Seconds(2.1)).is_some());
    }

    #[test]
    fn pressing_again_while_the_hint_runs_keeps_it_going() {
        let (world, sensor, _) = sensor_and_neuron();
        let mut hint = EditHint::default();
        hint.press(Some(sensor));
        hint.tap(&world, Some(sensor), None, Tool::Edit, Seconds(1.0));
        hint.tap(&world, Some(sensor), None, Tool::Edit, Seconds(2.0));
        assert_eq!(
            hint.shown(&world, Tool::Edit, Seconds(2.5)),
            Some(Seconds(1.5))
        );
        hint.tap(&world, Some(sensor), None, Tool::Edit, Seconds(5.0));
        assert_eq!(
            hint.shown(&world, Tool::Edit, Seconds(5.5)),
            Some(Seconds(0.5))
        );
    }

    #[test]
    fn the_pulse_rises_and_settles_without_jumps() {
        let samples: Vec<f32> = (0..=700)
            .map(|step| flash(Some(Seconds(f64::from(step) * LASTS.0 / 700.0))))
            .collect();
        assert_eq!(samples[0], 0.0);
        assert!(samples[700] < 1e-3);
        assert!(samples.iter().all(|&strength| strength <= 1.0));
        assert!(samples.iter().any(|&strength| strength > 0.9));
        let largest_step = samples
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0, f32::max);
        assert!(largest_step < 0.03, "steps {largest_step}");
    }
}
