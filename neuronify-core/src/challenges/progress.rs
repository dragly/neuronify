use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Challenge, Verdict, LADDER};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct Best {
    pub version: u32,
    pub stars: u8,
    pub score: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Progress {
    pub best: BTreeMap<u32, Best>,
    #[serde(default)]
    pub solutions: BTreeMap<String, Best>,
}

impl Progress {
    pub fn stars(&self, challenge: &Challenge) -> u8 {
        self.best.get(&challenge.id).map_or(0, |best| best.stars)
    }

    pub fn best_score(&self, challenge: &Challenge) -> Option<f64> {
        self.best
            .get(&challenge.id)
            .filter(|best| best.version == challenge.version && best.stars > 0)
            .map(|best| best.score)
    }

    pub fn ladder_stars(&self) -> Vec<u8> {
        LADDER
            .iter()
            .map(|challenge| self.stars(challenge))
            .collect()
    }

    pub fn unlocked(&self) -> Vec<bool> {
        vec![true; LADDER.len()]
    }

    pub fn next_after(&self, challenge: &Challenge) -> Option<usize> {
        let next = challenge.built_in? + 1;
        (self.unlocked().get(next) == Some(&true)).then_some(next)
    }

    pub fn solution(&self, challenge: &Challenge, solution: &str) -> Option<Best> {
        self.solutions
            .get(solution)
            .filter(|best| best.version == challenge.version && best.stars > 0)
            .copied()
    }

    pub fn forget_solution(&mut self, solution: &str) {
        if self.solutions.remove(solution).is_some() {
            self.save();
        }
    }

    pub fn record(
        &mut self,
        challenge: &Challenge,
        verdict: &Verdict,
        solution: Option<&str>,
    ) -> bool {
        let entry = Best {
            version: challenge.version,
            stars: verdict.stars,
            score: verdict.score,
        };
        if let Some(solution) = solution {
            self.solutions.insert(solution.to_owned(), entry);
        }
        if !verdict.passed {
            return false;
        }
        let stars = self.stars(challenge).max(verdict.stars);
        let improved = match self.best_score(challenge) {
            Some(best) => challenge.score().beats(verdict.score, best),
            None => true,
        };
        let score = match (improved, self.best_score(challenge)) {
            (false, Some(best)) => best,
            _ => verdict.score,
        };
        let before = self.best.get(&challenge.id).copied();
        let best = Best {
            stars,
            score,
            ..entry
        };
        self.best.insert(challenge.id, best);
        before != Some(best)
    }

    pub fn load() -> Progress {
        store::read_progress()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        match serde_json::to_string(self) {
            Ok(text) => store::write_progress(&text),
            Err(error) => log::error!("Could not save the challenge progress: {error}"),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod store {
    use std::path::PathBuf;

    fn folder() -> Option<PathBuf> {
        if cfg!(test) {
            return None;
        }
        Some(crate::library::data_directory()?.join("challenges"))
    }

    fn write(name: &str, bytes: &[u8]) {
        let Some(folder) = folder() else {
            return;
        };
        let written = std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(folder.join(name), bytes));
        if let Err(error) = written {
            log::error!("Could not write {name}: {error}");
        }
    }

    pub fn read_progress() -> Option<String> {
        std::fs::read_to_string(folder()?.join("progress.json")).ok()
    }

    pub fn write_progress(text: &str) {
        write("progress.json", text.as_bytes());
    }
}

#[cfg(target_arch = "wasm32")]
mod store {
    const PROGRESS: &str = "neuronify-challenges";

    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok().flatten()
    }

    pub fn read_progress() -> Option<String> {
        storage()?.get_item(PROGRESS).ok().flatten()
    }

    pub fn write_progress(text: &str) {
        if let Some(storage) = storage() {
            if let Err(error) = storage.set_item(PROGRESS, text) {
                log::error!("Could not save the challenge progress: {error:?}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verdict(passed: bool, stars: u8, score: f64) -> Verdict {
        Verdict {
            outcomes: Vec::new(),
            records: Vec::new(),
            seeds: Vec::new(),
            passed,
            score,
            stars,
        }
    }

    #[test]
    fn a_better_score_replaces_the_best_score_and_never_loses_stars() {
        let challenge = &LADDER[0];
        let mut progress = Progress::default();
        assert!(progress.record(challenge, &verdict(true, 3, 6.0), None));
        assert!(!progress.record(challenge, &verdict(true, 2, 8.0), None));
        assert_eq!(progress.stars(challenge), 3);
        assert_eq!(progress.best_score(challenge), Some(6.0));
        assert!(progress.record(challenge, &verdict(true, 3, 5.5), None));
        assert_eq!(progress.best_score(challenge), Some(5.5));
    }

    #[test]
    fn a_failed_score_leaves_the_challenge_best_alone() {
        let mut progress = Progress::default();
        assert!(!progress.record(&LADDER[0], &verdict(false, 0, 1.0), None));
        assert_eq!(progress, Progress::default());
    }

    #[test]
    fn each_solution_keeps_its_latest_score_while_the_challenge_keeps_the_best_of_all() {
        let challenge = &LADDER[0];
        let mut progress = Progress::default();
        progress.record(challenge, &verdict(true, 2, 8.0), Some("first"));
        progress.record(challenge, &verdict(true, 3, 6.0), Some("second"));
        progress.record(challenge, &verdict(true, 1, 12.0), Some("first"));
        progress.record(challenge, &verdict(false, 0, 4.0), Some("second"));
        assert_eq!(progress.solution(challenge, "first").unwrap().score, 12.0);
        assert_eq!(progress.solution(challenge, "second"), None);
        assert_eq!(progress.best_score(challenge), Some(6.0));
        assert_eq!(progress.stars(challenge), 3);
    }
}
