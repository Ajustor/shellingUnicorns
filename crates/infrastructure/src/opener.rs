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
/// application.
fn open_command(platform: Platform, path: &Path) -> (OsString, Vec<OsString>) {
    let program = match platform {
        Platform::Windows => "explorer.exe",
        Platform::MacOs => "open",
        Platform::Linux => "xdg-open",
    };
    (
        OsString::from(program),
        vec![path.as_os_str().to_os_string()],
    )
}

/// Ouvre avec la commande du système, sans attendre l'éditeur.
#[derive(Debug, Clone, Copy)]
pub struct SystemOpener {
    pub platform: Platform,
}

impl Opener for SystemOpener {
    fn open(&self, path: &Path) -> Result<(), OpenerError> {
        let (program, args) = open_command(self.platform, path);
        let mut child = Command::new(&program)
            .args(&args)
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::keys::Platform;
    use rstest::rstest;
    use std::ffi::OsString;
    use std::path::Path;

    #[rstest]
    #[case(Platform::Windows, "explorer.exe")]
    #[case(Platform::MacOs, "open")]
    #[case(Platform::Linux, "xdg-open")]
    fn la_commande_du_systeme_recoit_le_chemin_seul(
        #[case] platform: Platform,
        #[case] program: &str,
    ) {
        // `&` et `%` passent tels quels : pas de `cmd /c start`.
        let path = Path::new("C:/Users/a & b/100%/config.toml");
        let (got, args) = open_command(platform, path);
        assert_eq!(got, OsString::from(program));
        assert_eq!(args, vec![path.as_os_str().to_os_string()]);
    }
}
