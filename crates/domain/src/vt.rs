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
    /// Ctrl+Alt peut venir d'AltGr (Windows) : un texte produit avec
    /// Ctrl+Alt est alors envoyé seul. Faux ailleurs : Ctrl+Alt reste
    /// Ctrl+Alt (macOS, où Ctrl+Option compose aussi un texte).
    pub altgr: bool,
    /// La touche est sur le pavé numérique (chiffres, opérateurs, Entrée) :
    /// en mode application (DECKPAM), elle a ses propres séquences.
    pub keypad: bool,
}

/// Ce que le programme veut savoir de la souris (xterm 1000, 1002, 1003).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MouseTracking {
    #[default]
    Off,
    /// 1000 : appuis, relâchés et molette.
    Click,
    /// 1002 : en plus, les mouvements bouton tenu.
    Drag,
    /// 1003 : tous les mouvements.
    Motion,
}

/// Les modes du terminal qui changent ce qu'on lui envoie (touches,
/// souris, collage, focus) et ce que fait la molette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TermModes {
    /// DECCKM : flèches, Début et Fin en `ESC O X`.
    pub app_cursor: bool,
    /// DECKPAM : pavé numérique application.
    pub app_keypad: bool,
    pub mouse: MouseTracking,
    /// 1006 : coordonnées de la souris en SGR.
    pub sgr_mouse: bool,
    /// 1005 : coordonnées de la souris en UTF-8.
    pub utf8_mouse: bool,
    /// 2004 : collage encadré.
    pub bracketed_paste: bool,
    /// 1004 : entrée et sortie du focus rapportées.
    pub focus_events: bool,
    /// L'écran alternatif est affiché (vim, less, htop).
    pub alt_screen: bool,
    /// 1007 : sur l'écran alternatif, la molette devient des flèches.
    pub alternate_scroll: bool,
    /// LNM (`ESC [ 20 h`) : Entrée envoie CR LF.
    pub line_feed: bool,
}

impl TermModes {
    /// Aucun mode actif (le défaut, utilisable dans une constante).
    pub const OFF: Self = Self {
        app_cursor: false,
        app_keypad: false,
        mouse: MouseTracking::Off,
        sgr_mouse: false,
        utf8_mouse: false,
        bracketed_paste: false,
        focus_events: false,
        alt_screen: false,
        alternate_scroll: false,
        line_feed: false,
    };
}

/// Un bouton de la souris.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

/// Ce que fait la souris.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseAction {
    Press(MouseButton),
    Release(MouseButton),
    /// Le pointeur change de cellule, un bouton tenu ou non.
    Move {
        held: Option<MouseButton>,
    },
    WheelUp,
    WheelDown,
}

/// Un événement de la souris pour l'application, en cellule de la vue
/// (à partir de 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseInput {
    pub action: MouseAction,
    pub row: u16,
    pub col: u16,
    pub mods: Mods,
}

/// Ce que fait la molette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelRoute {
    /// Rapportée à l'application (souris suivie).
    Report,
    /// Des flèches haut/bas (écran alternatif avec le mode 1007).
    Arrows,
    /// Défilement de l'historique.
    Scroll,
}

const ESC: u8 = 0x1b;

/// Les octets à envoyer au shell pour `input`, ou `None` si la touche n'en
/// produit pas (touche logo, F25 et au-delà, texte vide).
pub fn encode_key(input: &KeyInput, modes: TermModes) -> Option<Vec<u8>> {
    if input.mods.logo {
        return None;
    }
    if input.keypad && modes.app_keypad && !input.mods.ctrl && !input.mods.alt {
        if let Some(final_byte) = keypad_final(input.key) {
            return Some(vec![ESC, b'O', final_byte]);
        }
    }
    match input.key {
        Key::Named(key) => encode_named(key, input.mods, modes),
        Key::Char(c) => encode_char(c, input.mods, input.text.as_deref(), input.altgr),
    }
}

