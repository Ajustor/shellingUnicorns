//! Un panneau de terminal : la session, son ouverture à la première taille,
//! son redimensionnement, la fin de son processus et sa relance.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::Instant;

use application::grid::GridBuffer;
use application::ports::{Notify, SessionFactory, ShellDetector, TerminalSession};
use application::use_cases::open_session::{OpenError, OpenSession, OpenedSession};
use domain::cursor::CursorStyle;
use domain::grid::GridSize;
use domain::keys::{Key, NamedKey};
use domain::profile::Profile;
use domain::session::{should_close, CloseOnExit, ExitStatus};
use domain::theme::Theme;
use domain::view::{Scroll, SelectOp};
use domain::vt::{KeyInput, MouseInput, TermModes};

use crate::timing::{self, Milestone};

/// Le message d'un fil d'ouverture arrêté sans résultat (panique).
const OPENING_THREAD_STOPPED: &str = "le fil d'ouverture s'est arrêté";

/// Réveille la fenêtre en quittant le fil d'ouverture, résultat envoyé ou
/// panique : la fenêtre relit alors le canal (résultat, ou fil arrêté).
struct NotifyOnDrop(Arc<dyn Notify>);

impl Drop for NotifyOnDrop {
    fn drop(&mut self) {
        self.0.notify();
    }
}

/// Le `Notify` donné aux sessions : marque le jalon « premiers octets du
/// programme » au premier appel, puis transmet.
struct FirstNotify {
    inner: Arc<dyn Notify>,
    /// Le compteur d'octets de la session, une fois ouverte.
    counter: OnceLock<Arc<AtomicU64>>,
    seen: AtomicBool,
}

impl FirstNotify {
    /// Le jalon, la première fois que le compteur est non nul (pas sur un
    /// réveil de fin, de défilement ou de sélection).
    fn check(&self) {
        if self.seen.load(Ordering::Relaxed) {
            return;
        }
        let received = self
            .counter
            .get()
            .is_some_and(|counter| counter.load(Ordering::Relaxed) > 0);
        if received && !self.seen.swap(true, Ordering::Relaxed) {
            timing::milestone(Milestone::FirstBytes, None);
        }
    }
}

impl Notify for FirstNotify {
    fn notify(&self) {
        self.check();
        self.inner.notify();
    }
}

/// Saisies gardées au plus pendant l'ouverture (au-delà, jetées).
pub const MAX_QUEUED: usize = 1024;

/// Où en est le panneau.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneState {
    /// Pas encore de taille : rien n'est lancé.
    Waiting,
    /// Le shell se lance sur un autre fil ; les saisies attendent.
    Opening,
    Running,
    /// Le processus s'est terminé et le panneau reste ouvert (la dernière
    /// image reste affichée ; Entrée relance).
    Exited(ExitStatus),
    /// Le shell n'a pas pu être lancé : le message de l'erreur.
    Failed(String),
}

/// Ce que la fenêtre doit faire après `refresh` ou `poll_exit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneEvent {
    None,
    Close,
}

/// Une saisie faite pendant l'ouverture.
enum Queued {
    Key(KeyInput),
    Text(String),
    Paste(String),
}

/// Une ouverture en cours : la taille demandée et le résultat à venir.
struct Opening {
    size: GridSize,
    result: Receiver<Result<OpenedSession, OpenError>>,
}

/// La fabrique des sessions, partagée par les panneaux de la fenêtre (un
/// par onglet) : ses réglages (historique, curseur, réponses) sont ceux de
/// la dernière ouverture.
pub type SharedFactory = Arc<Mutex<Box<dyn SessionFactory>>>;

/// Un panneau : la session et ce qu'il faut pour la (re)lancer. Le shell
/// est lancé sur un autre fil (la détection et `SessionFactory::open`
/// prennent des centaines de millisecondes sous Windows) : le fil de
/// l'interface ne l'attend jamais.
pub struct Pane {
    sessions: SharedFactory,
    shells: Arc<dyn ShellDetector>,
    preferred: Option<String>,
    /// Le programme de `-e` : lancé à la place du shell (ni détection, ni
    /// shell préféré).
    command: Option<Profile>,
    /// Le dossier de départ du shell (`-d`), relances comprises.
    start_dir: Option<PathBuf>,
    close_on_exit: CloseOnExit,
    notify: Arc<dyn Notify>,
    /// Gardée après la fin du processus : sa dernière sortie peut arriver
    /// après le code de sortie.
    session: Option<Box<dyn TerminalSession>>,
    state: PaneState,
    size: Option<GridSize>,
    opening: Option<Opening>,
    /// Les saisies faites pendant l'ouverture, envoyées une fois ouvert.
    queued: VecDeque<Queued>,
    /// Le nom du profil de la dernière session ouverte.
    profile: Option<String>,
    /// Shell préféré introuvable (affiché par la présentation).
    pub missing_preferred: Option<String>,
    /// Les couleurs et la taille des cellules (en pixels) données à chaque
    /// session, pour ses réponses (OSC 4/10/11/12, CSI 14 t).
    colors: Option<Theme>,
    cell_pixels: Option<(u16, u16)>,
    /// L'historique à donner à la fabrique avant la prochaine ouverture.
    scrollback: Option<u32>,
    /// Le curseur réglé, pour les sessions ouvertes ensuite.
    cursor: Option<(CursorStyle, bool)>,
    /// Les octets reçus des sessions remplacées (relances) : le total du
    /// panneau ne recule jamais.
    past_bytes: u64,
}

impl Pane {
    /// Un panneau qui a sa propre fabrique et son propre détecteur (tests).
    #[cfg(test)]
    pub fn new(
        sessions: Box<dyn SessionFactory>,
        shells: Box<dyn ShellDetector>,
        preferred: Option<String>,
        close_on_exit: CloseOnExit,
        notify: Arc<dyn Notify>,
    ) -> Self {
        Self::shared(
            Arc::new(Mutex::new(sessions)),
            Arc::from(shells),
            preferred,
            close_on_exit,
            notify,
        )
    }

    /// Un panneau sur la fabrique et le détecteur partagés avec les autres
    /// panneaux de la fenêtre.
    pub fn shared(
        sessions: SharedFactory,
        shells: Arc<dyn ShellDetector>,
        preferred: Option<String>,
        close_on_exit: CloseOnExit,
        notify: Arc<dyn Notify>,
    ) -> Self {
        Self {
            sessions,
            shells,
            preferred,
            command: None,
            start_dir: None,
            close_on_exit,
            notify,
            session: None,
            state: PaneState::Waiting,
            size: None,
            opening: None,
            queued: VecDeque::new(),
            profile: None,
            missing_preferred: None,
            colors: None,
            cell_pixels: None,
            scrollback: None,
            cursor: None,
            past_bytes: 0,
        }
    }

