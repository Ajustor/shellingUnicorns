//! config.toml et les thèmes : lecture, modèle, surveillance.

mod parse;
mod store;
mod template;
mod watcher;

pub use store::{config_dir, TomlConfigStore, CONFIG_DIR_ENV};
pub use template::template;
