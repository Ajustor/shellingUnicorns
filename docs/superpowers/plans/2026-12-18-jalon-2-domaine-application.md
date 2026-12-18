# Jalon 2 — Domaine et application v0.1 : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Les règles pures de la v0.1 dans `domain` (couleurs, thème, profils, fin de session, raccourcis, mises à jour, configuration validée) et, dans `application`, `GridBuffer`, les ports, des faux en mémoire et trois cas d'usage, jusqu'à un test qui ouvre une fausse session et lit sa grille.

**Architecture:** `domain` ne dépend que de std et `thiserror` ; il valide une `RawConfig` (valeurs brutes déjà lues du TOML par l'infrastructure, au jalon 4) en `Config` plus une liste de `ConfigIssue`, pour que l'app démarre toujours. `application` définit les ports (traits) que l'infrastructure implémentera au jalon 3 (`TerminalSession`, `SessionFactory`, `ShellDetector`, `ConfigStore`, `Clipboard`, `Updates`) et un type de grille neutre, `GridBuffer`, que la présentation dessinera sans voir `alacritty_terminal`. Les faux de chaque port vivent derrière la feature `fakes`.

**Tech Stack:** Rust 1.95+, thiserror 2, rstest 0.29. Aucune nouvelle dépendance.

**Référence :** `docs/BRIEF.md`, sections « Besoins fonctionnels », « Architecture clean » (ports), « Mise à jour automatique », « Gestion des erreurs », « Plan de mise en œuvre » (jalon 2). Modèle pour les mises à jour et les faux : `../dictatingUnicorns/crates/domain/src/update.rs`, `../dictatingUnicorns/crates/application/src/{ports.rs,fakes.rs,use_cases/check_for_update.rs}`.

**Environnement :** `RUSTC_WRAPPER=sccache` est défini mais sccache n'est pas installé : préfixer chaque commande cargo par `RUSTC_WRAPPER=`. Appeler `cargo` directement si `rtk` ne le trouve pas. Messages de commit avec `-m` (ou un fichier), terminés par la ligne `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Ne pas pousser.

**Fini quand :** tous les tests passent (domaine et application), la couverture du domaine dépasse 90 % (`cargo llvm-cov -p domain --fail-under-lines 90` en CI), et `application/tests/session_en_memoire.rs` ouvre une fausse session, y écrit et lit sa grille.

**État du plan :** les blocs de code ci-dessous sont la première version, exécutée puis corrigée après relecture (commits `4d3b204` à `16d4343` : raccourcis en listes par action, conflits, thèmes en plus, ANSI 8, `Pick`, jeton `Downloaded`…). Le code de la branche fait foi.

**Notes pour la suite :** ce que la relecture du jalon 2 a relevé pour les jalons 3 et 4 est dans `docs/superpowers/notes-jalons-3-4.md`.

**Limites connues, laissées au jalon 3 (ne pas les signaler en relecture, ne pas les construire ici) :** le contrat `TerminalSession`/`GridBuffer` sera complété quand l'API d'`alacritty_terminal` sera en main.
- `Cell.ch` est un seul `char` : les marques combinantes et les emoji composés (ZWJ) seront perdus jusqu'à ce qu'une cellule puisse porter un graphème.
- Pas de suivi des lignes modifiées (lignes sales) dans `GridBuffer`.
- Pas de `scroll`, de `selection` ni de taille de cellule en pixels dans `TerminalSession`.
- La saisie est en octets bruts : l'encodage des touches selon les modes du terminal (curseur application, etc.) viendra avec l'infrastructure.

---

## Structure des fichiers

| Fichier | Rôle |
| --- | --- |
| `crates/domain/src/color.rs` | `Rgb`, lecture et écriture de `#rrggbb` |
| `crates/domain/src/theme.rs` | `Theme`, le thème Unicorns, thèmes intégrés par nom |
| `crates/domain/src/session.rs` | `ExitStatus`, `CloseOnExit`, `should_close` |
| `crates/domain/src/profile.rs` | `Profile`, `pick_profile` |
| `crates/domain/src/keys.rs` | `Platform`, `Mods`, `Key`, `KeyChord`, `Action`, `KeyBindings` |
| `crates/domain/src/update.rs` | `Version`, `UpdatePolicy`, `should_check`, `restart_needs_confirmation` |
| `crates/domain/src/config.rs` | `RawConfig`, `Config`, `ConfigIssue`, `Config::from_raw` |
| `crates/application/src/grid.rs` | `GridBuffer`, `Cell`, `CellColor`, `CellFlags`, `Cursor` |
| `crates/application/src/errors.rs` | Erreurs des ports |
| `crates/application/src/ports.rs` | Les traits des ports |
| `crates/application/src/fakes.rs` | Faux en mémoire (feature `fakes`) |
| `crates/application/src/use_cases/` | `load_config.rs`, `open_session.rs`, `check_for_update.rs` |
| `crates/application/tests/session_en_memoire.rs` | Le test de fin de jalon |

`crates/domain/src/lib.rs` à la fin du jalon :
```rust
//! Domaine de shellingUnicorns : types métier et règles pures, sans I/O.

pub mod color;
pub mod config;
pub mod grid;
pub mod keys;
pub mod profile;
pub mod session;
pub mod theme;
pub mod update;
```
Chaque tâche n'ajoute que la ligne `pub mod …;` de son module (dans l'ordre alphabétique).

---

### Task 1 : `Rgb` (domain/color.rs)

**Files:**
- Create: `crates/domain/src/color.rs`
- Modify: `crates/domain/src/lib.rs` (ajouter `pub mod color;`)

- [ ] **Step 1 : Écrire les tests qui échouent**

`crates/domain/src/color.rs` :
```rust
//! Couleurs RVB, écrites « #rrggbb » dans la configuration et les thèmes.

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
        assert_eq!(Rgb::hex(0x123456), Rgb { r: 0x12, g: 0x34, b: 0x56 });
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
```
Ajouter `pub mod color;` dans `crates/domain/src/lib.rs`.

- [ ] **Step 2 : Les voir échouer**

Run: `RUSTC_WRAPPER= cargo test -p domain color`
Expected: FAIL à la compilation (`cannot find type Rgb`).

- [ ] **Step 3 : Implémenter**

Au-dessus de `#[cfg(test)]` dans `color.rs` :
```rust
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
```

- [ ] **Step 4 : Les voir passer**

Run: `RUSTC_WRAPPER= cargo test -p domain color`
Expected: PASS (12 tests).

- [ ] **Step 5 : Commit**

```bash
git add crates/domain
git commit -m "feat(domain): couleurs RVB #rrggbb"
```

---

### Task 2 : Le thème Unicorns (domain/theme.rs)

Le thème du terminal : avant-plan, fond, curseur, sélection et les 16 couleurs ANSI, tirées de la palette `unicorns-ui` (fond `night_deep` 0x171126, texte 0xece7ff, cyan 0x5adcff, violet 0xc4b5ff, erreur, avertissement et succès de la palette sombre). Règle de lisibilité testée : contraste WCAG d'au moins 7 pour le texte sur le fond et d'au moins 4,5 pour les couleurs ANSI 1 à 7 et 9 à 15 sur le fond (0 et 8 sont des noirs, volontairement sombres).

**Files:**
- Create: `crates/domain/src/theme.rs`
- Modify: `crates/domain/src/lib.rs` (ajouter `pub mod theme;`)

- [ ] **Step 1 : Écrire les tests qui échouent**

`crates/domain/src/theme.rs` :
```rust
//! Thèmes du terminal : avant-plan, fond, curseur, sélection, 16 couleurs ANSI.

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    /// Luminance relative WCAG 2.
    fn luminance(c: Rgb) -> f64 {
        let linear = |v: u8| {
            let s = f64::from(v) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }

    fn contrast(a: Rgb, b: Rgb) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn le_texte_se_lit_tres_bien_sur_le_fond() {
        let t = Theme::unicorns();
        assert!(contrast(t.foreground, t.background) >= 7.0);
        assert!(contrast(t.foreground, t.selection) >= 4.5);
        assert!(contrast(t.cursor, t.background) >= 4.5);
    }

    #[test]
    fn les_couleurs_ansi_se_lisent_sur_le_fond() {
        let t = Theme::unicorns();
        for (index, color) in t.ansi.iter().enumerate() {
            if index == 0 || index == 8 {
                continue;
            }
            let ratio = contrast(*color, t.background);
            assert!(ratio >= 4.5, "ANSI {index} ({color}) : contraste {ratio:.2}");
        }
    }

    #[test]
    fn les_seize_couleurs_ansi_sont_distinctes() {
        let ansi = Theme::unicorns().ansi;
        for (i, a) in ansi.iter().enumerate() {
            for b in &ansi[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[rstest]
    #[case("unicorns")]
    #[case("Unicorns")]
    #[case(" UNICORNS ")]
    fn le_theme_unicorns_se_trouve_par_son_nom(#[case] name: &str) {
        assert_eq!(Theme::builtin(name), Some(Theme::unicorns()));
    }

    #[test]
    fn un_theme_inconnu_n_existe_pas() {
        assert_eq!(Theme::builtin("solarized"), None);
    }

    #[test]
    fn le_theme_unicorns_porte_le_nom_par_defaut() {
        assert_eq!(Theme::unicorns().name, Theme::DEFAULT_NAME);
    }
}
```
Ajouter `pub mod theme;` dans `lib.rs`.

- [ ] **Step 2 : Les voir échouer**

Run: `RUSTC_WRAPPER= cargo test -p domain theme`
Expected: FAIL à la compilation (`cannot find type Theme`).

- [ ] **Step 3 : Implémenter**

Au-dessus de `#[cfg(test)]` :
```rust
use crate::color::Rgb;

/// Les couleurs d'un terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
    /// Noir, rouge, vert, jaune, bleu, magenta, cyan, blanc, puis leurs
    /// versions claires.
    pub ansi: [Rgb; 16],
}

impl Theme {
    pub const DEFAULT_NAME: &'static str = "unicorns";

    /// Le thème de la suite : fond nuit, texte lavande, accents cyan et violet.
    pub fn unicorns() -> Self {
        Self {
            name: Self::DEFAULT_NAME.to_string(),
            foreground: Rgb::hex(0xece7ff),
            background: Rgb::hex(0x171126),
            cursor: Rgb::hex(0x5adcff),
            selection: Rgb::hex(0x3a2c63),
            ansi: [
                0x2f2350, 0xf28b82, 0x81c995, 0xfdd663, 0x8ab4f8, 0xc4b5ff, 0x5adcff, 0xb9b0d8,
                0x5b4d85, 0xff9e97, 0x9be3ad, 0xffe48a, 0xa8c7ff, 0xddd2ff, 0x8ce8ff, 0xece7ff,
            ]
            .map(Rgb::hex),
        }
    }

    /// Un thème intégré à l'app, par son nom (casse et espaces ignorés).
    /// Les thèmes en fichiers TOML arrivent au jalon 4.
    pub fn builtin(name: &str) -> Option<Self> {
        name.trim()
            .eq_ignore_ascii_case(Self::DEFAULT_NAME)
            .then(Self::unicorns)
    }
}
```

