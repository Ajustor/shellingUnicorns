//! Jalon 4c : les faux de la configuration (surveillance, modèle, ouverture)
//! et les réponses de couleur et de taille des sessions, tels que la
//! présentation s'en sert dans ses tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use application::errors::{ConfigError, OpenerError};
use application::fakes::{CountingNotify, FakeConfigStore, FakeOpener, FakeSessionFactory};
use application::ports::{ConfigStore, Opener, SessionFactory};
use domain::grid::GridSize;
use domain::profile::Profile;
use domain::theme::Theme;

fn counter() -> (Arc<AtomicUsize>, Box<dyn Fn() + Send + Sync>) {
    let count = Arc::new(AtomicUsize::new(0));
    let inner = Arc::clone(&count);
    (
        count,
        Box::new(move || {
            inner.fetch_add(1, Ordering::SeqCst);
        }),
    )
}

#[test]
fn la_surveillance_previent_tant_que_sa_garde_vit() {
    let store = FakeConfigStore::new(Ok(None));
    let (count, changed) = counter();
    let watch = store.watch(changed).expect("surveillance");
    store.trigger();
    store.trigger();
    assert_eq!(count.load(Ordering::SeqCst), 2);
    drop(watch);
    store.trigger();
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[test]
fn la_surveillance_peut_echouer() {
    let mut store = FakeConfigStore::new(Ok(None));
    store.watch_error = Some(ConfigError::Io("pas de surveillance".into()));
    let (_, changed) = counter();
    assert!(store.watch(changed).is_err());
}

#[test]
fn le_modele_est_ecrit_une_fois_et_rend_son_chemin() {
    let mut store = FakeConfigStore::new(Ok(None));
    store.path = Some(PathBuf::from("/config/config.toml"));
    assert_eq!(store.path(), Some(PathBuf::from("/config/config.toml")));
    assert_eq!(
        store.ensure_template(),
        Ok(PathBuf::from("/config/config.toml"))
    );
    assert_eq!(store.templates(), 1);
}

#[test]
fn sans_dossier_de_configuration_pas_de_modele() {
    let store = FakeConfigStore::new(Ok(None));
    assert_eq!(store.path(), None);
    assert!(store.ensure_template().is_err());
}

#[test]
fn l_ouvreur_note_les_chemins_ou_refuse() {
    let opener = FakeOpener::default();
    opener
        .open(Path::new("/config/config.toml"))
        .expect("ouvert");
    assert_eq!(opener.opened(), vec![PathBuf::from("/config/config.toml")]);

    let refusing = FakeOpener {
        refuse: true,
        ..FakeOpener::default()
    };
    assert!(matches!(
        refusing.open(Path::new("/x")),
        Err(OpenerError(_))
    ));
    assert!(refusing.opened().is_empty());
}

#[test]
fn une_session_garde_ses_couleurs_et_la_taille_de_ses_cellules() {
    let mut factory = FakeSessionFactory::default();
    let mut session = factory
        .open(
            &Profile::new("sh", "/bin/sh"),
            GridSize { cols: 10, rows: 2 },
            Arc::new(CountingNotify::default()),
        )
        .expect("ouverture");
    let handle = factory.last_handle().expect("poignée");
    assert_eq!(handle.colors(), None);
    assert_eq!(handle.cell_pixels(), None);

    let theme = Theme {
        name: "Nuit".into(),
        ..Theme::unicorns()
    };
    session.set_colors(&theme);
    session.set_cell_pixels(14, 28);
    assert_eq!(handle.colors(), Some(theme));
    assert_eq!(handle.cell_pixels(), Some((14, 28)));
}
