//! Faux en mémoire de chaque port. Un faux qui note ce qu'on lui demande
//! rend un [`Log`], gardé par le test une fois le faux déplacé.

use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use domain::grid::GridSize;
use domain::profile::Profile;
use domain::session::ExitStatus;
use domain::vt::{encode_key, KeyInput, TermModes};

use crate::errors::{ClipboardError, ConfigError, SessionError, UpdateError};
use crate::grid::GridBuffer;
use crate::ports::{
    Applied, Clipboard, ConfigStore, Downloaded, Notify, ReadConfig, Release, SessionFactory,
    ShellDetector, TerminalSession, Updates,
};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Ce qu'un faux a reçu, partagé avec le test.
#[derive(Debug)]
pub struct Log<T>(Arc<Mutex<Vec<T>>>);

impl<T> Clone for Log<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Default for Log<T> {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Vec::new())))
    }
}

impl<T: Clone> Log<T> {
    pub fn push(&self, value: T) {
        lock(&self.0).push(value);
    }

    pub fn all(&self) -> Vec<T> {
        lock(&self.0).clone()
    }
}

/// Un `Notify` qui compte ses appels.
#[derive(Debug, Default)]
pub struct CountingNotify(AtomicUsize);

impl CountingNotify {
    pub fn count(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

impl Notify for CountingNotify {
    fn notify(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// L'écran d'une fausse session : l'écho, ligne par ligne, de ce qu'on y
/// écrit (`\n` passe à la ligne, `\r` est ignoré).
#[derive(Debug)]
struct Screen {
    size: GridSize,
    lines: Vec<String>,
    exit: Option<ExitStatus>,
    title: Option<String>,
}

/// La poignée d'une fausse session, gardée par le test.
#[derive(Clone)]
pub struct FakeSessionHandle {
    screen: Arc<Mutex<Screen>>,
    notify: Arc<dyn Notify>,
}

impl fmt::Debug for FakeSessionHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeSessionHandle")
            .field("screen", &self.screen)
            .finish_non_exhaustive()
    }
}

impl FakeSessionHandle {
    /// Termine le processus avec `code`, puis prévient (verrou relâché).
    pub fn exit(&self, code: i32) {
        lock(&self.screen).exit = Some(ExitStatus { code: Some(code) });
        self.notify.notify();
    }

    /// Le programme demande ce titre, puis prévient (verrou relâché).
    pub fn set_title(&self, title: &str) {
        lock(&self.screen).title = Some(title.to_string());
        self.notify.notify();
    }

    pub fn size(&self) -> GridSize {
        lock(&self.screen).size
    }

    /// La fin du processus : `code: None` après `close`.
    pub fn exit_status(&self) -> Option<ExitStatus> {
        lock(&self.screen).exit
    }
}

/// Une session qui renvoie en écho ce qu'on lui écrit.
pub struct FakeSession {
    screen: Arc<Mutex<Screen>>,
    notify: Arc<dyn Notify>,
}

impl TerminalSession for FakeSession {
    fn write(&mut self, bytes: &[u8]) -> Result<(), SessionError> {
        {
            let mut screen = lock(&self.screen);
            if screen.exit.is_some() {
                return Err(SessionError::Exited);
            }
            for ch in String::from_utf8_lossy(bytes).chars() {
                match ch {
                    '\r' => {}
                    '\n' => screen.lines.push(String::new()),
                    c => {
                        if screen.lines.is_empty() {
                            screen.lines.push(String::new());
                        }
                        if let Some(line) = screen.lines.last_mut() {
                            line.push(c);
                        }
                    }
                }
            }
        }
        self.notify.notify();
        Ok(())
    }

    fn send_key(&mut self, input: &KeyInput) -> Result<(), SessionError> {
        match encode_key(input, TermModes::default()) {
            Some(bytes) => self.write(&bytes),
            None => Ok(()),
        }
    }

    fn resize(&mut self, size: GridSize) -> Result<(), SessionError> {
        lock(&self.screen).size = size;
        Ok(())
    }

    fn snapshot_into(&self, grid: &mut GridBuffer) {
        let screen = lock(&self.screen);
        if grid.size() == screen.size {
            grid.clear();
        } else {
            grid.resize(screen.size);
        }
        // Les dernières lignes qui tiennent dans la grille.
        let first = screen
            .lines
            .len()
            .saturating_sub(usize::from(screen.size.rows));
        for (row, line) in screen.lines.iter().skip(first).enumerate() {
            let Ok(row) = u16::try_from(row) else { break };
            for (col, ch) in line.chars().enumerate() {
                let Ok(col) = u16::try_from(col) else { break };
                if let Some(cell) = grid.cell_mut(row, col) {
                    cell.ch = ch;
                }
            }
        }
        let shown = screen.lines.len() - first;
        let last_col = screen.lines.last().map_or(0, |line| line.chars().count());
        grid.cursor.row = u16::try_from(shown.saturating_sub(1))
            .unwrap_or(u16::MAX)
            .min(screen.size.rows.saturating_sub(1));
        grid.cursor.col = u16::try_from(last_col)
            .unwrap_or(u16::MAX)
            .min(screen.size.cols.saturating_sub(1));
    }

    fn exit_status(&self) -> Option<ExitStatus> {
        lock(&self.screen).exit
    }

    fn title(&self) -> Option<String> {
        lock(&self.screen).title.clone()
    }

    fn close(&mut self) {
        {
            let mut screen = lock(&self.screen);
            if screen.exit.is_none() {
                screen.exit = Some(ExitStatus { code: None });
            }
        }
        self.notify.notify();
    }
}

/// Ouvre des `FakeSession`, ou refuse avec `refuse`.
#[derive(Default)]
pub struct FakeSessionFactory {
    pub refuse: Option<SessionError>,
    opened: Vec<(String, GridSize)>,
    handles: Vec<FakeSessionHandle>,
}

impl FakeSessionFactory {
    /// Le nom du profil et la taille de chaque session ouverte.
    pub fn opened(&self) -> &[(String, GridSize)] {
        &self.opened
    }

    /// La poignée de la dernière session ouverte.
    pub fn last_handle(&self) -> Option<FakeSessionHandle> {
        self.handles.last().cloned()
    }
}

impl SessionFactory for FakeSessionFactory {
    fn open(
        &mut self,
        profile: &Profile,
        size: GridSize,
        notify: Arc<dyn Notify>,
    ) -> Result<Box<dyn TerminalSession>, SessionError> {
        if let Some(error) = &self.refuse {
            return Err(error.clone());
        }
        let screen = Arc::new(Mutex::new(Screen {
            size,
            lines: Vec::new(),
            exit: None,
            title: None,
        }));
        self.opened.push((profile.name.clone(), size));
        self.handles.push(FakeSessionHandle {
            screen: Arc::clone(&screen),
            notify: Arc::clone(&notify),
        });
        Ok(Box::new(FakeSession { screen, notify }))
    }
}

/// Les shells « présents », dans l'ordre donné.
#[derive(Debug, Default)]
pub struct FakeShellDetector(pub Vec<Profile>);

impl ShellDetector for FakeShellDetector {
    fn profiles(&self) -> Vec<Profile> {
        self.0.clone()
    }
}

/// Un config.toml en mémoire : absent, lu (avec ses problèmes de lecture),
/// ou illisible.
#[derive(Debug)]
pub struct FakeConfigStore(pub Result<Option<ReadConfig>, ConfigError>);

impl ConfigStore for FakeConfigStore {
    fn load(&self) -> Result<Option<ReadConfig>, ConfigError> {
        self.0.clone()
    }
}

/// Un presse-papiers en mémoire, qui peut refuser.
#[derive(Debug, Default)]
pub struct FakeClipboard {
    pub content: Option<String>,
    pub refuse: bool,
}

impl Clipboard for FakeClipboard {
    fn text(&mut self) -> Result<Option<String>, ClipboardError> {
        if self.refuse {
            return Err(ClipboardError("refusé".into()));
        }
        Ok(self.content.clone())
    }

    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        if self.refuse {
            return Err(ClipboardError("refusé".into()));
        }
        self.content = Some(text.to_string());
        Ok(())
    }
}

/// Un appel au site des versions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCall {
    Latest,
    Download(Release),
    /// L'installation, avec la version du jeton reçu.
    Install(Release),
}

