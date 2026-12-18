//! Un vrai shell, dans un vrai PTY, sans fenêtre.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use application::errors::SessionError;
use application::fakes::CountingNotify;
use application::grid::GridBuffer;
use application::ports::{SessionFactory, TerminalSession};
use domain::grid::GridSize;
use domain::keys::{Key, Mods, NamedKey};
use domain::profile::Profile;
use domain::vt::KeyInput;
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
    LocalSessionFactory { scrollback: 1000 }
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
            };
            session.send_key(&input).expect("touche");
        }
        let enter = KeyInput {
            key: Key::Named(NamedKey::Enter),
            mods: Mods::NONE,
            text: None,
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
    let error = LocalSessionFactory { scrollback: 10 }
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
    let error = LocalSessionFactory { scrollback: 10 }
        .open(&profile, SIZE, Arc::new(CountingNotify::default()))
        .err()
        .expect("le lancement échoue");
    assert!(matches!(error, SessionError::Spawn { .. }), "{error:?}");
    assert!(
        error.to_string().contains("su-dossier-qui-n-existe-pas-42"),
        "{error}"
    );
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
