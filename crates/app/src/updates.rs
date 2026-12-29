//! Le fil des mises à jour : vérifie 20 s après le lancement puis chaque
//! jour, installe selon la politique et prévient la fenêtre. Repris de
//! dictatingUnicorns ; ici, rien à attendre avant d'installer (le terminal
//! ne redémarre jamais seul : effet au prochain lancement).

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

use application::errors::UpdateError;
use application::ports::Applied;
use application::use_cases::check_for_update::{CheckForUpdate, UpdateOutcome};
use domain::update::{effective_policy, should_check, UpdatePolicy, Version};
use infrastructure::update::state::UpdateState;
use infrastructure::update::{manifest, InstallGate, PagesUpdates, PendingMsi, SITE_URL};
use presentation::update_news::UpdateNews;
use presentation::{UpdateLink, Waker};

/// Laisse la fenêtre et le shell démarrer avant de vérifier.
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(20);
/// Le fil se réveille à ce rythme pour voir si une vérification est due.
const NAP: Duration = Duration::from_secs(60);

/// Partagé avec la fenêtre (politique) et la fin du programme (MSI,
/// remplacement en cours).
#[derive(Clone)]
pub struct UpdateControl {
    /// La politique de config.toml (relue à chaud).
    configured: Arc<Mutex<UpdatePolicy>>,
    state: UpdateState,
    current: Version,
    pub pending: PendingMsi,
    /// Tenu pendant un remplacement : la sortie l'attend.
    pub gate: InstallGate,
}

impl UpdateControl {
    /// La politique appliquée à cette vérification : relue dans l'état à
    /// chaque fois (une autre fenêtre a pu revenir en arrière depuis).
    fn policy(&self) -> UpdatePolicy {
        let configured = *self
            .configured
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        policy_now(configured, &self.state, self.current)
    }
}

/// `configured` corrigée par l'état de l'essai lu maintenant.
fn policy_now(configured: UpdatePolicy, state: &UpdateState, current: Version) -> UpdatePolicy {
    effective_policy(configured, state.read(), current)
}

/// Ce que la fenêtre apprend d'une vérification (rien : rien à dire).
pub fn news_of(outcome: &Result<UpdateOutcome, UpdateError>) -> Option<UpdateNews> {
    match outcome {
        Ok(UpdateOutcome::Off | UpdateOutcome::UpToDate) | Err(_) => None,
        Ok(UpdateOutcome::Available(release)) => Some(UpdateNews::Available(release.version)),
        Ok(UpdateOutcome::Installed(release, Applied::NextLaunch)) => {
            Some(UpdateNews::NextLaunch(release.version))
        }
        Ok(UpdateOutcome::Installed(release, Applied::OnQuit)) => {
            Some(UpdateNews::OnQuit(release.version))
        }
    }
}

