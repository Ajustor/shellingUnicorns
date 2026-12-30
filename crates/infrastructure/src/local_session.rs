//! Session locale : un shell dans un PTY (portable-pty), émulé par
//! alacritty_terminal.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::vte::ansi::{NamedColor, Processor, Rgb as VtRgb, StdSyncHandler};
use alacritty_terminal::Term;
use application::errors::SessionError;
use application::grid::GridBuffer;
use application::ports::{Notify, SessionFactory, TerminalSession};
use domain::color::Rgb;
use domain::cursor::CursorStyle;
use domain::grid::GridSize;
use domain::profile::Profile;
use domain::session::ExitStatus;
use domain::theme::Theme;
use domain::view::{Scroll, SelectOp};
use domain::vt::{
    encode_focus, encode_key, encode_mouse, encode_paste, KeyInput, MouseInput, TermModes,
};
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};

use crate::osc7::{DirTracker, SharedDir};
use crate::term_grid::{
    has_selection, modes, pack_modes, scroll, select, selection_text, snapshot, term_config,
    unpack_modes, TermDims,
};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Taille d'une lecture du PTY.
const READ_CHUNK: usize = 16 * 1024;
/// Paquets lus d'avance au plus : au-delà, le lecteur attend (et le
/// programme avec lui), la mémoire ne grossit pas.
const READ_QUEUE: usize = 8;
/// Octets analysés au plus par prise du verrou du `Term` (ce que la file
/// peut contenir), pour que la présentation puisse copier la grille même
/// pendant un flot continu.
const MAX_BYTES_PER_LOCK: usize = READ_CHUNK * READ_QUEUE;

/// Du lecteur (ou de la session) au fil d'analyse.
enum Chunk {
    Bytes(Vec<u8>),
    /// La session se ferme : le fil d'analyse s'arrête sans attendre la fin
    /// de fichier (qu'un orphelin gardant le PTY retarderait sans fin).
    Stop,
    /// Fin de fichier du PTY : tout ce qui précède a été analysé quand le
    /// fil d'analyse la voit.
    End,
}

/// Après la fin du processus, le délai laissé à la sortie pour être lue
/// et analysée avant d'annoncer la fin quand même (un petit-enfant qui
/// garde le PTY ouvert retarderait la fin de fichier sans fin).
const DRAIN_GRACE: Duration = Duration::from_secs(2);

/// Ce que le fil d'analyse partage avec la session, sans le verrou du `Term`.
#[derive(Debug, Default)]
struct ParserShared {
    /// Arrêt demandé, vu après chaque paquet (quand `Stop` ne trouve pas de
    /// place dans une file pleine).
    stop: AtomicBool,
    /// Les modes du terminal publiés après chaque paquet ([`pack_modes`]),
    /// lus sans le verrou du `Term` (touches, souris, collage, focus).
    modes: AtomicU32,
    /// Les octets analysés depuis l'ouverture : un `fetch_add` par passage
    /// sous le verrou, pas par octet.
    bytes: Arc<AtomicU64>,
    /// La sortie est entièrement analysée (fin de fichier vue) ou le fil
    /// d'analyse s'est arrêté.
    drained: AtomicBool,
}

impl ParserShared {
    fn publish(&self, modes: TermModes) {
        self.modes.store(pack_modes(modes), Ordering::Release);
    }

    fn modes(&self) -> TermModes {
        unpack_modes(self.modes.load(Ordering::Acquire))
    }
}

