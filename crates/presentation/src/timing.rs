//! Les étapes du démarrage, mesurées : le détail (journal `debug`) de
//! `main` à la première image, et les jalons (journal `info`, préfixe
//! `démarrage :`, une fois chacun) relevés par `scripts/mesure-demarrage.ps1`.

use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Les jalons du démarrage, journalisés au niveau `info` une seule fois
/// chacun (une relance du shell ne les répète pas). « configuration lue »
/// est journalisé par `main`, avant la fenêtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Milestone {
    /// Instance, adaptateur, device et surface configurée.
    GpuReady,
    FirstFrame,
    WindowShown,
    /// Le PTY ouvert, le programme démarré.
    ProcessSpawned,
    /// Le premier réveil de la session : ses premiers octets (sous
    /// Windows, ConPTY écrit avant le programme).
    FirstBytes,
    /// La première image présentée avec du texte du programme.
    FirstText,
    /// Le fil des polices du système a fini. Le dernier : voir
    /// l'assertion sur la taille de `Passed`.
    SystemFonts,
}

// Un bit par jalon dans `Passed` (u16) : le dernier doit y tenir.
const _: () = assert!((Milestone::SystemFonts as u32) < u16::BITS);

impl Milestone {
    pub fn label(self) -> &'static str {
        match self {
            Self::GpuReady => "adaptateur GPU prêt",
            Self::FirstFrame => "première image présentée",
            Self::WindowShown => "fenêtre montrée",
            Self::ProcessSpawned => "processus lancé",
            Self::FirstBytes => "premiers octets du programme",
            Self::FirstText => "première image avec le texte du programme",
            Self::SystemFonts => "polices du système chargées",
        }
    }

    fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// Les jalons déjà passés (un bit chacun), partagé entre les fils.
#[derive(Debug, Default)]
pub struct Passed(AtomicU16);

impl Passed {
    /// `true` la première fois seulement pour chaque jalon.
    pub fn first(&self, milestone: Milestone) -> bool {
        let bit = milestone.bit();
        self.0.fetch_or(bit, Ordering::Relaxed) & bit == 0
    }
}

/// Le début du processus (`Services::started`), donné par `run`.
static START: OnceLock<Instant> = OnceLock::new();
static PASSED: Passed = Passed(AtomicU16::new(0));

/// Retient le début du processus (le premier appel compte).
pub fn set_start(start: Instant) {
    let _ = START.set(start);
}

/// Journalise `milestone` (et `detail` entre parenthèses) la première fois,
/// avec le temps depuis le début du processus : depuis n'importe quel fil.
pub fn milestone(milestone: Milestone, detail: Option<&str>) {
    let Some(start) = START.get() else {
        return;
    };
    if !PASSED.first(milestone) {
        return;
    }
    let at = ms(start.elapsed());
    match detail {
        Some(detail) => log::info!("démarrage : {} ({detail}) à {at:.1} ms", milestone.label()),
        None => log::info!("démarrage : {} à {at:.1} ms", milestone.label()),
    }
}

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

    pub fn mark(&mut self, step: &str) {
        let now = Instant::now();
        log::debug!(
            "démarrage : {step} en {:.1} ms (à {:.1} ms)",
            ms(now - self.last),
            ms(now - self.start)
        );
        self.last = now;
    }

    /// Un jalon (`info`, une fois) qui est aussi une étape : l'étape
    /// suivante compte depuis lui.
    pub fn milestone(&mut self, step: Milestone) {
        self.last = Instant::now();
        milestone(step, None);
    }
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[test]
    fn chaque_jalon_n_est_passe_qu_une_fois() {
        let passed = Passed::default();
        assert!(passed.first(Milestone::ProcessSpawned));
        assert!(!passed.first(Milestone::ProcessSpawned));
        assert!(passed.first(Milestone::FirstBytes));
        assert!(!passed.first(Milestone::FirstBytes));
        assert!(!passed.first(Milestone::ProcessSpawned));
    }

    #[rstest]
    #[case(Milestone::GpuReady)]
    #[case(Milestone::FirstFrame)]
    #[case(Milestone::WindowShown)]
    #[case(Milestone::ProcessSpawned)]
    #[case(Milestone::FirstBytes)]
    #[case(Milestone::FirstText)]
    #[case(Milestone::SystemFonts)]
    fn les_jalons_ont_des_bits_distincts(#[case] milestone: Milestone) {
        let passed = Passed::default();
        assert!(passed.first(milestone));
        // Les autres restent à passer.
        for other in [
            Milestone::GpuReady,
            Milestone::FirstFrame,
            Milestone::WindowShown,
            Milestone::ProcessSpawned,
            Milestone::FirstBytes,
            Milestone::FirstText,
            Milestone::SystemFonts,
        ] {
            if other != milestone {
                assert!(passed.first(other), "{other:?}");
            }
        }
    }
}