/// Un site des versions avec une version (ou aucune) ; chaque étape peut
/// échouer.
pub struct FakeUpdates {
    release: Option<Release>,
    pub refuse_latest: Option<UpdateError>,
    pub refuse_download: Option<UpdateError>,
    pub refuse_install: Option<UpdateError>,
    pub applied: Applied,
    calls: Log<UpdateCall>,
}

impl FakeUpdates {
    pub fn new(release: Option<Release>) -> (Self, Log<UpdateCall>) {
        let calls = Log::default();
        (
            Self {
                release,
                refuse_latest: None,
                refuse_download: None,
                refuse_install: None,
                applied: Applied::NextLaunch,
                calls: calls.clone(),
            },
            calls,
        )
    }
}

impl Updates for FakeUpdates {
    fn latest(&mut self) -> Result<Option<Release>, UpdateError> {
        self.calls.push(UpdateCall::Latest);
        match &self.refuse_latest {
            Some(error) => Err(error.clone()),
            None => Ok(self.release.clone()),
        }
    }

    fn download(&mut self, release: &Release) -> Result<Downloaded, UpdateError> {
        self.calls.push(UpdateCall::Download(release.clone()));
        match &self.refuse_download {
            Some(error) => Err(error.clone()),
            None => Ok(Downloaded::new(release.clone())),
        }
    }

    fn install(&mut self, downloaded: Downloaded) -> Result<Applied, UpdateError> {
        self.calls
            .push(UpdateCall::Install(downloaded.release().clone()));
        match &self.refuse_install {
            Some(error) => Err(error.clone()),
            None => Ok(self.applied),
        }
    }
}
