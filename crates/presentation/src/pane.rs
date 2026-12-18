//! Un panneau de terminal : la session, son ouverture à la première taille,
//! son redimensionnement, la fin de son processus et sa relance.

use std::sync::Arc;
use std::time::Instant;

use application::grid::GridBuffer;
use application::ports::{Notify, SessionFactory, ShellDetector, TerminalSession};
use application::use_cases::open_session::OpenSession;
use domain::grid::GridSize;
use domain::keys::{Key, NamedKey};
use domain::session::{should_close, CloseOnExit, ExitStatus};
use domain::vt::KeyInput;

/// Où en est le panneau.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneState {
    /// Pas encore de taille : rien n'est lancé.
    Waiting,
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

/// Un panneau : la session et ce qu'il faut pour la (re)lancer.
pub struct Pane {
    sessions: Box<dyn SessionFactory>,
    shells: Box<dyn ShellDetector>,
    preferred: Option<String>,
    close_on_exit: CloseOnExit,
    notify: Arc<dyn Notify>,
    /// Gardée après la fin du processus : sa dernière sortie peut arriver
    /// après le code de sortie.
    session: Option<Box<dyn TerminalSession>>,
    state: PaneState,
    size: Option<GridSize>,
    /// La détection des shells a déjà été mesurée (journal).
    detected: bool,
    /// Le nom du profil de la dernière session ouverte.
    profile: Option<String>,
    /// Shell préféré introuvable (affiché par la présentation).
    pub missing_preferred: Option<String>,
}

impl Pane {
    pub fn new(
        sessions: Box<dyn SessionFactory>,
        shells: Box<dyn ShellDetector>,
        preferred: Option<String>,
        close_on_exit: CloseOnExit,
        notify: Arc<dyn Notify>,
    ) -> Self {
        Self {
            sessions,
            shells,
            preferred,
            close_on_exit,
            notify,
            session: None,
            state: PaneState::Waiting,
            size: None,
            detected: false,
            profile: None,
            missing_preferred: None,
        }
    }

    pub fn state(&self) -> &PaneState {
        &self.state
    }

    /// Le nom du profil ouvert (le dernier, après une relance).
    pub fn profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    /// La zone a cette taille : ouvre la session la première fois,
    /// redimensionne ensuite (rien si la taille ne change pas). Une taille
    /// dégénérée (fenêtre réduite) est ignorée par l'appelant.
    pub fn set_size(&mut self, size: GridSize) {
        if self.size == Some(size) {
            return;
        }
        self.size = Some(size);
        if self.state == PaneState::Waiting {
            self.open();
        } else if let Some(session) = self.session.as_mut() {
            if let Err(error) = session.resize(size) {
                log::debug!("redimensionnement de la session : {error}");
            }
        }
    }

    /// Ouvre une session à la dernière taille connue.
    fn open(&mut self) {
        let Some(size) = self.size else {
            return;
        };
        if !self.detected {
            // La détection est gardée en cache par l'adaptateur : seule la
            // première coûte (objectif : fenêtre et shell en 300 ms).
            self.detected = true;
            let start = Instant::now();
            let count = self.shells.profiles().len();
            log::debug!(
                "détection des shells : {count} profil(s) en {:?}",
                start.elapsed()
            );
        }
        let start = Instant::now();
        let opened = OpenSession {
            factory: self.sessions.as_mut(),
            detector: self.shells.as_ref(),
        }
        .execute(self.preferred.as_deref(), size, Arc::clone(&self.notify));
        match opened {
            Ok(opened) => {
                log::debug!(
                    "session « {} » ouverte en {:?}",
                    opened.profile.name,
                    start.elapsed()
                );
                self.session = Some(opened.session);
                self.profile = Some(opened.profile.name);
                self.missing_preferred = opened.missing_preferred;
                self.state = PaneState::Running;
            }
            Err(error) => {
                log::warn!("ouverture de la session : {error}");
                self.session = None;
                self.state = PaneState::Failed(error.to_string());
            }
        }
    }

    /// Si le processus vient de se terminer, applique `close_on_exit` :
    /// `Close` (une seule fois), ou passe en `Exited`. Ne copie pas la
    /// grille : utilisable quand aucune image ne sera dessinée (fenêtre
    /// réduite).
    pub fn poll_exit(&mut self) -> PaneEvent {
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
        if let Some(session) = self.session.as_ref() {
            session.snapshot_into(grid);
        }
        self.poll_exit()
    }

