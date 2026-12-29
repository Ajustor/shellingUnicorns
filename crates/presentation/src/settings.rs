//! La configuration relue à chaud : ce qui change (effets à appliquer par
//! la fenêtre) et le bandeau des problèmes.

use application::ports::{ConfigStore, Opener};
use domain::config::{Config, ConfigIssue};

/// Ce qu'une configuration relue demande à la fenêtre. Chacun se lit dans
/// la nouvelle configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// La famille de la police : la chercher de nouveau, puis nouvelle
    /// police (atlas, grille et PTY suivent).
    FontFamily,
    /// La taille du fichier : elle remplace la taille courante.
    FontSize,
    /// L'épaisseur du texte : l'uniforme du shader, sans nouvelle police.
    Gamma,
    /// Le thème : la palette, les couleurs des réponses de la session.
    Palette,
    Keys,
    /// La copie à la sélection, le clic droit.
    Pointer,
    CloseOnExit,
    /// La touche Option de macOS.
    OptionAsAlt,
    /// Le curseur réglé : la session en cours et les suivantes.
    Cursor,
    /// La marge autour de la grille : la grille (et le PTY) se
    /// redimensionnent à la prochaine image.
    Padding,
    /// Le shell et l'historique : pour les sessions ouvertes ensuite.
    NextSession,
    /// La politique des mises à jour : au fil des mises à jour.
    Updates,
}

/// Les effets du passage de `old` à `new`, dans l'ordre ci-dessus, chacun
/// une fois ; aucun si rien n'a changé.
pub fn apply(old: &Config, new: &Config) -> Vec<Effect> {
    let changes = [
        (old.font_family != new.font_family, Effect::FontFamily),
        (old.font_size != new.font_size, Effect::FontSize),
        (old.font_gamma != new.font_gamma, Effect::Gamma),
        (old.theme != new.theme, Effect::Palette),
        (old.keys != new.keys, Effect::Keys),
        (
            old.copy_on_select != new.copy_on_select
                || old.right_click_paste != new.right_click_paste,
            Effect::Pointer,
        ),
        (old.close_on_exit != new.close_on_exit, Effect::CloseOnExit),
        (old.option_as_alt != new.option_as_alt, Effect::OptionAsAlt),
        (
            old.cursor_style != new.cursor_style || old.cursor_blink != new.cursor_blink,
            Effect::Cursor,
        ),
        (old.padding != new.padding, Effect::Padding),
        (
            old.shell != new.shell || old.scrollback != new.scrollback,
            Effect::NextSession,
        ),
        (old.updates != new.updates, Effect::Updates),
    ];
    changes
        .into_iter()
        .filter_map(|(changed, effect)| changed.then_some(effect))
        .collect()
}

/// La taille de la police après une relecture : celle du fichier si elle a
/// changé, sinon la taille courante (choisie au clavier, Ctrl+= / Ctrl+-).
pub fn font_points_after(current: f32, old_file: f32, new_file: f32) -> f32 {
    if old_file == new_file {
        current
    } else {
        new_file
    }
}

/// Un problème avec son fichier : config.toml devant ses clés, son nom
/// seul quand le fichier entier est en cause, rien devant un thème (sa
/// clé est déjà son fichier, ou le dossier themes).
fn issue_text(issue: &ConfigIssue) -> String {
    if issue.key == "config.toml" || issue.key == "themes" || issue.key.starts_with("themes/") {
        issue.to_string()
    } else {
        format!("config.toml : {issue}")
    }
}

/// Le texte du bandeau des problèmes de la configuration : le premier en
/// entier, le nombre des autres ; `None` s'il n'y en a pas.
pub fn issues_banner(issues: &[ConfigIssue]) -> Option<String> {
    let (first, others) = issues.split_first()?;
    let first = issue_text(first);
    Some(match others.len() {
        0 => first,
        n => format!(
            "{} problèmes de configuration — {first} (et {n} {})",
            n + 1,
            if n == 1 { "autre" } else { "autres" }
        ),
    })
}

/// Le bandeau de la configuration : l'échec de l'ouverture des réglages
/// s'il y en a un, sinon les problèmes.
pub fn banner(issues: &[ConfigIssue], open_error: Option<&str>) -> Option<String> {
    match open_error {
        Some(error) => Some(format!("Impossible d'ouvrir config.toml : {error}")),
        None => issues_banner(issues),
    }
}

