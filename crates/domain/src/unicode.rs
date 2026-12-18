//! Propriétés Unicode dont le rendu et la découverte des polices ont besoin.

/// La zone privée d'Unicode (U+E000–U+F8FF et les plans 15 et 16) : les
/// icônes des Nerd Fonts.
pub fn private_use(ch: char) -> bool {
    matches!(ch, '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case('\u{E000}', true)]
    #[case('\u{E0A0}', true)]
    #[case('\u{F8FF}', true)]
    #[case('\u{F0000}', true)]
    #[case('\u{10FFFD}', true)]
    #[case('\u{D7FF}', false)]
    #[case('\u{F900}', false)]
    #[case('A', false)]
    #[case('漢', false)]
    #[case('🦄', false)]
    fn la_zone_privee(#[case] ch: char, #[case] expected: bool) {
        assert_eq!(private_use(ch), expected);
    }
}
