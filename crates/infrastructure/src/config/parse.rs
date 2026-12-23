//! Lecture de config.toml et d'un thème avec l'analyseur de `toml`, en
//! gardant l'ordre des clés et leur ligne.

use std::collections::HashMap;

use application::errors::ConfigError;
use application::ports::ReadConfig;
use domain::config::{ConfigIssue, RawConfig};
use domain::theme::{RawTheme, Theme};
use toml::de::{DeTable, DeValue};
use toml::Spanned;

/// La ligne (à partir de 1) de l'octet `offset` de `text`.
fn line_of(text: &str, offset: usize) -> usize {
    let end = offset.min(text.len());
    text.as_bytes()[..end]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

/// Le texte entier analysé, ou l'erreur avec sa ligne.
fn parse_table(text: &str) -> Result<Spanned<DeTable<'_>>, ConfigError> {
    DeTable::parse(text).map_err(|error| ConfigError::Parse {
        line: error.span().map_or(1, |span| line_of(text, span.start)),
        message: error.message().trim().to_string(),
    })
}

/// Le nom d'un type TOML dans les messages.
fn type_name(value: &DeValue<'_>) -> &'static str {
    match value {
        DeValue::String(_) => "texte",
        DeValue::Integer(_) => "entier",
        DeValue::Float(_) => "nombre",
        DeValue::Boolean(_) => "booléen",
        DeValue::Datetime(_) => "date",
        DeValue::Array(_) => "tableau",
        DeValue::Table(_) => "table",
    }
}

/// Un problème de lecture : la clé, sa ligne et la raison.
#[derive(Debug)]
struct Found {
    key: String,
    line: usize,
    message: String,
}

/// Ce que la lecture d'une table a trouvé de travers, et la ligne de
/// chaque clé lue.
struct Reader<'t> {
    text: &'t str,
    found: Vec<Found>,
    lines: HashMap<String, usize>,
}

impl<'t> Reader<'t> {
    fn new(text: &'t str) -> Self {
        Self {
            text,
            found: Vec::new(),
            lines: HashMap::new(),
        }
    }

    fn line<T>(&self, spanned: &Spanned<T>) -> usize {
        line_of(self.text, spanned.span().start)
    }

    fn unknown(&mut self, key: String, line: usize) {
        self.found.push(Found {
            key,
            line,
            message: "clé inconnue, ignorée".into(),
        });
    }

    fn wrong_type(&mut self, key: String, line: usize, expected: &str, value: &DeValue<'_>) {
        self.found.push(Found {
            key,
            line,
            message: format!("{expected} attendu, {} trouvé, ignoré", type_name(value)),
        });
    }

    /// `value` en texte, sinon un problème.
    fn text(&mut self, key: String, line: usize, value: &DeValue<'_>) -> Option<String> {
        match value.as_str() {
            Some(text) => Some(text.to_string()),
            None => {
                self.wrong_type(key, line, "texte", value);
                None
            }
        }
    }

    fn boolean(&mut self, key: String, line: usize, value: &DeValue<'_>) -> Option<bool> {
        let parsed = value.as_bool();
        if parsed.is_none() {
            self.wrong_type(key, line, "booléen", value);
        }
        parsed
    }

    fn integer(&mut self, key: String, line: usize, value: &DeValue<'_>) -> Option<i64> {
        let DeValue::Integer(integer) = value else {
            self.wrong_type(key, line, "entier", value);
            return None;
        };
        match i64::from_str_radix(integer.as_str(), integer.radix()) {
            Ok(n) => Some(n),
            Err(_) => {
                self.found.push(Found {
                    key,
                    line,
                    message: format!("{integer} : entier trop grand, ignoré"),
                });
                None
            }
        }
    }

    /// Un nombre : décimal ou entier (`size = 12`).
    fn number(&mut self, key: String, line: usize, value: &DeValue<'_>) -> Option<f64> {
        let parsed = match value {
            DeValue::Float(float) => float.as_str().parse::<f64>().ok(),
            DeValue::Integer(integer) => i64::from_str_radix(integer.as_str(), integer.radix())
                .ok()
                // Les tailles et épaisseurs permises sont bien en deçà de 2^53.
                .map(|n| n as f64),
            _ => None,
        };
        if parsed.is_none() {
            self.wrong_type(key, line, "nombre", value);
        }
        parsed
    }