    /// Les couleurs du thème, pour les réponses de la session (et des
    /// suivantes).
    pub fn set_colors(&mut self, theme: &Theme) {
        self.colors = Some(theme.clone());
        if let Some(session) = self.session.as_mut() {
            session.set_colors(theme);
        }
    }

    /// La taille d'une cellule en pixels, pour la session (et les suivantes).
    pub fn set_cell_pixels(&mut self, width: u16, height: u16) {
        self.cell_pixels = Some((width, height));
        if let Some(session) = self.session.as_mut() {
            session.set_cell_pixels(width, height);
        }
    }

    /// Ce que fera la fin du processus en cours et des suivants. Un
    /// processus déjà terminé n'est pas rejugé : le panneau garde sa bande
    /// de fin (la politique ne s'applique qu'au moment de la fin).
    pub fn set_close_on_exit(&mut self, policy: CloseOnExit) {
        self.close_on_exit = policy;
    }

    /// Le shell préféré, pour les sessions ouvertes ensuite.
    pub fn set_preferred(&mut self, preferred: Option<String>) {
        self.preferred = preferred;
    }

    /// Le programme à lancer à la place du shell (`-e`), pour les
    /// sessions ouvertes ensuite (relances comprises).
    pub fn set_command(&mut self, command: Option<Profile>) {
        self.command = command;
    }

    /// Le dossier de départ du shell (`-d`), pour les sessions ouvertes
    /// ensuite (relances comprises). Sans effet sur une commande (`-e`),
    /// qui porte déjà le sien.
    pub fn set_start_dir(&mut self, start_dir: Option<PathBuf>) {
        self.start_dir = start_dir;
    }

    /// L'historique des sessions ouvertes ensuite.
    pub fn set_scrollback(&mut self, lines: u32) {
        self.scrollback = Some(lines);
    }

    /// Le curseur réglé, pour la session en cours et les suivantes.
    pub fn set_default_cursor(&mut self, style: CursorStyle, blink: bool) {
        self.cursor = Some((style, blink));
        if let Some(session) = self.session.as_mut() {
            session.set_default_cursor(style, blink);
        }
    }

    pub fn state(&self) -> &PaneState {
        &self.state
    }

    /// Les octets reçus des programmes du panneau depuis sa création,
    /// relances comprises : ne recule jamais.
    pub fn bytes_received(&self) -> u64 {
        self.past_bytes
            + self
                .session
                .as_ref()
                .map_or(0, |session| session.bytes_received())
    }

    /// Retire la session en cours en gardant ses octets dans le total.
    fn take_session(&mut self) -> Option<Box<dyn TerminalSession>> {
        let old = self.session.take()?;
        self.past_bytes += old.bytes_received();
        Some(old)
    }

    /// Le nom du profil ouvert (le dernier, après une relance).
    pub fn profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    #[cfg(test)]
    fn queued_len(&self) -> usize {
        self.queued.len()
    }

    /// La zone a cette taille : ouvre la session la première fois,
    /// redimensionne ensuite (rien si la taille ne change pas ; pendant
    /// l'ouverture, appliquée une fois ouvert). Une taille dégénérée
    /// (fenêtre réduite) est ignorée par l'appelant.
    pub fn set_size(&mut self, size: GridSize) {
        if self.size == Some(size) {
            return;
        }
        log::debug!("taille de la grille : {} × {}", size.cols, size.rows);
        self.size = Some(size);
        if self.state == PaneState::Waiting {
            self.open();
        } else if let Some(session) = self.session.as_mut() {
            if let Err(error) = session.resize(size) {
                log::debug!("redimensionnement de la session : {error}");
            }
        }
    }

    /// Lance l'ouverture d'une session à la dernière taille connue, sur un
    /// autre fil ; le résultat est relu par [`Pane::poll_open`] après le
    /// réveil (`notify`) que le fil envoie en finissant.
    fn open(&mut self) {
        let Some(size) = self.size else {
            return;
        };
        let (sender, result) = mpsc::channel();
        let sessions = Arc::clone(&self.sessions);
        let shells = Arc::clone(&self.shells);
        let preferred = self.preferred.clone();
        let command = self.command.clone();
        let start_dir = self.start_dir.clone();
        let scrollback = self.scrollback;
        let cursor = self.cursor;
        // Les réponses de la session neuve partent du thème et de la
        // taille de cellule réglés (Unicorns et 0 à défaut).
        let replies = (self.colors.is_some() || self.cell_pixels.is_some()).then(|| {
            (
                self.colors.clone().unwrap_or_else(Theme::unicorns),
                self.cell_pixels.unwrap_or((0, 0)),
            )
        });
        let notify = Arc::clone(&self.notify);
        let spawned = thread::Builder::new()
            .name("ouverture du shell".into())
            .spawn(move || {
                // Après l'envoi (dernier lâché) : réveillée, la fenêtre
                // trouve le résultat.
                let _wake = NotifyOnDrop(Arc::clone(&notify));
                // Rangé ici, après le réveil : les variables sont lâchées
                // dans l'ordre inverse, donc l'expéditeur avant le réveil,
                // même en cas de panique. Capturé seulement, il serait
                // lâché avec la fermeture, après le réveil : la fenêtre
                // trouverait le canal encore ouvert et vide, croirait
                // l'ouverture en cours, et rien ne la réveillerait plus.
                let sender = sender;
                let start = Instant::now();
                if command.is_none() {
                    // Gardée en cache par l'adaptateur : seule la première
                    // coûte. Rien à détecter pour une commande (`-e`).
                    let count = shells.profiles().len();
                    log::debug!(
                        "détection des shells : {count} profil(s) en {:?}",
                        start.elapsed()
                    );
                }
                let opened = {
                    let mut factory = sessions.lock().unwrap_or_else(PoisonError::into_inner);
                    if let Some(lines) = scrollback {
                        factory.set_scrollback(lines);
                    }
                    if let Some((style, blink)) = cursor {
                        factory.set_default_cursor(style, blink);
                    }
                    if let Some((theme, cell_pixels)) = &replies {
                        factory.set_replies(theme, *cell_pixels);
                    }
                    let mut open = OpenSession {
                        factory: factory.as_mut(),
                        detector: shells.as_ref(),
                        start_dir,
                    };
                    let first = Arc::new(FirstNotify {
                        inner: Arc::clone(&notify),
                        counter: OnceLock::new(),
                        seen: AtomicBool::new(false),
                    });
                    let notify = Arc::clone(&first) as Arc<dyn Notify>;
                    let opened = match command {
                        Some(command) => open.launch(command, size, notify),
                        None => open.execute(preferred.as_deref(), size, notify),
                    };
                    if let Ok(opened) = &opened {
                        let _ = first.counter.set(opened.session.bytes_counter());
                        // Des octets ont pu arriver avant : vus maintenant.
                        first.check();
                    }
                    opened
                };
                if let Ok(opened) = &opened {
                    timing::milestone(Milestone::ProcessSpawned, Some(&opened.profile.name));
                    log::debug!(
                        "session « {} » ouverte en {:?} (dossier : {:?})",
                        opened.profile.name,
                        start.elapsed(),
                        opened.profile.cwd
                    );
                }
                // Le panneau a pu disparaître pendant l'ouverture : la
                // session est alors fermée ici.
                if let Err(mpsc::SendError(Ok(mut orphan))) = sender.send(opened) {
                    orphan.session.close();
                }
            });
        match spawned {
            Ok(_) => {
                self.state = PaneState::Opening;
                self.opening = Some(Opening { size, result });
            }
            Err(error) => {
                log::warn!("fil d'ouverture du shell : {error}");
                self.state = PaneState::Failed(format!("fil d'ouverture : {error}"));
            }
        }
    }