fn pty_size(size: GridSize) -> PtySize {
    PtySize {
        rows: size.rows.max(1),
        cols: size.cols.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// Le dossier personnel, dossier de départ par défaut.
fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// La zone de texte : la grille et la taille d'une cellule en pixels.
#[derive(Debug, Clone, Copy)]
struct TextArea {
    cols: u16,
    rows: u16,
    cell_width: u16,
    cell_height: u16,
}

/// Ce dont l'écouteur a besoin pour répondre aux demandes du programme
/// (couleurs, taille en pixels), avec ses propres petits verrous : il est
/// appelé sous le verrou du `Term`, qu'il ne doit jamais prendre.
#[derive(Debug)]
struct Replies {
    colors: RwLock<Theme>,
    area: Mutex<TextArea>,
}

fn read<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(PoisonError::into_inner)
}

impl Replies {
    /// Le thème Unicorns, et une taille de cellule inconnue (0) d'ici
    /// `set_cell_pixels`.
    fn new(size: GridSize) -> Self {
        Self {
            colors: RwLock::new(Theme::unicorns()),
            area: Mutex::new(TextArea {
                cols: size.cols,
                rows: size.rows,
                cell_width: 0,
                cell_height: 0,
            }),
        }
    }

    fn set_colors(&self, theme: &Theme) {
        *self.colors.write().unwrap_or_else(PoisonError::into_inner) = theme.clone();
    }

    fn set_cell_pixels(&self, width: u16, height: u16) {
        let mut area = lock(&self.area);
        area.cell_width = width;
        area.cell_height = height;
    }

    fn set_grid(&self, size: GridSize) {
        let mut area = lock(&self.area);
        area.cols = size.cols;
        area.rows = size.rows;
    }

    /// La couleur d'index `index` au sens d'alacritty : 0–255 la palette,
    /// puis l'avant-plan, le fond et le curseur ([`NamedColor`]).
    fn color(&self, index: usize) -> Rgb {
        let theme = read(&self.colors);
        match u8::try_from(index) {
            Ok(indexed) => theme.indexed(indexed),
            Err(_) if index == NamedColor::Background as usize => theme.background,
            Err(_) if index == NamedColor::Cursor as usize => theme.cursor,
            // Avant-plan, et ses variantes claire et atténuée.
            Err(_) => theme.foreground,
        }
    }

    fn window_size(&self) -> WindowSize {
        let area = *lock(&self.area);
        WindowSize {
            num_lines: area.rows,
            num_cols: area.cols,
            cell_width: area.cell_width,
            cell_height: area.cell_height,
        }
    }
}

/// Reçoit les événements du `Term`, appelé sous son verrou : ne verrouille
/// jamais le `Term` et ne notifie pas (le fil d'analyse le fait).
struct Listener {
    writer: Sender<Vec<u8>>,
    title: Arc<Mutex<Option<String>>>,
    replies: Arc<Replies>,
}

impl Listener {
    fn write(&self, text: String) {
        // Si l'écrivain est arrêté, la session se termine : rien à faire.
        let _ = self.writer.send(text.into_bytes());
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(text) => self.write(text),
            Event::Title(title) => *lock(&self.title) = Some(title),
            Event::ResetTitle => *lock(&self.title) = None,
            Event::ColorRequest(index, format) => {
                let Rgb { r, g, b } = self.replies.color(index);
                self.write(format(VtRgb { r, g, b }));
            }
            Event::TextAreaSizeRequest(format) => self.write(format(self.replies.window_size())),
            _ => {}
        }
    }
}

type SharedTerm = Arc<FairMutex<Term<Listener>>>;

/// Ouvre des shells locaux.
#[derive(Debug, Clone)]
pub struct LocalSessionFactory {
    /// Lignes d'historique gardées par session.
    scrollback: usize,
    /// Le thème et la taille de cellule dont partent les réponses.
    colors: Theme,
    cell_pixels: (u16, u16),
    /// Le curseur réglé des sessions ouvertes ensuite.
    cursor: (CursorStyle, bool),
}

impl LocalSessionFactory {
    /// Des sessions gardant `scrollback` lignes d'historique, aux couleurs
    /// d'Unicorns d'ici `set_replies`.
    pub fn new(scrollback: u32) -> Self {
        let mut factory = Self {
            scrollback: 0,
            colors: Theme::unicorns(),
            cell_pixels: (0, 0),
            cursor: (CursorStyle::default(), false),
        };
        factory.set_scrollback(scrollback);
        factory
    }

    /// Les réponses d'une session neuve de cette taille.
    fn replies(&self, size: GridSize) -> Replies {
        let replies = Replies::new(size);
        replies.set_colors(&self.colors);
        replies.set_cell_pixels(self.cell_pixels.0, self.cell_pixels.1);
        replies
    }
}

impl SessionFactory for LocalSessionFactory {
    fn set_scrollback(&mut self, lines: u32) {
        self.scrollback = usize::try_from(lines).unwrap_or(usize::MAX);
    }

    fn set_replies(&mut self, theme: &Theme, cell_pixels: (u16, u16)) {
        self.colors = theme.clone();
        self.cell_pixels = cell_pixels;
    }

    fn set_default_cursor(&mut self, style: CursorStyle, blink: bool) {
        self.cursor = (style, blink);
    }

