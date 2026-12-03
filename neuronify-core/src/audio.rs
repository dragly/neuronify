#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(target_arch = "wasm32")]
mod web;

use std::f32::consts::TAU;

use neuronify_engine::units::{Milliseconds, Seconds};

use crate::frame_clock::stepped;
use crate::measurement::loudspeaker::{Heard, Sound};

#[cfg(not(target_arch = "wasm32"))]
use native::Output;
#[cfg(target_arch = "wasm32")]
use web::Output;

const MAXIMUM_PLAYS_PER_FRAME: usize = 16;

pub fn synthesize(sound: Sound, sample_rate: f32) -> Vec<f32> {
    let duration = match sound {
        Sound::Click => 0.004,
        Sound::Pop => 0.08,
        Sound::Tone => 0.25,
        Sound::Drop => 0.14,
    };
    let length = (duration * sample_rate).ceil() as usize;
    let mut noise = 0x2545_f491_u32;
    let mut phase = 0.0_f32;
    (0..length)
        .map(|index| {
            let time = index as f32 / sample_rate;
            let progress = index as f32 / length as f32;
            let sample = match sound {
                Sound::Click => {
                    noise ^= noise << 13;
                    noise ^= noise >> 17;
                    noise ^= noise << 5;
                    let white = noise as f32 / u32::MAX as f32 * 2.0 - 1.0;
                    0.8 * white * (-5.0 * progress).exp()
                }
                Sound::Pop => {
                    phase +=
                        TAU * 420.0 * (90.0_f32 / 420.0).powf(progress.min(0.75)) / sample_rate;
                    0.6 * phase.sin() * (-6.0 * progress).exp()
                }
                Sound::Tone => {
                    let attack = (time / 0.005).min(1.0);
                    0.4 * (TAU * 880.0 * time).sin() * attack * (-5.0 * progress).exp()
                }
                Sound::Drop => {
                    phase += TAU * 1400.0 * (500.0_f32 / 1400.0).powf(progress) / sample_rate;
                    0.5 * phase.sin() * (-5.0 * progress).exp()
                }
            };
            sample * (1.0 - progress).min(1.0).powf(0.25)
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    pub sound: Sound,
    pub volume: f32,
    pub delay: Seconds,
}

pub fn schedule(
    heard: Vec<Heard>,
    start: Milliseconds,
    end: Milliseconds,
    elapsed: Seconds,
) -> Vec<Play> {
    heard
        .into_iter()
        .map(|heard| {
            let span = (end - start).max(Milliseconds(f64::EPSILON));
            let progress = ((heard.time - start) / span).clamp(0.0, 1.0);
            Play {
                sound: heard.sound,
                volume: heard.volume,
                delay: progress * stepped(elapsed),
            }
        })
        .collect()
}

#[derive(Default)]
pub enum Speakers {
    #[default]
    Unopened,
    Silent,
    Playing(Output),
}

impl Speakers {
    fn open(&mut self) {
        if let Speakers::Unopened = self {
            *self = match Output::open() {
                Some(output) => Speakers::Playing(output),
                None => Speakers::Silent,
            };
        }
    }

    pub fn unlock(&mut self, needed: bool) {
        if needed || cfg!(target_arch = "wasm32") {
            self.open();
        }
        if let Speakers::Playing(output) = self {
            output.unlock();
        }
    }

    pub fn play(&mut self, plays: &[Play]) {
        if plays.is_empty() {
            return;
        }
        self.open();
        let Speakers::Playing(output) = self else {
            return;
        };
        for play in plays.iter().take(MAXIMUM_PLAYS_PER_FRAME) {
            output.play(play.sound, play.volume, play.delay);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(sound: Sound, volume: f32, time: Milliseconds) -> Heard {
        Heard {
            sound,
            volume,
            time,
        }
    }

    #[test]
    fn every_sound_is_short_quiet_enough_and_ends_in_silence() {
        for sound in Sound::ALL {
            let samples = synthesize(sound, 48_000.0);
            assert!(!samples.is_empty(), "{sound:?}");
            assert!(samples.len() <= 48_000 / 3, "{sound:?}");
            assert!(
                samples.iter().all(|sample| sample.abs() <= 1.0),
                "{sound:?}"
            );
            assert!(samples.last().unwrap().abs() < 0.05, "{sound:?}");
            let loudest = samples
                .iter()
                .fold(0.0_f32, |loudest, s| loudest.max(s.abs()));
            assert!(loudest > 0.1, "{sound:?} is silent");
        }
    }

    #[test]
    fn spikes_in_a_frame_play_spread_over_the_frame() {
        let heard = vec![
            heard(Sound::Click, 1.0, Milliseconds(1000.0)),
            heard(Sound::Pop, 0.5, Milliseconds(1050.0)),
        ];
        let plays = schedule(
            heard,
            Milliseconds(1000.0),
            Milliseconds(1100.0),
            Seconds(0.02),
        );
        assert_eq!(
            plays[0],
            Play {
                sound: Sound::Click,
                volume: 1.0,
                delay: Seconds::ZERO
            }
        );
        assert_eq!(plays[1].sound, Sound::Pop);
        assert!((plays[1].delay - Seconds(0.01)).abs() < Seconds(1e-9));
    }

    #[test]
    fn sounds_after_a_stall_play_within_the_steps_that_caught_up() {
        let heard = vec![
            heard(Sound::Click, 1.0, Milliseconds(1000.0)),
            heard(Sound::Pop, 0.5, Milliseconds(1100.0)),
        ];
        let plays = schedule(
            heard,
            Milliseconds(1000.0),
            Milliseconds(1100.0),
            Seconds(5.0),
        );
        assert_eq!(plays[0].delay, Seconds::ZERO);
        assert_eq!(plays[1].delay, crate::frame_clock::LONGEST_STEPPED_FRAME);
    }

    #[test]
    fn sounds_are_the_same_every_time() {
        for sound in Sound::ALL {
            assert_eq!(synthesize(sound, 44_100.0), synthesize(sound, 44_100.0));
        }
    }
}
