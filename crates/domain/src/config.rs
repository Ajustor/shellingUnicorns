//! La configuration validée, à partir des valeurs brutes de config.toml.

use std::fmt;
use std::ops::RangeInclusive;

use crate::cursor::CursorStyle;
use crate::keys::{KeyBindings, OptionAsAlt, Platform};
use crate::session::CloseOnExit;
use crate::theme::Theme;
use crate::update::UpdatePolicy;

/// Tailles de police permises, en points.
pub const FONT_SIZE_RANGE: RangeInclusive<f32> = 6.0..=72.0;
pub const DEFAULT_FONT_SIZE: f32 = 12.0;
/// Lignes d'historique permises (au-delà, la mémoire part trop vite).
pub const MAX_SCROLLBACK: u32 = 100_000;
pub const DEFAULT_SCROLLBACK: u32 = 10_000;
/// L'épaisseur du texte (gamma de la couverture des glyphes) : 1 donne le
/// trait le plus gras, 3 le plus fin.
pub const FONT_GAMMA_RANGE: RangeInclusive<f32> = 1.0..=3.0;
pub const DEFAULT_FONT_GAMMA: f32 = 1.8;
/// La marge autour de la grille, en points.
pub const MAX_PADDING: u16 = 64;
pub const DEFAULT_PADDING: u16 = 4;

/// Les valeurs telles que lues dans config.toml, toutes facultatives,
/// au type du TOML. Les raccourcis sont, pour chaque action, la liste de ses
/// raccourcis (une chaîne seule dans le TOML devient une liste d'un
/// élément), dans l'ordre du fichier.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawConfig {
    pub font_family: Option<String>,
    pub font_size: Option<f64>,
    pub scrollback: Option<i64>,
    pub theme: Option<String>,
    pub shell: Option<String>,
    pub close_on_exit: Option<String>,
    pub copy_on_select: Option<bool>,
    pub right_click_paste: Option<bool>,
    pub updates: Option<String>,
    pub keys: Vec<(String, Vec<String>)>,
    pub font_gamma: Option<f64>,
    pub option_as_alt: Option<String>,
    pub cursor_style: Option<String>,
    pub cursor_blink: Option<bool>,
    pub padding: Option<i64>,
}

/// La configuration de l'app, chaque valeur valide.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// `None` : la police embarquée.
    pub font_family: Option<String>,
    pub font_size: f32,
    pub scrollback: u32,
    pub theme: Theme,
    /// Nom du profil préféré ; `None` : le shell par défaut du système.
    pub shell: Option<String>,
    pub close_on_exit: CloseOnExit,
    pub copy_on_select: bool,
    pub right_click_paste: bool,
    pub updates: UpdatePolicy,
    pub keys: KeyBindings,
    /// Dans [`FONT_GAMMA_RANGE`].
    pub font_gamma: f32,
    /// macOS seulement.
    pub option_as_alt: OptionAsAlt,
    /// Le curseur des programmes qui n'en demandent pas.
    pub cursor_style: CursorStyle,
    pub cursor_blink: bool,
    /// La marge autour de la grille, en points (0 à [`MAX_PADDING`]).
    pub padding: u16,
}

/// Une valeur de la configuration remplacée par son défaut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigIssue {
    /// La clé dans config.toml (`font.size`, `keys`…).
    pub key: String,
    pub message: String,
}