    fn open(
        &mut self,
        profile: &Profile,
        size: GridSize,
        notify: Arc<dyn Notify>,
    ) -> Result<Box<dyn TerminalSession>, SessionError> {
        let spawn_error = |reason: String| SessionError::Spawn {
            program: profile.program.clone(),
            reason,
        };
        // Vérifié ici pour une même erreur sur tous les systèmes (ConPTY
        // lancerait quand même).
        if let Some(cwd) = &profile.cwd {
            if !cwd.is_dir() {
                let what = if cwd.exists() {
                    "n'est pas un dossier"
                } else {
                    "n'existe pas"
                };
                return Err(spawn_error(format!(
                    "le dossier de départ « {} » {what}",
                    cwd.display()
                )));
            }
        }
        let pair = native_pty_system()
            .openpty(pty_size(size))
            .map_err(|e| spawn_error(e.to_string()))?;

        let mut command = CommandBuilder::new(&profile.program);
        command.args(&profile.args);
        if let Some(cwd) = profile.cwd.clone().or_else(home) {
            command.cwd(cwd);
        }
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        for (key, value) in &profile.env {
            command.env(key, value);
        }

        // L'écrivain d'abord : ConPTY attend la réponse à sa question sur
        // le curseur avant de laisser l'enfant écrire.
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| spawn_error(e.to_string()))?;
        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| spawn_error(e.to_string()))?;
        let (input, input_rx) = mpsc::channel::<Vec<u8>>();
        spawn_writer(writer, input_rx);

        let mut child = pair
            .slave
            .spawn_command(command)
            .map_err(|e| spawn_error(e.to_string()))?;
        drop(pair.slave);
        let killer = child.clone_killer();
        // Sous Unix, l'enfant mène son groupe de processus (setsid) :
        // la fermeture vise le groupe entier.
        #[cfg(unix)]
        let pid = child.process_id();

        let title = Arc::new(Mutex::new(None));
        let config = term_config(self.scrollback, self.cursor.0, self.cursor.1);
        let replies = Arc::new(self.replies(size));
        let listener = Listener {
            writer: input.clone(),
            title: Arc::clone(&title),
            replies: Arc::clone(&replies),
        };
        let term: SharedTerm = Arc::new(FairMutex::new(Term::new(
            config,
            &TermDims::of(size),
            listener,
        )));

        let (chunks, chunks_rx) = mpsc::sync_channel::<Chunk>(READ_QUEUE);
        let shared = Arc::new(ParserShared::default());
        // Les modes d'un terminal neuf (le défilement alternatif est actif
        // par défaut), avant le premier paquet.
        shared.publish(modes(&term.lock()));
        let current_dir = SharedDir::default();
        spawn_reader(
            reader,
            chunks.clone(),
            DirTracker::new(Arc::clone(&current_dir)),
        );
        spawn_parser(
            Arc::clone(&term),
            chunks_rx,
            Arc::clone(&shared),
            Arc::clone(&notify),
        )
        .map_err(|e| spawn_error(e.to_string()))?;

        let master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>> =
            Arc::new(Mutex::new(Some(pair.master)));
        let exit = Arc::new(Mutex::new(None));
        let reported = Arc::new(AtomicBool::new(false));
        let closing = Arc::new(AtomicBool::new(false));
        {
            let master = Arc::clone(&master);
            let exit = Arc::clone(&exit);
            let reported = Arc::clone(&reported);
            let shared = Arc::clone(&shared);
            let closing = Arc::clone(&closing);
            let notify = Arc::clone(&notify);
            thread::Builder::new()
                .name("session-attente".into())
                .spawn(move || {
                    let status = match child.wait() {
                        // Fermé par l'utilisateur : « tué » sur tous les systèmes
                        // (Windows donnerait le code de TerminateProcess).
                        _ if closing.load(Ordering::SeqCst) => ExitStatus { code: None },
                        Ok(status) if status.signal().is_some() => ExitStatus { code: None },
                        // Bit à bit : les NTSTATUS de Windows (0xC000013A…)
                        // deviennent négatifs mais restent lisibles en hexadécimal.
                        Ok(status) => ExitStatus {
                            code: Some(i32::from_ne_bytes(status.exit_code().to_ne_bytes())),
                        },
                        Err(_) => ExitStatus { code: None },
                    };
                    // Récolté : la fermeture (Unix) ne signale plus le groupe.
                    *lock(&exit) = Some(status);
                    let ended = Instant::now();
                    // Libérer le master donne la fin de fichier au lecteur
                    // (ConPTY). Sur un fil à part, hors du verrou :
                    // ClosePseudoConsole peut être lent, l'annonce de la fin
                    // ne l'attend pas.
                    let released = lock(&master).take();
                    let release = thread::Builder::new()
                        .name("session-liberation".into())
                        .spawn(move || drop(released));
                    if let Err(error) = release {
                        log::warn!("fil de libération du PTY non lancé : {error}");
                    }
                    // La fin n'est annoncée qu'une fois la sortie lue et
                    // analysée (sinon `close_on_exit` fermerait avant la
                    // fin de l'affichage), au plus après DRAIN_GRACE.
                    while !shared.drained.load(Ordering::SeqCst) && ended.elapsed() < DRAIN_GRACE {
                        thread::sleep(Duration::from_millis(2));
                    }
                    reported.store(true, Ordering::SeqCst);
                    notify.notify();
                })
                .map_err(|e| spawn_error(e.to_string()))?;
        }

        Ok(Box::new(LocalSession {
            term,
            input,
            chunks,
            shared,
            master,
            killer,
            #[cfg(unix)]
            pid,
            exit,
            reported,
            closing,
            title,
            current_dir,
            size,
            notify,
            view_moved: false,
            replies,
            scrollback: self.scrollback,
        }))
    }
}

