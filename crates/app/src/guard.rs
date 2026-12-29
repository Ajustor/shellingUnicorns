//! La garde du lancement : l'essai d'une version installée par
//! remplacement de l'exécutable (étape 6 du brief). Avant d'ouvrir la
//! fenêtre, l'état `<exe>.update-state` dit s'il faut marquer le
//! lancement, oublier l'état ou revenir au `.old` (la version précédente a
//! planté avant sa première image). Seul le chemin qui ouvre une fenêtre
//! passe par ici : `--help`, `--version` et une erreur d'usage n'y
//! touchent pas.

use std::path::{Path, PathBuf};

use application::errors::UpdateError;
use domain::update::{first_frame_ends_trial, on_launch, LaunchStep, Trial, Version};
use infrastructure::update::install::{lock_path, old_path, take_lock, FileLock};
use infrastructure::update::state::{hold_trial, trial_alive, UpdateState};

/// Ce que `main` fait après la garde.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guarded {
    /// Ouvrir la fenêtre.
    Continue,
    /// L'ancienne version est remise : la relancer et sortir.
    Relaunch,
}

/// Remet `old` à la place de `exe` (`install::restore_previous` dans l'app).
pub type Restore<'a> = &'a dyn Fn(&Path, &Path) -> Result<(), UpdateError>;

/// La garde, pour `exe` en version `current`, à l'heure `now` (secondes
/// Unix). Rend aussi le verrou de l'essai quand ce lancement en commence
/// un : à garder jusqu'à la fin de l'essai (première image ou fenêtre
/// montrée) ; il dit aux autres lancements que l'essai vit.
pub fn launch_guard(
    exe: &Path,
    current: Version,
    now: u64,
    restore: Restore<'_>,
) -> (Guarded, Option<FileLock>) {
    let state = UpdateState::for_exe(exe);
    let old = old_path(exe);
    let trial = state.read();
    if trial.is_none() && state.path().exists() {
        // Illisible (déjà journalisé) : oublié, plutôt que relu à chaque
        // lancement.
        state.clear();
    }
    // Seul le verrou de la version en essai compte (une fenêtre d'un
    // essai passé peut vivre encore).
    let alive = match trial {
        Some(Trial::Started(v, _)) => trial_alive(exe, v),
        _ => false,
    };
    match on_launch(trial, current, old.is_file(), alive, now) {
        LaunchStep::Nothing => (Guarded::Continue, None),
        LaunchStep::MarkStarted(v) => {
            // Le verrou d'abord : dès que `started` est écrit, un autre
            // lancement doit voir l'essai vivant.
            let lock = match hold_trial(exe, v) {
                Ok(lock) => lock,
                Err(e) => {
                    log::warn!("mises à jour : verrou de l'essai non pris : {e}");
                    None
                }
            };
            if let Err(e) = state.write(Trial::Started(v, now)) {
                log::warn!("mises à jour : essai de {v} non noté : {e}");
            }
            (Guarded::Continue, lock)
        }
        LaunchStep::Forget => {
            state.clear();
            (Guarded::Continue, None)
        }
        LaunchStep::RollBack(v) => (roll_back(exe, &state, &old, v, restore), None),
    }
}

/// Le retour à `.old`, sous le verrou du remplacement (jamais pendant
/// qu'une autre fenêtre installe). Raté : l'état reste, le prochain
/// lancement réessaiera.
fn roll_back(
    exe: &Path,
    state: &UpdateState,
    old: &Path,
    v: Version,
    restore: Restore<'_>,
) -> Guarded {
    let _lock = match take_lock(&lock_path(exe)) {
        Ok(lock) => lock,
        Err(e) => {
            log::warn!("mises à jour : retour remis à plus tard : {e}");
            return Guarded::Continue;
        }
    };
    log::error!("la version {v} a planté avant sa première image : retour à la précédente");
    match restore(old, exe) {
        Ok(()) => {
            if let Err(e) = state.write(Trial::RolledBack(v)) {
                // Sans `rolled-back`, au moins plus de `started` : la
                // version remise ne se croira pas plantée.
                log::error!("mises à jour : retour non noté ({e}) : état effacé");
                state.clear();
            }
            Guarded::Relaunch
        }
        Err(e) => {
            log::error!("mises à jour : retour impossible : {e}");
            Guarded::Continue
        }
    }
}

