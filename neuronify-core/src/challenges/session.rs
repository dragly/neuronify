use hecs::World;

use super::{Challenge, Dice, Progress, Replay, Trial, Verdict};
use crate::components::Seconds;

const SETTLE: Seconds = Seconds(0.6);

pub struct Session {
    pub challenge: Challenge,
    pub shared: bool,
    pub verdict: Option<Verdict>,
    pub improved: bool,
    pub replay: Option<Replay>,
    pending: Option<Verdict>,
    wants_run: bool,
    trial: Option<Trial>,
    due: Option<Seconds>,
}

impl Session {
    pub fn new(challenge: Challenge, shared: bool) -> Session {
        Session {
            challenge,
            shared,
            verdict: None,
            improved: false,
            replay: None,
            pending: None,
            wants_run: false,
            trial: None,
            due: Some(Seconds::ZERO),
        }
    }

    pub fn edited(&mut self, now: Seconds) {
        self.trial = None;
        self.pending = None;
        self.replay = None;
        self.wants_run = false;
        self.improved = false;
        self.due = Some(now + SETTLE);
    }

    pub fn is_stale(&self) -> bool {
        self.due.is_some() || self.trial.is_some() || self.pending.is_some()
    }

    pub fn waiting(&self) -> Option<f32> {
        self.wants_run
            .then(|| self.trial.as_ref().map_or(0.0, Trial::progress))
    }

    pub fn advance(&mut self, budget: Seconds, now: impl Fn() -> Seconds, circuit: &World) -> bool {
        if self.due.is_some_and(|due| now() >= due) {
            self.due = None;
            match Trial::new(&self.challenge, circuit, &mut Dice::fresh()) {
                Ok(trial) => self.trial = Some(trial),
                Err(error) => log::error!("Could not score the circuit: {error}"),
            }
        }
        let Some(trial) = &mut self.trial else {
            return false;
        };
        trial.advance_for(budget, now);
        if !trial.is_done() {
            return false;
        }
        self.pending = Some(trial.verdict());
        self.trial = None;
        if std::mem::take(&mut self.wants_run) {
            self.start_replay(circuit);
        }
        true
    }

    pub fn run(&mut self, circuit: &World) {
        if self.due.is_some() {
            self.due = Some(Seconds::ZERO);
        }
        match self.trial.is_some() || self.due.is_some() {
            true => self.wants_run = true,
            false => self.start_replay(circuit),
        }
    }

    fn start_replay(&mut self, circuit: &World) {
        let Some(verdict) = self.pending.as_ref().or(self.verdict.as_ref()) else {
            return;
        };
        match Replay::new(&self.challenge, circuit, verdict) {
            Ok(replay) => self.replay = Some(replay),
            Err(error) => log::error!("Could not replay the run: {error}"),
        }
    }

    pub fn stop(&mut self) {
        self.replay = None;
        self.wants_run = false;
    }

    pub fn reveal(&mut self, progress: &mut Progress, solution: Option<&str>) {
        self.replay = None;
        let Some(verdict) = self.pending.take() else {
            return;
        };
        if !self.shared {
            self.improved = progress.record(&self.challenge, &verdict, solution);
            progress.save();
        }
        self.verdict = Some(verdict);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::challenges::{answers, LADDER};

    fn scored(session: &mut Session, circuit: &World, at: f64) -> bool {
        session.advance(Seconds(60.0), || Seconds(at), circuit)
    }

    #[test]
    fn the_circuit_is_scored_once_it_settles_after_an_edit() {
        let challenge = LADDER[0].clone();
        let circuit = challenge.world().unwrap();
        let mut session = Session::new(challenge, true);
        assert!(scored(&mut session, &circuit, 0.0));
        assert!(session.verdict.is_none() && session.is_stale());
        session.edited(Seconds(10.0));
        assert!(!scored(&mut session, &circuit, 10.3));
        assert!(scored(&mut session, &circuit, 10.7));
        assert!(session.verdict.is_none() && session.waiting().is_none());
    }

    #[test]
    fn an_edit_drops_the_scoring_in_progress() {
        let challenge = LADDER[0].clone();
        let circuit = challenge.world().unwrap();
        let mut session = Session::new(challenge, true);
        let clock = Cell::new(0.0);
        let now = || {
            clock.set(clock.get() + 0.001);
            Seconds(clock.get())
        };
        assert!(!session.advance(Seconds(0.0015), now, &circuit));
        session.run(&circuit);
        assert!(session.waiting().is_some_and(|progress| progress > 0.0));
        session.edited(Seconds(clock.get()));
        assert_eq!(session.waiting(), None);
        session.run(&circuit);
        assert_eq!(session.waiting(), Some(0.0));
        assert!(session.verdict.is_none());
    }

    #[test]
    fn the_stars_show_only_once_the_replay_is_over() {
        let circuit = answers::relay().unwrap();
        let mut session = Session::new(LADDER[0].clone(), false);
        let mut progress = Progress::default();
        assert!(scored(&mut session, &circuit, 0.0));
        assert!(session.verdict.is_none());
        assert_eq!(progress.stars(&session.challenge), 0);
        session.run(&circuit);
        assert!(session.replay.is_some());
        session.reveal(&mut progress, None);
        assert!(session.replay.is_none());
        assert_eq!(
            session.verdict.as_ref().map(|verdict| verdict.stars),
            Some(3)
        );
        assert_eq!(progress.stars(&session.challenge), 3);
        assert!(!session.is_stale());
    }

    #[test]
    fn running_before_the_scoring_ends_replays_as_soon_as_it_does() {
        let circuit = answers::relay().unwrap();
        let mut session = Session::new(LADDER[0].clone(), true);
        session.run(&circuit);
        assert!(session.replay.is_none() && session.waiting().is_some());
        assert!(scored(&mut session, &circuit, 0.0));
        assert!(session.replay.is_some() && session.waiting().is_none());
    }

    #[test]
    fn running_right_after_an_edit_scores_without_waiting_for_it_to_settle() {
        let circuit = answers::relay().unwrap();
        let mut session = Session::new(LADDER[0].clone(), true);
        assert!(scored(&mut session, &circuit, 0.0));
        session.edited(Seconds(10.0));
        session.run(&circuit);
        assert!(scored(&mut session, &circuit, 10.1));
        assert!(session.replay.is_some());
    }
}
