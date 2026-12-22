//! Le config.toml commenté écrit à la première ouverture des réglages :
//! chaque réglage avec sa valeur par défaut, en commentaire.

use std::fmt::Write as _;

use domain::config::Config;
use domain::cursor::CursorStyle;
use domain::keys::{Action, OptionAsAlt, Platform};
use domain::session::CloseOnExit;
use domain::update::UpdatePolicy;

fn close_on_exit_name(policy: CloseOnExit) -> &'static str {
    match policy {
        CloseOnExit::Always => "always",
        CloseOnExit::OnSuccess => "on_success",
        CloseOnExit::Never => "never",
    }
}

fn updates_name(policy: UpdatePolicy) -> &'static str {
    match policy {
        UpdatePolicy::Automatic => "automatic",
        UpdatePolicy::NotifyOnly => "notify",
        UpdatePolicy::Off => "off",
    }
}

fn option_as_alt_name(option: OptionAsAlt) -> &'static str {
    match option {
        OptionAsAlt::None => "none",
        OptionAsAlt::Left => "left",
        OptionAsAlt::Right => "right",
        OptionAsAlt::Both => "both",
    }
}

fn cursor_style_name(style: CursorStyle) -> &'static str {
    match style {
        CursorStyle::Block => "block",
        CursorStyle::Bar => "bar",
        CursorStyle::Underline => "underline",
    }
}

/// Le modèle pour `platform` (ses raccourcis et défauts). Chaque réglage
/// est une ligne `# clé = défaut` : sans le `# `, elle donne le défaut.
pub fn template(platform: Platform) -> String {
    let defaults = Config::defaults(platform);
    let mut keys = String::new();
    for action in Action::ALL {
        let chords: Vec<String> = defaults
            .keys
            .chords_for(action)
            .iter()
            .map(|chord| format!("\"{chord}\""))
            .collect();
        // Écrire dans une String n'échoue pas.
        let _ = writeln!(keys, "# {action} = [{}]", chords.join(", "));
    }
    format!(
        r#"# shellingUnicorns — config.toml
#
# Chaque réglage est en commentaire avec sa valeur par défaut : retirer le
# « # » de tête pour le changer. Le fichier est relu dès qu'il est
# enregistré ; une erreur s'affiche dans un bandeau, avec sa ligne.

# Thème du terminal : « unicorns » ou le nom d'un thème du dossier themes/
# (un fichier <nom>.toml à côté de celui-ci).
# theme = "{theme}"

# Le shell : le nom d'un profil détecté (pwsh, powershell, cmd, bash, zsh,
# fish…). Vide : le premier trouvé.
# shell = ""

# Lignes d'historique, de 0 à 100000 (pour les sessions ouvertes ensuite).
# scrollback = {scrollback}

# Fermer l'onglet quand le shell se termine : always, on_success, never.
# close_on_exit = "{close_on_exit}"

# Copier le texte dès qu'il est sélectionné.
# copy_on_select = {copy_on_select}

# Le clic droit colle (sinon, il ne fait rien).
# right_click_paste = {right_click_paste}

# Mises à jour : automatic, notify (prévenir seulement), off.
# updates = "{updates}"

[font]
# Famille de la police. Vide : Cascadia Mono PL, embarquée.
# family = ""
# Taille en points, de 6 à 72.
# size = {size}
# Épaisseur du texte, de 1.0 (gras) à 3.0 (fin).
# gamma = {gamma}

[window]
# Marge autour du texte, en points, de 0 à 64.
# padding = {padding}

[cursor]
# Le curseur des programmes qui n'en demandent pas : block, bar, underline.
# style = "{cursor_style}"
# Clignotant (530 ms, seulement quand la fenêtre a le focus).
# blink = {cursor_blink}

[keys]
# Raccourcis : un texte ou un tableau de textes par action, comme
# "Ctrl+Shift+C". Le premier d'un conflit gagne.
{keys}
[macos]
# Les touches Option qui servent d'Alt : none, left, right, both.
# option_as_alt = "{option_as_alt}"
"#,
        theme = defaults.theme.name,
        scrollback = defaults.scrollback,
        close_on_exit = close_on_exit_name(defaults.close_on_exit),
        copy_on_select = defaults.copy_on_select,
        right_click_paste = defaults.right_click_paste,
        updates = updates_name(defaults.updates),
        size = defaults.font_size,
        gamma = defaults.font_gamma,
        option_as_alt = option_as_alt_name(defaults.option_as_alt),
        cursor_style = cursor_style_name(defaults.cursor_style),
        cursor_blink = defaults.cursor_blink,
        padding = defaults.padding,
    )
}
