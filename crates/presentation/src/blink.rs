//! Le clignotement du curseur : une horloge pure, remise à « allumé » par
//! chaque frappe ou sortie du shell.

use std::time::{Duration, Instant};

/// La durée d'une phase (allumé ou éteint), comme xterm et Windows.
pub const BLINK_INTERVAL: Duration = Duration::from_millis(530);

/// Le curseur clignote-t-il maintenant ? Seulement s'il le demande
/// (programme ou réglage), est visible, et que la fenêtre a le focus sans
/// être réduite ni en composition IME : sinon la boucle ne se réveille
/// pas pour lui.
pub fn blinks(blinking: bool, visible: bool, focused: bool, minimized: bool) -> bool {
    blinking && visible && focused && !minimized
}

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

    #[rstest]
    #[case::demande(true, true, true, false, true)]
    #[case::pas_demande(false, true, true, false, false)]
    #[case::cache(true, false, true, false, false)]
    #[case::sans_focus(true, true, false, false, false)]
    #[case::reduite(true, true, true, true, false)]
    fn le_curseur_ne_clignote_qu_au_premier_plan(
        #[case] blinking: bool,
        #[case] visible: bool,
        #[case] focused: bool,
        #[case] minimized: bool,
        #[case] expected: bool,
    ) {
        assert_eq!(blinks(blinking, visible, focused, minimized), expected);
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
