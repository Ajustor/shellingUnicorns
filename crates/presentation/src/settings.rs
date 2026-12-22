//! La configuration relue à chaud : ce qui change (effets à appliquer par
//! la fenêtre) et le bandeau des problèmes.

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
    /// Le shell et l'historique : pour les sessions ouvertes ensuite.
    NextSession,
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
            old.shell != new.shell || old.scrollback != new.scrollback,
            Effect::NextSession,
        ),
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

/// Le texte du bandeau des problèmes de la configuration : le premier en
/// entier, le nombre des autres ; `None` s'il n'y en a pas.
pub fn issues_banner(issues: &[ConfigIssue]) -> Option<String> {
    let (first, others) = issues.split_first()?;
    Some(match others.len() {
        0 => format!("config.toml : {first}"),
        n => format!(
            "config.toml : {} problèmes — {first} (et {n} {})",
            n + 1,
            if n == 1 { "autre" } else { "autres" }
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::color::Rgb;
    use domain::config::{Config, ConfigIssue};
    use domain::keys::{KeyBindings, OptionAsAlt, Platform};
    use domain::session::CloseOnExit;
    use domain::theme::Theme;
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
    #[case::shell(Config { shell: Some("cmd".into()), ..base() }, vec![Effect::NextSession])]
    #[case::historique(Config { scrollback: 0, ..base() }, vec![Effect::NextSession])]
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

    #[test]
    fn le_bandeau_d_un_probleme() {
        let issues = [ConfigIssue::new(
            "font.size",
            "ligne 4 : 100 hors de 6 à 72, 12 gardé",
        )];
        assert_eq!(
            issues_banner(&issues).as_deref(),
            Some("config.toml : font.size : ligne 4 : 100 hors de 6 à 72, 12 gardé")
        );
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
                "config.toml : 3 problèmes — fonte : ligne 2 : clé inconnue, ignorée (et 2 autres)"
            )
        );
        assert_eq!(
            issues_banner(&issues[..2]).as_deref(),
            Some(
                "config.toml : 2 problèmes — fonte : ligne 2 : clé inconnue, ignorée (et 1 autre)"
            )
        );
    }
}
