# Jalon 3a — Session locale sans fenêtre : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Un vrai shell dans un PTY, émulé par `alacritty_terminal`, derrière les ports `TerminalSession`/`SessionFactory`/`ShellDetector`, avec l'encodage VT du clavier, le tout testé sans fenêtre.

**Architecture:** Le jalon 3 se découpe en trois plans : **3a** (celui-ci : session locale, détection des shells, encodage du clavier), **3b** (polices, atlas et rendu wgpu de la grille, sur la fausse session), **3c** (branchement : clavier winit, redimensionnement, `Notify` → `EventLoopProxy`). Ici : l'encodage des touches est une règle pure du domaine (`domain::vt`) ; le port `TerminalSession` gagne `send_key` (la session connaît les modes du terminal) et `close` ; l'infrastructure implémente la session avec portable-pty et nos propres fils (lecture, analyse, écriture, attente de l'enfant), et copie la grille d'alacritty dans `GridBuffer`.

**Tech Stack:** Rust 1.95, alacritty_terminal 0.26 (`default-features = false`), portable-pty 0.9, rstest.

**Références :** `docs/BRIEF.md` (Architecture clean, Fils d'exécution), `docs/superpowers/notes-api-jalon-3.md` (**faits d'API vérifiés : à lire avant d'écrire du code d'infrastructure**), `docs/superpowers/notes-jalons-3-4.md` (section Sessions). Essais compilés (copiés dans le dépôt, hors workspace) : `docs/superpowers/essais-api/{term_probe.rs,pty_fast.rs}`.

**Environnement :** préfixer cargo par `RUSTC_WRAPPER=` (sccache absent). Git Bash sous Windows. Fins de ligne LF. Commits `git commit -m "…" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"`. Ne pas pousser.

**Si une API diffère de ce plan :** suivre `notes-api-jalon-3.md` et les sources dans `~/.cargo/registry/src/*/`, adapter le minimum, et le signaler dans le rapport. Ne jamais affaiblir un test.

**Fini quand :** les tests passent sur Windows (et en CI sur Linux et macOS), dont un test d'intégration qui lance un vrai shell, lit sa sortie dans la grille, le redimensionne et relève son code de sortie.

---

## Structure des fichiers

| Fichier | Rôle |
| --- | --- |
| `crates/domain/src/keys.rs` | + `NamedKey::Backspace` |
| `crates/domain/src/vt.rs` | `KeyInput`, `TermModes`, `encode_key` (xterm) |
| `crates/application/src/ports.rs` | `TerminalSession::send_key`, `close` |
| `crates/application/src/fakes.rs` | les faux suivent |
| `crates/infrastructure/src/term_grid.rs` | `TermDims`, copie `Term` → `GridBuffer` (couleurs, attributs, curseur) |
| `crates/infrastructure/src/local_session.rs` | `LocalSessionFactory`, `LocalSession` et leurs fils |
| `crates/infrastructure/src/shell_detector.rs` | `SystemShellDetector` |
| `crates/infrastructure/tests/session_locale.rs` | vrai shell de bout en bout |

---

### Task 1 : `Backspace` et l'encodage VT (domain)

Règles (xterm) — `m = 1 + Maj + 2·Alt + 4·Ctrl` ; la touche logo n'est jamais envoyée (raccourcis de l'app) :
- Flèches `A B C D`, Début `H`, Fin `F` : sans modificateur `ESC [ X`, ou `ESC O X` en mode curseur application ; avec modificateurs `ESC [ 1 ; m X`.
- Insert 2, Suppr 3, PageUp 5, PageDown 6 : `ESC [ n ~`, avec modificateurs `ESC [ n ; m ~`.
- F1–F4 (`P Q R S`) : `ESC O X`, avec modificateurs `ESC [ 1 ; m X`. F5–F12 : `ESC [ n ~` avec n = 15 17 18 19 20 21 23 24, modificateurs `ESC [ n ; m ~`. F13 et au-delà : rien.
- Entrée `\r`, Tab `\t` (Maj+Tab `ESC [ Z`), Échap `ESC`, Retour arrière `0x7f` (Ctrl : `0x08`), Espace `' '` (Ctrl : `0x00`). Alt préfixe `ESC`.
- Caractère avec Ctrl : lettre → `lettre & 0x1f` ; `@ 2 espace` → 0 ; `[ 3` → 0x1b ; `\ 4` → 0x1c ; `] 5` → 0x1d ; `^ 6` → 0x1e ; `_ - 7 /` → 0x1f ; `? 8` → 0x7f ; sinon le texte. Alt préfixe `ESC`.
- Ctrl+Alt avec un texte imprimable (AltGr sous Windows) : le texte tel quel.
- Caractère sans Ctrl : le texte produit (`text`), sinon le caractère ; Alt préfixe `ESC`.

**Files:** Modify `crates/domain/src/keys.rs`, `crates/domain/src/lib.rs` ; Create `crates/domain/src/vt.rs`.

- [ ] **Step 1 : `Backspace`** — ajouter `Backspace` à `NamedKey` et `("Backspace", NamedKey::Backspace)` à `NAMES` (taille 15). Ajouter `#[case("Ctrl+Backspace")]` au test d'aller-retour existant et vérifier que le test exhaustif des touches nommées le couvre (l'ajouter à sa liste si elle est écrite à la main). `RUSTC_WRAPPER= cargo test -p domain keys` : PASS.

- [ ] **Step 2 : tests de `vt.rs`** (rouges) — `pub mod vt;` dans `lib.rs`.

