//! Faux en mémoire de chaque port. Un faux qui note ce qu'on lui demande
//! rend un [`Log`], gardé par le test une fois le faux déplacé.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use domain::cursor::CursorStyle;
use domain::grid::GridSize;
use domain::profile::Profile;
use domain::session::ExitStatus;
use domain::theme::Theme;
use domain::view::{Scroll, SelectKind, SelectOp, ViewPoint};
use domain::vt::{encode_key, encode_paste, KeyInput, MouseInput, TermModes};

use crate::errors::{ClipboardError, ConfigError, OpenerError, SessionError, UpdateError};
use crate::grid::{CellFlags, GridBuffer, ScrollState};
use crate::ports::{
    Applied, Clipboard, ConfigStore, Downloaded, FaceQuery, FontFace, Notify, Opener, ReadConfig,
    ReadThemes, Release, SessionFactory, ShellDetector, SystemFonts, TerminalSession, Updates,
    Watch,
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
/// écrit (`\n` passe à la ligne, `\r` est ignoré). Les lignes au-dessus de
/// la grille forment l'historique.
#[derive(Debug)]
struct Screen {
    size: GridSize,
    lines: Vec<String>,
    exit: Option<ExitStatus>,
    title: Option<String>,
    /// Le dernier dossier annoncé par le programme (OSC 7).
    current_dir: Option<PathBuf>,
    /// Lignes de l'historique au-dessus de la vue.
    offset: usize,
    selection: Option<FakeSelection>,
    /// Le texte rendu pour toute sélection non vide, s'il est réglé.
    selection_text: Option<String>,
    select_ops: Vec<SelectOp>,
    inputs: Vec<FakeInput>,
    modes: TermModes,
    colors: Option<Theme>,
    cell_pixels: Option<(u16, u16)>,
    default_cursor: Option<(CursorStyle, bool)>,
    /// Les octets écrits à l'écran (écho et `print`).
    received: Arc<AtomicU64>,
}

/// Une sélection du faux, en lignes absolues (indices de `lines`) : les
/// deux bouts inclus, dans l'ordre où ils ont été donnés.
#[derive(Debug, Clone, Copy)]
struct FakeSelection {
    kind: SelectKind,
    start: (usize, u16),
    end: (usize, u16),
}

impl FakeSelection {
    /// Les bouts dans l'ordre, ou `None` si la sélection est vide (un clic
    /// simple sans tirer).
    fn ordered(&self) -> Option<((usize, u16), (usize, u16))> {
        if self.start == self.end && matches!(self.kind, SelectKind::Simple | SelectKind::Block) {
            return None;
        }
        let (a, b) = if self.start <= self.end {
            (self.start, self.end)
        } else {
            (self.end, self.start)
        };
        if self.kind == SelectKind::Line {
            return Some(((a.0, 0), (b.0, u16::MAX)));
        }
        Some((a, b))
    }

    fn contains(&self, line: usize, col: u16) -> bool {
        self.ordered()
            .is_some_and(|(a, b)| (line, col) >= a && (line, col) <= b)
    }
}

impl Screen {
    fn history(&self) -> usize {
        self.lines.len().saturating_sub(usize::from(self.size.rows))
    }

    /// L'indice de la ligne en haut de la vue.
    fn top(&self) -> usize {
        self.history() - self.offset.min(self.history())
    }

    /// La saisie ramène la vue en bas et efface la sélection.
    fn input_resets_view(&mut self) {
        self.offset = 0;
        self.selection = None;
    }

    fn push_text(&mut self, text: &str) -> usize {
        self.received
            .fetch_add(text.len() as u64, Ordering::Relaxed);
        let before = self.lines.len();
        for ch in text.chars() {
            match ch {
                '\r' => {}
                '\n' => self.lines.push(String::new()),
                c => {
                    if self.lines.is_empty() {
                        self.lines.push(String::new());
                    }
                    if let Some(line) = self.lines.last_mut() {
                        line.push(c);
                    }
                }
            }
        }
        self.lines.len() - before
    }

    fn absolute(&self, at: ViewPoint) -> (usize, u16) {
        (self.top() + usize::from(at.row), at.col)
    }

    fn selected_text(&self) -> Option<String> {
        let selection = self.selection?;
        let (a, b) = selection.ordered()?;
        if let Some(text) = &self.selection_text {
            return Some(text.clone());
        }
        let mut out = Vec::new();
        for line in a.0..=b.0 {
            let text = self.lines.get(line).map_or("", String::as_str);
            let from = if line == a.0 { usize::from(a.1) } else { 0 };
            let to = if line == b.0 {
                usize::from(b.1).saturating_add(1)
            } else {
                usize::MAX
            };
            let part: String = text
                .chars()
                .skip(from)
                .take(to.saturating_sub(from))
                .collect();
            out.push(part.trim_end().to_string());
        }
        let text = out.join("\n");
        (!text.is_empty()).then_some(text)
    }
}

/// Ce qu'une fausse session a reçu en dehors de la saisie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeInput {
    Mouse(MouseInput),
    /// Le texte collé, tel qu'il est donné (avant filtrage).
    Paste(String),
    Focus(bool),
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

    /// Le programme annonce ce dossier courant (OSC 7), puis prévient
    /// (verrou relâché).
    pub fn set_current_dir(&self, dir: impl Into<PathBuf>) {
        lock(&self.screen).current_dir = Some(dir.into());
        self.notify.notify();
    }

    /// Le programme écrit `text` : la vue, si elle est remontée, reste sur
    /// le même contenu (l'offset augmente), comme dans alacritty.
    pub fn print(&self, text: &str) {
        {
            let mut screen = lock(&self.screen);
            let history_before = screen.history();
            screen.push_text(text);
            if screen.offset > 0 {
                let grown = screen.history() - history_before;
                screen.offset = (screen.offset + grown).min(screen.history());
            }
        }
        self.notify.notify();
    }

    /// Les modes que le programme a demandés.
    pub fn set_modes(&self, modes: TermModes) {
        lock(&self.screen).modes = modes;
    }

    /// Le texte rendu pour toute sélection non vide.
    pub fn set_selection_text(&self, text: &str) {
        lock(&self.screen).selection_text = Some(text.to_string());
    }

    /// Les opérations de sélection reçues, dans l'ordre.
    pub fn select_ops(&self) -> Vec<SelectOp> {
        lock(&self.screen).select_ops.clone()
    }

    /// Souris, collages et focus reçus, dans l'ordre.
    pub fn inputs(&self) -> Vec<FakeInput> {
        lock(&self.screen).inputs.clone()
    }

    pub fn size(&self) -> GridSize {
        lock(&self.screen).size
    }

    /// La fin du processus : `code: None` après `close`.
    pub fn exit_status(&self) -> Option<ExitStatus> {
        lock(&self.screen).exit
    }

    /// Le dernier thème reçu par `set_colors`.
    pub fn colors(&self) -> Option<Theme> {
        lock(&self.screen).colors.clone()
    }

    /// La dernière taille de cellule reçue par `set_cell_pixels`.
    pub fn cell_pixels(&self) -> Option<(u16, u16)> {
        lock(&self.screen).cell_pixels
    }

    /// Le dernier curseur réglé reçu par `set_default_cursor`.
    pub fn default_cursor(&self) -> Option<(CursorStyle, bool)> {
        lock(&self.screen).default_cursor
    }
}

