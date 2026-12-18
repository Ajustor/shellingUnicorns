//! La fin d'une session : son code de sortie et ce qu'on fait du panneau.

use std::str::FromStr;

use thiserror::Error;

/// Comment un processus s'est terminé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitStatus {
    /// Le code de sortie, ou `None` si le processus a été tué (signal).
    pub code: Option<i32>,
}

impl ExitStatus {
    pub fn success(self) -> bool {
        self.code == Some(0)
    }
}

/// Ce qu'on fait du panneau quand son processus se termine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CloseOnExit {
    Always,
    /// Fermer après un code 0, garder le panneau ouvert sinon (pour lire l'erreur).
    #[default]
    OnSuccess,
    Never,
}

/// Une valeur de `close_on_exit` qui n'existe pas.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("« {0} » n'est pas permis (always, on_success, never)")]
pub struct BadCloseOnExit(pub String);

impl FromStr for CloseOnExit {
    type Err = BadCloseOnExit;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim().to_ascii_lowercase().as_str() {
            "always" => Ok(Self::Always),
            "on_success" => Ok(Self::OnSuccess),
            "never" => Ok(Self::Never),
            _ => Err(BadCloseOnExit(text.trim().to_string())),
        }
    }
}

/// Le panneau doit-il se fermer après `status` ?
pub fn should_close(policy: CloseOnExit, status: ExitStatus) -> bool {
    match policy {
        CloseOnExit::Always => true,
        CloseOnExit::OnSuccess => status.success(),
        CloseOnExit::Never => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    const OK: ExitStatus = ExitStatus { code: Some(0) };
    const FAILED: ExitStatus = ExitStatus { code: Some(1) };
    const KILLED: ExitStatus = ExitStatus { code: None };

    #[rstest]
    #[case(CloseOnExit::Always, OK, true)]
    #[case(CloseOnExit::Always, FAILED, true)]
    #[case(CloseOnExit::Always, KILLED, true)]
    #[case(CloseOnExit::OnSuccess, OK, true)]
    #[case(CloseOnExit::OnSuccess, FAILED, false)]
    #[case(CloseOnExit::OnSuccess, KILLED, false)]
    #[case(CloseOnExit::Never, OK, false)]
    #[case(CloseOnExit::Never, FAILED, false)]
    fn le_panneau_se_ferme_selon_la_regle(
        #[case] policy: CloseOnExit,
        #[case] status: ExitStatus,
        #[case] expected: bool,
    ) {
        assert_eq!(should_close(policy, status), expected);
    }

    #[test]
    fn par_defaut_on_ferme_seulement_apres_un_succes() {
        assert_eq!(CloseOnExit::default(), CloseOnExit::OnSuccess);
    }

    #[rstest]
    #[case("always", CloseOnExit::Always)]
    #[case(" On_Success ", CloseOnExit::OnSuccess)]
    #[case("NEVER", CloseOnExit::Never)]
    fn la_regle_se_lit(#[case] text: &str, #[case] expected: CloseOnExit) {
        assert_eq!(text.parse::<CloseOnExit>(), Ok(expected));
    }

    #[test]
    fn une_regle_inconnue_est_refusee_avec_les_valeurs_permises() {
        let error = "parfois".parse::<CloseOnExit>().unwrap_err();
        assert_eq!(
            error.to_string(),
            "« parfois » n'est pas permis (always, on_success, never)"
        );
    }

    #[test]
    fn seul_le_code_zero_est_un_succes() {
        assert!(OK.success());
        assert!(!FAILED.success());
        assert!(!KILLED.success());
    }
}
