//! Le réveil de la boucle winit par les sessions, regroupé.

use std::sync::atomic::{AtomicBool, Ordering};

use application::ports::Notify;

/// Un `Notify` qui ne réveille la boucle qu'une fois tant que la fenêtre
/// n'a pas relu la session (`consumed`).
pub struct Wake {
    pending: AtomicBool,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Wake {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            pending: AtomicBool::new(false),
            wake: Box::new(wake),
        }
    }

    /// À appeler juste **avant** de relire la session : une sortie arrivée
    /// pendant la lecture redemandera un réveil.
    pub fn consumed(&self) {
        self.pending.store(false, Ordering::SeqCst);
    }
}

impl Notify for Wake {
    fn notify(&self) {
        if !self.pending.swap(true, Ordering::SeqCst) {
            (self.wake)();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn counting() -> (Arc<Wake>, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        (
            Arc::new(Wake::new(move || {
                c.fetch_add(1, Ordering::SeqCst);
            })),
            count,
        )
    }

    #[test]
    fn mille_notifications_un_seul_reveil() {
        let (wake, count) = counting();
        for _ in 0..1000 {
            wake.notify();
        }
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn apres_lecture_un_nouveau_reveil_part() {
        let (wake, count) = counting();
        wake.notify();
        wake.consumed();
        wake.notify();
        wake.notify();
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn des_fils_qui_notifient_ensemble_ne_reveillent_qu_une_fois() {
        let (wake, count) = counting();
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let w = Arc::clone(&wake);
                std::thread::spawn(move || (0..500).for_each(|_| w.notify()))
            })
            .collect();
        threads.into_iter().for_each(|t| t.join().expect("fil"));
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
}