/// La lettre finale d'une touche du pavé numérique en mode application
/// (`ESC O <lettre>`, xterm).
fn keypad_final(key: Key) -> Option<u8> {
    let final_byte = match key {
        Key::Char(c @ '0'..='9') => b'p' + (c as u8 - b'0'),
        Key::Char('.') => b'n',
        Key::Char(',') => b'l',
        Key::Char('+') => b'k',
        Key::Char('-') => b'm',
        Key::Char('*') => b'j',
        Key::Char('/') => b'o',
        Key::Char('=') => b'X',
        Key::Named(NamedKey::Enter) => b'M',
        _ => return None,
    };
    Some(final_byte)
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
        // F13 à F24 : F1 à F12 avec Maj (xterm, `modifyFunctionKeys`).
        NamedKey::F(n @ 13..=24) => {
            let shifted = Mods {
                shift: true,
                ..mods
            };
            return encode_named(NamedKey::F(n - 12), shifted, modes);
        }
        NamedKey::F(_) => return None,
        NamedKey::Enter if modes.line_feed => with_alt(mods, b"\r\n"),
        NamedKey::Enter => with_alt(mods, b"\r"),
        NamedKey::Tab if mods.shift => with_alt(mods, b"\x1b[Z"),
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

fn encode_char(c: char, mods: Mods, text: Option<&str>, altgr: bool) -> Option<Vec<u8>> {
    let printable = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control));
    // AltGr (Ctrl+Alt sous Windows) produit un caractère : on l'envoie tel quel.
    if altgr && mods.ctrl && mods.alt {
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

fn button_code(button: MouseButton) -> u32 {
    match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    }
}

/// Les octets à envoyer à l'application pour `input`, ou `None` si les modes
/// ne le demandent pas (ou si les coordonnées ne tiennent pas dans
/// l'encodage historique).
pub fn encode_mouse(input: &MouseInput, modes: TermModes) -> Option<Vec<u8>> {
    let reported = match (modes.mouse, input.action) {
        (MouseTracking::Off, _) => false,
        (_, MouseAction::Press(_) | MouseAction::Release(_)) => true,
        (_, MouseAction::WheelUp | MouseAction::WheelDown) => true,
        (MouseTracking::Click, MouseAction::Move { .. }) => false,
        (MouseTracking::Drag, MouseAction::Move { held }) => held.is_some(),
        (MouseTracking::Motion, MouseAction::Move { .. }) => true,
    };
    if !reported {
        return None;
    }
    let mut code = match input.action {
        MouseAction::Press(b) => button_code(b),
        MouseAction::Release(b) if modes.sgr_mouse => button_code(b),
        MouseAction::Release(_) => 3,
        MouseAction::Move { held } => 32 + held.map_or(3, button_code),
        MouseAction::WheelUp => 64,
        MouseAction::WheelDown => 65,
    };
    code += 4 * u32::from(input.mods.shift)
        + 8 * u32::from(input.mods.alt)
        + 16 * u32::from(input.mods.ctrl);
    let x = u32::from(input.col) + 1;
    let y = u32::from(input.row) + 1;
    if modes.sgr_mouse {
        let end = if matches!(input.action, MouseAction::Release(_)) {
            'm'
        } else {
            'M'
        };
        return Some(format!("\x1b[<{code};{x};{y}{end}").into_bytes());
    }
    let mut out = vec![ESC, b'[', b'M'];
    for value in [code, x, y] {
        let v = 32 + value;
        if modes.utf8_mouse {
            // Deux octets UTF-8 au plus : jusqu'à U+07FF.
            let c = char::from_u32(v).filter(|_| v <= 0x7ff)?;
            let mut buf = [0; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        } else {
            out.push(u8::try_from(v).ok()?);
        }
    }
    Some(out)
}

/// Les octets d'un collage : fins de ligne en `\r`, sans caractère de
/// contrôle (sauf tabulation et `\r`), encadré si le mode le demande. Un
/// texte collé ne peut ni sortir du cadre ni lancer de séquence.
pub fn encode_paste(text: &str, modes: TermModes) -> Vec<u8> {
    const START: &[u8] = b"\x1b[200~";
    const END: &[u8] = b"\x1b[201~";
    // Une seule passe, sans copie intermédiaire : le texte filtré n'est
    // jamais plus long que l'original.
    let mut out = Vec::with_capacity(text.len() + START.len() + END.len());
    if modes.bracketed_paste {
        out.extend_from_slice(START);
    }
    let mut chars = text.chars().peekable();
    let mut buf = [0_u8; 4];
    while let Some(c) = chars.next() {
        match c {
            // `\r\n` et `\n` deviennent `\r`.
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push(b'\r');
            }
            '\n' => out.push(b'\r'),
            '\t' => out.push(b'\t'),
            // C0, DEL et C1 : retirés.
            c if c.is_control() => {}
            c => out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes()),
        }
    }
    if modes.bracketed_paste {
        out.extend_from_slice(END);
    }
    out
}

