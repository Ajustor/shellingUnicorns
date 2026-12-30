//! Les touches de winit traduites en saisie du domaine ([`KeyInput`]).
//!
//! La touche est le caractère sans modificateur (en minuscule) ou une
//! touche nommée ; le texte est celui que le clavier produit (Maj, AltGr,
//! touches mortes composées). Avec Ctrl ou Alt, une lettre non ASCII
//! (disposition non latine) cède la place à la lettre ou au chiffre de la
//! touche physique : Ctrl+C en cyrillique envoie bien `^C`.

use domain::keys::{
    Action, Key as DomainKey, KeyBindings, KeyChord, Mods, NamedKey as DomainNamed, OptionAsAlt,
    Platform,
};
use domain::vt::KeyInput;
use winit::keyboard::{
    Key, KeyCode, KeyLocation, ModifiersKeyState, ModifiersState, NamedKey, PhysicalKey,
};

/// Les morceaux d'un `KeyEvent` de winit dont la traduction a besoin (un
/// `KeyEvent` ne se construit pas hors de winit, ces morceaux si).
pub struct KeyParts<'a> {
    pub logical: &'a Key,
    /// `KeyEventExtModifierSupplement::key_without_modifiers`.
    pub without_modifiers: &'a Key,
    pub physical: PhysicalKey,
    /// `KeyEvent::text`.
    pub text: Option<&'a str>,
    pub pressed: bool,
    /// `KeyEvent::location` (le pavé numérique a ses séquences).
    pub location: KeyLocation,
}

/// Où va une touche : au shell, ou à une action de l'app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Shell,
    Action(Action),
}

/// Une touche liée à une action ne quitte le shell que si l'action existe
/// (`implemented`) ; sinon elle va au shell comme avant. La copie sans
/// sélection laisse aussi la touche au shell : Ctrl+Maj+C garde son sens
/// pour les programmes qui l'attendent. `has_selection` n'est demandé que
/// pour la copie.
///
/// `digit` : le chiffre de la touche physique de la rangée du haut
/// ([`top_row_digit`]). Les onglets 1 à 9 se choisissent par cette touche,
/// quelle que soit la disposition : en AZERTY, Alt+& est Alt+1. Ce repli ne
/// vaut que pour les actions d'onglet numérotées, et jamais pour Ctrl+Alt
/// sous Windows, qui est AltGr (`~ # { [ | \ @` restent au shell).
pub fn route(
    bindings: &KeyBindings,
    input: &KeyInput,
    digit: Option<char>,
    implemented: impl Fn(Action) -> bool,
    has_selection: impl FnOnce() -> bool,
) -> Route {
    let altgr = input.altgr && input.mods.ctrl && input.mods.alt;
    let action = bindings
        .lookup(&KeyChord::new(input.mods, input.key))
        .or_else(|| {
            let digit = digit.filter(|&d| !altgr && input.key != DomainKey::Char(d))?;
            bindings
                .lookup(&KeyChord::new(input.mods, DomainKey::Char(digit)))
                .filter(|action| action.tab_number().is_some())
        });
    match action {
        Some(action) if !implemented(action) => {
            log::debug!("raccourci {action} pas encore implémenté : la touche va au shell");
            Route::Shell
        }
        Some(Action::Copy) if !has_selection() => Route::Shell,
        Some(action) => Route::Action(action),
        None => Route::Shell,
    }
}

/// Les actions que l'app sait faire (toutes au jalon 6a ; une action
/// ajoutée doit être classée ici).
pub fn implemented(action: Action) -> bool {
    match action {
        Action::Copy
        | Action::Paste
        | Action::ScrollPageUp
        | Action::ScrollPageDown
        | Action::ScrollToTop
        | Action::ScrollToBottom
        | Action::FontLarger
        | Action::FontSmaller
        | Action::FontReset
        | Action::OpenSettings
        | Action::NewTab
        | Action::ClosePane
        | Action::NextTab
        | Action::PreviousTab
        | Action::GoToTab1
        | Action::GoToTab2
        | Action::GoToTab3
        | Action::GoToTab4
        | Action::GoToTab5
        | Action::GoToTab6
        | Action::GoToTab7
        | Action::GoToTab8
        | Action::GoToTab9 => true,
    }
}

/// Le chiffre d'une touche de la rangée du haut (pas du pavé numérique),
/// quel que soit le caractère que la disposition lui donne.
pub fn top_row_digit(physical: PhysicalKey) -> Option<char> {
    let PhysicalKey::Code(code) = physical else {
        return None;
    };
    let digit = match code {
        KeyCode::Digit0 => '0',
        KeyCode::Digit1 => '1',
        KeyCode::Digit2 => '2',
        KeyCode::Digit3 => '3',
        KeyCode::Digit4 => '4',
        KeyCode::Digit5 => '5',
        KeyCode::Digit6 => '6',
        KeyCode::Digit7 => '7',
        KeyCode::Digit8 => '8',
        KeyCode::Digit9 => '9',
        _ => return None,
    };
    Some(digit)
}

/// Les modificateurs du domaine.
pub fn mods(state: ModifiersState) -> Mods {
    Mods {
        ctrl: state.control_key(),
        shift: state.shift_key(),
        alt: state.alt_key(),
        logo: state.super_key(),
    }
}