fn spawn_writer(mut writer: Box<dyn Write + Send>, input: Receiver<Vec<u8>>) {
    let spawned = thread::Builder::new()
        .name("session-ecriture".into())
        .spawn(move || {
            for bytes in input {
                if writer
                    .write_all(&bytes)
                    .and_then(|()| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
    if let Err(error) = spawned {
        log::error!("fil d'écriture non lancé : {error}");
    }
}

/// S'arrête à la fin de fichier. Sous Unix, aussi au premier envoi refusé
/// (fil d'analyse arrêté) : un orphelin qui garde le PTY ne le retient pas.
/// Sous Windows, il continue de vider le PTY sans rien envoyer jusqu'à la
/// fin de fichier : avant Windows 11 24H2, ClosePseudoConsole peut attendre
/// indéfiniment que sa sortie soit lue (la fin de fichier arrive quand le
/// fil d'attente libère le master).
///
/// Chaque paquet passe d'abord par `dirs` (annonces OSC 7), sans copie et
/// hors du verrou du `Term`.
fn spawn_reader(mut reader: Box<dyn Read + Send>, chunks: SyncSender<Chunk>, mut dirs: DirTracker) {
    let spawned = thread::Builder::new()
        .name("session-lecture".into())
        .spawn(move || {
            let mut buffer = vec![0_u8; READ_CHUNK];
            let mut parser_alive = true;
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) | Err(_) => {
                        // Analyse arrêtée : personne pour la recevoir.
                        let _ = chunks.send(Chunk::End);
                        break;
                    }
                    Ok(n) if parser_alive => {
                        dirs.feed(&buffer[..n]);
                        parser_alive = chunks.send(Chunk::Bytes(buffer[..n].to_vec())).is_ok();
                        if !parser_alive && cfg!(unix) {
                            break;
                        }
                    }
                    // Windows, analyse arrêtée : lu et jeté.
                    Ok(_) => {}
                }
            }
        });
    if let Err(error) = spawned {
        log::error!("fil de lecture non lancé : {error}");
    }
}

/// Analyse les octets lus dans le `Term`, jusqu'à `Stop`, au drapeau
/// d'arrêt ou quand plus personne ne peut envoyer. La fin du processus
/// seule ne l'arrête pas : sa dernière sortie doit encore être lue.
fn spawn_parser(
    term: SharedTerm,
    chunks: Receiver<Chunk>,
    shared: Arc<ParserShared>,
    notify: Arc<dyn Notify>,
) -> std::io::Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("session-analyse".into())
        .spawn(move || {
            let mut parser: Processor<StdSyncHandler> = Processor::new();
            loop {
                let received = match parser.sync_timeout().sync_timeout() {
                    Some(deadline) => {
                        chunks.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    }
                    None => chunks.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                let mut stop = false;
                let mut end = false;
                {
                    let mut term = term.lock();
                    let mut parsed = 0;
                    match received {
                        Ok(Chunk::Bytes(chunk)) => {
                            parser.advance(&mut *term, &chunk);
                            // Ce qui attend déjà, sous le même verrou, dans la limite.
                            parsed = chunk.len();
                            while parsed < MAX_BYTES_PER_LOCK {
                                match chunks.try_recv() {
                                    Ok(Chunk::Bytes(more)) => {
                                        parser.advance(&mut *term, &more);
                                        parsed += more.len();
                                    }
                                    Ok(Chunk::Stop) => {
                                        stop = true;
                                        break;
                                    }
                                    Ok(Chunk::End) => {
                                        end = true;
                                        break;
                                    }
                                    Err(_) => break,
                                }
                            }
                        }
                        Ok(Chunk::End) => end = true,
                        Ok(Chunk::Stop) | Err(RecvTimeoutError::Disconnected) => stop = true,
                        Err(RecvTimeoutError::Timeout) => parser.stop_sync(&mut *term),
                    }
                    stop |= shared.stop.load(Ordering::SeqCst);
                    if (stop || end) && parser.sync_timeout().sync_timeout().is_some() {
                        // Une mise à jour synchronisée en cours : l'appliquer
                        // (plus rien ne viendra la terminer).
                        parser.stop_sync(&mut *term);
                    }
                    shared.publish(modes(&term));
                    // Sous le verrou : une copie de la grille ne voit jamais
                    // des octets comptés mais pas encore analysés.
                    shared.bytes.fetch_add(parsed as u64, Ordering::Relaxed);
                }
                if end {
                    shared.drained.store(true, Ordering::SeqCst);
                }
                notify.notify();
                if stop {
                    break;
                }
            }
            shared.drained.store(true, Ordering::SeqCst);
        })
}

/// Un shell local en cours.
pub struct LocalSession {
    term: SharedTerm,
    input: Sender<Vec<u8>>,
    /// Pour envoyer `Stop` au fil d'analyse.
    chunks: SyncSender<Chunk>,
    shared: Arc<ParserShared>,
    master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    #[cfg(unix)]
    pid: Option<u32>,
    /// Le code de sortie dès que l'enfant est récolté (fermeture sous
    /// Unix) ; [`TerminalSession::exit_status`] ne le rend qu'une fois
    /// `reported`.
    exit: Arc<Mutex<Option<ExitStatus>>>,
    /// La fin est annoncée : sortie analysée, ou délai dépassé.
    reported: Arc<AtomicBool>,
    /// Mis par `close` avant de tuer : la fin est alors rapportée « tuée ».
    closing: Arc<AtomicBool>,
    title: Arc<Mutex<Option<String>>>,
    /// Le dernier dossier annoncé (OSC 7), écrit par le fil de lecture.
    current_dir: SharedDir,
    size: GridSize,
    notify: Arc<dyn Notify>,
    /// La vue a été remontée ou une sélection posée depuis la dernière
    /// saisie : la prochaine saisie prend le verrou du `Term` pour les
    /// remettre à zéro (sinon, elle ne le prend pas).
    view_moved: bool,
    /// Partagé avec l'écouteur (réponses aux demandes du programme).
    replies: Arc<Replies>,
    /// L'historique de l'ouverture, gardé quand le curseur réglé change.
    scrollback: usize,
}

impl TerminalSession for LocalSession {
    fn write(&mut self, bytes: &[u8]) -> Result<(), SessionError> {
        self.write_owned(bytes.to_vec())
    }

    fn send_key(&mut self, input: &KeyInput) -> Result<(), SessionError> {
        // Modes lus sans le verrou du `Term` : l'interface ne l'attend
        // jamais ici (sauf, brièvement, pour ramener une vue remontée).
        match encode_key(input, self.shared.modes()) {
            Some(bytes) => self.write(&bytes),
            None => Ok(()),
        }
    }

    fn modes(&self) -> TermModes {
        self.shared.modes()
    }

    fn scroll(&mut self, to: Scroll) {
        scroll(&mut self.term.lock(), to);
        self.view_moved = true;
        self.notify.notify();
    }

    fn select(&mut self, op: SelectOp) {
        select(&mut self.term.lock(), op);
        self.view_moved = true;
        self.notify.notify();
    }

    fn selection_text(&self) -> Option<String> {
        selection_text(&self.term.lock())
    }

    fn has_selection(&self) -> bool {
        has_selection(&self.term.lock())
    }

    /// Ne touche ni à la vue ni à la sélection.
    fn send_mouse(&mut self, input: &MouseInput) -> Result<(), SessionError> {
        match encode_mouse(input, self.shared.modes()) {
            Some(bytes) => self.send_live(&bytes),
            None => Ok(()),
        }
    }

    fn paste(&mut self, text: &str) -> Result<(), SessionError> {
        // Les octets encodés vont tels quels au fil d'écriture (pas de
        // seconde copie d'un gros collage).
        let bytes = encode_paste(text, self.shared.modes());
        self.write_owned(bytes)
    }

    /// Ne touche ni à la vue ni à la sélection (perdre le focus pour aller
    /// coller ailleurs garde ce qui est sélectionné).
    fn focus_changed(&mut self, focused: bool) -> Result<(), SessionError> {
        match encode_focus(focused, self.shared.modes()) {
            Some(bytes) => self.send_live(&bytes),
            None => Ok(()),
        }
    }

    fn resize(&mut self, size: GridSize) -> Result<(), SessionError> {
        if size == self.size {
            return Ok(());
        }
        // Le `Term` d'abord : la sortie qui suit le signal de taille du PTY
        // est déjà analysée à la nouvelle taille.
        {
            let mut term = self.term.lock();
            term.resize(TermDims::of(size));
            term.selection = None;
        }
        if let Some(master) = lock(&self.master).as_ref() {
            master
                .resize(pty_size(size))
                .map_err(|e| SessionError::Io(e.to_string()))?;
        }
        // Après le PTY : en cas d'erreur, la même taille sera réessayée.
        self.size = size;
        self.replies.set_grid(size);
        Ok(())
    }

    fn snapshot_into(&self, grid: &mut GridBuffer) {
        snapshot(&self.term.lock(), grid);
    }

    fn exit_status(&self) -> Option<ExitStatus> {
        if self.reported.load(Ordering::SeqCst) {
            *lock(&self.exit)
        } else {
            None
        }
    }

    fn title(&self) -> Option<String> {
        lock(&self.title).clone()
    }

    fn current_dir(&self) -> Option<PathBuf> {
        lock(&self.current_dir).clone()
    }

    fn bytes_counter(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.shared.bytes)
    }

    fn set_colors(&mut self, theme: &Theme) {
        self.replies.set_colors(theme);
    }

    fn set_cell_pixels(&mut self, width: u16, height: u16) {
        self.replies.set_cell_pixels(width, height);
    }

    fn set_default_cursor(&mut self, style: CursorStyle, blink: bool) {
        self.term
            .lock()
            .set_options(term_config(self.scrollback, style, blink));
    }

    fn close(&mut self) {
        self.stop_parser();
        if lock(&self.exit).is_some() {
            return;
        }
        self.closing.store(true, Ordering::SeqCst);
        self.terminate();
    }
}

