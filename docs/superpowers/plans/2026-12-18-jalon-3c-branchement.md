# Jalon 3c — Branchement : un vrai shell dans la fenêtre : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** La fenêtre lance le shell par défaut et l'affiche : clavier (et IME) vers le shell, redimensionnement vers le PTY, réveil de la boucle par la session, titre, fin du processus.

**Architecture:** `app` (composition root) construit les adaptateurs (`LocalSessionFactory`, `SystemShellDetector`) et la `Config` par défaut, et les passe à `presentation::run(Services)`. La présentation ne voit que les ports. Trois pièces testables sans fenêtre : `keymap` (un événement clavier winit → `KeyInput` du domaine), `wake` (le `Notify` qui regroupe les réveils et réveille la boucle winit par un `EventLoopProxy`), `pane` (un panneau de terminal : ouverture au premier dimensionnement, redimensionnement, copie de la grille, fin du processus, relance), testé avec les faux de l'application. `window.rs` ne fait que brancher.

**Hors périmètre (jalon 4) :** sélection, copier-coller, défilement de l'historique, souris, édition en cours de l'IME, curseur creux et clignotant, taille de police réglable, configuration TOML, thèmes en fichier, polices de repli.

**Notes « Branchement (jalon 3c) » : ce qui est fait ici ou reporté.**
- Ctrl/Alt en disposition non latine (touche physique) : Task 3.
- Regroupement de `Notify` : Task 2.
- Curseur sur caractère large : fait au 3b.
- Code Windows négatif en hexadécimal : Task 5 (bande de fin).
- Reporté au jalon 4, avec la configuration : `option_as_alt` et heuristique AltGr réservée à Windows (macOS) ; `ColorRequest` (OSC 4/10/11) et `TextAreaSizeRequest` (le thème et la taille des cellules doivent atteindre la session : nouveau port) ; `TermModes` au-delà de `app_cursor` (pavé applicatif, collage entre crochets, focus, souris : sans effet sur vim, htop et less au clavier) ; shell de connexion macOS ; lacunes de l'encodage (Alt+Maj+Tab, F13–F24, LNM). Les réponses par `PtyWrite` (DA, DSR, position du curseur) passent déjà.
- `SystemShellDetector::profiles()` tourne sur le fil de l'interface au premier `set_size` : mesurer (journal `debug` de la durée) contre l'objectif de 300 ms au démarrage ; si c'est lent, le noter pour le jalon 4 (détection en tâche de fond).

**Références :** `docs/superpowers/notes-jalons-3-4.md` (sections « Sessions », « Branchement (jalon 3c) », « Rendu de la grille ») ; `docs/superpowers/notes-api-jalon-3.md` (winit) ; ports `crates/application/src/ports.rs` ; `crates/presentation/src/window.rs` actuel.

**Environnement :** `RUSTC_WRAPPER=` devant cargo, Git Bash sous Windows, LF, commits avec `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`, ne pas pousser. API différente du plan : suivre les sources (`~/.cargo/registry/src/*/winit-0.30.*`), adapter au minimum, signaler. Ne jamais affaiblir un test.

**Fini quand (brief, jalon 3) :** on tape des commandes dans pwsh (et bash en CI/Linux), et vim, htop et less s'affichent correctement. Ici : tests verts ; lancement de l'app sous Windows avec pwsh, commandes tapées par un script (voir Task 6), capture d'écran vérifiée ; la vérification manuelle par l'utilisateur suit.

---

### Task 1 : les services et la composition (lib.rs, app)

- `presentation` : dev-dependency `application = { workspace = true, features = ["fakes"] }` (tests des Tasks 3 et 4).
- `presentation/src/lib.rs` :

```rust
/// Ce que la composition donne à la fenêtre : les ports et la configuration.
pub struct Services {
    pub sessions: Box<dyn application::ports::SessionFactory>,
    pub shells: Box<dyn application::ports::ShellDetector>,
    pub config: domain::config::Config,
}

/// Ouvre la fenêtre et rend la main quand elle est fermée.
pub fn run(services: Services) -> Result<(), PresentationError> {
    let event_loop = EventLoop::<window::UserEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = window::App::new(services, event_loop.create_proxy());
    event_loop.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}
```

- `app/src/main.rs` :

