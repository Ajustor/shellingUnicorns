//! L'état de l'essai d'une nouvelle version : le fichier
//! `<exe>.update-state`, à côté de l'exécutable (propre à chaque copie
//! installée, jamais dans le dossier de configuration). Une installation
//! MSI n'en écrit jamais : `pending` n'est écrit qu'après un remplacement.

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use domain::update::Trial;

use super::install::{state_path, trial_path, try_lock_file, FileLock};

/// Tient le verrou de l'essai de la copie `exe` pour la vie du processus
/// (le garder jusqu'à la sortie) : un autre lancement voit ainsi que
/// l'essai vit. `None` s'il est déjà tenu (une autre fenêtre en essai).
pub fn hold_trial(exe: &Path) -> std::io::Result<Option<FileLock>> {
    try_lock_file(&trial_path(exe))
}

/// Un processus tient-il le verrou de l'essai de `exe` ? Dans le doute
/// (erreur), oui : on ne revient pas en arrière sans savoir.
pub fn trial_alive(exe: &Path) -> bool {
    let path = trial_path(exe);
    if !path.exists() {
        return false;
    }
    match try_lock_file(&path) {
        Ok(Some(_free)) => false,
        Ok(None) => true,
        Err(e) => {
            log::warn!("mises à jour : verrou de l'essai illisible : {e}");
            true
        }
    }
}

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
    fn un_essai_vit_tant_que_son_processus_tient_le_verrou() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = dir.path().join("shelling-unicorns.exe");
        assert!(!trial_alive(&exe), "jamais lancé");
        let held = hold_trial(&exe).expect("verrou").expect("libre");
        assert!(trial_alive(&exe));
        assert!(hold_trial(&exe).expect("verrou").is_none(), "déjà tenu");
        // Le système le rend à la fermeture du fichier (sortie ou plantage).
        drop(held);
        assert!(!trial_alive(&exe));
    }

    #[test]
    fn un_etat_illisible_compte_comme_aucun() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = dir.path().join("shelling-unicorns");
        std::fs::write(state_path(&exe), "n'importe quoi").expect("écrit");
        assert_eq!(UpdateState::for_exe(&exe).read(), None);
    }
}