/// La saisie d'une touche pressée (ou répétée), ou `None` si elle n'en
/// produit pas : touche relâchée, touche morte seule, modificateur seul, touche
/// en cours de composition par l'IME (`Process`), touche sans nom ni texte.
/// `state` : les modificateurs du dernier `ModifiersChanged`. `platform` :
/// Ctrl+Alt peut être AltGr sous Windows seulement (voir
/// [`KeyInput::altgr`]) ; le pavé numérique suit Verr Num hors macOS.
pub fn to_input(
    parts: &KeyParts<'_>,
    state: ModifiersState,
    platform: Platform,
) -> Option<KeyInput> {
    let altgr = platform == Platform::Windows;
    if !parts.pressed {
        return None;
    }
    let mods = mods(state);
    // L'espace insécable d'Espace avec un modificateur (Option+Espace,
    // AltGr ou Maj+Espace en bépo) : une espace ordinaire, sans les
    // modificateurs qui l'ont produite (AltGr n'est pas Ctrl+Alt+Espace).
    if parts.physical == PhysicalKey::Code(KeyCode::Space) && parts.text == Some("\u{a0}") {
        return Some(KeyInput {
            key: DomainKey::Char(' '),
            mods: Mods::NONE,
            text: Some(" ".to_string()),
            altgr,
            keypad: false,
        });
    }
    // Le texte composé par une touche morte, quand la touche ne le dit pas
    // elle-même : `^` puis Espace (touche nommée, texte `^`), `^` deux
    // fois (touche morte, texte `^^`).
    let composed = parts
        .text
        .filter(|text| !text.is_empty() && !text.chars().any(char::is_control));
    let key = match parts.logical {
        Key::Named(NamedKey::Space) if composed.is_some_and(|text| text != " ") => {
            DomainKey::Char(char_key(composed?, parts.physical, mods)?)
        }
        Key::Dead(_) if composed.is_some() => {
            DomainKey::Char(char_key(composed?, parts.physical, mods)?)
        }
        Key::Named(named) => DomainKey::Named(named_key(*named)?),
        Key::Character(logical) => {
            let base = match parts.without_modifiers {
                Key::Character(without) => without.as_str(),
                _ => logical.as_str(),
            };
            DomainKey::Char(char_key(base, parts.physical, mods)?)
        }
        Key::Unidentified(_) => {
            let text = parts.text.filter(|text| !text.is_empty())?;
            DomainKey::Char(char_key(text, parts.physical, mods)?)
        }
        Key::Dead(_) => return None,
    };
    // Les touches nommées s'encodent d'après leur nom, jamais d'après le
    // texte (Entrée, Tab et les blancs comme touches).
    let text = match key {
        DomainKey::Named(_) => None,
        // Alt (ou Ctrl) seul + lettre non latine : la lettre de la touche
        // physique, sans le texte de la disposition (Alt+ф → ESC a,
        // Maj+Alt+Ф → ESC A). Avec Ctrl+Alt (AltGr sous Windows), le texte
        // reste.
        DomainKey::Char(c) if (mods.ctrl != mods.alt) && latin_fallback(parts) => {
            (mods.alt && mods.shift).then(|| c.to_ascii_uppercase().to_string())
        }
        DomainKey::Char(_) => parts.text.map(str::to_string),
    };
    let keypad = parts.location == KeyLocation::Numpad
        && (platform == Platform::MacOs || !numlock_key(parts.physical));
    // La touche décimale du pavé : `n` comme xterm, quel que soit son
    // caractère (virgule sur un pavé français).
    let key = if keypad && parts.physical == PhysicalKey::Code(KeyCode::NumpadDecimal) {
        DomainKey::Char('.')
    } else {
        key
    };
    Some(KeyInput {
        key,
        mods,
        text,
        altgr,
        keypad,
    })
}

/// L'accent d'une touche morte resté en attente devant une touche
/// nommée qui ne le compose pas (Entrée, Retour arrière, Échap, Tab) :
/// Windows donne alors le texte `^\r`. À envoyer avant la touche (comme
/// Windows Terminal), sinon il est perdu.
pub fn pending_accent<'a>(parts: &KeyParts<'a>) -> Option<&'a str> {
    let Key::Named(NamedKey::Enter | NamedKey::Backspace | NamedKey::Escape | NamedKey::Tab) =
        parts.logical
    else {
        return None;
    };
    let accent = parts.text?.trim_end_matches(char::is_control);
    (!accent.is_empty() && !accent.chars().any(char::is_control)).then_some(accent)
}

/// Les touches du pavé que Verr Num change en chiffres (Windows, Linux) :
/// xterm les envoie telles quelles même en mode application.
fn numlock_key(physical: PhysicalKey) -> bool {
    matches!(
        physical,
        PhysicalKey::Code(
            KeyCode::Numpad0
                | KeyCode::Numpad1
                | KeyCode::Numpad2
                | KeyCode::Numpad3
                | KeyCode::Numpad4
                | KeyCode::Numpad5
                | KeyCode::Numpad6
                | KeyCode::Numpad7
                | KeyCode::Numpad8
                | KeyCode::Numpad9
                | KeyCode::NumpadDecimal
                | KeyCode::NumpadComma
        )
    )
}

/// macOS : Option pressée d'un côté que `option_as_alt` ne règle pas
/// compose un caractère ; elle n'est alors pas Alt, et la touche garde le
/// texte composé. À appliquer avant [`to_input`] (qui, avec Alt, prend la
/// lettre physique). Côtés inconnus du système : rien ne change.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn option_modifiers(
    state: ModifiersState,
    option: OptionAsAlt,
    left: ModifiersKeyState,
    right: ModifiersKeyState,
) -> ModifiersState {
    let known = |side| side != ModifiersKeyState::Unknown;
    let pressed = |side| side == ModifiersKeyState::Pressed;
    if state.alt_key()
        && (known(left) || known(right))
        && !option.alt_applies(pressed(left), pressed(right))
    {
        state - ModifiersState::ALT
    } else {
        state
    }
}

/// Le caractère de la touche : le premier de `base`, en minuscule ; avec
/// Ctrl ou Alt, la touche physique s'il n'est pas ASCII.
fn char_key(base: &str, physical: PhysicalKey, mods: Mods) -> Option<char> {
    let c = base.chars().next()?;
    let c = c.to_lowercase().next().unwrap_or(c);
    if (mods.ctrl || mods.alt) && !c.is_ascii() {
        if let Some(latin) = physical_char(physical) {
            return Some(latin);
        }
    }
    Some(c)
}

/// La touche produit une lettre non latine sur une touche de lettre (une
/// disposition non latine) : Ctrl et Alt visent alors la lettre physique.
fn latin_fallback(parts: &KeyParts<'_>) -> bool {
    let base = match parts.without_modifiers {
        Key::Character(without) => without.as_str(),
        _ => match parts.logical {
            Key::Character(logical) => logical.as_str(),
            _ => return false,
        },
    };
    base.chars().next().is_some_and(|c| !c.is_ascii())
        && physical_char(parts.physical).is_some_and(|c| c.is_ascii_alphabetic())
}