```rust
use domain::config::Config;
use domain::keys::Platform;
use infrastructure::local_session::LocalSessionFactory;
use infrastructure::shell_detector::SystemShellDetector;

fn platform() -> Platform {
    if cfg!(target_os = "macos") {
        Platform::MacOs
    } else if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Linux
    }
}

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    log::info!("shellingUnicorns {}", env!("CARGO_PKG_VERSION"));
    // La configuration TOML arrive au jalon 4 : les défauts d'ici là.
    let config = Config::defaults(platform());
    let services = presentation::Services {
        sessions: Box::new(LocalSessionFactory { scrollback: config.scrollback as usize }),
        shells: Box::new(SystemShellDetector::default()),
        config,
    };
    presentation::run(services)?;
    Ok(())
}
```
(`config.scrollback` est un `u32` : `usize::try_from(..).unwrap_or(usize::MAX)` si clippy refuse `as`.)

- `window.rs` : `App::new(services, proxy)`, `ApplicationHandler<UserEvent>`, `pub enum UserEvent { SessionChanged }` (le contenu des Tasks 2 à 5 s'y branche). À ce stade, garder la démonstration : seule la signature change.
- [ ] Compiler, tests verts, clippy. **Commit** `feat: services passés à la fenêtre (sessions, shells, configuration)`

---

### Task 2 : le réveil regroupé (presentation/src/wake.rs)

`Notify` est appelé par le fil d'analyse après chaque paquet : des milliers de fois par seconde sous un `cat`. Un drapeau atomique « déjà prévenu » fait qu'un seul réveil part jusqu'à ce que la fenêtre ait relu la session.

- [ ] **Tests** (rouges) :

```rust
//! Le réveil de la boucle winit par les sessions, regroupé.

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn counting() -> (Arc<Wake>, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        (Arc::new(Wake::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        })), count)
    }

    #[test]
    fn mille_notifications_un_seul_reveil() {
        let (wake, count) = counting();
        for _ in 0..1000 {
            wake.notify();
        }
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn apres_lecture_un_nouveau_reveil_part() {
        let (wake, count) = counting();
        wake.notify();
        wake.consumed();
        wake.notify();
        wake.notify();
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn des_fils_qui_notifient_ensemble_ne_reveillent_qu_une_fois() {
        let (wake, count) = counting();
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let w = Arc::clone(&wake);
                std::thread::spawn(move || (0..500).for_each(|_| w.notify()))
            })
            .collect();
        threads.into_iter().for_each(|t| t.join().expect("fil"));
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
}
```

- [ ] **Implémenter** :

```rust
use std::sync::atomic::{AtomicBool, Ordering};

use application::ports::Notify;

/// Un `Notify` qui ne réveille la boucle qu'une fois tant que la fenêtre
/// n'a pas relu la session (`consumed`).
pub struct Wake {
    pending: AtomicBool,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Wake {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self { pending: AtomicBool::new(false), wake: Box::new(wake) }
    }

    /// À appeler juste **avant** de relire la session : une sortie arrivée
    /// pendant la lecture redemandera un réveil.
    pub fn consumed(&self) {
        self.pending.store(false, Ordering::SeqCst);
    }
}

impl Notify for Wake {
    fn notify(&self) {
        if !self.pending.swap(true, Ordering::SeqCst) {
            (self.wake)();
        }
    }
}
```
Dans `window.rs` (Task 5) : `Wake::new(move || { let _ = proxy.send_event(UserEvent::SessionChanged); })` — `EventLoopProxy` est `Send + Sync` sous winit 0.30 ; sinon l'envelopper dans un `Mutex` et le signaler.

- [ ] Tests PASS, clippy. **Commit** `feat(presentation): réveil de la boucle regroupé (un par lecture de la session)`

---

### Task 3 : le clavier (presentation/src/keymap.rs)

Règles :
- Touches nommées de winit → `NamedKey` du domaine : flèches, Home, End, PageUp, PageDown, Insert, Delete, Tab, Enter, Escape, Backspace, Space, F1–F24. Les autres touches nommées (Shift seul, CapsLock, Media…) : rien.
- `Key::Character` : la touche est le caractère **sans modificateur** (`key_without_modifiers`), en minuscule ; le texte est `KeyEvent::text` (avec Maj, AltGr, touches mortes composées). Si Ctrl ou Alt est enfoncée et que ce caractère n'est pas ASCII (disposition non latine), prendre la lettre ou le chiffre de la **touche physique** (`KeyCode::KeyA`…`KeyZ`, `Digit0`…`Digit9`) : Ctrl+C en cyrillique envoie bien `^C`.
- `Key::Dead` : rien (le caractère composé arrive avec la touche suivante).
- `Key::Unidentified` avec un texte : ce texte, comme caractère.
- Touche relâchée : rien. Une répétition (`repeat`) est envoyée comme une frappe.
- Modificateurs : ceux du dernier `ModifiersChanged`.

La fonction travaille sur des pièces constructibles dans les tests (un `KeyEvent` de winit ne l'est pas) :

```rust
pub struct KeyParts<'a> {
    pub logical: &'a winit::keyboard::Key,
    pub without_modifiers: &'a winit::keyboard::Key,
    pub physical: winit::keyboard::PhysicalKey,
    pub text: Option<&'a str>,
    pub pressed: bool,
}

pub fn to_input(parts: &KeyParts<'_>, mods: winit::keyboard::ModifiersState) -> Option<domain::vt::KeyInput>;
pub fn mods(state: winit::keyboard::ModifiersState) -> domain::keys::Mods;
```

- [ ] **Tests** (rouges) — table `rstest` : flèche haut, F5, Backspace, Enter avec Alt, `a` → `Char('a')` texte `a`, Maj+`a` → `Char('a')` texte `A`, Ctrl+`c` (texte `None` ou `c`) → `Char('c')` mods Ctrl, AltGr+`e` sous Windows (Ctrl+Alt, texte `€`) → `Char('e')` texte `€`, cyrillique Ctrl+`с` avec physique `KeyC` → `Char('c')`, Ctrl+`à` avec physique `Digit0` → `Char('0')`, touche morte → `None`, Shift seul → `None`, relâchée → `None`, `Unidentified` avec texte `ç` → `Char('ç')` texte `ç`, logo + `c` → mods logo (le domaine décidera de ne rien envoyer). Un test qui passe chaque résultat par `domain::vt::encode_key` pour Ctrl+C cyrillique → `[0x03]`.
- [ ] **Implémenter** (conversion `ModifiersState` : `control_key()`, `shift_key()`, `alt_key()`, `super_key()`). Les lettres non ASCII sans Ctrl/Alt restent telles quelles.
- [ ] Tests PASS, clippy. **Commit** `feat(presentation): touches winit → saisie du domaine (dispositions non latines comprises)`

---

### Task 4 : le panneau (presentation/src/pane.rs)

Un panneau possède la session et ce qu'il faut pour la (re)lancer. États : `Waiting` (pas encore de taille), `Running`, `Exited(ExitStatus)`, `Failed(String)`.

```rust
pub struct Pane {
    sessions: Box<dyn SessionFactory>,
    shells: Box<dyn ShellDetector>,
    preferred: Option<String>,
    close_on_exit: CloseOnExit,
    notify: Arc<dyn Notify>,
    session: Option<Box<dyn TerminalSession>>,
    state: PaneState,
    size: Option<GridSize>,
    /// Shell préféré introuvable (affiché par la présentation).
    pub missing_preferred: Option<String>,
}

pub enum PaneState { Waiting, Running, Exited(ExitStatus), Failed(String) }

/// Ce que la fenêtre doit faire après `refresh`.
pub enum PaneEvent { None, Close }

impl Pane {
    pub fn new(sessions, shells, preferred, close_on_exit, notify) -> Self;
    /// La zone a cette taille : ouvre la session la première fois,
    /// redimensionne ensuite (rien si la taille ne change pas). Une taille
    /// dégénérée (fenêtre réduite) est ignorée par l'appelant.
    pub fn set_size(&mut self, size: GridSize);
    /// Copie la grille de la session dans `grid` ; si le processus vient de
    /// se terminer, applique `close_on_exit` : `Close`, ou passe en
    /// `Exited` (la dernière image reste affichée).
    pub fn refresh(&mut self, grid: &mut GridBuffer) -> PaneEvent;
    /// Envoie une touche à la session en cours. En `Exited` ou `Failed`,
    /// Entrée relance la session (même taille) ; les autres touches sont
    /// ignorées.
    pub fn key(&mut self, input: &KeyInput);
    /// Texte validé par l'IME (écrit tel quel).
    pub fn text(&mut self, text: &str);
    pub fn title(&self) -> Option<String>;
    pub fn state(&self) -> &PaneState;
}
```
L'ouverture passe par le cas d'usage `OpenSession` (choix du profil, `missing_preferred`). Un échec → `Failed(message de l'erreur)`.

Tests : une fabrique enfermée dans une `Box` ne se relit plus. Dans les tests, envelopper le faux : `struct Shared(Arc<Mutex<FakeSessionFactory>>)` qui implémente `SessionFactory` en déléguant, et garder un clone de l'`Arc` pour lire `opened()` et `last_handle()`.

- [ ] **Tests** (rouges, avec `FakeSessionFactory`, `FakeShellDetector`, `CountingNotify`) :
  - rien n'est ouvert avant `set_size` ; le premier `set_size` ouvre le premier profil à cette taille ;
  - un second `set_size` identique ne fait rien ; une autre taille redimensionne la session (`FakeSessionHandle::size`) ;
  - `key` d'un caractère arrive dans la grille après `refresh` (le faux fait l'écho) ;
  - `shell = "zsh"` absent : ouvre le premier, `missing_preferred == Some("zsh")` ;
  - fin avec code 0 et `OnSuccess` → `refresh` rend `Close` ; code 1 → `Exited`, la grille garde le texte, une touche ordinaire ne fait rien, Entrée rouvre une session (deux ouvertures dans `opened()`), état `Running` ;
  - `Never` : code 0 → `Exited` ; `Always` : code 1 → `Close` ;
  - fabrique qui refuse → `Failed` avec le message de l'erreur ; Entrée réessaie ;
  - le titre vient de la session (`FakeSessionHandle::set_title`).
- [ ] **Implémenter**, tests PASS, clippy. **Commit** `feat(presentation): panneau de terminal (ouverture, taille, fin, relance)`

---

### Task 5 : branchement dans la fenêtre (window.rs, chrome.rs ; suppression de demo.rs)

- `App` garde `Services` jusqu'à `resumed`, puis `Running` reçoit un `Pane` (préféré : `config.shell`, `close_on_exit` de la config), le `Wake` (`Arc<Wake>`, aussi passé au `Pane` comme `Arc<dyn Notify>`), les `KeyBindings` et le thème de la config (palette `TermPalette::new(&config.theme)`), l'état des modificateurs.
- `user_event(SessionChanged)` : marquer la grille « à relire » et `request_repaint` (bridé au rafraîchissement de l'écran, comme aujourd'hui).
- `KeyboardInput` : construire `KeyParts` (`key_without_modifiers()` de `KeyEventExtModifierSupplement`), `keymap::to_input` ; si `KeyBindings::lookup(&KeyChord::new(input.mods, input.key))` donne une action, la consommer (journal `debug` : les actions arrivent au jalon 4) ; sinon `pane.key(&input)`. **`KeyboardInput` et `Ime` ne sont pas passés à egui** : avec la navigation au clavier d'egui, Tab puis Entrée pourraient actionner un bouton de la barre de titre (réduire, fermer) pendant qu'on tape. La souris, le focus et la taille continuent d'aller à egui. Couper aussi le zoom clavier d'egui (`ctx.options_mut(|o| o.zoom_with_keyboard = false)`).
- Saisie en double : avec l'IME autorisé, vérifier (sources de winit 0.30, par plateforme) qu'un caractère validé n'arrive pas à la fois dans `KeyboardInput.text` et dans `Ime::Commit` ; si c'est le cas, n'envoyer qu'une fois (règle, test si possible) ; le signaler.
- Fin du processus sans image : dans `user_event(SessionChanged)`, regarder aussi `pane` (via une méthode `pane.poll_exit() -> PaneEvent` qui applique `close_on_exit` sans copier la grille) et quitter la boucle si `Close` : une fenêtre réduite ou cachée ne reçoit pas de `RedrawRequested`, `exit` doit quand même la fermer. Ajouter `poll_exit` au panneau (Task 4) avec ses tests ; `refresh` l'utilise.
- `Ime::Commit(text)` → `pane.text(&text)` ; `window.set_ime_allowed(true)` à l'ouverture ; placer la zone IME sur le curseur (`set_ime_cursor_area`) à chaque image où le curseur bouge.
- `prepare_grid` :
  - taille calculée comme aujourd'hui ; si la zone fait moins d'une cellule dans un sens ou si la fenêtre est réduite (`is_minimized() == Some(true)`), ne pas appeler `pane.set_size` (le reste continue : copie de la grille, fin du processus) ;
  - sinon `pane.set_size(size)` ;
  - si « à relire » (ou taille changée, ou atlas reconstruit, ou première image) : `wake.consumed()` **puis** `pane.refresh(&mut grid)` ; `PaneEvent::Close` → fermer la fenêtre (`FrameOutcome::close`) ; reconstruire les quads ;
  - sinon (ni sortie nouvelle, ni taille, ni origine de la zone, ni atlas, ni palette changés) : ne pas reconstruire les quads ni réécrire le tampon d'instances (changer `GridRenderer::prepare` pour accepter `instances: Option<&[Instance]>` : `None` garde les précédentes ; les uniformes, dont la taille de l'écran, sont toujours écrits) ;