- [ ] **Step 4 : Les voir passer**

Run: `RUSTC_WRAPPER= cargo test -p domain theme`
Expected: PASS (8 tests). Si un test de contraste échoue, ajuster la couleur fautive (en restant dans la palette Unicorns) plutôt que le seuil, et le noter dans le commit.

- [ ] **Step 5 : Commit**

```bash
git add crates/domain
git commit -m "feat(domain): thème Unicorns lisible (contraste WCAG testé)"
```

---

### Task 3 : Fin de session et profils (domain/session.rs, domain/profile.rs)

**Files:**
- Create: `crates/domain/src/session.rs`, `crates/domain/src/profile.rs`
- Modify: `crates/domain/src/lib.rs` (ajouter `pub mod profile;` et `pub mod session;`)

- [ ] **Step 1 : Écrire les tests qui échouent**

`crates/domain/src/session.rs` :
```rust
//! La fin d'une session : son code de sortie et ce qu'on fait du panneau.

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    const OK: ExitStatus = ExitStatus { code: Some(0) };
    const FAILED: ExitStatus = ExitStatus { code: Some(1) };
    const KILLED: ExitStatus = ExitStatus { code: None };

    #[rstest]
    #[case(CloseOnExit::Always, OK, true)]
    #[case(CloseOnExit::Always, FAILED, true)]
    #[case(CloseOnExit::Always, KILLED, true)]
    #[case(CloseOnExit::OnSuccess, OK, true)]
    #[case(CloseOnExit::OnSuccess, FAILED, false)]
    #[case(CloseOnExit::OnSuccess, KILLED, false)]
    #[case(CloseOnExit::Never, OK, false)]
    #[case(CloseOnExit::Never, FAILED, false)]
    fn le_panneau_se_ferme_selon_la_regle(
        #[case] policy: CloseOnExit,
        #[case] status: ExitStatus,
        #[case] expected: bool,
    ) {
        assert_eq!(should_close(policy, status), expected);
    }

    #[test]
    fn par_defaut_on_ferme_seulement_apres_un_succes() {
        assert_eq!(CloseOnExit::default(), CloseOnExit::OnSuccess);
    }

    #[rstest]
    #[case("always", CloseOnExit::Always)]
    #[case(" On_Success ", CloseOnExit::OnSuccess)]
    #[case("NEVER", CloseOnExit::Never)]
    fn la_regle_se_lit(#[case] text: &str, #[case] expected: CloseOnExit) {
        assert_eq!(text.parse::<CloseOnExit>(), Ok(expected));
    }

    #[test]
    fn une_regle_inconnue_est_refusee_avec_les_valeurs_permises() {
        let error = "parfois".parse::<CloseOnExit>().unwrap_err();
        assert_eq!(
            error.to_string(),
            "« parfois » n'est pas permis (always, on_success, never)"
        );
    }

    #[test]
    fn seul_le_code_zero_est_un_succes() {
        assert!(OK.success());
        assert!(!FAILED.success());
        assert!(!KILLED.success());
    }
}
```

`crates/domain/src/profile.rs` :
```rust
//! Profils de shell : quel programme lancer, avec quels arguments.

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn shells() -> Vec<Profile> {
        vec![
            Profile::new("pwsh", "pwsh.exe"),
            Profile::new("cmd", "cmd.exe"),
            Profile::new("WSL", "wsl.exe"),
        ]
    }

    #[rstest]
    #[case(None, Some("pwsh"))]
    #[case(Some("cmd"), Some("cmd"))]
    #[case(Some(" wsl "), Some("WSL"))]
    #[case(Some("fish"), Some("pwsh"))]
    fn le_profil_prefere_sinon_le_premier(
        #[case] preferred: Option<&str>,
        #[case] expected: Option<&str>,
    ) {
        let profiles = shells();
        let picked = pick_profile(&profiles, preferred).map(|p| p.name.as_str());
        assert_eq!(picked, expected);
    }

    #[test]
    fn aucun_profil_aucun_choix() {
        assert_eq!(pick_profile(&[], Some("pwsh")), None);
    }

    #[test]
    fn un_nouveau_profil_n_a_ni_arguments_ni_dossier_ni_environnement() {
        let profile = Profile::new("bash", "/bin/bash");
        assert_eq!(profile.program, "/bin/bash");
        assert!(profile.args.is_empty());
        assert_eq!(profile.cwd, None);
        assert!(profile.env.is_empty());
    }
}
```
Ajouter `pub mod profile;` et `pub mod session;` dans `lib.rs`.

- [ ] **Step 2 : Les voir échouer**

Run: `RUSTC_WRAPPER= cargo test -p domain`
Expected: FAIL à la compilation (`cannot find type ExitStatus`, `cannot find type Profile`).

- [ ] **Step 3 : Implémenter**

Au-dessus de `#[cfg(test)]` dans `session.rs` :
```rust
use std::str::FromStr;

use thiserror::Error;

/// Comment un processus s'est terminé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitStatus {
    /// Le code de sortie, ou `None` si le processus a été tué (signal).
    pub code: Option<i32>,
}

impl ExitStatus {
    pub fn success(self) -> bool {
        self.code == Some(0)
    }
}

/// Ce qu'on fait du panneau quand son processus se termine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CloseOnExit {
    Always,
    /// Fermer après un code 0, garder le panneau ouvert sinon (pour lire l'erreur).
    #[default]
    OnSuccess,
    Never,
}

/// Une valeur de `close_on_exit` qui n'existe pas.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("« {0} » n'est pas permis (always, on_success, never)")]
pub struct BadCloseOnExit(pub String);

impl FromStr for CloseOnExit {
    type Err = BadCloseOnExit;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim().to_ascii_lowercase().as_str() {
            "always" => Ok(Self::Always),
            "on_success" => Ok(Self::OnSuccess),
            "never" => Ok(Self::Never),
            _ => Err(BadCloseOnExit(text.trim().to_string())),
        }
    }
}

/// Le panneau doit-il se fermer après `status` ?
pub fn should_close(policy: CloseOnExit, status: ExitStatus) -> bool {
    match policy {
        CloseOnExit::Always => true,
        CloseOnExit::OnSuccess => status.success(),
        CloseOnExit::Never => false,
    }
}
```

Au-dessus de `#[cfg(test)]` dans `profile.rs` :
```rust
/// Un shell que l'on sait lancer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// Nom montré à l'utilisateur et utilisé dans la configuration (`shell = "pwsh"`).
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
    /// Dossier de départ ; `None` : le dossier personnel.
    pub cwd: Option<String>,
    pub env: Vec<(String, String)>,
}

impl Profile {
    pub fn new(name: impl Into<String>, program: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
        }
    }
}

/// Le profil nommé `preferred` (casse et espaces ignorés), sinon le premier
/// disponible, sinon aucun.
pub fn pick_profile<'a>(available: &'a [Profile], preferred: Option<&str>) -> Option<&'a Profile> {
    preferred
        .and_then(|name| {
            available
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(name.trim()))
        })
        .or_else(|| available.first())
}
```

- [ ] **Step 4 : Les voir passer**

Run: `RUSTC_WRAPPER= cargo test -p domain`
Expected: PASS ; 14 nouveaux tests dans `session` (8 + 1 + 3 + 1 + 1) et 6 dans `profile` (4 + 1 + 1).

- [ ] **Step 5 : Commit**

```bash
git add crates/domain
git commit -m "feat(domain): fin de session (close_on_exit) et choix du profil de shell"
```

---

### Task 4 : Raccourcis clavier (domain/keys.rs)

Une combinaison s'écrit `Ctrl+Shift+C`, `Cmd+,`, `Ctrl++`, `Shift+PageUp`, `Alt+F4`. Les lettres sont rangées en minuscules (la présentation, au jalon 4, normalisera ce que winit envoie). Raccourcis par défaut : Windows et Linux copient avec Ctrl+Shift+C et collent avec Ctrl+Shift+V (Ctrl+C reste au shell) ; macOS avec Cmd+C et Cmd+V. La configuration peut remplacer les raccourcis d'une action (`keys.copy = "Ctrl+Insert"` ou `keys.copy = ["Ctrl+Insert", "Ctrl+Shift+C"]`, le TOML interdisant deux fois la même clé), les supprimer (`"none"` ou `[]`), et chaque problème est signalé sans empêcher le démarrage. `with_overrides` reçoit donc `&[(String, Vec<String>)]` (action → liste de raccourcis), dans l'ordre du fichier, que l'infrastructure doit garder.

Règles des remplacements, dans l'ordre des actions puis des raccourcis de chaque liste :
1. Une action inconnue est signalée et ignorée.
2. Un raccourci illisible est signalé ; l'action garde ses raccourcis par défaut (sauf si une autre entrée valide de l'action les efface).
3. Une liste vide, `"none"`, un blanc ou la première entrée valide d'une action efface ses raccourcis par défaut ; chaque entrée valide suivante lui ajoute un raccourci.
4. Un raccourci déjà pris par le défaut d'une autre action lui est repris sans message. Déjà pris par une entrée précédente pour une autre action, il est signalé (`Conflict`), la première entrée gagne, et l'entrée en conflit est traitée comme une illisible : elle n'efface pas les défauts de la seconde action.

Règle de recherche (`lookup`) : la combinaison est d'abord rangée (caractère en minuscule, espace en `Space`), puis sur un clavier AZERTY, `0`, `+` ou `=` demandent Maj, et la présentation recevra Ctrl+Maj+0. Si la combinaison exacte n'a pas d'action, que Maj est enfoncée et que la touche est un caractère qui n'est pas une lettre, on réessaie sans Maj. Les lettres ne sont jamais concernées : Ctrl+C reste au shell.

**Files:**
- Create: `crates/domain/src/keys.rs`
- Modify: `crates/domain/src/lib.rs` (ajouter `pub mod keys;`)

- [ ] **Step 1 : Écrire les tests qui échouent**

`crates/domain/src/keys.rs` :
```rust
//! Raccourcis clavier : touches, combinaisons, actions et leurs liaisons.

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
        assert_eq!(KeyBindings::defaults(platform).lookup(&chord(text)), expected);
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
        let (bindings, issues) = KeyBindings::with_overrides(
            Platform::Windows,
            &overrides(&[("copy", "Ctrl+Insert")]),
        );
        assert!(issues.is_empty());
        assert_eq!(bindings.lookup(&chord("Ctrl+Shift+C")), None);
        assert_eq!(bindings.lookup(&chord("Ctrl+Insert")), Some(Action::Copy));
        assert_eq!(bindings.chords_for(Action::Copy), vec![chord("Ctrl+Insert")]);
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
```
Ajouter `pub mod keys;` dans `lib.rs`.

