//! Raccourcis clavier : touches, combinaisons, actions et leurs liaisons.

use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use thiserror::Error;

/// Le système, pour les raccourcis par défaut (Cmd sur macOS, Ctrl ailleurs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    MacOs,
    Linux,
}

/// Les touches de modification d'une combinaison. `logo` : Cmd sur macOS,
/// la touche Windows ou Super ailleurs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub logo: bool,
}

impl Mods {
    pub const NONE: Self = Self {
        ctrl: false,
        shift: false,
        alt: false,
        logo: false,
    };
    pub const CTRL: Self = Self {
        ctrl: true,
        ..Self::NONE
    };
    pub const SHIFT: Self = Self {
        shift: true,
        ..Self::NONE
    };
    pub const LOGO: Self = Self {
        logo: true,
        ..Self::NONE
    };
    pub const CTRL_SHIFT: Self = Self {
        ctrl: true,
        shift: true,
        ..Self::NONE
    };
}

/// Les touches qui ne produisent pas de caractère.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NamedKey {
    PageUp,
    PageDown,
    Home,
    End,
    Insert,
    Delete,
    Tab,
    Enter,
    Escape,
    Space,
    Up,
    Down,
    Left,
    Right,
    /// F1 à F24.
    F(u8),
}

/// Une touche : un caractère (rangé en minuscule) ou une touche nommée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Char(char),
    Named(NamedKey),
}

/// Les noms des touches nommées, tels qu'on les écrit (F1-F24 à part).
const NAMES: [(&str, NamedKey); 14] = [
    ("PageUp", NamedKey::PageUp),
    ("PageDown", NamedKey::PageDown),
    ("Home", NamedKey::Home),
    ("End", NamedKey::End),
    ("Insert", NamedKey::Insert),
    ("Delete", NamedKey::Delete),
    ("Tab", NamedKey::Tab),
    ("Enter", NamedKey::Enter),
    ("Escape", NamedKey::Escape),
    ("Space", NamedKey::Space),
    ("Up", NamedKey::Up),
    ("Down", NamedKey::Down),
    ("Left", NamedKey::Left),
    ("Right", NamedKey::Right),
];

impl Key {
    fn parse(text: &str) -> Option<Self> {
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            if c.is_whitespace() {
                return None;
            }
            return Some(Self::Char(c.to_lowercase().next().unwrap_or(c)));
        }
        if text.eq_ignore_ascii_case("esc") {
            return Some(Self::Named(NamedKey::Escape));
        }
        if let Some((_, named)) = NAMES
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(text))
        {
            return Some(Self::Named(*named));
        }
        let number = text.strip_prefix(['F', 'f'])?;
        match number.parse::<u8>() {
            Ok(n) if (1..=24).contains(&n) && !number.starts_with('+') => {
                Some(Self::Named(NamedKey::F(n)))
            }
            _ => None,
        }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Char(c) => write!(f, "{}", c.to_uppercase()),
            Self::Named(NamedKey::F(n)) => write!(f, "F{n}"),
            Self::Named(named) => {
                let name = NAMES
                    .iter()
                    .find(|(_, k)| k == named)
                    .map_or("?", |(name, _)| *name);
                f.write_str(name)
            }
        }
    }
}

/// Une combinaison : des modificateurs et une touche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub mods: Mods,
    pub key: Key,
}

impl KeyChord {
    pub const fn new(mods: Mods, key: Key) -> Self {
        Self { mods, key }
    }
}

/// Un texte qui n'est pas une combinaison.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("« {0} » n'est pas un raccourci (ex. Ctrl+Shift+C)")]
pub struct BadChord(pub String);

impl FromStr for KeyChord {
    type Err = BadChord;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bad = || BadChord(text.to_string());
        let trimmed = text.trim();
        // « Ctrl++ » : la touche est « + ».
        let (mods_part, key_part) = match trimmed.strip_suffix("++") {
            Some(rest) => (rest, "+"),
            None => trimmed.rsplit_once('+').unwrap_or(("", trimmed)),
        };
        let mut mods = Mods::NONE;
        if !mods_part.trim().is_empty() {
            for name in mods_part.split('+') {
                match name.trim().to_ascii_lowercase().as_str() {
                    "ctrl" | "control" => mods.ctrl = true,
                    "shift" => mods.shift = true,
                    "alt" | "option" => mods.alt = true,
                    "cmd" | "super" | "logo" | "win" | "meta" => mods.logo = true,
                    _ => return Err(bad()),
                }
            }
        }
        let key = Key::parse(key_part.trim()).ok_or_else(bad)?;
        Ok(Self { mods, key })
    }
}

