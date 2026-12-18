//! Le chargement des polices du système sur un fil à part.

use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;

use application::ports::SystemFonts;

use crate::FontsLoader;

/// Appelle `missing` à sa destruction si la place est encore vide : le fil
/// a paniqué pendant le chargement (sinon, il n'en dirait rien).
struct Guard<F: FnOnce()> {
    slot: Arc<OnceLock<Arc<dyn SystemFonts>>>,
    missing: Option<F>,
}

impl<F: FnOnce()> Drop for Guard<F> {
    fn drop(&mut self) {
        if self.slot.get().is_none() {
            if let Some(missing) = self.missing.take() {
                missing();
            }
        }
    }
}

/// Lance `load` sur le fil « polices » : son résultat va dans `slot`, puis
/// `loaded` prévient la boucle. Si le chargement panique, `missing` le
/// signale (pas de repli pour cette session).
pub fn spawn(
    load: FontsLoader,
    slot: Arc<OnceLock<Arc<dyn SystemFonts>>>,
    loaded: impl FnOnce() + Send + 'static,
    missing: impl FnOnce() + Send + 'static,
) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("polices".into())
        .spawn(move || {
            let guard = Guard {
                slot: Arc::clone(&slot),
                missing: Some(missing),
            };
            let _ = slot.set(load());
            drop(guard);
            loaded();
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::fakes::FakeFonts;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn les_polices_chargees_remplissent_la_place_puis_previennent() {
        let slot = Arc::new(OnceLock::new());
        let notified = Arc::new(AtomicUsize::new(0));
        let missing = Arc::new(AtomicUsize::new(0));
        let (n, m) = (Arc::clone(&notified), Arc::clone(&missing));
        let handle = spawn(
            Box::new(|| Arc::new(FakeFonts::default())),
            Arc::clone(&slot),
            move || {
                n.fetch_add(1, Ordering::SeqCst);
            },
            move || {
                m.fetch_add(1, Ordering::SeqCst);
            },
        )
        .expect("fil lancé");
        handle.join().expect("pas de panique");
        assert!(slot.get().is_some());
        assert_eq!(notified.load(Ordering::SeqCst), 1);
        assert_eq!(missing.load(Ordering::SeqCst), 0);
    }

    /// Le chargement panique : la place reste vide, et c'est dit (journal).
    #[test]
    fn une_panique_du_chargement_est_signalee() {
        let slot = Arc::new(OnceLock::new());
        let missing = Arc::new(AtomicUsize::new(0));
        let m = Arc::clone(&missing);
        let handle = spawn(
            Box::new(|| panic!("police corrompue")),
            Arc::clone(&slot),
            || panic!("pas de « chargé » sans polices"),
            move || {
                m.fetch_add(1, Ordering::SeqCst);
            },
        )
        .expect("fil lancé");
        assert!(handle.join().is_err());
        assert!(slot.get().is_none());
        assert_eq!(missing.load(Ordering::SeqCst), 1);
    }
}
