use visula::winit::dpi::PhysicalPosition;
use visula::winit::event::{Touch, TouchPhase};

use crate::components::Seconds;

const TAP_SLOP: f64 = 8.0;
const DOUBLE_TAP_SLOP: f64 = 40.0;
const DOUBLE_TAP_DELAY: Seconds = Seconds(0.3);
const SECOND_FINGER_DELAY: Seconds = Seconds(0.12);
pub const HOLD: Seconds = Seconds(0.33);
pub const DWELL: Seconds = Seconds(0.45);
pub const TOUCH_REACH: f64 = 14.0;

#[cfg(not(target_arch = "wasm32"))]
pub fn now() -> Seconds {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    Seconds(
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_secs_f64(),
    )
}

#[cfg(target_arch = "wasm32")]
pub fn now() -> Seconds {
    web_sys::window()
        .and_then(|window| window.performance())
        .map_or(Seconds::ZERO, |performance| {
            crate::components::Milliseconds(performance.now()).to_seconds()
        })
}

fn distance(a: PhysicalPosition<f64>, b: PhysicalPosition<f64>) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

pub fn midpoint([a, b]: [PhysicalPosition<f64>; 2]) -> PhysicalPosition<f64> {
    PhysicalPosition::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Mouse {
    pub position: Option<PhysicalPosition<f64>>,
    press: Option<Press>,
}

#[derive(Clone, Copy, Debug)]
enum Press {
    Still {
        start: PhysicalPosition<f64>,
        since: Seconds,
    },
    Held {
        start: PhysicalPosition<f64>,
    },
    Moved,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PendingHold {
    pub start: PhysicalPosition<f64>,
    pub held_for: Seconds,
}

impl Mouse {
    pub fn press(&mut self, now: Seconds) {
        self.press = Some(match self.position {
            Some(start) => Press::Still { start, since: now },
            None => Press::Moved,
        });
    }

    pub fn release(&mut self) -> bool {
        match self.press.take() {
            Some(Press::Still { .. }) => true,
            Some(Press::Held { .. } | Press::Moved) | None => false,
        }
    }

    pub fn left_down(&self) -> bool {
        self.press.is_some()
    }

    pub fn take_hold(&mut self, now: Seconds) -> Option<PhysicalPosition<f64>> {
        match self.press {
            Some(Press::Still { start, since }) if now - since >= HOLD => {
                self.press = Some(Press::Held { start });
                self.position
            }
            Some(Press::Still { .. } | Press::Held { .. } | Press::Moved) | None => None,
        }
    }

    pub fn pending_hold(&self, now: Seconds) -> Option<PendingHold> {
        match self.press {
            Some(Press::Still { start, since }) => Some(PendingHold {
                start,
                held_for: now - since,
            }),
            Some(Press::Held { .. } | Press::Moved) | None => None,
        }
    }

    pub fn move_to(&mut self, position: PhysicalPosition<f64>, scale_factor: f64) {
        self.position = Some(position);
        if let Some(Press::Still { start, .. } | Press::Held { start }) = self.press {
            if distance(start, position) > TAP_SLOP * scale_factor {
                self.press = Some(Press::Moved);
            }
        }
    }

    pub fn cancel(&mut self) {
        self.press = None;
    }

    pub fn has_held(&self) -> bool {
        matches!(self.press, Some(Press::Held { .. }))
    }

    pub fn moved_while_pressed(&self) -> bool {
        matches!(self.press, Some(Press::Moved))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TouchGesture {
    Press(PhysicalPosition<f64>),
    Drag(PhysicalPosition<f64>),
    Stroke {
        start: PhysicalPosition<f64>,
        current: PhysicalPosition<f64>,
    },
    Release,
    Tap(PhysicalPosition<f64>),
    Cancel,
    Pinch {
        previous: [PhysicalPosition<f64>; 2],
        current: [PhysicalPosition<f64>; 2],
    },
    PinchEnded,
    Zoom {
        anchor: PhysicalPosition<f64>,
        previous: PhysicalPosition<f64>,
        current: PhysicalPosition<f64>,
    },
    None,
}

#[derive(Clone, Copy, Debug)]
enum Stroke {
    Still {
        start: PhysicalPosition<f64>,
        since: Seconds,
        second_tap: bool,
    },
    Zoom {
        anchor: PhysicalPosition<f64>,
        last: PhysicalPosition<f64>,
    },
}

#[derive(Debug, Default)]
pub struct Touches {
    fingers: Vec<(u64, PhysicalPosition<f64>)>,
    pinched: bool,
    waiting: Option<(PhysicalPosition<f64>, Seconds)>,
    stroke: Option<Stroke>,
    last_tap: Option<(PhysicalPosition<f64>, Seconds)>,
}

impl Touches {
    pub fn update(
        &mut self,
        touch: &Touch,
        now: Seconds,
        wait: bool,
        scale_factor: f64,
    ) -> TouchGesture {
        let index = self.fingers.iter().position(|(id, _)| *id == touch.id);
        match (touch.phase, index) {
            (TouchPhase::Started, None) => {
                self.fingers.push((touch.id, touch.location));
                match self.fingers.len() {
                    1 => {
                        let second_tap = self.last_tap.take().is_some_and(|(tap, at)| {
                            now - at <= DOUBLE_TAP_DELAY
                                && distance(tap, touch.location) <= DOUBLE_TAP_SLOP * scale_factor
                        });
                        self.stroke = Some(Stroke::Still {
                            start: touch.location,
                            since: now,
                            second_tap,
                        });
                        if wait {
                            self.waiting = Some((touch.location, now));
                            TouchGesture::None
                        } else {
                            TouchGesture::Press(touch.location)
                        }
                    }
                    2 => {
                        self.pinched = true;
                        self.stroke = None;
                        match self.waiting.take() {
                            Some(_) => TouchGesture::None,
                            None => TouchGesture::Cancel,
                        }
                    }
                    _ => TouchGesture::None,
                }
            }
            (TouchPhase::Started, Some(_)) => TouchGesture::None,
            (TouchPhase::Moved, Some(index)) => {
                let previous = self.pinch_points();
                self.fingers[index].1 = touch.location;
                match (previous, self.pinch_points()) {
                    (Some(previous), Some(current)) if index < 2 => {
                        TouchGesture::Pinch { previous, current }
                    }
                    _ if self.pinched => TouchGesture::None,
                    _ => self.move_stroke(touch.location, now, scale_factor),
                }
            }
            (TouchPhase::Ended | TouchPhase::Cancelled, Some(index)) => {
                let pinch_ended = self.pinched && self.fingers.len() == 2;
                self.fingers.remove(index);
                let released = self.fingers.is_empty() && !self.pinched;
                if self.fingers.is_empty() {
                    self.pinched = false;
                }
                match (self.stroke.take(), touch.phase) {
                    (Some(Stroke::Zoom { .. }), _) => return TouchGesture::None,
                    (Some(Stroke::Still { start, since, .. }), TouchPhase::Ended)
                        if now - since < HOLD =>
                    {
                        self.last_tap = Some((start, now));
                    }
                    _ => {}
                }
                match (released, touch.phase, self.waiting.take()) {
                    (false, TouchPhase::Ended, _) if pinch_ended => TouchGesture::PinchEnded,
                    (false, _, _) | (true, TouchPhase::Cancelled, Some(_)) => TouchGesture::None,
                    (true, TouchPhase::Cancelled, None) => TouchGesture::Cancel,
                    (true, _, Some((start, _))) => TouchGesture::Tap(start),
                    (true, _, None) => TouchGesture::Release,
                }
            }
            (_, None) => TouchGesture::None,
        }
    }

    pub fn poll(&mut self, now: Seconds) -> TouchGesture {
        let delay = match self.stroke {
            Some(Stroke::Still {
                second_tap: true, ..
            }) => HOLD,
            _ => SECOND_FINGER_DELAY,
        };
        match self.waiting {
            Some((start, since)) if now - since >= delay => {
                self.waiting = None;
                TouchGesture::Press(start)
            }
            _ => TouchGesture::None,
        }
    }

    pub fn may_double_tap(&self, now: Seconds) -> bool {
        match self.stroke {
            Some(Stroke::Zoom { .. }) => true,
            Some(Stroke::Still {
                second_tap: true,
                since,
                ..
            }) => now - since < HOLD,
            _ => self
                .last_tap
                .is_some_and(|(_, at)| now - at <= DOUBLE_TAP_DELAY),
        }
    }

    pub fn forget_tap(&mut self) {
        self.last_tap = None;
    }

    pub fn forget_fingers(&mut self) {
        *self = Touches {
            last_tap: self.last_tap,
            ..Touches::default()
        };
    }

    fn move_stroke(
        &mut self,
        location: PhysicalPosition<f64>,
        now: Seconds,
        scale_factor: f64,
    ) -> TouchGesture {
        let near = |start| distance(start, location) <= TAP_SLOP * scale_factor;
        match self.stroke {
            Some(Stroke::Zoom { anchor, last }) => {
                self.stroke = Some(Stroke::Zoom {
                    anchor,
                    last: location,
                });
                TouchGesture::Zoom {
                    anchor,
                    previous: last,
                    current: location,
                }
            }
            Some(Stroke::Still { start, .. }) if near(start) => self.drag(location),
            Some(Stroke::Still {
                since,
                second_tap: true,
                ..
            }) if now - since < HOLD => {
                self.waiting = None;
                self.stroke = Some(Stroke::Zoom {
                    anchor: location,
                    last: location,
                });
                TouchGesture::Cancel
            }
            _ => {
                self.stroke = None;
                match self.waiting.take() {
                    Some((start, _)) => TouchGesture::Stroke {
                        start,
                        current: location,
                    },
                    None => self.drag(location),
                }
            }
        }
    }

    fn drag(&self, location: PhysicalPosition<f64>) -> TouchGesture {
        match self.waiting {
            Some(_) => TouchGesture::None,
            None => TouchGesture::Drag(location),
        }
    }

    fn pinch_points(&self) -> Option<[PhysicalPosition<f64>; 2]> {
        match self.fingers.as_slice() {
            [(_, a), (_, b), ..] => Some([*a, *b]),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use visula::winit::event::DeviceId;

    const NOW: Seconds = Seconds::ZERO;

    #[test]
    fn the_clock_never_runs_backwards() {
        let mut last = now();
        for _ in 0..1000 {
            let next = now();
            assert!(next >= last);
            last = next;
        }
    }

    fn touch(id: u64, phase: TouchPhase, x: f64, y: f64) -> Touch {
        Touch {
            device_id: DeviceId::dummy(),
            phase,
            location: PhysicalPosition::new(x, y),
            force: None,
            id,
        }
    }

    fn at(x: f64, y: f64) -> PhysicalPosition<f64> {
        PhysicalPosition::new(x, y)
    }

    #[test]
    fn a_press_counts_as_moved_once_it_leaves_the_tap_slop() {
        let mut mouse = Mouse::default();
        mouse.move_to(at(10.0, 10.0), 2.0);
        mouse.press(NOW);
        mouse.move_to(at(10.0 + TAP_SLOP, 10.0), 2.0);
        assert!(!mouse.moved_while_pressed());
        mouse.move_to(at(10.0 + 3.0 * TAP_SLOP, 10.0), 2.0);
        assert!(mouse.moved_while_pressed());
        mouse.move_to(at(10.0, 10.0), 2.0);
        assert!(mouse.moved_while_pressed());
        mouse.release();
        assert!(!mouse.moved_while_pressed());
    }

    #[test]
    fn one_finger_acts_like_the_left_mouse_button() {
        let mut touches = Touches::default();
        assert_eq!(
            touches.update(&touch(1, TouchPhase::Started, 10.0, 20.0), NOW, false, 1.0),
            TouchGesture::Press(at(10.0, 20.0))
        );
        assert_eq!(
            touches.update(&touch(1, TouchPhase::Moved, 15.0, 25.0), NOW, false, 1.0),
            TouchGesture::Drag(at(15.0, 25.0))
        );
        assert_eq!(
            touches.update(&touch(1, TouchPhase::Ended, 15.0, 25.0), NOW, false, 1.0),
            TouchGesture::Release
        );
    }

    #[test]
    fn second_finger_turns_a_drag_into_a_pinch() {
        let mut touches = Touches::default();
        touches.update(&touch(1, TouchPhase::Started, 10.0, 10.0), NOW, false, 1.0);
        assert_eq!(
            touches.update(&touch(2, TouchPhase::Started, 30.0, 10.0), NOW, false, 1.0),
            TouchGesture::Cancel
        );
        assert_eq!(
            touches.update(&touch(2, TouchPhase::Moved, 50.0, 10.0), NOW, false, 1.0),
            TouchGesture::Pinch {
                previous: [at(10.0, 10.0), at(30.0, 10.0)],
                current: [at(10.0, 10.0), at(50.0, 10.0)],
            }
        );
    }

    #[test]
    fn a_pinch_ends_when_a_finger_lifts_and_the_finger_left_does_nothing() {
        let mut touches = Touches::default();
        touches.update(&touch(1, TouchPhase::Started, 10.0, 10.0), NOW, false, 1.0);
        touches.update(&touch(2, TouchPhase::Started, 30.0, 10.0), NOW, false, 1.0);
        assert_eq!(
            touches.update(&touch(1, TouchPhase::Ended, 10.0, 10.0), NOW, false, 1.0),
            TouchGesture::PinchEnded
        );
        assert_eq!(
            touches.update(&touch(2, TouchPhase::Moved, 60.0, 10.0), NOW, false, 1.0),
            TouchGesture::None
        );
        assert_eq!(
            touches.update(&touch(2, TouchPhase::Ended, 60.0, 10.0), NOW, false, 1.0),
            TouchGesture::None
        );
    }

    #[test]
    fn touch_after_a_pinch_presses_again() {
        let mut touches = Touches::default();
        touches.update(&touch(1, TouchPhase::Started, 10.0, 10.0), NOW, false, 1.0);
        touches.update(&touch(2, TouchPhase::Started, 30.0, 10.0), NOW, false, 1.0);
        touches.update(&touch(1, TouchPhase::Ended, 10.0, 10.0), NOW, false, 1.0);
        touches.update(&touch(2, TouchPhase::Ended, 30.0, 10.0), NOW, false, 1.0);
        assert_eq!(
            touches.update(&touch(3, TouchPhase::Started, 5.0, 5.0), NOW, false, 1.0),
            TouchGesture::Press(at(5.0, 5.0))
        );
    }

    #[test]
    fn third_finger_is_ignored() {
        let mut touches = Touches::default();
        touches.update(&touch(1, TouchPhase::Started, 0.0, 0.0), NOW, false, 1.0);
        touches.update(&touch(2, TouchPhase::Started, 10.0, 0.0), NOW, false, 1.0);
        assert_eq!(
            touches.update(&touch(3, TouchPhase::Started, 20.0, 0.0), NOW, false, 1.0),
            TouchGesture::None
        );
        assert_eq!(
            touches.update(&touch(3, TouchPhase::Moved, 25.0, 0.0), NOW, false, 1.0),
            TouchGesture::None
        );
    }

    #[test]
    fn unknown_fingers_are_ignored() {
        let mut touches = Touches::default();
        assert_eq!(
            touches.update(&touch(7, TouchPhase::Moved, 1.0, 1.0), NOW, false, 1.0),
            TouchGesture::None
        );
        assert_eq!(
            touches.update(&touch(7, TouchPhase::Ended, 1.0, 1.0), NOW, false, 1.0),
            TouchGesture::None
        );
    }

    #[test]
    fn cancelled_touch_cancels() {
        let mut touches = Touches::default();
        touches.update(&touch(1, TouchPhase::Started, 0.0, 0.0), NOW, false, 1.0);
        assert_eq!(
            touches.update(&touch(1, TouchPhase::Cancelled, 0.0, 0.0), NOW, false, 1.0),
            TouchGesture::Cancel
        );
    }

    #[test]
    fn while_editing_a_press_waits_for_a_second_finger() {
        let mut touches = Touches::default();
        assert_eq!(
            touches.update(&touch(1, TouchPhase::Started, 10.0, 10.0), NOW, true, 1.0),
            TouchGesture::None
        );
        assert_eq!(
            touches.update(
                &touch(1, TouchPhase::Moved, 12.0, 10.0),
                Seconds(0.02),
                true,
                1.0
            ),
            TouchGesture::None
        );
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Started, 30.0, 10.0),
                Seconds(0.05),
                true,
                1.0
            ),
            TouchGesture::None
        );
        assert_eq!(touches.poll(Seconds(1.0)), TouchGesture::None);
        assert!(matches!(
            touches.update(
                &touch(2, TouchPhase::Moved, 50.0, 10.0),
                Seconds(1.0),
                true,
                1.0
            ),
            TouchGesture::Pinch { .. }
        ));
    }

    #[test]
    fn a_quick_swipe_while_waiting_is_a_stroke_from_where_it_started() {
        let mut touches = Touches::default();
        touches.update(&touch(1, TouchPhase::Started, 10.0, 10.0), NOW, true, 1.0);
        assert_eq!(
            touches.update(
                &touch(1, TouchPhase::Moved, 40.0, 10.0),
                Seconds(0.03),
                true,
                1.0
            ),
            TouchGesture::Stroke {
                start: at(10.0, 10.0),
                current: at(40.0, 10.0)
            }
        );
        assert_eq!(
            touches.update(
                &touch(1, TouchPhase::Moved, 60.0, 10.0),
                Seconds(0.05),
                true,
                1.0
            ),
            TouchGesture::Drag(at(60.0, 10.0))
        );
        assert_eq!(
            touches.update(
                &touch(1, TouchPhase::Ended, 60.0, 10.0),
                Seconds(0.08),
                true,
                1.0
            ),
            TouchGesture::Release
        );
    }

    #[test]
    fn a_waiting_press_goes_through_after_the_delay() {
        let mut touches = Touches::default();
        touches.update(&touch(1, TouchPhase::Started, 10.0, 10.0), NOW, true, 1.0);
        assert_eq!(touches.poll(Seconds(0.05)), TouchGesture::None);
        assert_eq!(
            touches.poll(Seconds(0.2)),
            TouchGesture::Press(at(10.0, 10.0))
        );
        assert_eq!(touches.poll(Seconds(0.3)), TouchGesture::None);
        assert_eq!(
            touches.update(
                &touch(1, TouchPhase::Moved, 20.0, 10.0),
                Seconds(0.3),
                true,
                1.0
            ),
            TouchGesture::Drag(at(20.0, 10.0))
        );
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Started, 40.0, 10.0),
                Seconds(0.4),
                true,
                1.0
            ),
            TouchGesture::Cancel
        );
    }

    #[test]
    fn a_quick_touch_while_waiting_is_a_tap() {
        let mut touches = Touches::default();
        touches.update(&touch(1, TouchPhase::Started, 10.0, 10.0), NOW, true, 1.0);
        assert_eq!(
            touches.update(
                &touch(1, TouchPhase::Ended, 11.0, 10.0),
                Seconds(0.05),
                true,
                1.0
            ),
            TouchGesture::Tap(at(10.0, 10.0))
        );
        assert_eq!(touches.poll(Seconds(1.0)), TouchGesture::None);
    }

    fn tapped_at(x: f64, y: f64, wait: bool) -> Touches {
        let mut touches = Touches::default();
        touches.update(&touch(1, TouchPhase::Started, x, y), NOW, wait, 1.0);
        touches.update(&touch(1, TouchPhase::Ended, x, y), Seconds(0.1), wait, 1.0);
        touches
    }

    #[test]
    fn dragging_the_second_tap_of_a_double_tap_zooms() {
        let mut touches = tapped_at(10.0, 10.0, false);
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Started, 12.0, 10.0),
                Seconds(0.3),
                false,
                1.0
            ),
            TouchGesture::Press(at(12.0, 10.0))
        );
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Moved, 12.0, 15.0),
                Seconds(0.32),
                false,
                1.0
            ),
            TouchGesture::Drag(at(12.0, 15.0))
        );
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Moved, 12.0, 30.0),
                Seconds(0.35),
                false,
                1.0
            ),
            TouchGesture::Cancel
        );
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Moved, 12.0, 50.0),
                Seconds(0.4),
                false,
                1.0
            ),
            TouchGesture::Zoom {
                anchor: at(12.0, 30.0),
                previous: at(12.0, 30.0),
                current: at(12.0, 50.0),
            }
        );
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Moved, 12.0, 40.0),
                Seconds(0.45),
                false,
                1.0
            ),
            TouchGesture::Zoom {
                anchor: at(12.0, 30.0),
                previous: at(12.0, 50.0),
                current: at(12.0, 40.0),
            }
        );
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Ended, 12.0, 40.0),
                Seconds(0.5),
                false,
                1.0
            ),
            TouchGesture::None
        );
    }

    #[test]
    fn while_editing_the_second_tap_waits_until_it_zooms() {
        let mut touches = tapped_at(10.0, 10.0, true);
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Started, 10.0, 10.0),
                Seconds(0.3),
                true,
                1.0
            ),
            TouchGesture::None
        );
        assert_eq!(touches.poll(Seconds(0.5)), TouchGesture::None);
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Moved, 10.0, 30.0),
                Seconds(0.5),
                true,
                1.0
            ),
            TouchGesture::Cancel
        );
        assert!(matches!(
            touches.update(
                &touch(2, TouchPhase::Moved, 10.0, 50.0),
                Seconds(0.55),
                true,
                1.0
            ),
            TouchGesture::Zoom { .. }
        ));
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Ended, 10.0, 50.0),
                Seconds(0.6),
                true,
                1.0
            ),
            TouchGesture::None
        );
        assert_eq!(touches.poll(Seconds(1.0)), TouchGesture::None);
    }

    #[test]
    fn a_double_tap_without_dragging_is_two_taps() {
        let mut touches = tapped_at(10.0, 10.0, true);
        touches.update(
            &touch(2, TouchPhase::Started, 10.0, 10.0),
            Seconds(0.3),
            true,
            1.0,
        );
        assert_eq!(touches.poll(Seconds(0.5)), TouchGesture::None);
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Ended, 10.0, 10.0),
                Seconds(0.5),
                true,
                1.0
            ),
            TouchGesture::Tap(at(10.0, 10.0))
        );
    }

    #[test]
    fn holding_the_second_tap_still_ends_the_double_tap() {
        let mut touches = tapped_at(10.0, 10.0, true);
        touches.update(
            &touch(2, TouchPhase::Started, 10.0, 10.0),
            Seconds(0.3),
            true,
            1.0,
        );
        assert_eq!(
            touches.poll(Seconds(0.7)),
            TouchGesture::Press(at(10.0, 10.0))
        );
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Moved, 10.0, 30.0),
                Seconds(0.75),
                true,
                1.0
            ),
            TouchGesture::Drag(at(10.0, 30.0))
        );
    }

    #[test]
    fn a_late_or_distant_second_tap_drags() {
        for (x, now) in [(10.0, Seconds(0.5)), (60.0, Seconds(0.3))] {
            let mut touches = tapped_at(10.0, 10.0, false);
            touches.update(&touch(2, TouchPhase::Started, x, 10.0), now, false, 1.0);
            assert_eq!(
                touches.update(&touch(2, TouchPhase::Moved, x, 30.0), now, false, 1.0),
                TouchGesture::Drag(at(x, 30.0))
            );
        }
    }

    #[test]
    fn the_double_tap_slop_follows_the_scale_factor() {
        let mut touches = tapped_at(10.0, 10.0, false);
        touches.update(
            &touch(2, TouchPhase::Started, 60.0, 10.0),
            Seconds(0.3),
            false,
            2.0,
        );
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Moved, 60.0, 50.0),
                Seconds(0.35),
                false,
                2.0
            ),
            TouchGesture::Cancel
        );
    }

    #[test]
    fn a_drag_or_a_hold_is_no_first_tap() {
        let mut dragged = Touches::default();
        dragged.update(&touch(1, TouchPhase::Started, 10.0, 10.0), NOW, false, 1.0);
        dragged.update(
            &touch(1, TouchPhase::Moved, 10.0, 30.0),
            Seconds(0.05),
            false,
            1.0,
        );
        dragged.update(
            &touch(1, TouchPhase::Ended, 10.0, 10.0),
            Seconds(0.1),
            false,
            1.0,
        );
        let mut held = Touches::default();
        held.update(&touch(1, TouchPhase::Started, 10.0, 10.0), NOW, false, 1.0);
        held.update(
            &touch(1, TouchPhase::Ended, 10.0, 10.0),
            Seconds(0.5),
            false,
            1.0,
        );
        for (mut touches, now) in [(dragged, Seconds(0.3)), (held, Seconds(0.7))] {
            touches.update(&touch(2, TouchPhase::Started, 10.0, 10.0), now, false, 1.0);
            assert_eq!(
                touches.update(&touch(2, TouchPhase::Moved, 10.0, 30.0), now, false, 1.0),
                TouchGesture::Drag(at(10.0, 30.0))
            );
        }
    }

    #[test]
    fn a_double_tap_stays_possible_until_the_second_touch_settles() {
        let mut touches = tapped_at(10.0, 10.0, false);
        assert!(touches.may_double_tap(Seconds(0.3)));
        assert!(!touches.may_double_tap(Seconds(0.5)));
        touches.update(
            &touch(2, TouchPhase::Started, 10.0, 10.0),
            Seconds(0.3),
            false,
            1.0,
        );
        assert!(touches.may_double_tap(Seconds(0.5)));
        assert!(!touches.may_double_tap(Seconds(0.7)));
        touches.update(
            &touch(2, TouchPhase::Moved, 10.0, 30.0),
            Seconds(0.4),
            false,
            1.0,
        );
        assert!(touches.may_double_tap(Seconds(1.0)));
        touches.update(
            &touch(2, TouchPhase::Ended, 10.0, 30.0),
            Seconds(1.0),
            false,
            1.0,
        );
        assert!(!touches.may_double_tap(Seconds(1.0)));
    }

    #[test]
    fn a_forgotten_tap_starts_no_double_tap() {
        let mut touches = tapped_at(10.0, 10.0, false);
        touches.forget_tap();
        touches.update(
            &touch(2, TouchPhase::Started, 10.0, 10.0),
            Seconds(0.3),
            false,
            1.0,
        );
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Moved, 10.0, 30.0),
                Seconds(0.35),
                false,
                1.0
            ),
            TouchGesture::Drag(at(10.0, 30.0))
        );
    }

    #[test]
    fn forgetting_the_fingers_keeps_the_last_tap() {
        let mut touches = tapped_at(10.0, 10.0, false);
        touches.forget_fingers();
        touches.update(
            &touch(2, TouchPhase::Started, 10.0, 10.0),
            Seconds(0.3),
            false,
            1.0,
        );
        assert_eq!(
            touches.update(
                &touch(2, TouchPhase::Moved, 10.0, 30.0),
                Seconds(0.35),
                false,
                1.0
            ),
            TouchGesture::Cancel
        );
    }

    fn pressed_at(x: f64, y: f64) -> Mouse {
        let mut mouse = Mouse::default();
        mouse.move_to(at(x, y), 1.0);
        mouse.press(NOW);
        mouse
    }

    #[test]
    fn a_press_released_where_it_started_is_a_tap() {
        let mut mouse = pressed_at(10.0, 10.0);
        mouse.move_to(at(14.0, 15.0), 1.0);
        assert!(mouse.release());
        assert!(!mouse.release());
    }

    #[test]
    fn moving_away_turns_a_tap_into_a_drag() {
        let mut mouse = pressed_at(10.0, 10.0);
        mouse.move_to(at(30.0, 10.0), 1.0);
        mouse.move_to(at(10.0, 10.0), 1.0);
        assert!(!mouse.release());
    }

    #[test]
    fn the_tap_slop_follows_the_scale_factor() {
        let mut mouse = pressed_at(10.0, 10.0);
        mouse.move_to(at(22.0, 10.0), 2.0);
        assert!(mouse.release());
    }

    #[test]
    fn keeping_still_is_a_hold_and_no_tap() {
        let mut mouse = pressed_at(10.0, 10.0);
        assert_eq!(mouse.take_hold(Seconds(0.1)), None);
        mouse.move_to(at(12.0, 10.0), 1.0);
        assert_eq!(mouse.take_hold(Seconds(0.4)), Some(at(12.0, 10.0)));
        assert_eq!(mouse.take_hold(Seconds(0.5)), None);
        assert!(!mouse.release());
    }

    #[test]
    fn a_hold_counts_as_moved_once_it_leaves_the_tap_slop() {
        let mut mouse = pressed_at(10.0, 10.0);
        assert!(mouse.take_hold(Seconds(0.4)).is_some());
        mouse.move_to(at(14.0, 15.0), 1.0);
        assert!(!mouse.moved_while_pressed());
        mouse.move_to(at(30.0, 10.0), 1.0);
        assert!(mouse.moved_while_pressed());
        assert!(!mouse.release());
    }

    #[test]
    fn a_hold_is_pending_from_the_press_until_it_is_taken() {
        let mut mouse = pressed_at(10.0, 10.0);
        mouse.move_to(at(12.0, 10.0), 1.0);
        assert_eq!(
            mouse.pending_hold(Seconds(0.2)),
            Some(PendingHold {
                start: at(10.0, 10.0),
                held_for: Seconds(0.2)
            })
        );
        assert!(mouse.take_hold(Seconds(0.4)).is_some());
        assert_eq!(mouse.pending_hold(Seconds(0.5)), None);
    }

    #[test]
    fn moving_away_or_letting_go_ends_a_pending_hold() {
        let mut mouse = pressed_at(10.0, 10.0);
        mouse.move_to(at(30.0, 10.0), 1.0);
        assert_eq!(mouse.pending_hold(Seconds(0.2)), None);
        let mut mouse = pressed_at(10.0, 10.0);
        mouse.release();
        assert_eq!(mouse.pending_hold(Seconds(0.2)), None);
    }

    #[test]
    fn moving_away_is_no_hold() {
        let mut mouse = pressed_at(10.0, 10.0);
        mouse.move_to(at(30.0, 10.0), 1.0);
        assert_eq!(mouse.take_hold(Seconds(1.0)), None);
    }

    #[test]
    fn a_cancelled_press_is_no_tap() {
        let mut mouse = pressed_at(10.0, 10.0);
        mouse.cancel();
        assert!(!mouse.left_down());
        assert!(!mouse.release());
    }
}
