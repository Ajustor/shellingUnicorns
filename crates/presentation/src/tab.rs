//! Les onglets de la fenêtre : chacun tient une session affichée (le
//! panneau, la copie de sa grille, sa taille et sa place, la souris sur
//! elle, ses mesures) et son réveil. Seul l'onglet actif est relu et
//! dessiné ; les autres lisent leur PTY sur leur fil, et leur fin est
//! surveillée comme celle de l'actif.
//!
//! Reste à la fenêtre ce qui n'existe qu'une fois : le GPU et ses tampons
//! (quads, curseur allumé), egui, la police et l'atlas, le titre et la zone
//! de l'IME donnés à la fenêtre, le clavier (composition, clignotement), le
//! réveil de la boucle et la mesure du démarrage.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use application::grid::GridBuffer;
use application::ports::{Notify, ShellDetector};
use domain::config::Config;
use domain::grid::GridSize;
use domain::profile::Profile;
use domain::tabs::{Closed, TabId, Tabs};

use crate::flow::FlowStats;
use crate::latency::Latency;
use crate::mouse::{GridGeometry, Pointer, PointerSettings, WheelAccumulator};
use crate::pane::{Pane, PaneEvent, PaneState, SharedFactory};
use crate::wake::Wake;

/// Les réglages de la souris d'après la configuration.
pub fn pointer_settings(config: &Config) -> PointerSettings {
    PointerSettings {
        copy_on_select: config.copy_on_select,
        right_click_paste: config.right_click_paste,
    }
}

