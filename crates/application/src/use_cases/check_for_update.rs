//! Vérifier les mises à jour selon la politique. Le terminal ne redémarre
//! jamais seul : une version installée prend effet au prochain lancement.

use domain::update::{UpdatePolicy, Version};

use crate::errors::UpdateError;
use crate::ports::{Applied, Release, Updates};

/// Ce qu'une vérification a donné.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateOutcome {
    /// Les mises à jour sont coupées : rien n'a été demandé.
    Off,
    UpToDate,
    /// Une version existe ; la politique demande seulement de prévenir.
    Available(Release),
    /// Installée ; prend effet comme indiqué (jamais de redémarrage forcé).
    Installed(Release, Applied),
}

pub struct CheckForUpdate<'a> {
    pub updates: &'a mut dyn Updates,
    pub policy: UpdatePolicy,
    /// La version de l'app : une version qui n'est pas plus récente est
    /// ignorée, même si le site la propose (garde contre un adaptateur fautif).
    pub current: Version,
}

impl CheckForUpdate<'_> {
    pub fn execute(&mut self) -> Result<UpdateOutcome, UpdateError> {
        if self.policy == UpdatePolicy::Off {
            return Ok(UpdateOutcome::Off);
        }
        let Some(release) = self.updates.latest()? else {
            return Ok(UpdateOutcome::UpToDate);
        };
        if release.version <= self.current {
            return Ok(UpdateOutcome::UpToDate);
        }
        if self.policy == UpdatePolicy::NotifyOnly {
            return Ok(UpdateOutcome::Available(release));
        }
        let downloaded = self.updates.download(&release)?;
        let applied = self.updates.install(downloaded)?;
        Ok(UpdateOutcome::Installed(release, applied))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::UpdateError;
    use crate::fakes::{FakeUpdates, UpdateCall};
    use crate::ports::Downloaded;
    use domain::update::Version;
    use rstest::rstest;

    const CURRENT: Version = Version {
        major: 0,
        minor: 1,
        patch: 0,
    };

    fn release() -> Release {
        release_of(Version {
            major: 0,
            minor: 2,
            patch: 0,
        })
    }

    fn release_of(version: Version) -> Release {
        Release {
            version,
            notes: "Nouveautés".into(),
        }
    }

    fn run(updates: &mut FakeUpdates, policy: UpdatePolicy) -> Result<UpdateOutcome, UpdateError> {
        CheckForUpdate {
            updates,
            policy,
            current: CURRENT,
        }
        .execute()
    }

    #[test]
    fn rien_n_est_demande_quand_les_mises_a_jour_sont_coupees() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        assert_eq!(run(&mut updates, UpdatePolicy::Off), Ok(UpdateOutcome::Off));
        assert!(calls.all().is_empty());
    }

    #[test]
    fn une_app_a_jour_ne_telecharge_rien() {
        let (mut updates, calls) = FakeUpdates::new(None);
        assert_eq!(
            run(&mut updates, UpdatePolicy::Automatic),
            Ok(UpdateOutcome::UpToDate)
        );
        assert_eq!(calls.all(), vec![UpdateCall::Latest]);
    }

    #[rstest]
    #[case(UpdatePolicy::Automatic, CURRENT)]
    #[case(UpdatePolicy::NotifyOnly, CURRENT)]
    #[case(UpdatePolicy::Automatic, Version { major: 0, minor: 0, patch: 9 })]
    fn une_version_qui_n_est_pas_plus_recente_est_ignoree(
        #[case] policy: UpdatePolicy,
        #[case] version: Version,
    ) {
        let (mut updates, calls) = FakeUpdates::new(Some(release_of(version)));
        assert_eq!(run(&mut updates, policy), Ok(UpdateOutcome::UpToDate));
        assert_eq!(calls.all(), vec![UpdateCall::Latest]);
    }

    #[test]
    fn prevenir_seulement_ne_telecharge_pas() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        assert_eq!(
            run(&mut updates, UpdatePolicy::NotifyOnly),
            Ok(UpdateOutcome::Available(release()))
        );
        assert_eq!(calls.all(), vec![UpdateCall::Latest]);
    }

    #[test]
    fn automatique_telecharge_puis_installe_ce_qui_a_ete_telecharge() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        assert_eq!(
            run(&mut updates, UpdatePolicy::Automatic),
            Ok(UpdateOutcome::Installed(release(), Applied::NextLaunch))
        );
        assert_eq!(
            calls.all(),
            vec![
                UpdateCall::Latest,
                UpdateCall::Download(release()),
                UpdateCall::Install(release())
            ]
        );
    }

    #[test]
    fn un_site_injoignable_est_une_erreur() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        updates.refuse_latest = Some(UpdateError::Network("hors ligne".into()));
        assert_eq!(
            run(&mut updates, UpdatePolicy::Automatic),
            Err(UpdateError::Network("hors ligne".into()))
        );
        assert_eq!(calls.all(), vec![UpdateCall::Latest]);
    }

    #[test]
    fn un_telechargement_refuse_n_installe_rien() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        updates.refuse_download = Some(UpdateError::Refused("signature fausse".into()));
        assert_eq!(
            run(&mut updates, UpdatePolicy::Automatic),
            Err(UpdateError::Refused("signature fausse".into()))
        );
        assert_eq!(
            calls.all(),
            vec![UpdateCall::Latest, UpdateCall::Download(release())]
        );
    }

    #[test]
    fn une_installation_ratee_est_une_erreur() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        updates.refuse_install = Some(UpdateError::Install("disque plein".into()));
        assert_eq!(
            run(&mut updates, UpdatePolicy::Automatic),
            Err(UpdateError::Install("disque plein".into()))
        );
        assert_eq!(
            calls.all(),
            vec![
                UpdateCall::Latest,
                UpdateCall::Download(release()),
                UpdateCall::Install(release())
            ]
        );
    }

    #[test]
    fn le_jeton_de_telechargement_porte_sa_version() {
        let downloaded = Downloaded::new(release());
        assert_eq!(downloaded.release(), &release());
    }
}