impl LocalSession {
    /// La saisie : ramène la vue en bas, efface la sélection, puis envoie.
    fn write_owned(&mut self, bytes: Vec<u8>) -> Result<(), SessionError> {
        if lock(&self.exit).is_some() {
            return Err(SessionError::Exited);
        }
        self.reset_view();
        self.send(bytes)
    }

    /// Envoie au fil d'écriture, sans toucher à la vue.
    fn send(&self, bytes: Vec<u8>) -> Result<(), SessionError> {
        self.input.send(bytes).map_err(|_| SessionError::Exited)
    }

    /// Comme `write`, sans toucher à la vue ni à la sélection.
    fn send_live(&self, bytes: &[u8]) -> Result<(), SessionError> {
        if lock(&self.exit).is_some() {
            return Err(SessionError::Exited);
        }
        self.send(bytes.to_vec())
    }

    /// La saisie ramène la vue en bas et efface la sélection. Le verrou
    /// n'est pris que si la vue a bougé depuis la dernière saisie ; la
    /// présentation est prévenue après l'avoir relâché.
    fn reset_view(&mut self) {
        if !self.view_moved {
            return;
        }
        self.view_moved = false;
        let changed = {
            let mut term = self.term.lock();
            let changed = term.grid().display_offset() != 0 || term.selection.is_some();
            scroll(&mut term, Scroll::Bottom);
            term.selection = None;
            changed
        };
        if changed {
            self.notify.notify();
        }
    }