```rust
//! Encodage des touches en octets pour le shell (conventions xterm).

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{Key, Mods, NamedKey};
    use rstest::rstest;

    const ALT: Mods = Mods { alt: true, ..Mods::NONE };
    const CTRL_ALT: Mods = Mods { ctrl: true, alt: true, ..Mods::NONE };
    const NORMAL: TermModes = TermModes { app_cursor: false };
    const APP: TermModes = TermModes { app_cursor: true };

    fn named(key: NamedKey, mods: Mods) -> KeyInput {
        KeyInput { key: Key::Named(key), mods, text: None }
    }

    fn ch(c: char, mods: Mods, text: Option<&str>) -> KeyInput {
        KeyInput { key: Key::Char(c), mods, text: text.map(str::to_string) }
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
        assert_eq!(enc(named(key, mods), modes), Some(expected.as_bytes().to_vec()));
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
        assert_eq!(enc(ch(c, mods, text), NORMAL), Some(expected.as_bytes().to_vec()));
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
```

Run `RUSTC_WRAPPER= cargo test -p domain vt` : FAIL (compilation).

- [ ] **Step 3 : implémenter** (au-dessus de `#[cfg(test)]`) :

```rust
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
```

Note sur AltGr : Ctrl+Alt+C sans texte (ou avec le texte « c ») est un vrai raccourci : `ESC` + `0x03`. Avec un texte différent de la touche (`€` sur `e`, `~` sur `2`), c'est AltGr : le texte seul.

- [ ] **Step 4 :** `RUSTC_WRAPPER= cargo test -p domain` : PASS ; `cargo clippy -p domain --all-targets -- -D warnings` propre.
- [ ] **Step 5 : Commit** `feat(domain): encodage VT des touches (xterm) et touche Backspace`

---

### Task 2 : le port gagne `send_key` et `close` (application)

**Files:** Modify `crates/application/src/ports.rs`, `fakes.rs`, `tests/session_en_memoire.rs`.

- [ ] **Step 1 : ports** — dans `TerminalSession`, après `write` :

```rust
    /// Envoie une touche, encodée selon les modes courants du terminal
    /// (flèches en mode curseur application…). Ne bloque jamais.
    fn send_key(&mut self, input: &KeyInput) -> Result<(), SessionError>;
```
et à la fin :
```rust
    /// Arrête le processus (fermeture du panneau). Ne bloque pas : la fin
    /// est signalée comme d'habitude par [`Notify`] et `exit_status`.
    fn close(&mut self);
```
(`use domain::vt::KeyInput;`)

- [ ] **Step 2 : test du faux** (rouge) — dans `tests/session_en_memoire.rs`, un nouveau test :

```rust
#[test]
fn une_touche_et_la_fermeture_passent_par_la_session() {
    let mut factory = FakeSessionFactory::default();
    let notify = Arc::new(CountingNotify::default());
    let mut session = factory
        .open(&Profile::new("sh", "/bin/sh"), GridSize { cols: 10, rows: 2 }, notify.clone())
        .expect("ouverture");
    let key = |c: char| KeyInput { key: Key::Char(c), mods: Mods::NONE, text: Some(c.to_string()) };
    session.send_key(&key('o')).expect("touche");
    session.send_key(&key('k')).expect("touche");
    let mut grid = GridBuffer::new(GridSize { cols: 10, rows: 2 });
    session.snapshot_into(&mut grid);
    assert_eq!(grid.row_text(0), "ok");

    session.close();
    assert!(session.exit_status().is_some());
    assert_eq!(session.write(b"x"), Err(SessionError::Exited));
}
```
(imports : `application::ports::SessionFactory`, `domain::keys::{Key, Mods}`, `domain::vt::KeyInput`, `application::errors::SessionError`). Run : FAIL (compilation).

- [ ] **Step 3 : faux** — `FakeSession` :
```rust
    fn send_key(&mut self, input: &KeyInput) -> Result<(), SessionError> {
        match encode_key(input, TermModes::default()) {
            Some(bytes) => self.write(&bytes),
            None => Ok(()),
        }
    }

    fn close(&mut self) {
        {
            let mut screen = lock(&self.screen);
            if screen.exit.is_none() {
                screen.exit = Some(ExitStatus { code: None });
            }
        }
        self.notify.notify();
    }
```
- [ ] **Step 4 :** `RUSTC_WRAPPER= cargo test -p application` et clippy `--all-features` : PASS.
- [ ] **Step 5 : Commit** `feat(application): TerminalSession::send_key et close`

---

### Task 3 : copier la grille d'alacritty (infrastructure/term_grid.rs)

Une fonction pure, testée en nourrissant un `Term` avec des octets (sans PTY).

**Files:** Modify `crates/infrastructure/Cargo.toml`, `src/lib.rs` ; Create `src/term_grid.rs`. Workspace `Cargo.toml` : ajouter `alacritty_terminal = { version = "0.26", default-features = false }` et `portable-pty = "0.9"` à `[workspace.dependencies]`.

