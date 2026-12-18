# Jalon 4a — Historique, sélection, copier-coller et souris : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Remonter dans l'historique (molette, Maj+PgUp/PgDn, Maj+Début/Fin), sélectionner à la souris (simple, mot, ligne, bloc avec Alt), copier et coller (Ctrl+Maj+C/V, Maj+Inser, clic droit, copie à la sélection), et transmettre la souris aux applications qui la demandent (vim, htop, less), sans faille au collage.

**Architecture:** Les règles pures vont dans le domaine (`vt.rs` : modes, encodage souris, collage, focus ; types de défilement et de sélection), testées d'abord. Le port `TerminalSession` gagne des méthodes qui ne prennent que des types du domaine ; l'adaptateur local s'appuie sur ce qu'`alacritty_terminal` fait déjà bien (`scroll_display`, `Selection` qui suit l'historique, mots et lignes, `selection_to_string`). Le presse-papiers est un adaptateur `arboard` derrière le port `Clipboard` existant. La présentation ajoute un module `mouse` pur (pixel → cellule, clics multiples, aiguillage) et branche les actions.

**Ordre :** défilement → sélection et copie → collage → souris des applications ; chaque tâche laisse l'app utilisable.

**Hors périmètre :** défilement automatique quand on tire une sélection hors de la grille, barre de défilement graphique, recherche, liens cliquables, sélection primaire de Linux (clic du milieu), avertissement de collage multiligne, protocole clavier kitty.

**Références :** `docs/superpowers/notes-jalons-3-4.md` ; sources `~/.cargo/registry/src/*/alacritty_terminal-0.26.0/src/{term/mod.rs,selection.rs,grid/mod.rs}` (`Term::scroll_display(Scroll)`, `Term::selection`, `Selection::new(SelectionType, Point, Side)`, `update`, `to_range`, `selection_to_string`, `TermMode` : `APP_KEYPAD`, `MOUSE_REPORT_CLICK`, `MOUSE_DRAG`, `MOUSE_MOTION`, `SGR_MOUSE`, `UTF8_MOUSE`, `BRACKETED_PASTE`, `FOCUS_IN_OUT`, `ALT_SCREEN`, `ALTERNATE_SCROLL`) ; `arboard` (registre local : 3.6.1 et 3.7.0) ; xterm ctlseqs pour la souris.

**Environnement :** `RUSTC_WRAPPER=` devant cargo, Git Bash sous Windows, LF, commits avec `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`, ne pas pousser, pas d'`unwrap()` hors tests, `unsafe` interdit. API différente du plan : suivre les sources, adapter au minimum, signaler. Ne jamais affaiblir un test. **Pas de frappe ni de clic simulés** : l'utilisateur vérifie à la main (Task 6).

**Fini quand :** tests verts ; l'utilisateur remonte dans l'historique, sélectionne, copie, colle (y compris dans vim en mode insertion, sans auto-indentation en cascade grâce au collage encadré), et vim/htop/less réagissent à la souris et à la molette.

---

### Task 1 : domaine — modes, souris, collage, focus, défilement, sélection

**Files:** `crates/domain/src/vt.rs` (modes, encodeurs), Create `crates/domain/src/view.rs` (défilement et sélection), `crates/domain/src/lib.rs`.

Types (dans `view.rs` sauf mention) :

```rust
/// Déplacement de la vue dans l'historique. `Lines(n)` : n > 0 remonte.
pub enum Scroll { Lines(i32), PageUp, PageDown, Top, Bottom }

/// Une cellule de la vue (ligne 0 = haut de la vue, pas de l'historique)
/// et la moitié de la cellule visée.
pub struct ViewPoint { pub row: u16, pub col: u16, pub side: Side }
pub enum Side { Left, Right }

pub enum SelectKind { Simple, Word, Line, Block }
pub enum SelectOp { Start { at: ViewPoint, kind: SelectKind }, Extend(ViewPoint), Clear }
```

Dans `vt.rs` :

```rust
pub enum MouseTracking { Off, Click, Drag, Motion }   // 1000, 1002, 1003

pub struct TermModes {
    pub app_cursor: bool,
    pub app_keypad: bool,
    pub mouse: MouseTracking,
    pub sgr_mouse: bool,        // 1006
    pub utf8_mouse: bool,       // 1005
    pub bracketed_paste: bool,  // 2004
    pub focus_events: bool,     // 1004
    pub alt_screen: bool,
    pub alternate_scroll: bool, // 1007
}

pub enum MouseButton { Left, Middle, Right }
pub enum MouseAction { Press(MouseButton), Release(MouseButton), Move { held: Option<MouseButton> }, WheelUp, WheelDown }
pub struct MouseInput { pub action: MouseAction, pub row: u16, pub col: u16, pub mods: Mods }

pub fn encode_mouse(input: &MouseInput, modes: TermModes) -> Option<Vec<u8>>;
pub fn encode_paste(text: &str, modes: TermModes) -> Vec<u8>;
pub fn encode_focus(focused: bool, modes: TermModes) -> Option<Vec<u8>>;

/// Ce que fait la molette.
pub enum WheelRoute { Report, Arrows, Scroll }
pub fn wheel_route(modes: TermModes, shift: bool) -> WheelRoute;
/// Le bouton gauche (sélection) ou un clic : à l'application, ou local ?
pub fn mouse_reported(modes: TermModes, shift: bool) -> bool;
```

Règles (xterm) :
- **Bouton** : gauche 0, milieu 1, droit 2 ; relâché en mode historique : 3 ; molette haut 64, bas 65 ; mouvement : +32 ; modificateurs : Maj +4, Alt (méta) +8, Ctrl +16. Coordonnées à partir de 1.
- **SGR** (`sgr_mouse`) : `ESC [ < b ; x ; y M` (appui, mouvement, molette) ou `m` (relâché, avec le numéro du bouton relâché).
- **Historique** (sans SGR) : `ESC [ M` puis trois octets `32 + b`, `32 + x`, `32 + y` ; au-delà de 223 en x ou y : rien (`None`), sauf `utf8_mouse` où x et y sont codés en UTF-8 (jusqu'à 2015).
- **Quoi rapporter** : `Off` rien ; `Click` appuis, relâchés et molette ; `Drag` en plus les mouvements bouton tenu ; `Motion` tous les mouvements. Un mouvement n'est rapporté que s'il change de cellule (la présentation le garantit, le domaine ne le sait pas).
- **`wheel_route`** : Maj → `Scroll` ; souris suivie → `Report` ; écran alternatif avec `alternate_scroll` → `Arrows` (la présentation envoie 3 flèches haut/bas encodées par `encode_key` selon `app_cursor`) ; sinon `Scroll`.
- **`mouse_reported`** : souris suivie et Maj non enfoncée.
- **Collage** : `\r\n` et `\n` → `\r` ; retirer tous les caractères de contrôle C0 sauf `\t` et `\r`, ainsi que DEL (0x7f) et les contrôles C1 (U+0080–U+009F) : un texte collé ne peut ni sortir du collage encadré ni lancer de séquence ; avec `bracketed_paste`, entourer de `ESC [200~` … `ESC [201~`.
- **Focus** : `ESC [I` / `ESC [O` si `focus_events`, sinon `None`.

- [ ] **Tests** (rouges d'abord, rstest) : SGR appui gauche (1,1) → `\x1b[<0;1;1M` ; relâché SGR → `…m` avec le bouton ; historique relâché → bouton 3 ; Ctrl+clic droit → 18 ; molette haut SGR → 64 ; mouvement bouton tenu en `Drag` → 32 ; mouvement sans bouton en `Drag` → `None`, en `Motion` → 35 ; `Click` et mouvement → `None` ; `Off` → `None` ; historique x = 224 → `None`, avec `utf8_mouse` → octets UTF-8 ; collage simple `a\nb` → `a\rb` ; `\r\n` → `\r` ; encadré → marqueurs autour ; texte contenant `\x1b[201~rm -rf /\n` encadré → aucun `ESC` à l'intérieur, un seul marqueur de fin ; C1 `\u{9b}` retiré ; tabulation gardée ; focus avec et sans mode ; table `wheel_route` (4 cas) et `mouse_reported`. Les tests existants de `encode_key` passent toujours (`TermModes { app_cursor, ..Default::default() }`).
- [ ] Implémenter ; `TermModes` et les nouveaux types `Default` (Off/false) et `Copy`. **Commit** `feat(domain): souris, collage sûr, focus et modes du terminal (xterm)`.

---

### Task 2 : application — ports, grille, faux

- `GridBuffer` : `pub scroll: ScrollState { pub offset: u32, pub history: u32 }` (lignes au-dessus de la vue, lignes d'historique) ; `CellFlags::SELECTED` (bit 9) posé par l'instantané sur les cellules sélectionnées.
- `TerminalSession` gagne :

```rust
/// Les modes courants (publiés par le fil d'analyse ; ne prend pas le verrou).
fn modes(&self) -> TermModes;
/// Déplace la vue dans l'historique.
fn scroll(&mut self, scroll: Scroll);
/// Commence, étend ou efface la sélection (coordonnées de la vue).
fn select(&mut self, op: SelectOp);
/// Le texte sélectionné (lignes jointes par `\n`, blancs de fin de ligne retirés).
fn selection_text(&self) -> Option<String>;
/// Un événement souris pour l'application (encodé selon les modes ; rien
/// si les modes ne le demandent pas). Ne bloque jamais.
fn send_mouse(&mut self, input: &MouseInput) -> Result<(), SessionError>;
/// Colle du texte (filtré et encadré selon les modes). Ne bloque jamais.
fn paste(&mut self, text: &str) -> Result<(), SessionError>;
/// La fenêtre prend ou perd le focus (rapporté si le mode le demande).
fn focus_changed(&mut self, focused: bool) -> Result<(), SessionError>;
```

Règles d'état (documentées sur le trait, testées au Task 3) : `send_key`, `paste` et `write` ramènent la vue en bas et effacent la sélection ; `resize` efface la sélection ; une sortie pendant qu'on est remonté garde la vue sur le même contenu (comportement d'alacritty, l'offset augmente) ; chaque changement de vue ou de sélection appelle `Notify`.

- Faux : `FakeSession` garde un historique simple (lignes poussées au-dessus de la vue), applique `scroll`, enregistre les `SelectOp`, renvoie un `selection_text` réglable par le handle (`set_selection_text`), enregistre souris, collages et focus (journal lisible par le handle), modes réglables par le handle (`set_modes`).
- [ ] **Tests** application : `ScrollState` et `SELECTED` (instantané du faux), le faux applique les règles d'état ci-dessus (saisie → en bas, sélection effacée). **Commit** `feat(application): défilement, sélection, souris et collage dans le port de session`.

---

### Task 3 : infrastructure — session locale et presse-papiers

- `LocalSession` :
  - modes publiés dans un `AtomicU32` (bits du `TermMode` d'alacritty traduits en `TermModes`) ; `send_key` lit `app_cursor` comme avant ;
  - `scroll` → `term.scroll_display` ; `snapshot` honore `display_offset` (lignes de l'historique, curseur caché quand il sort de la vue), remplit `ScrollState`, pose `SELECTED` via `selection.to_range(&term)` (calculé une fois par instantané) ;
  - `select` : `Start` crée une `Selection` (`Simple`, `Semantic`, `Lines`, `Block`) au point converti de la vue vers la grille (`viewport_to_point` avec `display_offset`) ; `Extend` → `update` ; `Clear` → `None` ;
  - `selection_text` → `selection_to_string` (retire les blancs de fin de ligne, sinon les retirer) ;
  - `send_key` / `paste` / `write` : `scroll_display(Bottom)` et `selection = None` (sous le verrou, brièvement), puis écriture ; `resize` efface la sélection ;
  - `send_mouse`, `paste`, `focus_changed` : encodent avec le domaine et les modes publiés, sans le verrou ;
  - chaque `scroll`/`select` appelle `notify`.
- Presse-papiers : `SystemClipboard` (fichier `clipboard.rs`) sur `arboard`, sans les fonctionnalités par défaut si elles tirent des dépendances d'image (vérifier les features dans les sources de la version choisie ; garder ce qu'il faut pour Wayland si c'est une feature). Une seule instance pour la vie de l'app (sous Linux, X11 sert le contenu tant qu'elle existe) ; erreurs → `ClipboardError`. Ajouter `arboard` à la liste permise d'`infrastructure` dans `scripts/check-architecture.sh`.
- [ ] **Tests d'intégration** (`session_locale.rs`, multiplateformes comme ceux du 3a) : 200 lignes affichées → `history > 0` ; `scroll(Lines(5))` → `offset == 5` et la première ligne de la vue est la bonne ; une saisie ramène `offset` à 0 ; sélection `Word` sur un mot affiché → `selection_text` le donne ; `Line` → la ligne entière sans blancs de fin ; instantané : cellules du mot marquées `SELECTED` ; un programme qui active `?1000h?1006h` (via `echo`/`printf` dans le shell) → `modes().mouse == Click` et `sgr_mouse` ; collage encadré quand `?2004h` est actif : le shell reçoit le texte (vérifier par l'écho). Unitaires : traduction des bits de mode.
- [ ] **Commit(s)** `feat(infrastructure): historique, sélection et modes dans la session locale` ; `feat(infrastructure): presse-papiers du système (arboard)`.

---

### Task 4 : présentation — souris, actions, rendu

- `Services` gagne `clipboard: Box<dyn Clipboard>` ; `app` le compose.
- Nouveau module `mouse.rs` (pur, testé) :
  - `cell_at(pos_px, origin, metrics, size) -> ViewPoint` (bornée à la grille ; côté gauche ou droit selon la moitié de la cellule) ;
  - `ClickCounter` : 1, 2 ou 3 clics selon le délai (400 ms) et la cellule (même cellule) ; un quatrième revient à 1 ;
  - `WheelAccumulator` : `LineDelta(y)` → `y` lignes (×3 par cran) ; `PixelDelta` accumulé en hauteur de cellule ; rend un nombre entier de lignes ;
  - `Pointer` : machine d'état du bouton gauche local (aucun → sélection en cours) et dernier `ViewPoint` rapporté (pour ne rapporter un mouvement qu'au changement de cellule).
- Aiguillage dans `window.rs` :
  - Un appui **dans la zone de la grille** est au terminal jusqu'au relâché (même si le pointeur sort de la fenêtre) ; les autres événements du pointeur vont à egui (barre de titre, bords). Les mouvements sans bouton vont à egui, et au terminal seulement en mode `Motion` dans la grille.
  - `mouse_reported(modes, shift)` vrai → `pane.mouse(&MouseInput)` ; sinon local :
    - gauche : 1 clic `Start Simple` (avec Alt : `Block`), 2 `Word`, 3 `Line` ; mouvement bouton tenu → `Extend` ; relâché : si `copy_on_select`, copier ;
    - droit : si `right_click_paste` : une sélection → la copier et l'effacer ; sinon coller ;
    - molette : `wheel_route` → `Scroll` (`pane.scroll(Lines(n))`), `Arrows` (n flèches via `pane.key`), `Report` (molette via `pane.mouse`).
  - Focus de la fenêtre (`WindowEvent::Focused`) → `pane.focus_changed`.
- Actions (`keymap::implemented` : `Copy`, `Paste`, `ScrollPageUp`, `ScrollPageDown`, `ScrollToTop`, `ScrollToBottom` → vrai ; supprimer le test fil-piège `aucune_action_n_est_encore_implementee` et injecter le prédicat dans les tests de `route`) :
  - `Copy` : texte de la sélection → presse-papiers ; **sans sélection, la touche part au shell** (Ctrl+Maj+C sans sélection garde son sens pour les programmes qui l'attendent) : `route` reçoit un contexte (`has_selection`) ;
  - `Paste` : texte du presse-papiers → `pane.paste` ; vide ou erreur → journal `debug` ;
  - défilement : `pane.scroll(PageUp | PageDown | Top | Bottom)`.
- `Pane` gagne les passe-plats (`scroll`, `select`, `selection_text`, `mouse`, `paste`, `focus_changed`), sans effet hors `Running` (sauf `paste` mis en file pendant `Opening`, comme les touches) ; tests avec les faux.
- Rendu : `CellFlags::SELECTED` → fond `theme.selection`, texte inchangé (le bloc du curseur reste prioritaire) ; `TermPalette` gagne `selection()` ; test dans `instances`. Quand `scroll.offset > 0`, une étiquette discrète en haut à droite de la zone (egui) : « ↑ 123 / 4 567 ».
- Chaque changement de sélection ou de vue rend la grille « à relire » (`stale`) ; la notification du port s'en charge, vérifier qu'aucune image n'est perdue.
- [ ] **Tests** : `mouse.rs` (bornes, côtés, clics multiples avec le temps injecté, molette lignes et pixels, mouvement rapporté seulement au changement de cellule), `route` avec le contexte, `Pane` (passe-plats, collage en file pendant l'ouverture), `instances` (sélection), `chrome` (texte de l'étiquette). **Commits** par sous-partie (souris pure ; actions et copier-coller ; aiguillage et rendu).

---

### Task 5 : vérifications

- [ ] fmt, clippy `--workspace --all-targets --all-features -D warnings`, `cargo test --workspace`, `check-architecture.sh`.
- [ ] Lancer l'app (release, délai, **sans frappe ni clic**) : démarrage normal, pas d'erreur wgpu, pas d'images au repos.
- [ ] Notes : ce qui reste (défilement automatique en tirant, sélection primaire Linux, avertissement de collage multiligne, barre de défilement) dans `docs/superpowers/notes-jalons-3-4.md`.

### Task 6 : vérification manuelle (utilisateur)

Liste à donner à l'utilisateur : molette dans pwsh (remonte et redescend), Maj+PgUp/PgDn/Début/Fin ; taper ramène en bas ; double-clic sur un mot, triple-clic sur une ligne, Alt+tirer un bloc ; Ctrl+Maj+C puis Ctrl+Maj+V ; clic droit copie puis colle ; coller un texte multiligne dans vim en mode insertion (pas d'indentation en escalier) ; vim `:set mouse=a` : clic pour placer le curseur, molette ; htop : clic sur une colonne ; less : molette ; Maj+clic dans vim sélectionne localement.
