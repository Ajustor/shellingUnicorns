//! Les onglets de la fenêtre : chacun tient une session affichée (le
//! panneau, la copie de sa grille, sa taille et sa place, la souris sur
//! elle, ses mesures). Seul l'onglet actif est relu et dessiné ; les autres
//! lisent leur PTY sur leur fil, et leur fin est surveillée comme celle de
//! l'actif.
//!
//! Reste à la fenêtre ce qui n'existe qu'une fois : le GPU et ses tampons
//! (quads, curseur allumé), egui, la police et l'atlas, le titre et la zone
//! de l'IME donnés à la fenêtre, le clavier (composition, clignotement), le
//! réveil de la boucle et la mesure du démarrage.

use std::time::{Duration, Instant};

use application::grid::GridBuffer;
use domain::grid::GridSize;

use crate::flow::FlowStats;
use crate::latency::Latency;
use crate::mouse::{GridGeometry, Pointer, PointerSettings, WheelAccumulator};
use crate::pane::{Pane, PaneEvent, PaneState};

/// Une session affichée : le panneau et ce que la fenêtre en garde.
pub struct Tab {
    /// Le terminal : la session, sa taille, sa fin.
    pane: Pane,
    /// La grille affichée : la copie de la session.
    grid: GridBuffer,
    /// La session est à relire (sortie, fin, ouverture finie, touche hors
    /// session, première image).
    stale: bool,
    /// L'origine (pixels) de la zone de la dernière construction des quads.
    origin: [f32; 2],
    /// La taille demandée au panneau à la dernière image.
    size: Option<GridSize>,
    /// L'aiguillage de la souris sur la grille (boutons tenus, clics
    /// multiples, sélection).
    pointer: Pointer,
    wheel: WheelAccumulator,
    /// Le flot de sortie (octets, écart entre images), journalisé à la
    /// fermeture.
    flow: FlowStats,
    /// La latence touche → image, journalisée à la fermeture.
    latency: Latency,
    /// Les octets reçus de la session à la dernière copie de sa grille :
    /// ceux que l'image montre (flot et latence).
    shown_bytes: u64,
}

impl Tab {
    /// Un onglet sur `pane`, sans taille encore : à relire dès la première
    /// image.
    pub fn new(pane: Pane, pointer: PointerSettings) -> Self {
        Self {
            pane,
            grid: GridBuffer::new(GridSize::MIN),
            stale: true,
            origin: [0.0; 2],
            size: None,
            pointer: Pointer::new(pointer),
            wheel: WheelAccumulator::default(),
            flow: FlowStats::default(),
            latency: Latency::default(),
            shown_bytes: 0,
        }
    }

    pub fn pane(&self) -> &Pane {
        &self.pane
    }

    pub fn pane_mut(&mut self) -> &mut Pane {
        &mut self.pane
    }

    /// La dernière copie de la grille de la session.
    pub fn grid(&self) -> &GridBuffer {
        &self.grid
    }

    /// La session a changé : relue à la prochaine image où l'onglet est
    /// affiché.
    pub fn mark_stale(&mut self) {
        self.stale = true;
    }

    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// Copie la grille de la session (même sans changement annoncé) et
    /// retient les octets qu'elle montre. Rend `Close` si le processus
    /// vient de se terminer et que le panneau doit se fermer.
    pub fn refresh(&mut self) -> PaneEvent {
        self.stale = false;
        // Avant la copie : une sortie arrivée pendant la copie sera
        // comptée à l'image suivante, jamais à une image qui ne la montre
        // pas.
        self.shown_bytes = self.pane.bytes_received();
        self.pane.refresh(&mut self.grid)
    }

    /// La zone tient `size` cellules : la donne au panneau (ouverture de la
    /// session la première fois, PTY redimensionné ensuite) et fait relire
    /// la session, seulement si elle a changé.
    pub fn fit(&mut self, size: GridSize) {
        if self.size != Some(size) {
            self.size = Some(size);
            self.pane.set_size(size);
            // Relue tout de suite, à la nouvelle taille.
            self.stale = true;
        }
    }

    /// La grille commence à `origin` (pixels physiques). Rend `true` si
    /// elle a bougé (les quads sont à reconstruire).
    pub fn set_origin(&mut self, origin: [f32; 2]) -> bool {
        if origin == self.origin {
            return false;
        }
        self.origin = origin;
        true
    }

    /// La grille affichée en pixels physiques, avec des cellules de
    /// `cell` pixels (avant la première taille : rien).
    pub fn geometry(&self, cell: [f32; 2]) -> Option<GridGeometry> {
        self.size?;
        Some(GridGeometry {
            origin: self.origin,
            cell,
            size: self.grid.size(),
        })
    }

