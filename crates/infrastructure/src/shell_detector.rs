//! Les shells présents sur ce système.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use application::ports::ShellDetector;
use domain::profile::Profile;

/// Détecte les shells une fois, puis rend toujours la même liste
/// (l'énumération peut être lente).
#[derive(Debug, Default)]
pub struct SystemShellDetector {
    found: OnceLock<Vec<Profile>>,
}

impl ShellDetector for SystemShellDetector {
    fn profiles(&self) -> Vec<Profile> {
        self.found.get_or_init(detect).clone()
    }
}

#[cfg(not(windows))]
fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default()
}

/// Sous Windows, le `PATH` se découpe comme Windows le lit : sur `;`, les
/// guillemets de chaque dossier retirés. `std::env::split_paths` traite un
/// passage entre guillemets comme un seul dossier : un PATH abîmé par un
/// installateur (`"%SystemRoot%;…\WindowsPowerShell\v1.0\"`) cachait
/// alors PowerShell.
#[cfg(windows)]
fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|paths| windows_path_entries(&paths.to_string_lossy()))
        .unwrap_or_default()
}

#[cfg_attr(not(windows), allow(dead_code))]
fn windows_path_entries(path: &str) -> Vec<PathBuf> {
    path.split(';')
        .map(|entry| entry.trim().replace('"', ""))
        .filter(|entry| !entry.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// Le premier `dirs/<file>` qui existe. Les dossiers vides ou relatifs
/// sont ignorés : ils se liraient depuis le dossier courant.
fn find_in(dirs: &[PathBuf], file: &str) -> Option<PathBuf> {
    dirs.iter()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(file))
        .find(|path| path.is_file())
}

fn profile(name: &str, path: &Path) -> Profile {
    Profile::new(name, path.to_string_lossy())
}

/// Le cmd que nomme `%ComSpec%`, quand il n'est pas dans le `PATH`.
#[cfg(windows)]
fn comspec() -> Option<PathBuf> {
    std::env::var_os("ComSpec")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && path.is_file())
}

/// Où le shell s'installe, quand il n'est pas dans le `PATH` (une app
/// lancée par l'Explorateur peut en avoir un autre que la console) : cmd
/// par `%ComSpec%`, Windows PowerShell dans le dossier du système, pwsh
/// dans Program Files ou par son alias du Microsoft Store.
#[cfg(windows)]
fn known_location(name: &str) -> Option<PathBuf> {
    let var = |key: &str| std::env::var_os(key).map(PathBuf::from);
    let candidates: Vec<PathBuf> = match name {
        "cmd" => return comspec(),
        "powershell" => var("SystemRoot")
            .map(|root| root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
            .into_iter()
            .collect(),
        "pwsh" => [
            var("ProgramFiles").map(|dir| dir.join(r"PowerShell\7\pwsh.exe")),
            var("LOCALAPPDATA").map(|dir| dir.join(r"Microsoft\WindowsApps\pwsh.exe")),
        ]
        .into_iter()
        .flatten()
        .collect(),
        _ => Vec::new(),
    };
    candidates
        .into_iter()
        .find(|path| path.is_absolute() && path.is_file())
}

#[cfg(windows)]
fn detect() -> Vec<Profile> {
    let dirs = path_dirs();
    let mut found = Vec::new();
    for (name, file) in [
        ("pwsh", "pwsh.exe"),
        ("powershell", "powershell.exe"),
        ("cmd", "cmd.exe"),
    ] {
        let found_path = find_in(&dirs, file).or_else(|| known_location(name));
        if let Some(path) = found_path {
            let mut p = profile(name, &path);
            if name != "cmd" {
                p.args.push("-NoLogo".into());
            }
            found.push(p);
        }
    }
    found
}

#[cfg(not(windows))]
fn detect() -> Vec<Profile> {
    let dirs = path_dirs();
    let mut found: Vec<Profile> = Vec::new();
    let mut push = |path: PathBuf| {
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            return;
        };
        if path.is_file() && !found.iter().any(|p| p.name == name) {
            found.push(profile(&name, &path));
        }
    };
    if let Some(shell) = std::env::var_os("SHELL") {
        push(PathBuf::from(shell));
    }
    for file in ["bash", "zsh", "fish", "sh"] {
        if let Some(path) = find_in(&dirs, file) {
            push(path);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn un_programme_se_trouve_dans_le_premier_dossier_qui_l_a() {
        let base = std::env::temp_dir().join(format!("su-detect-{}", std::process::id()));
        let (a, b) = (base.join("a"), base.join("b"));
        fs::create_dir_all(&a).expect("dossier");
        fs::create_dir_all(&b).expect("dossier");
        fs::write(b.join("outil.exe"), b"").expect("fichier");
        assert_eq!(
            find_in(&[a.clone(), b.clone()], "outil.exe"),
            Some(b.join("outil.exe"))
        );
        assert_eq!(find_in(&[a], "absent.exe"), None);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn les_dossiers_relatifs_ou_vides_du_path_sont_ignores() {
        // Un dossier relatif se lirait depuis le dossier courant : un
        // programme posé là ne doit pas être pris pour un shell.
        let name = format!("su-relatif-{}", std::process::id());
        let relative = std::path::PathBuf::from(&name);
        let absolute = std::env::current_dir()
            .expect("dossier courant")
            .join(&name);
        fs::create_dir_all(&absolute).expect("dossier");
        fs::write(absolute.join("outil.exe"), b"").expect("fichier");
        // Tout calculer, ranger, puis vérifier : un échec ne laisse rien
        // dans l'arbre du dépôt.
        let reachable = relative.join("outil.exe").is_file();
        let from_relative = find_in(&[relative, PathBuf::new()], "outil.exe");
        let from_absolute = find_in(std::slice::from_ref(&absolute), "outil.exe");
        let _ = fs::remove_dir_all(&absolute);
        assert!(reachable);
        assert_eq!(from_relative, None);
        assert_eq!(from_absolute, Some(absolute.join("outil.exe")));
    }

    #[test]
    fn un_path_windows_se_decoupe_sur_les_points_virgules_sans_guillemets() {
        let path = r#"C:\a;"C:\WINDOWS;C:\WINDOWS\System32\WindowsPowerShell\v1.0\";;"C:\Program Files\b";"#;
        assert_eq!(
            windows_path_entries(path),
            [
                r"C:\a",
                r"C:\WINDOWS",
                r"C:\WINDOWS\System32\WindowsPowerShell\v1.0\",
                r"C:\Program Files\b",
            ]
            .map(PathBuf::from)
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_powershell_se_trouve_meme_hors_du_path() {
        let found = known_location("powershell").expect("powershell.exe du système");
        assert!(found.ends_with(r"WindowsPowerShell\v1.0\powershell.exe"));
        assert!(known_location("inconnu").is_none());
    }

    #[test]
    fn ce_systeme_a_au_moins_un_shell_et_le_resultat_est_garde() {
        let detector = SystemShellDetector::default();
        let first = detector.profiles();
        assert!(!first.is_empty());
        assert!(first
            .iter()
            .all(|p| std::path::Path::new(&p.program).is_file()));
        assert_eq!(detector.profiles(), first);
    }

    #[test]
    fn les_noms_sont_uniques() {
        let profiles = SystemShellDetector::default().profiles();
        let mut names: Vec<&str> = profiles.iter().map(|p| p.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), profiles.len());
    }
}