- [ ] **Step 2 : Les voir échouer**

Run: `RUSTC_WRAPPER= cargo test -p domain keys`
Expected: FAIL à la compilation (`cannot find type KeyChord`…).

- [ ] **Step 3 : Implémenter**

Au-dessus de `#[cfg(test)]` dans `keys.rs` :
```rust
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
        if let Some((_, named)) = NAMES.iter().find(|(name, _)| name.eq_ignore_ascii_case(text)) {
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
            (named(Mods::SHIFT, NamedKey::PageDown), Action::ScrollPageDown),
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
```

Note sur `Key::parse` : `u8::from_str` accepte un `+` initial (`"+5"`) ; le test `!number.starts_with('+')` le refuse. `"F0"` et `"F25"` sont hors de 1 à 24.

- [ ] **Step 4 : Les voir passer**

Run: `RUSTC_WRAPPER= cargo test -p domain keys`
Expected: PASS (57 tests : 11 + 7 + 7 + 1 + 18 + 3 + 1 + 1 + 3 + 1 + 1 + 1 + 1 + 1).

- [ ] **Step 5 : Commit**

```bash
git add crates/domain
git commit -m "feat(domain): raccourcis clavier, défauts par OS et remplacements de la configuration"
```

---

### Task 5 : Mises à jour (domain/update.rs)

Repris de dictatingUnicorns (`Version`, `UpdatePolicy`, `should_check`), avec deux changements : `UpdatePolicy` se lit depuis la configuration, et la règle d'installation devient « un redémarrage demande confirmation s'il reste des processus » (le terminal ne redémarre jamais seul).

**Files:**
- Create: `crates/domain/src/update.rs`
- Modify: `crates/domain/src/lib.rs` (ajouter `pub mod update;`)

- [ ] **Step 1 : Écrire les tests qui échouent**

`crates/domain/src/update.rs` :
```rust
//! Les règles des mises à jour : versions, politique, fréquence, redémarrage.

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn v(major: u64, minor: u64, patch: u64) -> Version {
        Version {
            major,
            minor,
            patch,
        }
    }

    #[rstest]
    #[case("0.1.0", v(0, 1, 0))]
    #[case("v1.12.3", v(1, 12, 3))]
    #[case(" 2.0.10\n", v(2, 0, 10))]
    fn une_version_se_lit(#[case] text: &str, #[case] expected: Version) {
        assert_eq!(text.parse::<Version>(), Ok(expected));
    }

    #[rstest]
    #[case("")]
    #[case("1.2")]
    #[case("1.2.3.4")]
    #[case("1.x.3")]
    #[case("1.2.3-beta")]
    #[case("-1.2.3")]
    #[case("1..3")]
    fn une_mauvaise_version_est_refusee(#[case] text: &str) {
        assert_eq!(text.parse::<Version>(), Err(BadVersion(text.to_string())));
    }

    #[test]
    fn les_versions_se_comparent_par_nombre() {
        assert!(v(0, 10, 0) > v(0, 9, 9));
        assert!(v(1, 0, 0) > v(0, 99, 99));
        assert!(v(0, 1, 1) > v(0, 1, 0));
    }

    #[test]
    fn une_version_s_ecrit() {
        assert_eq!(v(0, 1, 2).to_string(), "0.1.2");
        assert_eq!(
            BadVersion("x".into()).to_string(),
            "« x » n'est pas un numéro de version"
        );
    }

    #[rstest]
    #[case(None, 1_000, true)]
    #[case(Some(1_000), 1_000 + 60, false)]
    #[case(Some(1_000), 1_000 + CHECK_INTERVAL_SECS, false)]
    #[case(Some(1_000), 1_000 + CHECK_INTERVAL_SECS + 1, true)]
    #[case(Some(5_000), 1_000, true)]
    fn on_verifie_une_fois_par_jour(
        #[case] last: Option<u64>,
        #[case] now: u64,
        #[case] expected: bool,
    ) {
        assert_eq!(should_check(last, now), expected);
    }

    #[rstest]
    #[case(0, false)]
    #[case(1, true)]
    #[case(3, true)]
    fn redemarrer_avec_des_processus_demande_confirmation(
        #[case] live: usize,
        #[case] expected: bool,
    ) {
        assert_eq!(restart_needs_confirmation(live), expected);
    }

    #[test]
    fn les_mises_a_jour_sont_automatiques_par_defaut() {
        assert_eq!(UpdatePolicy::default(), UpdatePolicy::Automatic);
    }

    #[rstest]
    #[case("automatic", UpdatePolicy::Automatic)]
    #[case(" Notify ", UpdatePolicy::NotifyOnly)]
    #[case("OFF", UpdatePolicy::Off)]
    fn la_politique_se_lit(#[case] text: &str, #[case] expected: UpdatePolicy) {
        assert_eq!(text.parse::<UpdatePolicy>(), Ok(expected));
    }

    #[test]
    fn une_politique_inconnue_est_refusee_avec_les_valeurs_permises() {
        assert_eq!(
            "jamais".parse::<UpdatePolicy>().map_err(|e| e.to_string()),
            Err("« jamais » n'est pas permis (automatic, notify, off)".to_string())
        );
    }
}
```
Ajouter `pub mod update;` dans `lib.rs`.

- [ ] **Step 2 : Les voir échouer**

Run: `RUSTC_WRAPPER= cargo test -p domain update`
Expected: FAIL à la compilation.

- [ ] **Step 3 : Implémenter**

Au-dessus de `#[cfg(test)]` :
```rust
use std::fmt;
use std::str::FromStr;

use thiserror::Error;

/// Ce que l'app fait d'une nouvelle version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdatePolicy {
    /// Télécharger et installer ; effet au prochain lancement.
    #[default]
    Automatic,
    /// Prévenir seulement.
    NotifyOnly,
    /// Ne jamais vérifier (poste géré par un service informatique).
    Off,
}

/// Une valeur de `updates` qui n'existe pas.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("« {0} » n'est pas permis (automatic, notify, off)")]
pub struct BadUpdatePolicy(pub String);

impl FromStr for UpdatePolicy {
    type Err = BadUpdatePolicy;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim().to_ascii_lowercase().as_str() {
            "automatic" => Ok(Self::Automatic),
            "notify" => Ok(Self::NotifyOnly),
            "off" => Ok(Self::Off),
            _ => Err(BadUpdatePolicy(text.trim().to_string())),
        }
    }
}

/// Un numéro de version `majeur.mineur.correctif`, avec un `v` facultatif.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

/// Un texte qui n'est pas un numéro de version.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("« {0} » n'est pas un numéro de version")]
pub struct BadVersion(pub String);

impl FromStr for Version {
    type Err = BadVersion;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bad = || BadVersion(text.to_string());
        let trimmed = text.trim();
        let digits = trimmed.strip_prefix('v').unwrap_or(trimmed);
        let mut parts = digits.split('.').map(|part| {
            if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
                part.parse::<u64>().map_err(|_| bad())
            } else {
                Err(bad())
            }
        });
        let mut next = || parts.next().ok_or_else(bad)?;
        let version = Self {
            major: next()?,
            minor: next()?,
            patch: next()?,
        };
        match parts.next() {
            None => Ok(version),
            Some(_) => Err(bad()),
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Une vérification par jour.
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

/// Faut-il vérifier maintenant (`now`, en secondes depuis l'époque Unix),
/// sachant la dernière vérification ? Une horloge qui recule compte comme
/// une vérification due.
pub fn should_check(last: Option<u64>, now: u64) -> bool {
    match last {
        None => true,
        Some(last) => last > now || now - last > CHECK_INTERVAL_SECS,
    }
}

/// Redémarrer pour appliquer une mise à jour tuerait les `live` processus
/// en cours : il faut alors le confirmer. Le terminal ne redémarre jamais seul.
pub fn restart_needs_confirmation(live: usize) -> bool {
    live > 0
}
```

- [ ] **Step 4 : Les voir passer**

Run: `RUSTC_WRAPPER= cargo test -p domain update`
Expected: PASS (25 tests : 3 + 7 + 1 + 1 + 5 + 3 + 1 + 3 + 1).

- [ ] **Step 5 : Commit**

```bash
git add crates/domain
git commit -m "feat(domain): règles des mises à jour (version, politique, confirmation du redémarrage)"
```

---

### Task 6 : Configuration validée (domain/config.rs)

L'infrastructure (jalon 4) lira `config.toml` en `RawConfig` : des valeurs brutes au type du TOML (`f64`, `i64`, chaînes), toutes facultatives. `Config::from_raw` garde chaque valeur correcte et remplace chaque valeur fautive par son défaut, avec un `ConfigIssue` qui nomme la clé (le bandeau de la présentation les montrera). Clés : `font.family`, `font.size` (6 à 72, défaut 13), `scrollback` (0 à 100 000 lignes, défaut 10 000), `theme`, `shell`, `close_on_exit`, `copy_on_select` (défaut non), `right_click_paste` (défaut oui sous Windows, non ailleurs, comme Windows Terminal et les terminaux Linux), `updates`, `keys.<action>`.

**Files:**
- Create: `crates/domain/src/config.rs`
- Modify: `crates/domain/src/lib.rs` (ajouter `pub mod config;`)

- [ ] **Step 1 : Écrire les tests qui échouent**