/// À la première image présentée : l'essai de `current` est réussi,
/// l'état effacé et `.old` retiré.
pub fn first_frame(exe: &Path, current: Version) {
    let state = UpdateState::for_exe(exe);
    if !first_frame_ends_trial(state.read(), current) {
        return;
    }
    state.clear();
    let old: PathBuf = old_path(exe);
    match std::fs::remove_file(&old) {
        Ok(()) => log::info!("mises à jour : la version {current} a démarré, essai réussi"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::warn!("mises à jour : {} non retiré : {e}", old.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::update::STARTUP_GRACE_SECS;
    use infrastructure::update::install::state_path;
    use std::cell::Cell;

    const V: Version = Version {
        major: 0,
        minor: 1,
        patch: 1,
    };
    const T: u64 = 1_767_000_000;

    struct Copy {
        _dir: tempfile::TempDir,
        exe: PathBuf,
    }

    /// Un faux exe dans un dossier temporaire, l'état `state` et un `.old`
    /// si `old`.
    fn copy(state: Option<&str>, old: bool) -> Copy {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = dir.path().join("shelling-unicorns.exe");
        std::fs::write(&exe, b"nouvelle").expect("exe");
        if let Some(state) = state {
            std::fs::write(state_path(&exe), state).expect("état");
        }
        if old {
            std::fs::write(old_path(&exe), b"ancienne").expect("old");
        }
        Copy { _dir: dir, exe }
    }

    fn state_of(exe: &Path) -> Option<String> {
        std::fs::read_to_string(state_path(exe)).ok()
    }

    fn never(_: &Path, _: &Path) -> Result<(), UpdateError> {
        panic!("rien ne doit être remis");
    }

    #[test]
    fn premier_lancement_d_une_version_installee() {
        let c = copy(Some("pending 0.1.1\n"), true);
        assert_eq!(launch_guard(&c.exe, V, T, &never).0, Guarded::Continue);
        assert_eq!(
            state_of(&c.exe).as_deref(),
            Some("started 0.1.1 1767000000\n")
        );
        first_frame(&c.exe, V);
        assert_eq!(state_of(&c.exe), None);
        assert!(!old_path(&c.exe).exists());
    }

    #[test]
    fn un_plantage_avant_la_premiere_image_remet_l_ancienne() {
        let c = copy(Some("started 0.1.1 1767000000"), true);
        let restored = Cell::new(false);
        let restore = |old: &Path, exe: &Path| {
            std::fs::rename(old, exe).expect("remis");
            restored.set(true);
            Ok(())
        };
        let later = T + STARTUP_GRACE_SECS + 1;
        assert_eq!(
            launch_guard(&c.exe, V, later, &restore).0,
            Guarded::Relaunch
        );
        assert!(restored.get());
        assert_eq!(std::fs::read(&c.exe).expect("exe"), b"ancienne");
        assert_eq!(state_of(&c.exe).as_deref(), Some("rolled-back 0.1.1\n"));
    }

    #[test]
    fn un_retour_rate_garde_l_etat_et_continue() {
        let c = copy(Some("started 0.1.1 1767000000"), true);
        let restore = |_: &Path, _: &Path| Err(UpdateError::Install("refusé".into()));
        let later = T + STARTUP_GRACE_SECS + 1;
        assert_eq!(
            launch_guard(&c.exe, V, later, &restore).0,
            Guarded::Continue
        );
        // Le prochain lancement réessaiera.
        assert_eq!(
            state_of(&c.exe).as_deref(),
            Some("started 0.1.1 1767000000")
        );
        assert_eq!(std::fs::read(&c.exe).expect("exe"), b"nouvelle");
        assert!(old_path(&c.exe).exists());
    }

    #[test]
    fn le_premier_lancement_tient_le_verrou_de_l_essai() {
        let c = copy(Some("pending 0.1.1\n"), true);
        let (next, lock) = launch_guard(&c.exe, V, T, &never);
        assert_eq!(next, Guarded::Continue);
        assert!(lock.is_some());
        assert!(trial_alive(&c.exe, V));
        // Ce processus vit : même longtemps après, sans image, pas de retour.
        let later = T + STARTUP_GRACE_SECS + 100;
        assert_eq!(launch_guard(&c.exe, V, later, &never).0, Guarded::Continue);
        assert!(old_path(&c.exe).exists());
        drop(lock);
        // Mort sans image : le lancement suivant revient en arrière.
        let restore = |old: &Path, exe: &Path| {
            std::fs::rename(old, exe).expect("remis");
            Ok(())
        };
        assert_eq!(
            launch_guard(&c.exe, V, later, &restore).0,
            Guarded::Relaunch
        );
    }

    /// Une fenêtre d'un essai passé vit encore (elle tient le verrou de la
    /// 0.1.0) : la 0.1.1, morte sans image, revient quand même en arrière.
    #[test]
    fn le_verrou_d_un_ancien_essai_ne_bloque_pas_le_retour() {
        let c = copy(Some("started 0.1.1 1767000000"), true);
        let v010 = Version {
            major: 0,
            minor: 1,
            patch: 0,
        };
        let _old_trial = hold_trial(&c.exe, v010).expect("verrou").expect("libre");
        let restore = |old: &Path, exe: &Path| {
            std::fs::rename(old, exe).expect("remis");
            Ok(())
        };
        let later = T + STARTUP_GRACE_SECS + 1;
        assert_eq!(
            launch_guard(&c.exe, V, later, &restore).0,
            Guarded::Relaunch
        );
    }

    #[test]
    fn pas_de_retour_pendant_qu_une_autre_fenetre_installe() {
        let c = copy(Some("started 0.1.1 1767000000"), true);
        let held = take_lock(&lock_path(&c.exe)).expect("verrou");
        let later = T + STARTUP_GRACE_SECS + 1;
        assert_eq!(launch_guard(&c.exe, V, later, &never).0, Guarded::Continue);
        assert_eq!(
            state_of(&c.exe).as_deref(),
            Some("started 0.1.1 1767000000")
        );
        drop(held);
    }

    #[test]
    fn une_autre_fenetre_qui_demarre_n_est_pas_un_plantage() {
        let c = copy(Some("started 0.1.1 1767000000"), true);
        assert_eq!(launch_guard(&c.exe, V, T + 5, &never).0, Guarded::Continue);
        assert_eq!(
            state_of(&c.exe).as_deref(),
            Some("started 0.1.1 1767000000")
        );
        assert!(old_path(&c.exe).exists());
    }

    #[test]
    fn sans_old_un_plantage_oublie_l_etat() {
        let c = copy(Some("started 0.1.1 1"), false);
        assert_eq!(launch_guard(&c.exe, V, T, &never).0, Guarded::Continue);
        assert_eq!(state_of(&c.exe), None);
    }

    #[test]
    fn apres_un_retour_l_etat_reste_pour_l_ancienne() {
        let c = copy(Some("rolled-back 0.2.0"), false);
        assert_eq!(launch_guard(&c.exe, V, T, &never).0, Guarded::Continue);
        assert_eq!(state_of(&c.exe).as_deref(), Some("rolled-back 0.2.0"));
        // La première image d'une version qui n'est pas en essai ne
        // touche à rien.
        first_frame(&c.exe, V);
        assert_eq!(state_of(&c.exe).as_deref(), Some("rolled-back 0.2.0"));
    }

    #[test]
    fn un_etat_illisible_est_oublie() {
        let c = copy(Some(""), true);
        assert_eq!(launch_guard(&c.exe, V, T, &never).0, Guarded::Continue);
        assert_eq!(state_of(&c.exe), None);
        assert!(old_path(&c.exe).exists());
    }

    #[test]
    fn sans_etat_rien_ne_change() {
        let c = copy(None, true);
        assert_eq!(launch_guard(&c.exe, V, T, &never).0, Guarded::Continue);
        first_frame(&c.exe, V);
        assert_eq!(state_of(&c.exe), None);
        assert!(
            old_path(&c.exe).exists(),
            "un .old sans essai n'est pas retiré"
        );
    }
}
