//! Thèmes du terminal : avant-plan, fond, curseur, sélection, 16 couleurs ANSI.

use crate::color::Rgb;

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
}
