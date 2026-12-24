//! La mesure du flot : les octets reçus du programme, et l'écart le plus
//! long entre deux images pendant qu'il en arrive (l'interface « fige »
//! si cet écart dépasse ≈ 100 ms).

use std::time::{Duration, Instant};

/// Les images d'un flot de sortie, relevées image par image.
#[derive(Debug, Default)]
pub struct FlowStats {
    /// Les octets reçus à la dernière image.
    bytes: u64,
    /// La dernière image présentée.
    last_frame: Option<Instant>,
    /// Le premier réveil par la session depuis la dernière image.
    woken: Option<Instant>,
    /// La première et la dernière image qui ont montré de la sortie.
    first: Option<Instant>,
    last: Option<Instant>,
    frames: u64,
    max_gap: Duration,
}

/// Le résumé d'un flot, journalisé à la fermeture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlowSummary {
    pub bytes: u64,
    /// De l'attente de la première sortie à la dernière image qui en a
    /// montré.
    pub duration: Duration,
    pub frames: u64,
    pub max_gap: Duration,
}

impl FlowStats {
    /// La session a réveillé la boucle (sortie, ou autre chose : seuls les
    /// octets reçus comptent ensuite).
    pub fn woken(&mut self, now: Instant) {
        self.woken.get_or_insert(now);
    }

    /// La fenêtre est réduite : pas d'images à attendre, l'écart en cours
    /// ne compte pas (le réveil vu avant est oublié).
    pub fn suspend(&mut self) {
        self.woken = None;
    }

    /// Une image est présentée ; `bytes` : les octets qu'elle montre. Si de
    /// la sortie est arrivée depuis l'image précédente, l'écart compte
    /// depuis le réveil par la session, ou depuis l'image précédente si
    /// elle est plus récente (une sortie après un long repos n'est pas une
    /// interface figée). Sans réveil vu (fenêtre réduite, image demandée
    /// par autre chose), pas d'écart : rien ne dit depuis quand la sortie
    /// attendait.
    pub fn frame(&mut self, now: Instant, bytes: u64) {
        if bytes > self.bytes {
            let since = self.woken.map(|woken| match self.last_frame {
                Some(frame) => frame.max(woken),
                None => woken,
            });
            if let Some(since) = since {
                self.max_gap = self.max_gap.max(now.saturating_duration_since(since));
                self.first.get_or_insert(since);
            } else {
                self.first.get_or_insert(now);
            }
            self.last = Some(now);
            self.frames += 1;
            self.bytes = bytes;
        }
        self.last_frame = Some(now);
        self.woken = None;
    }

    /// Le résumé, avec les octets reçus au total (`bytes` : la fin du flot
    /// a pu arriver après la dernière image).
    pub fn summary(&self, bytes: u64) -> FlowSummary {
        let duration = match (self.first, self.last) {
            (Some(first), Some(last)) => last.saturating_duration_since(first),
            _ => Duration::ZERO,
        };
        FlowSummary {
            bytes: bytes.max(self.bytes),
            duration,
            frames: self.frames,
            max_gap: self.max_gap,
        }
    }
}