    /// Reçoit la session ouverte par le fil, si elle est prête : la taille
    /// demandée entre-temps est appliquée et les saisies en attente sont
    /// envoyées.
    pub fn poll_open(&mut self) {
        let Some(opening) = &self.opening else {
            return;
        };
        let opened = match opening.result.try_recv() {
            Ok(Ok(opened)) => Ok(opened),
            Ok(Err(error)) => Err(error.to_string()),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(OPENING_THREAD_STOPPED.to_string()),
        };
        let opened_size = opening.size;
        self.opening = None;
        match opened {
            Ok(opened) => self.opened(opened, opened_size),
            Err(message) => {
                log::warn!("ouverture de la session : {message}");
                self.queued.clear();
                self.state = PaneState::Failed(message);
            }
        }
    }

    fn opened(&mut self, opened: OpenedSession, opened_size: GridSize) {
        let mut session = opened.session;
        if let Some(theme) = &self.colors {
            session.set_colors(theme);
        }
        if let Some((width, height)) = self.cell_pixels {
            session.set_cell_pixels(width, height);
        }
        // Réglé pendant l'ouverture : la fabrique avait lu l'ancien.
        if let Some((style, blink)) = self.cursor {
            session.set_default_cursor(style, blink);
        }
        if let Some(size) = self.size.filter(|&size| size != opened_size) {
            if let Err(error) = session.resize(size) {
                log::debug!("redimensionnement de la session : {error}");
            }
        }
        // Une session encore là (ne devrait pas) : ses octets restent comptés.
        if let Some(mut old) = self.take_session() {
            old.close();
        }
        self.session = Some(session);
        self.profile = Some(opened.profile.name);
        self.missing_preferred = opened.missing_preferred;
        self.state = PaneState::Running;
        while let Some(queued) = self.queued.pop_front() {
            match queued {
                Queued::Key(input) => self.key(&input),
                Queued::Text(text) => self.text(&text),
                Queued::Paste(text) => self.paste(&text),
            }
        }
    }

    /// Si le processus vient de se terminer, applique `close_on_exit` :
    /// `Close` (une seule fois), ou passe en `Exited`. Ne copie pas la
    /// grille : utilisable quand aucune image ne sera dessinée (fenêtre
    /// réduite). Reçoit d'abord une ouverture finie.
    pub fn poll_exit(&mut self) -> PaneEvent {
        self.poll_open();
        if self.state != PaneState::Running {
            return PaneEvent::None;
        }
        let Some(status) = self.session.as_ref().and_then(|s| s.exit_status()) else {
            return PaneEvent::None;
        };
        log::info!("le processus s'est terminé : {status:?}");
        self.state = PaneState::Exited(status);
        if should_close(self.close_on_exit, status) {
            PaneEvent::Close
        } else {
            PaneEvent::None
        }
    }

    /// Copie la grille de la session dans `grid` ; si le processus vient de
    /// se terminer, applique `close_on_exit` (voir [`Pane::poll_exit`]).
    pub fn refresh(&mut self, grid: &mut GridBuffer) -> PaneEvent {
        self.poll_open();
        if let Some(session) = self.session.as_ref() {
            session.snapshot_into(grid);
        }
        self.poll_exit()
    }

    /// Garde une saisie faite pendant l'ouverture (dans la limite).
    fn enqueue(&mut self, queued: Queued) {
        if self.queued.len() < MAX_QUEUED {
            self.queued.push_back(queued);
        } else {
            log::debug!("saisie jetée : le shell n'est pas encore ouvert");
        }
    }

    /// Envoie une touche à la session en cours (gardée pendant
    /// l'ouverture). En `Exited` ou `Failed`, Entrée relance la session
    /// (même taille) ; les autres touches sont ignorées.
    pub fn key(&mut self, input: &KeyInput) {
        match self.state {
            PaneState::Running => {
                if let Some(session) = self.session.as_mut() {
                    if let Err(error) = session.send_key(input) {
                        log::debug!("touche non envoyée : {error}");
                    }
                }
            }
            PaneState::Opening => self.enqueue(Queued::Key(input.clone())),
            PaneState::Exited(_) | PaneState::Failed(_) => {
                if input.key == Key::Named(NamedKey::Enter) {
                    self.restart();
                }
            }
            PaneState::Waiting => {}
        }
    }

    /// Texte validé par l'IME (écrit tel quel ; gardé pendant
    /// l'ouverture).
    pub fn text(&mut self, text: &str) {
        match self.state {
            PaneState::Running => {
                if let Some(session) = self.session.as_mut() {
                    if let Err(error) = session.write(text.as_bytes()) {
                        log::debug!("texte non envoyé : {error}");
                    }
                }
            }
            PaneState::Opening => self.enqueue(Queued::Text(text.to_string())),
            _ => {}
        }
    }

    /// La session en cours, seulement en `Running`.
    fn running(&mut self) -> Option<&mut Box<dyn TerminalSession>> {
        if self.state == PaneState::Running {
            self.session.as_mut()
        } else {
            None
        }
    }

    /// Les modes du terminal (les défauts hors d'une session en cours).
    pub fn modes(&self) -> TermModes {
        match (&self.state, &self.session) {
            (PaneState::Running, Some(session)) => session.modes(),
            _ => TermModes::default(),
        }
    }

    /// Déplace la vue dans l'historique (session en cours seulement).
    pub fn scroll(&mut self, scroll: Scroll) {
        if let Some(session) = self.running() {
            session.scroll(scroll);
        }
    }