/// Ctrl+, : écrit le modèle commenté s'il n'y a pas encore de fichier,
/// puis l'ouvre dans l'éditeur du système. L'erreur, en texte, pour le
/// bandeau.
pub fn open_settings(store: &dyn ConfigStore, opener: &dyn Opener) -> Result<(), String> {
    let path = store.ensure_template().map_err(|error| error.to_string())?;
    log::info!("réglages : ouverture de {}", path.display());
    opener.open(&path).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::color::Rgb;
    use domain::config::{Config, ConfigIssue};
    use domain::cursor::CursorStyle;
    use domain::keys::{KeyBindings, OptionAsAlt, Platform};
    use domain::session::CloseOnExit;
    use domain::theme::Theme;
    use domain::update::UpdatePolicy;
    use rstest::rstest;

    fn base() -> Config {
        Config::defaults(Platform::Windows)
    }

    #[test]
    fn rien_ne_change_rien_a_faire() {
        assert_eq!(apply(&base(), &base()), Vec::<Effect>::new());
    }

    #[rstest]
    #[case::famille(Config { font_family: Some("Fira Code".into()), ..base() }, vec![Effect::FontFamily])]
    #[case::taille(Config { font_size: 16.0, ..base() }, vec![Effect::FontSize])]
    #[case::gamma(Config { font_gamma: 1.2, ..base() }, vec![Effect::Gamma])]
    #[case::theme(Config { theme: Theme { background: Rgb::hex(0), ..Theme::unicorns() }, ..base() }, vec![Effect::Palette])]
    #[case::raccourcis(Config { keys: KeyBindings::defaults(Platform::MacOs), ..base() }, vec![Effect::Keys])]
    #[case::copie(Config { copy_on_select: true, ..base() }, vec![Effect::Pointer])]
    #[case::clic_droit(Config { right_click_paste: false, ..base() }, vec![Effect::Pointer])]
    #[case::fin(Config { close_on_exit: CloseOnExit::Never, ..base() }, vec![Effect::CloseOnExit])]
    #[case::option(Config { option_as_alt: OptionAsAlt::Both, ..base() }, vec![Effect::OptionAsAlt])]
    #[case::curseur(Config { cursor_style: CursorStyle::Bar, ..base() }, vec![Effect::Cursor])]
    #[case::clignotement(Config { cursor_blink: true, ..base() }, vec![Effect::Cursor])]
    #[case::marge(Config { padding: 12, ..base() }, vec![Effect::Padding])]
    #[case::shell(Config { shell: Some("cmd".into()), ..base() }, vec![Effect::NextSession])]
    #[case::historique(Config { scrollback: 0, ..base() }, vec![Effect::NextSession])]
    #[case::mises_a_jour(Config { updates: UpdatePolicy::Off, ..base() }, vec![Effect::Updates])]
    fn chaque_changement_a_son_effet(#[case] new: Config, #[case] expected: Vec<Effect>) {
        assert_eq!(apply(&base(), &new), expected);
    }

    #[test]
    fn plusieurs_changements_dans_l_ordre_et_sans_doublon() {
        let new = Config {
            font_family: Some("Fira Code".into()),
            font_size: 16.0,
            copy_on_select: true,
            right_click_paste: false,
            shell: Some("cmd".into()),
            scrollback: 0,
            ..base()
        };
        assert_eq!(
            apply(&base(), &new),
            vec![
                Effect::FontFamily,
                Effect::FontSize,
                Effect::Pointer,
                Effect::NextSession
            ]
        );
    }

    #[test]
    fn l_epaisseur_ne_redimensionne_pas() {
        let effects = apply(
            &base(),
            &Config {
                font_gamma: 2.5,
                ..base()
            },
        );
        assert!(!effects.contains(&Effect::FontSize));
        assert!(!effects.contains(&Effect::FontFamily));
    }

    #[rstest]
    // La taille du fichier n'a pas changé : Ctrl+= reste.
    #[case::fichier_identique(14.0, 12.0, 12.0, 14.0)]
    // Elle a changé : elle remplace la taille courante.
    #[case::fichier_change(14.0, 12.0, 16.0, 16.0)]
    #[case::retour_au_defaut(14.0, 16.0, 12.0, 12.0)]
    fn la_taille_choisie_au_clavier_reste_tant_que_le_fichier_ne_la_change_pas(
        #[case] current: f32,
        #[case] old_file: f32,
        #[case] new_file: f32,
        #[case] expected: f32,
    ) {
        assert_eq!(font_points_after(current, old_file, new_file), expected);
    }

    #[test]
    fn pas_de_bandeau_sans_probleme() {
        assert_eq!(issues_banner(&[]), None);
    }

    #[rstest]
    #[case::une_cle(
        ConfigIssue::new("font.size", "ligne 4 : 100 hors de 6 à 72, 12 gardé"),
        "config.toml : font.size : ligne 4 : 100 hors de 6 à 72, 12 gardé"
    )]
    // Le fichier entier en cause : son nom une seule fois.
    #[case::le_fichier(
        ConfigIssue::new(
            "config.toml",
            "ligne 3 : valeur attendue ; réglages précédents gardés"
        ),
        "config.toml : ligne 3 : valeur attendue ; réglages précédents gardés"
    )]
    // Un thème : son fichier, pas config.toml.
    #[case::un_theme(
        ConfigIssue::new("themes/nuit.toml", "ligne 2 : background : « x » illisible"),
        "themes/nuit.toml : ligne 2 : background : « x » illisible"
    )]
    #[case::un_nom_de_theme_pris(
        ConfigIssue::new("themes", "thème « Nuit » : nom déjà pris"),
        "themes : thème « Nuit » : nom déjà pris"
    )]
    fn le_bandeau_d_un_probleme(#[case] issue: ConfigIssue, #[case] expected: &str) {
        assert_eq!(issues_banner(&[issue]).as_deref(), Some(expected));
    }

    #[test]
    fn le_bandeau_de_plusieurs_problemes_donne_le_premier_et_le_nombre() {
        let issues = [
            ConfigIssue::new("fonte", "ligne 2 : clé inconnue, ignorée"),
            ConfigIssue::new("font.size", "ligne 4 : 100 hors de 6 à 72, 12 gardé"),
            ConfigIssue::new("themes/nuit.toml", "ligne 1 : …"),
        ];
        assert_eq!(
            issues_banner(&issues).as_deref(),
            Some(
                "3 problèmes de configuration — config.toml : fonte : ligne 2 : clé inconnue, ignorée (et 2 autres)"
            )
        );
        assert_eq!(
            issues_banner(&issues[..2]).as_deref(),
            Some(
                "2 problèmes de configuration — config.toml : fonte : ligne 2 : clé inconnue, ignorée (et 1 autre)"
            )
        );
        // Un thème en premier : sans config.toml.
        assert_eq!(
            issues_banner(&[issues[2].clone(), issues[0].clone()]).as_deref(),
            Some("2 problèmes de configuration — themes/nuit.toml : ligne 1 : … (et 1 autre)")
        );
    }

    #[test]
    fn une_ouverture_ratee_passe_avant_les_problemes() {
        let issues = [ConfigIssue::new("fonte", "ligne 2 : clé inconnue, ignorée")];
        assert_eq!(
            banner(&issues, Some("refusé")).as_deref(),
            Some("Impossible d'ouvrir config.toml : refusé")
        );
        assert_eq!(banner(&issues, None), issues_banner(&issues));
        assert_eq!(banner(&[], None), None);
    }

    mod ouverture {
        use super::*;
        use application::errors::ConfigError;
        use application::fakes::{FakeConfigStore, FakeOpener};
        use std::path::PathBuf;

        #[test]
        fn le_modele_est_ecrit_puis_ouvert() {
            let mut store = FakeConfigStore::new(Ok(None));
            store.path = Some(PathBuf::from("/c/config.toml"));
            let opener = FakeOpener::default();
            assert_eq!(open_settings(&store, &opener), Ok(()));
            assert_eq!(store.templates(), 1);
            assert_eq!(opener.opened(), vec![PathBuf::from("/c/config.toml")]);
        }

        #[test]
        fn sans_modele_rien_n_est_ouvert() {
            let store = FakeConfigStore::new(Ok(None));
            let opener = FakeOpener::default();
            assert_eq!(
                open_settings(&store, &opener),
                Err(ConfigError::Io("pas de dossier de configuration".into()).to_string())
            );
            assert!(opener.opened().is_empty());
        }

        #[test]
        fn un_refus_de_l_ouvreur_est_rendu() {
            let mut store = FakeConfigStore::new(Ok(None));
            store.path = Some(PathBuf::from("/c/config.toml"));
            let opener = FakeOpener {
                refuse: true,
                ..FakeOpener::default()
            };
            assert_eq!(
                open_settings(&store, &opener),
                Err("impossible d'ouvrir le fichier : refusé".to_string())
            );
        }
    }

    /// Un config.toml illisible enregistré à chaud (TOML invalide, fichier
    /// verrouillé) garde la configuration : aucun effet, la taille choisie
    /// au clavier reste.
    #[test]
    fn un_fichier_illisible_a_chaud_ne_change_rien() {
        use application::errors::ConfigError;
        use application::fakes::FakeConfigStore;
        use application::use_cases::load_config::LoadConfig;

        let current = Config {
            font_size: 16.0,
            theme: Theme {
                background: Rgb::hex(0),
                ..Theme::unicorns()
            },
            ..base()
        };
        let store = FakeConfigStore::new(Err(ConfigError::Parse {
            line: 2,
            message: "valeur attendue".into(),
        }));
        let reloaded = LoadConfig {
            store: &store,
            platform: Platform::Windows,
        }
        .reload(&current);
        assert_eq!(apply(&current, &reloaded.config), Vec::<Effect>::new());
        let zoomed = 20.0;
        assert_eq!(
            font_points_after(zoomed, current.font_size, reloaded.config.font_size),
            zoomed
        );
        assert_eq!(reloaded.issues.len(), 1);
    }
}
