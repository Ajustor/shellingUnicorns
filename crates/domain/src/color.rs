//! Couleurs RVB, écrites « #rrggbb » dans la configuration et les thèmes.

use std::fmt;
use std::str::FromStr;

use thiserror::Error;

/// Une couleur opaque, 8 bits par canal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// `0xrrggbb` → `Rgb`. Les bits au-delà de 24 sont ignorés.
    pub const fn hex(value: u32) -> Self {
        Self {
            r: (value >> 16) as u8,
            g: (value >> 8) as u8,
            b: value as u8,
        }
    }
}

/// Un texte qui n'est pas de la forme `#rrggbb`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("« {0} » n'est pas une couleur (attendu : #rrggbb)")]
pub struct BadColor(pub String);

impl FromStr for Rgb {
    type Err = BadColor;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bad = || BadColor(text.to_string());
        let digits = text.trim().strip_prefix('#').ok_or_else(bad)?;
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
        u32::from_str_radix(digits, 16)
            .map(Self::hex)
            .map_err(|_| bad())
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("#5adcff", Rgb::hex(0x5adcff))]
    #[case("  #FFFFFF ", Rgb::hex(0xffffff))]
    #[case("#000000", Rgb { r: 0, g: 0, b: 0 })]
    fn une_couleur_est_lue(#[case] text: &str, #[case] expected: Rgb) {
        assert_eq!(text.parse::<Rgb>(), Ok(expected));
    }

    #[rstest]
    #[case("")]
    #[case("5adcff")]
    #[case("#5adcf")]
    #[case("#5adcffa")]
    #[case("#gg0000")]
    #[case("#+12345")]
    fn une_mauvaise_couleur_est_refusee(#[case] text: &str) {
        assert_eq!(text.parse::<Rgb>(), Err(BadColor(text.to_string())));
    }

    #[test]
    fn hex_decoupe_les_trois_canaux() {
        assert_eq!(
            Rgb::hex(0x123456),
            Rgb {
                r: 0x12,
                g: 0x34,
                b: 0x56
            }
        );
    }

    #[test]
    fn une_couleur_s_ecrit_comme_elle_se_lit() {
        let color = Rgb::hex(0x0b6e8c);
        assert_eq!(color.to_string(), "#0b6e8c");
        assert_eq!(color.to_string().parse::<Rgb>(), Ok(color));
    }

    #[test]
    fn le_message_d_erreur_cite_la_valeur() {
        assert_eq!(
            BadColor("bleu".into()).to_string(),
            "« bleu » n'est pas une couleur (attendu : #rrggbb)"
        );
    }
}