    /// Commence, étend ou efface la sélection (session en cours seulement).
    pub fn select(&mut self, op: SelectOp) {
        if let Some(session) = self.running() {
            session.select(op);
        }
    }

    /// Le texte sélectionné, s'il y en a un (session en cours seulement).
    pub fn selection_text(&self) -> Option<String> {
        match (&self.state, &self.session) {
            (PaneState::Running, Some(session)) => session.selection_text(),
            _ => None,
        }
    }

    /// Une sélection non vide existe (session en cours seulement).
    pub fn has_selection(&self) -> bool {
        match (&self.state, &self.session) {
            (PaneState::Running, Some(session)) => session.has_selection(),
            _ => false,
        }
    }

    /// Un événement souris pour l'application (session en cours
    /// seulement : il n'a de sens qu'au moment où il arrive).
    pub fn mouse(&mut self, input: &MouseInput) {
        if let Some(session) = self.running() {
            if let Err(error) = session.send_mouse(input) {
                log::debug!("souris non envoyée : {error}");
            }
        }
    }

    /// Colle du texte (gardé pendant l'ouverture, comme les touches).
    pub fn paste(&mut self, text: &str) {
        match self.state {
            PaneState::Running => {
                if let Some(session) = self.session.as_mut() {
                    if let Err(error) = session.paste(text) {
                        log::debug!("collage non envoyé : {error}");
                    }
                }
            }
            PaneState::Opening => self.enqueue(Queued::Paste(text.to_string())),
            _ => {}
        }
    }

    /// La fenêtre prend ou perd le focus (session en cours seulement).
    pub fn focus_changed(&mut self, focused: bool) {
        if let Some(session) = self.running() {
            if let Err(error) = session.focus_changed(focused) {
                log::debug!("focus non envoyé : {error}");
            }
        }
    }

    /// Le titre demandé par le programme, s'il y en a un.
    pub fn title(&self) -> Option<String> {
        self.session.as_ref().and_then(|session| session.title())
    }

    /// Le dossier courant annoncé par le shell (OSC 7), s'il en a annoncé
    /// un. Son existence n'est pas vérifiée.
    pub fn current_dir(&self) -> Option<PathBuf> {
        self.session
            .as_ref()
            .and_then(|session| session.current_dir())
    }

    /// Ferme l'ancienne session et en lance une nouvelle.
    fn restart(&mut self) {
        if let Some(mut old) = self.take_session() {
            old.close();
        }
        self.open();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chrome::ChromeState;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Condvar, Mutex};
    use std::time::Duration;

    use application::errors::SessionError;
    use application::fakes::{CountingNotify, FakeSessionFactory, FakeShellDetector};
    use domain::cursor::CursorStyle;
    use domain::keys::Mods;
    use domain::profile::Profile;

    const SIZE: GridSize = GridSize { cols: 80, rows: 24 };

    /// Une barrière : fermée, l'ouverture d'une session attend qu'on
    /// l'ouvre (pour voir le panneau pendant l'ouverture).
    #[derive(Default)]
    struct Gate {
        closed: Mutex<bool>,
        changed: Condvar,
    }

    impl Gate {
        fn set_closed(&self, closed: bool) {
            *self.closed.lock().expect("barrière") = closed;
            self.changed.notify_all();
        }

        fn wait(&self) {
            let mut closed = self.closed.lock().expect("barrière");
            while *closed {
                closed = self.changed.wait(closed).expect("barrière");
            }
        }
    }

    /// La fabrique partagée avec le test (une fois dans la `Box` du
    /// panneau, elle ne se relirait plus), derrière une barrière.
    struct Shared {
        factory: Arc<Mutex<FakeSessionFactory>>,
        gate: Arc<Gate>,
        /// La prochaine ouverture panique (fil d'ouverture arrêté).
        panics: Arc<AtomicBool>,
    }

    impl SessionFactory for Shared {
        fn open(
            &mut self,
            profile: &Profile,
            size: GridSize,
            notify: Arc<dyn Notify>,
        ) -> Result<Box<dyn TerminalSession>, SessionError> {
            self.gate.wait();
            if self.panics.load(Ordering::SeqCst) {
                panic!("fabrique en panne (voulu par le test)");
            }
            self.factory
                .lock()
                .expect("fabrique")
                .open(profile, size, notify)
        }

        fn set_scrollback(&mut self, lines: u32) {
            self.factory.lock().expect("fabrique").set_scrollback(lines);
        }

        fn set_replies(&mut self, theme: &Theme, cell_pixels: (u16, u16)) {
            self.factory
                .lock()
                .expect("fabrique")
                .set_replies(theme, cell_pixels);
        }

        fn set_default_cursor(&mut self, style: CursorStyle, blink: bool) {
            self.factory
                .lock()
                .expect("fabrique")
                .set_default_cursor(style, blink);
        }
    }

    struct Setup {
        pane: Pane,
        factory: Arc<Mutex<FakeSessionFactory>>,
        gate: Arc<Gate>,
        panics: Arc<AtomicBool>,
        notify: Arc<CountingNotify>,
    }

    impl Setup {
        /// Attend la fin de l'ouverture en cours (le fil d'ouverture).
        fn settle(&mut self) {
            for _ in 0..5000 {
                self.pane.poll_open();
                if self.pane.state() != &PaneState::Opening {
                    return;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            panic!("l'ouverture ne finit pas");
        }

        fn opened(&self) -> Vec<(String, GridSize)> {
            self.factory.lock().expect("fabrique").opened().to_vec()
        }

        fn handle(&self) -> application::fakes::FakeSessionHandle {
            self.factory
                .lock()
                .expect("fabrique")
                .last_handle()
                .expect("une session ouverte")
        }
    }

    fn setup_with(
        preferred: Option<&str>,
        close_on_exit: CloseOnExit,
        factory: FakeSessionFactory,
    ) -> Setup {
        let factory = Arc::new(Mutex::new(factory));
        let gate = Arc::new(Gate::default());
        let panics = Arc::new(AtomicBool::new(false));
        let notify = Arc::new(CountingNotify::default());
        let shells = FakeShellDetector(vec![
            Profile::new("pwsh", "pwsh.exe"),
            Profile::new("cmd", "cmd.exe"),
        ]);
        let pane = Pane::new(
            Box::new(Shared {
                factory: Arc::clone(&factory),
                gate: Arc::clone(&gate),
                panics: Arc::clone(&panics),
            }),
            Box::new(shells),
            preferred.map(str::to_string),
            close_on_exit,
            Arc::clone(&notify) as Arc<dyn Notify>,
        );
        Setup {
            pane,
            factory,
            gate,
            panics,
            notify,
        }
    }

    fn setup(close_on_exit: CloseOnExit) -> Setup {
        setup_with(None, close_on_exit, FakeSessionFactory::default())
    }

    fn char_key(c: char) -> KeyInput {
        KeyInput {
            key: Key::Char(c),
            mods: Mods::NONE,
            text: Some(c.to_string()),
            altgr: false,
            keypad: false,
        }
    }

    fn enter() -> KeyInput {
        KeyInput {
            key: Key::Named(NamedKey::Enter),
            mods: Mods::NONE,
            text: None,
            altgr: false,
            keypad: false,
        }
    }

    fn exited(code: i32) -> PaneState {
        PaneState::Exited(ExitStatus { code: Some(code) })
    }

    #[test]
    fn rien_n_est_ouvert_avant_la_premiere_taille() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.key(&char_key('a'));
        s.pane.text("abc");
        let mut grid = GridBuffer::new(GridSize::MIN);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::None);
        assert!(s.opened().is_empty());
        assert_eq!(s.pane.state(), &PaneState::Waiting);
        assert_eq!(s.pane.title(), None);
    }

