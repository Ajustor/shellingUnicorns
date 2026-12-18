//! Encodage des touches en octets pour le shell (conventions xterm).

use crate::keys::{Key, Mods, NamedKey};

/// Une touche pressée, telle que la présentation la reçoit : la touche sans
/// modificateur, les modificateurs, et le texte produit par le clavier
/// (avec Maj, AltGr, touches mortes) s'il y en a un.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyInput {
    pub key: Key,
    pub mods: Mods,
    pub text: Option<String>,
}

/// Les modes du terminal qui changent l'encodage des touches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TermModes {
    /// DECCKM : flèches, Début et Fin en `ESC O X`.
    pub app_cursor: bool,
}

const ESC: u8 = 0x1b;

/// Les octets à envoyer au shell pour `input`, ou `None` si la touche n'en
/// produit pas (touche logo, F13 et au-delà, texte vide).
pub fn encode_key(input: &KeyInput, modes: TermModes) -> Option<Vec<u8>> {
    if input.mods.logo {
        return None;
    }
    match input.key {
        Key::Named(key) => encode_named(key, input.mods, modes),
        Key::Char(c) => encode_char(c, input.mods, input.text.as_deref()),
    }
}

/// Le paramètre xterm des modificateurs, ou `None` sans modificateur.
fn modifier_param(mods: Mods) -> Option<u8> {
    let m = 1 + u8::from(mods.shift) + 2 * u8::from(mods.alt) + 4 * u8::from(mods.ctrl);
    (m > 1).then_some(m)
}

fn with_alt(mods: Mods, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 1);
    if mods.alt {
        out.push(ESC);
    }
    out.extend_from_slice(bytes);
    out
}

/// `ESC [ 1 ; m X`, ou `ESC <intro> X` sans modificateur.
fn letter(final_byte: u8, mods: Mods, intro: u8) -> Vec<u8> {
    match modifier_param(mods) {
        Some(m) => format!("\x1b[1;{m}{}", char::from(final_byte)).into_bytes(),
        None => vec![ESC, intro, final_byte],
    }
}

/// `ESC [ n ~`, ou `ESC [ n ; m ~` avec modificateurs.
fn tilde(n: u8, mods: Mods) -> Vec<u8> {
    match modifier_param(mods) {
        Some(m) => format!("\x1b[{n};{m}~").into_bytes(),
        None => format!("\x1b[{n}~").into_bytes(),
    }
}

fn encode_named(key: NamedKey, mods: Mods, modes: TermModes) -> Option<Vec<u8>> {
    let cursor_intro = if modes.app_cursor { b'O' } else { b'[' };
    let bytes = match key {
        NamedKey::Up => letter(b'A', mods, cursor_intro),
        NamedKey::Down => letter(b'B', mods, cursor_intro),
        NamedKey::Right => letter(b'C', mods, cursor_intro),
        NamedKey::Left => letter(b'D', mods, cursor_intro),
        NamedKey::Home => letter(b'H', mods, cursor_intro),
        NamedKey::End => letter(b'F', mods, cursor_intro),
        NamedKey::Insert => tilde(2, mods),
        NamedKey::Delete => tilde(3, mods),
        NamedKey::PageUp => tilde(5, mods),
        NamedKey::PageDown => tilde(6, mods),
        NamedKey::F(n @ 1..=4) => letter(b'P' + (n - 1), mods, b'O'),
        NamedKey::F(n @ 5..=12) => {
            const CODES: [u8; 8] = [15, 17, 18, 19, 20, 21, 23, 24];
            tilde(CODES[usize::from(n - 5)], mods)
        }
        NamedKey::F(_) => return None,
        NamedKey::Enter => with_alt(mods, b"\r"),
        NamedKey::Tab if mods.shift => b"\x1b[Z".to_vec(),
        NamedKey::Tab => with_alt(mods, b"\t"),
        NamedKey::Escape => with_alt(mods, &[ESC]),
        NamedKey::Backspace if mods.ctrl => with_alt(mods, &[0x08]),
        NamedKey::Backspace => with_alt(mods, &[0x7f]),
        NamedKey::Space if mods.ctrl => with_alt(mods, &[0x00]),
        NamedKey::Space => with_alt(mods, b" "),
    };
    Some(bytes)
}

