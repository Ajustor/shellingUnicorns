//! Ouvrir une session : choisir le profil, lancer le shell.

use std::fmt;
use std::path::PathBuf;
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
    /// Le shell préféré de la configuration, quand il n'a pas été trouvé
    /// (un autre a été ouvert ; la présentation le dit).
    pub missing_preferred: Option<String>,
}

impl fmt::Debug for OpenedSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenedSession")
            .field("profile", &self.profile)
            .field("missing_preferred", &self.missing_preferred)
            .finish_non_exhaustive()
    }
}

/// Pourquoi aucune session n'a pu s'ouvrir (montré dans le panneau).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OpenError {
    #[error("aucun shell trouvé sur ce système")]
    NoShell,
    /// La cause est dans le message ; le champ ne s'appelle pas `source`
    /// pour que thiserror n'en fasse pas aussi `Error::source()` (la cause
    /// serait écrite deux fois dans une chaîne d'erreurs).
    #[error("profil « {profile} » : {error}")]
    Spawn {
        profile: String,
        error: SessionError,
    },
}

pub struct OpenSession<'a> {
    pub factory: &'a mut dyn SessionFactory,
    pub detector: &'a dyn ShellDetector,
    /// Le dossier de départ demandé (`-d`) : il remplace celui du profil
    /// choisi par [`OpenSession::execute`]. Sans effet sur
    /// [`OpenSession::launch`], dont le profil porte déjà son dossier.
    pub start_dir: Option<PathBuf>,
}

