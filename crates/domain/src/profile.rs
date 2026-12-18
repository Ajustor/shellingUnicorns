//! Profils de shell : quel programme lancer, avec quels arguments.

use std::path::PathBuf;

/// Un shell que l'on sait lancer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// Nom montré à l'utilisateur et utilisé dans la configuration (`shell = "pwsh"`).
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
    /// Dossier de départ ; `None` : le dossier personnel.
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
}

impl Profile {
    pub fn new(name: impl Into<String>, program: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
        }
    }
}

/// Le profil choisi, et le shell préféré s'il n'a pas été trouvé (pour le
/// dire à l'utilisateur).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick<'a> {
    pub profile: &'a Profile,
    /// Le nom préféré (sans blancs autour), quand aucun profil ne le porte.
    pub missing_preferred: Option<String>,
}

/// Le profil nommé `preferred` (casse et espaces ignorés), sinon le premier
/// disponible, sinon aucun. Un nom préféré blanc compte comme aucun.
pub fn pick_profile<'a>(available: &'a [Profile], preferred: Option<&str>) -> Option<Pick<'a>> {
    let preferred = preferred.map(str::trim).filter(|name| !name.is_empty());
    let found =
        preferred.and_then(|name| available.iter().find(|p| p.name.eq_ignore_ascii_case(name)));
    match found {
        Some(profile) => Some(Pick {
            profile,
            missing_preferred: None,
        }),
        None => available.first().map(|profile| Pick {
            profile,
            missing_preferred: preferred.map(str::to_string),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use std::path::PathBuf;

    fn shells() -> Vec<Profile> {
        vec![
            Profile::new("pwsh", "pwsh.exe"),
            Profile::new("cmd", "cmd.exe"),
            Profile::new("WSL", "wsl.exe"),
        ]
    }

    #[rstest]
    #[case(None, "pwsh", None)]
    #[case(Some("cmd"), "cmd", None)]
    #[case(Some(" wsl "), "WSL", None)]
    #[case(Some("   "), "pwsh", None)]
    #[case(Some(" fish "), "pwsh", Some("fish"))]
    fn le_profil_prefere_sinon_le_premier_en_signalant_l_absent(
        #[case] preferred: Option<&str>,
        #[case] expected: &str,
        #[case] missing: Option<&str>,
    ) {
        let profiles = shells();
        let pick = pick_profile(&profiles, preferred).expect("un profil choisi");
        assert_eq!(pick.profile.name, expected);
        assert_eq!(pick.missing_preferred.as_deref(), missing);
    }

    #[rstest]
    #[case(None)]
    #[case(Some("pwsh"))]
    fn aucun_profil_aucun_choix(#[case] preferred: Option<&str>) {
        assert_eq!(pick_profile(&[], preferred), None);
    }

    #[test]
    fn un_nouveau_profil_n_a_ni_arguments_ni_dossier_ni_environnement() {
        let profile = Profile::new("bash", "/bin/bash");
        assert_eq!(profile.program, "/bin/bash");
        assert!(profile.args.is_empty());
        assert_eq!(profile.cwd, None::<PathBuf>);
        assert!(profile.env.is_empty());
    }
}