/// Une session qui renvoie en écho ce qu'on lui écrit.
pub struct FakeSession {
    screen: Arc<Mutex<Screen>>,
    notify: Arc<dyn Notify>,
}

impl FakeSession {
    /// Écrit en écho, après avoir ramené la vue en bas et effacé la sélection.
    fn input(&mut self, bytes: &[u8]) -> Result<(), SessionError> {
        {
            let mut screen = lock(&self.screen);
            if screen.exit.is_some() {
                return Err(SessionError::Exited);
            }
            screen.input_resets_view();
            screen.push_text(&String::from_utf8_lossy(bytes));
        }
        self.notify.notify();
        Ok(())
    }

    fn record(&mut self, input: FakeInput) -> Result<(), SessionError> {
        let mut screen = lock(&self.screen);
        if screen.exit.is_some() {
            return Err(SessionError::Exited);
        }
        screen.inputs.push(input);
        Ok(())
    }
}

impl TerminalSession for FakeSession {
    fn write(&mut self, bytes: &[u8]) -> Result<(), SessionError> {
        self.input(bytes)
    }

    fn send_key(&mut self, input: &KeyInput) -> Result<(), SessionError> {
        let modes = lock(&self.screen).modes;
        match encode_key(input, modes) {
            Some(bytes) => self.input(&bytes),
            None => Ok(()),
        }
    }

    fn modes(&self) -> TermModes {
        lock(&self.screen).modes
    }

