//! Un vrai shell, dans un vrai PTY, sans fenêtre.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use application::errors::SessionError;
use application::fakes::CountingNotify;
use application::grid::{CellFlags, GridBuffer};
use application::ports::{SessionFactory, TerminalSession};
use domain::grid::GridSize;
use domain::keys::{Key, Mods, NamedKey};
use domain::profile::Profile;
use domain::view::{Scroll, SelectKind, SelectOp, Side, ViewPoint};
use domain::vt::{KeyInput, MouseTracking};
use infrastructure::local_session::LocalSessionFactory;

const SIZE: GridSize = GridSize { cols: 80, rows: 24 };

/// Attend `ready` jusqu'à 15 s.
fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ready() {
        assert!(Instant::now() < deadline, "délai dépassé : {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

fn screen(session: &dyn TerminalSession) -> String {
    let mut grid = GridBuffer::new(SIZE);
    session.snapshot_into(&mut grid);
    (0..grid.size().rows)
        .map(|r| grid.row_text(r))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Une commande qui écrit « licorne » et se termine avec le code 7.
fn one_shot() -> Profile {
    let mut p = if cfg!(windows) {
        Profile::new("cmd", "cmd.exe")
    } else {
        Profile::new("sh", "/bin/sh")
    };
    p.args = if cfg!(windows) {
        vec!["/c".into(), "echo licorne& exit 7".into()]
    } else {
        vec!["-c".into(), "echo licorne; exit 7".into()]
    };
    p
}

fn interactive() -> Profile {
    if cfg!(windows) {
        let mut p = Profile::new("cmd", "cmd.exe");
        p.args = vec!["/q".into()];
        p
    } else {
        Profile::new("sh", "/bin/sh")
    }
}

fn open(profile: &Profile, notify: Arc<CountingNotify>) -> Box<dyn TerminalSession> {
    LocalSessionFactory::new(1000)
        .open(profile, SIZE, notify)
        .expect("le shell démarre")
}

#[test]
fn la_sortie_d_une_commande_rapide_et_son_code_sont_gardes() {
    let notify = Arc::new(CountingNotify::default());
    let session = open(&one_shot(), notify.clone());
    wait_for("fin du processus", || session.exit_status().is_some());
    wait_for("« licorne » à l'écran", || {
        screen(session.as_ref()).contains("licorne")
    });
    assert_eq!(session.exit_status().and_then(|s| s.code), Some(7));
    assert!(notify.count() > 0);
    // Au moins « licorne » et sa fin de ligne ont été lus et analysés.
    assert!(
        session.bytes_received() >= "licorne\r\n".len() as u64,
        "{}",
        session.bytes_received()
    );
}

/// Écrit 3000 lignes numérotées, puis « fin du flot », et se termine.
fn long_output() -> Profile {
    let mut p = if cfg!(windows) {
        Profile::new("cmd", "cmd.exe")
    } else {
        Profile::new("sh", "/bin/sh")
    };
    p.args = if cfg!(windows) {
        vec![
            "/c".into(),
            "for /l %i in (1,1,3000) do @echo ligne %i& echo fin du flot".into(),
        ]
    } else {
        vec![
            "-c".into(),
            "i=1; while [ $i -le 3000 ]; do echo ligne $i; i=$((i+1)); done; echo fin du flot"
                .into(),
        ]
    };
    p
}

#[test]
fn la_fin_n_est_annoncee_qu_une_fois_la_sortie_lue() {
    let notify = Arc::new(CountingNotify::default());
    let session = open(&long_output(), notify);
    let deadline = Instant::now() + Duration::from_secs(30);
    while session.exit_status().is_none() {
        assert!(
            Instant::now() < deadline,
            "délai dépassé : fin du processus"
        );
        thread::sleep(Duration::from_millis(1));
    }
    // Dès que la fin est annoncée, la dernière ligne est dans la grille
    // (sinon `close_on_exit` fermerait avant la fin de la sortie).
    let at_exit = session.bytes_received();
    let text = screen(session.as_ref());
    assert!(text.contains("fin du flot"), "{text}");
    // Et plus rien n'arrive ensuite : tout était lu et analysé.
    thread::sleep(Duration::from_millis(500));
    assert_eq!(session.bytes_received(), at_exit);
}

#[test]
fn on_tape_une_commande_on_redimensionne_puis_on_quitte() {
    let notify = Arc::new(CountingNotify::default());
    let mut session = open(&interactive(), notify);
    let type_text = |session: &mut Box<dyn TerminalSession>, text: &str| {
        for c in text.chars() {
            let input = KeyInput {
                key: Key::Char(c),
                mods: Mods::NONE,
                text: Some(c.to_string()),
                altgr: false,
                keypad: false,
            };
            session.send_key(&input).expect("touche");
        }
        let enter = KeyInput {
            key: Key::Named(NamedKey::Enter),
            mods: Mods::NONE,
            text: None,
            altgr: false,
            keypad: false,
        };
        session.send_key(&enter).expect("entrée");
    };
    // La réponse diffère de la saisie (expansion par le shell) : on attend
    // bien la sortie de la commande, pas l'écho de ce qu'on a tapé.
    let (command, reply) = if cfg!(windows) {
        ("echo bonjour-%OS%", "bonjour-Windows_NT")
    } else {
        ("echo bonjour-$((40+2))", "bonjour-42")
    };
    type_text(&mut session, command);
    wait_for("la réponse du shell", || {
        screen(session.as_ref()).contains(reply)
    });

    let larger = GridSize {
        cols: 100,
        rows: 30,
    };
    session.resize(larger).expect("redimensionnement");
    let mut grid = GridBuffer::new(SIZE);
    session.snapshot_into(&mut grid);
    assert_eq!(grid.size(), larger);

    type_text(&mut session, "exit");
    wait_for("fin du shell", || session.exit_status().is_some());
    assert_eq!(session.exit_status().and_then(|s| s.code), Some(0));
    assert_eq!(session.write(b"x"), Err(SessionError::Exited));
}

/// Un programme qui écrit sans fin.
fn flood() -> Profile {
    let mut p = if cfg!(windows) {
        Profile::new("cmd", "cmd.exe")
    } else {
        Profile::new("sh", "/bin/sh")
    };
    p.args = if cfg!(windows) {
        vec![
            "/c".into(),
            "for /l %i in (0,0,1) do @echo licorne-licorne-licorne-licorne-licorne".into(),
        ]
    } else {
        vec![
            "-c".into(),
            "yes licorne-licorne-licorne-licorne-licorne".into(),
        ]
    };
    p
}

#[test]
fn un_flot_continu_ne_bloque_ni_la_copie_ni_la_fermeture() {
    let notify = Arc::new(CountingNotify::default());
    let mut session = open(&flood(), notify);
    wait_for("le flot commence", || {
        screen(session.as_ref()).contains("licorne")
    });
    for _ in 0..20 {
        let start = Instant::now();
        let _ = screen(session.as_ref());
        assert!(
            start.elapsed() < Duration::from_millis(500),
            "copie bloquée {:?}",
            start.elapsed()
        );
        thread::sleep(Duration::from_millis(10));
    }
    session.close();
    wait_for("fin après fermeture", || session.exit_status().is_some());
}

#[test]
fn fermer_arrete_le_processus() {
    let notify = Arc::new(CountingNotify::default());
    let mut session = open(&interactive(), notify);
    session.close();
    wait_for("fin après fermeture", || session.exit_status().is_some());
    // Fermé par l'utilisateur : « tué », sur tous les systèmes.
    assert_eq!(session.exit_status().and_then(|s| s.code), None);
}

#[test]
fn un_programme_absent_est_nomme_dans_l_erreur() {
    let profile = Profile::new("absent", "programme-qui-n-existe-pas-42");
    let error = LocalSessionFactory::new(10)
        .open(&profile, SIZE, Arc::new(CountingNotify::default()))
        .err()
        .expect("le lancement échoue");
    assert!(
        error.to_string().contains("programme-qui-n-existe-pas-42"),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn fermer_tue_aussi_un_programme_qui_ignore_sighup() {
    let mut profile = Profile::new("sh", "/bin/sh");
    profile.args = vec!["-c".into(), "trap '' HUP; echo pret; sleep 1000".into()];
    let mut session = open(&profile, Arc::new(CountingNotify::default()));
    wait_for("le piège est posé", || {
        screen(session.as_ref()).contains("pret")
    });
    let start = Instant::now();
    session.close();
    wait_for("fin malgré SIGHUP ignoré", || {
        session.exit_status().is_some()
    });
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(session.exit_status().and_then(|s| s.code), None);
}

#[test]
fn un_dossier_de_depart_absent_est_nomme_dans_l_erreur() {
    let mut profile = interactive();
    let missing = std::env::temp_dir().join("su-dossier-qui-n-existe-pas-42");
    profile.cwd = Some(missing.clone());
    let error = LocalSessionFactory::new(10)
        .open(&profile, SIZE, Arc::new(CountingNotify::default()))
        .err()
        .expect("le lancement échoue");
    assert!(matches!(error, SessionError::Spawn { .. }), "{error:?}");
    assert!(
        error.to_string().contains("su-dossier-qui-n-existe-pas-42"),
        "{error}"
    );
}

#[test]
fn un_fichier_comme_dossier_de_depart_est_nomme_dans_l_erreur() {
    let dir = tempfile::tempdir().expect("dossier temporaire");
    let file = dir.path().join("pas-un-dossier.txt");
    std::fs::write(&file, b"x").expect("fichier");
    let mut profile = interactive();
    profile.cwd = Some(file);
    let error = LocalSessionFactory::new(10)
        .open(&profile, SIZE, Arc::new(CountingNotify::default()))
        .err()
        .expect("le lancement échoue");
    let text = error.to_string();
    assert!(text.contains("pas-un-dossier.txt"), "{text}");
    assert!(text.contains("n'est pas un dossier"), "{text}");
}

#[test]
fn un_dossier_de_depart_absent_se_dit_absent() {
    let mut profile = interactive();
    profile.cwd = Some(std::env::temp_dir().join("su-dossier-qui-n-existe-pas-43"));
    let error = LocalSessionFactory::new(10)
        .open(&profile, SIZE, Arc::new(CountingNotify::default()))
        .err()
        .expect("le lancement échoue");
    assert!(error.to_string().contains("n'existe pas"), "{error}");
}

/// Un code NTSTATUS (ici STATUS_CONTROL_C_EXIT) dépasse `i32::MAX` en
/// non signé : il est gardé tel quel, bit à bit.
#[cfg(windows)]
#[test]
fn un_code_de_sortie_windows_au_dela_de_i32_max_est_garde() {
    let mut profile = Profile::new("cmd", "cmd.exe");
    profile.args = vec!["/c".into(), "exit -1073741510".into()];
    let session = open(&profile, Arc::new(CountingNotify::default()));
    wait_for("fin du processus", || session.exit_status().is_some());
    assert_eq!(
        session.exit_status().and_then(|s| s.code),
        Some(0xC000_013A_u32 as i32)
    );
}

// --- Jalon 4a : historique, sélection, modes et collage. ---

fn grid(session: &dyn TerminalSession) -> GridBuffer {
    let mut grid = GridBuffer::new(SIZE);
    session.snapshot_into(&mut grid);
    grid
}

fn rows(grid: &GridBuffer) -> Vec<String> {
    (0..grid.size().rows).map(|r| grid.row_text(r)).collect()
}

fn at(row: u16, col: u16) -> ViewPoint {
    ViewPoint {
        row,
        col,
        side: Side::Left,
    }
}

/// 200 lignes (`ligne1` … `ligne200`), puis `fin`, puis la fin du processus.
fn two_hundred_lines() -> Profile {
    let mut p = if cfg!(windows) {
        Profile::new("cmd", "cmd.exe")
    } else {
        Profile::new("sh", "/bin/sh")
    };
    p.args = if cfg!(windows) {
        vec![
            "/c".into(),
            "(for /l %i in (1,1,200) do @echo ligne%i) & echo fin".into(),
        ]
    } else {
        vec![
            "-c".into(),
            "i=1; while [ $i -le 200 ]; do echo ligne$i; i=$((i+1)); done; echo fin".into(),
        ]
    };
    p
}

/// Ouvre les 200 lignes et attend qu'elles soient toutes là (le processus
/// est fini : plus rien n'arrive ensuite).
fn history_session() -> Box<dyn TerminalSession> {
    let session = open(&two_hundred_lines(), Arc::new(CountingNotify::default()));
    wait_for("fin du processus", || session.exit_status().is_some());
    wait_for("« fin » à l'écran", || {
        rows(&grid(session.as_ref())).iter().any(|r| r == "fin")
    });
    session
}

fn row_of(grid: &GridBuffer, text: &str) -> u16 {
    (0..grid.size().rows)
        .find(|&r| grid.row_text(r) == text)
        .unwrap_or_else(|| panic!("« {text} » absent : {:?}", rows(grid)))
}

#[test]
fn l_historique_garde_ce_qui_sort_de_l_ecran() {
    let mut session = history_session();
    let bottom = grid(session.as_ref());
    assert_eq!(bottom.scroll.offset, 0);
    assert!(bottom.scroll.history > 0, "{:?}", bottom.scroll);

    session.scroll(Scroll::Lines(5));
    let up = grid(session.as_ref());
    assert_eq!(up.scroll.offset, 5);
    assert!(!up.cursor.visible || up.cursor.row >= 5);
    let (before, after) = (rows(&bottom), rows(&up));
    for r in 0..(usize::from(SIZE.rows) - 5) {
        assert_eq!(after[r + 5], before[r], "ligne {r} de la vue du bas");
    }

    session.scroll(Scroll::Bottom);
    assert_eq!(grid(session.as_ref()).scroll.offset, 0);
    session.scroll(Scroll::Top);
    let top = grid(session.as_ref());
    assert_eq!(top.scroll.offset, top.scroll.history);
}

#[test]
fn un_mot_et_une_ligne_se_selectionnent_et_sont_marques() {
    let mut session = history_session();
    let g = grid(session.as_ref());
    let row = row_of(&g, "ligne190");
    session.select(SelectOp::Start {
        at: at(row, 2),
        kind: SelectKind::Word,
    });
    assert_eq!(session.selection_text().as_deref(), Some("ligne190"));
    assert!(session.has_selection());
    let g = grid(session.as_ref());
    let selected = |c| {
        g.cell(row, c)
            .expect("cellule")
            .flags
            .contains(CellFlags::SELECTED)
    };
    assert!((0..8).all(selected));
    assert!(!selected(8));

    session.select(SelectOp::Start {
        at: at(row, 0),
        kind: SelectKind::Line,
    });
    assert_eq!(session.selection_text().as_deref(), Some("ligne190"));
}

#[test]
fn la_selection_dans_la_vue_remontee() {
    let mut session = history_session();
    session.scroll(Scroll::Lines(30));
    let g = grid(session.as_ref());
    let expected = g.row_text(3);
    assert!(expected.starts_with("ligne"), "{expected}");
    session.select(SelectOp::Start {
        at: at(3, 0),
        kind: SelectKind::Line,
    });
    assert_eq!(session.selection_text(), Some(expected));
}

/// Un shell interactif qui a de l'historique.
fn interactive_with_history() -> Box<dyn TerminalSession> {
    let mut session = open(&interactive(), Arc::new(CountingNotify::default()));
    let command: &[u8] = if cfg!(windows) {
        b"for /l %i in (1,1,60) do @echo ligne%i\r"
    } else {
        b"i=1; while [ $i -le 60 ]; do echo ligne$i; i=$((i+1)); done\r"
    };
    session.write(command).expect("commande");
    wait_for("les 60 lignes", || {
        rows(&grid(session.as_ref())).iter().any(|r| r == "ligne60")
    });
    session
}

#[test]
fn une_saisie_ramene_en_bas_et_efface_la_selection() {
    let mut session = interactive_with_history();
    session.scroll(Scroll::Lines(5));
    assert!(grid(session.as_ref()).scroll.offset >= 5);
    session.select(SelectOp::Start {
        at: at(0, 0),
        kind: SelectKind::Line,
    });
    assert!(session.selection_text().is_some());
    let x = KeyInput {
        key: Key::Char('x'),
        mods: Mods::NONE,
        text: Some("x".into()),
        altgr: false,
        keypad: false,
    };
    session.send_key(&x).expect("touche");
    assert_eq!(grid(session.as_ref()).scroll.offset, 0);
    assert_eq!(session.selection_text(), None);
    session.close();
}

#[test]
fn redimensionner_efface_la_selection() {
    let mut session = interactive_with_history();
    session.select(SelectOp::Start {
        at: at(0, 0),
        kind: SelectKind::Line,
    });
    assert!(session.selection_text().is_some());
    session
        .resize(GridSize { cols: 90, rows: 24 })
        .expect("taille");
    assert_eq!(session.selection_text(), None);
    session.close();
}

/// Un programme qui active la souris SGR et le collage encadré, puis
/// renvoie ce qu'il lit (l'écho du terminal le montre aussi).
fn mouse_and_paste_app() -> Profile {
    let mut p = if cfg!(windows) {
        Profile::new("cmd", "cmd.exe")
    } else {
        Profile::new("sh", "/bin/sh")
    };
    p.args = if cfg!(windows) {
        vec![
            "/q".into(),
            "/k".into(),
            "echo \u{1b}[?1000h\u{1b}[?1006h\u{1b}[?2004hpret".into(),
        ]
    } else {
        vec![
            "-c".into(),
            "printf '\\033[?1000h\\033[?1006h\\033[?2004hpret\\n'; cat".into(),
        ]
    };
    p
}

/// Sous Windows, ConPTY transmet le collage encadré (2004) demandé par un
/// programme en mode texte, mais pas le suivi de la souris (1000, 1006) :
/// celui-ci est vérifié sous Unix ici, et partout par le fil d'analyse
/// (tests unitaires de `local_session`).
#[test]
fn les_modes_demandes_par_le_programme_sont_publies_et_le_collage_arrive() {
    let mut session = open(&mouse_and_paste_app(), Arc::new(CountingNotify::default()));
    wait_for("le programme est prêt", || {
        screen(session.as_ref()).contains("pret")
    });
    wait_for("collage encadré", || session.modes().bracketed_paste);
    if cfg!(unix) {
        wait_for("souris SGR", || {
            let m = session.modes();
            m.mouse == MouseTracking::Click && m.sgr_mouse
        });
    }
    session.paste("colle42\n").expect("collage");
    wait_for("le texte collé revient", || {
        screen(session.as_ref()).contains("colle42")
    });
    session.close();
}

/// Le curseur réglé : celui des sessions ouvertes ensuite, et changé à
/// chaud dans la session en cours, l'historique gardé.
#[test]
fn le_curseur_regle_vaut_a_l_ouverture_et_a_chaud() {
    use application::grid::CursorShape;
    use domain::cursor::CursorStyle;

    let mut factory = LocalSessionFactory::new(1000);
    factory.set_default_cursor(CursorStyle::Bar, true);
    let mut session = factory
        .open(&interactive(), SIZE, Arc::new(CountingNotify::default()))
        .expect("le shell démarre");
    let cursor = |session: &dyn TerminalSession| grid(session).cursor;
    // ConPTY peut demander lui-même une forme au démarrage : on attend
    // celle du réglage.
    wait_for("curseur barre clignotant", || {
        let c = cursor(session.as_ref());
        c.shape == CursorShape::Bar && c.blinking
    });
    session.set_default_cursor(CursorStyle::Underline, false);
    let c = cursor(session.as_ref());
    assert_eq!((c.shape, c.blinking), (CursorShape::Underline, false));
    session.close();
}

/// Un shell qui annonce son dossier (OSC 7) : la session le retient, même
/// après la fin du processus.
#[test]
fn le_dossier_annonce_par_le_shell_est_retenu() {
    use std::path::PathBuf;

    let (mut profile, expected) = if cfg!(windows) {
        (
            Profile::new("cmd", "cmd.exe"),
            PathBuf::from(r"C:\Windows\System32"),
        )
    } else {
        (Profile::new("sh", "/bin/sh"), PathBuf::from("/tmp/dépôt"))
    };
    profile.args = if cfg!(windows) {
        vec![
            "/c".into(),
            "echo \u{1b}]7;file://localhost/C:/Windows/System32\u{1b}\\& echo annonce".into(),
        ]
    } else {
        vec![
            "-c".into(),
            "printf '\\033]7;file://localhost/tmp/d%%C3%%A9p%%C3%%B4t\\007annonce\\n'".into(),
        ]
    };
    let session = open(&profile, Arc::new(CountingNotify::default()));
    assert_eq!(session.current_dir(), None);
    let started = Instant::now();
    wait_for("dossier annoncé", || {
        session.current_dir().as_ref() == Some(&expected)
    });
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "annonce vue en {:?}",
        started.elapsed()
    );
    wait_for("fin du processus", || session.exit_status().is_some());
    assert_eq!(session.current_dir(), Some(expected));
}
