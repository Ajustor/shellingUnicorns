//! config.toml et themes/*.toml dans le dossier de configuration du
//! système (`dirs_next::config_dir()/shellingUnicorns`), ou dans celui que
//! donne `SHELLING_UNICORNS_CONFIG_DIR` (essais).

use std::ffi::OsString;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use application::errors::ConfigError;
use application::ports::{ConfigStore, ReadConfig, ReadThemes, Watch};
use domain::config::ConfigIssue;
use domain::keys::Platform;

use super::parse::{parse_config, parse_theme};
use super::template::template;

/// Remplace le dossier de configuration (essais, tests de l'app) : jamais
/// le vrai dossier de l'utilisateur.
pub const CONFIG_DIR_ENV: &str = "SHELLING_UNICORNS_CONFIG_DIR";
const APP_DIR: &str = "shellingUnicorns";
pub(crate) const CONFIG_FILE: &str = "config.toml";
pub(crate) const THEMES_DIR: &str = "themes";

/// Le dossier de configuration : `override_dir` s'il n'est pas vide,
/// sinon `system/shellingUnicorns`.
pub fn config_dir(override_dir: Option<OsString>, system: Option<PathBuf>) -> Option<PathBuf> {
    match override_dir {
        Some(dir) if !dir.is_empty() => Some(PathBuf::from(dir)),
        _ => system.map(|dir| dir.join(APP_DIR)),
    }
}

/// Lit et surveille les fichiers d'un dossier de configuration.
#[derive(Debug, Clone)]
pub struct TomlConfigStore {
    dir: Option<PathBuf>,
    platform: Platform,
}

impl TomlConfigStore {
    /// Le dossier de l'OS, ou celui de [`CONFIG_DIR_ENV`].
    pub fn in_config_dir(platform: Platform) -> Self {
        Self {
            dir: config_dir(std::env::var_os(CONFIG_DIR_ENV), dirs_next::config_dir()),
            platform,
        }
    }

    pub fn new(dir: PathBuf, platform: Platform) -> Self {
        Self {
            dir: Some(dir),
            platform,
        }
    }

    /// Le dossier de configuration, s'il y en a un.
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }
}

fn io_error(path: &Path, error: &std::io::Error) -> ConfigError {
    ConfigError::Io(format!("{} : {error}", path.display()))
}

/// Les fichiers `*.toml` de `dir`, triés par nom ; aucun si le dossier
/// n'existe pas.
fn theme_files(dir: &Path) -> Result<Vec<PathBuf>, std::io::Error> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml") && path.is_file())
        .collect();
    files.sort();
    Ok(files)
}

impl ConfigStore for TomlConfigStore {
    fn load(&self) -> Result<Option<ReadConfig>, ConfigError> {
        let Some(path) = self.path() else {
            return Ok(None);
        };
        match fs::read_to_string(&path) {
            Ok(text) => parse_config(&text).map(Some),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(io_error(&path, &error)),
        }
    }

    fn themes(&self) -> ReadThemes {
        let mut read = ReadThemes::default();
        let Some(dir) = &self.dir else {
            return read;
        };
        let dir = dir.join(THEMES_DIR);
        let files = match theme_files(&dir) {
            Ok(files) => files,
            Err(error) => {
                read.issues.push(ConfigIssue::new(
                    THEMES_DIR,
                    io_error(&dir, &error).to_string(),
                ));
                return read;
            }
        };
        for file in files {
            let stem = file
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            match fs::read_to_string(&file) {
                Ok(text) => {
                    let (theme, issues) = parse_theme(&text, &stem);
                    read.themes.extend(theme);
                    read.issues.extend(issues);
                }
                Err(error) => read.issues.push(ConfigIssue::new(
                    &format!("{THEMES_DIR}/{stem}.toml"),
                    format!("illisible : {error}"),
                )),
            }
        }
        read
    }

    fn path(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|dir| dir.join(CONFIG_FILE))
    }

    fn ensure_template(&self) -> Result<PathBuf, ConfigError> {
        let (Some(dir), Some(path)) = (&self.dir, self.path()) else {
            return Err(ConfigError::Io("pas de dossier de configuration".into()));
        };
        fs::create_dir_all(dir).map_err(|error| io_error(dir, &error))?;
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => file
                .write_all(template(self.platform).as_bytes())
                .map_err(|error| io_error(&path, &error))?,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(io_error(&path, &error)),
        }
        Ok(path)
    }

    fn watch(&self, changed: Box<dyn Fn() + Send + Sync>) -> Result<Watch, ConfigError> {
        let Some(dir) = &self.dir else {
            return Err(ConfigError::Io("pas de dossier de configuration".into()));
        };
        super::watcher::watch(dir, changed)
    }
}
