//! Thèmes du terminal : avant-plan, fond, curseur, sélection, 16 couleurs ANSI.

use crate::color::Rgb;
use crate::config::ConfigIssue;

/// Un thème tel que lu dans un fichier `themes/<nom>.toml`, chaque valeur
/// facultative ; les couleurs en `#rrggbb`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawTheme {
    pub name: Option<String>,
    pub foreground: Option<String>,
    pub background: Option<String>,
    pub cursor: Option<String>,
    pub selection: Option<String>,
    /// Les 16 couleurs ANSI, dans l'ordre de [`Theme::ansi`].
    pub ansi: Option<Vec<String>>,
}

/// Les couleurs d'un terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
    /// Noir, rouge, vert, jaune, bleu, magenta, cyan, blanc, puis leurs
    /// versions claires.
    pub ansi: [Rgb; 16],
}

impl Theme {
    pub const DEFAULT_NAME: &'static str = "unicorns";

    /// Le thème de la suite : fond nuit, texte lavande, accents cyan et violet.
    pub fn unicorns() -> Self {
        Self {
            name: Self::DEFAULT_NAME.to_string(),
            foreground: Rgb::hex(0xece7ff),
            background: Rgb::hex(0x171126),
            cursor: Rgb::hex(0x5adcff),
            selection: Rgb::hex(0x3a2c63),
            ansi: [
                0x2f2350, 0xf28b82, 0x81c995, 0xfdd663, 0x8ab4f8, 0xc4b5ff, 0x5adcff, 0xb9b0d8,
                0x6f60a0, 0xff9e97, 0x9be3ad, 0xffe48a, 0xa8c7ff, 0xddd2ff, 0x8ce8ff, 0xece7ff,
            ]
            .map(Rgb::hex),
        }
    }

    /// Le thème d'un fichier : chaque couleur absente ou fausse est celle du
    /// thème Unicorns (une fausse est signalée, clé = son champ) ; sans nom,
    /// celui du fichier (`file_stem`). `None` si le fichier n'a aucune
    /// couleur utilisable (problème de clé `theme`).
    pub fn from_raw(raw: &RawTheme, file_stem: &str) -> (Option<Self>, Vec<ConfigIssue>) {
        let base = Self::unicorns();
        let mut issues = Vec::new();
        let mut usable = false;
        let mut color = |key: &str, text: &Option<String>, default: Rgb| match text {
            None => default,
            Some(text) => match text.parse::<Rgb>() {
                Ok(rgb) => {
                    usable = true;
                    rgb
                }
                Err(error) => {
                    issues.push(ConfigIssue::new(
                        key,
                        format!("{error}, celle du thème {} gardée", Self::DEFAULT_NAME),
                    ));
                    default
                }
            },
        };
        let foreground = color("foreground", &raw.foreground, base.foreground);
        let background = color("background", &raw.background, base.background);
        let cursor = color("cursor", &raw.cursor, base.cursor);
        let selection = color("selection", &raw.selection, base.selection);
        let mut ansi = base.ansi;
        match &raw.ansi {
            None => {}
            Some(list) if list.len() != ansi.len() => issues.push(ConfigIssue::new(
                "ansi",
                format!(
                    "{} couleurs attendues, {} données ; celles du thème {} gardées",
                    ansi.len(),
                    list.len(),
                    Self::DEFAULT_NAME
                ),
            )),
            Some(list) => {
                for (index, (slot, text)) in ansi.iter_mut().zip(list).enumerate() {
                    match text.parse::<Rgb>() {
                        Ok(rgb) => {
                            usable = true;
                            *slot = rgb;
                        }
                        Err(error) => issues.push(ConfigIssue::new(
                            "ansi",
                            format!(
                                "couleur {} : {error}, celle du thème {} gardée",
                                index + 1,
                                Self::DEFAULT_NAME
                            ),
                        )),
                    }
                }
            }
        }
        if !usable {
            issues.push(ConfigIssue::new(
                "theme",
                format!("aucune couleur utilisable, thème « {file_stem} » ignoré"),
            ));
            return (None, issues);
        }
        let name = raw
            .name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(file_stem)
            .to_string();
        let theme = Self {
            name,
            foreground,
            background,
            cursor,
            selection,
            ansi,
        };
        (Some(theme), issues)
    }

    /// La couleur indexée `index` (OSC 4, SGR 38;5) : les 16 du thème,
    /// puis le cube 6×6×6 et les gris de xterm.
    pub fn indexed(&self, index: u8) -> Rgb {
        const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
        match index {
            0..=15 => self.ansi[usize::from(index)],
            16..=231 => {
                let n = usize::from(index - 16);
                Rgb {
                    r: LEVELS[n / 36],
                    g: LEVELS[(n / 6) % 6],
                    b: LEVELS[n % 6],
                }
            }
            232..=255 => {
                let level = 8 + 10 * (index - 232);
                Rgb {
                    r: level,
                    g: level,
                    b: level,
                }
            }
        }
    }