`crates/domain/src/config.rs` :
```rust
//! La configuration validée, à partir des valeurs brutes de config.toml.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{Action, KeyChord};
    use rstest::rstest;

    fn load(raw: RawConfig) -> (Config, Vec<ConfigIssue>) {
        Config::from_raw(&raw, Platform::Linux)
    }

    fn keys_of(issues: &[ConfigIssue]) -> Vec<&str> {
        issues.iter().map(|i| i.key.as_str()).collect()
    }

    #[test]
    fn une_configuration_vide_donne_les_defauts_sans_probleme() {
        let (config, issues) = load(RawConfig::default());
        assert_eq!(config, Config::defaults(Platform::Linux));
        assert!(issues.is_empty());
    }

    #[test]
    fn les_defauts() {
        let config = Config::defaults(Platform::Linux);
        assert_eq!(config.font_family, None);
        assert_eq!(config.font_size, DEFAULT_FONT_SIZE);
        assert_eq!(config.scrollback, DEFAULT_SCROLLBACK);
        assert_eq!(config.theme, Theme::unicorns());
        assert_eq!(config.shell, None);
        assert_eq!(config.close_on_exit, CloseOnExit::OnSuccess);
        assert!(!config.copy_on_select);
        assert!(!config.right_click_paste);
        assert_eq!(config.updates, UpdatePolicy::Automatic);
        assert_eq!(config.keys, KeyBindings::defaults(Platform::Linux));
    }

    #[test]
    fn sous_windows_le_clic_droit_colle() {
        assert!(Config::defaults(Platform::Windows).right_click_paste);
    }

    #[test]
    fn des_valeurs_correctes_sont_gardees() {
        let (config, issues) = load(RawConfig {
            font_family: Some(" Cascadia Code ".into()),
            font_size: Some(15.5),
            scrollback: Some(50_000),
            theme: Some("Unicorns".into()),
            shell: Some(" fish ".into()),
            close_on_exit: Some("never".into()),
            copy_on_select: Some(true),
            right_click_paste: Some(true),
            updates: Some("off".into()),
            keys: vec![("copy".into(), "Ctrl+Insert".into())],
        });
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(config.font_family.as_deref(), Some("Cascadia Code"));
        assert_eq!(config.font_size, 15.5);
        assert_eq!(config.scrollback, 50_000);
        assert_eq!(config.shell.as_deref(), Some("fish"));
        assert_eq!(config.close_on_exit, CloseOnExit::Never);
        assert!(config.copy_on_select);
        assert!(config.right_click_paste);
        assert_eq!(config.updates, UpdatePolicy::Off);
        let insert: KeyChord = "Ctrl+Insert".parse().expect("raccourci valide");
        assert_eq!(config.keys.lookup(&insert), Some(Action::Copy));
    }

    #[rstest]
    #[case(6.0)]
    #[case(72.0)]
    fn les_bornes_de_la_taille_de_police_sont_permises(#[case] size: f64) {
        let (config, issues) = load(RawConfig {
            font_size: Some(size),
            ..RawConfig::default()
        });
        assert!(issues.is_empty());
        assert_eq!(f64::from(config.font_size), size);
    }

    #[rstest]
    #[case(5.9)]
    #[case(72.5)]
    #[case(-12.0)]
    #[case(f64::NAN)]
    #[case(f64::INFINITY)]
    fn une_taille_de_police_hors_bornes_garde_le_defaut(#[case] size: f64) {
        let (config, issues) = load(RawConfig {
            font_size: Some(size),
            ..RawConfig::default()
        });
        assert_eq!(config.font_size, DEFAULT_FONT_SIZE);
        assert_eq!(keys_of(&issues), vec!["font.size"]);
    }

    #[rstest]
    #[case(-1)]
    #[case(100_001)]
    #[case(i64::MAX)]
    fn un_historique_hors_bornes_garde_le_defaut(#[case] lines: i64) {
        let (config, issues) = load(RawConfig {
            scrollback: Some(lines),
            ..RawConfig::default()
        });
        assert_eq!(config.scrollback, DEFAULT_SCROLLBACK);
        assert_eq!(keys_of(&issues), vec!["scrollback"]);
    }

    #[rstest]
    #[case(0)]
    #[case(100_000)]
    fn les_bornes_de_l_historique_sont_permises(#[case] lines: i64) {
        let (config, issues) = load(RawConfig {
            scrollback: Some(lines),
            ..RawConfig::default()
        });
        assert!(issues.is_empty());
        assert_eq!(i64::from(config.scrollback), lines);
    }

    #[test]
    fn chaque_valeur_fautive_est_signalee_par_sa_cle() {
        let (config, issues) = load(RawConfig {
            theme: Some("solarized".into()),
            close_on_exit: Some("parfois".into()),
            updates: Some("jamais".into()),
            keys: vec![("copier".into(), "Ctrl+C".into())],
            ..RawConfig::default()
        });
        assert_eq!(config, Config::defaults(Platform::Linux));
        assert_eq!(
            keys_of(&issues),
            vec!["theme", "close_on_exit", "updates", "keys"]
        );
    }

    #[rstest]
    #[case("")]
    #[case("   ")]
    fn une_police_ou_un_shell_vide_veut_dire_le_defaut(#[case] text: &str) {
        let (config, issues) = load(RawConfig {
            font_family: Some(text.into()),
            shell: Some(text.into()),
            ..RawConfig::default()
        });
        assert!(issues.is_empty());
        assert_eq!(config.font_family, None);
        assert_eq!(config.shell, None);
    }

    #[test]
    fn les_messages_nomment_la_cle_et_la_valeur() {
        let (_, issues) = load(RawConfig {
            font_size: Some(100.0),
            scrollback: Some(-5),
            theme: Some("solarized".into()),
            ..RawConfig::default()
        });
        let messages: Vec<String> = issues.iter().map(ToString::to_string).collect();
        assert_eq!(
            messages,
            vec![
                "font.size : 100 hors de 6 à 72, 13 gardé",
                "scrollback : -5 hors de 0 à 100000, 10000 gardé",
                "theme : thème « solarized » inconnu, « unicorns » gardé",
            ]
        );
    }
}
```
Ajouter `pub mod config;` dans `lib.rs`.

- [ ] **Step 2 : Les voir échouer**

Run: `RUSTC_WRAPPER= cargo test -p domain config`
Expected: FAIL à la compilation.

- [ ] **Step 3 : Implémenter**

Au-dessus de `#[cfg(test)]` :
```rust
use std::fmt;
use std::ops::RangeInclusive;

use crate::keys::{KeyBindings, Platform};
use crate::session::CloseOnExit;
use crate::theme::Theme;
use crate::update::UpdatePolicy;

/// Tailles de police permises, en points.
pub const FONT_SIZE_RANGE: RangeInclusive<f32> = 6.0..=72.0;
pub const DEFAULT_FONT_SIZE: f32 = 13.0;
/// Lignes d'historique permises (au-delà, la mémoire part trop vite).
pub const MAX_SCROLLBACK: u32 = 100_000;
pub const DEFAULT_SCROLLBACK: u32 = 10_000;

/// Les valeurs telles que lues dans config.toml, toutes facultatives,
/// au type du TOML. Les raccourcis sont des paires (action, raccourci) dans
/// l'ordre du fichier.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawConfig {
    pub font_family: Option<String>,
    pub font_size: Option<f64>,
    pub scrollback: Option<i64>,
    pub theme: Option<String>,
    pub shell: Option<String>,
    pub close_on_exit: Option<String>,
    pub copy_on_select: Option<bool>,
    pub right_click_paste: Option<bool>,
    pub updates: Option<String>,
    pub keys: Vec<(String, String)>,
}

/// La configuration de l'app, chaque valeur valide.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// `None` : la police embarquée.
    pub font_family: Option<String>,
    pub font_size: f32,
    pub scrollback: u32,
    pub theme: Theme,
    /// Nom du profil préféré ; `None` : le shell par défaut du système.
    pub shell: Option<String>,
    pub close_on_exit: CloseOnExit,
    pub copy_on_select: bool,
    pub right_click_paste: bool,
    pub updates: UpdatePolicy,
    pub keys: KeyBindings,
}

/// Une valeur de la configuration remplacée par son défaut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigIssue {
    /// La clé dans config.toml (`font.size`, `keys`…).
    pub key: String,
    pub message: String,
}

impl ConfigIssue {
    pub fn new(key: &str, message: impl Into<String>) -> Self {
        Self {
            key: key.to_string(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ConfigIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} : {}", self.key, self.message)
    }
}

/// Un texte vide ou blanc veut dire « la valeur par défaut ».
fn non_blank(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

impl Config {
    pub fn defaults(platform: Platform) -> Self {
        Self {
            font_family: None,
            font_size: DEFAULT_FONT_SIZE,
            scrollback: DEFAULT_SCROLLBACK,
            theme: Theme::unicorns(),
            shell: None,
            close_on_exit: CloseOnExit::default(),
            copy_on_select: false,
            right_click_paste: platform == Platform::Windows,
            updates: UpdatePolicy::default(),
            keys: KeyBindings::defaults(platform),
        }
    }

    /// Valide `raw` : chaque valeur correcte est prise, chaque valeur
    /// fautive est remplacée par son défaut et signalée.
    pub fn from_raw(raw: &RawConfig, platform: Platform) -> (Self, Vec<ConfigIssue>) {
        let mut config = Self::defaults(platform);
        let mut issues = Vec::new();

        if let Some(family) = &raw.font_family {
            config.font_family = non_blank(family);
        }
        if let Some(size) = raw.font_size {
            // Les tailles permises sont exactes en f32.
            let points = size as f32;
            if size.is_finite() && FONT_SIZE_RANGE.contains(&points) {
                config.font_size = points;
            } else {
                issues.push(ConfigIssue::new(
                    "font.size",
                    format!(
                        "{size} hors de {} à {}, {DEFAULT_FONT_SIZE} gardé",
                        FONT_SIZE_RANGE.start(),
                        FONT_SIZE_RANGE.end()
                    ),
                ));
            }
        }
        if let Some(lines) = raw.scrollback {
            match u32::try_from(lines) {
                Ok(n) if n <= MAX_SCROLLBACK => config.scrollback = n,
                _ => issues.push(ConfigIssue::new(
                    "scrollback",
                    format!("{lines} hors de 0 à {MAX_SCROLLBACK}, {DEFAULT_SCROLLBACK} gardé"),
                )),
            }
        }
        if let Some(name) = &raw.theme {
            match Theme::builtin(name) {
                Some(theme) => config.theme = theme,
                None => issues.push(ConfigIssue::new(
                    "theme",
                    format!(
                        "thème « {} » inconnu, « {} » gardé",
                        name.trim(),
                        Theme::DEFAULT_NAME
                    ),
                )),
            }
        }
        if let Some(shell) = &raw.shell {
            config.shell = non_blank(shell);
        }
        if let Some(text) = &raw.close_on_exit {
            match text.parse() {
                Ok(policy) => config.close_on_exit = policy,
                Err(error) => issues.push(ConfigIssue::new("close_on_exit", error.to_string())),
            }
        }
        if let Some(on) = raw.copy_on_select {
            config.copy_on_select = on;
        }
        if let Some(on) = raw.right_click_paste {
            config.right_click_paste = on;
        }
        if let Some(text) = &raw.updates {
            match text.parse() {
                Ok(policy) => config.updates = policy,
                Err(error) => issues.push(ConfigIssue::new("updates", error.to_string())),
            }
        }
        let (keys, key_issues) = KeyBindings::with_overrides(platform, &raw.keys);
        config.keys = keys;
        issues.extend(
            key_issues
                .into_iter()
                .map(|issue| ConfigIssue::new("keys", issue.to_string())),
        );

        (config, issues)
    }
}
```

Le message de `font.size` doit donner `100 hors de 6 à 72, 13 gardé` : `f64` 100.0 s'écrit `100`, et les bornes `f32` 6.0 et 72.0 s'écrivent `6` et `72` avec `{}`. Si le test des messages montre `6.0`, corriger le formatage (pas le test).

- [ ] **Step 4 : Les voir passer**