- [ ] **Step 1 : manifeste** — `crates/infrastructure/Cargo.toml` :
```toml
[dependencies]
domain.workspace = true
application.workspace = true
alacritty_terminal.workspace = true
portable-pty.workspace = true
log.workspace = true

[dev-dependencies]
application = { workspace = true, features = ["fakes"] }
rstest.workspace = true
```
`lib.rs` :
```rust
//! Adaptateurs des ports de l'application.

pub mod local_session;
pub mod shell_detector;
mod term_grid;
```
(créer `local_session.rs` et `shell_detector.rs` vides avec un commentaire de module pour l'instant ; ils sont écrits aux Tasks 4 et 5.)

- [ ] **Step 2 : tests** (rouges) — `src/term_grid.rs` :

```rust
//! Copie des lignes visibles d'un `Term` d'alacritty dans un `GridBuffer`.
//! Les types d'alacritty ne sortent pas de ce module et de `local_session`.

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
    use application::grid::{CellColor, CellFlags, CursorShape};
    use domain::color::Rgb;

    fn term(cols: usize, rows: usize, bytes: &[u8]) -> Term<VoidListener> {
        let mut term = Term::new(Config::default(), &TermDims { cols, rows }, VoidListener);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut term, bytes);
        term
    }

    fn grid_of(term: &Term<VoidListener>) -> GridBuffer {
        let mut grid = GridBuffer::new(GridSize { cols: 1, rows: 1 });
        snapshot(term, &mut grid);
        grid
    }

    #[test]
    fn le_texte_arrive_dans_la_grille() {
        let grid = grid_of(&term(20, 3, b"bonjour\r\nlicorne"));
        assert_eq!(grid.size(), GridSize { cols: 20, rows: 3 });
        assert_eq!(grid.row_text(0), "bonjour");
        assert_eq!(grid.row_text(1), "licorne");
        assert_eq!((grid.cursor.row, grid.cursor.col), (1, 7));
        assert!(grid.cursor.visible);
    }

    #[test]
    fn les_couleurs_sont_symboliques() {
        let grid = grid_of(&term(20, 1, b"\x1b[31;44ma\x1b[0mb\x1b[38;5;200mc\x1b[38;2;1;2;3md"));
        let cell = |col| *grid.cell(0, col).expect("cellule");
        assert_eq!(cell(0).fg, CellColor::Indexed(1));
        assert_eq!(cell(0).bg, CellColor::Indexed(4));
        assert_eq!(cell(1).fg, CellColor::Default);
        assert_eq!(cell(1).bg, CellColor::Default);
        assert_eq!(cell(2).fg, CellColor::Indexed(200));
        assert_eq!(cell(3).fg, CellColor::Rgb(Rgb { r: 1, g: 2, b: 3 }));
    }

    #[test]
    fn les_attributs_suivent() {
        let grid = grid_of(&term(10, 1, b"\x1b[1;3;4;7;9ma\x1b[0m\x1b[2mb"));
        let a = grid.cell(0, 0).expect("cellule").flags;
        for flag in [CellFlags::BOLD, CellFlags::ITALIC, CellFlags::UNDERLINE, CellFlags::INVERSE, CellFlags::STRIKE] {
            assert!(a.contains(flag));
        }
        assert!(grid.cell(0, 1).expect("cellule").flags.contains(CellFlags::DIM));
    }

    #[test]
    fn un_caractere_large_occupe_deux_cellules() {
        let grid = grid_of(&term(10, 1, "a漢b".as_bytes()));
        assert!(grid.cell(0, 1).expect("cellule").flags.contains(CellFlags::WIDE));
        assert!(grid.cell(0, 2).expect("cellule").flags.contains(CellFlags::WIDE_SPACER));
        assert_eq!(grid.row_text(0), "a漢b");
    }

    #[test]
    fn la_forme_du_curseur_et_son_clignotement() {
        let grid = grid_of(&term(10, 1, b"\x1b[5 q"));
        assert_eq!(grid.cursor.shape, CursorShape::Bar);
        assert!(grid.cursor.blinking);
        let grid = grid_of(&term(10, 1, b"\x1b[?25l"));
        assert!(!grid.cursor.visible);
    }

    #[test]
    fn la_grille_suit_la_taille_du_terminal() {
        let mut t = term(10, 2, b"x");
        let mut grid = grid_of(&t);
        t.resize(TermDims { cols: 30, rows: 5 });
        snapshot(&t, &mut grid);
        assert_eq!(grid.size(), GridSize { cols: 30, rows: 5 });
        assert_eq!(grid.row_text(0), "x");
    }

    #[test]
    fn le_mode_curseur_application_se_lit() {
        assert!(!modes(&term(10, 1, b"")).app_cursor);
        assert!(modes(&term(10, 1, b"\x1b[?1h")).app_cursor);
    }
}
```

Si `VoidListener` n'existe pas dans 0.26, définir dans le module de tests `struct Silent; impl EventListener for Silent {}`.

Run : FAIL (compilation).

- [ ] **Step 3 : implémenter** (au-dessus de `#[cfg(test)]`) :

```rust
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{point_to_viewport, TermMode};
use alacritty_terminal::vte::ansi::{Color, CursorShape as AlacShape, NamedColor};
use alacritty_terminal::Term;
use application::grid::{Cell, CellColor, CellFlags, CursorShape, GridBuffer};
use domain::color::Rgb;
use domain::grid::GridSize;
use domain::vt::TermModes;

/// La taille d'un terminal, en cellules, pour alacritty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TermDims {
    pub cols: usize,
    pub rows: usize,
}

impl TermDims {
    pub fn of(size: GridSize) -> Self {
        Self { cols: usize::from(size.cols.max(1)), rows: usize::from(size.rows.max(1)) }
    }
}

impl Dimensions for TermDims {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

fn clamp(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX).max(1)
}

/// La couleur symbolique, et si elle demande l'atténuation (`Dim*`).
fn map_color(color: Color) -> (CellColor, bool) {
    match color {
        Color::Spec(rgb) => (CellColor::Rgb(Rgb { r: rgb.r, g: rgb.g, b: rgb.b }), false),
        Color::Indexed(i) => (CellColor::Indexed(i), false),
        Color::Named(named) => match named {
            NamedColor::Foreground
            | NamedColor::Background
            | NamedColor::Cursor
            | NamedColor::BrightForeground => (CellColor::Default, false),
            NamedColor::DimForeground => (CellColor::Default, true),
            NamedColor::DimBlack => (CellColor::Indexed(0), true),
            NamedColor::DimRed => (CellColor::Indexed(1), true),
            NamedColor::DimGreen => (CellColor::Indexed(2), true),
            NamedColor::DimYellow => (CellColor::Indexed(3), true),
            NamedColor::DimBlue => (CellColor::Indexed(4), true),
            NamedColor::DimMagenta => (CellColor::Indexed(5), true),
            NamedColor::DimCyan => (CellColor::Indexed(6), true),
            NamedColor::DimWhite => (CellColor::Indexed(7), true),
            // Black (0) … BrightWhite (15).
            other => (CellColor::Indexed(u8::try_from(other as usize).unwrap_or(7)), false),
        },
    }
}

fn map_flags(flags: Flags) -> CellFlags {
    let pairs = [
        (Flags::BOLD, CellFlags::BOLD),
        (Flags::ITALIC, CellFlags::ITALIC),
        (Flags::ALL_UNDERLINES, CellFlags::UNDERLINE),
        (Flags::INVERSE, CellFlags::INVERSE),
        (Flags::DIM, CellFlags::DIM),
        (Flags::STRIKEOUT, CellFlags::STRIKE),
        (Flags::HIDDEN, CellFlags::HIDDEN),
        (Flags::WIDE_CHAR, CellFlags::WIDE),
        (Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER, CellFlags::WIDE_SPACER),
    ];
    let mut out = CellFlags::empty();
    for (theirs, ours) in pairs {
        if flags.intersects(theirs) {
            out.insert(ours);
        }
    }
    out
}

/// Les modes qui changent l'encodage des touches.
pub(crate) fn modes<L>(term: &Term<L>) -> TermModes {
    TermModes { app_cursor: term.mode().contains(TermMode::APP_CURSOR) }
}

/// Copie les lignes visibles et le curseur de `term` dans `grid`.
/// À appeler sous le verrou du `Term` : ne fait que copier.
pub(crate) fn snapshot<L>(term: &Term<L>, grid: &mut GridBuffer) {
    let size = GridSize { cols: clamp(term.columns()), rows: clamp(term.screen_lines()) };
    if grid.size() == size {
        grid.clear();
    } else {
        grid.resize(size);
    }
    let blinking = term.cursor_style().blinking;
    let content = term.renderable_content();
    let offset = content.display_offset;
    for indexed in content.display_iter {
        let Some(point) = point_to_viewport(offset, indexed.point) else {
            continue;
        };
        let (Ok(row), Ok(col)) = (u16::try_from(point.line), u16::try_from(point.column.0)) else {
            continue;
        };
        if let Some(cell) = grid.cell_mut(row, col) {
            let (fg, dim) = map_color(indexed.cell.fg);
            let (bg, _) = map_color(indexed.cell.bg);
            let mut flags = map_flags(indexed.cell.flags);
            if dim {
                flags.insert(CellFlags::DIM);
            }
            *cell = Cell { ch: indexed.cell.c, fg, bg, flags };
        }
    }
    let cursor = content.cursor;
    grid.cursor.blinking = blinking;
    grid.cursor.shape = match cursor.shape {
        AlacShape::Underline => CursorShape::Underline,
        AlacShape::Beam => CursorShape::Bar,
        AlacShape::Block | AlacShape::HollowBlock | AlacShape::Hidden => CursorShape::Block,
    };
    match point_to_viewport(offset, cursor.point) {
        Some(point) if cursor.shape != AlacShape::Hidden => {
            grid.cursor.row = u16::try_from(point.line).unwrap_or(u16::MAX);
            grid.cursor.col = u16::try_from(point.column.0).unwrap_or(u16::MAX);
            grid.cursor.visible = true;
        }
        _ => grid.cursor.visible = false,
    }
}
```

`map_color`, `map_flags` restent privées ; le test les couvre par `snapshot`. Si `NamedColor as usize` ne compile pas (non `repr`), écrire le `match` des 16 variantes.

- [ ] **Step 4 :** `RUSTC_WRAPPER= cargo test -p infrastructure` : PASS (7 tests). Clippy propre. `bash scripts/check-architecture.sh` : OK.
- [ ] **Step 5 : Commit** `feat(infrastructure): copie de la grille d'alacritty_terminal vers GridBuffer`

---

### Task 4 : la session locale (infrastructure/local_session.rs)

**Ordre TDD :** écrire d'abord le fichier de tests de la Task 6 (Step 1), avec un `local_session.rs` qui ne déclare que `pub struct LocalSessionFactory { pub scrollback: usize }` ; lancer `cargo test -p infrastructure --test session_locale` et montrer l'échec (compilation) ; puis implémenter ci-dessous. La Task 6 lance ensuite ces tests et fait les vérifications.

Quatre fils par session, sans `join` bloquant :
- **écriture** : reçoit des `Vec<u8>` par canal (de `write`, `send_key` et des réponses `PtyWrite` du terminal) et les écrit dans le PTY. Créé **avant** le lancement de l'enfant (ConPTY demande la position du curseur et attend la réponse).
- **lecture** : `read` bloquant, envoie les octets au fil d'analyse par un canal **borné** (`sync_channel(8)` de paquets de 64 Kio) : quand l'analyse prend du retard, le lecteur attend, donc le PTY et le programme aussi (la mémoire ne grossit pas) ; s'arrête à la fin de fichier.
- **analyse** : possède le `Processor`, prend le verrou du `Term`, traite les paquets en attente **jusqu'à 1 Mio par prise du verrou** (sinon un `cat` sans fin le garderait toujours et figerait l'interface), relâche le verrou, **puis** notifie. Respecte l'échéance des mises à jour synchronisées (`recv_timeout`).
- **attente** : `child.wait()`, range le code de sortie, libère le master (ce qui donne la fin de fichier sous ConPTY), notifie.