impl FlowSummary {
    /// La ligne du journal (lue par `scripts/mesure-cat.ps1`).
    pub fn line(&self) -> String {
        format!(
            "flot : {:.1} Mo ({} octets) reçus en {:.0} ms, {} images, écart max {:.1} ms",
            self.bytes as f64 / (1024.0 * 1024.0),
            self.bytes,
            self.duration.as_secs_f64() * 1000.0,
            self.frames,
            self.max_gap.as_secs_f64() * 1000.0
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn sans_sortie_rien() {
        let t0 = Instant::now();
        let mut flow = FlowStats::default();
        flow.frame(t0, 0);
        flow.frame(t0 + ms(500), 0);
        let summary = flow.summary(0);
        assert_eq!(summary.frames, 0);
        assert_eq!(summary.max_gap, Duration::ZERO);
        assert_eq!(summary.duration, Duration::ZERO);
    }

    #[test]
    fn l_ecart_compte_entre_deux_images_quand_il_arrive_de_la_sortie() {
        let t0 = Instant::now();
        let mut flow = FlowStats::default();
        flow.frame(t0, 0);
        flow.woken(t0 + ms(1));
        flow.frame(t0 + ms(7), 100);
        flow.woken(t0 + ms(8));
        // L'interface a figé : 149 ms sans image depuis le réveil.
        flow.frame(t0 + ms(157), 200);
        flow.woken(t0 + ms(158));
        flow.frame(t0 + ms(164), 300);
        let summary = flow.summary(300);
        assert_eq!(summary.frames, 3);
        assert_eq!(summary.max_gap, ms(149));
        // De la fin de l'attente (image à t0 + 1 ms, le réveil) à la
        // dernière image.
        assert_eq!(summary.duration, ms(163));
        assert_eq!(summary.bytes, 300);
    }

    #[test]
    fn une_sortie_apres_un_long_repos_compte_depuis_le_reveil() {
        let t0 = Instant::now();
        let mut flow = FlowStats::default();
        flow.frame(t0, 10);
        // Dix secondes sans rien, puis une sortie.
        flow.woken(t0 + ms(10_000));
        flow.frame(t0 + ms(10_005), 20);
        assert_eq!(flow.summary(20).max_gap, ms(5));
    }

    #[test]
    fn un_reveil_sans_octets_ne_compte_pas() {
        let t0 = Instant::now();
        let mut flow = FlowStats::default();
        flow.frame(t0, 10);
        // Défilement ou sélection : réveil, mais pas d'octets.
        flow.woken(t0 + ms(1));
        flow.frame(t0 + ms(300), 10);
        let summary = flow.summary(10);
        assert_eq!(summary.max_gap, Duration::ZERO);
        // Seule la première image a montré de la sortie.
        assert_eq!(summary.frames, 1);
    }

    #[test]
    fn des_octets_sans_reveil_ne_font_pas_d_ecart() {
        let t0 = Instant::now();
        let mut flow = FlowStats::default();
        flow.frame(t0, 10);
        // Une image demandée par autre chose (clignotement, retour de la
        // fenêtre) trouve des octets, sans réveil vu : pas d'écart.
        flow.frame(t0 + ms(800), 20);
        assert_eq!(flow.summary(20).max_gap, Duration::ZERO);
        assert_eq!(flow.summary(20).frames, 2);
    }

    #[test]
    fn reduite_pendant_le_flot_n_est_pas_un_gel() {
        let t0 = Instant::now();
        let mut flow = FlowStats::default();
        flow.frame(t0, 10);
        flow.woken(t0 + ms(1));
        flow.frame(t0 + ms(7), 20);
        flow.woken(t0 + ms(8));
        // Réduite : plus d'images, la sortie continue.
        flow.suspend();
        flow.frame(t0 + ms(5000), 9000);
        flow.woken(t0 + ms(5001));
        flow.frame(t0 + ms(5007), 9100);
        assert_eq!(flow.summary(9100).max_gap, ms(6));
    }

    #[test]
    fn le_total_garde_les_octets_arrives_apres_la_derniere_image() {
        let t0 = Instant::now();
        let mut flow = FlowStats::default();
        flow.frame(t0, 100);
        assert_eq!(flow.summary(250).bytes, 250);
    }

    #[test]
    fn la_ligne_du_journal() {
        let summary = FlowSummary {
            bytes: 100 * 1024 * 1024,
            duration: ms(2500),
            frames: 300,
            max_gap: Duration::from_micros(12_340),
        };
        assert_eq!(
            summary.line(),
            "flot : 100.0 Mo (104857600 octets) reçus en 2500 ms, 300 images, écart max 12.3 ms"
        );
    }
}
