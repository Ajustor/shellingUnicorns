//! Surveillance du dossier de configuration (arrive au commit suivant).

use std::path::Path;

use application::errors::ConfigError;
use application::ports::Watch;

pub fn watch(_dir: &Path, _changed: Box<dyn Fn() + Send + Sync>) -> Result<Watch, ConfigError> {
    Err(ConfigError::Io("surveillance pas encore disponible".into()))
}
