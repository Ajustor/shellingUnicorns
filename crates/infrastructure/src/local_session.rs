//! Session locale : un shell dans un PTY (portable-pty), émulé par
//! alacritty_terminal.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::Config;
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use alacritty_terminal::Term;
use application::errors::SessionError;
use application::grid::GridBuffer;
use application::ports::{Notify, SessionFactory, TerminalSession};
use domain::grid::GridSize;
use domain::profile::Profile;
use domain::session::ExitStatus;
use domain::vt::{encode_key, KeyInput};
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};

use crate::term_grid::{modes, snapshot, TermDims};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Paquets lus d'avance au plus (64 Kio chacun) : au-delà, le lecteur attend.
const READ_QUEUE: usize = 8;
/// Octets analysés au plus par prise du verrou du `Term`, pour que la
/// présentation puisse copier la grille même pendant un flot continu.
const MAX_BYTES_PER_LOCK: usize = 1024 * 1024;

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

/// Reçoit les événements du `Term`, appelé sous son verrou : ne verrouille
/// jamais le `Term` et ne notifie pas (le fil d'analyse le fait).
struct Listener {
    writer: Sender<Vec<u8>>,
    title: Arc<Mutex<Option<String>>>,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(text) => {
                // Si l'écrivain est arrêté, la session se termine : rien à faire.
                let _ = self.writer.send(text.into_bytes());
            }
            Event::Title(title) => *lock(&self.title) = Some(title),
            Event::ResetTitle => *lock(&self.title) = None,
            _ => {}
        }
    }
}

type SharedTerm = Arc<FairMutex<Term<Listener>>>;

/// Ouvre des shells locaux.
#[derive(Debug, Clone)]
pub struct LocalSessionFactory {
    /// Lignes d'historique gardées par session.
    pub scrollback: usize,
}

impl SessionFactory for LocalSessionFactory {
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

        let title = Arc::new(Mutex::new(None));
        let config = Config {
            scrolling_history: self.scrollback,
            ..Config::default()
        };
        let listener = Listener {
            writer: input.clone(),
            title: Arc::clone(&title),
        };
        let term: SharedTerm = Arc::new(FairMutex::new(Term::new(
            config,
            &TermDims::of(size),
            listener,
        )));

        let (bytes, bytes_rx) = mpsc::sync_channel::<Vec<u8>>(READ_QUEUE);
        spawn_reader(reader, bytes);
        spawn_parser(Arc::clone(&term), bytes_rx, Arc::clone(&notify));

        let master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>> =
            Arc::new(Mutex::new(Some(pair.master)));
        let exit = Arc::new(Mutex::new(None));
        let closing = Arc::new(AtomicBool::new(false));
        {
            let master = Arc::clone(&master);
            let exit = Arc::clone(&exit);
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
                        Ok(status) => ExitStatus {
                            code: i32::try_from(status.exit_code()).ok(),
                        },
                        Err(_) => ExitStatus { code: None },
                    };
                    *lock(&exit) = Some(status);
                    // Libérer le master donne la fin de fichier au lecteur (ConPTY).
                    // Hors du verrou : ClosePseudoConsole peut être lent.
                    let released = lock(&master).take();
                    drop(released);
                    notify.notify();
                })
                .map_err(|e| spawn_error(e.to_string()))?;
        }

        Ok(Box::new(LocalSession {
            term,
            input,
            master,
            killer,
            exit,
            closing,
            title,
            size,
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

fn spawn_reader(mut reader: Box<dyn Read + Send>, bytes: SyncSender<Vec<u8>>) {
    let spawned = thread::Builder::new()
        .name("session-lecture".into())
        .spawn(move || {
            let mut buffer = vec![0_u8; 64 * 1024];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if bytes.send(buffer[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
    if let Err(error) = spawned {
        log::error!("fil de lecture non lancé : {error}");
    }
}

fn spawn_parser(term: SharedTerm, bytes: Receiver<Vec<u8>>, notify: Arc<dyn Notify>) {
    let spawned = thread::Builder::new()
        .name("session-analyse".into())
        .spawn(move || {
            let mut parser: Processor<StdSyncHandler> = Processor::new();
            loop {
                let received = match parser.sync_timeout().sync_timeout() {
                    Some(deadline) => {
                        bytes.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    }
                    None => bytes.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                {
                    let mut term = term.lock();
                    match received {
                        Ok(chunk) => {
                            parser.advance(&mut *term, &chunk);
                            // Ce qui attend déjà, sous le même verrou, dans la limite.
                            let mut parsed = chunk.len();
                            while parsed < MAX_BYTES_PER_LOCK {
                                let Ok(more) = bytes.try_recv() else { break };
                                parser.advance(&mut *term, &more);
                                parsed += more.len();
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => parser.stop_sync(&mut *term),
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                notify.notify();
            }
        });
    if let Err(error) = spawned {
        log::error!("fil d'analyse non lancé : {error}");
    }
}

/// Un shell local en cours.
pub struct LocalSession {
    term: SharedTerm,
    input: Sender<Vec<u8>>,
    master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    exit: Arc<Mutex<Option<ExitStatus>>>,
    /// Mis par `close` avant de tuer : la fin est alors rapportée « tuée ».
    closing: Arc<AtomicBool>,
    title: Arc<Mutex<Option<String>>>,
    size: GridSize,
}

impl TerminalSession for LocalSession {
    fn write(&mut self, bytes: &[u8]) -> Result<(), SessionError> {
        if lock(&self.exit).is_some() {
            return Err(SessionError::Exited);
        }
        self.input
            .send(bytes.to_vec())
            .map_err(|_| SessionError::Exited)
    }

    fn send_key(&mut self, input: &KeyInput) -> Result<(), SessionError> {
        let modes = modes(&self.term.lock());
        match encode_key(input, modes) {
            Some(bytes) => self.write(&bytes),
            None => Ok(()),
        }
    }

    fn resize(&mut self, size: GridSize) -> Result<(), SessionError> {
        if size == self.size {
            return Ok(());
        }
        if let Some(master) = lock(&self.master).as_ref() {
            master
                .resize(pty_size(size))
                .map_err(|e| SessionError::Io(e.to_string()))?;
        }
        self.term.lock().resize(TermDims::of(size));
        self.size = size;
        Ok(())
    }

    fn snapshot_into(&self, grid: &mut GridBuffer) {
        snapshot(&self.term.lock(), grid);
    }

    fn exit_status(&self) -> Option<ExitStatus> {
        *lock(&self.exit)
    }

    fn title(&self) -> Option<String> {
        lock(&self.title).clone()
    }

    fn close(&mut self) {
        if lock(&self.exit).is_some() {
            return;
        }
        self.closing.store(true, Ordering::SeqCst);
        // Sous Windows, `kill` rend une erreur quand il réussit : on l'ignore.
        let _ = self.killer.kill();
    }
}

impl Drop for LocalSession {
    fn drop(&mut self) {
        if lock(&self.exit).is_none() {
            self.close();
        }
    }
}
