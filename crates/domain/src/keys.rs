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

/// Sous macOS, les touches Option qui servent d'Alt (`ESC` + la touche de
/// base) au lieu de composer un caractère (Option+e → « é »).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OptionAsAlt {
    /// Option compose (comportement de macOS).
    #[default]
    None,
    Left,
    Right,
    Both,
}

/// Une valeur de `macos.option_as_alt` qui n'existe pas.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("« {0} » inconnu (attendu : none, left, right ou both)")]
pub struct BadOptionAsAlt(pub String);

impl FromStr for OptionAsAlt {
    type Err = BadOptionAsAlt;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim().to_ascii_lowercase().as_str() {
            "none" => Ok(Self::None),
            "left" => Ok(Self::Left),
            "right" => Ok(Self::Right),
            "both" => Ok(Self::Both),
            _ => Err(BadOptionAsAlt(text.trim().to_string())),
        }
    }
}

impl OptionAsAlt {
    /// Option pressée de ce côté sert-elle d'Alt ? Seulement si le réglage
    /// le permet pour un côté pressé ; sinon Option compose un caractère
    /// et ne doit pas ajouter `ESC`.
    pub fn alt_applies(self, left_pressed: bool, right_pressed: bool) -> bool {
        let (left, right) = match self {
            Self::None => (false, false),
            Self::Left => (true, false),
            Self::Right => (false, true),
            Self::Both => (true, true),
        };
        (left && left_pressed) || (right && right_pressed)
    }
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
    Backspace,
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
const NAMES: [(&str, NamedKey); 15] = [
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
    ("Backspace", NamedKey::Backspace),
    ("Up", NamedKey::Up),
    ("Down", NamedKey::Down),
    ("Left", NamedKey::Left),
    ("Right", NamedKey::Right),
];

/// `c` en minuscule quand sa minuscule est un seul caractère, sinon `c`.
fn lowercase(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

/// La majuscule de `c` pour l'affichage, quand c'est un seul caractère qui
/// redonne `c` une fois rangé en minuscule (sinon `c` tel quel : « ß »).
fn display_char(c: char) -> char {
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(u), None) if lowercase(u) == c => u,
        _ => c,
    }
}

impl Key {
    /// `text` est déjà sans blancs autour : un caractère seul n'est donc
    /// jamais un blanc, et il ne contient « + » que s'il est « + ».
    fn parse(text: &str) -> Option<Self> {
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            return Some(Self::Char(lowercase(c)));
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
            Ok(n) if (1..=24).contains(&n) => Some(Self::Named(NamedKey::F(n))),
            _ => None,
        }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Char(' ') => f.write_str("Space"),
            Self::Char(c) => write!(f, "{}", display_char(*c)),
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

