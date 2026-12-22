//! Surveillance du dossier de configuration : notify (réexporté par
//! notify-debouncer-full), événements regroupés par lots de 200 ms.
//!
//! On surveille le dossier, pas le fichier : les éditeurs qui enregistrent
//! par renommage remplacent le fichier, et une surveillance du fichier
//! seul se perdrait. Récursive : un dossier `themes/` créé après coup est
//! vu sans rien ajouter.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use application::errors::ConfigError;
use application::ports::Watch;
use notify_debouncer_full::notify::event::ModifyKind;
use notify_debouncer_full::notify::{EventKind, RecursiveMode};
use notify_debouncer_full::{new_debouncer, DebounceEventResult, Debouncer, RecommendedCache};

use super::store::{CONFIG_FILE, THEMES_DIR};

/// Le délai de regroupement des événements.
const DEBOUNCE: Duration = Duration::from_millis(200);

/// L'événement compte : config.toml ou un `themes/*.toml` touché, ou le
/// dossier themes/ créé, supprimé ou renommé (pas seulement modifié :
/// Windows le dit modifié dès qu'un fichier y change, `notes.txt` compris).
/// Par noms, pas par chemin entier : le système peut écrire le dossier
/// autrement (`\\?\`, noms courts…).
fn relevant(kind: &EventKind, path: &Path) -> bool {
    if matches!(kind, EventKind::Access(_)) {
        return false;
    }
    let name = path.file_name().and_then(|name| name.to_str());
    let parent = path
        .parent()
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str());
    match (name, parent) {
        (Some(CONFIG_FILE), _) => true,
        (Some(THEMES_DIR), _) => !matches!(
            kind,
            EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Metadata(_) | ModifyKind::Any)
        ),
        (Some(_), Some(THEMES_DIR)) => path.extension().is_some_and(|ext| ext == "toml"),
        _ => false,
    }
}

/// Garde la surveillance : lâchée, elle arrête le debouncer et attend son
/// fil (plus aucun appel ensuite).
struct Guard {
    debouncer:
        Option<Debouncer<notify_debouncer_full::notify::RecommendedWatcher, RecommendedCache>>,
    alive: Arc<AtomicBool>,
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        if let Some(debouncer) = self.debouncer.take() {
            debouncer.stop();
        }
    }
}

/// Surveille `dir` (créé vide s'il n'existe pas) ; `changed` est appelé une
/// fois par lot qui touche la configuration.
pub fn watch(dir: &Path, changed: Box<dyn Fn() + Send + Sync>) -> Result<Watch, ConfigError> {
    std::fs::create_dir_all(dir)
        .map_err(|error| ConfigError::Io(format!("{} : {error}", dir.display())))?;
    let alive = Arc::new(AtomicBool::new(true));
    let still = Arc::clone(&alive);
    let mut debouncer =
        new_debouncer(
            DEBOUNCE,
            None,
            move |result: DebounceEventResult| match result {
                Ok(events) => {
                    let touched = events
                        .iter()
                        .any(|event| event.paths.iter().any(|path| relevant(&event.kind, path)));
                    if touched && still.load(Ordering::SeqCst) {
                        changed();
                    }
                }
                Err(errors) => {
                    for error in errors {
                        log::warn!("surveillance de la configuration : {error}");
                    }
                }
            },
        )
        .map_err(|error| ConfigError::Io(format!("surveillance : {error}")))?;
    debouncer
        .watch(dir, RecursiveMode::Recursive)
        .map_err(|error| ConfigError::Io(format!("surveillance de {} : {error}", dir.display())))?;
    Ok(Watch::new(Guard {
        debouncer: Some(debouncer),
        alive,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify_debouncer_full::notify::event::{
        AccessKind, CreateKind, DataChange, ModifyKind, RemoveKind, RenameMode,
    };
    use rstest::rstest;
    use std::path::PathBuf;

    const WRITE: EventKind = EventKind::Modify(ModifyKind::Data(DataChange::Any));
    const MODIFIED: EventKind = EventKind::Modify(ModifyKind::Any);
    const CREATE: EventKind = EventKind::Create(CreateKind::Any);
    const REMOVE: EventKind = EventKind::Remove(RemoveKind::Any);
    const RENAME: EventKind = EventKind::Modify(ModifyKind::Name(RenameMode::To));
    const READ: EventKind = EventKind::Access(AccessKind::Any);

    #[rstest]
    #[case(WRITE, "/c/shellingUnicorns/config.toml", true)]
    #[case(RENAME, "/c/shellingUnicorns/config.toml", true)]
    #[case(REMOVE, "/c/shellingUnicorns/config.toml", true)]
    #[case(READ, "/c/shellingUnicorns/config.toml", false)]
    #[case(CREATE, "/c/shellingUnicorns/themes", true)]
    #[case(REMOVE, "/c/shellingUnicorns/themes", true)]
    #[case(MODIFIED, "/c/shellingUnicorns/themes", false)]
    #[case(WRITE, "/c/shellingUnicorns/themes/nuit.toml", true)]
    #[case(CREATE, "/c/shellingUnicorns/themes/nuit.toml", true)]
    #[case(WRITE, "/c/shellingUnicorns/config.toml.tmp", false)]
    #[case(WRITE, "/c/shellingUnicorns/autre.txt", false)]
    #[case(WRITE, "/c/shellingUnicorns/themes/notes.txt", false)]
    #[case(WRITE, "/c/shellingUnicorns/sauvegarde/nuit.toml", false)]
    fn seuls_config_toml_et_les_themes_comptent(
        #[case] kind: EventKind,
        #[case] path: &str,
        #[case] expected: bool,
    ) {
        assert_eq!(relevant(&kind, &PathBuf::from(path)), expected);
    }
}