/// L'octet de contrôle de Ctrl+`c`, s'il y en a un.
fn control_byte(c: char) -> Option<u8> {
    match c {
        'a'..='z' | 'A'..='Z' => Some((c.to_ascii_lowercase() as u8) & 0x1f),
        '@' | '2' | ' ' => Some(0x00),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '-' | '7' | '/' => Some(0x1f),
        '?' | '8' => Some(0x7f),
        _ => None,
    }
}

fn encode_char(c: char, mods: Mods, text: Option<&str>) -> Option<Vec<u8>> {
    let printable = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control));
    // AltGr (Ctrl+Alt sous Windows) produit un caractère : on l'envoie tel quel.
    if mods.ctrl && mods.alt {
        if let Some(t) = printable.filter(|t| !t.eq_ignore_ascii_case(&c.to_string())) {
            return Some(t.as_bytes().to_vec());
        }
    }
    if mods.ctrl {
        if let Some(byte) = control_byte(c) {
            return Some(with_alt(mods, &[byte]));
        }
    }
    let text = match text {
        Some(t) => t.to_string(),
        None => c.to_string(),
    };
    if text.is_empty() {
        return None;
    }
    Some(with_alt(mods, text.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{Key, Mods, NamedKey};
    use rstest::rstest;

    const ALT: Mods = Mods {
        alt: true,
        ..Mods::NONE
    };
    const CTRL_ALT: Mods = Mods {
        ctrl: true,
        alt: true,
        ..Mods::NONE
    };
    const NORMAL: TermModes = TermModes { app_cursor: false };
    const APP: TermModes = TermModes { app_cursor: true };

    fn named(key: NamedKey, mods: Mods) -> KeyInput {
        KeyInput {
            key: Key::Named(key),
            mods,
            text: None,
        }
    }

    fn ch(c: char, mods: Mods, text: Option<&str>) -> KeyInput {
        KeyInput {
            key: Key::Char(c),
            mods,
            text: text.map(str::to_string),
        }
    }

    fn enc(input: KeyInput, modes: TermModes) -> Option<Vec<u8>> {
        encode_key(&input, modes)
    }

    #[rstest]
    #[case(NamedKey::Up, Mods::NONE, NORMAL, "\x1b[A")]
    #[case(NamedKey::Down, Mods::NONE, NORMAL, "\x1b[B")]
    #[case(NamedKey::Right, Mods::NONE, NORMAL, "\x1b[C")]
    #[case(NamedKey::Left, Mods::NONE, NORMAL, "\x1b[D")]
    #[case(NamedKey::Home, Mods::NONE, NORMAL, "\x1b[H")]
    #[case(NamedKey::End, Mods::NONE, NORMAL, "\x1b[F")]
    #[case(NamedKey::Up, Mods::NONE, APP, "\x1bOA")]
    #[case(NamedKey::Home, Mods::NONE, APP, "\x1bOH")]
    #[case(NamedKey::Up, Mods::SHIFT, APP, "\x1b[1;2A")]
    #[case(NamedKey::Right, Mods::CTRL, NORMAL, "\x1b[1;5C")]
    #[case(NamedKey::Left, ALT, NORMAL, "\x1b[1;3D")]
    #[case(NamedKey::Insert, Mods::NONE, NORMAL, "\x1b[2~")]
    #[case(NamedKey::Delete, Mods::NONE, NORMAL, "\x1b[3~")]
    #[case(NamedKey::PageUp, Mods::NONE, NORMAL, "\x1b[5~")]
    #[case(NamedKey::PageDown, Mods::CTRL, NORMAL, "\x1b[6;5~")]
    #[case(NamedKey::F(1), Mods::NONE, NORMAL, "\x1bOP")]
    #[case(NamedKey::F(4), Mods::NONE, NORMAL, "\x1bOS")]
    #[case(NamedKey::F(1), Mods::SHIFT, NORMAL, "\x1b[1;2P")]
    #[case(NamedKey::F(5), Mods::NONE, NORMAL, "\x1b[15~")]
    #[case(NamedKey::F(6), Mods::NONE, NORMAL, "\x1b[17~")]
    #[case(NamedKey::F(11), Mods::NONE, NORMAL, "\x1b[23~")]
    #[case(NamedKey::F(12), Mods::CTRL_SHIFT, NORMAL, "\x1b[24;6~")]
    #[case(NamedKey::Enter, Mods::NONE, NORMAL, "\r")]
    #[case(NamedKey::Enter, ALT, NORMAL, "\x1b\r")]
    #[case(NamedKey::Tab, Mods::NONE, NORMAL, "\t")]
    #[case(NamedKey::Tab, Mods::SHIFT, NORMAL, "\x1b[Z")]
    #[case(NamedKey::Escape, Mods::NONE, NORMAL, "\x1b")]
    #[case(NamedKey::Backspace, Mods::NONE, NORMAL, "\x7f")]
    #[case(NamedKey::Backspace, Mods::CTRL, NORMAL, "\x08")]
    #[case(NamedKey::Backspace, ALT, NORMAL, "\x1b\x7f")]
    #[case(NamedKey::Space, Mods::NONE, NORMAL, " ")]
    #[case(NamedKey::Space, Mods::CTRL, NORMAL, "\x00")]
    fn les_touches_nommees(
        #[case] key: NamedKey,
        #[case] mods: Mods,
        #[case] modes: TermModes,
        #[case] expected: &str,
    ) {
        assert_eq!(
            enc(named(key, mods), modes),
            Some(expected.as_bytes().to_vec())
        );
    }

    #[rstest]
    #[case('c', Mods::CTRL, Some("c"), "\x03")]
    #[case('a', Mods::CTRL_SHIFT, Some("A"), "\x01")]
    #[case('z', Mods::CTRL, None, "\x1a")]
    #[case('@', Mods::CTRL, None, "\x00")]
    #[case('[', Mods::CTRL, None, "\x1b")]
    #[case('\\', Mods::CTRL, None, "\x1c")]
    #[case(']', Mods::CTRL, None, "\x1d")]
    #[case('6', Mods::CTRL, None, "\x1e")]
    #[case('-', Mods::CTRL, None, "\x1f")]
    #[case('?', Mods::CTRL, None, "\x7f")]
    #[case('x', ALT, Some("x"), "\x1bx")]
    #[case('c', CTRL_ALT, None, "\x1b\x03")]
    #[case('a', Mods::NONE, Some("a"), "a")]
    #[case('a', Mods::SHIFT, Some("A"), "A")]
    #[case('é', Mods::NONE, Some("é"), "é")]
    #[case('e', CTRL_ALT, Some("€"), "€")]
    #[case('2', CTRL_ALT, Some("~"), "~")]
    #[case('q', Mods::NONE, None, "q")]
    fn les_caracteres(
        #[case] c: char,
        #[case] mods: Mods,
        #[case] text: Option<&str>,
        #[case] expected: &str,
    ) {
        assert_eq!(
            enc(ch(c, mods, text), NORMAL),
            Some(expected.as_bytes().to_vec())
        );
    }

    #[test]
    fn la_touche_logo_n_est_jamais_envoyee() {
        assert_eq!(enc(ch('c', Mods::LOGO, Some("c")), NORMAL), None);
        assert_eq!(enc(named(NamedKey::Up, Mods::LOGO), NORMAL), None);
    }

    #[test]
    fn au_dela_de_f12_rien_n_est_envoye() {
        assert_eq!(enc(named(NamedKey::F(13), Mods::NONE), NORMAL), None);
    }

    #[test]
    fn un_texte_vide_n_envoie_rien() {
        assert_eq!(enc(ch('a', Mods::NONE, Some("")), NORMAL), None);
    }
}
