//! Jalon 4a : défilement, sélection, souris, collage et focus à travers le
//! port de session (avec le faux).

use std::sync::Arc;

use application::fakes::{CountingNotify, FakeInput, FakeSessionFactory, FakeSessionHandle};
use application::grid::{CellFlags, GridBuffer, ScrollState};
use application::ports::{SessionFactory, TerminalSession};
use domain::grid::GridSize;
use domain::keys::{Key, Mods, NamedKey};
use domain::profile::Profile;
use domain::view::{Scroll, SelectKind, SelectOp, Side, ViewPoint};
use domain::vt::{KeyInput, MouseAction, MouseButton, MouseInput, MouseTracking, TermModes};

const SIZE: GridSize = GridSize { cols: 10, rows: 3 };

struct Setup {
    session: Box<dyn TerminalSession>,
    handle: FakeSessionHandle,
    notify: Arc<CountingNotify>,
}

/// Une session avec les lignes `l0` … `l9` (7 dans l'historique).
fn setup() -> Setup {
    let mut factory = FakeSessionFactory::default();
    let notify = Arc::new(CountingNotify::default());
    let session = factory
        .open(&Profile::new("sh", "/bin/sh"), SIZE, notify.clone())
        .expect("ouverture");
    let handle = factory.last_handle().expect("poignée");
    let lines: Vec<String> = (0..10).map(|i| format!("l{i}")).collect();
    handle.print(&lines.join("\n"));
    Setup {
        session,
        handle,
        notify,
    }
}