    /// Arrête le fil d'analyse sans jamais bloquer : `Stop` s'il y a de la
    /// place dans la file, sinon le drapeau, vu après le paquet en cours.
    /// Le fil rend alors le `Term`, donc l'écouteur et l'écrivain ; le
    /// lecteur s'arrête à son prochain envoi.
    fn stop_parser(&self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // Pleine : le drapeau suffit. Déconnectée : déjà arrêté.
        let _ = self.chunks.try_send(Chunk::Stop);
    }
}

/// Délai laissé au groupe pour finir après SIGHUP, avant SIGKILL.
#[cfg(unix)]
const HANGUP_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

impl LocalSession {
    #[cfg(windows)]
    fn terminate(&mut self) {
        // `kill` rend une erreur quand il réussit : on l'ignore.
        let _ = self.killer.kill();
    }

    /// SIGHUP au groupe, puis SIGKILL s'il vit encore après
    /// [`HANGUP_GRACE`]. Sans attendre : un fil court s'en charge. Une fois
    /// l'enfant récolté (`exit` rempli), on ne signale plus rien : son
    /// numéro a pu être réattribué.
    #[cfg(unix)]
    fn terminate(&mut self) {
        use nix::sys::signal::{killpg, Signal};
        use nix::unistd::Pid;

        let Some(group) = self
            .pid
            .and_then(|pid| i32::try_from(pid).ok())
            .map(Pid::from_raw)
        else {
            let _ = self.killer.kill();
            return;
        };
        // Un groupe déjà parti (ESRCH) n'est pas une erreur ici.
        let _ = killpg(group, Signal::SIGHUP);
        let exit = Arc::clone(&self.exit);
        let spawned = thread::Builder::new()
            .name("session-fermeture".into())
            .spawn(move || {
                let deadline = Instant::now() + HANGUP_GRACE;
                while Instant::now() < deadline {
                    if lock(&exit).is_some() {
                        return;
                    }
                    thread::sleep(std::time::Duration::from_millis(50));
                }
                if lock(&exit).is_none() {
                    let _ = killpg(group, Signal::SIGKILL);
                }
            });
        if let Err(error) = spawned {
            log::error!("fil de fermeture non lancé : {error}");
            let _ = killpg(group, Signal::SIGKILL);
        }
    }
}

impl Drop for LocalSession {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::fakes::CountingNotify;
    use std::thread::JoinHandle;
    use std::time::Duration;

    struct Fixture {
        term: SharedTerm,
        chunks: SyncSender<Chunk>,
        shared: Arc<ParserShared>,
        notify: Arc<CountingNotify>,
        handle: JoinHandle<()>,
        /// Ce que l'écouteur écrit vers le PTY (réponses).
        written: Receiver<Vec<u8>>,
        replies: Arc<Replies>,
    }

    fn fixture() -> Fixture {
        fixture_with(Replies::new(GridSize { cols: 20, rows: 3 }))
    }

    fn fixture_with(replies: Replies) -> Fixture {
        let (writer, written) = mpsc::channel();
        let replies = Arc::new(replies);
        let listener = Listener {
            writer,
            title: Arc::new(Mutex::new(None)),
            replies: Arc::clone(&replies),
        };
        let size = TermDims { cols: 20, rows: 3 };
        let term: SharedTerm = Arc::new(FairMutex::new(Term::new(
            alacritty_terminal::term::Config::default(),
            &size,
            listener,
        )));
        let (chunks, chunks_rx) = mpsc::sync_channel(READ_QUEUE);
        let shared = Arc::new(ParserShared::default());
        let notify = Arc::new(CountingNotify::default());
        let handle = spawn_parser(
            Arc::clone(&term),
            chunks_rx,
            Arc::clone(&shared),
            notify.clone(),
        )
        .expect("fil d'analyse");
        Fixture {
            term,
            chunks,
            shared,
            notify,
            handle,
            written,
            replies,
        }
    }

    fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ready() {
            assert!(Instant::now() < deadline, "délai dépassé : {what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn first_row(term: &SharedTerm) -> String {
        let mut grid = GridBuffer::new(GridSize { cols: 1, rows: 1 });
        snapshot(&term.lock(), &mut grid);
        grid.row_text(0)
    }

    #[test]
    fn l_analyse_s_arrete_sur_stop_meme_si_le_lecteur_vit_encore() {
        let f = fixture();
        f.chunks.send(Chunk::Bytes(b"abc".to_vec())).expect("envoi");
        f.chunks.send(Chunk::Stop).expect("envoi");
        // `f.chunks` reste ouvert : un orphelin garde le PTY, pas de fin de fichier.
        wait_for("arrêt du fil d'analyse", || f.handle.is_finished());
        assert_eq!(Arc::strong_count(&f.term), 1, "le fil a rendu le Term");
        assert_eq!(first_row(&f.term), "abc");
        assert!(f.notify.count() > 0);
    }

    #[test]
    fn l_analyse_s_arrete_sur_le_drapeau_apres_un_paquet() {
        let f = fixture();
        f.shared.stop.store(true, Ordering::SeqCst);
        f.chunks.send(Chunk::Bytes(b"x".to_vec())).expect("envoi");
        wait_for("arrêt du fil d'analyse", || f.handle.is_finished());
        assert_eq!(Arc::strong_count(&f.term), 1);
    }

    #[test]
    fn une_mise_a_jour_synchronisee_en_cours_est_appliquee_a_l_arret() {
        let f = fixture();
        f.chunks
            .send(Chunk::Bytes(b"\x1b[?2026habc".to_vec()))
            .expect("envoi");
        drop(f.chunks);
        wait_for("arrêt du fil d'analyse", || f.handle.is_finished());
        assert_eq!(first_row(&f.term), "abc");
    }

    /// Rend `chunks` lectures de 4 octets puis la fin de fichier, et compte.
    struct CountingReader {
        left: usize,
        reads: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl Read for CountingReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            if self.left == 0 {
                return Ok(0);
            }
            self.left -= 1;
            let n = buf.len().min(4);
            buf[..n].fill(b'x');
            Ok(n)
        }
    }

    /// Sous Windows, ClosePseudoConsole peut attendre que sa sortie soit
    /// lue : le lecteur vide le PTY jusqu'à la fin de fichier même quand le
    /// fil d'analyse est arrêté.
    #[cfg(windows)]
    #[test]
    fn sous_windows_le_lecteur_vide_le_pty_apres_l_arret_de_l_analyse() {
        let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (chunks, chunks_rx) = mpsc::sync_channel(READ_QUEUE);
        drop(chunks_rx);
        let reader = CountingReader {
            left: 50,
            reads: Arc::clone(&reads),
        };
        spawn_reader(
            Box::new(reader),
            chunks,
            DirTracker::new(SharedDir::default()),
        );
        wait_for("lecture jusqu'à la fin de fichier", || {
            reads.load(Ordering::SeqCst) == 51
        });
    }

