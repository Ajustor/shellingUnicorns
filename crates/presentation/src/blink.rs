//! Le clignotement du curseur : une horloge pure, remise à « allumé » par
//! chaque frappe ou sortie du shell.

use std::time::{Duration, Instant};

/// La durée d'une phase (allumé ou éteint), comme xterm et Windows.
pub const BLINK_INTERVAL: Duration = Duration::from_millis(530);

/// La phase à `now` d'un curseur allumé à `last_activity` : allumé ou non,
/// et le prochain basculement (toujours après `now`).
pub fn blink_phase(now: Instant, last_activity: Instant) -> (bool, Instant) {
    let elapsed = now.saturating_duration_since(last_activity);
    let phases = elapsed.as_millis() / BLINK_INTERVAL.as_millis();
    // Des phases entières depuis l'activité : jamais assez pour déborder
    // un u32 avant des mois sans frappe ni sortie.
    let phases = u32::try_from(phases).unwrap_or(u32::MAX - 1);
    (
        phases % 2 == 0,
        last_activity + BLINK_INTERVAL * (phases + 1),
    )
}

/// Ce qui décide du clignotement, hors la fenêtre réduite (un appel au
/// système, demandé en dernier).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    /// Le programme ou le réglage le demande.
    pub blinking: bool,
    /// Dessiné (ni caché, ni hors de la vue).
    pub visible: bool,
    /// Une composition de l'IME le remplace.
    pub composing: bool,
    pub focused: bool,
    /// La session tourne (pas finie, pas en échec).
    pub running: bool,
}

/// L'horloge du clignotement : allumé à chaque activité (frappe, sortie
/// du shell, texte validé) et à la reprise du focus.
#[derive(Debug, Clone, Copy)]
pub struct BlinkClock {
    last_activity: Instant,
}

impl BlinkClock {
    pub fn new(now: Instant) -> Self {
        Self { last_activity: now }
    }

    pub fn activity(&mut self, now: Instant) {
        self.last_activity = now;
    }

    pub fn focus(&mut self, gained: bool, now: Instant) {
        if gained {
            self.last_activity = now;
        }
    }

    /// Le curseur clignote-t-il ? `None` s'il ne clignote pas (allumé, pas
    /// de réveil) ; sinon s'il est allumé à `now` et le prochain
    /// basculement.
    pub fn state(
        &self,
        cursor: Cursor,
        minimized: impl FnOnce() -> bool,
        now: Instant,
    ) -> Option<(bool, Instant)> {
        let Cursor {
            blinking,
            visible,
            composing,
            focused,
            running,
        } = cursor;
        let blinks = blinking && visible && !composing && focused && running && !minimized();
        blinks.then(|| blink_phase(now, self.last_activity))
    }
}

/// Ce que la boucle fait avant d'attendre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopWake {
    /// Une image maintenant.
    Redraw,
    /// Dormir jusque-là.
    Until(Instant),
    /// Dormir jusqu'au prochain événement.
    Wait,
}