fn grid(session: &dyn TerminalSession) -> GridBuffer {
    let mut grid = GridBuffer::new(GridSize { cols: 1, rows: 1 });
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

fn key(c: char) -> KeyInput {
    KeyInput {
        key: Key::Char(c),
        mods: Mods::NONE,
        text: Some(c.to_string()),
        altgr: false,
        keypad: false,
    }
}

#[test]
fn l_instantane_dit_ou_en_est_la_vue() {
    let s = setup();
    let g = grid(s.session.as_ref());
    assert_eq!(
        g.scroll,
        ScrollState {
            offset: 0,
            history: 7
        }
    );
    assert_eq!(rows(&g), ["l7", "l8", "l9"]);
    assert!(g.cursor.visible);
}

#[test]
fn on_remonte_et_on_redescend() {
    let mut s = setup();
    let before = s.notify.count();
    s.session.scroll(Scroll::Lines(2));
    assert!(s.notify.count() > before, "le défilement prévient");
    let g = grid(s.session.as_ref());
    assert_eq!(g.scroll.offset, 2);
    assert_eq!(rows(&g), ["l5", "l6", "l7"]);
    assert!(!g.cursor.visible, "le curseur est sorti de la vue");

    s.session.scroll(Scroll::Top);
    assert_eq!(grid(s.session.as_ref()).scroll.offset, 7);
    s.session.scroll(Scroll::Lines(100));
    assert_eq!(grid(s.session.as_ref()).scroll.offset, 7, "borné");
    s.session.scroll(Scroll::PageDown);
    assert_eq!(grid(s.session.as_ref()).scroll.offset, 4);
    s.session.scroll(Scroll::Lines(-1));
    assert_eq!(grid(s.session.as_ref()).scroll.offset, 3);
    s.session.scroll(Scroll::PageUp);
    assert_eq!(grid(s.session.as_ref()).scroll.offset, 6);
    s.session.scroll(Scroll::Bottom);
    assert_eq!(grid(s.session.as_ref()).scroll.offset, 0);
}

#[test]
fn une_sortie_pendant_qu_on_est_remonte_garde_le_contenu_en_vue() {
    let mut s = setup();
    s.session.scroll(Scroll::Lines(2));
    s.handle.print("\nl10");
    let g = grid(s.session.as_ref());
    assert_eq!(g.scroll.offset, 3);
    assert_eq!(rows(&g), ["l5", "l6", "l7"]);
}

#[test]
fn une_touche_ramene_en_bas_et_efface_la_selection() {
    let mut s = setup();
    s.session.scroll(Scroll::Lines(2));
    s.session.select(SelectOp::Start {
        at: at(0, 0),
        kind: SelectKind::Line,
    });
    assert!(s.session.selection_text().is_some());
    s.session.send_key(&key('x')).expect("touche");
    assert_eq!(grid(s.session.as_ref()).scroll.offset, 0);
    assert_eq!(s.session.selection_text(), None);
}

#[test]
fn une_touche_qui_n_envoie_rien_ne_touche_ni_a_la_vue_ni_a_la_selection() {
    let mut s = setup();
    s.session.scroll(Scroll::Lines(2));
    s.session.select(SelectOp::Start {
        at: at(0, 0),
        kind: SelectKind::Line,
    });
    // F25 : aucune séquence (F13 en a depuis le jalon 4d).
    let f25 = KeyInput {
        key: Key::Named(NamedKey::F(25)),
        mods: Mods::NONE,
        text: None,
        altgr: false,
        keypad: false,
    };
    s.session.send_key(&f25).expect("touche");
    assert_eq!(grid(s.session.as_ref()).scroll.offset, 2);
    assert!(s.session.selection_text().is_some());
}

#[test]
fn ecrire_et_coller_ramenent_en_bas_et_effacent_la_selection() {
    for paste in [false, true] {
        let mut s = setup();
        s.session.scroll(Scroll::Lines(1));
        s.session.select(SelectOp::Start {
            at: at(0, 0),
            kind: SelectKind::Word,
        });
        if paste {
            s.session.paste("y").expect("collage");
        } else {
            s.session.write(b"y").expect("écriture");
        }
        assert_eq!(grid(s.session.as_ref()).scroll.offset, 0);
        assert_eq!(s.session.selection_text(), None);
    }
}

#[test]
fn redimensionner_efface_la_selection() {
    let mut s = setup();
    s.session.select(SelectOp::Start {
        at: at(0, 0),
        kind: SelectKind::Line,
    });
    s.session
        .resize(GridSize { cols: 12, rows: 3 })
        .expect("taille");
    assert_eq!(s.session.selection_text(), None);
}

#[test]
fn la_selection_est_marquee_et_son_texte_lu() {
    let mut s = setup();
    let before = s.notify.count();
    s.session.select(SelectOp::Start {
        at: at(1, 0),
        kind: SelectKind::Simple,
    });
    assert_eq!(s.session.selection_text(), None, "un clic seul : vide");
    s.session.select(SelectOp::Extend(at(2, 1)));
    assert!(s.notify.count() >= before + 2, "chaque changement prévient");
    let g = grid(s.session.as_ref());
    let selected = |r, c| {
        g.cell(r, c)
            .expect("cellule")
            .flags
            .contains(CellFlags::SELECTED)
    };
    assert!(selected(1, 0) && selected(1, 9) && selected(2, 0) && selected(2, 1));
    assert!(!selected(0, 0) && !selected(2, 2));
    assert_eq!(s.session.selection_text().as_deref(), Some("l8\nl9"));

    s.handle.set_selection_text("réglé");
    assert_eq!(s.session.selection_text().as_deref(), Some("réglé"));

    s.session.select(SelectOp::Clear);
    assert_eq!(s.session.selection_text(), None);
    assert_eq!(
        s.handle.select_ops(),
        [
            SelectOp::Start {
                at: at(1, 0),
                kind: SelectKind::Simple
            },
            SelectOp::Extend(at(2, 1)),
            SelectOp::Clear,
        ]
    );
}

#[test]
fn souris_collage_et_focus_sont_notes() {
    let mut s = setup();
    let modes = TermModes {
        mouse: MouseTracking::Click,
        bracketed_paste: true,
        ..TermModes::default()
    };
    s.handle.set_modes(modes);
    assert_eq!(s.session.modes(), modes);
    let click = MouseInput {
        action: MouseAction::Press(MouseButton::Left),
        row: 1,
        col: 2,
        mods: Mods::NONE,
    };
    s.session.send_mouse(&click).expect("souris");
    s.session.paste("a\nb").expect("collage");
    s.session.focus_changed(false).expect("focus");
    assert_eq!(
        s.handle.inputs(),
        [
            FakeInput::Mouse(click),
            FakeInput::Paste("a\nb".into()),
            FakeInput::Focus(false),
        ]
    );
}

#[test]
fn la_souris_et_le_focus_ne_touchent_pas_a_la_selection() {
    let mut s = setup();
    s.handle.set_modes(TermModes {
        mouse: MouseTracking::Click,
        focus_events: true,
        ..TermModes::default()
    });
    s.session.scroll(Scroll::Lines(1));
    s.session.select(SelectOp::Start {
        at: at(0, 0),
        kind: SelectKind::Line,
    });
    s.session.focus_changed(false).expect("focus");
    s.session
        .send_mouse(&MouseInput {
            action: MouseAction::WheelUp,
            row: 0,
            col: 0,
            mods: Mods::NONE,
        })
        .expect("souris");
    assert!(s.session.selection_text().is_some());
    assert_eq!(grid(s.session.as_ref()).scroll.offset, 1);
}

#[test]
fn la_selection_existe_sans_lire_son_texte() {
    let mut s = setup();
    assert!(!s.session.has_selection());
    s.session.select(SelectOp::Start {
        at: at(1, 0),
        kind: SelectKind::Simple,
    });
    assert!(!s.session.has_selection(), "un clic seul : vide");
    s.session.select(SelectOp::Extend(at(1, 1)));
    assert!(s.session.has_selection());
    s.session.send_key(&key('x')).expect("touche");
    assert!(!s.session.has_selection());
}