    /// La forme rangée, celle des liaisons : un caractère en minuscule,
    /// l'espace en `Space`.
    pub fn normalized(self) -> Self {
        let key = match self.key {
            Key::Char(' ') => Key::Named(NamedKey::Space),
            Key::Char(c) => Key::Char(lowercase(c)),
            named @ Key::Named(_) => named,
        };
        Self { key, ..self }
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
        // Un « + » final est la touche « + » (« + », « Ctrl++ », « Ctrl + + ») :
        // ce qui le précède est vide ou finit par le séparateur.
        let (mods_part, key_part) = match trimmed.strip_suffix('+') {
            Some(rest) if rest.trim_end().is_empty() => ("", "+"),
            Some(rest) => {
                let mods = rest.trim_end().strip_suffix('+').ok_or_else(bad)?;
                if mods.trim().is_empty() {
                    return Err(bad());
                }
                (mods, "+")
            }
            // « +C » : un séparateur sans modificateur devant est une faute.
            None => match trimmed.rsplit_once('+') {
                Some((mods, _)) if mods.trim().is_empty() => return Err(bad()),
                Some(parts) => parts,
                None => ("", trimmed),
            },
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
    /// Un onglet avec le profil par défaut.
    NewTab,
    /// Ferme le panneau actif (son onglet s'il est seul).
    ClosePane,
    NextTab,
    PreviousTab,
    /// Aller à l'onglet 1 à 9 : une variante par numéro, pour que chaque
    /// action ait un nom de configuration fixe (`tab_1`…`tab_9`) et qu'aucun
    /// numéro hors de 1 à 9 ne soit représentable. Voir [`Action::tab_number`].
    GoToTab1,
    GoToTab2,
    GoToTab3,
    GoToTab4,
    GoToTab5,
    GoToTab6,
    GoToTab7,
    GoToTab8,
    GoToTab9,
}

/// Les actions « aller à l'onglet n », rangées par numéro (n = rang + 1).
const GO_TO_TAB: [Action; 9] = [
    Action::GoToTab1,
    Action::GoToTab2,
    Action::GoToTab3,
    Action::GoToTab4,
    Action::GoToTab5,
    Action::GoToTab6,
    Action::GoToTab7,
    Action::GoToTab8,
    Action::GoToTab9,
];

impl Action {
    pub const ALL: [Self; 23] = [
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
        Self::NewTab,
        Self::ClosePane,
        Self::NextTab,
        Self::PreviousTab,
        Self::GoToTab1,
        Self::GoToTab2,
        Self::GoToTab3,
        Self::GoToTab4,
        Self::GoToTab5,
        Self::GoToTab6,
        Self::GoToTab7,
        Self::GoToTab8,
        Self::GoToTab9,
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
            Self::NewTab => "new_tab",
            Self::ClosePane => "close_pane",
            Self::NextTab => "next_tab",
            Self::PreviousTab => "previous_tab",
            Self::GoToTab1 => "tab_1",
            Self::GoToTab2 => "tab_2",
            Self::GoToTab3 => "tab_3",
            Self::GoToTab4 => "tab_4",
            Self::GoToTab5 => "tab_5",
            Self::GoToTab6 => "tab_6",
            Self::GoToTab7 => "tab_7",
            Self::GoToTab8 => "tab_8",
            Self::GoToTab9 => "tab_9",
        }
    }

    /// Le numéro (1 à 9) d'une action « aller à l'onglet n », sinon `None`.
    pub fn tab_number(self) -> Option<u8> {
        GO_TO_TAB
            .iter()
            .position(|a| *a == self)
            .and_then(|rank| u8::try_from(rank + 1).ok())
    }

    /// L'action « aller à l'onglet `n` », pour `n` de 1 à 9.
    pub fn go_to_tab(n: u8) -> Option<Self> {
        GO_TO_TAB.get(usize::from(n).checked_sub(1)?).copied()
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
    #[error("« {text} » n'est pas un raccourci (ex. Ctrl+Shift+C)")]
    BadChord { action: String, text: String },
    #[error("{chord} est déjà lié à {first}, ignoré pour {second}")]
    Conflict {
        chord: KeyChord,
        first: Action,
        second: Action,
    },
}

impl BindingIssue {
    /// L'action en cause, comme écrite dans [keys] (sans les blancs) : celle
    /// ignorée pour un conflit. Sert à retrouver la ligne de l'entrée.
    pub fn action(&self) -> &str {
        match self {
            Self::UnknownAction(name) => name,
            Self::BadChord { action, .. } => action,
            Self::Conflict { second, .. } => second.name(),
        }
    }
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
        let primary_shift = Mods {
            shift: true,
            ..primary
        };
        // Aller à l'onglet n : Alt+n hors macOS, jamais Ctrl+Alt+n (sous
        // Windows, AltGr arrive comme Ctrl+Alt : en AZERTY, AltGr+chiffre
        // donne ~ # { [ | ` \ ^ @). Cmd+n sur macOS.
        let go_to = if platform == Platform::MacOs {
            Mods::LOGO
        } else {
            Mods {
                alt: true,
                ..Mods::NONE
            }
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
            // Les onglets, comme Windows Terminal (Cmd au lieu de Ctrl sur macOS).
            (ch(primary_shift, 't'), Action::NewTab),
            (ch(primary_shift, 'w'), Action::ClosePane),
            // Ctrl+Tab partout : sur macOS, Cmd+Tab est au sélecteur d'apps.
            (named(Mods::CTRL, NamedKey::Tab), Action::NextTab),
            (named(Mods::CTRL_SHIFT, NamedKey::Tab), Action::PreviousTab),
        ];
        let go_to_tab = ('1'..='9')
            .zip(GO_TO_TAB)
            .map(|(digit, action)| (ch(go_to, digit), action));
        Self {
            by_chord: entries.into_iter().chain(go_to_tab).collect(),
        }
    }

    /// L'action de `chord` (rangé d'abord, voir [`KeyChord::normalized`]),
    /// s'il en a une. Sans action exacte, un caractère qui n'est pas une
    /// lettre est recherché aussi sans Maj (sur AZERTY, `0` et `+` demandent
    /// Maj) ; une lettre jamais.
    pub fn lookup(&self, chord: &KeyChord) -> Option<Action> {
        let chord = chord.normalized();
        if let Some(action) = self.by_chord.get(&chord) {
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

    /// Les défauts de `platform` modifiés par `overrides` : pour chaque
    /// action, la liste de ses raccourcis (`keys.copy = "Ctrl+Insert"` ou
    /// `["Ctrl+Insert", "Ctrl+Shift+C"]`), dans l'ordre du fichier, que
    /// l'infrastructure doit garder. Rend aussi les problèmes rencontrés.
    /// Voir les règles en tête de la Task 4 du plan du jalon 2.
    pub fn with_overrides(
        platform: Platform,
        overrides: &[(String, Vec<String>)],
    ) -> (Self, Vec<BindingIssue>) {
        let mut bindings = Self::defaults(platform);
        let mut issues = Vec::new();
        let mut overridden: Vec<Action> = Vec::new();
        let mut claimed: HashMap<KeyChord, Action> = HashMap::new();
        for (name, texts) in overrides {
            let Some(action) = Action::from_name(name) else {
                issues.push(BindingIssue::UnknownAction(name.trim().to_string()));
                continue;
            };
            // Une liste vide, « none » ou un blanc retirent les raccourcis ;
            // une entrée illisible ou en conflit ne compte pas.
            let mut replaces = texts.is_empty();
            let mut chords = Vec::new();
            for text in texts {
                let text = text.trim();
                if text.is_empty() || text.eq_ignore_ascii_case("none") {
                    replaces = true;
                    continue;
                }
                let Ok(chord) = text.parse::<KeyChord>() else {
                    issues.push(BindingIssue::BadChord {
                        action: action.name().to_string(),
                        text: text.to_string(),
                    });
                    continue;
                };
                match claimed.get(&chord) {
                    Some(&first) if first != action => issues.push(BindingIssue::Conflict {
                        chord,
                        first,
                        second: action,
                    }),
                    _ => {
                        replaces = true;
                        chords.push(chord);
                    }
                }
            }
            if replaces && !overridden.contains(&action) {
                bindings.by_chord.retain(|_, a| *a != action);
                overridden.push(action);
            }
            for chord in chords {
                claimed.insert(chord, action);
                bindings.by_chord.insert(chord, action);
            }
        }
        (bindings, issues)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[test]
    fn chaque_probleme_de_raccourci_nomme_son_action() {
        assert_eq!(
            BindingIssue::UnknownAction("copier".into()).action(),
            "copier"
        );
        assert_eq!(
            BindingIssue::BadChord {
                action: "paste".into(),
                text: "Ctrl+Truc".into()
            }
            .action(),
            "paste"
        );
        // Le conflit est rangé sous l'action ignorée.
        assert_eq!(
            BindingIssue::Conflict {
                chord: "Ctrl+Shift+C".parse().expect("raccourci"),
                first: Action::Copy,
                second: Action::Paste,
            }
            .action(),
            "paste"
        );
    }

    fn chord(text: &str) -> KeyChord {
        text.parse().expect("raccourci de test valide")
    }

    fn overrides(entries: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
        entries
            .iter()
            .map(|(a, chords)| {
                (
                    a.to_string(),
                    chords.iter().map(ToString::to_string).collect(),
                )
            })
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
    #[case("Ctrl+Tab", Mods::CTRL, Key::Named(NamedKey::Tab))]
    #[case("Ctrl+Shift+Tab", Mods::CTRL_SHIFT, Key::Named(NamedKey::Tab))]
    #[case("Ctrl+Alt+1", Mods { ctrl: true, alt: true, ..Mods::NONE }, Key::Char('1'))]
    #[case("Alt+Cmd+9", Mods { alt: true, logo: true, ..Mods::NONE }, Key::Char('9'))]
    #[case("Shift+Cmd+Tab", Mods { shift: true, logo: true, ..Mods::NONE }, Key::Named(NamedKey::Tab))]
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
    #[case("F+4")]
    #[case("++")]
    #[case("Ctrl+++")]
    #[case("Ctrl + ")]
    #[case("+C")]
    #[case(" + C")]
    #[case("Ctrl++C")]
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
    #[case("Ctrl+Backspace")]
    #[case("Ctrl+Shift+Tab")]
    #[case("Ctrl+Alt+1")]
    #[case("Shift+Alt+Super+9")]
    fn un_raccourci_s_ecrit_comme_il_se_lit(#[case] text: &str) {
        assert_eq!(chord(text).to_string(), text);
    }

    #[test]
    fn action_all_contient_chaque_action_une_fois() {
        // Ce `match` sans `_` ne compile plus quand une action est ajoutée :
        // il faut alors l'ajouter ici et dans `Action::ALL`.
        fn rang(action: Action) -> usize {
            match action {
                Action::Copy => 0,
                Action::Paste => 1,
                Action::ScrollPageUp => 2,
                Action::ScrollPageDown => 3,
                Action::ScrollToTop => 4,
                Action::ScrollToBottom => 5,
                Action::FontLarger => 6,
                Action::FontSmaller => 7,
                Action::FontReset => 8,
                Action::OpenSettings => 9,
                Action::NewTab => 10,
                Action::ClosePane => 11,
                Action::NextTab => 12,
                Action::PreviousTab => 13,
                Action::GoToTab1 => 14,
                Action::GoToTab2 => 15,
                Action::GoToTab3 => 16,
                Action::GoToTab4 => 17,
                Action::GoToTab5 => 18,
                Action::GoToTab6 => 19,
                Action::GoToTab7 => 20,
                Action::GoToTab8 => 21,
                Action::GoToTab9 => 22,
            }
        }
        assert_eq!(Action::ALL.len(), 23);
        for (index, action) in Action::ALL.into_iter().enumerate() {
            assert_eq!(rang(action), index, "{action}");
        }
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
    #[case(Action::NewTab, "new_tab")]
    #[case(Action::ClosePane, "close_pane")]
    #[case(Action::NextTab, "next_tab")]
    #[case(Action::PreviousTab, "previous_tab")]
    #[case(Action::GoToTab1, "tab_1")]
    #[case(Action::GoToTab5, "tab_5")]
    #[case(Action::GoToTab9, "tab_9")]
    fn les_noms_des_actions_des_onglets(#[case] action: Action, #[case] name: &str) {
        assert_eq!(action.name(), name);
        assert_eq!(Action::from_name(name), Some(action));
    }

    #[test]
    fn tab_0_et_tab_10_n_existent_pas() {
        assert_eq!(Action::from_name("tab_0"), None);
        assert_eq!(Action::from_name("tab_10"), None);
    }

    #[test]
    fn le_numero_d_onglet_des_actions_aller_a() {
        let numbers: Vec<(Action, u8)> = Action::ALL
            .into_iter()
            .filter_map(|a| a.tab_number().map(|n| (a, n)))
            .collect();
        assert_eq!(numbers.len(), 9);
        for (n, (action, number)) in (1..=9).zip(numbers) {
            assert_eq!(number, n);
            assert_eq!(action.name(), format!("tab_{n}"));
            assert_eq!(Action::go_to_tab(n), Some(action));
        }
        assert_eq!(Action::go_to_tab(0), None);
        assert_eq!(Action::go_to_tab(10), None);
        assert_eq!(Action::NewTab.tab_number(), None);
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
    #[case(Platform::MacOs, "Cmd+Shift+C", None)]
    #[case(Platform::MacOs, "Shift+Cmd+V", None)]
    #[case(Platform::Windows, "Ctrl+Shift+T", Some(Action::NewTab))]
    #[case(Platform::Linux, "Ctrl+Shift+W", Some(Action::ClosePane))]
    #[case(Platform::Windows, "Ctrl+Tab", Some(Action::NextTab))]
    #[case(Platform::Windows, "Ctrl+Shift+Tab", Some(Action::PreviousTab))]
    #[case(Platform::Windows, "Alt+1", Some(Action::GoToTab1))]
    #[case(Platform::Linux, "Alt+9", Some(Action::GoToTab9))]
    #[case(Platform::Linux, "Ctrl+Alt+1", None)]
    #[case(Platform::Windows, "Alt+0", None)]
    #[case(Platform::Windows, "Ctrl+T", None)]
    #[case(Platform::Windows, "Ctrl+1", None)]
    #[case(Platform::MacOs, "Shift+Cmd+T", Some(Action::NewTab))]
    #[case(Platform::MacOs, "Shift+Cmd+W", Some(Action::ClosePane))]
    // Cmd+Tab est au sélecteur d'apps de macOS : Ctrl+Tab partout.
    #[case(Platform::MacOs, "Ctrl+Tab", Some(Action::NextTab))]
    #[case(Platform::MacOs, "Ctrl+Shift+Tab", Some(Action::PreviousTab))]
    #[case(Platform::MacOs, "Cmd+Tab", None)]
    #[case(Platform::MacOs, "Shift+Cmd+Tab", None)]
    #[case(Platform::Linux, "Ctrl+Shift+Tab", Some(Action::PreviousTab))]
    #[case(Platform::MacOs, "Cmd+5", Some(Action::GoToTab5))]
    #[case(Platform::MacOs, "Cmd+9", Some(Action::GoToTab9))]
    #[case(Platform::MacOs, "Alt+Cmd+5", None)]
    #[case(Platform::MacOs, "Alt+5", None)]
    #[case(Platform::MacOs, "Ctrl+Shift+T", None)]
    // Sur AZERTY, les chiffres demandent Maj : recherchés aussi sans.
    #[case(Platform::Windows, "Shift+Alt+3", Some(Action::GoToTab3))]
    #[case(Platform::MacOs, "Shift+Cmd+3", Some(Action::GoToTab3))]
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

    #[rstest]
    #[case(Platform::Windows)]
    #[case(Platform::MacOs)]
    #[case(Platform::Linux)]
    fn aucun_raccourci_par_defaut_n_en_ecrase_un_autre(#[case] platform: Platform) {
        // `defaults` range ses entrées dans une table : un doublon y
        // disparaîtrait sans bruit. 12 entrées d'avant le jalon 6 et 13 pour
        // les onglets.
        assert_eq!(KeyBindings::defaults(platform).by_chord.len(), 25);
    }

    /// Sous Windows, AltGr arrive comme Ctrl+Alt : AltGr+chiffre (avec ou
    /// sans Maj) ne doit déclencher aucune action, sinon en AZERTY les
    /// caractères ~ # { [ | ` \ ^ @ ne seraient plus saisissables.
    #[test]
    fn altgr_chiffre_ne_declenche_aucune_action_sous_windows() {
        let bindings = KeyBindings::defaults(Platform::Windows);
        for digit in '0'..='9' {
            for prefix in ["Ctrl+Alt+", "Ctrl+Shift+Alt+"] {
                let text = format!("{prefix}{digit}");
                assert_eq!(bindings.lookup(&chord(&text)), None, "{text}");
            }
        }
    }

    #[test]
    fn une_touche_reaffectee_a_un_onglet_libere_l_ancienne() {
        let (bindings, issues) = KeyBindings::with_overrides(
            Platform::Windows,
            &overrides(&[("next_tab", &["Ctrl+PageDown"]), ("new_tab", &["Ctrl+Tab"])]),
        );
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(bindings.lookup(&chord("Ctrl+Tab")), Some(Action::NewTab));
        assert_eq!(bindings.lookup(&chord("Ctrl+Shift+T")), None);
        assert_eq!(
            bindings.lookup(&chord("Ctrl+PageDown")),
            Some(Action::NextTab)
        );
        assert_eq!(
            bindings.chords_for(Action::NextTab),
            vec![chord("Ctrl+PageDown")]
        );
    }

    #[test]
    fn un_raccourci_d_onglet_repris_par_une_autre_action_est_libere() {
        let (bindings, issues) =
            KeyBindings::with_overrides(Platform::Linux, &overrides(&[("copy", &["Alt+1"])]));
        assert!(issues.is_empty());
        assert_eq!(bindings.lookup(&chord("Alt+1")), Some(Action::Copy));
        assert!(bindings.chords_for(Action::GoToTab1).is_empty());
    }

    #[test]
    fn un_remplacement_efface_les_raccourcis_par_defaut_de_l_action() {
        let (bindings, issues) = KeyBindings::with_overrides(
            Platform::Windows,
            &overrides(&[("copy", &["Ctrl+Insert"])]),
        );
        assert!(issues.is_empty());
        assert_eq!(bindings.lookup(&chord("Ctrl+Shift+C")), None);
        assert_eq!(bindings.lookup(&chord("Ctrl+Insert")), Some(Action::Copy));
        assert_eq!(
            bindings.chords_for(Action::Copy),
            vec![chord("Ctrl+Insert")]
        );
    }

    #[test]
    fn une_lettre_remplacee_ne_se_reessaie_pas_sans_maj() {
        let (bindings, issues) =
            KeyBindings::with_overrides(Platform::Linux, &overrides(&[("copy", &["Ctrl+C"])]));
        assert!(issues.is_empty());
        assert_eq!(bindings.lookup(&chord("Ctrl+C")), Some(Action::Copy));
        assert_eq!(bindings.lookup(&chord("Ctrl+Shift+C")), None);
    }

    #[test]
    fn plusieurs_entrees_d_une_action_s_ajoutent() {
        let (bindings, issues) = KeyBindings::with_overrides(
            Platform::Windows,
            &overrides(&[("copy", &["Ctrl+Insert", "Ctrl+Shift+C"])]),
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
            KeyBindings::with_overrides(Platform::Linux, &overrides(&[("paste", &[text])]));
        assert!(issues.is_empty());
        assert!(bindings.chords_for(Action::Paste).is_empty());
    }

    #[test]
    fn une_action_inconnue_est_signalee_et_ignoree() {
        let (bindings, issues) =
            KeyBindings::with_overrides(Platform::Linux, &overrides(&[("copier", &["Ctrl+C"])]));
        assert_eq!(issues, vec![BindingIssue::UnknownAction("copier".into())]);
        assert_eq!(bindings, KeyBindings::defaults(Platform::Linux));
    }

    #[test]
    fn un_raccourci_illisible_garde_les_defauts_de_l_action() {
        let (bindings, issues) =
            KeyBindings::with_overrides(Platform::Linux, &overrides(&[("copy", &["Hyper+C"])]));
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
            &overrides(&[("paste", &["Ctrl+Shift+C"])]),
        );
        assert!(issues.is_empty());
        assert_eq!(bindings.lookup(&chord("Ctrl+Shift+C")), Some(Action::Paste));
    }

    #[test]
    fn deux_entrees_sur_le_meme_raccourci_la_premiere_gagne() {
        let (bindings, issues) = KeyBindings::with_overrides(
            Platform::Windows,
            &overrides(&[("copy", &["Ctrl+Insert"]), ("paste", &["Ctrl+Insert"])]),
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
        // L'entrée en conflit est ignorée comme une illisible : coller garde
        // ses raccourcis par défaut.
        assert_eq!(
            bindings.chords_for(Action::Paste),
            vec![chord("Ctrl+Shift+V"), chord("Shift+Insert")]
        );
    }

    #[test]
    fn une_entree_valide_apres_un_conflit_efface_les_defauts() {
        let (bindings, issues) = KeyBindings::with_overrides(
            Platform::Windows,
            &overrides(&[
                ("copy", &["Ctrl+Insert"]),
                ("paste", &["Ctrl+Insert", "Alt+V"]),
            ]),
        );
        assert_eq!(issues.len(), 1);
        assert_eq!(bindings.chords_for(Action::Paste), vec![chord("Alt+V")]);
    }

    #[test]
    fn une_liste_vide_retire_tous_les_raccourcis_de_l_action() {
        let (bindings, issues) =
            KeyBindings::with_overrides(Platform::Linux, &overrides(&[("paste", &[])]));
        assert!(issues.is_empty());
        assert!(bindings.chords_for(Action::Paste).is_empty());
    }

    #[test]
    fn none_puis_un_raccourci_ne_garde_que_le_raccourci() {
        let (bindings, issues) = KeyBindings::with_overrides(
            Platform::Linux,
            &overrides(&[("paste", &["none", "Alt+V"])]),
        );
        assert!(issues.is_empty());
        assert_eq!(bindings.chords_for(Action::Paste), vec![chord("Alt+V")]);
    }

    #[test]
    fn les_actions_suivent_l_ordre_de_la_liste() {
        // Paste vient en premier : c'est lui qui garde Ctrl+Insert.
        let (bindings, issues) = KeyBindings::with_overrides(
            Platform::Linux,
            &overrides(&[("paste", &["Ctrl+Insert"]), ("copy", &["Ctrl+Insert"])]),
        );
        assert_eq!(
            issues,
            vec![BindingIssue::Conflict {
                chord: chord("Ctrl+Insert"),
                first: Action::Paste,
                second: Action::Copy
            }]
        );
        assert_eq!(bindings.lookup(&chord("Ctrl+Insert")), Some(Action::Paste));
        assert_eq!(bindings.lookup(&chord("Ctrl+Shift+C")), Some(Action::Copy));
    }

    #[rstest]
    #[case(Mods::CTRL_SHIFT, Key::Char('C'), Some(Action::Copy))]
    #[case(Mods::CTRL_SHIFT, Key::Char('V'), Some(Action::Paste))]
    #[case(Mods::CTRL, Key::Char('C'), None)]
    fn la_recherche_range_les_lettres_en_minuscules(
        #[case] mods: Mods,
        #[case] key: Key,
        #[case] expected: Option<Action>,
    ) {
        let bindings = KeyBindings::defaults(Platform::Linux);
        assert_eq!(bindings.lookup(&KeyChord::new(mods, key)), expected);
    }

    #[test]
    fn la_recherche_lit_un_espace_comme_space() {
        let (bindings, _) =
            KeyBindings::with_overrides(Platform::Linux, &overrides(&[("copy", &["Ctrl+Space"])]));
        let espace = KeyChord::new(Mods::CTRL, Key::Char(' '));
        assert_eq!(bindings.lookup(&espace), Some(Action::Copy));
    }

    #[rstest]
    #[case("+", Mods::NONE)]
    #[case(" + ", Mods::NONE)]
    #[case("Ctrl + +", Mods::CTRL)]
    #[case("Ctrl+Shift++", Mods::CTRL_SHIFT)]
    fn la_touche_plus_se_lit(#[case] text: &str, #[case] mods: Mods) {
        assert_eq!(
            text.parse::<KeyChord>(),
            Ok(KeyChord::new(mods, Key::Char('+')))
        );
    }

    #[rstest]
    #[case(Key::Char(' '), "Space")]
    #[case(Key::Char('ß'), "ß")]
    #[case(Key::Char('é'), "É")]
    #[case(Key::Char('ſ'), "ſ")]
    fn l_ecriture_d_une_touche_caractere(#[case] key: Key, #[case] text: &str) {
        assert_eq!(key.to_string(), text);
    }

    /// Toutes les touches nommées et tous les caractères ASCII imprimables,
    /// seuls et avec Ctrl.
    fn toutes_les_touches() -> Vec<Key> {
        let mut keys: Vec<Key> = NAMES.iter().map(|(_, k)| Key::Named(*k)).collect();
        keys.extend((1..=24).map(|n| Key::Named(NamedKey::F(n))));
        keys.extend((' '..='~').map(Key::Char));
        keys
    }

    #[test]
    fn chaque_touche_s_ecrit_comme_elle_se_lit() {
        for key in toutes_les_touches() {
            for mods in [Mods::NONE, Mods::CTRL] {
                let original = KeyChord::new(mods, key);
                let text = original.to_string();
                let parsed: KeyChord = text
                    .parse()
                    .unwrap_or_else(|e| panic!("{original:?} s'écrit « {text} » : {e}"));
                // Lu, un caractère est rangé en minuscule et l'espace devient Space.
                assert_eq!(parsed, original.normalized(), "« {text} »");
                assert_eq!(parsed.to_string(), text);
            }
        }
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
            // L'action est dans la clé du problème (`keys.copy`).
            "« Hyper+C » n'est pas un raccourci (ex. Ctrl+Shift+C)"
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

    #[rstest]
    #[case(OptionAsAlt::None, true, false, false)]
    #[case(OptionAsAlt::None, false, true, false)]
    #[case(OptionAsAlt::Left, true, false, true)]
    #[case(OptionAsAlt::Left, false, true, false)]
    #[case(OptionAsAlt::Right, true, false, false)]
    #[case(OptionAsAlt::Right, false, true, true)]
    #[case(OptionAsAlt::Both, true, false, true)]
    #[case(OptionAsAlt::Both, false, true, true)]
    #[case(OptionAsAlt::Left, true, true, true)]
    #[case(OptionAsAlt::Right, true, true, true)]
    #[case(OptionAsAlt::Both, false, false, false)]
    fn option_sert_d_alt_seulement_du_cote_regle(
        #[case] option: OptionAsAlt,
        #[case] left: bool,
        #[case] right: bool,
        #[case] expected: bool,
    ) {
        assert_eq!(option.alt_applies(left, right), expected);
    }
}