    /// Un thème intégré à l'app, par son nom (casse et espaces ignorés).
    pub fn builtin(name: &str) -> Option<Self> {
        same_name(name, Self::DEFAULT_NAME).then(Self::unicorns)
    }

    /// Le thème nommé `name` (casse et espaces autour ignorés) : un intégré
    /// d'abord, sinon un de `extra` (les thèmes en fichiers TOML, lus par
    /// l'infrastructure au jalon 4).
    pub fn find(name: &str, extra: &[Theme]) -> Option<Self> {
        Self::builtin(name).or_else(|| {
            extra
                .iter()
                .find(|theme| same_name(name, &theme.name))
                .cloned()
        })
    }
}

/// Deux noms de thème égaux, casse et espaces autour ignorés.
fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    /// Luminance relative WCAG 2.
    fn luminance(c: Rgb) -> f64 {
        let linear = |v: u8| {
            let s = f64::from(v) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }

    fn contrast(a: Rgb, b: Rgb) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn le_texte_se_lit_tres_bien_sur_le_fond() {
        let t = Theme::unicorns();
        assert!(contrast(t.foreground, t.background) >= 7.0);
        assert!(contrast(t.foreground, t.selection) >= 4.5);
        assert!(contrast(t.cursor, t.background) >= 4.5);
    }

    #[test]
    fn les_couleurs_ansi_se_lisent_sur_le_fond() {
        let t = Theme::unicorns();
        for (index, color) in t.ansi.iter().enumerate() {
            if index == 0 || index == 8 {
                continue;
            }
            let ratio = contrast(*color, t.background);
            assert!(
                ratio >= 4.5,
                "ANSI {index} ({color}) : contraste {ratio:.2}"
            );
        }
    }

    #[test]
    fn les_seize_couleurs_ansi_sont_distinctes() {
        let ansi = Theme::unicorns().ansi;
        for (i, a) in ansi.iter().enumerate() {
            for b in &ansi[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[rstest]
    #[case("unicorns")]
    #[case("Unicorns")]
    #[case(" UNICORNS ")]
    fn le_theme_unicorns_se_trouve_par_son_nom(#[case] name: &str) {
        assert_eq!(Theme::builtin(name), Some(Theme::unicorns()));
    }

    #[test]
    fn un_theme_inconnu_n_existe_pas() {
        assert_eq!(Theme::builtin("solarized"), None);
    }

    #[test]
    fn le_noir_clair_se_lit_sur_le_fond_sans_rattraper_le_blanc() {
        // ANSI 8 sert aux suggestions de fish et zsh : il doit se lire.
        let t = Theme::unicorns();
        let ratio = contrast(t.ansi[8], t.background);
        assert!(
            ratio >= 3.0,
            "ANSI 8 ({}) : contraste {ratio:.2}",
            t.ansi[8]
        );
        assert!(luminance(t.ansi[8]) < luminance(t.ansi[7]));
    }

    fn theme_nomme(name: &str) -> Theme {
        Theme {
            name: name.to_string(),
            ..Theme::unicorns()
        }
    }

    #[rstest]
    #[case("Solarized", Some("Solarized"))]
    #[case(" solarized ", Some("Solarized"))]
    #[case("unicorns", Some("unicorns"))]
    #[case("dracula", None)]
    fn un_theme_se_trouve_parmi_les_integres_puis_les_autres(
        #[case] name: &str,
        #[case] expected: Option<&str>,
    ) {
        let extra = [theme_nomme("Solarized")];
        let found = Theme::find(name, &extra).map(|t| t.name);
        assert_eq!(found.as_deref(), expected);
    }

    #[test]
    fn un_theme_integre_passe_avant_un_fichier_du_meme_nom() {
        let mut copie = theme_nomme("Unicorns");
        copie.background = Rgb::hex(0x000000);
        assert_eq!(Theme::find("unicorns", &[copie]), Some(Theme::unicorns()));
    }

    #[test]
    fn le_theme_unicorns_porte_le_nom_par_defaut() {
        assert_eq!(Theme::unicorns().name, Theme::DEFAULT_NAME);
    }

    const NUIT_ANSI: [&str; 16] = [
        "#000000", "#110000", "#001100", "#111100", "#000011", "#110011", "#001111", "#111111",
        "#222222", "#330000", "#003300", "#333300", "#000033", "#330033", "#003333", "#333333",
    ];

    fn raw_complet() -> RawTheme {
        RawTheme {
            name: Some("Nuit".into()),
            foreground: Some("#ece7ff".into()),
            background: Some("#101010".into()),
            cursor: Some("#5adcff".into()),
            selection: Some("#3a2c63".into()),
            ansi: Some(NUIT_ANSI.iter().map(|c| c.to_string()).collect()),
        }
    }

    fn keys_of(issues: &[ConfigIssue]) -> Vec<&str> {
        issues.iter().map(|i| i.key.as_str()).collect()
    }

    #[test]
    fn un_theme_complet_est_lu() {
        let (theme, issues) = Theme::from_raw(&raw_complet(), "nuit");
        assert!(issues.is_empty(), "{issues:?}");
        let theme = theme.expect("un thème");
        assert_eq!(theme.name, "Nuit");
        assert_eq!(theme.background, Rgb::hex(0x101010));
        assert_eq!(theme.foreground, Rgb::hex(0xece7ff));
        assert_eq!(theme.ansi[1], Rgb::hex(0x110000));
        assert_eq!(theme.ansi[15], Rgb::hex(0x333333));
    }

    #[test]
    fn une_couleur_fausse_prend_celle_du_theme_unicorns() {
        let mut raw = raw_complet();
        raw.background = Some("bleu".into());
        if let Some(ansi) = raw.ansi.as_mut() {
            ansi[3] = "#12345".into();
        }
        let (theme, issues) = Theme::from_raw(&raw, "nuit");
        let theme = theme.expect("un thème");
        assert_eq!(theme.background, Theme::unicorns().background);
        assert_eq!(theme.ansi[3], Theme::unicorns().ansi[3]);
        assert_eq!(theme.ansi[2], Rgb::hex(0x001100));
        assert_eq!(keys_of(&issues), vec!["background", "ansi"]);
        assert_eq!(
            issues[1].to_string(),
            "ansi : couleur 4 : « #12345 » n'est pas une couleur (attendu : #rrggbb), celle du thème unicorns gardée"
        );
    }

    #[test]
    fn quinze_couleurs_ansi_ne_suffisent_pas() {
        let mut raw = raw_complet();
        if let Some(ansi) = raw.ansi.as_mut() {
            ansi.pop();
        }
        let (theme, issues) = Theme::from_raw(&raw, "nuit");
        let theme = theme.expect("un thème");
        assert_eq!(theme.ansi, Theme::unicorns().ansi);
        assert_eq!(theme.background, Rgb::hex(0x101010));
        assert_eq!(
            issues.iter().map(ToString::to_string).collect::<Vec<_>>(),
            vec!["ansi : 16 couleurs attendues, 15 données ; celles du thème unicorns gardées"]
        );
    }

    #[rstest]
    #[case(None)]
    #[case(Some(""))]
    #[case(Some("  "))]
    fn sans_nom_le_theme_prend_celui_du_fichier(#[case] name: Option<&str>) {
        let raw = RawTheme {
            name: name.map(str::to_string),
            ..raw_complet()
        };
        let (theme, issues) = Theme::from_raw(&raw, "nuit");
        assert!(issues.is_empty());
        assert_eq!(theme.map(|t| t.name).as_deref(), Some("nuit"));
    }

    #[test]
    fn les_couleurs_absentes_sont_celles_du_theme_unicorns() {
        let raw = RawTheme {
            background: Some("#000000".into()),
            ..RawTheme::default()
        };
        let (theme, issues) = Theme::from_raw(&raw, "noir");
        assert!(issues.is_empty());
        assert_eq!(
            theme,
            Some(Theme {
                name: "noir".into(),
                background: Rgb::hex(0),
                ..Theme::unicorns()
            })
        );
    }

    #[rstest]
    #[case(RawTheme::default())]
    #[case(RawTheme { name: Some("Vide".into()), ..RawTheme::default() })]
    #[case(RawTheme { foreground: Some("rouge".into()), ..RawTheme::default() })]
    fn un_fichier_sans_couleur_utilisable_ne_donne_pas_de_theme(#[case] raw: RawTheme) {
        let (theme, issues) = Theme::from_raw(&raw, "vide");
        assert_eq!(theme, None);
        assert!(keys_of(&issues).contains(&"theme"), "{issues:?}");
    }

    #[rstest]
    #[case(1, 0xf28b82)]
    #[case(15, 0xece7ff)]
    #[case(16, 0x000000)]
    #[case(21, 0x0000ff)]
    #[case(196, 0xff0000)]
    #[case(231, 0xffffff)]
    #[case(232, 0x080808)]
    #[case(255, 0xeeeeee)]
    fn les_256_couleurs_indexees(#[case] index: u8, #[case] expected: u32) {
        assert_eq!(Theme::unicorns().indexed(index), Rgb::hex(expected));
    }
}
