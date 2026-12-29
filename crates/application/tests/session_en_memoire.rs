//! Fin du jalon 2 : ouvrir une session (fausse, en mémoire), y écrire,
//! lire sa grille, la redimensionner, la voir se terminer.

use std::sync::Arc;

use application::errors::SessionError;
use application::fakes::{CountingNotify, FakeSessionFactory, FakeShellDetector};
use application::grid::GridBuffer;
use application::ports::SessionFactory;
use application::use_cases::open_session::OpenSession;
use domain::grid::GridSize;
use domain::keys::{Key, Mods};
use domain::profile::Profile;
use domain::session::{should_close, CloseOnExit};
use domain::vt::KeyInput;

#[test]
fn une_session_en_memoire_de_bout_en_bout() {
    let size = GridSize { cols: 20, rows: 3 };
    let mut factory = FakeSessionFactory::default();
    let detector = FakeShellDetector(vec![
        Profile::new("pwsh", "pwsh.exe"),
        Profile::new("cmd", "cmd.exe"),
    ]);
    let notify = Arc::new(CountingNotify::default());

    let opened = OpenSession {
        factory: &mut factory,
        detector: &detector,
        start_dir: None,
    }
    .execute(None, size, notify.clone())
    .expect("la session devait s'ouvrir");
    assert_eq!(opened.profile.name, "pwsh");
    let mut session = opened.session;

    // Ce qu'on écrit revient dans la grille, et la présentation est prévenue.
    session
        .write(b"echo licorne\r\n")
        .expect("la session accepte la saisie");
    assert_eq!(notify.count(), 1);
    let mut grid = GridBuffer::new(GridSize { cols: 1, rows: 1 });
    session.snapshot_into(&mut grid);
    assert_eq!(grid.size(), size);
    assert_eq!(grid.row_text(0), "echo licorne");
    assert_eq!((grid.cursor.row, grid.cursor.col), (1, 0));

    // Quand les lignes débordent, on voit les dernières.
    session
        .write(b"un\ndeux\ntrois")
        .expect("la session accepte la saisie");
    session.snapshot_into(&mut grid);
    assert_eq!(
        [grid.row_text(0), grid.row_text(1), grid.row_text(2)],
        ["un".to_string(), "deux".to_string(), "trois".to_string()]
    );

    // Redimensionner prévient la session ; l'instantané suit.
    let larger = GridSize { cols: 40, rows: 5 };
    session.resize(larger).expect("redimensionnement accepté");
    session.snapshot_into(&mut grid);
    assert_eq!(grid.size(), larger);
    let handle = factory.last_handle().expect("une session ouverte");
    assert_eq!(handle.size(), larger);

    // Le titre demandé par le programme remonte, après un notify.
    let before = notify.count();
    handle.set_title("~/licornes");
    assert_eq!(notify.count(), before + 1);
    assert_eq!(session.title().as_deref(), Some("~/licornes"));

    // Le processus se termine : plus de saisie, et le panneau se ferme
    // selon la règle.
    assert_eq!(session.exit_status(), None);
    let before = notify.count();
    handle.exit(0);
    assert_eq!(notify.count(), before + 1);
    let status = session.exit_status().expect("un code de sortie");
    assert!(should_close(CloseOnExit::OnSuccess, status));
    assert_eq!(session.write(b"x"), Err(SessionError::Exited));
}

#[test]
fn une_touche_et_la_fermeture_passent_par_la_session() {
    let mut factory = FakeSessionFactory::default();
    let notify = Arc::new(CountingNotify::default());
    let mut session = factory
        .open(
            &Profile::new("sh", "/bin/sh"),
            GridSize { cols: 10, rows: 2 },
            notify.clone(),
        )
        .expect("ouverture");
    let key = |c: char| KeyInput {
        key: Key::Char(c),
        mods: Mods::NONE,
        text: Some(c.to_string()),
        altgr: false,
        keypad: false,
    };
    session.send_key(&key('o')).expect("touche");
    session.send_key(&key('k')).expect("touche");
    let mut grid = GridBuffer::new(GridSize { cols: 10, rows: 2 });
    session.snapshot_into(&mut grid);
    assert_eq!(grid.row_text(0), "ok");

    session.close();
    assert!(session.exit_status().is_some());
    assert_eq!(session.write(b"x"), Err(SessionError::Exited));
}