    pub fn pointer(&self) -> &Pointer {
        &self.pointer
    }

    pub fn pointer_mut(&mut self) -> &mut Pointer {
        &mut self.pointer
    }

    /// Le pointeur et la molette ensemble (l'aiguillage de la molette
    /// prend les deux).
    pub fn pointer_and_wheel(&mut self) -> (&mut Pointer, &mut WheelAccumulator) {
        (&mut self.pointer, &mut self.wheel)
    }

    /// Une touche qui envoie des octets part à la session : la latence
    /// attend son écho.
    pub fn key_sent(&mut self, now: Instant) {
        self.latency.key(now, self.pane.bytes_received());
    }

    /// La session a réveillé la boucle (début possible d'un écart entre
    /// deux images).
    pub fn woken(&mut self, now: Instant) {
        self.flow.woken(now);
    }

    /// La fenêtre est réduite : l'écart en cours ne compte pas.
    pub fn suspend_flow(&mut self) {
        self.flow.suspend();
    }

    /// Une image de l'onglet est présentée : le flot et la latence la
    /// comptent. Rend la latence mesurée, si une touche a eu son écho.
    pub fn presented(&mut self, now: Instant) -> Option<Duration> {
        self.flow.frame(now, self.shown_bytes);
        self.latency.frame(now, self.shown_bytes)
    }

    /// Les lignes du journal à la fermeture : le flot (avec tous les
    /// octets reçus, même ceux arrivés après la dernière image) et la
    /// latence.
    pub fn summary_lines(&self) -> [String; 2] {
        let flow = self.flow.summary(self.pane.bytes_received()).line();
        let latency = match self.latency.summary() {
            Some(summary) => summary.line(),
            None => "latence : touche → image, aucune frappe mesurée".to_string(),
        };
        [flow, latency]
    }
}

/// Les onglets de la fenêtre et l'actif. Jamais vide : l'index actif est
/// toujours valide.
pub struct TabSet {
    tabs: Vec<Tab>,
    active: usize,
}

impl TabSet {
    /// Une fenêtre à un onglet, actif.
    pub fn new(first: Tab) -> Self {
        Self {
            tabs: vec![first],
            active: 0,
        }
    }

    /// Ajoute un onglet caché (l'actif ne change pas).
    #[cfg(test)]
    fn push(&mut self, tab: Tab) {
        self.tabs.push(tab);
    }

    /// L'onglet affiché.
    pub fn active(&self) -> &Tab {
        &self.tabs[self.active]
    }

