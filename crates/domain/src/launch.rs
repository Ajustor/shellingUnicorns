//! La ligne de commande : rien, ou un programme à lancer à la place du shell.

use crate::profile::Profile;

/// Ce que demande la ligne de commande.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// Le shell de la configuration (ou du système).
    Shell,
    /// `-e programme args…`
    Command(Profile),
    Help,
    Version,
}

/// Une ligne de commande illisible.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LaunchError {
    #[error("-e attend un programme")]
    MissingProgram,
    #[error("argument inconnu : {0}")]
    Unknown(String),
    /// Un argument qui n'est pas de l'Unicode valide (montré avec des
    /// caractères de remplacement) : refusé plutôt que déformé.
    #[error("argument illisible (pas en Unicode) : {0}")]
    NotUnicode(String),
}

/// L'usage, pour `--help` et les erreurs.
pub const USAGE: &str = "\
Usage : shelling-unicorns [options]
        shelling-unicorns -e <programme> [arguments…]

Options :
  -e, --command <programme> [arguments…]
                   lance ce programme à la place du shell (tout ce qui
                   suit lui est passé tel quel)
  -h, --help       cette aide
  -V, --version    la version";

/// Lit les arguments, sans le nom du binaire.
pub fn parse_args<I, S>(args: I) -> Result<Launch, LaunchError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut args = args.into_iter().map(Into::into);
    let Some(first) = args.next() else {
        return Ok(Launch::Shell);
    };
    match first.as_str() {
        "-h" | "--help" => Ok(Launch::Help),
        "-V" | "--version" => Ok(Launch::Version),
        "-e" | "--command" => {
            let program = args
                .next()
                .filter(|program| !program.trim().is_empty())
                .ok_or(LaunchError::MissingProgram)?;
            let mut profile = Profile::new(file_name(&program), program);
            profile.args = args.collect();
            Ok(Launch::Command(profile))
        }
        _ => Err(LaunchError::Unknown(first)),
    }
}

/// Le nom de fichier d'un chemin, coupé au dernier `/` ou `\` (le domaine
/// n'a pas de `Path` qui comprenne les deux systèmes).
fn file_name(program: &str) -> String {
    program
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(program)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn parse(args: &[&str]) -> Result<Launch, LaunchError> {
        parse_args(args.iter().copied())
    }

    #[test]
    fn sans_argument_le_shell() {
        assert_eq!(parse(&[]), Ok(Launch::Shell));
    }

    #[rstest]
    #[case::court(&["-e", "cmd", "/c", "type", "x.txt"])]
    #[case::long(&["--command", "cmd", "/c", "type", "x.txt"])]
    fn e_prend_tout_le_reste(#[case] args: &[&str]) {
        let Ok(Launch::Command(p)) = parse(args) else {
            panic!("commande attendue")
        };
        assert_eq!(p.program, "cmd");
        assert_eq!(p.args, vec!["/c", "type", "x.txt"]);
        assert_eq!(p.name, "cmd");
        assert_eq!(p.cwd, None);
    }

    #[test]
    fn les_tirets_apres_le_programme_sont_a_lui() {
        let Ok(Launch::Command(p)) = parse(&["-e", "pwsh", "-NoProfile", "--help"]) else {
            panic!("commande attendue")
        };
        assert_eq!(p.args, vec!["-NoProfile", "--help"]);
    }

    #[rstest]
    #[case::windows(r"C:\Program Files\PowerShell\7\pwsh.exe", "pwsh.exe")]
    #[case::unix("/usr/bin/htop", "htop")]
    #[case::melange("C:/outils\\nvim.exe", "nvim.exe")]
    #[case::nu("htop", "htop")]
    #[case::dossier_seul("/usr/bin/", "/usr/bin/")]
    fn le_nom_est_celui_du_fichier(#[case] program: &str, #[case] name: &str) {
        let Ok(Launch::Command(p)) = parse(&["-e", program]) else {
            panic!("commande attendue")
        };
        assert_eq!(p.name, name);
        assert_eq!(p.program, program);
    }

    #[test]
    fn e_seul_est_une_erreur() {
        assert_eq!(parse(&["-e"]), Err(LaunchError::MissingProgram));
        assert_eq!(parse(&["--command"]), Err(LaunchError::MissingProgram));
    }

    #[rstest]
    #[case::vide(&["-e", ""])]
    #[case::blanc(&["-e", "  ", "x"])]
    fn un_programme_vide_est_une_erreur(#[case] args: &[&str]) {
        assert_eq!(parse(args), Err(LaunchError::MissingProgram));
    }

    #[test]
    fn un_argument_illisible_est_nomme() {
        assert_eq!(
            LaunchError::NotUnicode("ab\u{fffd}".into()).to_string(),
            "argument illisible (pas en Unicode) : ab\u{fffd}"
        );
    }

    #[rstest]
    #[case::aide(&["--help"], Launch::Help)]
    #[case::aide_court(&["-h"], Launch::Help)]
    #[case::version(&["--version"], Launch::Version)]
    #[case::version_court(&["-V"], Launch::Version)]
    fn aide_et_version(#[case] args: &[&str], #[case] expected: Launch) {
        assert_eq!(parse(args), Ok(expected));
    }

    #[test]
    fn argument_inconnu() {
        assert_eq!(
            parse(&["--frobnicate"]),
            Err(LaunchError::Unknown("--frobnicate".into()))
        );
        assert_eq!(
            LaunchError::Unknown("x".into()).to_string(),
            "argument inconnu : x"
        );
    }
}