    /// Une liste de textes : un texte seul ou un tableau de textes.
    fn texts(
        &mut self,
        key: String,
        line: usize,
        value: &DeValue<'_>,
        expected: &str,
    ) -> Option<Vec<String>> {
        let parsed = match value {
            DeValue::String(text) => Some(vec![text.to_string()]),
            DeValue::Array(items) => items
                .iter()
                .map(|item| item.get_ref().as_str().map(str::to_string))
                .collect(),
            _ => None,
        };
        if parsed.is_none() {
            self.wrong_type(key, line, expected, value);
        }
        parsed
    }

    /// `value` en table, sinon un problème.
    fn table<'v, 'i>(
        &mut self,
        key: &str,
        line: usize,
        value: &'v DeValue<'i>,
    ) -> Option<&'v DeTable<'i>> {
        let table = value.as_table();
        if table.is_none() {
            self.wrong_type(key.to_string(), line, "table", value);
        }
        table
    }
}

/// Lit config.toml : les valeurs au bon type, un problème (avec sa ligne)
/// pour chaque clé inconnue ou valeur du mauvais type. Une erreur seulement
/// si le TOML est invalide.
pub fn parse_config(text: &str) -> Result<ReadConfig, ConfigError> {
    let document = parse_table(text)?;
    let mut reader = Reader::new(text);
    let mut raw = RawConfig::default();
    for (key, value) in document.get_ref() {
        let name: &str = key.get_ref();
        let line = reader.line(key);
        reader.lines.insert(name.to_string(), line);
        let value = value.get_ref();
        let owned = name.to_string();
        match name {
            "theme" => raw.theme = reader.text(owned, line, value),
            "shell" => raw.shell = reader.text(owned, line, value),
            "scrollback" => raw.scrollback = reader.integer(owned, line, value),
            "close_on_exit" => raw.close_on_exit = reader.text(owned, line, value),
            "copy_on_select" => raw.copy_on_select = reader.boolean(owned, line, value),
            "right_click_paste" => raw.right_click_paste = reader.boolean(owned, line, value),
            "updates" => raw.updates = reader.text(owned, line, value),
            "font" => {
                if let Some(table) = reader.table(name, line, value) {
                    read_font(&mut reader, table, &mut raw);
                }
            }
            "window" => {
                if let Some(table) = reader.table(name, line, value) {
                    read_window(&mut reader, table, &mut raw);
                }
            }
            "cursor" => {
                if let Some(table) = reader.table(name, line, value) {
                    read_cursor(&mut reader, table, &mut raw);
                }
            }
            "keys" => {
                if let Some(table) = reader.table(name, line, value) {
                    read_keys(&mut reader, table, &mut raw);
                }
            }
            "macos" => {
                if let Some(table) = reader.table(name, line, value) {
                    read_macos(&mut reader, table, &mut raw);
                }
            }
            _ => reader.unknown(owned, line),
        }
    }
    let issues = reader
        .found
        .into_iter()
        .map(|found| {
            ConfigIssue::new(
                &found.key,
                format!("ligne {} : {}", found.line, found.message),
            )
        })
        .collect();
    Ok(ReadConfig {
        raw,
        issues,
        lines: reader.lines,
    })
}

fn read_font(reader: &mut Reader<'_>, table: &DeTable<'_>, raw: &mut RawConfig) {
    for (key, value) in table {
        let name: &str = key.get_ref();
        let line = reader.line(key);
        let path = format!("font.{name}");
        reader.lines.insert(path.clone(), line);
        let value = value.get_ref();
        match name {
            "family" => raw.font_family = reader.text(path, line, value),
            "size" => raw.font_size = reader.number(path, line, value),
            "gamma" => raw.font_gamma = reader.number(path, line, value),
            _ => reader.unknown(path, line),
        }
    }
}

fn read_window(reader: &mut Reader<'_>, table: &DeTable<'_>, raw: &mut RawConfig) {
    for (key, value) in table {
        let name: &str = key.get_ref();
        let line = reader.line(key);
        let path = format!("window.{name}");
        reader.lines.insert(path.clone(), line);
        match name {
            "padding" => raw.padding = reader.integer(path, line, value.get_ref()),
            _ => reader.unknown(path, line),
        }
    }
}

fn read_cursor(reader: &mut Reader<'_>, table: &DeTable<'_>, raw: &mut RawConfig) {
    for (key, value) in table {
        let name: &str = key.get_ref();
        let line = reader.line(key);
        let path = format!("cursor.{name}");
        reader.lines.insert(path.clone(), line);
        let value = value.get_ref();
        match name {
            "style" => raw.cursor_style = reader.text(path, line, value),
            "blink" => raw.cursor_blink = reader.boolean(path, line, value),
            _ => reader.unknown(path, line),
        }
    }
}