Run: `RUSTC_WRAPPER= cargo test -p domain`
Expected: PASS ; `config` : 1 + 1 + 1 + 1 + 2 + 5 + 3 + 2 + 1 + 2 + 1 = 20 tests.

- [ ] **Step 5 : Vérifier tout le domaine**

Run:
```bash
RUSTC_WRAPPER= cargo fmt --all --check
RUSTC_WRAPPER= cargo clippy -p domain --all-targets -- -D warnings
RUSTC_WRAPPER= bash scripts/check-architecture.sh
```
Si `cargo llvm-cov` est installé : `RUSTC_WRAPPER= cargo llvm-cov -p domain --summary-only` doit dépasser 90 % de lignes (sinon, la CI le vérifiera).

- [ ] **Step 6 : Commit**

```bash
git add crates/domain
git commit -m "feat(domain): configuration validée, chaque valeur fautive remplacée et signalée"
```

---

### Task 7 : `GridBuffer` (application/grid.rs)

L'instantané des lignes visibles d'une session, dans un type neutre : l'infrastructure le remplit (jalon 3, depuis `alacritty_terminal`), la présentation le dessine. Les couleurs restent symboliques (`Default`, index ANSI, RVB) : la présentation les résout avec le thème. Le tampon est réutilisé d'une image à l'autre (aucune allocation tant que la taille ne change pas).

**Files:**
- Create: `crates/application/src/grid.rs`
- Modify: `crates/application/src/lib.rs`

- [ ] **Step 1 : Écrire les tests qui échouent**

`crates/application/src/lib.rs` :
```rust
//! Cas d'usage et ports (traits) de shellingUnicorns.

pub mod grid;
```

`crates/application/src/grid.rs` :
```rust
//! GridBuffer : les lignes visibles d'une session, dans un type neutre que
//! la présentation dessine sans voir les types d'alacritty_terminal.

#[cfg(test)]
mod tests {
    use super::*;
    use domain::grid::GridSize;

    fn size(cols: u16, rows: u16) -> GridSize {
        GridSize { cols, rows }
    }

    fn write(grid: &mut GridBuffer, row: u16, text: &str) {
        for (col, ch) in text.chars().enumerate() {
            let col = u16::try_from(col).expect("colonne de test");
            grid.cell_mut(row, col).expect("cellule de test").ch = ch;
        }
    }

    #[test]
    fn une_grille_neuve_est_vide() {
        let grid = GridBuffer::new(size(4, 2));
        assert_eq!(grid.size(), size(4, 2));
        assert_eq!(grid.row(0), Some(&[Cell::default(); 4][..]));
        assert_eq!(grid.row_text(1), "");
        assert_eq!(grid.cursor, Cursor::default());
    }

    #[test]
    fn on_lit_ce_qu_on_ecrit() {
        let mut grid = GridBuffer::new(size(10, 3));
        write(&mut grid, 1, "licorne");
        assert_eq!(grid.row_text(1), "licorne");
        assert_eq!(grid.cell(1, 0).map(|c| c.ch), Some('l'));
    }

    #[test]
    fn hors_de_la_grille_il_n_y_a_rien() {
        let mut grid = GridBuffer::new(size(4, 2));
        assert_eq!(grid.cell(2, 0), None);
        assert_eq!(grid.cell(0, 4), None);
        assert!(grid.cell_mut(0, 4).is_none());
        assert_eq!(grid.row(2), None);
        assert_eq!(grid.row_text(2), "");
    }

    #[test]
    fn redimensionner_vide_la_grille() {
        let mut grid = GridBuffer::new(size(4, 2));
        write(&mut grid, 0, "abcd");
        grid.cursor.col = 3;
        grid.resize(size(6, 3));
        assert_eq!(grid.size(), size(6, 3));
        assert_eq!(grid.row_text(0), "");
        assert_eq!(grid.row(2).map(<[Cell]>::len), Some(6));
        assert_eq!(grid.cursor, Cursor::default());
    }

    #[test]
    fn vider_garde_la_taille() {
        let mut grid = GridBuffer::new(size(4, 2));
        write(&mut grid, 0, "abcd");
        grid.clear();
        assert_eq!(grid.size(), size(4, 2));
        assert_eq!(grid.row_text(0), "");
    }

    #[test]
    fn le_texte_d_une_ligne_saute_la_moitie_droite_des_caracteres_larges() {
        let mut grid = GridBuffer::new(size(6, 1));
        write(&mut grid, 0, "a漢 b");
        if let Some(cell) = grid.cell_mut(0, 1) {
            cell.flags.insert(CellFlags::WIDE);
        }
        if let Some(cell) = grid.cell_mut(0, 2) {
            cell.flags.insert(CellFlags::WIDE_SPACER);
        }
        assert_eq!(grid.row_text(0), "a漢b");
    }

    #[test]
    fn les_attributs_se_combinent() {
        let mut flags = CellFlags::BOLD | CellFlags::UNDERLINE;
        assert!(flags.contains(CellFlags::BOLD));
        assert!(flags.contains(CellFlags::BOLD | CellFlags::UNDERLINE));
        assert!(!flags.contains(CellFlags::ITALIC));
        flags.remove(CellFlags::BOLD);
        assert!(!flags.contains(CellFlags::BOLD));
        assert_eq!(CellFlags::default(), CellFlags::empty());
    }
}
```

Note sur le test des caractères larges : la ligne écrite est `a`, `漢`, ` ` (la moitié droite, marquée `WIDE_SPACER`), `b`. `row_text` saute la cellule `WIDE_SPACER` : `a漢b`.

- [ ] **Step 2 : Les voir échouer**

Run: `RUSTC_WRAPPER= cargo test -p application`
Expected: FAIL à la compilation.

- [ ] **Step 3 : Implémenter**

Au-dessus de `#[cfg(test)]` dans `grid.rs` :
```rust
use std::ops::BitOr;

use domain::color::Rgb;
use domain::grid::GridSize;

/// La couleur d'une cellule, résolue par la présentation avec le thème.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellColor {
    /// L'avant-plan ou le fond du thème.
    #[default]
    Default,
    /// Une des 256 couleurs indexées (0 à 15 : celles du thème).
    Indexed(u8),
    Rgb(Rgb),
}

/// Les attributs d'une cellule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct CellFlags(u16);

impl CellFlags {
    pub const BOLD: Self = Self(1);
    pub const ITALIC: Self = Self(1 << 1);
    pub const UNDERLINE: Self = Self(1 << 2);
    pub const INVERSE: Self = Self(1 << 3);
    pub const DIM: Self = Self(1 << 4);
    pub const STRIKE: Self = Self(1 << 5);
    pub const HIDDEN: Self = Self(1 << 6);
    /// Le caractère occupe deux cellules (CJK, emoji) : celle-ci et la suivante.
    pub const WIDE: Self = Self(1 << 7);
    /// La moitié droite d'un caractère large : rien à dessiner.
    pub const WIDE_SPACER: Self = Self(1 << 8);

    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    pub fn remove(&mut self, other: Self) {
        self.0 &= !other.0;
    }
}

impl BitOr for CellFlags {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Une cellule de la grille.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: CellColor,
    pub bg: CellColor,
    pub flags: CellFlags,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: CellColor::Default,
            bg: CellColor::Default,
            flags: CellFlags::empty(),
        }
    }
}

/// La forme du curseur demandée par le programme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorShape {
    #[default]
    Block,
    Underline,
    Bar,
}

/// Le curseur, en ligne et colonne de la grille visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub row: u16,
    pub col: u16,
    pub shape: CursorShape,
    pub visible: bool,
}

impl Default for Cursor {
    fn default() -> Self {
        Self {
            row: 0,
            col: 0,
            shape: CursorShape::Block,
            visible: true,
        }
    }
}

/// Les lignes visibles d'une session, ligne par ligne.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridBuffer {
    size: GridSize,
    cells: Vec<Cell>,
    pub cursor: Cursor,
}

impl GridBuffer {
    pub fn new(size: GridSize) -> Self {
        Self {
            size,
            cells: vec![Cell::default(); area(size)],
            cursor: Cursor::default(),
        }
    }

    pub fn size(&self) -> GridSize {
        self.size
    }

    /// Change la taille et vide la grille (le prochain instantané la remplit).
    /// Garde l'allocation quand elle suffit.
    pub fn resize(&mut self, size: GridSize) {
        self.size = size;
        self.cells.clear();
        self.cells.resize(area(size), Cell::default());
        self.cursor = Cursor::default();
    }

    /// Vide la grille sans changer sa taille.
    pub fn clear(&mut self) {
        self.cells.fill(Cell::default());
        self.cursor = Cursor::default();
    }

    pub fn cell(&self, row: u16, col: u16) -> Option<&Cell> {
        self.index(row, col).and_then(|i| self.cells.get(i))
    }

    pub fn cell_mut(&mut self, row: u16, col: u16) -> Option<&mut Cell> {
        self.index(row, col).and_then(|i| self.cells.get_mut(i))
    }

    /// Les cellules de la ligne `row`.
    pub fn row(&self, row: u16) -> Option<&[Cell]> {
        if row >= self.size.rows {
            return None;
        }
        let cols = usize::from(self.size.cols);
        let start = usize::from(row) * cols;
        self.cells.get(start..start + cols)
    }

    /// Le texte de la ligne `row`, sans les blancs de fin ni la moitié droite
    /// des caractères larges (pour les tests et la copie).
    pub fn row_text(&self, row: u16) -> String {
        self.row(row)
            .map(|cells| {
                let text: String = cells
                    .iter()
                    .filter(|c| !c.flags.contains(CellFlags::WIDE_SPACER))
                    .map(|c| c.ch)
                    .collect();
                text.trim_end().to_string()
            })
            .unwrap_or_default()
    }

    fn index(&self, row: u16, col: u16) -> Option<usize> {
        (row < self.size.rows && col < self.size.cols)
            .then(|| usize::from(row) * usize::from(self.size.cols) + usize::from(col))
    }
}

fn area(size: GridSize) -> usize {
    usize::from(size.cols) * usize::from(size.rows)
}
```

- [ ] **Step 4 : Les voir passer**

Run: `RUSTC_WRAPPER= cargo test -p application`
Expected: PASS (7 tests).

- [ ] **Step 5 : Commit**

```bash
git add crates/application
git commit -m "feat(application): GridBuffer, la grille neutre entre infrastructure et présentation"
```

---

### Task 8 : Erreurs, ports et faux (application)

Pas de logique ici : les traits que l'infrastructure implémentera, leurs erreurs, et un faux en mémoire par port pour tester les cas d'usage. Les faux sont compilés pour les tests de la crate et, avec la feature `fakes`, pour les tests d'intégration et des autres crates.

