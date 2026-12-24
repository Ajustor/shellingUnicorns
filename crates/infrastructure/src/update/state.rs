//! L'état de l'essai d'une nouvelle version : le fichier
//! `<exe>.update-state`, à côté de l'exécutable (propre à chaque copie
//! installée, jamais dans le dossier de configuration). Une installation
//! MSI n'en écrit jamais : `pending` n'est écrit qu'après un remplacement.

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use domain::update::Trial;

use super::install::state_path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateState {
    path: PathBuf,
}

impl UpdateState {
    /// L'état de la copie `exe`.
    pub fn for_exe(exe: &Path) -> Self {
        Self {
            path: state_path(exe),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// L'état noté ; absent ou illisible : aucun (illisible : journalisé).
    pub fn read(&self) -> Option<Trial> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return None,
            Err(e) => {
                log::warn!("mises à jour : {} illisible : {e}", self.path.display());
                return None;
            }
        };
        match text.parse() {
            Ok(trial) => Some(trial),
            Err(e) => {
                log::warn!("mises à jour : {e}");
                None
            }
        }
    }

    /// Écrit `trial` : dans un fichier temporaire du même dossier, puis
    /// renommé (jamais à moitié écrit).
    pub fn write(&self, trial: Trial) -> std::io::Result<()> {
        let dir = self
            .path
            .parent()
            .ok_or_else(|| std::io::Error::other("dossier de l'état introuvable"))?;
        let mut file = tempfile::Builder::new()
            .prefix(".update-state")
            .tempfile_in(dir)?;
        writeln!(file, "{trial}")?;
        file.flush()?;
        file.persist(&self.path).map_err(|e| e.error)?;
        Ok(())
    }

    /// Efface l'état (absent : rien à faire ; autre erreur : journalisée).
    pub fn clear(&self) {
        match std::fs::remove_file(&self.path) {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                log::warn!("mises à jour : {} non effacé : {e}", self.path.display());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::update::Version;

    #[test]
    fn l_etat_s_ecrit_se_relit_et_s_efface() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = dir.path().join("shelling-unicorns.exe");
        let state = UpdateState::for_exe(&exe);
        assert_eq!(state.read(), None);
        let v011 = Version {
            major: 0,
            minor: 1,
            patch: 1,
        };
        state.write(Trial::Pending(v011)).expect("écrit");
        assert_eq!(state.read(), Some(Trial::Pending(v011)));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("shelling-unicorns.exe.update-state"))
                .expect("lu"),
            "pending 0.1.1\n"
        );
        state.write(Trial::Started(v011, 5)).expect("réécrit");
        assert_eq!(state.read(), Some(Trial::Started(v011, 5)));
        state.clear();
        assert_eq!(state.read(), None);
        state.clear();
    }

    #[test]
    fn un_etat_illisible_compte_comme_aucun() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = dir.path().join("shelling-unicorns");
        std::fs::write(state_path(&exe), "n'importe quoi").expect("écrit");
        assert_eq!(UpdateState::for_exe(&exe).read(), None);
    }
}
