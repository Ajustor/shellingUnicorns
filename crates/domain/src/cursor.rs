//! Le curseur réglé dans config.toml : celui des programmes qui n'en
//! demandent pas (DECSCUSR absent, ou 0).

use std::str::FromStr;

use thiserror::Error;

/// La forme du curseur par défaut (`cursor.style`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorStyle {
    #[default]
    Block,
    Bar,
    Underline,
}

/// Une valeur de `cursor.style` qui n'existe pas.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("« {0} » inconnu (attendu : block, bar ou underline)")]
pub struct BadCursorStyle(pub String);

impl FromStr for CursorStyle {
    type Err = BadCursorStyle;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim().to_ascii_lowercase().as_str() {
            "block" => Ok(Self::Block),
            "bar" => Ok(Self::Bar),
            "underline" => Ok(Self::Underline),
            _ => Err(BadCursorStyle(text.trim().to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("block", CursorStyle::Block)]
    #[case("bar", CursorStyle::Bar)]
    #[case("underline", CursorStyle::Underline)]
    #[case(" Bar ", CursorStyle::Bar)]
    #[case("UNDERLINE", CursorStyle::Underline)]
    fn les_formes_du_curseur_se_lisent(#[case] text: &str, #[case] expected: CursorStyle) {
        assert_eq!(text.parse(), Ok(expected));
    }

    #[test]
    fn une_forme_inconnue_est_refusee_avec_les_attendues() {
        let error = " carré ".parse::<CursorStyle>().expect_err("inconnue");
        assert_eq!(
            error.to_string(),
            "« carré » inconnu (attendu : block, bar ou underline)"
        );
    }
}
