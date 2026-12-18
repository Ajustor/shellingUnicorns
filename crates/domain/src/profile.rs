//! Profils de shell : quel programme lancer, avec quels arguments.

/// Un shell que l'on sait lancer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// Nom montré à l'utilisateur et utilisé dans la configuration (`shell = "pwsh"`).
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
    /// Dossier de départ ; `None` : le dossier personnel.
    pub cwd: Option<String>,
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

/// Le profil nommé `preferred` (casse et espaces ignorés), sinon le premier
/// disponible, sinon aucun.
pub fn pick_profile<'a>(available: &'a [Profile], preferred: Option<&str>) -> Option<&'a Profile> {
    preferred
        .and_then(|name| {
            available
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(name.trim()))
        })
        .or_else(|| available.first())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn shells() -> Vec<Profile> {
        vec![
            Profile::new("pwsh", "pwsh.exe"),
            Profile::new("cmd", "cmd.exe"),
            Profile::new("WSL", "wsl.exe"),
        ]
    }

    #[rstest]
    #[case(None, Some("pwsh"))]
    #[case(Some("cmd"), Some("cmd"))]
    #[case(Some(" wsl "), Some("WSL"))]
    #[case(Some("fish"), Some("pwsh"))]
    fn le_profil_prefere_sinon_le_premier(
        #[case] preferred: Option<&str>,
        #[case] expected: Option<&str>,
    ) {
        let profiles = shells();
        let picked = pick_profile(&profiles, preferred).map(|p| p.name.as_str());
        assert_eq!(picked, expected);
    }

    #[test]
    fn aucun_profil_aucun_choix() {
        assert_eq!(pick_profile(&[], Some("pwsh")), None);
    }

    #[test]
    fn un_nouveau_profil_n_a_ni_arguments_ni_dossier_ni_environnement() {
        let profile = Profile::new("bash", "/bin/bash");
        assert_eq!(profile.program, "/bin/bash");
        assert!(profile.args.is_empty());
        assert_eq!(profile.cwd, None);
        assert!(profile.env.is_empty());
    }
}