Fermer (ou libérer) la session tue l'enfant ; les fils se terminent d'eux-mêmes.

**Files:** `crates/infrastructure/src/local_session.rs`.

- [ ] **Step 1 : implémenter**

```rust
//! Session locale : un shell dans un PTY (portable-pty), émulé par
//! alacritty_terminal.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::Config;
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use alacritty_terminal::Term;
use application::errors::SessionError;
use application::grid::GridBuffer;
use application::ports::{Notify, SessionFactory, TerminalSession};
use domain::grid::GridSize;
use domain::profile::Profile;
use domain::session::ExitStatus;
use domain::vt::{encode_key, KeyInput};
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};

use crate::term_grid::{modes, snapshot, TermDims};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Paquets lus d'avance au plus (64 Kio chacun) : au-delà, le lecteur attend.
const READ_QUEUE: usize = 8;
/// Octets analysés au plus par prise du verrou du `Term`, pour que la
/// présentation puisse copier la grille même pendant un flot continu.
const MAX_BYTES_PER_LOCK: usize = 1024 * 1024;

fn pty_size(size: GridSize) -> PtySize {
    PtySize { rows: size.rows.max(1), cols: size.cols.max(1), pixel_width: 0, pixel_height: 0 }
}

/// Le dossier personnel, dossier de départ par défaut.
fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// Reçoit les événements du `Term`, appelé sous son verrou : ne verrouille
/// jamais le `Term` et ne notifie pas (le fil d'analyse le fait).
struct Listener {
    writer: Sender<Vec<u8>>,
    title: Arc<Mutex<Option<String>>>,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(text) => {
                // Si l'écrivain est arrêté, la session se termine : rien à faire.
                let _ = self.writer.send(text.into_bytes());
            }
            Event::Title(title) => *lock(&self.title) = Some(title),
            Event::ResetTitle => *lock(&self.title) = None,
            _ => {}
        }
    }
}

type SharedTerm = Arc<FairMutex<Term<Listener>>>;

/// Ouvre des shells locaux.
#[derive(Debug, Clone)]
pub struct LocalSessionFactory {
    /// Lignes d'historique gardées par session.
    pub scrollback: usize,
}

impl SessionFactory for LocalSessionFactory {
    fn open(
        &mut self,
        profile: &Profile,
        size: GridSize,
        notify: Arc<dyn Notify>,
    ) -> Result<Box<dyn TerminalSession>, SessionError> {
        let spawn_error = |reason: String| SessionError::Spawn {
            program: profile.program.clone(),
            reason,
        };
        let pair = native_pty_system()
            .openpty(pty_size(size))
            .map_err(|e| spawn_error(e.to_string()))?;

        let mut command = CommandBuilder::new(&profile.program);
        command.args(&profile.args);
        if let Some(cwd) = profile.cwd.clone().or_else(home) {
            command.cwd(cwd);
        }
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        for (key, value) in &profile.env {
            command.env(key, value);
        }

        // L'écrivain d'abord : ConPTY attend la réponse à sa question sur
        // le curseur avant de laisser l'enfant écrire.
        let writer = pair.master.take_writer().map_err(|e| spawn_error(e.to_string()))?;
        let reader = pair.master.try_clone_reader().map_err(|e| spawn_error(e.to_string()))?;
        let (input, input_rx) = mpsc::channel::<Vec<u8>>();
        spawn_writer(writer, input_rx);

        let mut child = pair.slave.spawn_command(command).map_err(|e| spawn_error(e.to_string()))?;
        drop(pair.slave);
        let killer = child.clone_killer();

        let title = Arc::new(Mutex::new(None));
        let config = Config { scrolling_history: self.scrollback, ..Config::default() };
        let listener = Listener { writer: input.clone(), title: Arc::clone(&title) };
        let term: SharedTerm = Arc::new(FairMutex::new(Term::new(config, &TermDims::of(size), listener)));

        let (bytes, bytes_rx) = mpsc::sync_channel::<Vec<u8>>(READ_QUEUE);
        spawn_reader(reader, bytes);
        spawn_parser(Arc::clone(&term), bytes_rx, Arc::clone(&notify));

        let master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>> =
            Arc::new(Mutex::new(Some(pair.master)));
        let exit = Arc::new(Mutex::new(None));
        {
            let master = Arc::clone(&master);
            let exit = Arc::clone(&exit);
            let notify = Arc::clone(&notify);
            thread::Builder::new()
                .name("session-attente".into())
                .spawn(move || {
                    let status = match child.wait() {
                        Ok(status) if status.signal().is_some() => ExitStatus { code: None },
                        Ok(status) => ExitStatus { code: i32::try_from(status.exit_code()).ok() },
                        Err(_) => ExitStatus { code: None },
                    };
                    *lock(&exit) = Some(status);
                    // Libérer le master donne la fin de fichier au lecteur (ConPTY).
                    // Hors du verrou : ClosePseudoConsole peut être lent.
                    let released = lock(&master).take();
                    drop(released);
                    notify.notify();
                })
                .map_err(|e| spawn_error(e.to_string()))?;
        }

        Ok(Box::new(LocalSession { term, input, master, killer, exit, title, size }))
    }
}

fn spawn_writer(mut writer: Box<dyn Write + Send>, input: Receiver<Vec<u8>>) {
    let spawned = thread::Builder::new().name("session-ecriture".into()).spawn(move || {
        for bytes in input {
            if writer.write_all(&bytes).and_then(|()| writer.flush()).is_err() {
                break;
            }
        }
    });
    if let Err(error) = spawned {
        log::error!("fil d'écriture non lancé : {error}");
    }
}

fn spawn_reader(mut reader: Box<dyn Read + Send>, bytes: SyncSender<Vec<u8>>) {
    let spawned = thread::Builder::new().name("session-lecture".into()).spawn(move || {
        let mut buffer = vec![0_u8; 64 * 1024];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if bytes.send(buffer[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    if let Err(error) = spawned {
        log::error!("fil de lecture non lancé : {error}");
    }
}

fn spawn_parser(term: SharedTerm, bytes: Receiver<Vec<u8>>, notify: Arc<dyn Notify>) {
    let spawned = thread::Builder::new().name("session-analyse".into()).spawn(move || {
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        loop {
            let received = match parser.sync_timeout().sync_timeout() {
                Some(deadline) => bytes.recv_timeout(deadline.saturating_duration_since(Instant::now())),
                None => bytes.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            {
                let mut term = term.lock();
                match received {
                    Ok(chunk) => {
                        parser.advance(&mut *term, &chunk);
                        // Ce qui attend déjà, sous le même verrou, dans la limite.
                        let mut parsed = chunk.len();
                        while parsed < MAX_BYTES_PER_LOCK {
                            let Ok(more) = bytes.try_recv() else { break };
                            parser.advance(&mut *term, &more);
                            parsed += more.len();
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => parser.stop_sync(&mut *term),
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            notify.notify();
        }
    });
    if let Err(error) = spawned {
        log::error!("fil d'analyse non lancé : {error}");
    }
}

/// Un shell local en cours.
pub struct LocalSession {
    term: SharedTerm,
    input: Sender<Vec<u8>>,
    master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    exit: Arc<Mutex<Option<ExitStatus>>>,
    title: Arc<Mutex<Option<String>>>,
    size: GridSize,
}

impl TerminalSession for LocalSession {
    fn write(&mut self, bytes: &[u8]) -> Result<(), SessionError> {
        if lock(&self.exit).is_some() {
            return Err(SessionError::Exited);
        }
        self.input.send(bytes.to_vec()).map_err(|_| SessionError::Exited)
    }

    fn send_key(&mut self, input: &KeyInput) -> Result<(), SessionError> {
        let modes = modes(&self.term.lock());
        match encode_key(input, modes) {
            Some(bytes) => self.write(&bytes),
            None => Ok(()),
        }
    }

    fn resize(&mut self, size: GridSize) -> Result<(), SessionError> {
        if size == self.size {
            return Ok(());
        }
        if let Some(master) = lock(&self.master).as_ref() {
            master.resize(pty_size(size)).map_err(|e| SessionError::Io(e.to_string()))?;
        }
        self.term.lock().resize(TermDims::of(size));
        self.size = size;
        Ok(())
    }

    fn snapshot_into(&self, grid: &mut GridBuffer) {
        snapshot(&self.term.lock(), grid);
    }

    fn exit_status(&self) -> Option<ExitStatus> {
        *lock(&self.exit)
    }

    fn title(&self) -> Option<String> {
        lock(&self.title).clone()
    }

    fn close(&mut self) {
        // Sous Windows, `kill` rend une erreur quand il réussit : on l'ignore.
        let _ = self.killer.kill();
    }
}

impl Drop for LocalSession {
    fn drop(&mut self) {
        if lock(&self.exit).is_none() {
            self.close();
        }
    }
}
```