    #[test]
    fn la_premiere_taille_ouvre_le_premier_profil() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
        s.settle();
        assert_eq!(s.opened(), vec![("pwsh".to_string(), SIZE)]);
        assert_eq!(s.pane.state(), &PaneState::Running);
        assert_eq!(s.pane.missing_preferred, None);
        assert_eq!(s.pane.profile(), Some("pwsh"));
    }

    #[test]
    fn la_commande_l_emporte_sur_le_shell_prefere_et_sert_aux_relances() {
        let mut s = setup_with(
            Some("cmd"),
            CloseOnExit::OnSuccess,
            FakeSessionFactory::default(),
        );
        let mut htop = Profile::new("htop", "/usr/bin/htop");
        htop.args = vec!["-d".into(), "10".into()];
        s.pane.set_command(Some(htop.clone()));
        s.pane.set_size(SIZE);
        s.settle();
        assert_eq!(s.opened(), vec![("htop".to_string(), SIZE)]);
        assert_eq!(s.pane.profile(), Some("htop"));
        assert_eq!(s.pane.missing_preferred, None);

        // Fin en erreur, Entrée : la même commande est relancée.
        let mut grid = GridBuffer::new(GridSize::MIN);
        s.handle().exit(1);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::None);
        assert_eq!(s.pane.state(), &exited(1));
        s.pane.key(&enter());
        s.settle();
        assert_eq!(
            s.opened(),
            vec![("htop".to_string(), SIZE), ("htop".to_string(), SIZE)]
        );
        // Le programme et ses arguments, tels quels, aux deux ouvertures.
        let profiles = s
            .factory
            .lock()
            .expect("fabrique")
            .opened_profiles()
            .to_vec();
        assert_eq!(profiles, vec![htop.clone(), htop]);
    }

    #[test]
    fn le_dossier_de_depart_va_au_shell_et_aux_relances() {
        let mut s = setup(CloseOnExit::OnSuccess);
        let dir = PathBuf::from("/explorateur");
        s.pane.set_start_dir(Some(dir.clone()));
        s.pane.set_size(SIZE);
        s.settle();
        assert_eq!(s.pane.profile(), Some("pwsh"));

        // Fin en erreur, Entrée : le shell relancé part du même dossier.
        let mut grid = GridBuffer::new(GridSize::MIN);
        s.handle().exit(1);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::None);
        s.pane.key(&enter());
        s.settle();
        let cwds: Vec<_> = s
            .factory
            .lock()
            .expect("fabrique")
            .opened_profiles()
            .iter()
            .map(|profile| profile.cwd.clone())
            .collect();
        assert_eq!(cwds, vec![Some(dir.clone()), Some(dir)]);
    }

    #[test]
    fn les_octets_recus_ne_reculent_pas_a_la_relance() {
        let mut s = setup(CloseOnExit::OnSuccess);
        assert_eq!(s.pane.bytes_received(), 0);
        s.pane.set_size(SIZE);
        s.settle();
        s.handle().print("licorne");
        assert_eq!(s.pane.bytes_received(), 7);
        let mut grid = GridBuffer::new(GridSize::MIN);
        s.handle().exit(1);
        s.pane.refresh(&mut grid);
        // Entrée relance : la nouvelle session repart de zéro, pas le total.
        s.pane.key(&enter());
        s.settle();
        assert_eq!(s.opened().len(), 2);
        assert_eq!(s.handle().exit_status(), None);
        assert_eq!(s.pane.bytes_received(), 7);
        s.handle().print("ab");
        assert_eq!(s.pane.bytes_received(), 9);
    }

    #[test]
    fn la_meme_taille_ne_fait_rien_une_autre_redimensionne() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
        s.settle();
        s.pane.set_size(SIZE);
        s.settle();
        assert_eq!(s.opened().len(), 1);
        assert_eq!(s.handle().size(), SIZE);
        let bigger = GridSize {
            cols: 100,
            rows: 30,
        };
        s.pane.set_size(bigger);
        s.settle();
        assert_eq!(s.opened().len(), 1);
        assert_eq!(s.handle().size(), bigger);
    }

    #[test]
    fn une_touche_arrive_dans_la_grille() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
        s.settle();
        s.pane.key(&char_key('x'));
        s.pane.text("yz");
        let mut grid = GridBuffer::new(GridSize::MIN);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::None);
        assert_eq!(grid.size(), SIZE);
        assert!(
            grid.row_text(0).starts_with("xyz"),
            "{:?}",
            grid.row_text(0)
        );
        assert!(s.notify.count() > 0);
    }

    #[test]
    fn un_shell_prefere_absent_ouvre_le_premier_et_le_dit() {
        let mut s = setup_with(
            Some("zsh"),
            CloseOnExit::OnSuccess,
            FakeSessionFactory::default(),
        );
        s.pane.set_size(SIZE);
        s.settle();
        assert_eq!(s.opened(), vec![("pwsh".to_string(), SIZE)]);
        assert_eq!(s.pane.missing_preferred.as_deref(), Some("zsh"));
    }

    #[test]
    fn fin_avec_succes_ferme_le_panneau() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
        s.settle();
        s.handle().exit(0);
        let mut grid = GridBuffer::new(GridSize::MIN);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::Close);
    }

    #[test]
    fn fin_en_erreur_garde_le_panneau_et_entree_relance() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
        s.settle();
        s.pane.key(&char_key('x'));
        let mut grid = GridBuffer::new(GridSize::MIN);
        s.pane.refresh(&mut grid);
        s.handle().exit(1);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::None);
        assert_eq!(s.pane.state(), &exited(1));
        assert!(grid.row_text(0).starts_with('x'));

        // Une touche ordinaire ne fait rien.
        s.pane.key(&char_key('y'));
        s.pane.text("z");
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::None);
        assert_eq!(s.opened().len(), 1);
        assert!(grid.row_text(0).starts_with('x'));
        assert!(!grid.row_text(0).contains('y'));
        assert_eq!(s.pane.state(), &exited(1));

        // Entrée relance, à la même taille.
        s.pane.key(&enter());
        s.settle();
        assert_eq!(
            s.opened(),
            vec![("pwsh".to_string(), SIZE), ("pwsh".to_string(), SIZE)]
        );
        assert_eq!(s.pane.state(), &PaneState::Running);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::None);
        assert!(!grid.row_text(0).contains('x'));
    }

    #[test]
    fn jamais_garde_le_panneau_meme_apres_un_succes() {
        let mut s = setup(CloseOnExit::Never);
        s.pane.set_size(SIZE);
        s.settle();
        s.handle().exit(0);
        let mut grid = GridBuffer::new(GridSize::MIN);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::None);
        assert_eq!(s.pane.state(), &exited(0));
    }

    #[test]
    fn toujours_ferme_meme_apres_une_erreur() {
        let mut s = setup(CloseOnExit::Always);
        s.pane.set_size(SIZE);
        s.settle();
        s.handle().exit(1);
        let mut grid = GridBuffer::new(GridSize::MIN);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::Close);
    }

    #[test]
    fn la_fin_se_voit_sans_copier_la_grille_et_une_seule_fois() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
        s.settle();
        assert_eq!(s.pane.poll_exit(), PaneEvent::None);
        s.handle().exit(0);
        assert_eq!(s.pane.poll_exit(), PaneEvent::Close);
        assert_eq!(s.pane.poll_exit(), PaneEvent::None);
        let mut grid = GridBuffer::new(GridSize::MIN);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::None);
    }

    #[test]
    fn la_fin_en_erreur_par_poll_exit() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
        s.settle();
        s.handle().exit(3);
        assert_eq!(s.pane.poll_exit(), PaneEvent::None);
        assert_eq!(s.pane.state(), &exited(3));
    }

    #[test]
    fn une_fabrique_qui_refuse_donne_failed_et_entree_reessaie() {
        let refused = SessionError::Spawn {
            program: "pwsh.exe".into(),
            reason: "introuvable".into(),
        };
        // Champs privés : pas de `..Default::default()` hors d'`application`.
        let mut factory = FakeSessionFactory::default();
        factory.refuse = Some(refused);
        let mut s = setup_with(None, CloseOnExit::OnSuccess, factory);
        s.pane.set_size(SIZE);
        s.settle();
        assert_eq!(
            s.pane.state(),
            &PaneState::Failed(
                "profil « pwsh » : impossible de lancer « pwsh.exe » : introuvable".into()
            )
        );
        let mut grid = GridBuffer::new(GridSize::MIN);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::None);

        // Une touche ordinaire ne réessaie pas.
        s.factory.lock().expect("fabrique").refuse = None;
        s.pane.key(&char_key('a'));
        assert!(matches!(s.pane.state(), PaneState::Failed(_)));
        assert!(s.opened().is_empty());

        s.pane.key(&enter());

        s.settle();
        assert_eq!(s.pane.state(), &PaneState::Running);
        assert_eq!(s.opened(), vec![("pwsh".to_string(), SIZE)]);
    }

    #[test]
    fn le_titre_vient_de_la_session() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
        s.settle();
        assert_eq!(s.pane.title(), None);
        s.handle().set_title("vim notes.md");
        assert_eq!(s.pane.title().as_deref(), Some("vim notes.md"));
    }

    #[test]
    fn l_ouverture_ne_bloque_pas_et_les_touches_attendent() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.gate.set_closed(true);
        s.pane.set_size(SIZE);
        assert_eq!(s.pane.state(), &PaneState::Opening);
        s.pane.key(&char_key('a'));
        s.pane.text("bc");
        s.pane.key(&char_key('d'));
        let mut grid = GridBuffer::new(GridSize::MIN);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::None);
        assert_eq!(s.pane.state(), &PaneState::Opening);
        assert!(s.opened().is_empty());

        s.gate.set_closed(false);
        s.settle();
        assert_eq!(s.pane.state(), &PaneState::Running);
        s.pane.refresh(&mut grid);
        assert!(
            grid.row_text(0).starts_with("abcd"),
            "{:?}",
            grid.row_text(0)
        );
    }

    #[test]
    fn la_fin_de_l_ouverture_reveille_la_fenetre() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.gate.set_closed(true);
        s.pane.set_size(SIZE);
        assert_eq!(s.notify.count(), 0);
        s.gate.set_closed(false);
        for _ in 0..5000 {
            if s.notify.count() > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(s.notify.count() > 0);
        s.settle();
        assert_eq!(s.pane.state(), &PaneState::Running);
    }

    #[test]
    fn une_taille_changee_pendant_l_ouverture_est_appliquee_ensuite() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.gate.set_closed(true);
        s.pane.set_size(SIZE);
        let bigger = GridSize {
            cols: 120,
            rows: 40,
        };
        s.pane.set_size(bigger);
        s.gate.set_closed(false);
        s.settle();
        assert_eq!(s.opened(), vec![("pwsh".to_string(), SIZE)]);
        assert_eq!(s.handle().size(), bigger);
    }

    #[test]
    fn la_relance_passe_aussi_par_le_fil() {
        let mut s = setup(CloseOnExit::Never);
        s.pane.set_size(SIZE);
        s.settle();
        s.handle().exit(0);
        let mut grid = GridBuffer::new(GridSize::MIN);
        s.pane.refresh(&mut grid);
        assert_eq!(s.pane.state(), &exited(0));

        s.gate.set_closed(true);
        s.pane.key(&enter());
        assert_eq!(s.pane.state(), &PaneState::Opening);
        // Une seconde Entrée pendant l'ouverture va à la file, pas à une
        // seconde relance.
        s.pane.key(&enter());
        s.gate.set_closed(false);
        s.settle();
        assert_eq!(s.pane.state(), &PaneState::Running);
        assert_eq!(s.opened().len(), 2);
    }

    #[test]
    fn un_echec_jette_les_touches_en_attente() {
        let mut factory = FakeSessionFactory::default();
        factory.refuse = Some(SessionError::Exited);
        let mut s = setup_with(None, CloseOnExit::OnSuccess, factory);
        s.gate.set_closed(true);
        s.pane.set_size(SIZE);
        s.pane.key(&char_key('z'));
        s.gate.set_closed(false);
        s.settle();
        assert!(matches!(s.pane.state(), PaneState::Failed(_)));

        s.factory.lock().expect("fabrique").refuse = None;
        s.pane.key(&enter());
        s.settle();
        assert_eq!(s.pane.state(), &PaneState::Running);
        let mut grid = GridBuffer::new(GridSize::MIN);
        s.pane.refresh(&mut grid);
        assert!(!grid.row_text(0).contains('z'));
    }

    #[test]
    fn la_file_d_attente_est_bornee_et_garde_les_premieres_dans_l_ordre() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.gate.set_closed(true);
        // Une ligne assez large pour tout voir.
        let wide = GridSize {
            cols: 2048,
            rows: 2,
        };
        s.pane.set_size(wide);
        let letter = |i: usize| char::from(b'a' + (i % 26) as u8);
        for i in 0..MAX_QUEUED + 10 {
            s.pane.key(&char_key(letter(i)));
        }
        assert_eq!(s.pane.queued_len(), MAX_QUEUED);
        s.gate.set_closed(false);
        s.settle();
        assert_eq!(s.pane.queued_len(), 0);
        let mut grid = GridBuffer::new(GridSize::MIN);
        s.pane.refresh(&mut grid);
        let expected: String = (0..MAX_QUEUED).map(letter).collect();
        assert_eq!(grid.row_text(0).trim_end(), expected);
    }

    #[test]
    fn un_fil_d_ouverture_qui_panique_donne_failed_et_reveille() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.panics.store(true, Ordering::SeqCst);
        s.pane.set_size(SIZE);
        s.settle();
        assert_eq!(
            s.pane.state(),
            &PaneState::Failed("le fil d'ouverture s'est arrêté".into())
        );
        assert!(s.notify.count() > 0, "la fenêtre doit être réveillée");
        let state = ChromeState::new(None, s.pane.state(), None, None);
        assert!(state
            .warning
            .as_deref()
            .is_some_and(|w| w.contains("le fil d'ouverture s'est arrêté")));

        // La fabrique reste utilisable (verrou empoisonné repris).
        s.panics.store(false, Ordering::SeqCst);
        s.pane.key(&enter());
        s.settle();
        assert_eq!(s.pane.state(), &PaneState::Running);
    }

    #[test]
    fn un_panneau_lache_pendant_l_ouverture_ferme_la_session_ouverte_ensuite() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.gate.set_closed(true);
        s.pane.set_size(SIZE);
        let Setup {
            pane,
            factory,
            gate,
            ..
        } = s;
        drop(pane);
        gate.set_closed(false);
        let mut closed = None;
        for _ in 0..5000 {
            let handle = factory.lock().expect("fabrique").last_handle();
            if let Some(status) = handle.and_then(|h| h.exit_status()) {
                closed = Some(status);
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(closed, Some(ExitStatus { code: None }));
    }

    // --- Jalon 4a : vue, sélection, souris, collage, focus. ---

    use application::fakes::FakeInput;
    use domain::view::{Scroll, SelectKind, SelectOp, Side, ViewPoint};
    use domain::vt::{MouseAction, MouseButton, MouseInput, MouseTracking, TermModes};

    fn at(row: u16, col: u16) -> ViewPoint {
        ViewPoint {
            row,
            col,
            side: Side::Left,
        }
    }

    fn click() -> MouseInput {
        MouseInput {
            action: MouseAction::Press(MouseButton::Left),
            row: 0,
            col: 1,
            mods: Mods::NONE,
        }
    }

    #[test]
    fn hors_d_une_session_en_cours_rien_ne_passe() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.scroll(Scroll::PageUp);
        s.pane.select(SelectOp::Clear);
        s.pane.mouse(&click());
        s.pane.focus_changed(true);
        s.pane.paste("x");
        assert_eq!(s.pane.selection_text(), None);
        assert_eq!(s.pane.modes(), TermModes::default());
        assert!(s.opened().is_empty());
    }

    #[test]
    fn les_passe_plats_vont_a_la_session() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(GridSize { cols: 10, rows: 2 });
        s.settle();
        let handle = s.handle();
        let modes = TermModes {
            mouse: MouseTracking::Drag,
            ..TermModes::default()
        };
        handle.set_modes(modes);
        assert_eq!(s.pane.modes(), modes);
        handle.print("a\nb\nc\nd");

        s.pane.scroll(Scroll::Lines(1));
        let mut grid = GridBuffer::new(GridSize::MIN);
        s.pane.refresh(&mut grid);
        assert_eq!(grid.scroll.offset, 1);
        assert_eq!(grid.row_text(0), "b");

        s.pane.select(SelectOp::Start {
            at: at(0, 0),
            kind: SelectKind::Line,
        });
        assert_eq!(s.pane.selection_text().as_deref(), Some("b"));
        assert_eq!(handle.select_ops().len(), 1);

        s.pane.mouse(&click());
        s.pane.focus_changed(false);
        s.pane.paste("collé");
        assert_eq!(
            handle.inputs(),
            [
                FakeInput::Mouse(click()),
                FakeInput::Focus(false),
                FakeInput::Paste("collé".into()),
            ]
        );
        // Le collage a ramené la vue en bas et effacé la sélection.
        s.pane.refresh(&mut grid);
        assert_eq!(grid.scroll.offset, 0);
        assert_eq!(s.pane.selection_text(), None);
    }

    #[test]
    fn un_collage_pendant_l_ouverture_attend_dans_l_ordre() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.gate.set_closed(true);
        s.pane.set_size(SIZE);
        s.pane.key(&char_key('a'));
        s.pane.paste("bc");
        s.pane.key(&char_key('d'));
        // La souris et le focus ne sont pas gardés : ils n'ont de sens
        // qu'au moment où ils arrivent.
        s.pane.mouse(&click());
        s.pane.focus_changed(true);
        s.gate.set_closed(false);
        s.settle();
        let mut grid = GridBuffer::new(GridSize::MIN);
        s.pane.refresh(&mut grid);
        assert!(
            grid.row_text(0).starts_with("abcd"),
            "{:?}",
            grid.row_text(0)
        );
        assert_eq!(s.handle().inputs(), [FakeInput::Paste("bc".into())]);
    }

    #[test]
    fn la_selection_existe_sans_en_lire_le_texte() {
        let mut s = setup(CloseOnExit::OnSuccess);
        assert!(!s.pane.has_selection());
        s.pane.set_size(GridSize { cols: 10, rows: 2 });
        s.settle();
        s.handle().print("abc");
        assert!(!s.pane.has_selection());
        s.pane.select(SelectOp::Start {
            at: at(0, 0),
            kind: SelectKind::Line,
        });
        assert!(s.pane.has_selection());
    }

    /// Un `Notify` lent : il note qu'il a été appelé, puis tarde à rendre
    /// la main (comme une boucle d'événements chargée).
    struct SlowNotify(AtomicBool);

    impl Notify for SlowNotify {
        fn notify(&self) {
            self.0.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    /// Réveillée par un fil d'ouverture qui a paniqué, la fenêtre doit
    /// trouver le canal déjà fermé : sinon elle croit l'ouverture en cours
    /// et plus rien ne la réveille.
    #[test]
    fn apres_une_panique_le_reveil_trouve_le_canal_ferme() {
        let factory = Arc::new(Mutex::new(FakeSessionFactory::default()));
        let notify = Arc::new(SlowNotify(AtomicBool::new(false)));
        let mut pane = Pane::new(
            Box::new(Shared {
                factory,
                gate: Arc::new(Gate::default()),
                panics: Arc::new(AtomicBool::new(true)),
            }),
            Box::new(FakeShellDetector(vec![Profile::new("pwsh", "pwsh.exe")])),
            None,
            CloseOnExit::OnSuccess,
            Arc::clone(&notify) as Arc<dyn Notify>,
        );
        pane.set_size(SIZE);
        for _ in 0..5000 {
            if notify.0.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(notify.0.load(Ordering::SeqCst), "pas de réveil");
        pane.poll_open();
        assert_eq!(
            pane.state(),
            &PaneState::Failed(OPENING_THREAD_STOPPED.into())
        );
    }

    fn nuit() -> domain::theme::Theme {
        domain::theme::Theme {
            name: "Nuit".into(),
            ..domain::theme::Theme::unicorns()
        }
    }

    #[test]
    fn les_couleurs_et_les_cellules_vont_a_la_session_meme_ouverte_ensuite() {
        let mut s = setup(CloseOnExit::Never);
        // Avant l'ouverture : gardées, données à la session à son arrivée.
        s.pane.set_colors(&nuit());
        s.pane.set_cell_pixels(14, 28);
        s.pane.set_size(SIZE);
        s.settle();
        assert_eq!(s.handle().colors(), Some(nuit()));
        assert_eq!(s.handle().cell_pixels(), Some((14, 28)));
        // Ensuite : transmises tout de suite.
        s.pane.set_colors(&domain::theme::Theme::unicorns());
        s.pane.set_cell_pixels(10, 20);
        assert_eq!(s.handle().colors(), Some(domain::theme::Theme::unicorns()));
        assert_eq!(s.handle().cell_pixels(), Some((10, 20)));
        // Et à une session relancée.
        s.handle().exit(0);
        let mut grid = GridBuffer::new(GridSize::MIN);
        s.pane.refresh(&mut grid);
        s.pane.key(&enter());
        s.settle();
        assert_eq!(s.opened().len(), 2);
        assert_eq!(s.handle().colors(), Some(domain::theme::Theme::unicorns()));
        assert_eq!(s.handle().cell_pixels(), Some((10, 20)));
    }

    #[test]
    fn la_fin_du_processus_suit_le_reglage_change() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
        s.settle();
        s.pane.set_close_on_exit(CloseOnExit::Never);
        s.handle().exit(0);
        let mut grid = GridBuffer::new(GridSize::MIN);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::None);
        assert_eq!(s.pane.state(), &exited(0));
    }

    #[test]
    fn le_shell_et_l_historique_changes_valent_pour_la_session_suivante() {
        let mut s = setup(CloseOnExit::Never);
        s.pane.set_size(SIZE);
        s.settle();
        s.pane.set_preferred(Some("cmd".into()));
        s.pane.set_scrollback(500);
        // La session en cours ne change pas.
        assert_eq!(s.opened(), vec![("pwsh".to_string(), SIZE)]);
        s.handle().exit(0);
        let mut grid = GridBuffer::new(GridSize::MIN);
        s.pane.refresh(&mut grid);
        s.pane.key(&enter());
        s.settle();
        assert_eq!(s.opened()[1], ("cmd".to_string(), SIZE));
        assert_eq!(s.factory.lock().expect("fabrique").scrollback(), Some(500));
    }

    /// Le thème et la taille de cellule vont à la fabrique avant
    /// l'ouverture : la session neuve répond juste dès sa première question.
    #[test]
    fn la_fabrique_recoit_les_couleurs_avant_d_ouvrir() {
        let mut s = setup(CloseOnExit::Never);
        let theme = Theme {
            background: domain::color::Rgb::hex(0x101820),
            ..Theme::unicorns()
        };
        s.pane.set_colors(&theme);
        s.pane.set_cell_pixels(10, 21);
        s.pane.set_size(SIZE);
        s.settle();
        // Ceux en vigueur au moment même de l'ouverture.
        assert_eq!(
            s.factory.lock().expect("fabrique").replies_at_open(),
            &[Some((theme, (10, 21)))]
        );
    }

    /// Le curseur réglé va à la fabrique avant l'ouverture, puis à la
    /// session en cours quand il change.
    #[test]
    fn le_curseur_regle_va_a_la_session_et_aux_suivantes() {
        let mut s = setup(CloseOnExit::Never);
        s.pane.set_default_cursor(CursorStyle::Bar, true);
        s.pane.set_size(SIZE);
        s.settle();
        assert_eq!(s.handle().default_cursor(), Some((CursorStyle::Bar, true)));
        s.pane.set_default_cursor(CursorStyle::Underline, false);
        assert_eq!(
            s.handle().default_cursor(),
            Some((CursorStyle::Underline, false))
        );
        // La suivante aussi.
        s.handle().exit(0);
        let mut grid = GridBuffer::new(GridSize::MIN);
        s.pane.refresh(&mut grid);
        s.pane.key(&enter());
        s.settle();
        assert_eq!(s.opened().len(), 2);
        assert_eq!(
            s.handle().default_cursor(),
            Some((CursorStyle::Underline, false))
        );
    }

    /// Réglé pendant l'ouverture (rechargement) : la session ouverte le
    /// reçoit quand même (la fabrique l'a lu avant).
    #[test]
    fn le_curseur_regle_pendant_l_ouverture_vaut_pour_la_session() {
        let mut s = setup(CloseOnExit::Never);
        s.pane.set_default_cursor(CursorStyle::Bar, true);
        s.pane.set_size(SIZE);
        assert_eq!(*s.pane.state(), PaneState::Opening);
        s.pane.set_default_cursor(CursorStyle::Underline, false);
        s.settle();
        assert_eq!(
            s.handle().default_cursor(),
            Some((CursorStyle::Underline, false))
        );
    }
}
