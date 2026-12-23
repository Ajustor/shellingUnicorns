//! Propriétés Unicode dont le rendu et la découverte des polices ont besoin.

/// La zone privée d'Unicode (U+E000–U+F8FF et les plans 15 et 16) : les
/// icônes des Nerd Fonts.
pub fn private_use(ch: char) -> bool {
    matches!(ch, '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..)
}

/// Les cellules qu'occupe `ch` dans la grille : 2 pour les caractères
/// larges d'Asie de l'Est et les emoji, 1 sinon (pour le texte en
/// composition de l'IME ; la grille, elle, vient d'alacritty).
pub fn cell_width(ch: char) -> u8 {
    let wide = matches!(
        ch,
        '\u{1100}'..='\u{115F}'     // Jamo du hangeul (initiales)
            | '\u{2E80}'..='\u{303E}' // radicaux et ponctuation CJK
            | '\u{3041}'..='\u{33FF}' // kana, bopomofo, compatibilité
            | '\u{3400}'..='\u{4DBF}' // idéogrammes, extension A
            | '\u{4E00}'..='\u{9FFF}' // idéogrammes unifiés
            | '\u{A000}'..='\u{A4CF}' // yi
            | '\u{AC00}'..='\u{D7A3}' // syllabes hangeul
            | '\u{F900}'..='\u{FAFF}' // idéogrammes de compatibilité
            | '\u{FE30}'..='\u{FE4F}' // formes de compatibilité CJK
            | '\u{FF00}'..='\u{FF60}' // pleine chasse
            | '\u{FFE0}'..='\u{FFE6}'
            | '\u{1F300}'..='\u{1F64F}' // emoji
            | '\u{1F900}'..='\u{1F9FF}'
            | '\u{20000}'..='\u{3FFFD}' // idéogrammes, plans 2 et 3
    );
    if wide {
        2
    } else {
        1
    }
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

    #[rstest]
    #[case('a', 1)]
    #[case('é', 1)]
    #[case('─', 1)]
    #[case('漢', 2)]
    #[case('に', 2)]
    #[case('ホ', 2)]
    #[case('한', 2)]
    #[case('Ａ', 2)]
    #[case('。', 2)]
    #[case('🦄', 2)]
    #[case('\u{20000}', 2)]
    #[case('ｱ', 1)]
    fn la_largeur_d_un_caractere(#[case] ch: char, #[case] expected: u8) {
        assert_eq!(cell_width(ch), expected);
    }
}