    fn scroll(&mut self, scroll: Scroll) {
        {
            let mut screen = lock(&self.screen);
            let history = screen.history();
            let page = usize::from(screen.size.rows);
            let offset = screen.offset.min(history);
            screen.offset = match scroll {
                Scroll::Lines(n) if n >= 0 => offset.saturating_add(n.unsigned_abs() as usize),
                Scroll::Lines(n) => offset.saturating_sub(n.unsigned_abs() as usize),
                Scroll::PageUp => offset.saturating_add(page),
                Scroll::PageDown => offset.saturating_sub(page),
                Scroll::Top => history,
                Scroll::Bottom => 0,
            }
            .min(history);
        }
        self.notify.notify();
    }

    fn select(&mut self, op: SelectOp) {
        {
            let mut screen = lock(&self.screen);
            screen.select_ops.push(op);
            screen.selection = match op {
                SelectOp::Start { at, kind } => {
                    let point = screen.absolute(at);
                    Some(FakeSelection {
                        kind,
                        start: point,
                        end: point,
                    })
                }
                SelectOp::Extend(at) => {
                    let point = screen.absolute(at);
                    screen.selection.map(|s| FakeSelection { end: point, ..s })
                }
                SelectOp::Clear => None,
            };
        }
        self.notify.notify();
    }

    fn selection_text(&self) -> Option<String> {
        lock(&self.screen).selected_text()
    }

    fn has_selection(&self) -> bool {
        lock(&self.screen)
            .selection
            .is_some_and(|s| s.ordered().is_some())
    }

    fn send_mouse(&mut self, input: &MouseInput) -> Result<(), SessionError> {
        self.record(FakeInput::Mouse(*input))
    }

    fn paste(&mut self, text: &str) -> Result<(), SessionError> {
        self.record(FakeInput::Paste(text.to_string()))?;
        let modes = lock(&self.screen).modes;
        self.input(&encode_paste(text, modes))
    }

    fn focus_changed(&mut self, focused: bool) -> Result<(), SessionError> {
        self.record(FakeInput::Focus(focused))
    }

    fn resize(&mut self, size: GridSize) -> Result<(), SessionError> {
        let mut screen = lock(&self.screen);
        screen.size = size;
        screen.selection = None;
        Ok(())
    }

    fn snapshot_into(&self, grid: &mut GridBuffer) {
        let screen = lock(&self.screen);
        if grid.size() == screen.size {
            grid.clear();
        } else {
            grid.resize(screen.size);
        }
        let history = screen.history();
        let offset = screen.offset.min(history);
        let top = history - offset;
        for (row, line) in screen
            .lines
            .iter()
            .enumerate()
            .skip(top)
            .take(usize::from(screen.size.rows))
            .map(|(i, line)| (i - top, line))
        {
            let Ok(row) = u16::try_from(row) else { break };
            for col in 0..screen.size.cols {
                let ch = line.chars().nth(usize::from(col));
                if let Some(cell) = grid.cell_mut(row, col) {
                    if let Some(ch) = ch {
                        cell.ch = ch;
                    }
                    if screen
                        .selection
                        .is_some_and(|s| s.contains(top + usize::from(row), col))
                    {
                        cell.flags.insert(CellFlags::SELECTED);
                    }
                }
            }
        }
        grid.scroll = ScrollState {
            offset: u32::try_from(offset).unwrap_or(u32::MAX),
            history: u32::try_from(history).unwrap_or(u32::MAX),
        };
        let shown = screen.lines.len() - history;
        let last_col = screen.lines.last().map_or(0, |line| line.chars().count());
        grid.cursor.row = u16::try_from(shown.saturating_sub(1))
            .unwrap_or(u16::MAX)
            .min(screen.size.rows.saturating_sub(1));
        grid.cursor.col = u16::try_from(last_col)
            .unwrap_or(u16::MAX)
            .min(screen.size.cols.saturating_sub(1));
        // Remontée, la vue ne montre plus le curseur.
        grid.cursor.visible = offset == 0;
        grid.cursor.in_view = offset == 0;
    }

    fn exit_status(&self) -> Option<ExitStatus> {
        lock(&self.screen).exit
    }

    fn title(&self) -> Option<String> {
        lock(&self.screen).title.clone()
    }

    fn current_dir(&self) -> Option<PathBuf> {
        lock(&self.screen).current_dir.clone()
    }

    fn bytes_counter(&self) -> Arc<AtomicU64> {
        Arc::clone(&lock(&self.screen).received)
    }

    fn set_colors(&mut self, theme: &Theme) {
        lock(&self.screen).colors = Some(theme.clone());
    }

    fn set_cell_pixels(&mut self, width: u16, height: u16) {
        lock(&self.screen).cell_pixels = Some((width, height));
    }