fn read_keys(reader: &mut Reader<'_>, table: &DeTable<'_>, raw: &mut RawConfig) {
    for (key, value) in table {
        let name: &str = key.get_ref();
        let line = reader.line(key);
        let path = format!("keys.{name}");
        // Rangée sous le nom sans blancs, celui que donnent les problèmes
        // de raccourcis (BindingIssue::action).
        reader.lines.insert(format!("keys.{}", name.trim()), line);
        let chords = reader.texts(path, line, value.get_ref(), "texte ou tableau de textes");
        if let Some(chords) = chords {
            raw.keys.push((name.to_string(), chords));
        }
    }
}

fn read_macos(reader: &mut Reader<'_>, table: &DeTable<'_>, raw: &mut RawConfig) {
    for (key, value) in table {
        let name: &str = key.get_ref();
        let line = reader.line(key);
        let path = format!("macos.{name}");
        reader.lines.insert(path.clone(), line);
        match name {
            "option_as_alt" => raw.option_as_alt = reader.text(path, line, value.get_ref()),
            _ => reader.unknown(path, line),
        }
    }
}

/// Lit le thème `themes/<stem>.toml` : le thème s'il a une couleur
/// utilisable, et ses problèmes (clé : le fichier ; message : la ligne, le
/// champ et la raison).
pub fn parse_theme(text: &str, stem: &str) -> (Option<Theme>, Vec<ConfigIssue>) {
    let file = format!("themes/{stem}.toml");
    let document = match parse_table(text) {
        Ok(document) => document,
        Err(error) => return (None, vec![ConfigIssue::new(&file, error.to_string())]),
    };
    let mut reader = Reader::new(text);
    let mut raw = RawTheme::default();
    for (key, value) in document.get_ref() {
        let name: &str = key.get_ref();
        let line = reader.line(key);
        reader.lines.insert(name.to_string(), line);
        let value = value.get_ref();
        let owned = name.to_string();
        match name {
            "name" => raw.name = reader.text(owned, line, value),
            "foreground" => raw.foreground = reader.text(owned, line, value),
            "background" => raw.background = reader.text(owned, line, value),
            "cursor" => raw.cursor = reader.text(owned, line, value),
            "selection" => raw.selection = reader.text(owned, line, value),
            "ansi" => raw.ansi = reader.texts(owned, line, value, "tableau de textes"),
            _ => reader.unknown(owned, line),
        }
    }
    let (theme, invalid) = Theme::from_raw(&raw, stem);
    let mut issues: Vec<ConfigIssue> = reader
        .found
        .into_iter()
        .map(|found| {
            ConfigIssue::new(
                &file,
                format!("ligne {} : {} : {}", found.line, found.key, found.message),
            )
        })
        .collect();
    issues.extend(invalid.into_iter().map(|issue| {
        let message = match reader.lines.get(&issue.key) {
            Some(line) => format!("ligne {line} : {issue}"),
            None => issue.to_string(),
        };
        ConfigIssue::new(&file, message)
    }));
    (theme, issues)
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::errors::ConfigError;
    use domain::color::Rgb;
    use domain::config::ConfigIssue;
    use rstest::rstest;

    fn messages(issues: &[ConfigIssue]) -> Vec<String> {
        issues.iter().map(ToString::to_string).collect()
    }

    const COMPLET: &str = r##"theme = "nuit"
shell = "pwsh"
scrollback = 5000
close_on_exit = "never"
copy_on_select = true
right_click_paste = false
updates = "off"

[font]
family = "Cascadia Code"
size = 14
gamma = 1.2

[keys]
scroll_to_top = "Ctrl+Home"
copy = ["Ctrl+Shift+C", "Ctrl+Insert"]
paste = "Ctrl+Shift+V"

[macos]
option_as_alt = "left"
"##;

    #[test]
    fn un_fichier_complet_est_lu_sans_probleme() {
        let read = parse_config(COMPLET).expect("lisible");
        assert!(read.issues.is_empty(), "{:?}", read.issues);
        let raw = read.raw;
        assert_eq!(raw.theme.as_deref(), Some("nuit"));
        assert_eq!(raw.shell.as_deref(), Some("pwsh"));
        assert_eq!(raw.scrollback, Some(5000));
        assert_eq!(raw.close_on_exit.as_deref(), Some("never"));
        assert_eq!(raw.copy_on_select, Some(true));
        assert_eq!(raw.right_click_paste, Some(false));
        assert_eq!(raw.updates.as_deref(), Some("off"));
        assert_eq!(raw.font_family.as_deref(), Some("Cascadia Code"));
        assert_eq!(raw.font_size, Some(14.0));
        assert_eq!(raw.font_gamma, Some(1.2));
        assert_eq!(raw.option_as_alt.as_deref(), Some("left"));
    }

    #[test]
    fn l_ordre_des_raccourcis_est_celui_du_fichier() {
        let read = parse_config(COMPLET).expect("lisible");
        let actions: Vec<&str> = read.raw.keys.iter().map(|(a, _)| a.as_str()).collect();
        // Pas l'ordre alphabétique (copy, paste, scroll_to_top).
        assert_eq!(actions, vec!["scroll_to_top", "copy", "paste"]);
        assert_eq!(
            read.raw.keys[1].1,
            vec!["Ctrl+Shift+C".to_string(), "Ctrl+Insert".to_string()]
        );
        assert_eq!(read.raw.keys[0].1, vec!["Ctrl+Home".to_string()]);
    }

    #[test]
    fn chaque_cle_lue_garde_sa_ligne() {
        let read = parse_config(COMPLET).expect("lisible");
        assert_eq!(read.lines.get("theme"), Some(&1));
        assert_eq!(read.lines.get("scrollback"), Some(&3));
        assert_eq!(read.lines.get("font.size"), Some(&11));
        assert_eq!(read.lines.get("font.gamma"), Some(&12));
        // Les raccourcis : la ligne de la table.
        assert_eq!(read.lines.get("keys"), Some(&14));
        // Et chaque entrée, pour situer un raccourci refusé.
        assert_eq!(read.lines.get("keys.scroll_to_top"), Some(&15));
        assert_eq!(read.lines.get("keys.paste"), Some(&17));
        assert_eq!(read.lines.get("macos.option_as_alt"), Some(&20));
    }

    #[test]
    fn une_cle_inconnue_est_signalee_avec_sa_ligne() {
        let read = parse_config("theme = \"nuit\"\nfonte = 3\n[font]\ncolour = \"red\"\n")
            .expect("lisible");
        assert_eq!(
            messages(&read.issues),
            vec![
                "fonte : ligne 2 : clé inconnue, ignorée",
                "font.colour : ligne 4 : clé inconnue, ignorée",
            ]
        );
        assert_eq!(read.raw.theme.as_deref(), Some("nuit"));
    }

    #[rstest]
    #[case(
        "[font]\nsize = \"grand\"\n",
        "font.size : ligne 2 : nombre attendu, texte trouvé, ignoré"
    )]
    #[case(
        "scrollback = 10.5\n",
        "scrollback : ligne 1 : entier attendu, nombre trouvé, ignoré"
    )]
    #[case(
        "copy_on_select = \"oui\"\n",
        "copy_on_select : ligne 1 : booléen attendu, texte trouvé, ignoré"
    )]
    #[case(
        "theme = 3\n",
        "theme : ligne 1 : texte attendu, entier trouvé, ignoré"
    )]
    #[case("font = 3\n", "font : ligne 1 : table attendu, entier trouvé, ignoré")]
    #[case(
        "\n[keys]\ncopy = 3\n",
        "keys.copy : ligne 3 : texte ou tableau de textes attendu, entier trouvé, ignoré"
    )]
    #[case(
        "[keys]\ncopy = [\"Ctrl+C\", 3]\n",
        "keys.copy : ligne 2 : texte ou tableau de textes attendu, tableau trouvé, ignoré"
    )]
    fn une_valeur_du_mauvais_type_est_signalee_avec_sa_ligne(
        #[case] text: &str,
        #[case] expected: &str,
    ) {
        let read = parse_config(text).expect("lisible");
        assert_eq!(messages(&read.issues), vec![expected]);
        assert_eq!(read.raw, domain::config::RawConfig::default());
    }

    #[rstest]
    #[case("[font]\nsize = 12\n", 12.0)]
    #[case("[font]\nsize = 12.5\n", 12.5)]
    #[case("[font]\nsize = 1_2\n", 12.0)]
    #[case("[font]\nsize = +inf\n", f64::INFINITY)]
    fn une_taille_entiere_ou_decimale_est_un_nombre(#[case] text: &str, #[case] expected: f64) {
        let read = parse_config(text).expect("lisible");
        assert!(read.issues.is_empty(), "{:?}", read.issues);
        assert_eq!(read.raw.font_size, Some(expected));
    }

    #[rstest]
    #[case("scrollback = 0x10\n", 16)]
    #[case("scrollback = -5\n", -5)]
    #[case("scrollback = 1_000\n", 1000)]
    fn un_entier_dans_toutes_ses_bases(#[case] text: &str, #[case] expected: i64) {
        let read = parse_config(text).expect("lisible");
        assert_eq!(read.raw.scrollback, Some(expected));
    }

    #[test]
    fn un_entier_trop_grand_est_signale() {
        let read = parse_config("scrollback = 99999999999999999999\n");
        // L'analyseur de toml peut le refuser lui-même ; sinon, un problème.
        match read {
            Err(ConfigError::Parse { line, .. }) => assert_eq!(line, 1),
            Ok(read) => {
                assert_eq!(read.raw.scrollback, None);
                assert_eq!(read.issues.len(), 1);
            }
            Err(other) => panic!("{other:?}"),
        }
    }

    #[test]
    fn un_toml_invalide_donne_sa_ligne() {
        let error = parse_config("theme = \"nuit\"\n\nfont = [\n").expect_err("illisible");
        match error {
            ConfigError::Parse { line, message } => {
                assert_eq!(line, 3);
                assert!(!message.is_empty());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn le_curseur_se_lit_dans_sa_section() {
        let read = parse_config("[cursor]\nstyle = \"bar\"\nblink = true\n").expect("lisible");
        assert!(read.issues.is_empty(), "{:?}", read.issues);
        assert_eq!(read.raw.cursor_style.as_deref(), Some("bar"));
        assert_eq!(read.raw.cursor_blink, Some(true));
        assert_eq!(read.lines.get("cursor.style"), Some(&2));
        assert_eq!(read.lines.get("cursor.blink"), Some(&3));
    }

    #[test]
    fn le_curseur_mal_ecrit_est_signale() {
        let read = parse_config("[cursor]\nblink = \"oui\"\nforme = \"bar\"\n").expect("lisible");
        assert_eq!(
            messages(&read.issues),
            vec![
                "cursor.blink : ligne 2 : booléen attendu, texte trouvé, ignoré",
                "cursor.forme : ligne 3 : clé inconnue, ignorée",
            ]
        );
        assert_eq!(read.raw.cursor_blink, None);
    }

    #[test]
    fn la_marge_se_lit_dans_la_section_window() {
        let read = parse_config("[window]\npadding = 12\n").expect("lisible");
        assert!(read.issues.is_empty(), "{:?}", read.issues);
        assert_eq!(read.raw.padding, Some(12));
        assert_eq!(read.lines.get("window.padding"), Some(&2));
        let read = parse_config("[window]\npadding = 1.5\n").expect("lisible");
        assert_eq!(
            messages(&read.issues),
            vec!["window.padding : ligne 2 : entier attendu, nombre trouvé, ignoré"]
        );
    }

    #[test]
    fn un_fichier_vide_ne_donne_rien() {
        let read = parse_config("").expect("lisible");
        assert_eq!(read.raw, domain::config::RawConfig::default());
        assert!(read.issues.is_empty());
    }

    const THEME: &str = r##"name = "Nuit"
foreground = "#ece7ff"
background = "#101010"
ansi = ["#000000", "#110000", "#001100", "#111100", "#000011", "#110011", "#001111", "#111111",
        "#222222", "#330000", "#003300", "#333300", "#000033", "#330033", "#003333", "#333333"]
"##;

    #[test]
    fn un_theme_est_lu() {
        let (theme, issues) = parse_theme(THEME, "nuit");
        assert!(issues.is_empty(), "{issues:?}");
        let theme = theme.expect("un thème");
        assert_eq!(theme.name, "Nuit");
        assert_eq!(theme.background, Rgb::hex(0x101010));
        assert_eq!(theme.ansi[15], Rgb::hex(0x333333));
    }

    #[test]
    fn les_problemes_d_un_theme_nomment_le_fichier_et_la_ligne() {
        let text = "name = \"Faux\"\nbackground = \"bleu\"\nteinte = 3\ncursor = 4\nforeground = \"#ffffff\"\n";
        let (theme, issues) = parse_theme(text, "faux");
        assert_eq!(theme.map(|t| t.name).as_deref(), Some("Faux"));
        assert_eq!(
            messages(&issues),
            vec![
                "themes/faux.toml : ligne 3 : teinte : clé inconnue, ignorée",
                "themes/faux.toml : ligne 4 : cursor : texte attendu, entier trouvé, ignoré",
                "themes/faux.toml : ligne 2 : background : « bleu » n'est pas une couleur (attendu : #rrggbb), celle du thème unicorns gardée",
            ]
        );
    }

    #[test]
    fn un_theme_illisible_n_en_donne_pas() {
        let (theme, issues) = parse_theme("name = \n", "casse");
        assert_eq!(theme, None);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].key, "themes/casse.toml");
        assert!(
            issues[0].message.starts_with("ligne 1 : "),
            "{:?}",
            issues[0]
        );
    }
}