impl fmt::Display for KeyChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names = [
            (self.mods.ctrl, "Ctrl+"),
            (self.mods.shift, "Shift+"),
            (self.mods.alt, "Alt+"),
            (self.mods.logo, "Super+"),
        ];
        for (on, name) in names {
            if on {
                f.write_str(name)?;
            }
        }
        write!(f, "{}", self.key)
    }
}

/// Ce qu'un raccourci déclenche dans l'app (tout le reste va au shell).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Action {
    Copy,
    Paste,
    ScrollPageUp,
    ScrollPageDown,
    ScrollToTop,
    ScrollToBottom,
    FontLarger,
    FontSmaller,
    FontReset,
    OpenSettings,
}

impl Action {
    pub const ALL: [Self; 10] = [
        Self::Copy,
        Self::Paste,
        Self::ScrollPageUp,
        Self::ScrollPageDown,
        Self::ScrollToTop,
        Self::ScrollToBottom,
        Self::FontLarger,
        Self::FontSmaller,
        Self::FontReset,
        Self::OpenSettings,
    ];

    /// Le nom de l'action dans la configuration (`keys.copy = …`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Paste => "paste",
            Self::ScrollPageUp => "scroll_page_up",
            Self::ScrollPageDown => "scroll_page_down",
            Self::ScrollToTop => "scroll_to_top",
            Self::ScrollToBottom => "scroll_to_bottom",
            Self::FontLarger => "font_larger",
            Self::FontSmaller => "font_smaller",
            Self::FontReset => "font_reset",
            Self::OpenSettings => "open_settings",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.name() == name.trim())
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Un remplacement de raccourci que l'on n'a pas pu appliquer.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BindingIssue {
    #[error("action inconnue « {0} »")]
    UnknownAction(String),
    #[error("{action} : « {text} » n'est pas un raccourci")]
    BadChord { action: String, text: String },
    #[error("{chord} est déjà lié à {first}, ignoré pour {second}")]
    Conflict {
        chord: KeyChord,
        first: Action,
        second: Action,
    },
}

/// Quelle action déclenche chaque combinaison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyBindings {
    by_chord: HashMap<KeyChord, Action>,
}

impl KeyBindings {
    /// Les raccourcis par défaut de `platform`. Hors macOS, copier et coller
    /// prennent Shift en plus de Ctrl : Ctrl+C et Ctrl+V restent au shell.
    pub fn defaults(platform: Platform) -> Self {
        let primary = if platform == Platform::MacOs {
            Mods::LOGO
        } else {
            Mods::CTRL
        };
        let clipboard = if platform == Platform::MacOs {
            Mods::LOGO
        } else {
            Mods::CTRL_SHIFT
        };
        let ch = |mods: Mods, c: char| KeyChord::new(mods, Key::Char(c));
        let named = |mods: Mods, k: NamedKey| KeyChord::new(mods, Key::Named(k));
        let entries = [
            (ch(clipboard, 'c'), Action::Copy),
            (ch(clipboard, 'v'), Action::Paste),
            (named(Mods::SHIFT, NamedKey::Insert), Action::Paste),
            (named(Mods::SHIFT, NamedKey::PageUp), Action::ScrollPageUp),
            (
                named(Mods::SHIFT, NamedKey::PageDown),
                Action::ScrollPageDown,
            ),
            (named(Mods::SHIFT, NamedKey::Home), Action::ScrollToTop),
            (named(Mods::SHIFT, NamedKey::End), Action::ScrollToBottom),
            (ch(primary, '='), Action::FontLarger),
            (ch(primary, '+'), Action::FontLarger),
            (ch(primary, '-'), Action::FontSmaller),
            (ch(primary, '0'), Action::FontReset),
            (ch(primary, ','), Action::OpenSettings),
        ];
        Self {
            by_chord: entries.into_iter().collect(),
        }
    }