Notes : un code de sortie Windows au-delà de `i32::MAX` (par exemple après Ctrl+C) devient `code: None`, lu comme « tué » : acceptable, à noter. `term.lock()` de `FairMutex` rend une garde `parking_lot` ; `&*guard` donne `&Term`. Si `modes(&self.term.lock())` ne passe pas l'emprunt, écrire `let guard = self.term.lock(); let modes = modes(&guard); drop(guard);`.

- [ ] **Step 2 :** `RUSTC_WRAPPER= cargo clippy -p infrastructure --all-targets -- -D warnings` propre.
- [ ] **Step 3 : Commit** `feat(infrastructure): session locale (portable-pty + alacritty_terminal, fils sans join bloquant)`

---

### Task 5 : la détection des shells (infrastructure/shell_detector.rs)

Ordre : Windows `pwsh`, `powershell`, `cmd` (trouvés dans le `PATH`) ; ailleurs `$SHELL` s'il existe, puis `bash`, `zsh`, `fish`, `sh` trouvés dans le `PATH`, sans doublon. Le nom du profil est le nom court (`pwsh`, `bash`…), celui qu'on écrit dans `shell = "…"`. Le résultat est calculé une fois (`OnceLock`).

**Files:** `crates/infrastructure/src/shell_detector.rs`.

