//! Ouvrir une session : choisir le profil, lancer le shell.

use std::sync::Arc;

use domain::grid::GridSize;
use domain::profile::{pick_profile, Profile};
use thiserror::Error;

use crate::errors::SessionError;
use crate::ports::{Notify, SessionFactory, ShellDetector, TerminalSession};

/// Une session ouverte et le profil qui l'a lancée.
pub struct OpenedSession {
    pub profile: Profile,
    pub session: Box<dyn TerminalSession>,
}

/// Pourquoi aucune session n'a pu s'ouvrir (montré dans le panneau).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OpenError {
    #[error("aucun shell trouvé sur ce système")]
    NoShell,
    #[error("profil « {profile} » : {source}")]
    Spawn {
        profile: String,
        source: SessionError,
    },
}

pub struct OpenSession<'a> {
    pub factory: &'a mut dyn SessionFactory,
    pub detector: &'a dyn ShellDetector,
}

impl OpenSession<'_> {
    /// Ouvre le profil `preferred` (sinon le premier shell trouvé) à la
    /// taille `size` ; `notify` sera appelé à chaque nouvelle sortie.
    pub fn execute(
        &mut self,
        preferred: Option<&str>,
        size: GridSize,
        notify: Arc<dyn Notify>,
    ) -> Result<OpenedSession, OpenError> {
        let profiles = self.detector.profiles();
        let profile = pick_profile(&profiles, preferred)
            .ok_or(OpenError::NoShell)?
            .profile
            .clone();
        let session = self
            .factory
            .open(&profile, size, notify)
            .map_err(|source| OpenError::Spawn {
                profile: profile.name.clone(),
                source,
            })?;
        Ok(OpenedSession { profile, session })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{CountingNotify, FakeSessionFactory, FakeShellDetector};

    const SIZE: GridSize = GridSize { cols: 80, rows: 24 };

    fn detector() -> FakeShellDetector {
        FakeShellDetector(vec![
            Profile::new("pwsh", "pwsh.exe"),
            Profile::new("cmd", "cmd.exe"),
        ])
    }

    fn open(
        factory: &mut FakeSessionFactory,
        detector: &FakeShellDetector,
        preferred: Option<&str>,
    ) -> Result<OpenedSession, OpenError> {
        OpenSession { factory, detector }.execute(
            preferred,
            SIZE,
            Arc::new(CountingNotify::default()),
        )
    }

    #[test]
    fn le_premier_shell_par_defaut() {
        let mut factory = FakeSessionFactory::default();
        let opened = open(&mut factory, &detector(), None);
        assert!(matches!(&opened, Ok(o) if o.profile.name == "pwsh"));
        assert_eq!(factory.opened(), &[("pwsh".to_string(), SIZE)]);
    }

    #[test]
    fn le_shell_prefere_s_il_existe() {
        let mut factory = FakeSessionFactory::default();
        let opened = open(&mut factory, &detector(), Some("cmd"));
        assert!(matches!(&opened, Ok(o) if o.profile.name == "cmd"));
    }

    #[test]
    fn sans_shell_on_le_dit() {
        let mut factory = FakeSessionFactory::default();
        let opened = open(&mut factory, &FakeShellDetector::default(), None);
        assert!(matches!(opened, Err(OpenError::NoShell)));
        assert!(factory.opened().is_empty());
    }

    #[test]
    fn un_shell_qui_ne_demarre_pas_est_nomme_dans_l_erreur() {
        // Les champs `opened` et `handles` sont privés à `fakes` : pas de
        // `..Default::default()` ici, on modifie le champ public après coup.
        let mut factory = FakeSessionFactory::default();
        factory.refuse = Some(SessionError::Spawn {
            program: "pwsh.exe".into(),
            reason: "introuvable".into(),
        });
        let error = match open(&mut factory, &detector(), None) {
            Err(error) => error,
            Ok(_) => panic!("la session n'aurait pas dû s'ouvrir"),
        };
        assert_eq!(
            error.to_string(),
            "profil « pwsh » : impossible de lancer « pwsh.exe » : introuvable"
        );
        assert_eq!(
            OpenError::NoShell.to_string(),
            "aucun shell trouvé sur ce système"
        );
    }
}