/// Une session affichée : le panneau et ce que la fenêtre en garde.
pub struct Tab {
    /// La clé de la session : portée par son réveil, pour que seul cet
    /// onglet soit marqué à relire. Unique dans la fenêtre.
    key: u64,
    /// Le réveil de la boucle par cette session (regroupé : un seul tant
    /// que la session n'est pas relue).
    wake: Arc<Wake>,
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
    /// image. `wake` est le `Notify` donné au panneau, et `key` la clé
    /// qu'il porte.
    pub fn new(pane: Pane, pointer: PointerSettings, key: u64, wake: Arc<Wake>) -> Self {
        Self {
            key,
            wake,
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

    #[cfg(test)]
    pub fn key(&self) -> u64 {
        self.key
    }

    /// Le réveil de la session : à réarmer (`consumed`) juste avant de la
    /// relire.
    pub fn wake(&self) -> &Wake {
        &self.wake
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

    /// La taille donnée au panneau à la dernière image où l'onglet était
    /// affiché (`None` avant).
    pub fn size(&self) -> Option<GridSize> {
        self.size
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

    /// La fenêtre est réduite, ou l'onglet caché : l'écart en cours ne
    /// compte pas.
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

/// Le dossier d'un nouvel onglet : celui que le shell du panneau actif a
/// annoncé (OSC 7), s'il existe et est un dossier ; sinon `None`, le
/// dossier personnel (le défaut de la session).
pub fn new_tab_dir(current: Option<PathBuf>) -> Option<PathBuf> {
    current.filter(|dir| dir.is_dir())
}

/// Fabrique les onglets : la fabrique des sessions et le détecteur des
/// shells sont partagés par tous, chaque onglet a sa clé et son réveil.
pub struct TabMaker {
    sessions: SharedFactory,
    shells: Arc<dyn ShellDetector>,
    /// Réveille la boucle pour la session de cette clé.
    notifier: Arc<dyn Fn(u64) + Send + Sync>,
    next_key: u64,
}

impl TabMaker {
    pub fn new(
        sessions: SharedFactory,
        shells: Arc<dyn ShellDetector>,
        notifier: impl Fn(u64) + Send + Sync + 'static,
    ) -> Self {
        Self {
            sessions,
            shells,
            notifier: Arc::new(notifier),
            next_key: 0,
        }
    }

    /// Un onglet réglé d'après `config` (shell préféré, fin du processus,
    /// thème, curseur, historique, souris), avec des cellules de
    /// `cell_pixels`. `command` (`-e`) et `start_dir` (`-d`, ou le dossier
    /// du panneau actif) : ceux de cet onglet seulement. La session s'ouvre
    /// à sa première taille ([`Tab::fit`]).
    pub fn make(
        &mut self,
        config: &Config,
        cell_pixels: (u16, u16),
        command: Option<Profile>,
        start_dir: Option<PathBuf>,
    ) -> Tab {
        let key = self.next_key;
        self.next_key += 1;
        let notifier = Arc::clone(&self.notifier);
        let wake = Arc::new(Wake::new(move || notifier(key)));
        let mut pane = Pane::shared(
            Arc::clone(&self.sessions),
            Arc::clone(&self.shells),
            config.shell.clone(),
            config.close_on_exit,
            Arc::clone(&wake) as Arc<dyn Notify>,
        );
        pane.set_command(command);
        pane.set_start_dir(start_dir);
        pane.set_colors(&config.theme);
        pane.set_default_cursor(config.cursor_style, config.cursor_blink);
        pane.set_scrollback(config.scrollback);
        let (width, height) = cell_pixels;
        pane.set_cell_pixels(width, height);
        Tab::new(pane, pointer_settings(config), key, wake)
    }
}

/// À qui va le réveil d'une session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeRoute {
    /// L'onglet affiché : relu à la prochaine image.
    Active,
    /// Un onglet caché : ni instantané ni image, seulement sa fin.
    Hidden,
    /// Plus d'onglet pour cette session (fermé pendant l'ouverture).
    Gone,
}

/// Les onglets de la fenêtre, dans l'ordre de la barre, et l'actif. Jamais
/// vide.
pub struct TabSet {
    tabs: Tabs<Tab>,
    /// La clé du premier onglet (celui de `-e` et `-d`) : son flot garde
    /// la ligne `flot :` du journal, lue par `scripts/mesure-cat.ps1`.
    first_key: u64,
    /// Ses lignes du journal, s'il a été fermé avant la fenêtre.
    first_closed: Option<[String; 2]>,
}

impl TabSet {
    /// Une fenêtre à un onglet, actif.
    pub fn new(first: Tab) -> Self {
        Self {
            first_key: first.key,
            tabs: Tabs::new(first),
            first_closed: None,
        }
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    /// L'onglet affiché.
    pub fn active(&self) -> &Tab {
        self.tabs.active()
    }

    pub fn active_mut(&mut self) -> &mut Tab {
        self.tabs.active_mut()
    }

    pub fn active_id(&self) -> TabId {
        self.tabs.active_id()
    }

    /// Les onglets dans l'ordre de la barre, avec leur identifiant.
    pub fn iter(&self) -> impl Iterator<Item = (TabId, &Tab)> {
        self.tabs.iter()
    }

    /// L'onglet `id`, s'il est encore ouvert.
    pub fn get_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs
            .iter_mut()
            .find(|(tab, _)| *tab == id)
            .map(|(_, tab)| tab)
    }

    /// Tous les onglets, cachés compris (réglages relus, taille des
    /// cellules).
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.tabs.iter_mut().map(|(_, tab)| tab)
    }

    /// Ajoute `tab` juste après l'actif et l'active.
    pub fn push(&mut self, tab: Tab) -> TabId {
        self.tabs.push_after_active(tab)
    }

    /// Active l'onglet `id`. Rend `false` s'il n'existe plus.
    pub fn activate(&mut self, id: TabId) -> bool {
        self.tabs
            .index_of(id)
            .is_some_and(|index| self.tabs.activate(index).is_ok())
    }

    pub fn next(&mut self) {
        self.tabs.next();
    }

    pub fn previous(&mut self) {
        self.tabs.previous();
    }

    /// L'onglet numéro `n` (à partir de 1 ; au-delà, le dernier).
    pub fn go_to(&mut self, n: u8) {
        self.tabs.go_to(n);
    }

    /// Déplace l'onglet de `from` à `to` (indices de la barre). Rend
    /// `false` si un indice n'existe pas.
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        self.tabs.move_tab(from, to).is_ok()
    }

    /// Ferme l'onglet `id` : `Closed::Window` si c'était le dernier,
    /// `None` s'il n'existe plus. Le premier onglet laisse ses lignes du
    /// journal.
    pub fn close(&mut self, id: TabId) -> Option<Closed<Tab>> {
        let index = self.tabs.index_of(id)?;
        let closed = self.tabs.close(index).ok()?;
        if let Closed::Tab(tab) = &closed {
            if tab.key == self.first_key {
                self.first_closed = Some(tab.summary_lines());
            }
        }
        Some(closed)
    }

    /// L'onglet de la session `key`, et son indice.
    fn find(&self, key: u64) -> Option<(usize, TabId)> {
        self.tabs
            .iter()
            .enumerate()
            .find(|(_, (_, tab))| tab.key == key)
            .map(|(index, (id, _))| (index, id))
    }

    /// À qui va le réveil de la session `key`.
    pub fn route(&self, key: u64) -> WakeRoute {
        match self.find(key) {
            None => WakeRoute::Gone,
            Some((index, _)) if index == self.tabs.active_index() => WakeRoute::Active,
            Some(_) => WakeRoute::Hidden,
        }
    }

    /// La session `key` d'un onglet caché a réveillé la boucle : rien n'est
    /// copié, seule sa fin est vue (ouverture finie comprise). Son réveil
    /// n'est pas réarmé ici (voir [`TabSet::rearm_hidden`]) : un `cat`
    /// caché ne réveille pas la boucle à chaque paquet. Rend l'onglet à
    /// fermer, si sa fin le demande.
    pub fn hidden_woken(&mut self, key: u64) -> Option<TabId> {
        let (index, id) = self.find(key)?;
        if index == self.tabs.active_index() {
            return None;
        }
        let tab = self.tabs.iter_mut().nth(index).map(|(_, tab)| tab)?;
        tab.mark_stale();
        (tab.pane.poll_exit() == PaneEvent::Close).then_some(id)
    }

    /// Réarme le réveil des onglets cachés, puis regarde leur fin : une fin
    /// annoncée pendant que le réveil était pris n'est jamais perdue. Rend
    /// les onglets à fermer.
    pub fn rearm_hidden(&mut self) -> Vec<TabId> {
        let active = self.tabs.active_index();
        let mut closing = Vec::new();
        for (index, (id, tab)) in self.tabs.iter_mut().enumerate() {
            if index == active {
                continue;
            }
            // Avant la lecture : une fin annoncée ensuite réveille encore.
            tab.wake.consumed();
            if tab.pane.poll_exit() == PaneEvent::Close {
                closing.push(id);
            }
        }
        closing
    }

    /// Reçoit les ouvertures finies et les fins de processus de tous les
    /// onglets, cachés compris (sans copier de grille). Rend les onglets
    /// qui doivent se fermer, chacun une seule fois.
    pub fn poll_exit(&mut self) -> Vec<TabId> {
        self.tabs
            .iter_mut()
            .filter_map(|(id, tab)| (tab.pane.poll_exit() == PaneEvent::Close).then_some(id))
            .collect()
    }

    /// Les onglets dont le shell tourne ou se lance (un redémarrage les
    /// tuerait).
    pub fn live(&self) -> usize {
        self.tabs
            .iter()
            .filter(|(_, tab)| matches!(tab.pane.state(), PaneState::Running | PaneState::Opening))
            .count()
    }

    /// Les lignes du journal à la fermeture. D'abord celles du premier
    /// onglet, au format lu par `scripts/mesure-cat.ps1` (`flot : …`), même
    /// s'il a été fermé avant ; puis celles des autres, dans l'ordre de la
    /// barre, nommées « flot de l'onglet N : … » (le script ne les prend
    /// pas pour celle du premier).
    pub fn summary_lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        if let Some(first) = &self.first_closed {
            lines.extend(first.iter().cloned());
        }
        if let Some((_, (_, first))) = self.first_open() {
            lines.extend(first.summary_lines());
        }
        for (index, (_, tab)) in self.tabs.iter().enumerate() {
            if tab.key != self.first_key {
                lines.extend(tab.summary_lines().map(|line| of_tab(&line, index + 1)));
            }
        }
        lines
    }

    fn first_open(&self) -> Option<(usize, (TabId, &Tab))> {
        self.tabs
            .iter()
            .enumerate()
            .find(|(_, (_, tab))| tab.key == self.first_key)
    }
}

/// « flot : … » devient « flot de l'onglet `n` : … » (et de même pour la
/// latence).
fn of_tab(line: &str, n: usize) -> String {
    line.replacen(" : ", &format!(" de l'onglet {n} : "), 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use application::errors::SessionError;
    use application::fakes::{FakeSessionFactory, FakeSessionHandle, FakeShellDetector};
    use application::ports::{SessionFactory, TerminalSession};
    use domain::cursor::CursorStyle;
    use domain::keys::Platform;
    use domain::session::CloseOnExit;
    use domain::theme::Theme;

    const SIZE: GridSize = GridSize { cols: 20, rows: 5 };
    const CELL: [f32; 2] = [8.0, 16.0];

    /// La fabrique partagée avec le test (une fois dans la `Box` des
    /// panneaux, elle ne se relirait plus).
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

    /// Une fabrique d'onglets sur une fausse fabrique de sessions, et les
    /// réveils reçus, clé par clé.
    struct Maker {
        maker: TabMaker,
        factory: Arc<Mutex<FakeSessionFactory>>,
        wakes: Arc<Mutex<Vec<u64>>>,
        config: Config,
    }

    impl Maker {
        fn new(close_on_exit: CloseOnExit) -> Self {
            let factory = Arc::new(Mutex::new(FakeSessionFactory::default()));
            let wakes = Arc::new(Mutex::new(Vec::new()));
            let seen = Arc::clone(&wakes);
            let sessions: SharedFactory =
                Arc::new(Mutex::new(Box::new(Shared(Arc::clone(&factory)))));
            let maker = TabMaker::new(
                sessions,
                Arc::new(FakeShellDetector(vec![Profile::new("pwsh", "pwsh.exe")])),
                move |key| seen.lock().expect("réveils").push(key),
            );
            let config = Config {
                close_on_exit,
                ..Config::defaults(Platform::Windows)
            };
            Self {
                maker,
                factory,
                wakes,
                config,
            }
        }

        /// Un onglet sans taille (rien n'est lancé).
        fn waiting(&mut self) -> Tab {
            self.maker.make(&self.config, (8, 16), None, None)
        }

        /// Un onglet dont la session tourne, à `SIZE`, son réveil réarmé.
        fn running(&mut self) -> Tab {
            let mut tab = self.waiting();
            tab.fit(SIZE);
            settle(&mut tab);
            assert_eq!(tab.pane().state(), &PaneState::Running);
            tab.wake().consumed();
            tab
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

        fn wakes_of(&self, key: u64) -> usize {
            let wakes = self.wakes.lock().expect("réveils");
            wakes.iter().filter(|&&k| k == key).count()
        }
    }

    /// Attend la fin de l'ouverture en cours (le fil d'ouverture).
    fn settle(tab: &mut Tab) {
        for _ in 0..5000 {
            tab.pane_mut().poll_open();
            if tab.pane().state() != &PaneState::Opening {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("l'ouverture ne finit pas");
    }

    #[test]
    fn un_nouvel_onglet_est_a_relire_et_sans_geometrie() {
        let tab = Maker::new(CloseOnExit::Never).waiting();
        assert!(tab.is_stale());
        assert_eq!(tab.geometry(CELL), None);
        assert_eq!(tab.size(), None);
        assert_eq!(tab.pane().state(), &PaneState::Waiting);
    }

    #[test]
    fn la_premiere_taille_ouvre_la_session_et_les_suivantes_seulement_si_elles_changent() {
        let mut maker = Maker::new(CloseOnExit::Never);
        let mut tab = maker.waiting();
        tab.fit(SIZE);
        settle(&mut tab);
        assert_eq!(maker.opened(), vec![("pwsh".to_string(), SIZE)]);
        tab.refresh();
        assert!(!tab.is_stale());

        // La même taille : rien à relire.
        tab.fit(SIZE);
        assert!(!tab.is_stale());

        let bigger = GridSize { cols: 30, rows: 8 };
        tab.fit(bigger);
        assert!(tab.is_stale());
        assert_eq!(tab.size(), Some(bigger));
        assert_eq!(maker.handle().size(), bigger);
    }

    #[test]
    fn la_geometrie_suit_l_origine_et_la_grille_copiee() {
        let mut tab = Maker::new(CloseOnExit::Never).running();
        assert!(tab.set_origin([4.0, 30.0]));
        assert!(!tab.set_origin([4.0, 30.0]));
        tab.refresh();
        assert_eq!(
            tab.geometry(CELL),
            Some(GridGeometry {
                origin: [4.0, 30.0],
                cell: CELL,
                size: SIZE,
            })
        );
    }

    #[test]
    fn la_relecture_copie_la_grille_et_retient_les_octets_montres() {
        let mut maker = Maker::new(CloseOnExit::Never);
        let mut tab = maker.running();
        maker.handle().print("abc");
        tab.mark_stale();
        assert_eq!(tab.refresh(), PaneEvent::None);
        assert!(!tab.is_stale());
        assert_eq!(tab.grid().row_text(0).trim_end(), "abc");
        assert_eq!(tab.shown_bytes, 3);

        // Arrivés après la copie : pas montrés par l'image, mais comptés
        // au résumé de fermeture.
        maker.handle().print("de");
        let [flow, _] = tab.summary_lines();
        assert!(flow.contains("(5 octets)"), "{flow}");
    }

    #[test]
    fn la_relecture_rend_la_fin_du_processus() {
        let mut maker = Maker::new(CloseOnExit::Always);
        let mut tab = maker.running();
        maker.handle().exit(0);
        assert_eq!(tab.refresh(), PaneEvent::Close);
    }

    #[test]
    fn la_latence_attend_l_echo_montre_par_une_image() {
        let mut maker = Maker::new(CloseOnExit::Never);
        let mut tab = maker.running();
        let now = Instant::now();
        tab.key_sent(now);
        // Pas encore d'écho dans la copie : pas de mesure.
        tab.refresh();
        assert_eq!(tab.presented(now + Duration::from_millis(1)), None);
        maker.handle().print("a");
        tab.refresh();
        assert_eq!(
            tab.presented(now + Duration::from_millis(5)),
            Some(Duration::from_millis(5))
        );
        let [_, latency] = tab.summary_lines();
        assert!(latency.starts_with("latence : "), "{latency}");
        assert!(!latency.contains("aucune frappe"), "{latency}");
    }

    #[test]
    fn le_resume_sans_frappe_ni_sortie() {
        let tab = Maker::new(CloseOnExit::Never).waiting();
        let [flow, latency] = tab.summary_lines();
        assert!(flow.starts_with("flot : 0.0 Mo (0 octets)"), "{flow}");
        assert_eq!(latency, "latence : touche → image, aucune frappe mesurée");
    }

    #[test]
    fn chaque_onglet_a_sa_cle_et_son_reveil() {
        let mut maker = Maker::new(CloseOnExit::Never);
        let first = maker.running();
        let first_handle = maker.handle();
        let second = maker.running();
        let second_handle = maker.handle();
        assert_eq!((first.key(), second.key()), (0, 1));
        let before = (maker.wakes_of(0), maker.wakes_of(1));
        second_handle.print("x");
        assert_eq!(maker.wakes_of(1), before.1 + 1);
        assert_eq!(maker.wakes_of(0), before.0);
        first_handle.print("y");
        assert_eq!(maker.wakes_of(0), before.0 + 1);
    }

    #[test]
    fn un_onglet_prend_la_configuration_et_son_dossier() {
        let mut maker = Maker::new(CloseOnExit::Never);
        maker.config.scrollback = 1234;
        let dir = std::env::temp_dir();
        let mut tab = maker
            .maker
            .make(&maker.config, (8, 16), None, Some(dir.clone()));
        tab.fit(SIZE);
        settle(&mut tab);
        let factory = maker.factory.lock().expect("fabrique");
        assert_eq!(factory.opened_profiles()[0].cwd, Some(dir));
        assert_eq!(factory.scrollback(), Some(1234));
        assert_eq!(factory.opened()[0].1, SIZE);
    }

    #[test]
    fn le_dossier_d_un_nouvel_onglet() {
        let dir = std::env::temp_dir();
        assert_eq!(new_tab_dir(Some(dir.clone())), Some(dir));
        // Introuvable, ou un fichier : le dossier personnel.
        let missing = std::env::temp_dir().join("shellingUnicorns-dossier-introuvable-6a");
        assert_eq!(new_tab_dir(Some(missing)), None);
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(file.is_file());
        assert_eq!(new_tab_dir(Some(file)), None);
        assert_eq!(new_tab_dir(None), None);
    }

    #[test]
    fn le_dossier_annonce_par_le_shell() {
        let mut maker = Maker::new(CloseOnExit::Never);
        let tab = maker.running();
        assert_eq!(tab.pane().current_dir(), None);
        maker.handle().set_current_dir("/projet");
        assert_eq!(tab.pane().current_dir(), Some(PathBuf::from("/projet")));
    }

    /// Trois onglets en cours, le dernier ajouté actif.
    fn three(close_on_exit: CloseOnExit) -> (Maker, TabSet, Vec<FakeSessionHandle>) {
        let mut maker = Maker::new(close_on_exit);
        let mut handles = Vec::new();
        let first = maker.running();
        handles.push(maker.handle());
        let mut tabs = TabSet::new(first);
        for _ in 0..2 {
            let tab = maker.running();
            handles.push(maker.handle());
            tabs.push(tab);
        }
        (maker, tabs, handles)
    }

    fn keys(tabs: &TabSet) -> Vec<u64> {
        tabs.iter().map(|(_, tab)| tab.key()).collect()
    }

    #[test]
    fn un_nouvel_onglet_va_apres_l_actif_et_devient_actif() {
        let (mut maker, mut tabs, _) = three(CloseOnExit::Never);
        assert_eq!(keys(&tabs), [0, 1, 2]);
        tabs.go_to(1);
        tabs.push(maker.waiting());
        assert_eq!(keys(&tabs), [0, 3, 1, 2]);
        assert_eq!(tabs.active().key(), 3);
        assert_eq!(tabs.len(), 4);
    }

    #[test]
    fn le_reveil_va_a_l_onglet_de_sa_session() {
        let (_, mut tabs, _) = three(CloseOnExit::Never);
        assert_eq!(tabs.route(2), WakeRoute::Active);
        assert_eq!(tabs.route(0), WakeRoute::Hidden);
        assert_eq!(tabs.route(1), WakeRoute::Hidden);
        // Une session dont l'onglet est fermé : rien.
        assert_eq!(tabs.route(42), WakeRoute::Gone);
        tabs.previous();
        assert_eq!(tabs.route(1), WakeRoute::Active);
        assert_eq!(tabs.route(2), WakeRoute::Hidden);
    }

    #[test]
    fn un_onglet_cache_qui_ecrit_ne_reveille_qu_une_fois_et_n_est_pas_relu() {
        let (maker, mut tabs, handles) = three(CloseOnExit::Always);
        tabs.active_mut().refresh();
        let before = maker.wakes_of(0);
        for _ in 0..100 {
            handles[0].print("cache ");
        }
        // Un seul réveil tant qu'il n'est pas réarmé.
        assert_eq!(maker.wakes_of(0), before + 1);
        assert_eq!(tabs.hidden_woken(0), None);
        assert_eq!(maker.wakes_of(0), before + 1);
        // Ni la grille de l'onglet caché, ni l'actif ne sont relus.
        assert!(!tabs.active().is_stale());
        let (_, hidden) = tabs.iter().next().expect("l'onglet caché");
        assert!(hidden.grid().row_text(0).trim().is_empty());

        // La fin arrive pendant que le réveil est pris : vue au réarmement.
        handles[0].exit(0);
        assert_eq!(maker.wakes_of(0), before + 1);
        let id = tabs.iter().next().map(|(id, _)| id).expect("un onglet");
        assert_eq!(tabs.rearm_hidden(), vec![id]);
        // Réarmé : la sortie suivante réveille de nouveau.
        handles[0].print("encore");
        assert_eq!(maker.wakes_of(0), before + 2);
        assert_eq!(tabs.rearm_hidden(), vec![]);
    }

    #[test]
    fn la_fin_d_un_onglet_cache_vue_a_son_reveil() {
        let (_, mut tabs, handles) = three(CloseOnExit::Always);
        handles[1].exit(0);
        let id = tabs.iter().nth(1).map(|(id, _)| id).expect("un onglet");
        assert_eq!(tabs.hidden_woken(1), Some(id));
        // Une seule fois.
        assert_eq!(tabs.hidden_woken(1), None);
        // L'actif n'est pas un onglet caché.
        assert_eq!(tabs.hidden_woken(2), None);
        assert_eq!(tabs.hidden_woken(42), None);
    }

    #[test]
    fn la_fin_est_vue_par_l_ensemble_une_seule_fois_sans_copier_la_grille() {
        let (_, mut tabs, handles) = three(CloseOnExit::Always);
        assert_eq!(tabs.poll_exit(), vec![]);
        handles[0].print("x");
        handles[0].exit(0);
        handles[2].exit(0);
        let ids: Vec<TabId> = tabs.iter().map(|(id, _)| id).collect();
        assert_eq!(tabs.poll_exit(), vec![ids[0], ids[2]]);
        assert_eq!(tabs.poll_exit(), vec![]);
        assert_eq!(tabs.live(), 1);
        // La grille n'a pas été copiée.
        let (_, first) = tabs.iter().next().expect("un onglet");
        assert_eq!(first.grid().row_text(0).trim_end(), "");
    }

    #[test]
    fn fermeture_en_cascade() {
        let (_, mut tabs, _) = three(CloseOnExit::Never);
        let ids: Vec<TabId> = tabs.iter().map(|(id, _)| id).collect();
        // Un caché : l'actif reste le même.
        assert!(matches!(tabs.close(ids[0]), Some(Closed::Tab(tab)) if tab.key() == 0));
        assert_eq!(tabs.active().key(), 2);
        // Déjà fermé : rien.
        assert!(tabs.close(ids[0]).is_none());
        // L'actif (le dernier) : celui de gauche le remplace.
        assert!(matches!(tabs.close(ids[2]), Some(Closed::Tab(_))));
        assert_eq!(tabs.active().key(), 1);
        // Le dernier ferme la fenêtre et reste en place.
        assert!(matches!(tabs.close(ids[1]), Some(Closed::Window)));
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs.live(), 1);
    }

    #[test]
    fn activer_deplacer_parcourir() {
        let (_, mut tabs, _) = three(CloseOnExit::Never);
        let ids: Vec<TabId> = tabs.iter().map(|(id, _)| id).collect();
        assert!(tabs.activate(ids[0]));
        assert_eq!(tabs.active_id(), ids[0]);
        tabs.next();
        assert_eq!(tabs.active().key(), 1);
        assert!(tabs.move_tab(1, 2));
        assert_eq!(keys(&tabs), [0, 2, 1]);
        assert_eq!(tabs.active().key(), 1);
        assert!(!tabs.move_tab(1, 3));
        tabs.go_to(9);
        assert_eq!(tabs.active().key(), 1);
        tabs.go_to(1);
        assert_eq!(tabs.active().key(), 0);
        assert!(matches!(tabs.close(ids[2]), Some(Closed::Tab(_))));
        assert!(!tabs.activate(ids[2]));
    }

    #[test]
    fn le_journal_garde_la_ligne_du_premier_onglet() {
        let (_, mut tabs, handles) = three(CloseOnExit::Never);
        handles[0].print("ab");
        handles[1].print("cde");
        let lines = tabs.summary_lines();
        assert_eq!(lines.len(), 6);
        assert!(lines[0].starts_with("flot : "), "{}", lines[0]);
        assert!(lines[0].contains("(2 octets)"), "{}", lines[0]);
        assert!(lines[1].starts_with("latence : "), "{}", lines[1]);
        assert!(
            lines[2].starts_with("flot de l'onglet 2 : "),
            "{}",
            lines[2]
        );
        assert!(lines[2].contains("(3 octets)"), "{}", lines[2]);
        assert!(
            lines[3].starts_with("latence de l'onglet 2 : "),
            "{}",
            lines[3]
        );
        // Le motif lu par scripts/mesure-cat.ps1 n'est que sur la première.
        assert_eq!(
            lines.iter().filter(|l| l.contains("flot : ")).count(),
            1,
            "{lines:?}"
        );

        // Le premier fermé avant la fenêtre : ses lignes restent en tête.
        let first = tabs.iter().next().map(|(id, _)| id).expect("un onglet");
        assert!(matches!(tabs.close(first), Some(Closed::Tab(_))));
        let lines = tabs.summary_lines();
        assert_eq!(lines.len(), 6);
        assert!(lines[0].contains("(2 octets)"), "{}", lines[0]);
        assert!(
            lines[2].starts_with("flot de l'onglet 1 : "),
            "{}",
            lines[2]
        );
    }

    #[test]
    fn la_ligne_d_un_autre_onglet() {
        assert_eq!(of_tab("flot : 1.0 Mo", 3), "flot de l'onglet 3 : 1.0 Mo");
        assert_eq!(
            of_tab("latence : touche → image", 2),
            "latence de l'onglet 2 : touche → image"
        );
    }
}