    #[cfg(unix)]
    #[test]
    fn sous_unix_le_lecteur_s_arrete_au_premier_envoi_refuse() {
        let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (chunks, chunks_rx) = mpsc::sync_channel(READ_QUEUE);
        drop(chunks_rx);
        let reader = CountingReader {
            left: 50,
            reads: Arc::clone(&reads),
        };
        spawn_reader(
            Box::new(reader),
            chunks,
            DirTracker::new(SharedDir::default()),
        );
        wait_for("une lecture", || reads.load(Ordering::SeqCst) >= 1);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(reads.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn les_modes_sont_publies_sans_le_verrou_du_term() {
        let f = fixture();
        assert!(!f.shared.modes().app_cursor);
        f.chunks
            .send(Chunk::Bytes(b"\x1b[?1h".to_vec()))
            .expect("envoi");
        wait_for("mode curseur application", || f.shared.modes().app_cursor);
        // Lisibles même quand le Term est verrouillé ailleurs.
        let guard = f.term.lock();
        assert!(f.shared.modes().app_cursor);
        drop(guard);
        f.chunks
            .send(Chunk::Bytes(b"\x1b[?1l".to_vec()))
            .expect("envoi");
        wait_for("mode curseur normal", || !f.shared.modes().app_cursor);
    }

    #[test]
    fn les_modes_de_la_souris_et_du_collage_sont_publies() {
        let f = fixture();
        // Un terminal neuf : défilement alternatif actif (publié dès le
        // premier paquet ; `open` le publie avant).
        f.chunks.send(Chunk::Bytes(b"x".to_vec())).expect("envoi");
        wait_for("premier paquet", || f.shared.modes().alternate_scroll);
        f.chunks
            .send(Chunk::Bytes(
                b"\x1b[?1000h\x1b[?1006h\x1b[?2004h\x1b[?1004h".to_vec(),
            ))
            .expect("envoi");
        wait_for("souris SGR, collage encadré, focus", || {
            let m = f.shared.modes();
            m.mouse == domain::vt::MouseTracking::Click
                && m.sgr_mouse
                && m.bracketed_paste
                && m.focus_events
        });
        f.chunks
            .send(Chunk::Bytes(b"\x1b[?1000l\x1b[?1049h".to_vec()))
            .expect("envoi");
        wait_for("souris coupée, écran alternatif", || {
            let m = f.shared.modes();
            m.mouse == domain::vt::MouseTracking::Off && m.alt_screen
        });
    }

    /// Envoie `query` (les vrais octets) au fil d'analyse et rend la
    /// réponse écrite vers le PTY.
    fn reply_to(f: &Fixture, query: &[u8]) -> String {
        f.chunks.send(Chunk::Bytes(query.to_vec())).expect("envoi");
        let bytes = f
            .written
            .recv_timeout(Duration::from_secs(5))
            .expect("une réponse");
        String::from_utf8(bytes).expect("utf-8")
    }

    /// Fond, texte, curseur et rouge (ANSI 1) différents d'Unicorns : une
    /// réponse juste prouve que le thème réglé sert.
    fn nuit() -> Theme {
        let mut ansi = Theme::unicorns().ansi;
        ansi[1] = Rgb::hex(0xaa0011);
        Theme {
            name: "Nuit".into(),
            foreground: Rgb::hex(0xece7ff),
            background: Rgb::hex(0x101820),
            cursor: Rgb::hex(0x5adcff),
            ansi,
            ..Theme::unicorns()
        }
    }

    #[rstest::rstest]
    #[case::fond(b"\x1b]11;?\x07", "\x1b]11;rgb:1010/1818/2020\x07")]
    #[case::avant_plan(b"\x1b]10;?\x07", "\x1b]10;rgb:ecec/e7e7/ffff\x07")]
    #[case::curseur(b"\x1b]12;?\x07", "\x1b]12;rgb:5a5a/dcdc/ffff\x07")]
    #[case::fond_termine_par_st(b"\x1b]11;?\x1b\\", "\x1b]11;rgb:1010/1818/2020\x1b\\")]
    #[case::ansi_1(b"\x1b]4;1;?\x07", "\x1b]4;1;rgb:aaaa/0000/1111\x07")]
    #[case::cube_196(b"\x1b]4;196;?\x07", "\x1b]4;196;rgb:ffff/0000/0000\x07")]
    fn les_demandes_de_couleur_recoivent_celles_du_theme(
        #[case] query: &[u8],
        #[case] expected: &str,
    ) {
        let f = fixture();
        f.replies.set_colors(&nuit());
        assert_eq!(reply_to(&f, query), expected);
    }

    #[test]
    fn sans_theme_regle_les_couleurs_sont_celles_d_unicorns() {
        let f = fixture();
        assert_eq!(
            reply_to(&f, b"\x1b]11;?\x07"),
            "\x1b]11;rgb:1717/1111/2626\x07"
        );
    }

    #[test]
    fn la_taille_de_la_zone_en_pixels() {
        let f = fixture();
        f.replies.set_cell_pixels(10, 21);
        // 20 colonnes × 10 px, 3 lignes × 21 px : hauteur puis largeur.
        assert_eq!(reply_to(&f, b"\x1b[14t"), "\x1b[4;63;200t");
        f.replies.set_grid(GridSize { cols: 80, rows: 24 });
        assert_eq!(reply_to(&f, b"\x1b[14t"), "\x1b[4;504;800t");
    }

    #[test]
    fn l_historique_vaut_pour_les_sessions_ouvertes_ensuite() {
        let mut factory = LocalSessionFactory::new(10);
        factory.set_scrollback(500);
        assert_eq!(factory.scrollback, 500);
    }

    /// Les réponses d'une session neuve partent du thème et de la taille de
    /// cellule donnés à la fabrique : une question posée dès le lancement
    /// (avant que la fenêtre ne règle la session) a la bonne réponse.
    #[test]
    fn une_session_neuve_repond_avec_le_theme_de_la_fabrique() {
        let mut factory = LocalSessionFactory::new(10);
        factory.set_replies(&nuit(), (10, 21));
        let f = fixture_with(factory.replies(GridSize { cols: 20, rows: 3 }));
        assert_eq!(
            reply_to(&f, b"\x1b]11;?\x07"),
            "\x1b]11;rgb:1010/1818/2020\x07"
        );
        assert_eq!(reply_to(&f, b"\x1b[14t"), "\x1b[4;63;200t");
    }
}
