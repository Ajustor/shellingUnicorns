//! Ouvrir un fichier avec l'application que le système lui associe.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};

use application::errors::OpenerError;
use application::ports::Opener;
use domain::keys::Platform;

/// Le programme et ses arguments pour ouvrir `path` sur `platform`. Sous
/// Windows, `explorer.exe` (pas `cmd /c start`, qui réinterprète `&` et
/// `%`) : l'application associée aux `.toml`, sinon le choix d'une
/// application ; le chemin y est écrit avec des `\`.
fn open_command(platform: Platform, path: &Path) -> (OsString, Vec<OsString>) {
    let program = match platform {
        Platform::Windows => "explorer.exe",
        Platform::MacOs => "open",
        Platform::Linux => "xdg-open",
    };
    let arg = match (platform, path.to_str()) {
        // explorer.exe ne lit que `\` : un `/` (venu d'une variable
        // d'environnement, par exemple) lui fait ouvrir un autre dossier.
        (Platform::Windows, Some(text)) => OsString::from(text.replace('/', "\\")),
        _ => path.as_os_str().to_os_string(),
    };
    (OsString::from(program), vec![arg])
}

/// Le programme et ses arguments pour ouvrir la page `url` : l'URL telle
/// quelle (aucun `/` changé), jamais par un shell.
fn open_url_command(platform: Platform, url: &str) -> (OsString, Vec<OsString>) {
    let program = match platform {
        Platform::Windows => "explorer.exe",
        Platform::MacOs => "open",
        Platform::Linux => "xdg-open",
    };
    (OsString::from(program), vec![OsString::from(url)])
}

/// Lance `program` détaché, sans attendre ce qu'il ouvre.
fn spawn_detached(program: &OsString, args: &[OsString]) -> Result<(), OpenerError> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| OpenerError(format!("{} : {error}", program.to_string_lossy())))?;
    // Attendu sur un fil à part (pas de processus zombie sous Unix) ; son
    // code ne dit rien (explorer.exe rend 1 même quand il ouvre).
    let spawned = std::thread::Builder::new()
        .name("ouverture".into())
        .spawn(move || {
            let _ = child.wait();
        });
    if let Err(error) = spawned {
        log::warn!("fil d'attente de l'ouverture non lancé : {error}");
    }
    Ok(())
}

/// Ouvre avec la commande du système, sans attendre l'éditeur.
#[derive(Debug, Clone, Copy)]
pub struct SystemOpener {
    pub platform: Platform,
}

impl Opener for SystemOpener {
    fn open(&self, path: &Path) -> Result<(), OpenerError> {
        let (program, args) = open_command(self.platform, path);
        spawn_detached(&program, &args)
    }

    fn open_url(&self, url: &str) -> Result<(), OpenerError> {
        let (program, args) = open_url_command(self.platform, url);
        spawn_detached(&program, &args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::keys::Platform;
    use rstest::rstest;
    use std::ffi::OsString;
    use std::path::Path;

    // `&` et `%` passent tels quels : pas de `cmd /c start`. Sous
    // Windows, explorer.exe ne comprend que `\` (avec `/`, il ouvre
    // « Documents » au lieu du fichier).
    #[rstest]
    #[case(
        Platform::Windows,
        "explorer.exe",
        "C:\\Users\\a & b\\100%\\config.toml"
    )]
    #[case(Platform::MacOs, "open", "C:/Users/a & b/100%/config.toml")]
    #[case(Platform::Linux, "xdg-open", "C:/Users/a & b/100%/config.toml")]
    fn la_commande_du_systeme_recoit_le_chemin_seul(
        #[case] platform: Platform,
        #[case] program: &str,
        #[case] arg: &str,
    ) {
        let path = Path::new("C:/Users/a & b/100%/config.toml");
        let (got, args) = open_command(platform, path);
        assert_eq!(got, OsString::from(program));
        assert_eq!(args, vec![OsString::from(arg)]);
    }

    #[test]
    fn sous_windows_un_chemin_deja_en_barres_inverses_ne_change_pas() {
        let path = Path::new("C:\\Users\\a\\config.toml");
        let (_, args) = open_command(Platform::Windows, path);
        assert_eq!(args, vec![OsString::from("C:\\Users\\a\\config.toml")]);
    }

    #[rstest]
    #[case(Platform::Windows, "explorer.exe")]
    #[case(Platform::MacOs, "open")]
    #[case(Platform::Linux, "xdg-open")]
    fn une_page_s_ouvre_avec_son_url_telle_quelle(
        #[case] platform: Platform,
        #[case] program: &str,
    ) {
        let (got, args) = open_url_command(platform, "https://a/b");
        assert_eq!(got, OsString::from(program));
        assert_eq!(args, vec![OsString::from("https://a/b")]);
    }
}
