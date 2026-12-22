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
}

impl LoadConfig<'_> {
    /// N'échoue jamais : un fichier absent ou illisible donne les défauts.
    /// Les problèmes : ceux de la lecture de config.toml, puis de sa
    /// validation (préfixés de leur ligne quand elle est connue), puis ceux
    /// des thèmes.
    pub fn execute(&self) -> LoadedConfig {
        let (themes, theme_issues) = self.themes();
        let (config, mut issues) =
            match self.store.load() {
                Ok(None) => (Config::defaults(self.platform), Vec::new()),
                Ok(Some(read)) => {
                    let (config, invalid) = Config::from_raw(&read.raw, self.platform, &themes);
                    let mut issues = read.issues;
                    issues.extend(invalid.into_iter().map(
                        |issue| match read.lines.get(&issue.key) {
                            Some(line) => ConfigIssue {
                                message: format!("ligne {line} : {}", issue.message),
                                ..issue
                            },
                            None => issue,
                        },
                    ));
                    (config, issues)
                }
                Err(error) => (
                    Config::defaults(self.platform),
                    vec![ConfigIssue::new("config.toml", error.to_string())],
                ),
            };
        issues.extend(theme_issues);
        LoadedConfig { config, issues }
    }

    /// Les thèmes en fichiers, sans ceux dont le nom est déjà pris (par un
    /// thème intégré ou un fichier lu avant).
    fn themes(&self) -> (Vec<Theme>, Vec<ConfigIssue>) {
        let read = self.store.themes();
        let mut issues = read.issues;
        let mut themes: Vec<Theme> = Vec::with_capacity(read.themes.len());
        for theme in read.themes {
            if Theme::find(&theme.name, &themes).is_some() {
                issues.push(ConfigIssue::new(
                    "theme",
                    format!("thème « {} » : nom déjà pris", theme.name),
                ));
            } else {
                themes.push(theme);
            }
        }
        (themes, issues)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::ConfigError;
    use crate::fakes::FakeConfigStore;
    use crate::ports::{ReadConfig, ReadThemes};
    use domain::color::Rgb;
    use domain::config::RawConfig;

    fn run(store: FakeConfigStore) -> LoadedConfig {
        LoadConfig {
            store: &store,
            platform: Platform::Linux,
        }
        .execute()
    }

    #[test]
    fn sans_fichier_les_defauts_sans_probleme() {
        let loaded = run(FakeConfigStore::new(Ok(None)));
        assert_eq!(loaded.config, Config::defaults(Platform::Linux));
        assert!(loaded.issues.is_empty());
    }

    #[test]
    fn un_fichier_lu_est_valide_et_ses_valeurs_fautives_signalees() {
        let loaded = run(FakeConfigStore::new(Ok(Some(ReadConfig {
            raw: RawConfig {
                font_size: Some(16.0),
                theme: Some("solarized".into()),
                ..RawConfig::default()
            },
            issues: Vec::new(),
            ..ReadConfig::default()
        }))));
        assert_eq!(loaded.config.font_size, 16.0);
        assert_eq!(loaded.issues.len(), 1);
        assert_eq!(loaded.issues[0].key, "theme");
    }

    #[test]
    fn les_problemes_de_lecture_passent_avant_ceux_de_validation() {
        let loaded = run(FakeConfigStore::new(Ok(Some(ReadConfig {
            raw: RawConfig {
                theme: Some("solarized".into()),
                ..RawConfig::default()
            },
            issues: vec![ConfigIssue::new(
                "font.size",
                "nombre attendu, « grand » ignoré",
            )],
            ..ReadConfig::default()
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
        let loaded = run(FakeConfigStore::new(Err(ConfigError::Io(
            "accès refusé".into(),
        ))));
        assert_eq!(loaded.config, Config::defaults(Platform::Linux));
        assert_eq!(
            loaded.issues,
            vec![ConfigIssue::new("config.toml", "illisible : accès refusé")]
        );
    }

    #[test]
    fn un_fichier_illisible_donne_les_defauts_et_le_dit() {
        let loaded = run(FakeConfigStore::new(Err(ConfigError::Parse {
            line: 3,
            message: "valeur attendue".into(),
        })));
        assert_eq!(loaded.config, Config::defaults(Platform::Linux));
        assert_eq!(
            loaded.issues,
            vec![ConfigIssue::new("config.toml", "ligne 3 : valeur attendue")]
        );
    }

    fn nuit() -> Theme {
        Theme {
            name: "Nuit".into(),
            background: Rgb::hex(0x101010),
            ..Theme::unicorns()
        }
    }

    fn with_themes(read: ReadConfig, themes: ReadThemes) -> LoadedConfig {
        let mut store = FakeConfigStore::new(Ok(Some(read)));
        store.themes = themes;
        run(store)
    }

    fn theme_named(name: &str) -> ReadConfig {
        ReadConfig {
            raw: RawConfig {
                theme: Some(name.into()),
                ..RawConfig::default()
            },
            ..ReadConfig::default()
        }
    }

    #[test]
    fn un_theme_du_dossier_themes_peut_etre_choisi() {
        let loaded = with_themes(
            theme_named("nuit"),
            ReadThemes {
                themes: vec![nuit()],
                issues: Vec::new(),
            },
        );
        assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
        assert_eq!(loaded.config.theme, nuit());
    }

    #[test]
    fn un_theme_du_meme_nom_qu_un_integre_est_ecarte_et_signale() {
        let copie = Theme {
            name: "Unicorns".into(),
            background: Rgb::hex(0),
            ..Theme::unicorns()
        };
        let loaded = with_themes(
            theme_named("unicorns"),
            ReadThemes {
                themes: vec![copie],
                issues: Vec::new(),
            },
        );
        assert_eq!(loaded.config.theme, Theme::unicorns());
        assert_eq!(
            loaded.issues,
            vec![ConfigIssue::new(
                "theme",
                "thème « Unicorns » : nom déjà pris"
            )]
        );
    }

    #[test]
    fn deux_fichiers_du_meme_nom_le_premier_gagne() {
        let autre = Theme {
            background: Rgb::hex(0x202020),
            ..nuit()
        };
        let loaded = with_themes(
            theme_named("Nuit"),
            ReadThemes {
                themes: vec![nuit(), autre],
                issues: Vec::new(),
            },
        );
        assert_eq!(loaded.config.theme, nuit());
        assert_eq!(
            loaded.issues,
            vec![ConfigIssue::new("theme", "thème « Nuit » : nom déjà pris")]
        );
    }

    #[test]
    fn les_problemes_sont_rassembles_fichier_puis_validation_puis_themes() {
        let read = ReadConfig {
            raw: RawConfig {
                scrollback: Some(-1),
                ..RawConfig::default()
            },
            issues: vec![ConfigIssue::new("fonte", "ligne 1 : clé inconnue")],
            ..ReadConfig::default()
        };
        let loaded = with_themes(
            read,
            ReadThemes {
                themes: Vec::new(),
                issues: vec![ConfigIssue::new("themes/faux.toml", "ansi : …")],
            },
        );
        let keys: Vec<&str> = loaded.issues.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, vec!["fonte", "scrollback", "themes/faux.toml"]);
    }

    #[test]
    fn une_valeur_hors_bornes_donne_sa_ligne() {
        let read = ReadConfig {
            raw: RawConfig {
                font_size: Some(100.0),
                theme: Some("solarized".into()),
                ..RawConfig::default()
            },
            lines: [("font.size".to_string(), 4)].into_iter().collect(),
            ..ReadConfig::default()
        };
        let loaded = run(FakeConfigStore::new(Ok(Some(read))));
        let messages: Vec<String> = loaded.issues.iter().map(ToString::to_string).collect();
        assert_eq!(
            messages,
            vec![
                "font.size : ligne 4 : 100 hors de 6 à 72, 12 gardé",
                // Pas de ligne connue : le message seul.
                "theme : thème « solarized » inconnu, « unicorns » gardé",
            ]
        );
    }

    #[test]
    fn un_fichier_illisible_garde_les_themes_et_leurs_problemes() {
        let mut store = FakeConfigStore::new(Err(ConfigError::Io("refusé".into())));
        store.themes = ReadThemes {
            themes: vec![nuit()],
            issues: vec![ConfigIssue::new("themes/faux.toml", "…")],
        };
        let loaded = run(store);
        let keys: Vec<&str> = loaded.issues.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, vec!["config.toml", "themes/faux.toml"]);
    }
}