- [ ] **Step 1 : tests** (rouges) :

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn un_programme_se_trouve_dans_le_premier_dossier_qui_l_a() {
        let base = std::env::temp_dir().join(format!("su-detect-{}", std::process::id()));
        let (a, b) = (base.join("a"), base.join("b"));
        fs::create_dir_all(&a).expect("dossier");
        fs::create_dir_all(&b).expect("dossier");
        fs::write(b.join("outil.exe"), b"").expect("fichier");
        assert_eq!(find_in(&[a.clone(), b.clone()], "outil.exe"), Some(b.join("outil.exe")));
        assert_eq!(find_in(&[a], "absent.exe"), None);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn ce_systeme_a_au_moins_un_shell_et_le_resultat_est_garde() {
        let detector = SystemShellDetector::default();
        let first = detector.profiles();
        assert!(!first.is_empty());
        assert!(first.iter().all(|p| std::path::Path::new(&p.program).is_file()));
        assert_eq!(detector.profiles(), first);
    }

    #[test]
    fn les_noms_sont_uniques() {
        let profiles = SystemShellDetector::default().profiles();
        let mut names: Vec<&str> = profiles.iter().map(|p| p.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), profiles.len());
    }
}
```

- [ ] **Step 2 : implémenter** :

```rust
//! Les shells présents sur ce système.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use application::ports::ShellDetector;
use domain::profile::Profile;