    /// Envoie une touche à la session en cours. En `Exited` ou `Failed`,
    /// Entrée relance la session (même taille) ; les autres touches sont
    /// ignorées.
    pub fn key(&mut self, input: &KeyInput) {
        match self.state {
            PaneState::Running => {
                if let Some(session) = self.session.as_mut() {
                    if let Err(error) = session.send_key(input) {
                        log::debug!("touche non envoyée : {error}");
                    }
                }
            }
            PaneState::Exited(_) | PaneState::Failed(_) => {
                if input.key == Key::Named(NamedKey::Enter) {
                    self.restart();
                }
            }
            PaneState::Waiting => {}
        }
    }

    /// Texte validé par l'IME (écrit tel quel), seulement en cours.
    pub fn text(&mut self, text: &str) {
        if self.state != PaneState::Running {
            return;
        }
        if let Some(session) = self.session.as_mut() {
            if let Err(error) = session.write(text.as_bytes()) {
                log::debug!("texte non envoyé : {error}");
            }
        }
    }

    /// Le titre demandé par le programme, s'il y en a un.
    pub fn title(&self) -> Option<String> {
        self.session.as_ref().and_then(|session| session.title())
    }

    /// Ferme l'ancienne session et en ouvre une nouvelle.
    fn restart(&mut self) {
        if let Some(mut old) = self.session.take() {
            old.close();
        }
        self.open();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use application::errors::SessionError;
    use application::fakes::{CountingNotify, FakeSessionFactory, FakeShellDetector};
    use domain::keys::Mods;
    use domain::profile::Profile;

    const SIZE: GridSize = GridSize { cols: 80, rows: 24 };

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
    }

    struct Setup {
        pane: Pane,
        factory: Arc<Mutex<FakeSessionFactory>>,
        notify: Arc<CountingNotify>,
    }

    impl Setup {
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
        let notify = Arc::new(CountingNotify::default());
        let shells = FakeShellDetector(vec![
            Profile::new("pwsh", "pwsh.exe"),
            Profile::new("cmd", "cmd.exe"),
        ]);
        let pane = Pane::new(
            Box::new(Shared(Arc::clone(&factory))),
            Box::new(shells),
            preferred.map(str::to_string),
            close_on_exit,
            Arc::clone(&notify) as Arc<dyn Notify>,
        );
        Setup {
            pane,
            factory,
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
        }
    }

    fn enter() -> KeyInput {
        KeyInput {
            key: Key::Named(NamedKey::Enter),
            mods: Mods::NONE,
            text: None,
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
        assert_eq!(s.opened(), vec![("pwsh".to_string(), SIZE)]);
        assert_eq!(s.pane.state(), &PaneState::Running);
        assert_eq!(s.pane.missing_preferred, None);
        assert_eq!(s.pane.profile(), Some("pwsh"));
    }

    #[test]
    fn la_meme_taille_ne_fait_rien_une_autre_redimensionne() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
        s.pane.set_size(SIZE);
        assert_eq!(s.opened().len(), 1);
        assert_eq!(s.handle().size(), SIZE);
        let bigger = GridSize {
            cols: 100,
            rows: 30,
        };
        s.pane.set_size(bigger);
        assert_eq!(s.opened().len(), 1);
        assert_eq!(s.handle().size(), bigger);
    }

    #[test]
    fn une_touche_arrive_dans_la_grille() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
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
        assert_eq!(s.opened(), vec![("pwsh".to_string(), SIZE)]);
        assert_eq!(s.pane.missing_preferred.as_deref(), Some("zsh"));
    }

    #[test]
    fn fin_avec_succes_ferme_le_panneau() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
        s.handle().exit(0);
        let mut grid = GridBuffer::new(GridSize::MIN);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::Close);
    }

    #[test]
    fn fin_en_erreur_garde_le_panneau_et_entree_relance() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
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
        s.handle().exit(0);
        let mut grid = GridBuffer::new(GridSize::MIN);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::None);
        assert_eq!(s.pane.state(), &exited(0));
    }

    #[test]
    fn toujours_ferme_meme_apres_une_erreur() {
        let mut s = setup(CloseOnExit::Always);
        s.pane.set_size(SIZE);
        s.handle().exit(1);
        let mut grid = GridBuffer::new(GridSize::MIN);
        assert_eq!(s.pane.refresh(&mut grid), PaneEvent::Close);
    }

    #[test]
    fn la_fin_se_voit_sans_copier_la_grille_et_une_seule_fois() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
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
        assert_eq!(s.pane.state(), &PaneState::Running);
        assert_eq!(s.opened(), vec![("pwsh".to_string(), SIZE)]);
    }

    #[test]
    fn le_titre_vient_de_la_session() {
        let mut s = setup(CloseOnExit::OnSuccess);
        s.pane.set_size(SIZE);
        assert_eq!(s.pane.title(), None);
        s.handle().set_title("vim notes.md");
        assert_eq!(s.pane.title().as_deref(), Some("vim notes.md"));
    }
}