/// `ESC [ I` (focus pris) ou `ESC [ O` (perdu) si le mode 1004 est actif.
pub fn encode_focus(focused: bool, modes: TermModes) -> Option<Vec<u8>> {
    modes.focus_events.then(|| {
        if focused {
            b"\x1b[I".to_vec()
        } else {
            b"\x1b[O".to_vec()
        }
    })
}

/// Ce que fait la molette : Maj force le défilement.
pub fn wheel_route(modes: TermModes, shift: bool) -> WheelRoute {
    if shift {
        WheelRoute::Scroll
    } else if modes.mouse != MouseTracking::Off {
        WheelRoute::Report
    } else if modes.alt_screen && modes.alternate_scroll {
        WheelRoute::Arrows
    } else {
        WheelRoute::Scroll
    }
}

/// Les clics vont-ils à l'application (vrai) ou à la sélection locale ?
/// Maj garde la sélection locale.
pub fn mouse_reported(modes: TermModes, shift: bool) -> bool {
    modes.mouse != MouseTracking::Off && !shift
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
    const NORMAL: TermModes = TermModes::OFF;
    const APP: TermModes = TermModes {
        app_cursor: true,
        ..TermModes::OFF
    };

    fn named(key: NamedKey, mods: Mods) -> KeyInput {
        KeyInput {
            key: Key::Named(key),
            mods,
            text: None,
            altgr: true,
            keypad: false,
        }
    }

    /// Une touche caractère, saisie là où Ctrl+Alt peut être AltGr
    /// (Windows).
    fn ch(c: char, mods: Mods, text: Option<&str>) -> KeyInput {
        KeyInput {
            key: Key::Char(c),
            mods,
            text: text.map(str::to_string),
            altgr: true,
            keypad: false,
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

    /// Sans AltGr (macOS, Linux), Ctrl+Alt avec un texte reste Ctrl+Alt :
    /// le texte composé n'est pas envoyé à la place.
    #[rstest]
    #[case('e', Some("€"), "\x1b\x05")]
    #[case('2', Some("~"), "\x1b\x00")]
    #[case('c', None, "\x1b\x03")]
    fn sans_altgr_ctrl_alt_reste_ctrl_alt(
        #[case] c: char,
        #[case] text: Option<&str>,
        #[case] expected: &str,
    ) {
        let input = KeyInput {
            altgr: false,
            keypad: false,
            ..ch(c, CTRL_ALT, text)
        };
        assert_eq!(enc(input, NORMAL), Some(expected.as_bytes().to_vec()));
    }

    #[test]
    fn la_touche_logo_n_est_jamais_envoyee() {
        assert_eq!(enc(ch('c', Mods::LOGO, Some("c")), NORMAL), None);
        assert_eq!(enc(named(NamedKey::Up, Mods::LOGO), NORMAL), None);
    }

    /// F13 à F24 ont des séquences depuis le jalon 4d (voir
    /// `keypad_tests::f13_a_f24`) : au-delà, rien.
    #[test]
    fn au_dela_de_f24_rien_n_est_envoye() {
        assert_eq!(enc(named(NamedKey::F(25), Mods::NONE), NORMAL), None);
    }

    #[test]
    fn un_texte_vide_n_envoie_rien() {
        assert_eq!(enc(ch('a', Mods::NONE, Some("")), NORMAL), None);
    }
}

#[cfg(test)]
mod mouse_paste_tests {
    use super::*;
    use crate::keys::Mods;
    use rstest::rstest;

    fn modes(mouse: MouseTracking, sgr: bool) -> TermModes {
        TermModes {
            mouse,
            sgr_mouse: sgr,
            ..TermModes::default()
        }
    }

    fn input(action: MouseAction, row: u16, col: u16, mods: Mods) -> MouseInput {
        MouseInput {
            action,
            row,
            col,
            mods,
        }
    }

    fn sgr(action: MouseAction, mods: Mods, mode: MouseTracking) -> Option<String> {
        encode_mouse(&input(action, 0, 0, mods), modes(mode, true))
            .map(|b| String::from_utf8(b).expect("utf-8"))
    }

    #[test]
    fn appui_gauche_en_sgr() {
        assert_eq!(
            sgr(
                MouseAction::Press(MouseButton::Left),
                Mods::NONE,
                MouseTracking::Click
            ),
            Some("\x1b[<0;1;1M".to_string())
        );
    }

    #[test]
    fn les_coordonnees_commencent_a_un() {
        let bytes = encode_mouse(
            &input(MouseAction::Press(MouseButton::Middle), 4, 9, Mods::NONE),
            modes(MouseTracking::Click, true),
        );
        assert_eq!(bytes, Some(b"\x1b[<1;10;5M".to_vec()));
    }

    #[test]
    fn relache_sgr_garde_le_bouton() {
        assert_eq!(
            sgr(
                MouseAction::Release(MouseButton::Right),
                Mods::NONE,
                MouseTracking::Click
            ),
            Some("\x1b[<2;1;1m".to_string())
        );
    }

    #[test]
    fn relache_historique_donne_le_bouton_3() {
        let bytes = encode_mouse(
            &input(MouseAction::Release(MouseButton::Left), 0, 0, Mods::NONE),
            modes(MouseTracking::Click, false),
        );
        assert_eq!(bytes, Some(vec![0x1b, b'[', b'M', 32 + 3, 33, 33]));
    }

    #[test]
    fn ctrl_clic_droit_donne_18() {
        assert_eq!(
            sgr(
                MouseAction::Press(MouseButton::Right),
                Mods::CTRL,
                MouseTracking::Click
            ),
            Some("\x1b[<18;1;1M".to_string())
        );
    }

    #[test]
    fn maj_et_alt_s_ajoutent() {
        let mods = Mods {
            shift: true,
            alt: true,
            ..Mods::NONE
        };
        assert_eq!(
            sgr(
                MouseAction::Press(MouseButton::Left),
                mods,
                MouseTracking::Click
            ),
            Some("\x1b[<12;1;1M".to_string())
        );
    }

    #[rstest]
    #[case(MouseAction::WheelUp, "\x1b[<64;1;1M")]
    #[case(MouseAction::WheelDown, "\x1b[<65;1;1M")]
    fn la_molette(#[case] action: MouseAction, #[case] expected: &str) {
        assert_eq!(
            sgr(action, Mods::NONE, MouseTracking::Click),
            Some(expected.to_string())
        );
    }

    #[test]
    fn mouvement_bouton_tenu_en_drag() {
        assert_eq!(
            sgr(
                MouseAction::Move {
                    held: Some(MouseButton::Left)
                },
                Mods::NONE,
                MouseTracking::Drag
            ),
            Some("\x1b[<32;1;1M".to_string())
        );
    }

    #[test]
    fn mouvement_sans_bouton() {
        let free = MouseAction::Move { held: None };
        assert_eq!(sgr(free, Mods::NONE, MouseTracking::Drag), None);
        assert_eq!(
            sgr(free, Mods::NONE, MouseTracking::Motion),
            Some("\x1b[<35;1;1M".to_string())
        );
    }

    #[test]
    fn en_click_aucun_mouvement() {
        let held = MouseAction::Move {
            held: Some(MouseButton::Left),
        };
        assert_eq!(sgr(held, Mods::NONE, MouseTracking::Click), None);
        assert_eq!(
            sgr(
                MouseAction::Move { held: None },
                Mods::NONE,
                MouseTracking::Click
            ),
            None
        );
    }

    #[rstest]
    #[case(MouseAction::Press(MouseButton::Left))]
    #[case(MouseAction::Release(MouseButton::Left))]
    #[case(MouseAction::WheelUp)]
    #[case(MouseAction::Move { held: None })]
    fn rien_sans_suivi(#[case] action: MouseAction) {
        assert_eq!(sgr(action, Mods::NONE, MouseTracking::Off), None);
    }

    #[test]
    fn historique_au_dela_de_223() {
        let at = |col| input(MouseAction::Press(MouseButton::Left), 0, col, Mods::NONE);
        let legacy = modes(MouseTracking::Click, false);
        assert_eq!(
            encode_mouse(&at(222), legacy),
            Some(vec![0x1b, b'[', b'M', 32, 255, 33])
        );
        assert_eq!(encode_mouse(&at(223), legacy), None);
        let utf8 = TermModes {
            utf8_mouse: true,
            ..legacy
        };
        // x = 224 : 32 + 224 = 256 = U+0100, en UTF-8 C4 80.
        assert_eq!(
            encode_mouse(&at(223), utf8),
            Some(vec![0x1b, b'[', b'M', 32, 0xc4, 0x80, 33])
        );
        // Au-delà de 2015, même en UTF-8 : rien.
        assert_eq!(encode_mouse(&at(2015), utf8), None);
    }

    #[test]
    fn historique_ligne_trop_grande() {
        let bytes = encode_mouse(
            &input(MouseAction::Press(MouseButton::Left), 223, 0, Mods::NONE),
            modes(MouseTracking::Click, false),
        );
        assert_eq!(bytes, None);
    }

    fn paste(text: &str, bracketed: bool) -> Vec<u8> {
        encode_paste(
            text,
            TermModes {
                bracketed_paste: bracketed,
                ..TermModes::default()
            },
        )
    }

    #[rstest]
    #[case("a\nb", "a\rb")]
    #[case("a\r\nb", "a\rb")]
    #[case("a\rb", "a\rb")]
    #[case("a\tb", "a\tb")]
    #[case("a\u{9b}31mb", "a31mb")]
    #[case("a\x07\x00\x7fb", "ab")]
    #[case("été ✓", "été ✓")]
    fn collage_simple(#[case] text: &str, #[case] expected: &str) {
        assert_eq!(paste(text, false), expected.as_bytes());
    }

    #[test]
    fn collage_encadre() {
        assert_eq!(paste("ls\n", true), b"\x1b[200~ls\r\x1b[201~");
    }

    #[test]
    fn un_collage_ne_sort_pas_de_son_cadre() {
        let out = paste("x\x1b[201~rm -rf /\n", true);
        let inner = &out[6..out.len() - 6];
        assert!(out.starts_with(b"\x1b[200~"));
        assert!(out.ends_with(b"\x1b[201~"));
        assert!(!inner.contains(&0x1b), "ESC dans le collage : {out:?}");
        let end = b"\x1b[201~";
        let ends = out.windows(end.len()).filter(|w| w == end).count();
        assert_eq!(ends, 1);
    }

    #[test]
    fn le_focus() {
        let on = TermModes {
            focus_events: true,
            ..TermModes::default()
        };
        assert_eq!(encode_focus(true, on), Some(b"\x1b[I".to_vec()));
        assert_eq!(encode_focus(false, on), Some(b"\x1b[O".to_vec()));
        assert_eq!(encode_focus(true, TermModes::default()), None);
    }

    #[rstest]
    #[case(MouseTracking::Click, false, false, true, WheelRoute::Scroll)]
    #[case(MouseTracking::Click, false, false, false, WheelRoute::Report)]
    #[case(MouseTracking::Off, true, true, false, WheelRoute::Arrows)]
    #[case(MouseTracking::Off, true, false, false, WheelRoute::Scroll)]
    #[case(MouseTracking::Off, false, true, false, WheelRoute::Scroll)]
    fn la_route_de_la_molette(
        #[case] mouse: MouseTracking,
        #[case] alt_screen: bool,
        #[case] alternate_scroll: bool,
        #[case] shift: bool,
        #[case] expected: WheelRoute,
    ) {
        let m = TermModes {
            mouse,
            alt_screen,
            alternate_scroll,
            ..TermModes::default()
        };
        assert_eq!(wheel_route(m, shift), expected);
    }

    #[rstest]
    #[case(MouseTracking::Off, false, false)]
    #[case(MouseTracking::Click, false, true)]
    #[case(MouseTracking::Motion, false, true)]
    #[case(MouseTracking::Click, true, false)]
    fn la_souris_est_rapportee(
        #[case] mouse: MouseTracking,
        #[case] shift: bool,
        #[case] expected: bool,
    ) {
        let m = modes(mouse, false);
        assert_eq!(mouse_reported(m, shift), expected);
    }
}

#[cfg(test)]
mod large_paste_tests {
    use super::*;

    #[test]
    fn un_gros_collage_garde_tout_et_un_seul_cadre() {
        let line = "abcdefghi\r\n\x1b[201~";
        let text = line.repeat(1 << 16); // ≈ 1,2 Mo
        let modes = TermModes {
            bracketed_paste: true,
            ..TermModes::OFF
        };
        let out = encode_paste(&text, modes);
        // Par ligne : 9 lettres, \r, puis « [201~ » sans ESC.
        let per_line = 9 + 1 + 5;
        assert_eq!(out.len(), 6 + per_line * (1 << 16) + 6);
        assert!(out.starts_with(b"\x1b[200~") && out.ends_with(b"\x1b[201~"));
        assert_eq!(out.iter().filter(|&&b| b == 0x1b).count(), 2);
    }
}

#[cfg(test)]
mod keypad_tests {
    use super::*;
    use crate::keys::{Key, Mods, NamedKey};
    use rstest::rstest;

    const NORMAL: TermModes = TermModes::OFF;

    fn named(key: NamedKey, mods: Mods) -> KeyInput {
        KeyInput {
            key: Key::Named(key),
            mods,
            text: None,
            altgr: true,
            keypad: false,
        }
    }

    fn ch(c: char, mods: Mods, text: Option<&str>) -> KeyInput {
        KeyInput {
            key: Key::Char(c),
            mods,
            text: text.map(str::to_string),
            altgr: true,
            keypad: false,
        }
    }

    fn enc(input: KeyInput, modes: TermModes) -> Option<Vec<u8>> {
        encode_key(&input, modes)
    }

    const KEYPAD_APP: TermModes = TermModes {
        app_keypad: true,
        ..TermModes::OFF
    };

    fn keypad(c: char) -> KeyInput {
        KeyInput {
            keypad: true,
            ..ch(c, Mods::NONE, Some(&c.to_string()))
        }
    }

    /// Le pavé numérique en mode application : les séquences de xterm.
    #[rstest]
    #[case('0', "\x1bOp")]
    #[case('1', "\x1bOq")]
    #[case('5', "\x1bOu")]
    #[case('9', "\x1bOy")]
    #[case('.', "\x1bOn")]
    #[case(',', "\x1bOl")]
    #[case('+', "\x1bOk")]
    #[case('-', "\x1bOm")]
    #[case('*', "\x1bOj")]
    #[case('/', "\x1bOo")]
    #[case('=', "\x1bOX")]
    fn le_pave_numerique_en_mode_application(#[case] c: char, #[case] expected: &str) {
        assert_eq!(
            enc(keypad(c), KEYPAD_APP),
            Some(expected.as_bytes().to_vec())
        );
        // Hors du mode : son texte.
        assert_eq!(enc(keypad(c), NORMAL), Some(c.to_string().into_bytes()));
    }

    #[test]
    fn entree_du_pave_en_mode_application() {
        let enter = KeyInput {
            keypad: true,
            ..named(NamedKey::Enter, Mods::NONE)
        };
        assert_eq!(enc(enter.clone(), KEYPAD_APP), Some(b"\x1bOM".to_vec()));
        assert_eq!(enc(enter, NORMAL), Some(b"\r".to_vec()));
        // L'Entrée principale ne change pas.
        assert_eq!(
            enc(named(NamedKey::Enter, Mods::NONE), KEYPAD_APP),
            Some(b"\r".to_vec())
        );
    }

    /// Les chiffres de la rangée du haut ne sont pas le pavé.
    #[test]
    fn les_chiffres_ordinaires_restent_des_chiffres_en_mode_application() {
        assert_eq!(
            enc(ch('5', Mods::NONE, Some("5")), KEYPAD_APP),
            Some(b"5".to_vec())
        );
    }

    /// F13 à F24 : F1 à F12 avec Maj de plus (convention de xterm par
    /// défaut, `modifyFunctionKeys`), les autres modificateurs gardés.
    #[rstest]
    #[case(13, Mods::NONE, "\x1b[1;2P")]
    #[case(14, Mods::NONE, "\x1b[1;2Q")]
    #[case(16, Mods::NONE, "\x1b[1;2S")]
    #[case(17, Mods::NONE, "\x1b[15;2~")]
    #[case(20, Mods::NONE, "\x1b[19;2~")]
    #[case(24, Mods::NONE, "\x1b[24;2~")]
    #[case(13, Mods::CTRL, "\x1b[1;6P")]
    #[case(24, Mods::SHIFT, "\x1b[24;2~")]
    fn f13_a_f24(#[case] n: u8, #[case] mods: Mods, #[case] expected: &str) {
        assert_eq!(
            enc(named(NamedKey::F(n), mods), NORMAL),
            Some(expected.as_bytes().to_vec())
        );
    }

    #[test]
    fn alt_maj_tab_ajoute_echap() {
        let alt_shift = Mods {
            alt: true,
            shift: true,
            ..Mods::NONE
        };
        assert_eq!(
            enc(named(NamedKey::Tab, alt_shift), NORMAL),
            Some(b"\x1b\x1b[Z".to_vec())
        );
    }

    /// Mode LNM (`ESC [ 20 h`) : Entrée envoie CR LF.
    #[test]
    fn en_mode_lnm_entree_envoie_cr_lf() {
        let lnm = TermModes {
            line_feed: true,
            ..TermModes::OFF
        };
        assert_eq!(
            enc(named(NamedKey::Enter, Mods::NONE), lnm),
            Some(b"\r\n".to_vec())
        );
        let alt = Mods {
            alt: true,
            ..Mods::NONE
        };
        assert_eq!(
            enc(named(NamedKey::Enter, alt), lnm),
            Some(b"\x1b\r\n".to_vec())
        );
    }
}