impl OpenSession<'_> {
    /// Ouvre le profil `preferred` (sinon le premier shell trouvé) à la
    /// taille `size` ; `notify` sera appelé à chaque changement visible
    /// (sortie, fin du processus, titre), voir [`Notify`].
    pub fn execute(
        &mut self,
        preferred: Option<&str>,
        size: GridSize,
        notify: Arc<dyn Notify>,
    ) -> Result<OpenedSession, OpenError> {
        let profiles = self.detector.profiles();
        let pick = pick_profile(&profiles, preferred).ok_or(OpenError::NoShell)?;
        let missing_preferred = pick.missing_preferred;
        let mut profile = pick.profile.clone();
        profile.cwd = self.start_dir.clone().or(profile.cwd);
        let mut opened = self.launch(profile, size, notify)?;
        opened.missing_preferred = missing_preferred;
        Ok(opened)
    }

    /// Ouvre `profile` tel quel (`-e programme args…`), sans détecter les
    /// shells ni regarder le shell préféré.
    pub fn launch(
        &mut self,
        profile: Profile,
        size: GridSize,
        notify: Arc<dyn Notify>,
    ) -> Result<OpenedSession, OpenError> {
        let session =
            self.factory
                .open(&profile, size, notify)
                .map_err(|error| OpenError::Spawn {
                    profile: profile.name.clone(),
                    error,
                })?;
        Ok(OpenedSession {
            profile,
            session,
            missing_preferred: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{CountingNotify, FakeSessionFactory, FakeShellDetector};
    use std::path::PathBuf;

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
        OpenSession {
            factory,
            detector,
            start_dir: None,
        }
        .execute(preferred, SIZE, Arc::new(CountingNotify::default()))
    }

    #[test]
    fn le_premier_shell_par_defaut() {
        let mut factory = FakeSessionFactory::default();
        let opened = open(&mut factory, &detector(), None).expect("une session ouverte");
        assert_eq!(opened.profile.name, "pwsh");
        assert_eq!(opened.missing_preferred, None);
        assert_eq!(factory.opened(), &[("pwsh".to_string(), SIZE)]);
    }

    #[test]
    fn le_shell_prefere_s_il_existe() {
        let mut factory = FakeSessionFactory::default();
        let opened = open(&mut factory, &detector(), Some("cmd")).expect("une session ouverte");
        assert_eq!(opened.profile.name, "cmd");
        assert_eq!(opened.missing_preferred, None);
        assert_eq!(factory.opened(), &[("cmd".to_string(), SIZE)]);
    }

    #[test]
    fn un_shell_prefere_absent_ouvre_le_premier_et_le_dit() {
        let mut factory = FakeSessionFactory::default();
        let opened = open(&mut factory, &detector(), Some("zsh")).expect("une session ouverte");
        assert_eq!(opened.profile.name, "pwsh");
        assert_eq!(opened.missing_preferred.as_deref(), Some("zsh"));
        assert_eq!(factory.opened(), &[("pwsh".to_string(), SIZE)]);
    }

    #[test]
    fn une_session_ouverte_se_decrit_sans_la_session() {
        let mut factory = FakeSessionFactory::default();
        let opened = open(&mut factory, &detector(), Some("zsh")).expect("une session ouverte");
        let text = format!("{opened:?}");
        assert!(
            text.starts_with("OpenedSession { profile: Profile {"),
            "{text}"
        );
        assert!(text.contains(r#"missing_preferred: Some("zsh")"#), "{text}");
        assert!(!text.contains("session:"), "{text}");
    }

    #[test]
    fn une_commande_s_ouvre_sans_detection_ni_shell_prefere() {
        let mut factory = FakeSessionFactory::default();
        // Aucun shell détecté : la commande s'ouvre quand même.
        let detector = FakeShellDetector::default();
        let mut command = Profile::new("htop", "/usr/bin/htop");
        command.args = vec!["-d".into(), "10".into()];
        let opened = OpenSession {
            factory: &mut factory,
            detector: &detector,
            start_dir: None,
        }
        .launch(command.clone(), SIZE, Arc::new(CountingNotify::default()))
        .expect("une session ouverte");
        assert_eq!(opened.profile, command);
        assert_eq!(opened.missing_preferred, None);
        assert_eq!(factory.opened(), &[("htop".to_string(), SIZE)]);
    }

    #[test]
    fn le_dossier_de_depart_remplace_celui_du_profil() {
        let mut factory = FakeSessionFactory::default();
        let mut detector = detector();
        detector.0[0].cwd = Some(PathBuf::from("/profil"));
        OpenSession {
            factory: &mut factory,
            detector: &detector,
            start_dir: Some(PathBuf::from("/explorateur")),
        }
        .execute(None, SIZE, Arc::new(CountingNotify::default()))
        .expect("une session ouverte");
        assert_eq!(
            factory.opened_profiles()[0].cwd,
            Some(PathBuf::from("/explorateur"))
        );
    }

    #[test]
    fn sans_dossier_de_depart_le_profil_garde_le_sien() {
        let mut factory = FakeSessionFactory::default();
        let mut detector = detector();
        detector.0[0].cwd = Some(PathBuf::from("/profil"));
        open(&mut factory, &detector, None).expect("une session ouverte");
        assert_eq!(
            factory.opened_profiles()[0].cwd,
            Some(PathBuf::from("/profil"))
        );
    }

    #[test]
    fn le_dossier_de_depart_ne_touche_pas_une_commande() {
        // `-e` porte déjà son dossier (celui de `-d`, ou le dossier courant).
        let mut factory = FakeSessionFactory::default();
        let detector = FakeShellDetector::default();
        let mut command = Profile::new("htop", "/usr/bin/htop");
        command.cwd = Some(PathBuf::from("/commande"));
        OpenSession {
            factory: &mut factory,
            detector: &detector,
            start_dir: Some(PathBuf::from("/explorateur")),
        }
        .launch(command, SIZE, Arc::new(CountingNotify::default()))
        .expect("une session ouverte");
        assert_eq!(
            factory.opened_profiles()[0].cwd,
            Some(PathBuf::from("/commande"))
        );
    }

    #[test]
    fn sans_shell_on_le_dit() {
        let mut factory = FakeSessionFactory::default();
        let error = open(&mut factory, &FakeShellDetector::default(), None)
            .expect_err("aucun shell à ouvrir");
        assert_eq!(error, OpenError::NoShell);
        assert!(factory.opened().is_empty());
    }

    #[test]
    fn un_shell_qui_ne_demarre_pas_est_nomme_dans_l_erreur() {
        // Les champs `opened` et `handles` sont privés à `fakes` : pas de
        // `..Default::default()` ici, on modifie le champ public après coup.
        let mut factory = FakeSessionFactory::default();
        let refused = SessionError::Spawn {
            program: "pwsh.exe".into(),
            reason: "introuvable".into(),
        };
        factory.refuse = Some(refused.clone());
        let error =
            open(&mut factory, &detector(), None).expect_err("la session n'aurait pas dû s'ouvrir");
        assert_eq!(
            error,
            OpenError::Spawn {
                profile: "pwsh".into(),
                error: refused
            }
        );
        assert_eq!(
            error.to_string(),
            "profil « pwsh » : impossible de lancer « pwsh.exe » : introuvable"
        );
        // La cause est dans le message : pas de `source()` qui la répéterait.
        assert!(std::error::Error::source(&error).is_none());
        assert_eq!(
            OpenError::NoShell.to_string(),
            "aucun shell trouvé sur ce système"
        );
    }
}
