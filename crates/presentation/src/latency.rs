//! La latence de frappe : de la touche (reçue par la fenêtre) à la
//! première image présentée après que le programme a répondu. « A
//! répondu » : des octets reçus depuis la touche (le compteur de la
//! session), pas un simple réveil (le défilement et la sélection
//! réveillent aussi la boucle).

use std::time::{Duration, Instant};

/// Au-delà, une touche restée sans sortie est oubliée (pas d'écho : mot
/// de passe, programme occupé).
const FORGET_AFTER: Duration = Duration::from_secs(1);

/// Les mesures de la session.
#[derive(Debug, Default)]
pub struct Latency {
    /// La plus ancienne touche non servie, et les octets reçus alors.
    pending: Option<(Instant, u64)>,
    samples: Vec<Duration>,
}

/// Le résumé des mesures, journalisé à la fermeture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LatencySummary {
    pub count: usize,
    pub median: Duration,
    pub p95: Duration,
    pub max: Duration,
}

impl Latency {
    /// Une touche part au programme ; `bytes` : les octets reçus jusqu'ici.
    /// Une touche déjà en attente reste la référence, sauf si elle est
    /// trop vieille.
    pub fn key(&mut self, now: Instant, bytes: u64) {
        self.forget_stale(now);
        self.pending.get_or_insert((now, bytes));
    }

    /// Une image est présentée ; `bytes` : les octets reçus jusqu'ici.
    /// Rend la mesure si le programme a répondu depuis la touche.
    pub fn frame(&mut self, now: Instant, bytes: u64) -> Option<Duration> {
        let (key, before) = self.pending?;
        if bytes > before {
            self.pending = None;
            let latency = now.saturating_duration_since(key);
            self.samples.push(latency);
            return Some(latency);
        }
        self.forget_stale(now);
        None
    }

    fn forget_stale(&mut self, now: Instant) {
        if let Some((key, _)) = self.pending {
            if now.saturating_duration_since(key) > FORGET_AFTER {
                self.pending = None;
            }
        }
    }

    /// Nombre, médiane, 95e centile et maximum ; `None` sans mesure.
    pub fn summary(&self) -> Option<LatencySummary> {
        let mut sorted = self.samples.clone();
        sorted.sort_unstable();
        let last = sorted.len().checked_sub(1)?;
        // Rang le plus proche : l'élément ⌈p × n⌉ (compté depuis 1).
        let rank = |p: usize| (sorted.len() * p).div_ceil(100).saturating_sub(1).min(last);
        Some(LatencySummary {
            count: sorted.len(),
            median: sorted[rank(50)],
            p95: sorted[rank(95)],
            max: sorted[last],
        })
    }
}

impl LatencySummary {
    /// La ligne du journal.
    pub fn line(&self) -> String {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        format!(
            "latence : touche → image, {} frappes, médiane {:.1} ms, p95 {:.1} ms, max {:.1} ms",
            self.count,
            ms(self.median),
            ms(self.p95),
            ms(self.max)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn une_touche_une_sortie_une_image_une_mesure() {
        let t0 = Instant::now();
        let mut latency = Latency::default();
        latency.key(t0, 100);
        assert_eq!(latency.frame(t0 + ms(9), 101), Some(ms(9)));
        assert_eq!(latency.summary().map(|s| s.count), Some(1));
    }

    #[test]
    fn une_image_sans_sortie_ne_mesure_rien() {
        let t0 = Instant::now();
        let mut latency = Latency::default();
        latency.key(t0, 100);
        assert_eq!(latency.frame(t0 + ms(5), 100), None);
        // La sortie arrive ensuite : mesurée depuis la touche.
        assert_eq!(latency.frame(t0 + ms(12), 140), Some(ms(12)));
    }

    #[test]
    fn une_image_sans_touche_ne_mesure_rien() {
        let t0 = Instant::now();
        let mut latency = Latency::default();
        assert_eq!(latency.frame(t0, 500), None);
        assert_eq!(latency.summary(), None);
    }

    #[test]
    fn deux_touches_avant_la_sortie_une_mesure_depuis_la_premiere() {
        let t0 = Instant::now();
        let mut latency = Latency::default();
        latency.key(t0, 100);
        latency.key(t0 + ms(3), 100);
        assert_eq!(latency.frame(t0 + ms(10), 102), Some(ms(10)));
        // Servies toutes les deux.
        assert_eq!(latency.frame(t0 + ms(20), 103), None);
        assert_eq!(latency.summary().map(|s| s.count), Some(1));
    }

    #[test]
    fn une_touche_sans_echo_est_oubliee_au_bout_d_une_seconde() {
        let t0 = Instant::now();
        let mut latency = Latency::default();
        latency.key(t0, 100);
        // Pas d'écho ; une autre touche 1,5 s plus tard.
        latency.key(t0 + ms(1500), 100);
        assert_eq!(latency.frame(t0 + ms(1508), 101), Some(ms(8)));
    }

    #[test]
    fn une_touche_sans_echo_n_attend_pas_une_sortie_lointaine() {
        let t0 = Instant::now();
        let mut latency = Latency::default();
        latency.key(t0, 100);
        assert_eq!(latency.frame(t0 + ms(1200), 100), None);
        // Une sortie sans rapport, bien plus tard.
        assert_eq!(latency.frame(t0 + ms(5000), 300), None);
        assert_eq!(latency.summary(), None);
    }

    #[rstest]
    #[case::une(&[7], 7, 7, 7)]
    #[case::dix(&[10, 1, 2, 3, 4, 5, 6, 7, 8, 9], 5, 10, 10)]
    #[case::vingt(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20], 10, 19, 20)]
    fn resume(#[case] samples: &[u64], #[case] median: u64, #[case] p95: u64, #[case] max: u64) {
        let t0 = Instant::now();
        let mut latency = Latency::default();
        for (i, &sample) in samples.iter().enumerate() {
            let at = t0 + ms(10_000 * i as u64);
            latency.key(at, i as u64);
            assert_eq!(
                latency.frame(at + ms(sample), i as u64 + 1),
                Some(ms(sample))
            );
        }
        let summary = latency.summary().expect("des mesures");
        assert_eq!(summary.count, samples.len());
        assert_eq!(summary.median, ms(median));
        assert_eq!(summary.p95, ms(p95));
        assert_eq!(summary.max, ms(max));
    }

    #[test]
    fn la_ligne_du_journal() {
        let summary = LatencySummary {
            count: 42,
            median: Duration::from_micros(8_260),
            p95: ms(14),
            max: ms(31),
        };
        assert_eq!(
            summary.line(),
            "latence : touche → image, 42 frappes, médiane 8.3 ms, p95 14.0 ms, max 31.0 ms"
        );
    }
}