**Files:**
- Create: `crates/application/src/errors.rs`, `crates/application/src/ports.rs`, `crates/application/src/fakes.rs`
- Modify: `crates/application/src/lib.rs`, `crates/application/Cargo.toml`

- [ ] **Step 1 : `Cargo.toml`**

`crates/application/Cargo.toml` (remplacement complet) :
```toml
[package]
name = "application"
description = "Cas d'usage et ports de shellingUnicorns. Ne dépend que du domaine."
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish = false

[features]
# Les faux en mémoire de chaque port, pour les tests des autres crates.
fakes = []

[dependencies]
domain.workspace = true
thiserror.workspace = true

[dev-dependencies]
rstest.workspace = true
# Les tests d'intégration (tests/) utilisent les faux.
application = { path = ".", features = ["fakes"] }

[lints]
workspace = true
```

- [ ] **Step 2 : `errors.rs`**

```rust
//! Les erreurs des ports : ce que le monde extérieur peut refuser.

use thiserror::Error;

/// Une session de terminal (locale ou, plus tard, SSH) qui échoue.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SessionError {
    #[error("impossible de lancer « {program} » : {reason}")]
    Spawn { program: String, reason: String },
    #[error("la session ne répond plus : {0}")]
    Io(String),
    #[error("la session est terminée")]
    Exited,
}

/// config.toml illisible : l'app démarre alors avec les défauts.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfigError {
    #[error("config.toml illisible : {0}")]
    Io(String),
    #[error("config.toml, ligne {line} : {message}")]
    Parse { line: usize, message: String },
}

/// Le presse-papiers du système a refusé.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("presse-papiers indisponible : {0}")]
pub struct ClipboardError(pub String);

/// Une mise à jour qui n'a pas pu se faire. Rien n'est remplacé.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UpdateError {
    #[error("le site des mises à jour est injoignable : {0}")]
    Network(String),
    /// Signature ou somme de contrôle fausse : rien n'en est utilisé.
    #[error("mise à jour refusée : {0}")]
    Refused(String),
    #[error("la mise à jour n'a pas pu s'installer : {0}")]
    Install(String),
}
```

- [ ] **Step 3 : `ports.rs`**

```rust
//! Chaque dépendance au monde extérieur, sous forme de trait.
//! L'infrastructure les implémente ; les cas d'usage ne voient qu'eux.

use std::sync::Arc;

use domain::config::{ConfigIssue, RawConfig};
use domain::grid::GridSize;
use domain::profile::Profile;
use domain::session::ExitStatus;
use domain::update::Version;

use crate::errors::{ClipboardError, ConfigError, SessionError, UpdateError};
use crate::grid::GridBuffer;

/// Prévient la présentation qu'une session a produit quelque chose à
/// dessiner. Appelé depuis le fil de lecture de la session : doit être
/// rapide et ne jamais bloquer.
pub trait Notify: Send + Sync {
    fn notify(&self);
}

/// Un terminal en cours : un processus derrière un PTY (ou, au jalon 8,
/// une connexion SSH).
pub trait TerminalSession: Send {
    /// Envoie des octets au processus (saisie, collage).
    fn write(&mut self, bytes: &[u8]) -> Result<(), SessionError>;
    /// Change la taille de la grille et prévient le processus.
    fn resize(&mut self, size: GridSize) -> Result<(), SessionError>;
    /// Copie les lignes visibles et le curseur dans `grid` (redimensionnée
    /// si besoin). Ne garde le verrou interne que le temps de la copie.
    fn snapshot_into(&self, grid: &mut GridBuffer);
    /// Le code de sortie, une fois le processus terminé.
    fn exit_status(&self) -> Option<ExitStatus>;
    /// Le titre demandé par le programme (OSC 0/2), s'il y en a un.
    fn title(&self) -> Option<String>;
}

/// Ouvre des sessions.
pub trait SessionFactory: Send {
    fn open(
        &mut self,
        profile: &Profile,
        size: GridSize,
        notify: Arc<dyn Notify>,
    ) -> Result<Box<dyn TerminalSession>, SessionError>;
}

/// Les shells présents sur ce système, le plus adapté en premier
/// (pwsh, puis powershell, puis cmd sous Windows ; `$SHELL` ailleurs).
pub trait ShellDetector: Send + Sync {
    fn profiles(&self) -> Vec<Profile>;
}

/// config.toml lu : les valeurs brutes, et ce que la lecture a écarté
/// (une valeur du mauvais type comme `font.size = "grand"`, une clé
/// inconnue), chaque problème nommant sa clé.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReadConfig {
    pub raw: RawConfig,
    pub issues: Vec<ConfigIssue>,
}

/// Lit config.toml.
pub trait ConfigStore: Send + Sync {
    /// Le fichier lu, ou `None` s'il n'y a pas encore de fichier. Une erreur
    /// seulement quand le fichier entier est illisible (I/O, TOML invalide).
    fn load(&self) -> Result<Option<ReadConfig>, ConfigError>;
}

/// Le presse-papiers du système.
pub trait Clipboard: Send {
    fn text(&mut self) -> Result<Option<String>, ClipboardError>;
    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError>;
}

/// Une version plus récente que l'app, lue dans un manifeste dont la
/// signature est vérifiée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// Sa section du CHANGELOG.
    pub notes: String,
}

/// Quand une mise à jour installée prend effet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// L'exécutable a été remplacé : au prochain lancement.
    NextLaunch,
    /// L'installeur se lance quand l'app se ferme (Windows, .msi).
    OnQuit,
}

/// Le site des versions : ce qui est sorti, son téléchargement (vérifié)
/// et son installation.
pub trait Updates: Send {
    /// La version plus récente pour cette plateforme, s'il y en a une.
    fn latest(&mut self) -> Result<Option<Release>, UpdateError>;
    /// Télécharge `release` et vérifie son SHA-256 ; gardé pour `install`.
    fn download(&mut self, release: &Release) -> Result<(), UpdateError>;
    /// Installe ce qui a été téléchargé.
    fn install(&mut self) -> Result<Applied, UpdateError>;
}
```

- [ ] **Step 4 : `fakes.rs`**

```rust
//! Faux en mémoire de chaque port. Un faux qui note ce qu'on lui demande
//! rend un [`Log`], gardé par le test une fois le faux déplacé.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use domain::grid::GridSize;
use domain::profile::Profile;
use domain::session::ExitStatus;

use crate::errors::{ClipboardError, ConfigError, SessionError, UpdateError};
use crate::grid::GridBuffer;
use crate::ports::{
    Applied, Clipboard, ConfigStore, Notify, ReadConfig, Release, SessionFactory, ShellDetector,
    TerminalSession, Updates,
};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Ce qu'un faux a reçu, partagé avec le test.
#[derive(Debug)]
pub struct Log<T>(Arc<Mutex<Vec<T>>>);

impl<T> Clone for Log<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Default for Log<T> {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Vec::new())))
    }
}

impl<T: Clone> Log<T> {
    pub fn push(&self, value: T) {
        lock(&self.0).push(value);
    }

    pub fn all(&self) -> Vec<T> {
        lock(&self.0).clone()
    }
}

/// Un `Notify` qui compte ses appels.
#[derive(Debug, Default)]
pub struct CountingNotify(AtomicUsize);

impl CountingNotify {
    pub fn count(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

impl Notify for CountingNotify {
    fn notify(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// L'écran d'une fausse session : l'écho, ligne par ligne, de ce qu'on y
/// écrit (`\n` passe à la ligne, `\r` est ignoré).
#[derive(Debug)]
struct Screen {
    size: GridSize,
    lines: Vec<String>,
    exit: Option<ExitStatus>,
    title: Option<String>,
}

/// La poignée d'une fausse session, gardée par le test.
#[derive(Debug, Clone)]
pub struct FakeSessionHandle(Arc<Mutex<Screen>>);

impl FakeSessionHandle {
    /// Termine le processus avec `code`.
    pub fn exit(&self, code: i32) {
        lock(&self.0).exit = Some(ExitStatus { code: Some(code) });
    }

    /// Le programme demande ce titre.
    pub fn set_title(&self, title: &str) {
        lock(&self.0).title = Some(title.to_string());
    }

    pub fn size(&self) -> GridSize {
        lock(&self.0).size
    }
}

/// Une session qui renvoie en écho ce qu'on lui écrit.
pub struct FakeSession {
    screen: Arc<Mutex<Screen>>,
    notify: Arc<dyn Notify>,
}

impl TerminalSession for FakeSession {
    fn write(&mut self, bytes: &[u8]) -> Result<(), SessionError> {
        {
            let mut screen = lock(&self.screen);
            if screen.exit.is_some() {
                return Err(SessionError::Exited);
            }
            for ch in String::from_utf8_lossy(bytes).chars() {
                match ch {
                    '\r' => {}
                    '\n' => screen.lines.push(String::new()),
                    c => {
                        if screen.lines.is_empty() {
                            screen.lines.push(String::new());
                        }
                        if let Some(line) = screen.lines.last_mut() {
                            line.push(c);
                        }
                    }
                }
            }
        }
        self.notify.notify();
        Ok(())
    }

    fn resize(&mut self, size: GridSize) -> Result<(), SessionError> {
        lock(&self.screen).size = size;
        Ok(())
    }

    fn snapshot_into(&self, grid: &mut GridBuffer) {
        let screen = lock(&self.screen);
        if grid.size() == screen.size {
            grid.clear();
        } else {
            grid.resize(screen.size);
        }
        // Les dernières lignes qui tiennent dans la grille.
        let first = screen
            .lines
            .len()
            .saturating_sub(usize::from(screen.size.rows));
        for (row, line) in screen.lines.iter().skip(first).enumerate() {
            let Ok(row) = u16::try_from(row) else { break };
            for (col, ch) in line.chars().enumerate() {
                let Ok(col) = u16::try_from(col) else { break };
                if let Some(cell) = grid.cell_mut(row, col) {
                    cell.ch = ch;
                }
            }
        }
        let shown = screen.lines.len() - first;
        let last_col = screen.lines.last().map_or(0, |line| line.chars().count());
        grid.cursor.row = u16::try_from(shown.saturating_sub(1))
            .unwrap_or(u16::MAX)
            .min(screen.size.rows.saturating_sub(1));
        grid.cursor.col = u16::try_from(last_col)
            .unwrap_or(u16::MAX)
            .min(screen.size.cols.saturating_sub(1));
    }

    fn exit_status(&self) -> Option<ExitStatus> {
        lock(&self.screen).exit
    }

    fn title(&self) -> Option<String> {
        lock(&self.screen).title.clone()
    }
}

/// Ouvre des `FakeSession`, ou refuse avec `refuse`.
#[derive(Default)]
pub struct FakeSessionFactory {
    pub refuse: Option<SessionError>,
    opened: Vec<(String, GridSize)>,
    handles: Vec<FakeSessionHandle>,
}

impl FakeSessionFactory {
    /// Le nom du profil et la taille de chaque session ouverte.
    pub fn opened(&self) -> &[(String, GridSize)] {
        &self.opened
    }

    /// La poignée de la dernière session ouverte.
    pub fn last_handle(&self) -> Option<FakeSessionHandle> {
        self.handles.last().cloned()
    }
}

impl SessionFactory for FakeSessionFactory {
    fn open(
        &mut self,
        profile: &Profile,
        size: GridSize,
        notify: Arc<dyn Notify>,
    ) -> Result<Box<dyn TerminalSession>, SessionError> {
        if let Some(error) = &self.refuse {
            return Err(error.clone());
        }
        let screen = Arc::new(Mutex::new(Screen {
            size,
            lines: Vec::new(),
            exit: None,
            title: None,
        }));
        self.opened.push((profile.name.clone(), size));
        self.handles.push(FakeSessionHandle(Arc::clone(&screen)));
        Ok(Box::new(FakeSession { screen, notify }))
    }
}

/// Les shells « présents », dans l'ordre donné.
#[derive(Debug, Default)]
pub struct FakeShellDetector(pub Vec<Profile>);

impl ShellDetector for FakeShellDetector {
    fn profiles(&self) -> Vec<Profile> {
        self.0.clone()
    }
}

/// Un config.toml en mémoire : absent, lu (avec ses problèmes de lecture),
/// ou illisible.
#[derive(Debug)]
pub struct FakeConfigStore(pub Result<Option<ReadConfig>, ConfigError>);

impl ConfigStore for FakeConfigStore {
    fn load(&self) -> Result<Option<ReadConfig>, ConfigError> {
        self.0.clone()
    }
}

/// Un presse-papiers en mémoire, qui peut refuser.
#[derive(Debug, Default)]
pub struct FakeClipboard {
    pub content: Option<String>,
    pub refuse: bool,
}

impl Clipboard for FakeClipboard {
    fn text(&mut self) -> Result<Option<String>, ClipboardError> {
        if self.refuse {
            return Err(ClipboardError("refusé".into()));
        }
        Ok(self.content.clone())
    }

    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        if self.refuse {
            return Err(ClipboardError("refusé".into()));
        }
        self.content = Some(text.to_string());
        Ok(())
    }
}

/// Un appel au site des versions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCall {
    Latest,
    Download(Release),
    Install,
}

/// Un site des versions avec une version (ou aucune) ; le téléchargement
/// peut être refusé.
pub struct FakeUpdates {
    release: Option<Release>,
    pub refuse_download: Option<UpdateError>,
    pub applied: Applied,
    calls: Log<UpdateCall>,
}

impl FakeUpdates {
    pub fn new(release: Option<Release>) -> (Self, Log<UpdateCall>) {
        let calls = Log::default();
        (
            Self {
                release,
                refuse_download: None,
                applied: Applied::NextLaunch,
                calls: calls.clone(),
            },
            calls,
        )
    }
}

impl Updates for FakeUpdates {
    fn latest(&mut self) -> Result<Option<Release>, UpdateError> {
        self.calls.push(UpdateCall::Latest);
        Ok(self.release.clone())
    }

    fn download(&mut self, release: &Release) -> Result<(), UpdateError> {
        self.calls.push(UpdateCall::Download(release.clone()));
        match &self.refuse_download {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    fn install(&mut self) -> Result<Applied, UpdateError> {
        self.calls.push(UpdateCall::Install);
        Ok(self.applied)
    }
}
```