    pub fn active_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    /// Tous les onglets, cachés compris (réglages relus, taille des
    /// cellules).
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.tabs.iter_mut()
    }

    /// Reçoit les ouvertures finies et les fins de processus de tous les
    /// onglets, cachés compris (sans copier de grille). Rend `Close` si un
    /// onglet doit se fermer : avec un seul onglet, la fenêtre.
    pub fn poll_exit(&mut self) -> PaneEvent {
        // Sans court-circuit : chaque panneau ne rend `Close` qu'une fois.
        let mut event = PaneEvent::None;
        for tab in &mut self.tabs {
            if tab.pane.poll_exit() == PaneEvent::Close {
                event = PaneEvent::Close;
            }
        }
        event
    }

    /// Les onglets dont le shell tourne ou se lance (un redémarrage les
    /// tuerait).
    pub fn live(&self) -> usize {
        self.tabs
            .iter()
            .filter(|tab| matches!(tab.pane.state(), PaneState::Running | PaneState::Opening))
            .count()
    }

    /// Les lignes du journal à la fermeture, onglet par onglet.
    pub fn summary_lines(&self) -> Vec<String> {
        self.tabs.iter().flat_map(Tab::summary_lines).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    use application::errors::SessionError;
    use application::fakes::{
        CountingNotify, FakeSessionFactory, FakeSessionHandle, FakeShellDetector,
    };
    use application::ports::{Notify, SessionFactory, TerminalSession};
    use domain::cursor::CursorStyle;
    use domain::profile::Profile;
    use domain::session::CloseOnExit;
    use domain::theme::Theme;

    const SIZE: GridSize = GridSize { cols: 20, rows: 5 };
    const CELL: [f32; 2] = [8.0, 16.0];

    /// La fabrique partagée avec le test (une fois dans la `Box` du
    /// panneau, elle ne se relirait plus).
    struct Shared(Arc<Mutex<FakeSessionFactory>>);

    impl SessionFactory for Shared {
        fn open(
            &mut self,
            profile: &Profile,
            size: GridSize,
            notify: Arc<dyn Notify>,
        ) -> Result<Box<dyn TerminalSession>, SessionError> {
            self.0.lock().expect("fabrique").open(profile, size, notify)
        }

        fn set_scrollback(&mut self, lines: u32) {
            self.0.lock().expect("fabrique").set_scrollback(lines);
        }

        fn set_replies(&mut self, theme: &Theme, cell_pixels: (u16, u16)) {
            self.0
                .lock()
                .expect("fabrique")
                .set_replies(theme, cell_pixels);
        }

        fn set_default_cursor(&mut self, style: CursorStyle, blink: bool) {
            self.0
                .lock()
                .expect("fabrique")
                .set_default_cursor(style, blink);
        }
    }

    struct Setup {
        tab: Tab,
        factory: Arc<Mutex<FakeSessionFactory>>,
    }

    impl Setup {
        /// Attend la fin de l'ouverture en cours (le fil d'ouverture).
        fn settle(&mut self) {
            for _ in 0..5000 {
                self.tab.pane_mut().poll_open();
                if self.tab.pane().state() != &PaneState::Opening {
                    return;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            panic!("l'ouverture ne finit pas");
        }

        fn handle(&self) -> FakeSessionHandle {
            self.factory
                .lock()
                .expect("fabrique")
                .last_handle()
                .expect("une session ouverte")
        }

        fn opened(&self) -> Vec<(String, GridSize)> {
            self.factory.lock().expect("fabrique").opened().to_vec()
        }
    }

    fn setup(close_on_exit: CloseOnExit) -> Setup {
        let factory = Arc::new(Mutex::new(FakeSessionFactory::default()));
        let pane = Pane::new(
            Box::new(Shared(Arc::clone(&factory))),
            Box::new(FakeShellDetector(vec![Profile::new("pwsh", "pwsh.exe")])),
            None,
            close_on_exit,
            Arc::new(CountingNotify::default()) as Arc<dyn Notify>,
        );
        let settings = PointerSettings {
            copy_on_select: false,
            right_click_paste: false,
        };
        Setup {
            tab: Tab::new(pane, settings),
            factory,
        }
    }

    /// Un onglet dont la session tourne, à `SIZE`.
    fn running(close_on_exit: CloseOnExit) -> Setup {
        let mut setup = setup(close_on_exit);
        setup.tab.fit(SIZE);
        setup.settle();
        assert_eq!(setup.tab.pane().state(), &PaneState::Running);
        setup
    }

    #[test]
    fn un_nouvel_onglet_est_a_relire_et_sans_geometrie() {
        let setup = setup(CloseOnExit::Never);
        assert!(setup.tab.is_stale());
        assert_eq!(setup.tab.geometry(CELL), None);
        assert_eq!(setup.tab.pane().state(), &PaneState::Waiting);
    }

    #[test]
    fn la_premiere_taille_ouvre_la_session_et_les_suivantes_seulement_si_elles_changent() {
        let mut setup = setup(CloseOnExit::Never);
        setup.tab.fit(SIZE);
        setup.settle();
        assert_eq!(setup.opened(), vec![("pwsh".to_string(), SIZE)]);
        setup.tab.refresh();
        assert!(!setup.tab.is_stale());

        // La même taille : rien à relire.
        setup.tab.fit(SIZE);
        assert!(!setup.tab.is_stale());

        let bigger = GridSize { cols: 30, rows: 8 };
        setup.tab.fit(bigger);
        assert!(setup.tab.is_stale());
        assert_eq!(setup.handle().size(), bigger);
    }

    #[test]
    fn la_geometrie_suit_l_origine_et_la_grille_copiee() {
        let mut setup = running(CloseOnExit::Never);
        assert!(setup.tab.set_origin([4.0, 30.0]));
        assert!(!setup.tab.set_origin([4.0, 30.0]));
        setup.tab.refresh();
        assert_eq!(
            setup.tab.geometry(CELL),
            Some(GridGeometry {
                origin: [4.0, 30.0],
                cell: CELL,
                size: SIZE,
            })
        );
    }

    #[test]
    fn la_relecture_copie_la_grille_et_retient_les_octets_montres() {
        let mut setup = running(CloseOnExit::Never);
        setup.handle().print("abc");
        setup.tab.mark_stale();
        assert_eq!(setup.tab.refresh(), PaneEvent::None);
        assert!(!setup.tab.is_stale());
        assert_eq!(setup.tab.grid().row_text(0).trim_end(), "abc");
        assert_eq!(setup.tab.shown_bytes, 3);

        // Arrivés après la copie : pas montrés par l'image, mais comptés
        // au résumé de fermeture.
        setup.handle().print("de");
        let [flow, _] = setup.tab.summary_lines();
        assert!(flow.contains("(5 octets)"), "{flow}");
    }

    #[test]
    fn la_relecture_rend_la_fin_du_processus() {
        let mut setup = running(CloseOnExit::Always);
        setup.handle().exit(0);
        assert_eq!(setup.tab.refresh(), PaneEvent::Close);
    }

    #[test]
    fn la_latence_attend_l_echo_montre_par_une_image() {
        let mut setup = running(CloseOnExit::Never);
        let now = Instant::now();
        setup.tab.key_sent(now);
        // Pas encore d'écho dans la copie : pas de mesure.
        setup.tab.refresh();
        assert_eq!(setup.tab.presented(now + Duration::from_millis(1)), None);
        setup.handle().print("a");
        setup.tab.refresh();
        assert_eq!(
            setup.tab.presented(now + Duration::from_millis(5)),
            Some(Duration::from_millis(5))
        );
        let [_, latency] = setup.tab.summary_lines();
        assert!(latency.starts_with("latence : "), "{latency}");
        assert!(!latency.contains("aucune frappe"), "{latency}");
    }

    #[test]
    fn le_resume_sans_frappe_ni_sortie() {
        let setup = setup(CloseOnExit::Never);
        let [flow, latency] = setup.tab.summary_lines();
        assert!(flow.starts_with("flot : 0.0 Mo (0 octets)"), "{flow}");
        assert_eq!(latency, "latence : touche → image, aucune frappe mesurée");
    }

    #[test]
    fn l_ensemble_tient_un_onglet_actif() {
        let setup = running(CloseOnExit::Never);
        let mut tabs = TabSet::new(setup.tab);
        assert_eq!(tabs.live(), 1);
        assert_eq!(tabs.iter_mut().count(), 1);
        tabs.active_mut().set_origin([1.0, 2.0]);
        assert_eq!(tabs.active().origin, [1.0, 2.0]);
        assert_eq!(tabs.summary_lines().len(), 2);
    }

    #[test]
    fn la_fin_est_vue_par_l_ensemble_une_seule_fois_sans_copier_la_grille() {
        let setup = running(CloseOnExit::Always);
        let handle = setup.handle();
        let mut tabs = TabSet::new(setup.tab);
        assert_eq!(tabs.poll_exit(), PaneEvent::None);
        handle.print("x");
        handle.exit(0);
        assert_eq!(tabs.poll_exit(), PaneEvent::Close);
        assert_eq!(tabs.poll_exit(), PaneEvent::None);
        assert_eq!(tabs.live(), 0);
        // La grille n'a pas été copiée.
        assert_eq!(tabs.active().grid().row_text(0).trim_end(), "");
    }

    #[test]
    fn un_onglet_cache_est_surveille_mais_pas_relu() {
        let shown = running(CloseOnExit::Always);
        let hidden = running(CloseOnExit::Always);
        let (shown_handle, hidden_handle) = (shown.handle(), hidden.handle());
        let mut tabs = TabSet::new(shown.tab);
        tabs.push(hidden.tab);
        assert_eq!(tabs.live(), 2);

        shown_handle.print("vu");
        hidden_handle.print("cache");
        assert_eq!(tabs.active_mut().refresh(), PaneEvent::None);
        assert_eq!(tabs.active().grid().row_text(0).trim_end(), "vu");
        assert!(tabs.tabs[1].grid().row_text(0).trim().is_empty());

        // La fin de l'onglet caché est vue une fois, sans copier sa grille.
        hidden_handle.exit(0);
        assert_eq!(tabs.poll_exit(), PaneEvent::Close);
        assert_eq!(tabs.poll_exit(), PaneEvent::None);
        assert_eq!(tabs.live(), 1);
        assert!(tabs.tabs[1].grid().row_text(0).trim().is_empty());

        // Le résumé, onglet par onglet, dans l'ordre.
        let lines = tabs.summary_lines();
        assert_eq!(lines.len(), 4);
        assert!(lines[0].contains("(2 octets)"), "{}", lines[0]);
        assert!(lines[1].starts_with("latence : "), "{}", lines[1]);
        assert!(lines[2].contains("(5 octets)"), "{}", lines[2]);
        assert!(lines[3].starts_with("latence : "), "{}", lines[3]);
    }
}