/// Détecte les shells une fois, puis rend toujours la même liste
/// (l'énumération peut être lente).
#[derive(Debug, Default)]
pub struct SystemShellDetector {
    found: OnceLock<Vec<Profile>>,
}

impl ShellDetector for SystemShellDetector {
    fn profiles(&self) -> Vec<Profile> {
        self.found.get_or_init(detect).clone()
    }
}

fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default()
}

/// Le premier `dirs/<file>` qui existe.
fn find_in(dirs: &[PathBuf], file: &str) -> Option<PathBuf> {
    dirs.iter().map(|dir| dir.join(file)).find(|path| path.is_file())
}

fn profile(name: &str, path: &Path) -> Profile {
    Profile::new(name, path.to_string_lossy())
}

#[cfg(windows)]
fn detect() -> Vec<Profile> {
    let dirs = path_dirs();
    let mut found = Vec::new();
    for (name, file) in [("pwsh", "pwsh.exe"), ("powershell", "powershell.exe"), ("cmd", "cmd.exe")] {
        if let Some(path) = find_in(&dirs, file) {
            let mut p = profile(name, &path);
            if name != "cmd" {
                p.args.push("-NoLogo".into());
            }
            found.push(p);
        }
    }
    found
}

#[cfg(not(windows))]
fn detect() -> Vec<Profile> {
    let dirs = path_dirs();
    let mut found: Vec<Profile> = Vec::new();
    let mut push = |path: PathBuf| {
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            return;
        };
        if path.is_file() && !found.iter().any(|p| p.name == name) {
            found.push(profile(&name, &path));
        }
    };
    if let Some(shell) = std::env::var_os("SHELL") {
        push(PathBuf::from(shell));
    }
    for file in ["bash", "zsh", "fish", "sh"] {
        if let Some(path) = find_in(&dirs, file) {
            push(path);
        }
    }
    found
}
```

- [ ] **Step 3 :** `RUSTC_WRAPPER= cargo test -p infrastructure` : PASS. Clippy propre.
- [ ] **Step 4 : Commit** `feat(infrastructure): détection des shells du système`

---

### Task 6 : un vrai shell de bout en bout (test d'intégration)

**Files:** `crates/infrastructure/tests/session_locale.rs`.

- [ ] **Step 1 : écrire les tests** (déjà fait au début de la Task 4 : les relire)

```rust
//! Un vrai shell, dans un vrai PTY, sans fenêtre.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use application::errors::SessionError;
use application::fakes::CountingNotify;
use application::grid::GridBuffer;
use application::ports::{SessionFactory, TerminalSession};
use domain::grid::GridSize;
use domain::keys::{Key, Mods, NamedKey};
use domain::profile::Profile;
use domain::vt::KeyInput;
use infrastructure::local_session::LocalSessionFactory;

const SIZE: GridSize = GridSize { cols: 80, rows: 24 };

