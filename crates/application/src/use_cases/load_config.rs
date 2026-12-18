//! Charger la configuration : l'app démarre toujours, avec les défauts pour
//! ce qui manque ou ne va pas.

use domain::config::{Config, ConfigIssue};
use domain::keys::Platform;
use domain::theme::Theme;

use crate::ports::ConfigStore;

/// La configuration à utiliser et ce qui a été remplacé par un défaut.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedConfig {
    pub config: Config,
    pub issues: Vec<ConfigIssue>,
}

pub struct LoadConfig<'a> {
    pub store: &'a dyn ConfigStore,
    pub platform: Platform,
    /// Les thèmes disponibles en plus des intégrés (lus en fichiers par
    /// l'infrastructure au jalon 4 ; vide d'ici là).
    pub themes: &'a [Theme],
}

impl LoadConfig<'_> {
    /// Ne échoue jamais : un fichier absent ou illisible donne les défauts.
    pub fn execute(&self) -> LoadedConfig {
        match self.store.load() {
            Ok(None) => LoadedConfig {
                config: Config::defaults(self.platform),
                issues: Vec::new(),
            },
            Ok(Some(read)) => {
                let (config, invalid) = Config::from_raw(&read.raw, self.platform, self.themes);
                let mut issues = read.issues;
                issues.extend(invalid);
                LoadedConfig { config, issues }
            }
            Err(error) => LoadedConfig {
                config: Config::defaults(self.platform),
                issues: vec![ConfigIssue::new("config.toml", error.to_string())],
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::ConfigError;
    use crate::fakes::FakeConfigStore;
    use crate::ports::ReadConfig;
    use domain::config::RawConfig;

    fn run(store: FakeConfigStore) -> LoadedConfig {
        LoadConfig {
            store: &store,
            platform: Platform::Linux,
            themes: &[],
        }
        .execute()
    }

    #[test]
    fn sans_fichier_les_defauts_sans_probleme() {
        let loaded = run(FakeConfigStore(Ok(None)));
        assert_eq!(loaded.config, Config::defaults(Platform::Linux));
        assert!(loaded.issues.is_empty());
    }

    #[test]
    fn un_fichier_lu_est_valide_et_ses_valeurs_fautives_signalees() {
        let loaded = run(FakeConfigStore(Ok(Some(ReadConfig {
            raw: RawConfig {
                font_size: Some(16.0),
                theme: Some("solarized".into()),
                ..RawConfig::default()
            },
            issues: Vec::new(),
        }))));
        assert_eq!(loaded.config.font_size, 16.0);
        assert_eq!(loaded.issues.len(), 1);
        assert_eq!(loaded.issues[0].key, "theme");
    }

    #[test]
    fn les_problemes_de_lecture_passent_avant_ceux_de_validation() {
        let loaded = run(FakeConfigStore(Ok(Some(ReadConfig {
            raw: RawConfig {
                theme: Some("solarized".into()),
                ..RawConfig::default()
            },
            issues: vec![ConfigIssue::new(
                "font.size",
                "nombre attendu, « grand » ignoré",
            )],
        }))));
        let keys: Vec<&str> = loaded.issues.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, vec!["font.size", "theme"]);
        assert_eq!(
            loaded.config.font_size,
            Config::defaults(Platform::Linux).font_size
        );
    }

    #[test]
    fn un_fichier_inaccessible_donne_les_defauts_et_le_dit() {
        let loaded = run(FakeConfigStore(Err(ConfigError::Io("accès refusé".into()))));
        assert_eq!(loaded.config, Config::defaults(Platform::Linux));
        assert_eq!(
            loaded.issues,
            vec![ConfigIssue::new("config.toml", "illisible : accès refusé")]
        );
    }

    #[test]
    fn un_fichier_illisible_donne_les_defauts_et_le_dit() {
        let loaded = run(FakeConfigStore(Err(ConfigError::Parse {
            line: 3,
            message: "valeur attendue".into(),
        })));
        assert_eq!(loaded.config, Config::defaults(Platform::Linux));
        assert_eq!(
            loaded.issues,
            vec![ConfigIssue::new("config.toml", "ligne 3 : valeur attendue")]
        );
    }
}