- [ ] **Step 5 : `lib.rs`**

```rust
//! Cas d'usage et ports (traits) de shellingUnicorns.

pub mod errors;
pub mod grid;
pub mod ports;

#[cfg(any(test, feature = "fakes"))]
pub mod fakes;
```

- [ ] **Step 6 : Compiler**

Run: `RUSTC_WRAPPER= cargo clippy -p application --all-targets --all-features -- -D warnings`
Expected: aucun avertissement. Puis `RUSTC_WRAPPER= bash scripts/check-architecture.sh` : `Architecture OK` (la dépendance d'`application` sur elle-même est une dev-dependency, ignorée par le script).

- [ ] **Step 7 : Commit**

```bash
git add crates/application
git commit -m "feat(application): ports, erreurs et faux en mémoire"
```

---

### Task 9 : Cas d'usage (application/use_cases)

Trois cas d'usage, testés avec les faux : charger la configuration (toujours un résultat, jamais d'échec), ouvrir une session avec le profil préféré, vérifier les mises à jour (sans jamais redémarrer).

**Files:**
- Create: `crates/application/src/use_cases/mod.rs`, `load_config.rs`, `open_session.rs`, `check_for_update.rs`
- Modify: `crates/application/src/lib.rs` (ajouter `pub mod use_cases;` après `pub mod ports;`)

- [ ] **Step 1 : Écrire les tests qui échouent**

`crates/application/src/use_cases/mod.rs` :
```rust
//! Les cas d'usage : ce que l'app fait, à travers les ports.

pub mod check_for_update;
pub mod load_config;
pub mod open_session;
```

`crates/application/src/use_cases/load_config.rs` :
```rust
//! Charger la configuration : l'app démarre toujours, avec les défauts pour
//! ce qui manque ou ne va pas.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::ConfigError;
    use crate::fakes::FakeConfigStore;
    use crate::ports::ReadConfig;
    use domain::config::RawConfig;

    fn run(store: FakeConfigStore) -> LoadedConfig {
        LoadConfig {
            store: &store,
            platform: Platform::Linux,
        }
        .execute()
    }

    #[test]
    fn sans_fichier_les_defauts_sans_probleme() {
        let loaded = run(FakeConfigStore(Ok(None)));
        assert_eq!(loaded.config, Config::defaults(Platform::Linux));
        assert!(loaded.issues.is_empty());
    }

    #[test]
    fn un_fichier_est_valide() {
        let loaded = run(FakeConfigStore(Ok(Some(ReadConfig {
            raw: RawConfig {
                font_size: Some(16.0),
                theme: Some("solarized".into()),
                ..RawConfig::default()
            },
            issues: Vec::new(),
        }))));
        assert_eq!(loaded.config.font_size, 16.0);
        assert_eq!(loaded.issues.len(), 1);
        assert_eq!(loaded.issues[0].key, "theme");
    }

    #[test]
    fn les_problemes_de_lecture_passent_avant_ceux_de_validation() {
        let loaded = run(FakeConfigStore(Ok(Some(ReadConfig {
            raw: RawConfig {
                theme: Some("solarized".into()),
                ..RawConfig::default()
            },
            issues: vec![ConfigIssue::new(
                "font.size",
                "nombre attendu, « grand » ignoré",
            )],
        }))));
        let keys: Vec<&str> = loaded.issues.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, vec!["font.size", "theme"]);
        assert_eq!(loaded.config.font_size, Config::defaults(Platform::Linux).font_size);
    }

    #[test]
    fn un_fichier_illisible_donne_les_defauts_et_le_dit() {
        let loaded = run(FakeConfigStore(Err(ConfigError::Parse {
            line: 3,
            message: "valeur attendue".into(),
        })));
        assert_eq!(loaded.config, Config::defaults(Platform::Linux));
        assert_eq!(
            loaded.issues,
            vec![ConfigIssue::new(
                "config.toml",
                "config.toml, ligne 3 : valeur attendue"
            )]
        );
    }
}
```

`crates/application/src/use_cases/open_session.rs` :
```rust
//! Ouvrir une session : choisir le profil, lancer le shell.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{CountingNotify, FakeSessionFactory, FakeShellDetector};

    const SIZE: GridSize = GridSize { cols: 80, rows: 24 };

    fn detector() -> FakeShellDetector {
        FakeShellDetector(vec![Profile::new("pwsh", "pwsh.exe"), Profile::new("cmd", "cmd.exe")])
    }

    fn open(
        factory: &mut FakeSessionFactory,
        detector: &FakeShellDetector,
        preferred: Option<&str>,
    ) -> Result<OpenedSession, OpenError> {
        OpenSession { factory, detector }.execute(preferred, SIZE, Arc::new(CountingNotify::default()))
    }

    #[test]
    fn le_premier_shell_par_defaut() {
        let mut factory = FakeSessionFactory::default();
        let opened = open(&mut factory, &detector(), None);
        assert!(matches!(&opened, Ok(o) if o.profile.name == "pwsh"));
        assert_eq!(factory.opened(), &[("pwsh".to_string(), SIZE)]);
    }

    #[test]
    fn le_shell_prefere_s_il_existe() {
        let mut factory = FakeSessionFactory::default();
        let opened = open(&mut factory, &detector(), Some("cmd"));
        assert!(matches!(&opened, Ok(o) if o.profile.name == "cmd"));
    }

    #[test]
    fn sans_shell_on_le_dit() {
        let mut factory = FakeSessionFactory::default();
        let opened = open(&mut factory, &FakeShellDetector::default(), None);
        assert!(matches!(opened, Err(OpenError::NoShell)));
        assert!(factory.opened().is_empty());
    }

    #[test]
    fn un_shell_qui_ne_demarre_pas_est_nomme_dans_l_erreur() {
        // Les champs `opened` et `handles` sont privés à `fakes` : pas de
        // `..Default::default()` ici, on modifie le champ public après coup.
        let mut factory = FakeSessionFactory::default();
        factory.refuse = Some(SessionError::Spawn {
            program: "pwsh.exe".into(),
            reason: "introuvable".into(),
        });
        let error = match open(&mut factory, &detector(), None) {
            Err(error) => error,
            Ok(_) => panic!("la session n'aurait pas dû s'ouvrir"),
        };
        assert_eq!(
            error.to_string(),
            "profil « pwsh » : impossible de lancer « pwsh.exe » : introuvable"
        );
        assert_eq!(OpenError::NoShell.to_string(), "aucun shell trouvé sur ce système");
    }
}
```

