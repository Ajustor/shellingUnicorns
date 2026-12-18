//! Les étapes du démarrage, mesurées (journal `debug`) : de `main` à la
//! première image, puis à la première image où le shell a écrit.

use std::time::{Duration, Instant};

/// Un chronomètre d'étapes : chaque `mark` journalise la durée depuis
/// l'étape précédente et depuis le début du processus.
#[derive(Debug, Clone, Copy)]
pub struct Steps {
    start: Instant,
    last: Instant,
}

impl Steps {
    pub fn new(start: Instant) -> Self {
        Self { start, last: start }
    }

    /// Le temps écoulé depuis le début du processus.
    pub fn total(&self) -> Duration {
        self.start.elapsed()
    }

    pub fn mark(&mut self, step: &str) {
        let now = Instant::now();
        log::debug!(
            "démarrage : {step} en {:.1} ms (à {:.1} ms)",
            ms(now - self.last),
            ms(now - self.start)
        );
        self.last = now;
    }
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}
