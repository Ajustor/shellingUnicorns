//! La ligne de commande : rien, un dossier de départ (`-d`), ou un programme
//! à lancer à la place du shell (`-e`).

use std::path::PathBuf;

use crate::profile::Profile;

/// Ce que demande la ligne de commande.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// Le shell de la configuration (ou du système), dans le dossier de
    /// `-d` s'il est donné.
    Shell {
        cwd: Option<PathBuf>,
    },
    /// `[-d dossier] -e programme args…` : le dossier de `-d`, s'il est
    /// donné, est déjà dans `cwd` du profil.
    Command(Profile),
    Help,
    Version,
}

/// Une ligne de commande illisible.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LaunchError {
    #[error("-e attend un programme")]
    MissingProgram,
    #[error("-d attend un dossier")]
    MissingDirectory,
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
        shelling-unicorns [-d <dossier>] -e <programme> [arguments…]

Options :
  -d, --working-directory <dossier>
                   dossier de départ (du shell ou du programme de -e)
  -e, --command <programme> [arguments…]
                   lance ce programme à la place du shell (tout ce qui
                   suit lui est passé tel quel)
  -h, --help       cette aide
  -V, --version    la version";

/// Lit les arguments, sans le nom du binaire. Les options sont lues
/// jusqu'à `-e` : tout ce qui suit le programme lui appartient.
pub fn parse_args<I, S>(args: I) -> Result<Launch, LaunchError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut args = args.into_iter().map(Into::into);
    let mut cwd = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Launch::Help),
            "-V" | "--version" => return Ok(Launch::Version),
            "-d" | "--working-directory" => {
                let dir = args.next().ok_or(LaunchError::MissingDirectory)?;
                // Le dernier `-d` l'emporte. Blanc (`%V` de l'explorateur
                // est vide pour un dossier virtuel) : le dossier par défaut.
                cwd = (!dir.trim().is_empty()).then(|| PathBuf::from(repair_quoted_dir(&dir)));
            }
            "-e" | "--command" => {
                let program = args
                    .next()
                    .filter(|program| !program.trim().is_empty())
                    .ok_or(LaunchError::MissingProgram)?;
                let mut profile = Profile::new(file_name(&program), program);
                profile.args = args.collect();
                profile.cwd = cwd;
                return Ok(Launch::Command(profile));
            }
            _ => return Err(LaunchError::Unknown(arg)),
        }
    }
    Ok(Launch::Shell { cwd })
}

/// `"C:\"` passé par l'explorateur arrive en `C:"` (le `\` a échappé le
/// guillemet) : cette forme exacte, une lettre de lecteur puis `:"`,
/// redevient `X:\`. Tout autre chemin reste tel quel (sous Unix, un
/// dossier peut finir par `"`).
fn repair_quoted_dir(dir: &str) -> String {
    match dir.as_bytes() {
        [letter, b':', b'"'] if letter.is_ascii_alphabetic() => {
            format!("{}:\\", char::from(*letter))
        }
        _ => dir.to_string(),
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
    use std::path::PathBuf;

    fn parse(args: &[&str]) -> Result<Launch, LaunchError> {
        parse_args(args.iter().copied())
    }

    #[test]
    fn sans_argument_le_shell() {
        assert_eq!(parse(&[]), Ok(Launch::Shell { cwd: None }));
    }

    #[rstest]
    #[case::court(&["-d", r"C:\src"], r"C:\src")]
    #[case::long(&["--working-directory", "/home/a/src"], "/home/a/src")]
    #[case::espaces(&["-d", r"C:\Mes documents"], r"C:\Mes documents")]
    fn d_donne_le_dossier_du_shell(#[case] args: &[&str], #[case] dir: &str) {
        assert_eq!(
            parse(args),
            Ok(Launch::Shell {
                cwd: Some(PathBuf::from(dir))
            })
        );
    }

    #[test]
    fn d_puis_e_lance_le_programme_dans_le_dossier() {
        let Ok(Launch::Command(p)) = parse(&["-d", "/tmp", "-e", "htop", "-d"]) else {
            panic!("commande attendue")
        };
        assert_eq!(p.program, "htop");
        assert_eq!(p.args, vec!["-d"]);
        assert_eq!(p.cwd, Some(PathBuf::from("/tmp")));
    }

    #[test]
    fn e_sans_d_laisse_le_dossier_a_l_app() {
        let Ok(Launch::Command(p)) = parse(&["-e", "htop"]) else {
            panic!("commande attendue")
        };
        assert_eq!(p.cwd, None);
    }

    #[test]
    fn le_dernier_d_l_emporte() {
        assert_eq!(
            parse(&["-d", "/a", "-d", "/b"]),
            Ok(Launch::Shell {
                cwd: Some(PathBuf::from("/b"))
            })
        );
    }

    #[rstest]
    #[case::seul(&["-d"])]
    #[case::long_seul(&["--working-directory"])]
    fn d_sans_dossier_est_une_erreur(#[case] args: &[&str]) {
        assert_eq!(parse(args), Err(LaunchError::MissingDirectory));
    }

    /// `%V` de l'explorateur est vide pour un dossier virtuel : le shell
    /// part alors du dossier par défaut, au lieu de ne rien ouvrir.
    #[rstest]
    #[case::vide(&["-d", ""], Launch::Shell { cwd: None })]
    #[case::blanc(&["-d", "  "], Launch::Shell { cwd: None })]
    #[case::blanc_apres_un_dossier(&["-d", "/a", "-d", " "], Launch::Shell { cwd: None })]
    fn d_blanc_laisse_le_dossier_par_defaut(#[case] args: &[&str], #[case] expected: Launch) {
        assert_eq!(parse(args), Ok(expected));
    }

    #[test]
    fn d_blanc_puis_e_laisse_le_dossier_a_l_app() {
        let Ok(Launch::Command(p)) = parse(&["-d", "", "-e", "htop"]) else {
            panic!("commande attendue")
        };
        assert_eq!(p.cwd, None);
    }

    #[rstest]
    #[case::racine("C:\"", r"C:\")]
    #[case::racine_minuscule("d:\"", r"d:\")]
    #[case::sous_dossier_normal(r"C:\src", r"C:\src")]
    #[case::guillemet_unix("/tmp/a\"", "/tmp/a\"")]
    #[case::guillemet_sous_dossier("C:\\src\"", "C:\\src\"")]
    #[case::lettre_non_ascii("é:\"", "é:\"")]
    fn la_racine_venue_de_l_explorateur_est_reparee(#[case] raw: &str, #[case] dir: &str) {
        assert_eq!(
            parse(&["-d", raw]),
            Ok(Launch::Shell {
                cwd: Some(PathBuf::from(dir))
            })
        );
    }

    #[rstest]
    #[case::aide_apres_d(&["-d", "/a", "--help"], Launch::Help)]
    #[case::version_apres_d(&["-d", "/a", "-V"], Launch::Version)]
    fn aide_et_version_partout_avant_e(#[case] args: &[&str], #[case] expected: Launch) {
        assert_eq!(parse(args), Ok(expected));
    }

    #[test]
    fn d_sans_dossier_se_dit() {
        assert_eq!(
            LaunchError::MissingDirectory.to_string(),
            "-d attend un dossier"
        );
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