    fn set_default_cursor(&mut self, style: CursorStyle, blink: bool) {
        lock(&self.screen).default_cursor = Some((style, blink));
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
    /// Les profils ouverts, tels que reçus (programme, arguments…).
    profiles: Vec<Profile>,
    handles: Vec<FakeSessionHandle>,
    scrollback: Option<u32>,
    replies: Option<(Theme, (u16, u16))>,
    replies_at_open: Vec<Option<(Theme, (u16, u16))>>,
    default_cursor: Option<(CursorStyle, bool)>,
}

impl FakeSessionFactory {
    /// Le nom du profil et la taille de chaque session ouverte.
    pub fn opened(&self) -> &[(String, GridSize)] {
        &self.opened
    }

    /// Les profils des sessions ouvertes, en entier.
    pub fn opened_profiles(&self) -> &[Profile] {
        &self.profiles
    }

    /// La poignée de la dernière session ouverte.
    pub fn last_handle(&self) -> Option<FakeSessionHandle> {
        self.handles.last().cloned()
    }

    /// Le dernier historique reçu par `set_scrollback`.
    pub fn scrollback(&self) -> Option<u32> {
        self.scrollback
    }

    /// Le dernier thème et la dernière taille de cellule reçus par
    /// `set_replies`.
    pub fn replies(&self) -> Option<&(Theme, (u16, u16))> {
        self.replies.as_ref()
    }

    /// Le thème et la taille de cellule en vigueur à chaque ouverture.
    pub fn replies_at_open(&self) -> &[Option<(Theme, (u16, u16))>] {
        &self.replies_at_open
    }