- `chrome::ui(ui, &ChromeState)` : la barre de titre montre `pane.title()` s'il y en a un (sinon « shellingUnicorns ») ; en bas, une bande `unicorns-ui` (couleur d'avertissement de la palette) quand le panneau est `Exited` (« Le processus s'est terminé (code N). Entrée pour relancer. » ; code négatif sous Windows en hexadécimal `0x…`, « tué » sans code) ou `Failed` (« Impossible de lancer le shell : … Entrée pour réessayer. »), et une bande d'information si `missing_preferred` (« Shell « zsh » introuvable : pwsh ouvert à la place. »). La zone de la grille est ce qui reste.
- Supprimer `demo.rs` et ses tests.
- [ ] Tests verts (les tests de `demo` disparaissent ; ceux de `pane`, `keymap`, `wake` restent), clippy, `check-architecture.sh`. **Commit** `feat(presentation): le shell dans la fenêtre (clavier, IME, taille, réveil, fin du processus)`

---

### Task 6 : vérification en vrai

**Sécurité de la frappe simulée :** `SendKeys` tape dans la fenêtre au premier plan, quelle qu'elle soit. Avant **chaque** envoi, comparer `GetForegroundWindow()` au handle de la fenêtre de l'app (trouvé par l'id du processus) et **abandonner** s'ils diffèrent : ne jamais taper à l'aveugle (une frappe perdue pourrait atterrir dans le terminal de l'utilisateur). Si le premier plan ne peut pas être obtenu, le dire et laisser la vérification à l'utilisateur.

- [ ] `RUSTC_WRAPPER= cargo build -p app` puis lancer `target/debug/shelling-unicorns.exe` (avec `RUST_LOG=warn,presentation=debug`, fermeture par délai). Avec un script PowerShell (`System.Windows.Forms.SendKeys` ou `WScript.Shell.SendKeys`, fenêtre mise au premier plan) : taper `Get-Location`, Entrée ; `echo licorne-$((1+1))`… n'existe pas en pwsh : taper `echo licorne; 40+2` puis Entrée ; capture d'écran ; vérifier `licorne` et `42`. Puis `exit`, Entrée : la fenêtre se ferme (code 0, `OnSuccess`).
- [ ] Une seconde session : `cmd /c exit 3` n'est pas un shell interactif — lancer l'app, taper `exit 3` (pwsh) : la bande « terminé (code 3) » apparaît ; Entrée relance ; capture.
- [ ] Au repos, plus d'images après l'arrivée de l'invite (journal) ; sous un flot (`1..200000 | % { "licorne $_" }`), l'interface reste réactive (mesurer le nombre d'images par seconde dans le journal : au plus la fréquence de l'écran).
- [ ] Ne pas demander d'action à l'utilisateur ; décrire honnêtement ce qui a pu être vérifié (captures) et ce qui ne l'a pas été (vim, htop, less : la vérification manuelle de l'utilisateur suit).
- [ ] Toutes les vérifications : fmt, clippy `--workspace --all-targets --all-features -D warnings`, `cargo test --workspace`, `check-architecture.sh`. **Commit** des éventuelles corrections, puis rapport.