    /// L'action de `chord`, s'il en a une. Sans action exacte, un caractère
    /// qui n'est pas une lettre est recherché aussi sans Maj (sur AZERTY,
    /// `0` et `+` demandent Maj) ; une lettre jamais.
    pub fn lookup(&self, chord: &KeyChord) -> Option<Action> {
        if let Some(action) = self.by_chord.get(chord) {
            return Some(*action);
        }
        match chord.key {
            Key::Char(c) if chord.mods.shift && !c.is_alphabetic() => {
                let unshifted = KeyChord::new(
                    Mods {
                        shift: false,
                        ..chord.mods
                    },
                    chord.key,
                );
                self.by_chord.get(&unshifted).copied()
            }
            _ => None,
        }
    }

    /// Les raccourcis de `action`, triés par leur écriture.
    pub fn chords_for(&self, action: Action) -> Vec<KeyChord> {
        let mut chords: Vec<KeyChord> = self
            .by_chord
            .iter()
            .filter(|(_, a)| **a == action)
            .map(|(c, _)| *c)
            .collect();
        chords.sort_by_key(ToString::to_string);
        chords
    }

    /// Les défauts de `platform` modifiés par `overrides` (paires action,
    /// raccourci, dans l'ordre de la configuration), avec les problèmes
    /// rencontrés. Voir les règles en tête de la Task 4 du plan du jalon 2.
    pub fn with_overrides(
        platform: Platform,
        overrides: &[(String, String)],
    ) -> (Self, Vec<BindingIssue>) {
        let mut bindings = Self::defaults(platform);
        let mut issues = Vec::new();
        let mut overridden: Vec<Action> = Vec::new();
        let mut claimed: HashMap<KeyChord, Action> = HashMap::new();
        for (name, text) in overrides {
            let Some(action) = Action::from_name(name) else {
                issues.push(BindingIssue::UnknownAction(name.trim().to_string()));
                continue;
            };
            let text = text.trim();
            let chord = if text.is_empty() || text.eq_ignore_ascii_case("none") {
                None
            } else {
                match text.parse::<KeyChord>() {
                    Ok(chord) => Some(chord),
                    Err(_) => {
                        issues.push(BindingIssue::BadChord {
                            action: action.name().to_string(),
                            text: text.to_string(),
                        });
                        continue;
                    }
                }
            };
            if !overridden.contains(&action) {
                bindings.by_chord.retain(|_, a| *a != action);
                overridden.push(action);
            }
            let Some(chord) = chord else {
                continue;
            };
            if let Some(&first) = claimed.get(&chord) {
                if first != action {
                    issues.push(BindingIssue::Conflict {
                        chord,
                        first,
                        second: action,
                    });
                }
                continue;
            }
            claimed.insert(chord, action);
            bindings.by_chord.insert(chord, action);
        }
        (bindings, issues)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn chord(text: &str) -> KeyChord {
        text.parse().expect("raccourci de test valide")
    }

    fn overrides(entries: &[(&str, &str)]) -> Vec<(String, String)> {
        entries
            .iter()
            .map(|(a, c)| (a.to_string(), c.to_string()))
            .collect()
    }

    #[rstest]
    #[case("Ctrl+Shift+C", Mods::CTRL_SHIFT, Key::Char('c'))]
    #[case("ctrl+shift+c", Mods::CTRL_SHIFT, Key::Char('c'))]
    #[case("Cmd+,", Mods::LOGO, Key::Char(','))]
    #[case("Ctrl++", Mods::CTRL, Key::Char('+'))]
    #[case("Ctrl+-", Mods::CTRL, Key::Char('-'))]
    #[case("Shift+PageUp", Mods::SHIFT, Key::Named(NamedKey::PageUp))]
    #[case("Alt+F4", Mods { alt: true, ..Mods::NONE }, Key::Named(NamedKey::F(4)))]
    #[case("Esc", Mods::NONE, Key::Named(NamedKey::Escape))]
    #[case("Option+Left", Mods { alt: true, ..Mods::NONE }, Key::Named(NamedKey::Left))]
    #[case("Win+E", Mods::LOGO, Key::Char('e'))]
    #[case(" Control + Insert ", Mods::CTRL, Key::Named(NamedKey::Insert))]
    fn un_raccourci_se_lit(#[case] text: &str, #[case] mods: Mods, #[case] key: Key) {
        assert_eq!(text.parse::<KeyChord>(), Ok(KeyChord::new(mods, key)));
    }

    #[rstest]
    #[case("")]
    #[case("Ctrl+")]
    #[case("Hyper+C")]
    #[case("Ctrl+Shift")]
    #[case("F25")]
    #[case("F0")]
    #[case("Ctrl+AB")]
    fn un_mauvais_raccourci_est_refuse(#[case] text: &str) {
        assert_eq!(text.parse::<KeyChord>(), Err(BadChord(text.to_string())));
    }

    #[rstest]
    #[case("Ctrl+Shift+C")]
    #[case("Super+,")]
    #[case("Ctrl++")]
    #[case("Shift+PageDown")]
    #[case("Ctrl+Shift+Alt+Super+F12")]
    #[case("Space")]
    #[case("Shift+Up")]
    fn un_raccourci_s_ecrit_comme_il_se_lit(#[case] text: &str) {
        assert_eq!(chord(text).to_string(), text);
    }

    #[test]
    fn chaque_action_a_un_nom_de_configuration() {
        for action in Action::ALL {
            assert_eq!(Action::from_name(action.name()), Some(action));
            assert_eq!(action.to_string(), action.name());
        }
        assert_eq!(Action::from_name("copier"), None);
    }

    #[rstest]
    #[case(Platform::Windows, "Ctrl+Shift+C", Some(Action::Copy))]
    #[case(Platform::Linux, "Ctrl+Shift+V", Some(Action::Paste))]
    #[case(Platform::Windows, "Shift+Insert", Some(Action::Paste))]
    #[case(Platform::Windows, "Ctrl+C", None)]
    #[case(Platform::Windows, "Ctrl+V", None)]
    #[case(Platform::MacOs, "Cmd+C", Some(Action::Copy))]
    #[case(Platform::MacOs, "Cmd+,", Some(Action::OpenSettings))]
    #[case(Platform::Linux, "Ctrl+0", Some(Action::FontReset))]
    #[case(Platform::Linux, "Ctrl++", Some(Action::FontLarger))]
    #[case(Platform::Linux, "Ctrl+=", Some(Action::FontLarger))]
    #[case(Platform::Linux, "Shift+PageUp", Some(Action::ScrollPageUp))]
    #[case(Platform::Linux, "Ctrl+Shift+0", Some(Action::FontReset))]
    #[case(Platform::Linux, "Ctrl+Shift++", Some(Action::FontLarger))]
    #[case(Platform::Windows, "Ctrl+Shift+=", Some(Action::FontLarger))]
    #[case(Platform::MacOs, "Shift+Cmd+0", Some(Action::FontReset))]
    #[case(Platform::Linux, "Ctrl+Shift+C", Some(Action::Copy))]
    #[case(Platform::Linux, "Ctrl+C", None)]
    #[case(Platform::Linux, "Ctrl+Shift+X", None)]
    fn les_raccourcis_par_defaut(
        #[case] platform: Platform,
        #[case] text: &str,
        #[case] expected: Option<Action>,
    ) {
        assert_eq!(
            KeyBindings::defaults(platform).lookup(&chord(text)),
            expected
        );
    }

    #[rstest]
    #[case(Platform::Windows)]
    #[case(Platform::MacOs)]
    #[case(Platform::Linux)]
    fn chaque_action_a_au_moins_un_raccourci_par_defaut(#[case] platform: Platform) {
        let bindings = KeyBindings::defaults(platform);
        for action in Action::ALL {
            assert!(!bindings.chords_for(action).is_empty(), "{action}");
        }
    }

    #[test]
    fn un_remplacement_efface_les_raccourcis_par_defaut_de_l_action() {
        let (bindings, issues) =
            KeyBindings::with_overrides(Platform::Windows, &overrides(&[("copy", "Ctrl+Insert")]));
        assert!(issues.is_empty());
        assert_eq!(bindings.lookup(&chord("Ctrl+Shift+C")), None);
        assert_eq!(bindings.lookup(&chord("Ctrl+Insert")), Some(Action::Copy));
        assert_eq!(
            bindings.chords_for(Action::Copy),
            vec![chord("Ctrl+Insert")]
        );
    }

    #[test]
    fn plusieurs_entrees_d_une_action_s_ajoutent() {
        let (bindings, issues) = KeyBindings::with_overrides(
            Platform::Windows,
            &overrides(&[("copy", "Ctrl+Insert"), ("copy", "Ctrl+Shift+C")]),
        );
        assert!(issues.is_empty());
        assert_eq!(
            bindings.chords_for(Action::Copy),
            vec![chord("Ctrl+Insert"), chord("Ctrl+Shift+C")]
        );
    }

    #[rstest]
    #[case("none")]
    #[case("")]
    #[case(" NONE ")]
    fn none_retire_tous_les_raccourcis_de_l_action(#[case] text: &str) {
        let (bindings, issues) =
            KeyBindings::with_overrides(Platform::Linux, &overrides(&[("paste", text)]));
        assert!(issues.is_empty());
        assert!(bindings.chords_for(Action::Paste).is_empty());
    }

    #[test]
    fn une_action_inconnue_est_signalee_et_ignoree() {
        let (bindings, issues) =
            KeyBindings::with_overrides(Platform::Linux, &overrides(&[("copier", "Ctrl+C")]));
        assert_eq!(issues, vec![BindingIssue::UnknownAction("copier".into())]);
        assert_eq!(bindings, KeyBindings::defaults(Platform::Linux));
    }

    #[test]
    fn un_raccourci_illisible_garde_les_defauts_de_l_action() {
        let (bindings, issues) =
            KeyBindings::with_overrides(Platform::Linux, &overrides(&[("copy", "Hyper+C")]));
        assert_eq!(
            issues,
            vec![BindingIssue::BadChord {
                action: "copy".into(),
                text: "Hyper+C".into()
            }]
        );
        assert_eq!(bindings.lookup(&chord("Ctrl+Shift+C")), Some(Action::Copy));
    }

    #[test]
    fn un_raccourci_par_defaut_d_une_autre_action_est_repris_sans_message() {
        let (bindings, issues) = KeyBindings::with_overrides(
            Platform::Windows,
            &overrides(&[("paste", "Ctrl+Shift+C")]),
        );
        assert!(issues.is_empty());
        assert_eq!(bindings.lookup(&chord("Ctrl+Shift+C")), Some(Action::Paste));
    }

    #[test]
    fn deux_entrees_sur_le_meme_raccourci_la_premiere_gagne() {
        let (bindings, issues) = KeyBindings::with_overrides(
            Platform::Windows,
            &overrides(&[("copy", "Ctrl+Insert"), ("paste", "Ctrl+Insert")]),
        );
        assert_eq!(
            issues,
            vec![BindingIssue::Conflict {
                chord: chord("Ctrl+Insert"),
                first: Action::Copy,
                second: Action::Paste
            }]
        );
        assert_eq!(bindings.lookup(&chord("Ctrl+Insert")), Some(Action::Copy));
    }

    #[test]
    fn les_messages_des_problemes() {
        assert_eq!(
            BindingIssue::UnknownAction("copier".into()).to_string(),
            "action inconnue « copier »"
        );
        assert_eq!(
            BindingIssue::BadChord {
                action: "copy".into(),
                text: "Hyper+C".into()
            }
            .to_string(),
            "copy : « Hyper+C » n'est pas un raccourci"
        );
        assert_eq!(
            BindingIssue::Conflict {
                chord: chord("Ctrl+Insert"),
                first: Action::Copy,
                second: Action::Paste
            }
            .to_string(),
            "Ctrl+Insert est déjà lié à copy, ignoré pour paste"
        );
        assert_eq!(
            BadChord("Hyper+C".into()).to_string(),
            "« Hyper+C » n'est pas un raccourci (ex. Ctrl+Shift+C)"
        );
    }
}