/// Attend `ready` jusqu'à 15 s.
fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ready() {
        assert!(Instant::now() < deadline, "délai dépassé : {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

fn screen(session: &dyn TerminalSession) -> String {
    let mut grid = GridBuffer::new(SIZE);
    session.snapshot_into(&mut grid);
    (0..grid.size().rows).map(|r| grid.row_text(r)).collect::<Vec<_>>().join("\n")
}

/// Une commande qui écrit « licorne » et se termine avec le code 7.
fn one_shot() -> Profile {
    let mut p = if cfg!(windows) { Profile::new("cmd", "cmd.exe") } else { Profile::new("sh", "/bin/sh") };
    p.args = if cfg!(windows) {
        vec!["/c".into(), "echo licorne& exit 7".into()]
    } else {
        vec!["-c".into(), "echo licorne; exit 7".into()]
    };
    p
}

fn interactive() -> Profile {
    if cfg!(windows) {
        let mut p = Profile::new("cmd", "cmd.exe");
        p.args = vec!["/q".into()];
        p
    } else {
        Profile::new("sh", "/bin/sh")
    }
}

fn open(profile: &Profile, notify: Arc<CountingNotify>) -> Box<dyn TerminalSession> {
    LocalSessionFactory { scrollback: 1000 }.open(profile, SIZE, notify).expect("le shell démarre")
}

#[test]
fn la_sortie_d_une_commande_rapide_et_son_code_sont_gardes() {
    let notify = Arc::new(CountingNotify::default());
    let session = open(&one_shot(), notify.clone());
    wait_for("fin du processus", || session.exit_status().is_some());
    wait_for("« licorne » à l'écran", || screen(session.as_ref()).contains("licorne"));
    assert_eq!(session.exit_status().and_then(|s| s.code), Some(7));
    assert!(notify.count() > 0);
}

#[test]
fn on_tape_une_commande_on_redimensionne_puis_on_quitte() {
    let notify = Arc::new(CountingNotify::default());
    let mut session = open(&interactive(), notify);
    let mut type_text = |session: &mut Box<dyn TerminalSession>, text: &str| {
        for c in text.chars() {
            let input = KeyInput { key: Key::Char(c), mods: Mods::NONE, text: Some(c.to_string()) };
            session.send_key(&input).expect("touche");
        }
        let enter = KeyInput { key: Key::Named(NamedKey::Enter), mods: Mods::NONE, text: None };
        session.send_key(&enter).expect("entrée");
    };
    type_text(&mut session, "echo bonjour-licorne");
    wait_for("la réponse du shell", || {
        screen(session.as_ref()).matches("bonjour-licorne").count() >= 2
    });

    let larger = GridSize { cols: 100, rows: 30 };
    session.resize(larger).expect("redimensionnement");
    let mut grid = GridBuffer::new(SIZE);
    session.snapshot_into(&mut grid);
    assert_eq!(grid.size(), larger);

    type_text(&mut session, "exit");
    wait_for("fin du shell", || session.exit_status().is_some());
    assert_eq!(session.exit_status().and_then(|s| s.code), Some(0));
    assert_eq!(session.write(b"x"), Err(SessionError::Exited));
}

/// Un programme qui écrit sans fin.
fn flood() -> Profile {
    let mut p = if cfg!(windows) { Profile::new("cmd", "cmd.exe") } else { Profile::new("sh", "/bin/sh") };
    p.args = if cfg!(windows) {
        vec!["/c".into(), "for /l %i in (0,0,1) do @echo licorne-licorne-licorne-licorne-licorne".into()]
    } else {
        vec!["-c".into(), "yes licorne-licorne-licorne-licorne-licorne".into()]
    };
    p
}

#[test]
fn un_flot_continu_ne_bloque_ni_la_copie_ni_la_fermeture() {
    let notify = Arc::new(CountingNotify::default());
    let mut session = open(&flood(), notify);
    wait_for("le flot commence", || screen(session.as_ref()).contains("licorne"));
    for _ in 0..20 {
        let start = Instant::now();
        let _ = screen(session.as_ref());
        assert!(start.elapsed() < Duration::from_millis(500), "copie bloquée {:?}", start.elapsed());
        thread::sleep(Duration::from_millis(10));
    }
    session.close();
    wait_for("fin après fermeture", || session.exit_status().is_some());
}

#[test]
fn fermer_arrete_le_processus() {
    let notify = Arc::new(CountingNotify::default());
    let mut session = open(&interactive(), notify);
    session.close();
    wait_for("fin après fermeture", || session.exit_status().is_some());
}

#[test]
fn un_programme_absent_est_nomme_dans_l_erreur() {
    let profile = Profile::new("absent", "programme-qui-n-existe-pas-42");
    let error = LocalSessionFactory { scrollback: 10 }
        .open(&profile, SIZE, Arc::new(CountingNotify::default()))
        .err()
        .expect("le lancement échoue");
    assert!(error.to_string().contains("programme-qui-n-existe-pas-42"), "{error}");
}
```

Note : sous Windows, `cmd /q` n'affiche pas l'écho de la commande, mais ConPTY affiche ce qu'on tape ; `bonjour-licorne` apparaît deux fois (la saisie et la réponse). Sous `sh`, l'invite et l'écho du terminal donnent aussi deux occurrences. Si ce n'est pas le cas sur une plateforme, attendre la réponse autrement (par exemple `echo bonjour-$((1+1))` sous Unix et `echo bonjour-%OS%` sous Windows pour distinguer la saisie de la réponse) et le signaler.

Le dernier test : portable-pty peut échouer à `spawn_command` (erreur) ou lancer puis sortir aussitôt selon la plateforme. S'il ouvre une session, le test doit le dire clairement : dans ce cas, accepter aussi une session dont `exit_status` arrive vite avec un code non nul, et le signaler dans le rapport.

- [ ] **Step 2 : lancer** `RUSTC_WRAPPER= cargo test -p infrastructure --test session_locale` (sous Windows ici). Attendu : PASS. En cas d'échec, diagnostiquer (superpowers:systematic-debugging) : ne pas allonger les délais sans comprendre.
- [ ] **Step 3 : toutes les vérifications** — fmt, `clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace`, `check-architecture.sh`, couverture du domaine (`cargo llvm-cov -p domain --summary-only`, > 90 %).
- [ ] **Step 4 : Commit** `test(infrastructure): un vrai shell de bout en bout`
- [ ] **Step 5 : rapport** puis s'arrêter (3b vient ensuite).