/// La lettre ou le chiffre d'une touche physique (disposition US).
fn physical_char(physical: PhysicalKey) -> Option<char> {
    let PhysicalKey::Code(code) = physical else {
        return None;
    };
    let c = match code {
        KeyCode::KeyA => 'a',
        KeyCode::KeyB => 'b',
        KeyCode::KeyC => 'c',
        KeyCode::KeyD => 'd',
        KeyCode::KeyE => 'e',
        KeyCode::KeyF => 'f',
        KeyCode::KeyG => 'g',
        KeyCode::KeyH => 'h',
        KeyCode::KeyI => 'i',
        KeyCode::KeyJ => 'j',
        KeyCode::KeyK => 'k',
        KeyCode::KeyL => 'l',
        KeyCode::KeyM => 'm',
        KeyCode::KeyN => 'n',
        KeyCode::KeyO => 'o',
        KeyCode::KeyP => 'p',
        KeyCode::KeyQ => 'q',
        KeyCode::KeyR => 'r',
        KeyCode::KeyS => 's',
        KeyCode::KeyT => 't',
        KeyCode::KeyU => 'u',
        KeyCode::KeyV => 'v',
        KeyCode::KeyW => 'w',
        KeyCode::KeyX => 'x',
        KeyCode::KeyY => 'y',
        KeyCode::KeyZ => 'z',
        KeyCode::Digit0 => '0',
        KeyCode::Digit1 => '1',
        KeyCode::Digit2 => '2',
        KeyCode::Digit3 => '3',
        KeyCode::Digit4 => '4',
        KeyCode::Digit5 => '5',
        KeyCode::Digit6 => '6',
        KeyCode::Digit7 => '7',
        KeyCode::Digit8 => '8',
        KeyCode::Digit9 => '9',
        _ => return None,
    };
    Some(c)
}