/// La décision de `about_to_wait` : l'image demandée (`next_repaint`) et
/// le clignotement (`blink` : le curseur dessiné n'est plus dans la bonne
/// phase, et le prochain basculement). L'échéance d'un basculement passe
/// avant que la boucle la voie : c'est la phase dessinée qui dit s'il faut
/// une image, pas l'heure.
pub fn wake(
    next_repaint: Option<Instant>,
    blink: Option<(bool, Instant)>,
    now: Instant,
) -> LoopWake {
    if blink.is_some_and(|(stale, _)| stale) {
        return LoopWake::Redraw;
    }
    match (next_repaint, blink.map(|(_, at)| at)) {
        (Some(at), _) if now >= at => LoopWake::Redraw,
        (Some(a), Some(b)) => LoopWake::Until(a.min(b)),
        (a, b) => a.or(b).map_or(LoopWake::Wait, LoopWake::Until),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[rstest]
    #[case(0, true, 530)]
    #[case(529, true, 530)]
    #[case(530, false, 1060)]
    #[case(1059, false, 1060)]
    #[case(1100, true, 1590)]
    fn la_phase_alterne_toutes_les_530_ms(
        #[case] elapsed: u64,
        #[case] visible: bool,
        #[case] next: u64,
    ) {
        let start = Instant::now();
        assert_eq!(
            blink_phase(start + MS(elapsed), start),
            (visible, start + MS(next))
        );
    }

    #[test]
    fn le_prochain_basculement_est_toujours_apres_maintenant() {
        let start = Instant::now();
        for elapsed in (0..5_000).step_by(7) {
            let now = start + MS(elapsed);
            assert!(blink_phase(now, start).1 > now, "à {elapsed} ms");
        }
    }

    #[test]
    fn une_activite_venue_apres_maintenant_laisse_allume() {
        let now = Instant::now();
        assert_eq!(
            blink_phase(now, now + MS(10)),
            (true, now + MS(10) + BLINK_INTERVAL)
        );
    }

    const ALL: Cursor = Cursor {
        blinking: true,
        visible: true,
        composing: false,
        focused: true,
        running: true,
    };

    #[rstest]
    #[case::pas_demande(Cursor { blinking: false, ..ALL })]
    #[case::cache(Cursor { visible: false, ..ALL })]
    #[case::en_composition(Cursor { composing: true, ..ALL })]
    #[case::sans_focus(Cursor { focused: false, ..ALL })]
    #[case::session_finie(Cursor { running: false, ..ALL })]
    fn le_curseur_ne_clignote_qu_au_premier_plan(#[case] cursor: Cursor) {
        let clock = BlinkClock::new(Instant::now());
        let now = Instant::now() + MS(600);
        assert_eq!(clock.state(cursor, || false, now), None);
    }

    #[test]
    fn reduite_le_curseur_ne_clignote_pas() {
        let clock = BlinkClock::new(Instant::now());
        assert_eq!(clock.state(ALL, || true, Instant::now()), None);
    }

    /// `is_minimized` est un appel au système : seulement si tout le
    /// reste fait clignoter.
    #[test]
    fn la_fenetre_n_est_interrogee_qu_en_dernier() {
        let clock = BlinkClock::new(Instant::now());
        let asked = std::cell::Cell::new(false);
        let unfocused = Cursor {
            focused: false,
            ..ALL
        };
        clock.state(unfocused, || asked.replace(true), Instant::now());
        assert!(!asked.get());
    }

    #[test]
    fn le_clignotement_suit_la_phase() {
        let start = Instant::now();
        let clock = BlinkClock::new(start);
        assert_eq!(
            clock.state(ALL, || false, start + MS(600)),
            Some((false, start + MS(1060)))
        );
    }

    /// Reprendre le focus rallume le curseur et repart d'une phase pleine.
    #[test]
    fn reprendre_le_focus_rallume_le_curseur() {
        let start = Instant::now();
        let mut clock = BlinkClock::new(start);
        let back = start + MS(600);
        clock.focus(true, back);
        assert_eq!(
            clock.state(ALL, || false, back + MS(10)),
            Some((true, back + BLINK_INTERVAL))
        );
        // Perdre le focus ne touche pas à la phase.
        clock.focus(false, back + MS(100));
        assert_eq!(
            clock.state(ALL, || false, back + MS(10)),
            Some((true, back + BLINK_INTERVAL))
        );
    }

    #[test]
    fn une_activite_rallume_le_curseur() {
        let start = Instant::now();
        let mut clock = BlinkClock::new(start);
        clock.activity(start + MS(700));
        assert_eq!(
            clock.state(ALL, || false, start + MS(710)),
            Some((true, start + MS(700) + BLINK_INTERVAL))
        );
    }

    #[test]
    fn un_curseur_dessine_dans_la_mauvaise_phase_demande_une_image() {
        let now = Instant::now();
        // Réveillée juste après le basculement : le suivant est à 530 ms,
        // mais l'image dessinée est encore dans l'ancienne phase.
        assert_eq!(
            wake(None, Some((true, now + MS(529))), now),
            LoopWake::Redraw
        );
        assert_eq!(
            wake(None, Some((false, now + MS(529))), now),
            LoopWake::Until(now + MS(529))
        );
    }

    #[test]
    fn la_premiere_echeance_l_emporte() {
        let now = Instant::now();
        assert_eq!(
            wake(Some(now + MS(100)), Some((false, now + MS(300))), now),
            LoopWake::Until(now + MS(100))
        );
        assert_eq!(
            wake(Some(now + MS(400)), Some((false, now + MS(300))), now),
            LoopWake::Until(now + MS(300))
        );
        assert_eq!(wake(Some(now), None, now), LoopWake::Redraw);
        assert_eq!(wake(Some(now - MS(1)), None, now), LoopWake::Redraw);
        assert_eq!(wake(None, None, now), LoopWake::Wait);
    }
}