`crates/application/src/use_cases/check_for_update.rs` :
```rust
//! Vérifier les mises à jour selon la politique. Le terminal ne redémarre
//! jamais seul : une version installée prend effet au prochain lancement.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::UpdateError;
    use crate::fakes::{FakeUpdates, UpdateCall};
    use domain::update::Version;

    fn release() -> Release {
        Release {
            version: Version {
                major: 0,
                minor: 2,
                patch: 0,
            },
            notes: "Nouveautés".into(),
        }
    }

    fn run(updates: &mut FakeUpdates, policy: UpdatePolicy) -> Result<UpdateOutcome, UpdateError> {
        CheckForUpdate { updates, policy }.execute()
    }

    #[test]
    fn rien_n_est_demande_quand_les_mises_a_jour_sont_coupees() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        assert_eq!(run(&mut updates, UpdatePolicy::Off), Ok(UpdateOutcome::Off));
        assert!(calls.all().is_empty());
    }

    #[test]
    fn une_app_a_jour_ne_telecharge_rien() {
        let (mut updates, calls) = FakeUpdates::new(None);
        assert_eq!(run(&mut updates, UpdatePolicy::Automatic), Ok(UpdateOutcome::UpToDate));
        assert_eq!(calls.all(), vec![UpdateCall::Latest]);
    }

    #[test]
    fn prevenir_seulement_ne_telecharge_pas() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        assert_eq!(
            run(&mut updates, UpdatePolicy::NotifyOnly),
            Ok(UpdateOutcome::Available(release()))
        );
        assert_eq!(calls.all(), vec![UpdateCall::Latest]);
    }

    #[test]
    fn automatique_telecharge_puis_installe() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        assert_eq!(
            run(&mut updates, UpdatePolicy::Automatic),
            Ok(UpdateOutcome::Installed(release(), Applied::NextLaunch))
        );
        assert_eq!(
            calls.all(),
            vec![
                UpdateCall::Latest,
                UpdateCall::Download(release()),
                UpdateCall::Install
            ]
        );
    }

    #[test]
    fn un_telechargement_refuse_n_installe_rien() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        updates.refuse_download = Some(UpdateError::Refused("signature fausse".into()));
        assert_eq!(
            run(&mut updates, UpdatePolicy::Automatic),
            Err(UpdateError::Refused("signature fausse".into()))
        );
        assert_eq!(
            calls.all(),
            vec![UpdateCall::Latest, UpdateCall::Download(release())]
        );
    }
}
```
Ajouter `pub mod use_cases;` dans `lib.rs`.

- [ ] **Step 2 : Les voir échouer**

Run: `RUSTC_WRAPPER= cargo test -p application`
Expected: FAIL à la compilation (`cannot find type LoadConfig`…).

- [ ] **Step 3 : Implémenter**

Au-dessus de `#[cfg(test)]` dans `load_config.rs` :
```rust
use domain::config::{Config, ConfigIssue};
use domain::keys::Platform;

use crate::ports::ConfigStore;

/// La configuration à utiliser et ce qui a été remplacé par un défaut.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedConfig {
    pub config: Config,
    pub issues: Vec<ConfigIssue>,
}

pub struct LoadConfig<'a> {
    pub store: &'a dyn ConfigStore,
    pub platform: Platform,
}

impl LoadConfig<'_> {
    /// Ne échoue jamais : un fichier absent ou illisible donne les défauts.
    pub fn execute(&self) -> LoadedConfig {
        match self.store.load() {
            Ok(None) => LoadedConfig {
                config: Config::defaults(self.platform),
                issues: Vec::new(),
            },
            Ok(Some(read)) => {
                let (config, invalid) = Config::from_raw(&read.raw, self.platform);
                let mut issues = read.issues;
                issues.extend(invalid);
                LoadedConfig { config, issues }
            }
            Err(error) => LoadedConfig {
                config: Config::defaults(self.platform),
                issues: vec![ConfigIssue::new("config.toml", error.to_string())],
            },
        }
    }
}
```

Au-dessus de `#[cfg(test)]` dans `open_session.rs` :
```rust
use std::sync::Arc;

use domain::grid::GridSize;
use domain::profile::{pick_profile, Profile};
use thiserror::Error;

use crate::errors::SessionError;
use crate::ports::{Notify, SessionFactory, ShellDetector, TerminalSession};

/// Une session ouverte et le profil qui l'a lancée.
pub struct OpenedSession {
    pub profile: Profile,
    pub session: Box<dyn TerminalSession>,
}

/// Pourquoi aucune session n'a pu s'ouvrir (montré dans le panneau).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OpenError {
    #[error("aucun shell trouvé sur ce système")]
    NoShell,
    #[error("profil « {profile} » : {source}")]
    Spawn {
        profile: String,
        source: SessionError,
    },
}

pub struct OpenSession<'a> {
    pub factory: &'a mut dyn SessionFactory,
    pub detector: &'a dyn ShellDetector,
}

impl OpenSession<'_> {
    /// Ouvre le profil `preferred` (sinon le premier shell trouvé) à la
    /// taille `size` ; `notify` sera appelé à chaque nouvelle sortie.
    pub fn execute(
        &mut self,
        preferred: Option<&str>,
        size: GridSize,
        notify: Arc<dyn Notify>,
    ) -> Result<OpenedSession, OpenError> {
        let profiles = self.detector.profiles();
        let profile = pick_profile(&profiles, preferred)
            .ok_or(OpenError::NoShell)?
            .clone();
        let session = self
            .factory
            .open(&profile, size, notify)
            .map_err(|source| OpenError::Spawn {
                profile: profile.name.clone(),
                source,
            })?;
        Ok(OpenedSession { profile, session })
    }
}
```

Au-dessus de `#[cfg(test)]` dans `check_for_update.rs` :
```rust
use domain::update::UpdatePolicy;

use crate::errors::UpdateError;
use crate::ports::{Applied, Release, Updates};

/// Ce qu'une vérification a donné.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateOutcome {
    /// Les mises à jour sont coupées : rien n'a été demandé.
    Off,
    UpToDate,
    /// Une version existe ; la politique demande seulement de prévenir.
    Available(Release),
    /// Installée ; prend effet comme indiqué (jamais de redémarrage forcé).
    Installed(Release, Applied),
}

pub struct CheckForUpdate<'a> {
    pub updates: &'a mut dyn Updates,
    pub policy: UpdatePolicy,
}

impl CheckForUpdate<'_> {
    pub fn execute(&mut self) -> Result<UpdateOutcome, UpdateError> {
        if self.policy == UpdatePolicy::Off {
            return Ok(UpdateOutcome::Off);
        }
        let Some(release) = self.updates.latest()? else {
            return Ok(UpdateOutcome::UpToDate);
        };
        if self.policy == UpdatePolicy::NotifyOnly {
            return Ok(UpdateOutcome::Available(release));
        }
        self.updates.download(&release)?;
        let applied = self.updates.install()?;
        Ok(UpdateOutcome::Installed(release, applied))
    }
}
```

- [ ] **Step 4 : Les voir passer**

Run: `RUSTC_WRAPPER= cargo test -p application`
Expected: PASS (7 grille + 4 + 4 + 5 = 20 tests).

- [ ] **Step 5 : Commit**

```bash
git add crates/application
git commit -m "feat(application): cas d'usage charger la configuration, ouvrir une session, vérifier les mises à jour"
```

---

### Task 10 : Le test de fin de jalon et les vérifications

**Files:**
- Create: `crates/application/tests/session_en_memoire.rs`

- [ ] **Step 1 : Écrire le test**

```rust
//! Fin du jalon 2 : ouvrir une session (fausse, en mémoire), y écrire,
//! lire sa grille, la redimensionner, la voir se terminer.

use std::sync::Arc;

use application::fakes::{CountingNotify, FakeSessionFactory, FakeShellDetector};
use application::grid::GridBuffer;
use application::use_cases::open_session::OpenSession;
use domain::grid::GridSize;
use domain::profile::Profile;
use domain::session::{should_close, CloseOnExit};

#[test]
fn une_session_en_memoire_de_bout_en_bout() {
    let size = GridSize { cols: 20, rows: 3 };
    let mut factory = FakeSessionFactory::default();
    let detector = FakeShellDetector(vec![
        Profile::new("pwsh", "pwsh.exe"),
        Profile::new("cmd", "cmd.exe"),
    ]);
    let notify = Arc::new(CountingNotify::default());

    let opened = match (OpenSession {
        factory: &mut factory,
        detector: &detector,
    })
    .execute(None, size, notify.clone())
    {
        Ok(opened) => opened,
        Err(error) => panic!("la session devait s'ouvrir : {error}"),
    };
    assert_eq!(opened.profile.name, "pwsh");
    let mut session = opened.session;

    // Ce qu'on écrit revient dans la grille, et la présentation est prévenue.
    session
        .write(b"echo licorne\r\n")
        .expect("la session accepte la saisie");
    assert_eq!(notify.count(), 1);
    let mut grid = GridBuffer::new(GridSize { cols: 1, rows: 1 });
    session.snapshot_into(&mut grid);
    assert_eq!(grid.size(), size);
    assert_eq!(grid.row_text(0), "echo licorne");
    assert_eq!((grid.cursor.row, grid.cursor.col), (1, 0));

    // Quand les lignes débordent, on voit les dernières.
    session
        .write(b"un\ndeux\ntrois")
        .expect("la session accepte la saisie");
    session.snapshot_into(&mut grid);
    assert_eq!(
        [grid.row_text(0), grid.row_text(1), grid.row_text(2)],
        ["un".to_string(), "deux".to_string(), "trois".to_string()]
    );

    // Redimensionner prévient la session ; l'instantané suit.
    let larger = GridSize { cols: 40, rows: 5 };
    session.resize(larger).expect("redimensionnement accepté");
    session.snapshot_into(&mut grid);
    assert_eq!(grid.size(), larger);
    let handle = factory.last_handle().expect("une session ouverte");
    assert_eq!(handle.size(), larger);

    // Le titre demandé par le programme remonte.
    handle.set_title("~/licornes");
    assert_eq!(session.title().as_deref(), Some("~/licornes"));

    // Le processus se termine : plus de saisie, et le panneau se ferme
    // selon la règle.
    assert_eq!(session.exit_status(), None);
    handle.exit(0);
    let status = session.exit_status().expect("un code de sortie");
    assert!(should_close(CloseOnExit::OnSuccess, status));
    assert!(session.write(b"x").is_err());
}
```

Note : `expect()` est permis dans les tests (`clippy.toml` : `allow-unwrap-in-tests`, et `expect_used` n'est pas activé).

- [ ] **Step 2 : Le lancer**

Run: `RUSTC_WRAPPER= cargo test -p application --test session_en_memoire`
Expected: PASS (1 test). S'il échoue, corriger le faux ou le code (pas le test), sauf erreur manifeste du test à signaler.

- [ ] **Step 3 : Toutes les vérifications**

Run:
```bash
RUSTC_WRAPPER= cargo fmt --all --check
RUSTC_WRAPPER= cargo clippy --workspace --all-targets --all-features -- -D warnings
RUSTC_WRAPPER= cargo test --workspace
RUSTC_WRAPPER= bash scripts/check-architecture.sh
```
Expected: tout passe. `cargo test --workspace` : domaine 15 + 12 + 8 + 14 + 6 + 57 + 25 + 20 = 157 tests, application 20 + 1.

- [ ] **Step 4 : Commit**

```bash
git add crates/application/tests
git commit -m "test(application): une session en mémoire de bout en bout (fin du jalon 2)"
```

- [ ] **Step 5 : S'arrêter pour validation**

Résumer : modules ajoutés, nombre de tests, sortie des vérifications, écarts au plan. Ne pas commencer le jalon 3.