    /// Le dernier curseur réglé reçu par `set_default_cursor`.
    pub fn default_cursor(&self) -> Option<(CursorStyle, bool)> {
        self.default_cursor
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
            current_dir: None,
            offset: 0,
            selection: None,
            selection_text: None,
            select_ops: Vec::new(),
            inputs: Vec::new(),
            modes: TermModes::default(),
            colors: None,
            cell_pixels: None,
            // La session neuve part du curseur réglé de la fabrique.
            default_cursor: self.default_cursor,
            received: Arc::default(),
        }));
        self.opened.push((profile.name.clone(), size));
        self.profiles.push(profile.clone());
        self.replies_at_open.push(self.replies.clone());
        self.handles.push(FakeSessionHandle {
            screen: Arc::clone(&screen),
            notify: Arc::clone(&notify),
        });
        Ok(Box::new(FakeSession { screen, notify }))
    }

    fn set_scrollback(&mut self, lines: u32) {
        self.scrollback = Some(lines);
    }

    fn set_replies(&mut self, theme: &Theme, cell_pixels: (u16, u16)) {
        self.replies = Some((theme.clone(), cell_pixels));
    }

    fn set_default_cursor(&mut self, style: CursorStyle, blink: bool) {
        self.default_cursor = Some((style, blink));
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

/// Un appel de surveillance, vivant tant que sa garde l'est.
type Watcher = (Weak<()>, Box<dyn Fn() + Send + Sync>);

/// Un config.toml en mémoire : absent, lu (avec ses problèmes de lecture),
/// ou illisible ; des thèmes ; une surveillance déclenchée à la main
/// ([`FakeConfigStore::trigger`]).
pub struct FakeConfigStore {
    pub read: Result<Option<ReadConfig>, ConfigError>,
    pub themes: ReadThemes,
    /// `None` : pas de dossier de configuration (`ensure_template` refuse).
    pub path: Option<PathBuf>,
    /// Refus de `watch`.
    pub watch_error: Option<ConfigError>,
    templates: AtomicUsize,
    watchers: Mutex<Vec<Watcher>>,
}

impl fmt::Debug for FakeConfigStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeConfigStore")
            .field("read", &self.read)
            .field("themes", &self.themes)
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl FakeConfigStore {
    pub fn new(read: Result<Option<ReadConfig>, ConfigError>) -> Self {
        Self {
            read,
            themes: ReadThemes::default(),
            path: None,
            watch_error: None,
            templates: AtomicUsize::new(0),
            watchers: Mutex::new(Vec::new()),
        }
    }

    /// Le fichier « change » : chaque surveillance encore gardée est appelée.
    pub fn trigger(&self) {
        let mut watchers = lock(&self.watchers);
        watchers.retain(|(alive, _)| alive.strong_count() > 0);
        for (_, changed) in watchers.iter() {
            changed();
        }
    }

    /// Les appels à `ensure_template` qui ont rendu un chemin.
    pub fn templates(&self) -> usize {
        self.templates.load(Ordering::SeqCst)
    }
}

impl ConfigStore for FakeConfigStore {
    fn load(&self) -> Result<Option<ReadConfig>, ConfigError> {
        self.read.clone()
    }

    fn themes(&self) -> ReadThemes {
        self.themes.clone()
    }

    fn path(&self) -> Option<PathBuf> {
        self.path.clone()
    }

    fn ensure_template(&self) -> Result<PathBuf, ConfigError> {
        let path = self
            .path
            .clone()
            .ok_or_else(|| ConfigError::Io("pas de dossier de configuration".into()))?;
        self.templates.fetch_add(1, Ordering::SeqCst);
        Ok(path)
    }

    fn watch(&self, changed: Box<dyn Fn() + Send + Sync>) -> Result<Watch, ConfigError> {
        if let Some(error) = &self.watch_error {
            return Err(error.clone());
        }
        let guard = Arc::new(());
        lock(&self.watchers).push((Arc::downgrade(&guard), changed));
        Ok(Watch::new(guard))
    }
}

/// Un ouvreur qui note les chemins demandés, ou refuse.
#[derive(Debug, Default)]
pub struct FakeOpener {
    pub refuse: bool,
    pub log: Log<PathBuf>,
    /// Les pages demandées.
    pub urls: Log<String>,
}

impl FakeOpener {
    pub fn opened(&self) -> Vec<PathBuf> {
        self.log.all()
    }
}

impl Opener for FakeOpener {
    fn open(&self, path: &Path) -> Result<(), OpenerError> {
        if self.refuse {
            return Err(OpenerError("refusé".into()));
        }
        self.log.push(path.to_path_buf());
        Ok(())
    }

    fn open_url(&self, url: &str) -> Result<(), OpenerError> {
        if self.refuse {
            return Err(OpenerError("refusé".into()));
        }
        self.urls.push(url.to_string());
        Ok(())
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

/// Les octets d'une police de test, partagés.
pub type FakeFontBytes = Arc<dyn AsRef<[u8]> + Send + Sync>;

/// Des polices du système en mémoire : des faces (octets fournis par le
/// test), les caractères que chacune « contient » pour `covering`, et le
/// journal des appels à `covering`.
#[derive(Default)]
pub struct FakeFonts {
    faces: Vec<(FontFace, bool, bool, FakeFontBytes)>,
    covers: Vec<(char, u64)>,
    covering_calls: Log<char>,
}

impl fmt::Debug for FakeFonts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeFonts")
            .field(
                "faces",
                &self.faces.iter().map(|face| &face.0).collect::<Vec<_>>(),
            )
            .field("covers", &self.covers)
            .finish_non_exhaustive()
    }
}

impl FakeFonts {
    /// Ajoute une face de `family` (gras, italique) aux octets `data`.
    pub fn add_face(
        &mut self,
        family: &str,
        bold: bool,
        italic: bool,
        monospaced: bool,
        data: FakeFontBytes,
    ) -> FontFace {
        let face = FontFace {
            id: self.faces.len() as u64,
            index: 0,
            family: family.to_string(),
            monospaced,
        };
        self.faces.push((face.clone(), bold, italic, data));
        face
    }

    /// `covering(ch)` rendra `face`.
    pub fn cover(&mut self, ch: char, face: &FontFace) {
        self.covers.push((ch, face.id));
    }

    /// Les caractères demandés à `covering`, dans l'ordre.
    pub fn covering_calls(&self) -> Log<char> {
        self.covering_calls.clone()
    }
}

impl SystemFonts for FakeFonts {
    fn family(&self, query: &FaceQuery<'_>) -> Option<FontFace> {
        self.faces
            .iter()
            .find(|(face, bold, italic, _)| {
                face.family.eq_ignore_ascii_case(query.family)
                    && *bold == query.bold
                    && *italic == query.italic
            })
            .map(|(face, ..)| face.clone())
    }

    fn covering(&self, ch: char) -> Option<FontFace> {
        self.covering_calls.push(ch);
        let id = self.covers.iter().find(|(c, _)| *c == ch)?.1;
        self.faces
            .iter()
            .find(|(face, ..)| face.id == id)
            .map(|(face, ..)| face.clone())
    }

    fn with_data(&self, face: &FontFace, read: &mut dyn FnMut(&[u8], u32)) -> bool {
        match self.faces.iter().find(|(f, ..)| f.id == face.id) {
            Some((f, _, _, data)) => {
                read((**data).as_ref(), f.index);
                true
            }
            None => false,
        }
    }
}
