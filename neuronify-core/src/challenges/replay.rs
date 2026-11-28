use hecs::World;

use super::trial::{setup, Dice, Record, Run};
use super::{Challenge, Mark, Verdict};
use crate::components::Milliseconds;
use crate::constants::DT;

const LEAD: Milliseconds = Milliseconds(4.0);
const PAST: Milliseconds = Milliseconds(0.5);

pub struct Replay {
    pub index: usize,
    seed: Dice,
    run: Run,
    pub record: Record,
    pub marks: Vec<Mark>,
    owed: u32,
}

impl Replay {
    pub fn new(
        challenge: &Challenge,
        circuit: &World,
        verdict: &Verdict,
    ) -> Result<Replay, String> {
        let index = verdict.shown();
        let seed = *verdict
            .seeds
            .get(index)
            .ok_or_else(|| "The scoring has no run to replay".to_owned())?;
        let record = verdict.records.get(index).cloned().unwrap_or_default();
        Ok(Replay {
            index,
            seed,
            run: setup(challenge, circuit, &mut seed.clone())?,
            marks: challenge.task().events(&record),
            record,
            owed: 0,
        })
    }

    pub fn world(&self) -> &World {
        self.run.world()
    }

    pub fn time(&self) -> Milliseconds {
        self.run.time()
    }

    pub fn end(&self) -> Milliseconds {
        self.record.duration
    }

    pub fn is_done(&self) -> bool {
        self.run.done
    }

    pub fn played(&self) -> &Record {
        &self.run.record
    }

    pub fn advance(&mut self, challenge: &Challenge, steps: u32) {
        self.owed = self.owed.saturating_add(steps);
        while !self.run.done && self.owed > 0 {
            let taken = self.run.step_at_most(challenge, self.owed);
            if taken == 0 {
                break;
            }
            self.owed -= taken;
        }
        if self.run.done {
            self.owed = 0;
        }
    }

    pub fn seek(
        &mut self,
        challenge: &Challenge,
        circuit: &World,
        time: Milliseconds,
    ) -> Result<(), String> {
        if time < self.run.time() {
            self.run = setup(challenge, circuit, &mut self.seed.clone())?;
        }
        self.owed = 0;
        let steps = ((time - self.run.time()) / DT).round().max(0.0) as u32;
        self.advance(challenge, steps);
        Ok(())
    }

    pub fn next_miss(&self) -> Option<Milliseconds> {
        let after = self.time() + LEAD + PAST;
        self.marks
            .iter()
            .filter(|mark| mark.time > after && !mark.right)
            .map(|mark| (mark.time - LEAD).max(Milliseconds::ZERO))
            .next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::challenges::{answers, of, Trial};

    fn replayed_exactly(circuit: &World, frame: impl Fn(usize) -> u32) {
        let challenge = of(circuit).unwrap();
        let verdict = Trial::new(&challenge, circuit, &mut Dice::new(5))
            .unwrap()
            .run_to_end();
        let mut replay = Replay::new(&challenge, circuit, &verdict).unwrap();
        let mut frames = 0;
        while !replay.is_done() {
            replay.advance(&challenge, frame(frames));
            frames += 1;
        }
        let shown = &verdict.records[replay.index];
        assert_eq!(replay.played().spikes, shown.spikes, "{}", challenge.name());
        assert_eq!(replay.played().meals, shown.meals, "{}", challenge.name());
        assert_eq!(replay.end(), shown.duration);
    }

    #[test]
    fn a_replay_shows_the_scored_run_whatever_the_frame_sizes() {
        let uneven = |frame: usize| [1, 7, 13, 2, 40, 3, 99][frame % 7];
        for circuit in [
            answers::relay().unwrap(),
            answers::inputs(1, &[0, 1]).unwrap(),
            answers::beat_loop(5).unwrap(),
            answers::gated(1, 1).unwrap(),
            answers::crossed(5, 0, false).unwrap(),
        ] {
            replayed_exactly(&circuit, uneven);
        }
    }

    #[test]
    fn seeking_back_and_forth_lands_on_the_same_state() {
        let circuit = answers::gated(1, 1).unwrap();
        let challenge = of(&circuit).unwrap();
        let verdict = Trial::new(&challenge, &circuit, &mut Dice::new(2))
            .unwrap()
            .run_to_end();
        let mut replay = Replay::new(&challenge, &circuit, &verdict).unwrap();
        replay
            .seek(&challenge, &circuit, Milliseconds(300.0))
            .unwrap();
        let ahead = replay.played().spikes.clone();
        replay
            .seek(&challenge, &circuit, Milliseconds(100.0))
            .unwrap();
        replay
            .seek(&challenge, &circuit, Milliseconds(300.0))
            .unwrap();
        assert_eq!(replay.played().spikes, ahead);
        assert!((replay.time() - Milliseconds(300.0)).abs() < DT);
    }

    #[test]
    fn next_miss_skips_the_events_the_circuit_gets_right() {
        let circuit = answers::inputs(1, &[1]).unwrap();
        let challenge = of(&circuit).unwrap();
        let verdict = Trial::new(&challenge, &circuit, &mut Dice::new(2))
            .unwrap()
            .run_to_end();
        let replay = Replay::new(&challenge, &circuit, &verdict).unwrap();
        let first_miss = replay.marks.iter().find(|mark| !mark.right).unwrap().time;
        let first = replay.marks[0].time;
        assert!(first_miss > first);
        assert_eq!(replay.next_miss(), Some(first_miss - LEAD));
    }
}
