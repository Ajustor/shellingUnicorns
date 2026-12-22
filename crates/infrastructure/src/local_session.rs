//! Session locale : un shell dans un PTY (portable-pty), émulé par
//! alacritty_terminal.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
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
use domain::view::{Scroll, SelectOp};
use domain::vt::{
    encode_focus, encode_key, encode_mouse, encode_paste, KeyInput, MouseInput, TermModes,
};
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};

use crate::term_grid::{
    has_selection, modes, pack_modes, scroll, select, selection_text, snapshot, unpack_modes,
    TermDims,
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
}

/// Ce que le fil d'analyse partage avec la session, sans le verrou du `Term`.
#[derive(Debug, Default)]
struct ParserShared {
    /// Arrêt demandé, vu après chaque paquet (quand `Stop` ne trouve pas de
    /// place dans une file pleine).
    stop: AtomicBool,
    /// Les modes du terminal publiés après chaque paquet ([`pack_modes`]),
    /// lus sans le verrou du `Term` (touches, souris, collage, focus).
    modes: AtomicU32,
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
        // Vérifié ici pour une même erreur sur tous les systèmes (ConPTY
        // lancerait quand même).
        if let Some(cwd) = &profile.cwd {
            if !cwd.is_dir() {
                return Err(spawn_error(format!(
                    "le dossier de départ « {} » n'existe pas",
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

        let (chunks, chunks_rx) = mpsc::sync_channel::<Chunk>(READ_QUEUE);
        let shared = Arc::new(ParserShared::default());
        // Les modes d'un terminal neuf (le défilement alternatif est actif
        // par défaut), avant le premier paquet.
        shared.publish(modes(&term.lock()));
        spawn_reader(reader, chunks.clone());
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
                        // Bit à bit : les NTSTATUS de Windows (0xC000013A…)
                        // deviennent négatifs mais restent lisibles en hexadécimal.
                        Ok(status) => ExitStatus {
                            code: Some(i32::from_ne_bytes(status.exit_code().to_ne_bytes())),
                        },
                        Err(_) => ExitStatus { code: None },
                    };
                    *lock(&exit) = Some(status);
                    // Prévenir d'abord : la libération du master peut être lente.
                    notify.notify();
                    // Libérer le master donne la fin de fichier au lecteur (ConPTY).
                    // Hors du verrou : ClosePseudoConsole peut être lent.
                    let released = lock(&master).take();
                    drop(released);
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
            closing,
            title,
            size,
            notify,
            view_moved: false,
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
fn spawn_reader(mut reader: Box<dyn Read + Send>, chunks: SyncSender<Chunk>) {
    let spawned = thread::Builder::new()
        .name("session-lecture".into())
        .spawn(move || {
            let mut buffer = vec![0_u8; READ_CHUNK];
            let mut parser_alive = true;
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) if parser_alive => {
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
                {
                    let mut term = term.lock();
                    match received {
                        Ok(Chunk::Bytes(chunk)) => {
                            parser.advance(&mut *term, &chunk);
                            // Ce qui attend déjà, sous le même verrou, dans la limite.
                            let mut parsed = chunk.len();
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
                                    Err(_) => break,
                                }
                            }
                        }
                        Ok(Chunk::Stop) | Err(RecvTimeoutError::Disconnected) => stop = true,
                        Err(RecvTimeoutError::Timeout) => parser.stop_sync(&mut *term),
                    }
                    stop |= shared.stop.load(Ordering::SeqCst);
                    if stop && parser.sync_timeout().sync_timeout().is_some() {
                        // Une mise à jour synchronisée en cours : l'appliquer.
                        parser.stop_sync(&mut *term);
                    }
                    shared.publish(modes(&term));
                }
                notify.notify();
                if stop {
                    break;
                }
            }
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
    exit: Arc<Mutex<Option<ExitStatus>>>,
    /// Mis par `close` avant de tuer : la fin est alors rapportée « tuée ».
    closing: Arc<AtomicBool>,
    title: Arc<Mutex<Option<String>>>,
    size: GridSize,
    notify: Arc<dyn Notify>,
    /// La vue a été remontée ou une sélection posée depuis la dernière
    /// saisie : la prochaine saisie prend le verrou du `Term` pour les
    /// remettre à zéro (sinon, elle ne le prend pas).
    view_moved: bool,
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

    // Les réponses aux demandes de couleurs et de taille arrivent avec
    // l'écouteur (commit suivant).
    fn set_colors(&mut self, _theme: &domain::theme::Theme) {}

    fn set_cell_pixels(&mut self, _width: u16, _height: u16) {}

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
    }

    fn fixture() -> Fixture {
        let listener = Listener {
            writer: mpsc::channel().0,
            title: Arc::new(Mutex::new(None)),
        };
        let size = TermDims { cols: 20, rows: 3 };
        let term: SharedTerm = Arc::new(FairMutex::new(Term::new(
            Config::default(),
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
        spawn_reader(Box::new(reader), chunks);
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
        spawn_reader(Box::new(reader), chunks);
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
}