/// Lance le fil. Sans vraie clé publique dans ce binaire (le
/// bouche-trou), aucun fil : aucune requête, aucune mise à jour possible.
pub fn start(
    configured: UpdatePolicy,
    exe: PathBuf,
    state: UpdateState,
    current: Version,
) -> Option<(UpdateControl, UpdateLink)> {
    if !manifest::has_release_key() {
        log::warn!(
            "mises à jour : pas de clé publique dans ce binaire, aucune mise à jour possible"
        );
        return None;
    }
    let control = UpdateControl {
        configured: Arc::new(Mutex::new(configured)),
        state,
        current,
        pending: PendingMsi::default(),
        gate: InstallGate::default(),
    };
    let (news_tx, news_rx) = std::sync::mpsc::channel();
    let waker: Waker = Arc::new(OnceLock::new());
    let set_policy = {
        let policy = Arc::clone(&control.configured);
        Box::new(move |configured: UpdatePolicy| {
            *policy.lock().unwrap_or_else(PoisonError::into_inner) = configured;
        })
    };
    let link = UpdateLink {
        news: news_rx,
        waker: Arc::clone(&waker),
        set_policy,
        site_url: SITE_URL.to_string(),
    };
    let thread_control = control.clone();
    let spawned = thread::Builder::new()
        .name("mises à jour".into())
        .spawn(move || run(&thread_control, exe, current, &news_tx, &waker));
    if let Err(e) = spawned {
        log::error!("mises à jour : le fil n'a pas démarré : {e}");
    }
    Some((control, link))
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn run(
    control: &UpdateControl,
    exe: PathBuf,
    current: Version,
    news: &Sender<UpdateNews>,
    waker: &Waker,
) {
    let mut updates =
        PagesUpdates::new(current, exe, control.pending.clone(), control.gate.clone());
    thread::sleep(FIRST_CHECK_DELAY);
    let mut last: Option<u64> = None;
    loop {
        if should_check(last, now()) {
            // Noté même quand la politique est `off` (comme dictatingUnicorns).
            last = Some(now());
            let outcome = CheckForUpdate {
                updates: &mut updates,
                policy: control.policy(),
                current,
            }
            .execute();
            match &outcome {
                Ok(UpdateOutcome::UpToDate) => {
                    log::info!("mises à jour : {current} est la dernière version");
                }
                // Pas la peine de déranger : nouvel essai le lendemain.
                Err(e) => log::warn!("mises à jour : {e}"),
                _ => {}
            }
            if let Some(told) = news_of(&outcome) {
                log::info!("mises à jour : {}", told.text());
                // La fenêtre fermée : plus personne à prévenir.
                let _ = news.send(told);
                if let Some(wake) = waker.get() {
                    wake();
                }
                // Installée : plus rien jusqu'au prochain lancement.
                if !matches!(told, UpdateNews::Available(_)) {
                    return;
                }
            }
        }
        thread::sleep(NAP);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::ports::Release;
    use rstest::rstest;

    const V: Version = Version {
        major: 0,
        minor: 1,
        patch: 1,
    };

    fn release() -> Release {
        Release {
            version: V,
            notes: String::new(),
        }
    }

    #[rstest]
    #[case::coupees(Ok(UpdateOutcome::Off), None)]
    #[case::a_jour(Ok(UpdateOutcome::UpToDate), None)]
    #[case::annoncee(
        Ok(UpdateOutcome::Available(release())),
        Some(UpdateNews::Available(V))
    )]
    #[case::remplacee(
        Ok(UpdateOutcome::Installed(release(), Applied::NextLaunch)),
        Some(UpdateNews::NextLaunch(V))
    )]
    #[case::msi(
        Ok(UpdateOutcome::Installed(release(), Applied::OnQuit)),
        Some(UpdateNews::OnQuit(V))
    )]
    #[case::erreur(Err(UpdateError::Refused("signature fausse".into())), None)]
    fn chaque_issue_et_sa_nouvelle(
        #[case] outcome: Result<UpdateOutcome, UpdateError>,
        #[case] expected: Option<UpdateNews>,
    ) {
        assert_eq!(news_of(&outcome), expected);
    }

    #[test]
    fn la_politique_suit_un_retour_fait_par_une_autre_fenetre() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = dir.path().join("shelling-unicorns.exe");
        let state = UpdateState::for_exe(&exe);
        let v010 = Version {
            major: 0,
            minor: 1,
            patch: 0,
        };
        assert_eq!(
            policy_now(UpdatePolicy::Automatic, &state, v010),
            UpdatePolicy::Automatic
        );
        // Une autre fenêtre (0.1.1) a planté puis est revenue en 0.1.0.
        state
            .write(domain::update::Trial::RolledBack(V))
            .expect("écrit");
        assert_eq!(
            policy_now(UpdatePolicy::Automatic, &state, v010),
            UpdatePolicy::NotifyOnly
        );
        assert_eq!(
            policy_now(UpdatePolicy::Off, &state, v010),
            UpdatePolicy::Off
        );
    }

    /// Le binaire porte le bouche-trou : aucun fil, aucune requête.
    #[test]
    fn sans_cle_publique_aucun_fil() {
        if manifest::has_release_key() {
            return;
        }
        let dir = tempfile::tempdir().expect("dossier");
        let exe = dir.path().join("shelling-unicorns.exe");
        assert!(start(
            UpdatePolicy::Automatic,
            exe.clone(),
            UpdateState::for_exe(&exe),
            V
        )
        .is_none());
    }
}