/// Les touches nommées que le terminal connaît ; les autres (modificateurs
/// seuls, verrouillages, médias, `Process` de l'IME…) ne donnent rien.
fn named_key(key: NamedKey) -> Option<DomainNamed> {
    let named = match key {
        NamedKey::ArrowUp => DomainNamed::Up,
        NamedKey::ArrowDown => DomainNamed::Down,
        NamedKey::ArrowLeft => DomainNamed::Left,
        NamedKey::ArrowRight => DomainNamed::Right,
        NamedKey::Home => DomainNamed::Home,
        NamedKey::End => DomainNamed::End,
        NamedKey::PageUp => DomainNamed::PageUp,
        NamedKey::PageDown => DomainNamed::PageDown,
        NamedKey::Insert => DomainNamed::Insert,
        NamedKey::Delete => DomainNamed::Delete,
        NamedKey::Tab => DomainNamed::Tab,
        NamedKey::Enter => DomainNamed::Enter,
        NamedKey::Escape => DomainNamed::Escape,
        NamedKey::Backspace => DomainNamed::Backspace,
        NamedKey::Space => DomainNamed::Space,
        NamedKey::F1 => DomainNamed::F(1),
        NamedKey::F2 => DomainNamed::F(2),
        NamedKey::F3 => DomainNamed::F(3),
        NamedKey::F4 => DomainNamed::F(4),
        NamedKey::F5 => DomainNamed::F(5),
        NamedKey::F6 => DomainNamed::F(6),
        NamedKey::F7 => DomainNamed::F(7),
        NamedKey::F8 => DomainNamed::F(8),
        NamedKey::F9 => DomainNamed::F(9),
        NamedKey::F10 => DomainNamed::F(10),
        NamedKey::F11 => DomainNamed::F(11),
        NamedKey::F12 => DomainNamed::F(12),
        NamedKey::F13 => DomainNamed::F(13),
        NamedKey::F14 => DomainNamed::F(14),
        NamedKey::F15 => DomainNamed::F(15),
        NamedKey::F16 => DomainNamed::F(16),
        NamedKey::F17 => DomainNamed::F(17),
        NamedKey::F18 => DomainNamed::F(18),
        NamedKey::F19 => DomainNamed::F(19),
        NamedKey::F20 => DomainNamed::F(20),
        NamedKey::F21 => DomainNamed::F(21),
        NamedKey::F22 => DomainNamed::F(22),
        NamedKey::F23 => DomainNamed::F(23),
        NamedKey::F24 => DomainNamed::F(24),
        _ => return None,
    };
    Some(named)
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::keys::{Action, Key as DKey, KeyBindings, NamedKey as DNamed, Platform};
    use domain::vt::{encode_key, TermModes};
    use rstest::rstest;
    use winit::keyboard::{
        Key, KeyCode, KeyLocation, ModifiersKeyState, ModifiersState, NamedKey, NativeKey,
        PhysicalKey, SmolStr,
    };

    fn ch(s: &str) -> Key {
        Key::Character(SmolStr::new(s))
    }

    fn named(key: NamedKey) -> Key {
        Key::Named(key)
    }

    const NONE: ModifiersState = ModifiersState::empty();
    const CTRL: ModifiersState = ModifiersState::CONTROL;
    const SHIFT: ModifiersState = ModifiersState::SHIFT;
    const ALT: ModifiersState = ModifiersState::ALT;
    const LOGO: ModifiersState = ModifiersState::SUPER;
    const CTRL_ALT: ModifiersState = CTRL.union(ALT);

    fn input(key: DKey, mods: Mods, text: Option<&str>) -> Option<KeyInput> {
        Some(KeyInput {
            key,
            mods,
            text: text.map(str::to_string),
            altgr: true,
            keypad: false,
        })
    }

    fn convert(
        logical: &Key,
        without: &Key,
        physical: KeyCode,
        text: Option<&str>,
        pressed: bool,
        state: ModifiersState,
    ) -> Option<KeyInput> {
        let parts = KeyParts {
            logical,
            without_modifiers: without,
            physical: PhysicalKey::Code(physical),
            text,
            pressed,
            location: KeyLocation::Standard,
        };
        to_input(&parts, state, Platform::Windows)
    }

    #[rstest]
    #[case::fleche_haut(
        named(NamedKey::ArrowUp),
        named(NamedKey::ArrowUp),
        KeyCode::ArrowUp,
        None,
        NONE,
        input(DKey::Named(DNamed::Up), Mods::NONE, None)
    )]
    #[case::f5(
        named(NamedKey::F5),
        named(NamedKey::F5),
        KeyCode::F5,
        None,
        NONE,
        input(DKey::Named(DNamed::F(5)), Mods::NONE, None)
    )]
    #[case::f24(
        named(NamedKey::F24),
        named(NamedKey::F24),
        KeyCode::F24,
        None,
        NONE,
        input(DKey::Named(DNamed::F(24)), Mods::NONE, None)
    )]
    #[case::retour_arriere(
        named(NamedKey::Backspace),
        named(NamedKey::Backspace),
        KeyCode::Backspace,
        Some("\u{8}"),
        NONE,
        input(DKey::Named(DNamed::Backspace), Mods::NONE, None)
    )]
    #[case::entree_avec_alt(named(NamedKey::Enter), named(NamedKey::Enter), KeyCode::Enter, Some("\r"), ALT,
        input(DKey::Named(DNamed::Enter), Mods { alt: true, ..Mods::NONE }, None))]
    #[case::tab(
        named(NamedKey::Tab),
        named(NamedKey::Tab),
        KeyCode::Tab,
        Some("\t"),
        NONE,
        input(DKey::Named(DNamed::Tab), Mods::NONE, None)
    )]
    #[case::espace(
        named(NamedKey::Space),
        named(NamedKey::Space),
        KeyCode::Space,
        Some(" "),
        NONE,
        input(DKey::Named(DNamed::Space), Mods::NONE, None)
    )]
    #[case::echap(
        named(NamedKey::Escape),
        named(NamedKey::Escape),
        KeyCode::Escape,
        None,
        NONE,
        input(DKey::Named(DNamed::Escape), Mods::NONE, None)
    )]
    #[case::page_suivante(
        named(NamedKey::PageDown),
        named(NamedKey::PageDown),
        KeyCode::PageDown,
        None,
        NONE,
        input(DKey::Named(DNamed::PageDown), Mods::NONE, None)
    )]
    #[case::lettre(
        ch("a"),
        ch("a"),
        KeyCode::KeyA,
        Some("a"),
        NONE,
        input(DKey::Char('a'), Mods::NONE, Some("a"))
    )]
    #[case::majuscule(
        ch("A"),
        ch("a"),
        KeyCode::KeyA,
        Some("A"),
        SHIFT,
        input(DKey::Char('a'), Mods::SHIFT, Some("A"))
    )]
    #[case::ctrl_c_sans_texte(
        ch("c"),
        ch("c"),
        KeyCode::KeyC,
        None,
        CTRL,
        input(DKey::Char('c'), Mods::CTRL, None)
    )]
    #[case::ctrl_c_avec_texte(
        ch("c"),
        ch("c"),
        KeyCode::KeyC,
        Some("c"),
        CTRL,
        input(DKey::Char('c'), Mods::CTRL, Some("c"))
    )]
    #[case::altgr_e_windows(ch("€"), ch("e"), KeyCode::KeyE, Some("€"), CTRL_ALT,
        input(DKey::Char('e'), Mods { ctrl: true, alt: true, ..Mods::NONE }, Some("€")))]
    #[case::cyrillique_ctrl_c(
        ch("с"),
        ch("с"),
        KeyCode::KeyC,
        None,
        CTRL,
        input(DKey::Char('c'), Mods::CTRL, None)
    )]
    // Jalon 4d : sans le texte cyrillique, pour envoyer ESC c (Meta-c).
    #[case::cyrillique_alt_c(ch("с"), ch("с"), KeyCode::KeyC, Some("с"), ALT,
        input(DKey::Char('c'), Mods { alt: true, ..Mods::NONE }, None))]
    #[case::azerty_ctrl_a_grave(
        ch("à"),
        ch("à"),
        KeyCode::Digit0,
        None,
        CTRL,
        input(DKey::Char('0'), Mods::CTRL, None)
    )]
    #[case::lettre_non_ascii_sans_ctrl(
        ch("é"),
        ch("é"),
        KeyCode::Digit2,
        Some("é"),
        NONE,
        input(DKey::Char('é'), Mods::NONE, Some("é"))
    )]
    #[case::cyrillique_sans_ctrl(
        ch("с"),
        ch("с"),
        KeyCode::KeyC,
        Some("с"),
        NONE,
        input(DKey::Char('с'), Mods::NONE, Some("с"))
    )]
    #[case::touche_morte(Key::Dead(Some('^')), ch("^"), KeyCode::BracketLeft, None, NONE, None)]
    #[case::maj_seule(
        named(NamedKey::Shift),
        named(NamedKey::Shift),
        KeyCode::ShiftLeft,
        None,
        SHIFT,
        None
    )]
    #[case::ime_en_cours(
        named(NamedKey::Process),
        named(NamedKey::Process),
        KeyCode::KeyA,
        None,
        NONE,
        None
    )]
    #[case::non_identifiee_avec_texte(
        Key::Unidentified(NativeKey::Unidentified),
        Key::Unidentified(NativeKey::Unidentified),
        KeyCode::Backslash,
        Some("ç"),
        NONE,
        input(DKey::Char('ç'), Mods::NONE, Some("ç"))
    )]
    #[case::non_identifiee_sans_texte(
        Key::Unidentified(NativeKey::Unidentified),
        Key::Unidentified(NativeKey::Unidentified),
        KeyCode::Backslash,
        None,
        NONE,
        None
    )]
    #[case::logo_c(
        ch("c"),
        ch("c"),
        KeyCode::KeyC,
        None,
        LOGO,
        input(DKey::Char('c'), Mods::LOGO, None)
    )]
    fn une_touche_pressee(
        #[case] logical: Key,
        #[case] without: Key,
        #[case] physical: KeyCode,
        #[case] text: Option<&str>,
        #[case] state: ModifiersState,
        #[case] expected: Option<KeyInput>,
    ) {
        assert_eq!(
            convert(&logical, &without, physical, text, true, state),
            expected
        );
    }

    #[test]
    fn une_touche_relachee_ne_donne_rien() {
        let a = ch("a");
        assert_eq!(convert(&a, &a, KeyCode::KeyA, Some("a"), false, NONE), None);
    }

    #[test]
    fn les_modificateurs_de_winit() {
        assert_eq!(mods(NONE), Mods::NONE);
        assert_eq!(
            mods(CTRL | SHIFT | ALT | LOGO),
            Mods {
                ctrl: true,
                shift: true,
                alt: true,
                logo: true
            }
        );
    }

    fn shell_key(key: DKey, mods: Mods) -> KeyInput {
        KeyInput {
            key,
            mods,
            text: None,
            altgr: true,
            keypad: false,
        }
    }

    #[rstest]
    #[case::ctrl_0(DKey::Char('0'), Mods::CTRL)]
    #[case::ctrl_moins(DKey::Char('-'), Mods::CTRL)]
    #[case::ctrl_egal(DKey::Char('='), Mods::CTRL)]
    #[case::ctrl_virgule(DKey::Char(','), Mods::CTRL)]
    #[case::maj_inser(DKey::Named(DNamed::Insert), Mods::SHIFT)]
    #[case::maj_debut(DKey::Named(DNamed::Home), Mods::SHIFT)]
    #[case::maj_page_haut(DKey::Named(DNamed::PageUp), Mods::SHIFT)]
    #[case::ctrl_maj_c(DKey::Char('c'), Mods::CTRL_SHIFT)]
    #[case::ctrl_c(DKey::Char('c'), Mods::CTRL)]
    fn sans_action_implementee_la_touche_va_au_shell(#[case] key: DKey, #[case] mods: Mods) {
        let bindings = KeyBindings::defaults(Platform::Windows);
        assert_eq!(
            route(&bindings, &shell_key(key, mods), None, |_| false, || true),
            Route::Shell
        );
    }

    #[rstest]
    #[case::ctrl_maj_v(DKey::Char('v'), Mods::CTRL_SHIFT, Action::Paste)]
    #[case::maj_inser(DKey::Named(DNamed::Insert), Mods::SHIFT, Action::Paste)]
    #[case::maj_page_haut(DKey::Named(DNamed::PageUp), Mods::SHIFT, Action::ScrollPageUp)]
    #[case::maj_page_bas(DKey::Named(DNamed::PageDown), Mods::SHIFT, Action::ScrollPageDown)]
    #[case::maj_debut(DKey::Named(DNamed::Home), Mods::SHIFT, Action::ScrollToTop)]
    #[case::maj_fin(DKey::Named(DNamed::End), Mods::SHIFT, Action::ScrollToBottom)]
    fn une_action_implementee_quitte_le_shell(
        #[case] key: DKey,
        #[case] mods: Mods,
        #[case] action: Action,
    ) {
        let bindings = KeyBindings::defaults(Platform::Windows);
        // La sélection n'est demandée que pour la copie.
        let no_question = || panic!("sélection demandée hors de la copie");
        assert_eq!(
            route(
                &bindings,
                &shell_key(key, mods),
                None,
                |_| true,
                no_question
            ),
            Route::Action(action)
        );
    }

    #[test]
    fn copier_sans_selection_laisse_la_touche_au_shell() {
        let bindings = KeyBindings::defaults(Platform::Windows);
        let input = shell_key(DKey::Char('c'), Mods::CTRL_SHIFT);
        assert_eq!(
            route(&bindings, &input, None, |_| true, || false),
            Route::Shell
        );
        assert_eq!(
            route(&bindings, &input, None, |_| true, || true),
            Route::Action(Action::Copy)
        );
    }

    /// Au jalon 6a, les actions des onglets rejoignent les autres : toutes
    /// les actions sont implémentées.
    #[test]
    fn toutes_les_actions_sont_implementees() {
        for action in Action::ALL {
            assert!(implemented(action), "{action}");
        }
    }

    #[rstest]
    #[case::windows(Platform::Windows, CTRL)]
    #[case::linux(Platform::Linux, CTRL)]
    #[case::macos(Platform::MacOs, LOGO)]
    fn ctrl_virgule_ouvre_les_reglages(#[case] platform: Platform, #[case] state: ModifiersState) {
        let bindings = KeyBindings::defaults(platform);
        let comma = ch(",");
        let input =
            convert(&comma, &comma, KeyCode::Comma, Some(","), true, state).expect("une saisie");
        assert_eq!(
            route(&bindings, &input, None, implemented, || false),
            Route::Action(Action::OpenSettings)
        );
    }

    /// Ctrl+= / Ctrl+- / Ctrl+0 changent la taille de la police, aussi en
    /// AZERTY (où 0 est la touche « à »).
    #[rstest]
    #[case::egal(ch("="), KeyCode::Equal, Action::FontLarger)]
    #[case::plus(ch("+"), KeyCode::NumpadAdd, Action::FontLarger)]
    #[case::moins(ch("-"), KeyCode::Digit6, Action::FontSmaller)]
    #[case::zero(ch("0"), KeyCode::Digit0, Action::FontReset)]
    #[case::zero_azerty(ch("à"), KeyCode::Digit0, Action::FontReset)]
    fn ctrl_egal_moins_zero_changent_la_taille_de_la_police(
        #[case] key: Key,
        #[case] physical: KeyCode,
        #[case] action: Action,
    ) {
        let bindings = KeyBindings::defaults(Platform::Windows);
        let input = convert(&key, &key, physical, None, true, CTRL).expect("une saisie");
        let digit = top_row_digit(PhysicalKey::Code(physical));
        assert_eq!(
            route(&bindings, &input, digit, implemented, || false),
            Route::Action(action)
        );
    }

    #[test]
    fn ctrl_c_en_cyrillique_envoie_etx() {
        let c = ch("с");
        let input = convert(&c, &c, KeyCode::KeyC, Some("с"), true, CTRL).expect("une saisie");
        assert_eq!(encode_key(&input, TermModes::default()), Some(vec![0x03]));
    }

    #[test]
    fn altgr_e_envoie_l_euro() {
        let (logical, without) = (ch("€"), ch("e"));
        let input = convert(&logical, &without, KeyCode::KeyE, Some("€"), true, CTRL_ALT)
            .expect("une saisie");
        assert_eq!(
            encode_key(&input, TermModes::default()),
            Some("€".as_bytes().to_vec())
        );
    }

    #[test]
    fn hors_windows_ctrl_alt_e_reste_ctrl_alt() {
        let (logical, without) = (ch("€"), ch("e"));
        let parts = KeyParts {
            logical: &logical,
            without_modifiers: &without,
            physical: PhysicalKey::Code(KeyCode::KeyE),
            text: Some("€"),
            pressed: true,
            location: KeyLocation::Standard,
        };
        let input = to_input(&parts, CTRL_ALT, Platform::Linux).expect("une saisie");
        assert!(!input.altgr);
        assert_eq!(
            encode_key(&input, TermModes::default()),
            Some(vec![0x1b, 0x05])
        );
    }

    /// Les touches mortes en AZERTY, telles que winit 0.30 les donne sous
    /// Windows (`platform_impl/windows/keyboard.rs`) : la touche morte seule
    /// (`Key::Dead`, sans texte) ne donne rien ; la suivante porte le texte
    /// composé (`ê`), ou les deux caractères si la composition n'existe
    /// pas (`^z`, touche logique alors celle sans la morte). Espace après la
    /// morte : touche nommée, texte `^`. La morte deux fois : `Key::Dead`
    /// avec le texte `^^`.
    #[rstest]
    #[case::circonflexe_e(ch("ê"), ch("e"), KeyCode::KeyE, "ê")]
    #[case::trema_i(ch("ï"), ch("i"), KeyCode::KeyI, "ï")]
    #[case::circonflexe_z(ch("z"), ch("z"), KeyCode::KeyW, "^z")]
    #[case::circonflexe_espace(named(NamedKey::Space), named(NamedKey::Space), KeyCode::Space, "^")]
    #[case::circonflexe_deux_fois(Key::Dead(Some('^')), ch("^"), KeyCode::BracketLeft, "^^")]
    fn une_touche_apres_une_touche_morte_envoie_le_texte_compose(
        #[case] logical: Key,
        #[case] without: Key,
        #[case] physical: KeyCode,
        #[case] text: &str,
    ) {
        let dead = Key::Dead(Some('^'));
        let caret = ch("^");
        assert_eq!(
            convert(&dead, &caret, KeyCode::BracketLeft, None, true, NONE),
            None,
            "la touche morte seule"
        );
        let input =
            convert(&logical, &without, physical, Some(text), true, NONE).expect("une saisie");
        assert_eq!(
            encode_key(&input, TermModes::default()),
            Some(text.as_bytes().to_vec())
        );
    }

    fn on_keypad(
        logical: &Key,
        physical: KeyCode,
        text: Option<&str>,
        platform: Platform,
    ) -> KeyInput {
        let parts = KeyParts {
            logical,
            without_modifiers: logical,
            physical: PhysicalKey::Code(physical),
            text,
            pressed: true,
            location: KeyLocation::Numpad,
        };
        to_input(&parts, NONE, platform).expect("une saisie")
    }

    const APP_KEYPAD: TermModes = TermModes {
        app_keypad: true,
        ..TermModes::OFF
    };

    /// Le pavé en mode application (DECKPAM). Windows et Linux : Verr Num
    /// donne des chiffres, que xterm envoie tels quels (ressource
    /// `numLock`) ; seuls Entrée et les opérateurs prennent la séquence.
    /// macOS n'a pas Verr Num : tout le pavé la prend (Terminal.app).
    #[rstest]
    #[case::chiffre_windows(Platform::Windows, ch("1"), KeyCode::Numpad1, Some("1"), "1")]
    #[case::chiffre_linux(Platform::Linux, ch("5"), KeyCode::Numpad5, Some("5"), "5")]
    #[case::virgule_windows(Platform::Windows, ch(","), KeyCode::NumpadDecimal, Some(","), ",")]
    #[case::plus_windows(Platform::Windows, ch("+"), KeyCode::NumpadAdd, Some("+"), "\x1bOk")]
    #[case::moins_linux(Platform::Linux, ch("-"), KeyCode::NumpadSubtract, Some("-"), "\x1bOm")]
    #[case::fois_windows(
        Platform::Windows,
        ch("*"),
        KeyCode::NumpadMultiply,
        Some("*"),
        "\x1bOj"
    )]
    #[case::divise_windows(Platform::Windows, ch("/"), KeyCode::NumpadDivide, Some("/"), "\x1bOo")]
    #[case::entree_windows(
        Platform::Windows,
        named(NamedKey::Enter),
        KeyCode::NumpadEnter,
        Some("\r"),
        "\x1bOM"
    )]
    #[case::chiffre_macos(Platform::MacOs, ch("1"), KeyCode::Numpad1, Some("1"), "\x1bOq")]
    #[case::entree_macos(
        Platform::MacOs,
        named(NamedKey::Enter),
        KeyCode::NumpadEnter,
        Some("\r"),
        "\x1bOM"
    )]
    // La touche décimale d'après la touche physique, pas le caractère
    // (virgule sur un pavé français) : `n` comme xterm.
    #[case::decimale_virgule_macos(
        Platform::MacOs,
        ch(","),
        KeyCode::NumpadDecimal,
        Some(","),
        "\x1bOn"
    )]
    #[case::decimale_point_macos(
        Platform::MacOs,
        ch("."),
        KeyCode::NumpadDecimal,
        Some("."),
        "\x1bOn"
    )]
    fn le_pave_en_mode_application(
        #[case] platform: Platform,
        #[case] logical: Key,
        #[case] physical: KeyCode,
        #[case] text: Option<&str>,
        #[case] expected: &str,
    ) {
        let input = on_keypad(&logical, physical, text, platform);
        assert_eq!(
            encode_key(&input, APP_KEYPAD),
            Some(expected.as_bytes().to_vec())
        );
    }

    /// oh-my-zsh active DECKPAM (`smkx`) : Verr Num et 1 du pavé doivent
    /// toujours taper « 1 ».
    #[test]
    fn oh_my_zsh_le_1_du_pave_tape_1() {
        let one = ch("1");
        for platform in [Platform::Windows, Platform::Linux] {
            let input = on_keypad(&one, KeyCode::Numpad1, Some("1"), platform);
            assert_eq!(encode_key(&input, APP_KEYPAD), Some(b"1".to_vec()));
        }
    }

    #[test]
    fn les_touches_du_pave_numerique_sont_marquees() {
        let five = ch("5");
        let input = on_keypad(&five, KeyCode::Numpad5, Some("5"), Platform::MacOs);
        assert!(input.keypad);
        assert_eq!(encode_key(&input, APP_KEYPAD), Some(b"\x1bOu".to_vec()));
        let enter = named(NamedKey::Enter);
        let input = on_keypad(&enter, KeyCode::NumpadEnter, Some("\r"), Platform::Windows);
        assert!(input.keypad);
        assert_eq!(encode_key(&input, APP_KEYPAD), Some(b"\x1bOM".to_vec()));
        // La rangée du haut : pas le pavé.
        let input =
            convert(&five, &five, KeyCode::Digit5, Some("5"), true, NONE).expect("une saisie");
        assert!(!input.keypad);
    }

    /// Disposition non latine : Alt + lettre envoie ESC et la lettre de la
    /// touche physique (Meta-a pour readline), pas la lettre cyrillique.
    #[test]
    fn alt_lettre_cyrillique_envoie_echap_et_la_lettre_latine() {
        let ef = ch("ф");
        let input = convert(&ef, &ef, KeyCode::KeyA, Some("ф"), true, ALT).expect("une saisie");
        assert_eq!(
            encode_key(&input, TermModes::default()),
            Some(b"\x1ba".to_vec())
        );
    }

    /// AltGr en AZERTY (Ctrl+Alt sous Windows) sur la touche « à » donne
    /// « @ » : le texte reste celui de la disposition.
    #[test]
    fn altgr_a_grave_envoie_l_arobase() {
        let (logical, without) = (ch("@"), ch("à"));
        let input = convert(
            &logical,
            &without,
            KeyCode::Digit0,
            Some("@"),
            true,
            CTRL_ALT,
        )
        .expect("une saisie");
        assert_eq!(
            encode_key(&input, TermModes::default()),
            Some(b"@".to_vec())
        );
    }

    /// AltGr + chiffre en AZERTY sous Windows (Ctrl+Alt) : aucune action
    /// d'onglet, même quand la touche physique sert de repli (é, è, ç, à
    /// deviennent 2, 7, 9, 0 avec Ctrl ou Alt, et la rangée des chiffres
    /// choisit les onglets par sa touche physique).
    #[rstest]
    #[case::tilde("~", "é", KeyCode::Digit2)]
    #[case::diese("#", "\"", KeyCode::Digit3)]
    #[case::accolade("{", "'", KeyCode::Digit4)]
    #[case::crochet("[", "(", KeyCode::Digit5)]
    #[case::barre("|", "-", KeyCode::Digit6)]
    #[case::grave("`", "è", KeyCode::Digit7)]
    #[case::antislash("\\", "_", KeyCode::Digit8)]
    #[case::circonflexe("^", "ç", KeyCode::Digit9)]
    #[case::arobase("@", "à", KeyCode::Digit0)]
    fn altgr_chiffre_va_au_shell(
        #[case] text: &str,
        #[case] base: &str,
        #[case] physical: KeyCode,
    ) {
        let bindings = KeyBindings::defaults(Platform::Windows);
        let (logical, without) = (ch(text), ch(base));
        let input =
            convert(&logical, &without, physical, Some(text), true, CTRL_ALT).expect("une saisie");
        let digit = top_row_digit(PhysicalKey::Code(physical));
        assert_eq!(
            route(&bindings, &input, digit, implemented, || false),
            Route::Shell
        );
        assert_eq!(
            encode_key(&input, TermModes::default()),
            Some(text.as_bytes().to_vec())
        );
    }

    /// Alt + é (la touche 2 en AZERTY) va à l'onglet 2 par le repli sur la
    /// touche physique.
    #[test]
    fn alt_e_aigu_va_a_l_onglet_2() {
        let bindings = KeyBindings::defaults(Platform::Windows);
        let e = ch("é");
        let input = convert(&e, &e, KeyCode::Digit2, Some("é"), true, ALT).expect("une saisie");
        let digit = top_row_digit(PhysicalKey::Code(KeyCode::Digit2));
        assert_eq!(
            route(&bindings, &input, digit, implemented, || false),
            Route::Action(Action::GoToTab2)
        );
    }

    /// Jalon 6a : Alt+é est l'onglet 2 et ne part plus au shell (voir
    /// `alt_e_aigu_va_a_l_onglet_2`). Reste l'encodage, celui d'Alt+é
    /// quand `tab_2` est réaffecté dans `[keys]` et libère la touche : ESC
    /// et le caractère de la disposition.
    #[test]
    fn alt_e_aigu_libere_garde_le_caractere_de_la_disposition() {
        let e = ch("é");
        let input = convert(&e, &e, KeyCode::Digit2, Some("é"), true, ALT).expect("une saisie");
        let (freed, issues) = KeyBindings::with_overrides(
            Platform::Windows,
            &[("tab_2".to_string(), vec!["none".to_string()])],
        );
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(
            route(&freed, &input, Some('2'), implemented, || false),
            Route::Shell
        );
        assert_eq!(
            encode_key(&input, TermModes::default()),
            Some("\x1bé".as_bytes().to_vec())
        );
    }

    /// Alt + la rangée des chiffres en AZERTY : les onglets 1 à 9 par la
    /// touche physique, que la disposition y mette un chiffre ou non.
    #[rstest]
    #[case::esperluette("&", KeyCode::Digit1, Action::GoToTab1)]
    #[case::e_aigu("é", KeyCode::Digit2, Action::GoToTab2)]
    #[case::guillemet("\"", KeyCode::Digit3, Action::GoToTab3)]
    #[case::apostrophe("'", KeyCode::Digit4, Action::GoToTab4)]
    #[case::parenthese("(", KeyCode::Digit5, Action::GoToTab5)]
    #[case::tiret("-", KeyCode::Digit6, Action::GoToTab6)]
    #[case::e_grave("è", KeyCode::Digit7, Action::GoToTab7)]
    #[case::souligne("_", KeyCode::Digit8, Action::GoToTab8)]
    #[case::cedille("ç", KeyCode::Digit9, Action::GoToTab9)]
    fn azerty_alt_rangee_des_chiffres_choisit_l_onglet(
        #[case] base: &str,
        #[case] physical: KeyCode,
        #[case] action: Action,
    ) {
        let bindings = KeyBindings::defaults(Platform::Windows);
        let key = ch(base);
        let input = convert(&key, &key, physical, Some(base), true, ALT).expect("une saisie");
        let digit = top_row_digit(PhysicalKey::Code(physical));
        assert_eq!(
            route(&bindings, &input, digit, implemented, || false),
            Route::Action(action)
        );
    }

    /// macOS : Cmd + la rangée des chiffres, en AZERTY aussi.
    #[test]
    fn macos_cmd_esperluette_choisit_l_onglet_1() {
        let bindings = KeyBindings::defaults(Platform::MacOs);
        let amp = ch("&");
        let parts = parts_of(&amp, KeyCode::Digit1, Some("&"));
        let input = to_input(&parts, LOGO, Platform::MacOs).expect("une saisie");
        assert_eq!(
            route(&bindings, &input, Some('1'), implemented, || false),
            Route::Action(Action::GoToTab1)
        );
    }

    /// Le repli sur la touche physique ne vaut que pour les onglets : une
    /// touche 0 qui donne « ) » avec Ctrl ne remet pas la police à sa
    /// taille (Ctrl+0), et une touche d'action garde son action (Ctrl+- en
    /// AZERTY est sur la touche 6).
    #[test]
    fn le_repli_physique_ne_vaut_que_pour_les_onglets() {
        let bindings = KeyBindings::defaults(Platform::Windows);
        let paren = ch(")");
        let input = convert(&paren, &paren, KeyCode::Digit0, None, true, CTRL).expect("une saisie");
        assert_eq!(
            route(&bindings, &input, Some('0'), implemented, || false),
            Route::Shell
        );
        let minus = ch("-");
        let input = convert(&minus, &minus, KeyCode::Digit6, None, true, ALT).expect("une saisie");
        // Alt+- n'est lié à rien : la touche physique 6 choisit l'onglet 6.
        assert_eq!(
            route(&bindings, &input, Some('6'), implemented, || false),
            Route::Action(Action::GoToTab6)
        );
    }

    #[rstest]
    #[case::nouvel_onglet(DKey::Char('t'), Mods::CTRL_SHIFT, Action::NewTab)]
    #[case::fermer(DKey::Char('w'), Mods::CTRL_SHIFT, Action::ClosePane)]
    #[case::suivant(DKey::Named(DNamed::Tab), Mods::CTRL, Action::NextTab)]
    #[case::precedent(DKey::Named(DNamed::Tab), Mods::CTRL_SHIFT, Action::PreviousTab)]
    #[case::alt_1(DKey::Char('1'), Mods { alt: true, ..Mods::NONE }, Action::GoToTab1)]
    #[case::alt_9(DKey::Char('9'), Mods { alt: true, ..Mods::NONE }, Action::GoToTab9)]
    fn les_raccourcis_des_onglets_quittent_le_shell(
        #[case] key: DKey,
        #[case] mods: Mods,
        #[case] action: Action,
    ) {
        let bindings = KeyBindings::defaults(Platform::Windows);
        assert_eq!(
            route(&bindings, &shell_key(key, mods), None, implemented, || {
                false
            }),
            Route::Action(action)
        );
    }

    #[test]
    fn la_rangee_du_haut_seulement() {
        assert_eq!(top_row_digit(PhysicalKey::Code(KeyCode::Digit1)), Some('1'));
        assert_eq!(top_row_digit(PhysicalKey::Code(KeyCode::Digit0)), Some('0'));
        assert_eq!(top_row_digit(PhysicalKey::Code(KeyCode::Numpad1)), None);
        assert_eq!(top_row_digit(PhysicalKey::Code(KeyCode::KeyA)), None);
    }

    #[rstest]
    #[case::gauche_reglee(
        OptionAsAlt::Left,
        ModifiersKeyState::Pressed,
        ModifiersKeyState::Unknown,
        true
    )]
    #[case::droite_non_reglee(
        OptionAsAlt::Left,
        ModifiersKeyState::Unknown,
        ModifiersKeyState::Pressed,
        false
    )]
    #[case::aucune(
        OptionAsAlt::None,
        ModifiersKeyState::Pressed,
        ModifiersKeyState::Unknown,
        false
    )]
    #[case::les_deux(
        OptionAsAlt::Both,
        ModifiersKeyState::Unknown,
        ModifiersKeyState::Pressed,
        true
    )]
    #[case::cotes_inconnus(
        OptionAsAlt::None,
        ModifiersKeyState::Unknown,
        ModifiersKeyState::Unknown,
        true
    )]
    fn option_n_ajoute_alt_que_du_cote_regle(
        #[case] option: OptionAsAlt,
        #[case] left: ModifiersKeyState,
        #[case] right: ModifiersKeyState,
        #[case] alt: bool,
    ) {
        let state = option_modifiers(ALT, option, left, right);
        assert_eq!(state.alt_key(), alt);
        let e = ch("é");
        let input =
            convert(&e, &ch("e"), KeyCode::KeyE, Some("é"), true, state).expect("une saisie");
        assert_eq!(input.mods.alt, alt);
    }

    /// Disposition russe, Option du côté non réglé : le caractère composé
    /// part tel quel (pas la lettre physique sans Alt).
    #[test]
    fn option_non_reglee_garde_le_texte_d_une_disposition_non_latine() {
        let state = option_modifiers(
            ALT,
            OptionAsAlt::None,
            ModifiersKeyState::Pressed,
            ModifiersKeyState::Unknown,
        );
        let ef = ch("ф");
        let input = convert(&ef, &ef, KeyCode::KeyA, Some("ф"), true, state).expect("une saisie");
        assert_eq!(
            encode_key(&input, TermModes::default()),
            Some("ф".as_bytes().to_vec())
        );
    }

    /// Maj+Alt sur une lettre cyrillique : ESC et la majuscule physique.
    #[test]
    fn maj_alt_lettre_cyrillique_envoie_echap_et_la_majuscule() {
        let (big, small) = (ch("Ф"), ch("ф"));
        let input =
            convert(&big, &small, KeyCode::KeyA, Some("Ф"), true, ALT | SHIFT).expect("une saisie");
        assert_eq!(
            encode_key(&input, TermModes::default()),
            Some(b"\x1bA".to_vec())
        );
    }

    fn parts_of<'a>(logical: &'a Key, physical: KeyCode, text: Option<&'a str>) -> KeyParts<'a> {
        KeyParts {
            logical,
            without_modifiers: logical,
            physical: PhysicalKey::Code(physical),
            text,
            pressed: true,
            location: KeyLocation::Standard,
        }
    }

    /// Windows : `^` puis Entrée donne la touche Entrée avec le texte
    /// `^\r` ; l'accent part avant la touche.
    #[rstest]
    #[case::entree(NamedKey::Enter, KeyCode::Enter, "^\r", Some("^"))]
    #[case::retour_arriere(NamedKey::Backspace, KeyCode::Backspace, "^\u{8}", Some("^"))]
    #[case::echap(NamedKey::Escape, KeyCode::Escape, "¨\u{1b}", Some("¨"))]
    #[case::tab(NamedKey::Tab, KeyCode::Tab, "^\t", Some("^"))]
    #[case::entree_seule(NamedKey::Enter, KeyCode::Enter, "\r", None)]
    #[case::retour_arriere_seul(NamedKey::Backspace, KeyCode::Backspace, "\u{8}", None)]
    fn l_accent_en_attente_part_avant_la_touche(
        #[case] key: NamedKey,
        #[case] physical: KeyCode,
        #[case] text: &str,
        #[case] accent: Option<&str>,
    ) {
        let logical = named(key);
        let parts = parts_of(&logical, physical, Some(text));
        assert_eq!(pending_accent(&parts), accent);
        // La touche elle-même reste la touche nommée.
        let input = to_input(&parts, NONE, Platform::Windows).expect("une saisie");
        assert!(matches!(input.key, DKey::Named(_)));
    }

    /// Espace insécable d'Espace avec un modificateur (Option+Espace sous
    /// macOS, AltGr ou Maj+Espace en bépo) : une espace ordinaire (sinon
    /// `| head` casse dans le shell).
    #[rstest]
    #[case::maj_espace_nommee(named(NamedKey::Space), SHIFT)]
    #[case::altgr_espace_caractere(ch("\u{a0}"), CTRL_ALT)]
    #[case::option_espace(ch("\u{a0}"), NONE)]
    fn l_espace_insecable_devient_une_espace(#[case] logical: Key, #[case] state: ModifiersState) {
        let parts = parts_of(&logical, KeyCode::Space, Some("\u{a0}"));
        let input = to_input(&parts, state, Platform::Windows).expect("une saisie");
        assert_eq!(
            encode_key(&input, TermModes::default()),
            Some(b" ".to_vec())
        );
    }
}