impl ConfigIssue {
    pub fn new(key: &str, message: impl Into<String>) -> Self {
        Self {
            key: key.to_string(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ConfigIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} : {}", self.key, self.message)
    }
}

/// Un texte vide ou blanc veut dire « la valeur par défaut ».
fn non_blank(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

impl Config {
    pub fn defaults(platform: Platform) -> Self {
        Self {
            font_family: None,
            font_size: DEFAULT_FONT_SIZE,
            scrollback: DEFAULT_SCROLLBACK,
            theme: Theme::unicorns(),
            shell: None,
            close_on_exit: CloseOnExit::default(),
            copy_on_select: false,
            right_click_paste: platform == Platform::Windows,
            updates: UpdatePolicy::default(),
            keys: KeyBindings::defaults(platform),
            font_gamma: DEFAULT_FONT_GAMMA,
            option_as_alt: OptionAsAlt::None,
            cursor_style: CursorStyle::Block,
            cursor_blink: false,
            padding: DEFAULT_PADDING,
        }
    }

    /// Valide `raw` : chaque valeur correcte est prise, chaque valeur
    /// fautive est remplacée par son défaut et signalée. `themes` : les
    /// thèmes disponibles en plus des intégrés (fichiers, au jalon 4).
    pub fn from_raw(
        raw: &RawConfig,
        platform: Platform,
        themes: &[Theme],
    ) -> (Self, Vec<ConfigIssue>) {
        let mut config = Self::defaults(platform);
        let mut issues = Vec::new();

        if let Some(family) = &raw.font_family {
            config.font_family = non_blank(family);
        }
        if let Some(size) = raw.font_size {
            // Les tailles permises sont exactes en f32.
            let points = size as f32;
            if size.is_finite() && FONT_SIZE_RANGE.contains(&points) {
                config.font_size = points;
            } else {
                issues.push(ConfigIssue::new(
                    "font.size",
                    format!(
                        "{size} hors de {} à {}, {DEFAULT_FONT_SIZE} gardé",
                        FONT_SIZE_RANGE.start(),
                        FONT_SIZE_RANGE.end()
                    ),
                ));
            }
        }
        if let Some(lines) = raw.scrollback {
            match u32::try_from(lines) {
                Ok(n) if n <= MAX_SCROLLBACK => config.scrollback = n,
                _ => issues.push(ConfigIssue::new(
                    "scrollback",
                    format!("{lines} hors de 0 à {MAX_SCROLLBACK}, {DEFAULT_SCROLLBACK} gardé"),
                )),
            }
        }
        if let Some(name) = &raw.theme {
            match Theme::find(name, themes) {
                Some(theme) => config.theme = theme,
                None => issues.push(ConfigIssue::new(
                    "theme",
                    format!(
                        "thème « {} » inconnu, « {} » gardé",
                        name.trim(),
                        Theme::DEFAULT_NAME
                    ),
                )),
            }
        }
        if let Some(shell) = &raw.shell {
            config.shell = non_blank(shell);
        }
        if let Some(text) = &raw.close_on_exit {
            match text.parse() {
                Ok(policy) => config.close_on_exit = policy,
                Err(error) => issues.push(ConfigIssue::new("close_on_exit", error.to_string())),
            }
        }
        if let Some(on) = raw.copy_on_select {
            config.copy_on_select = on;
        }
        if let Some(on) = raw.right_click_paste {
            config.right_click_paste = on;
        }
        if let Some(text) = &raw.updates {
            match text.parse() {
                Ok(policy) => config.updates = policy,
                Err(error) => issues.push(ConfigIssue::new("updates", error.to_string())),
            }
        }
        if let Some(gamma) = raw.font_gamma {
            let value = gamma as f32;
            if gamma.is_finite() && FONT_GAMMA_RANGE.contains(&value) {
                config.font_gamma = value;
            } else {
                issues.push(ConfigIssue::new(
                    "font.gamma",
                    format!(
                        "{gamma} hors de {} à {}, {DEFAULT_FONT_GAMMA} gardé",
                        FONT_GAMMA_RANGE.start(),
                        FONT_GAMMA_RANGE.end()
                    ),
                ));
            }
        }
        if let Some(text) = &raw.option_as_alt {
            match text.parse() {
                Ok(option) => config.option_as_alt = option,
                Err(error) => {
                    issues.push(ConfigIssue::new("macos.option_as_alt", error.to_string()))
                }
            }
        }
        if let Some(text) = &raw.cursor_style {
            match text.parse() {
                Ok(style) => config.cursor_style = style,
                Err(error) => issues.push(ConfigIssue::new("cursor.style", error.to_string())),
            }
        }
        if let Some(on) = raw.cursor_blink {
            config.cursor_blink = on;
        }
        if let Some(points) = raw.padding {
            match u16::try_from(points) {
                Ok(n) if n <= MAX_PADDING => config.padding = n,
                _ => issues.push(ConfigIssue::new(
                    "window.padding",
                    format!("{points} hors de 0 à {MAX_PADDING}, {DEFAULT_PADDING} gardé"),
                )),
            }
        }
        let (keys, key_issues) = KeyBindings::with_overrides(platform, &raw.keys);
        config.keys = keys;
        issues.extend(
            key_issues.into_iter().map(|issue| {
                ConfigIssue::new(&format!("keys.{}", issue.action()), issue.to_string())
            }),
        );

        (config, issues)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cursor::CursorStyle;
    use crate::keys::{Action, KeyChord, OptionAsAlt};
    use rstest::rstest;

    fn load(raw: RawConfig) -> (Config, Vec<ConfigIssue>) {
        Config::from_raw(&raw, Platform::Linux, &[])
    }

    fn keys_of(issues: &[ConfigIssue]) -> Vec<&str> {
        issues.iter().map(|i| i.key.as_str()).collect()
    }

    #[test]
    fn une_configuration_vide_donne_les_defauts_sans_probleme() {
        let (config, issues) = load(RawConfig::default());
        assert_eq!(config, Config::defaults(Platform::Linux));
        assert!(issues.is_empty());
    }

    #[test]
    fn les_defauts() {
        let config = Config::defaults(Platform::Linux);
        assert_eq!(config.font_family, None);
        assert_eq!(config.font_size, DEFAULT_FONT_SIZE);
        // 12 points : choisi à l'œil contre Windows Terminal.
        assert_eq!(config.font_size, 12.0);
        assert_eq!(config.scrollback, DEFAULT_SCROLLBACK);
        assert_eq!(config.theme, Theme::unicorns());
        assert_eq!(config.shell, None);
        assert_eq!(config.close_on_exit, CloseOnExit::OnSuccess);
        assert!(!config.copy_on_select);
        assert!(!config.right_click_paste);
        assert_eq!(config.updates, UpdatePolicy::Automatic);
        assert_eq!(config.keys, KeyBindings::defaults(Platform::Linux));
        assert_eq!(config.font_gamma, DEFAULT_FONT_GAMMA);
        assert_eq!(config.font_gamma, 1.8);
        assert_eq!(config.option_as_alt, OptionAsAlt::None);
        assert_eq!(config.cursor_style, CursorStyle::Block);
        assert!(!config.cursor_blink);
        assert_eq!(config.padding, DEFAULT_PADDING);
        assert_eq!(config.padding, 4);
    }

    #[test]
    fn sous_windows_le_clic_droit_colle() {
        assert!(Config::defaults(Platform::Windows).right_click_paste);
    }

    #[test]
    fn des_valeurs_correctes_sont_gardees() {
        let (config, issues) = load(RawConfig {
            font_family: Some(" Cascadia Code ".into()),
            font_size: Some(15.5),
            scrollback: Some(50_000),
            theme: Some("Unicorns".into()),
            shell: Some(" fish ".into()),
            close_on_exit: Some("never".into()),
            copy_on_select: Some(true),
            right_click_paste: Some(true),
            updates: Some("off".into()),
            keys: vec![("copy".into(), vec!["Ctrl+Insert".into()])],
            font_gamma: Some(1.2),
            option_as_alt: Some("left".into()),
            cursor_style: Some("bar".into()),
            cursor_blink: Some(true),
            padding: Some(12),
        });
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(config.font_family.as_deref(), Some("Cascadia Code"));
        assert_eq!(config.font_size, 15.5);
        assert_eq!(config.scrollback, 50_000);
        assert_eq!(config.shell.as_deref(), Some("fish"));
        assert_eq!(config.close_on_exit, CloseOnExit::Never);
        assert!(config.copy_on_select);
        assert!(config.right_click_paste);
        assert_eq!(config.updates, UpdatePolicy::Off);
        assert_eq!(config.font_gamma, 1.2);
        assert_eq!(config.option_as_alt, OptionAsAlt::Left);
        assert_eq!(config.cursor_style, CursorStyle::Bar);
        assert!(config.cursor_blink);
        assert_eq!(config.padding, 12);
        let insert: KeyChord = "Ctrl+Insert".parse().expect("raccourci valide");
        assert_eq!(config.keys.lookup(&insert), Some(Action::Copy));
    }

    #[rstest]
    #[case(6.0)]
    #[case(72.0)]
    fn les_bornes_de_la_taille_de_police_sont_permises(#[case] size: f64) {
        let (config, issues) = load(RawConfig {
            font_size: Some(size),
            ..RawConfig::default()
        });
        assert!(issues.is_empty());
        assert_eq!(f64::from(config.font_size), size);
    }

    #[rstest]
    #[case(5.9)]
    #[case(72.5)]
    #[case(-12.0)]
    #[case(f64::NAN)]
    #[case(f64::INFINITY)]
    fn une_taille_de_police_hors_bornes_garde_le_defaut(#[case] size: f64) {
        let (config, issues) = load(RawConfig {
            font_size: Some(size),
            ..RawConfig::default()
        });
        assert_eq!(config.font_size, DEFAULT_FONT_SIZE);
        assert_eq!(keys_of(&issues), vec!["font.size"]);
    }

    #[rstest]
    #[case(-1)]
    #[case(100_001)]
    #[case(i64::MAX)]
    fn un_historique_hors_bornes_garde_le_defaut(#[case] lines: i64) {
        let (config, issues) = load(RawConfig {
            scrollback: Some(lines),
            ..RawConfig::default()
        });
        assert_eq!(config.scrollback, DEFAULT_SCROLLBACK);
        assert_eq!(keys_of(&issues), vec!["scrollback"]);
    }

    #[rstest]
    #[case(0)]
    #[case(100_000)]
    fn les_bornes_de_l_historique_sont_permises(#[case] lines: i64) {
        let (config, issues) = load(RawConfig {
            scrollback: Some(lines),
            ..RawConfig::default()
        });
        assert!(issues.is_empty());
        assert_eq!(i64::from(config.scrollback), lines);
    }

    #[test]
    fn chaque_valeur_fautive_est_signalee_par_sa_cle() {
        let (config, issues) = load(RawConfig {
            theme: Some("solarized".into()),
            close_on_exit: Some("parfois".into()),
            updates: Some("jamais".into()),
            keys: vec![("copier".into(), vec!["Ctrl+C".into()])],
            ..RawConfig::default()
        });
        assert_eq!(config, Config::defaults(Platform::Linux));
        assert_eq!(
            keys_of(&issues),
            vec!["theme", "close_on_exit", "updates", "keys.copier"]
        );
    }

    #[test]
    fn un_theme_en_fichier_peut_etre_choisi() {
        let solarized = Theme {
            name: "Solarized".into(),
            ..Theme::unicorns()
        };
        let raw = RawConfig {
            theme: Some("solarized".into()),
            ..RawConfig::default()
        };
        let (config, issues) =
            Config::from_raw(&raw, Platform::Linux, std::slice::from_ref(&solarized));
        assert!(issues.is_empty());
        assert_eq!(config.theme, solarized);
    }

    #[rstest]
    #[case("")]
    #[case("   ")]
    fn une_police_ou_un_shell_vide_veut_dire_le_defaut(#[case] text: &str) {
        let (config, issues) = load(RawConfig {
            font_family: Some(text.into()),
            shell: Some(text.into()),
            ..RawConfig::default()
        });
        assert!(issues.is_empty());
        assert_eq!(config.font_family, None);
        assert_eq!(config.shell, None);
    }

    #[test]
    fn les_messages_nomment_la_cle_et_la_valeur() {
        let (_, issues) = load(RawConfig {
            font_size: Some(100.0),
            scrollback: Some(-5),
            theme: Some("solarized".into()),
            ..RawConfig::default()
        });
        let messages: Vec<String> = issues.iter().map(ToString::to_string).collect();
        assert_eq!(
            messages,
            vec![
                "font.size : 100 hors de 6 à 72, 12 gardé",
                "scrollback : -5 hors de 0 à 100000, 10000 gardé",
                "theme : thème « solarized » inconnu, « unicorns » gardé",
            ]
        );
    }

    #[rstest]
    #[case(1.0)]
    #[case(3.0)]
    #[case(2.2)]
    fn les_bornes_de_l_epaisseur_du_texte_sont_permises(#[case] gamma: f64) {
        let (config, issues) = load(RawConfig {
            font_gamma: Some(gamma),
            ..RawConfig::default()
        });
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(f64::from(config.font_gamma), f64::from(gamma as f32));
    }

    #[rstest]
    #[case(0.9)]
    #[case(3.1)]
    #[case(-1.8)]
    #[case(f64::NAN)]
    #[case(f64::INFINITY)]
    fn une_epaisseur_hors_bornes_garde_le_defaut(#[case] gamma: f64) {
        let (config, issues) = load(RawConfig {
            font_gamma: Some(gamma),
            ..RawConfig::default()
        });
        assert_eq!(config.font_gamma, DEFAULT_FONT_GAMMA);
        assert_eq!(keys_of(&issues), vec!["font.gamma"]);
    }

    #[test]
    fn le_message_de_l_epaisseur_donne_les_bornes() {
        let (_, issues) = load(RawConfig {
            font_gamma: Some(4.0),
            ..RawConfig::default()
        });
        assert_eq!(
            issues[0].to_string(),
            "font.gamma : 4 hors de 1 à 3, 1.8 gardé"
        );
    }

    #[rstest]
    #[case("none", OptionAsAlt::None)]
    #[case("left", OptionAsAlt::Left)]
    #[case("right", OptionAsAlt::Right)]
    #[case("both", OptionAsAlt::Both)]
    #[case(" Both ", OptionAsAlt::Both)]
    #[case("LEFT", OptionAsAlt::Left)]
    fn la_touche_option_de_macos(#[case] text: &str, #[case] expected: OptionAsAlt) {
        let (config, issues) = load(RawConfig {
            option_as_alt: Some(text.into()),
            ..RawConfig::default()
        });
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(config.option_as_alt, expected);
    }

    #[test]
    fn une_touche_option_inconnue_garde_le_defaut() {
        let (config, issues) = load(RawConfig {
            option_as_alt: Some("gauche".into()),
            ..RawConfig::default()
        });
        assert_eq!(config.option_as_alt, OptionAsAlt::None);
        assert_eq!(
            issues.iter().map(ToString::to_string).collect::<Vec<_>>(),
            vec!["macos.option_as_alt : « gauche » inconnu (attendu : none, left, right ou both)"]
        );
    }

    #[test]
    fn une_forme_de_curseur_inconnue_garde_le_bloc() {
        let (config, issues) = load(RawConfig {
            cursor_style: Some("carré".into()),
            ..RawConfig::default()
        });
        assert_eq!(config.cursor_style, CursorStyle::Block);
        assert_eq!(
            issues.iter().map(ToString::to_string).collect::<Vec<_>>(),
            vec!["cursor.style : « carré » inconnu (attendu : block, bar ou underline)"]
        );
    }

    #[rstest]
    #[case(0)]
    #[case(64)]
    fn les_bornes_de_la_marge_sont_permises(#[case] padding: i64) {
        let (config, issues) = load(RawConfig {
            padding: Some(padding),
            ..RawConfig::default()
        });
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(i64::from(config.padding), padding);
    }

    #[rstest]
    #[case(-1)]
    #[case(65)]
    #[case(i64::MAX)]
    fn une_marge_hors_bornes_garde_le_defaut(#[case] padding: i64) {
        let (config, issues) = load(RawConfig {
            padding: Some(padding),
            ..RawConfig::default()
        });
        assert_eq!(config.padding, DEFAULT_PADDING);
        assert_eq!(
            issues.iter().map(ToString::to_string).collect::<Vec<_>>(),
            vec![format!(
                "window.padding : {padding} hors de 0 à 64, 4 gardé"
            )]
        );
    }

    /// Chaque problème de raccourci est rangé sous `keys.<action>` (sa
    /// ligne dans le fichier), le nom tel que l'action le donne.
    #[test]
    fn les_problemes_de_raccourcis_nomment_leur_action() {
        let (_, issues) = load(RawConfig {
            keys: vec![
                (" copier ".into(), vec!["Ctrl+C".into()]),
                ("paste".into(), vec!["Ctrl+Truc".into()]),
                ("copy".into(), vec!["Ctrl+Shift+V".into()]),
            ],
            ..RawConfig::default()
        });
        assert_eq!(keys_of(&issues), vec!["keys.copier", "keys.paste"]);
    }
}
