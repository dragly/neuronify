use crate::components::{Hertz, Seconds};
use crate::input::now;

const FPS_LOW_PASS_FACTOR: f64 = 0.05;
#[cfg(not(target_arch = "wasm32"))]
const TARGET_FRAME_TIME: Seconds = Seconds(0.016);
pub(crate) const LONGEST_STEPPED_FRAME: Seconds = Seconds(0.1);

pub struct FrameClock {
    last_frame: Seconds,
    fps: Hertz,
}

impl Default for FrameClock {
    fn default() -> FrameClock {
        FrameClock {
            last_frame: now(),
            fps: Hertz(60.0),
        }
    }
}

impl FrameClock {
    pub fn fps(&self) -> Hertz {
        self.fps
    }

    pub fn resume(&mut self) {
        self.last_frame = now();
    }

    pub fn tick(&mut self) -> Seconds {
        #[cfg(not(target_arch = "wasm32"))]
        self.wait_for_next_frame();
        let now = now();
        let elapsed = now - self.last_frame;
        let fps = 1.0 / elapsed.max(Seconds(1e-7));
        self.fps = (1.0 - FPS_LOW_PASS_FACTOR) * self.fps + FPS_LOW_PASS_FACTOR * fps;
        self.last_frame = now;
        elapsed
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn wait_for_next_frame(&self) {
        let remaining = TARGET_FRAME_TIME - (now() - self.last_frame);
        if remaining > Seconds::ZERO {
            std::thread::sleep(std::time::Duration::from_secs_f64(remaining.0));
        }
    }
}

pub fn stepped(elapsed: Seconds) -> Seconds {
    elapsed.clamp(Seconds::ZERO, LONGEST_STEPPED_FRAME)
}

#[derive(Default)]
pub struct StepClock {
    pending_steps: f64,
}

impl StepClock {
    pub fn steps(&mut self, elapsed: Seconds, steps_per_second: Hertz) -> u32 {
        let pending = self.pending_steps + stepped(elapsed) * steps_per_second;
        if !pending.is_finite() {
            return 0;
        }
        let steps = pending.floor();
        self.pending_steps = pending - steps;
        steps as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps_in_one_second(fps: u32, steps_per_second: f64) -> u32 {
        let mut clock = StepClock::default();
        (0..fps)
            .map(|_| clock.steps(Seconds(1.0 / fps as f64), Hertz(steps_per_second)))
            .sum()
    }

    #[test]
    fn steps_do_not_depend_on_the_frame_rate() {
        for fps in [30, 60, 120, 144] {
            let steps = steps_in_one_second(fps, 62.5);
            assert!((61..=62).contains(&steps), "{steps} steps at {fps} fps");
        }
    }

    #[test]
    fn fewer_steps_than_frames_skip_frames() {
        let mut clock = StepClock::default();
        let steps: Vec<u32> = (0..4)
            .map(|_| clock.steps(Seconds(1.0 / 64.0), Hertz(32.0)))
            .collect();
        assert_eq!(steps, [0, 1, 0, 1]);
    }

    #[test]
    fn a_long_pause_does_not_catch_up() {
        let mut clock = StepClock::default();
        assert_eq!(clock.steps(Seconds(10.0), Hertz(100.0)), 10);
    }

    #[test]
    fn a_rate_that_is_not_a_number_skips_the_frame_and_nothing_else() {
        let mut clock = StepClock::default();
        assert_eq!(clock.steps(Seconds(0.05), Hertz(f64::NAN)), 0);
        assert_eq!(clock.steps(Seconds(0.05), Hertz(f64::INFINITY)), 0);
        assert_eq!(clock.steps(Seconds(0.05), Hertz(100.0)), 5);
    }

    #[test]
    fn time_running_backwards_takes_no_steps() {
        let mut clock = StepClock::default();
        assert_eq!(clock.steps(Seconds(-1.0), Hertz(100.0)), 0);
        assert_eq!(clock.steps(Seconds(0.05), Hertz(100.0)), 5);
    }
}
