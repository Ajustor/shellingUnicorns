# Jalon 4c — Configuration TOML, thèmes, rechargement à chaud : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `config.toml` (dossier de configuration de l'OS) règle police, taille, épaisseur, thème, historique, shell, fin de processus, copier-coller, raccourcis et touche Option de macOS ; il est relu à chaud ; les thèmes se chargent depuis des fichiers ; une erreur n'empêche jamais le démarrage et s'affiche dans un bandeau avec la ligne et la raison ; Ctrl+, (Cmd+, sur macOS) ouvre le fichier. Les demandes de couleurs (OSC 4/10/11/12) et de taille (CSI 14 t) reçoivent une réponse.

**Architecture:**
- **Domaine** : `Config` et `RawConfig` gagnent `font_gamma` et `option_as_alt` ; un thème brut (`RawTheme`) devient un `Theme` avec ses problèmes ; l'heuristique AltGr de `encode_key` n'est appliquée que si la saisie le permet (`KeyInput.altgr`).
- **Application** : `ConfigStore` gagne les thèmes et la surveillance ; port `Opener` (ouvrir un fichier dans l'éditeur du système) ; `TerminalSession::set_colors` et `set_cell_pixels` pour les réponses.
- **Infrastructure** : `TomlConfigStore` (`toml` 1, `dirs-next` 2, comme dictatingUnicorns : `dirs_next::config_dir()/shellingUnicorns/config.toml`, thèmes dans `…/shellingUnicorns/themes/*.toml`) ; surveillance avec `notify` 8 (comme le brief) **et** `notify-debouncer-full` 0.7 (déjà dans le registre local), sur le **dossier** de configuration et `themes/` (pas sur le fichier : les éditeurs qui enregistrent par renommage remplacent le fichier), avec un délai de regroupement de 200 ms ; `SystemOpener`.
- **Présentation** : application d'une nouvelle configuration (différences → actions), bandeau des problèmes, gamma en uniforme du shader, Option de macOS.

**Hors périmètre :** fenêtre de réglages graphique (unicorns-ui) — plus tard ; profils multiples (v0.2) ; thème de l'interface egui (suit le système, déjà fait).

**Références :** `docs/BRIEF.md` (F8, F9, « Gestion des erreurs », table des crates) ; `docs/superpowers/notes-jalons-3-4.md` (« Configuration (jalon 4) », « Branchement (jalon 3c) » : ColorRequest, TextAreaSizeRequest, option_as_alt, AltGr) ; `crates/domain/src/{config.rs,theme.rs,keys.rs,vt.rs,session.rs,update.rs}`, `crates/application/src/{ports.rs,use_cases/load_config.rs,fakes.rs}`, `crates/infrastructure/src/local_session.rs`, `crates/presentation/src/{window.rs,chrome.rs,keymap.rs,grid_renderer.rs,palette.rs}`, `crates/app/src/main.rs` ; modèle : `../dictatingUnicorns/crates/infrastructure/src/settings/toml_settings.rs` ; sources `~/.cargo/registry/src/*/toml-1.*` (spans : `toml::Spanned`, `toml::de::DeTable`), `dirs-next-2.*`.

**Environnement :** `RUSTC_WRAPPER=` devant cargo, Git Bash sous Windows, LF, commits avec `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`, ne pas pousser, pas d'`unwrap()` hors tests, `unsafe` interdit. Pas de frappe ni de clic simulés ; **ne pas écrire dans le vrai dossier de configuration de l'utilisateur** : tests dans des dossiers temporaires, et pour un essai de l'app, une variable d'environnement `SHELLING_UNICORNS_CONFIG_DIR` (à ajouter, documentée) qui remplace le dossier. API différente du plan : suivre les sources, adapter au minimum, signaler. Ne jamais affaiblir un test.

**Fini quand :** tests verts ; avec un dossier de configuration de test, l'app démarre avec les valeurs du fichier, une modification du fichier s'applique en moins de 2 s sans redémarrer, un fichier faux affiche le bandeau (ligne et raison) et les défauts pour les clés fautives.

---

### Le format

```toml
# shellingUnicorns — config.toml
theme = "unicorns"            # nom d'un thème intégré ou d'un fichier de themes/
shell = "pwsh"                # nom d'un profil détecté ; absent : le premier
scrollback = 10000            # 0 à 100000 lignes (sessions ouvertes ensuite)
close_on_exit = "on-success"  # valeurs de CloseOnExit::from_str
copy_on_select = false
right_click_paste = true      # défaut : vrai sous Windows
updates = "…"                 # valeurs d'UpdatePolicy::from_str

[font]
family = "CaskaydiaCove Nerd Font"   # absent : Cascadia Mono PL embarquée
size = 12                     # 6 à 72 points
gamma = 1.8                   # épaisseur du texte : 1.0 (gras) à 3.0 (fin)

[keys]                        # actions : une chaîne ou un tableau
copy = ["Ctrl+Shift+C", "Ctrl+Insert"]

[macos]
option_as_alt = "none"        # none | left | right | both
```
Les noms exacts des valeurs de `close_on_exit` et `updates` sont ceux de leurs `FromStr` (les reprendre dans le modèle). Thème en fichier (`themes/<nom>.toml`) :
```toml
name = "Nuit"
foreground = "#ece7ff"
background = "#171126"
cursor = "#5adcff"
selection = "#3a2c63"
ansi = ["#…", … 16 couleurs : noir, rouge, vert, jaune, bleu, magenta, cyan, blanc, puis claires]
```

---

### Task 1 : domaine

- `RawConfig` : `font_gamma: Option<f64>`, `option_as_alt: Option<String>` ; `Config` : `font_gamma: f32` (défaut 1.8, borné à 1.0–3.0, sinon problème « font.gamma … gardé »), `option_as_alt: OptionAsAlt { None, Left, Right, Both }` (`FromStr`, défaut `None`, problème « macos.option_as_alt »).
- `RawTheme { name, foreground, background, cursor, selection, ansi: Vec<String> }` (tout optionnel) → `Theme::from_raw(&RawTheme, file_name) -> (Option<Theme>, Vec<ConfigIssue>)` : couleurs `#rrggbb` (parseur existant), exactement 16 couleurs ANSI ; une couleur fautive → celle du thème Unicorns pour cette entrée + problème ; nom absent → nom du fichier ; aucun thème si le fichier n'a rien d'utilisable.
- `KeyInput` gagne `altgr: bool` : l'heuristique AltGr (Ctrl+Alt avec un texte différent → le texte seul) ne s'applique que si `altgr` est vrai (la présentation le met à vrai sous Windows seulement).
- [ ] **Tests** (rstest, rouges d'abord) : bornes et défauts de `font_gamma` ; `option_as_alt` (4 valeurs, casse, valeur fausse) ; thème : complet, couleur fausse, 15 couleurs, nom absent ; AltGr : Ctrl+Alt+e « € » avec `altgr` → `€`, sans → `ESC` + Ctrl-e (ou l'encodage Ctrl+Alt existant). **Commit** `feat(domain): épaisseur du texte, Option de macOS, thèmes en fichiers`.

### Task 2 : ports et cas d'usage

```rust
pub struct ReadConfig { pub raw: RawConfig, pub issues: Vec<ConfigIssue> }   // inchangé
pub struct ReadThemes { pub themes: Vec<Theme>, pub issues: Vec<ConfigIssue> }

pub trait ConfigStore: Send + Sync {
    fn load(&self) -> Result<Option<ReadConfig>, ConfigError>;
    /// Les thèmes du dossier themes/ (absent : aucun).
    fn themes(&self) -> ReadThemes;
    /// Le chemin du fichier (pour l'ouvrir, et pour le bandeau).
    fn path(&self) -> Option<PathBuf>;
    /// Écrit le modèle commenté si le fichier n'existe pas. Rend son chemin.
    fn ensure_template(&self) -> Result<PathBuf, ConfigError>;
    /// Appelle `changed` (sur un autre fil) quand le fichier ou un thème
    /// change ; s'arrête quand le `Watch` rendu est lâché.
    fn watch(&self, changed: Box<dyn Fn() + Send + Sync>) -> Result<Watch, ConfigError>;
}
pub struct Watch(/* garde d'arrêt */);

pub trait Opener: Send + Sync { fn open(&self, path: &Path) -> Result<(), OpenerError>; }
```
- `LoadConfig::execute` lit aussi les thèmes (un thème intégré passe avant un fichier du même nom, avec un problème « thème « X » : nom déjà pris ») et rassemble tous les problèmes.
- `TerminalSession` : `set_colors(&Theme)` (couleurs pour répondre à OSC 4/10/11/12) et `set_cell_pixels(width, height)` (pour CSI 14 t / 16 t si alacritty les remonte) ; les faux les enregistrent.
- [ ] **Tests** : `LoadConfig` avec le faux (thèmes en plus, doublon, problèmes rassemblés), faux de `Opener` et de la surveillance. **Commit** `feat(application): thèmes, surveillance et ouverture de la configuration`.

### Task 3 : infrastructure

- `TomlConfigStore::in_config_dir()` (`SHELLING_UNICORNS_CONFIG_DIR` l'emporte) et `TomlConfigStore::new(dir)` ; lecture avec `toml` 1 en gardant **l'ordre** des actions de `[keys]` et les **positions** pour la ligne : chaque problème a le texte « ligne N : … » (clé inconnue, mauvais type, valeur hors bornes une fois passée par `Config::from_raw` — pour celles-ci, garder une table clé → ligne et préfixer le message). Fichier illisible (TOML invalide) → `ConfigError` avec la ligne de l'erreur.
- `themes()` : chaque `*.toml` du dossier, problèmes préfixés du nom du fichier.
- `ensure_template` : crée le dossier et un `config.toml` commenté (toutes les clés en commentaire avec leur défaut, comme le format ci-dessus) s'il n'existe pas ; ne réécrit jamais un fichier existant.
- `watch` : `notify_debouncer_full::new_debouncer(200 ms, …)` sur le dossier de configuration (non récursif) et `themes/` (s'il existe ; s'il est créé plus tard, le dossier parent le voit et on l'ajoute) ; on ne garde que les événements qui touchent `config.toml` ou un `themes/*.toml` (création, modification, renommage, suppression) ; ils appellent `changed` une fois par lot. Le dossier de configuration absent : le créer avant de surveiller (vide, sans modèle). `Watch` garde le debouncer ; le lâcher arrête tout. Une erreur de surveillance est journalisée, jamais fatale.
- `SystemOpener` : sous Windows `explorer.exe <chemin>` (pas de `cmd /c start`, qui réinterprète `&` et `%`) ; ouvre avec l'application associée aux `.toml` (sinon le Bloc-notes la propose), `open` sous macOS, `xdg-open` ailleurs ; non bloquant.
- `LocalSession` : `set_colors` remplit la table de l'écouteur ; l'écouteur répond à `Event::ColorRequest(index, format)` par `PtyWrite(format(rgb))` (index 0–255 : palette ; 256+ : avant-plan, fond, curseur selon `NamedColor`) ; `Event::TextAreaSizeRequest(format)` avec la taille de la zone en pixels (`cols × cell_w`, `rows × cell_h`).
- [ ] **Tests** (dossiers temporaires) : fichier absent → `None` ; complet ; clé inconnue → problème avec sa ligne ; mauvais type → problème avec sa ligne ; TOML invalide → erreur avec sa ligne ; ordre de `[keys]` gardé ; `ensure_template` ne réécrit pas, et le modèle se relit sans problème (toutes ses clés sont commentées ou valides) ; thèmes : un bon, un faux ; `watch` : une écriture en place, un remplacement par renommage (écrire `config.toml.tmp` puis renommer) et la modification d'un thème existant déclenchent chacun `changed` en moins de 2 s ; un fichier sans rapport (`autre.txt`) ne le déclenche pas ; lâcher `Watch` arrête (pas d'appel après) ; réponses de couleur : envoyer les **vrais octets** dans la session (`ESC ] 11 ; ? BEL`, `ESC ] 10 ; ? BEL`, `ESC ] 12 ; ? BEL`, `ESC ] 4 ; 1 ; ? BEL`) et vérifier la réponse écrite vers le PTY (fond, avant-plan, curseur du thème, couleur ANSI 1), au format que produit alacritty (`rgb:rrrr/gggg/bbbb`) ; dans alacritty, l'avant-plan, le fond et le curseur arrivent comme `ColorRequest` d'index `NamedColor` (≥ 256), pas 10/11/12 — vérifier dans les sources ; `ESC [ 14 t` → `ESC [ 4 ; h ; w t`. L'écouteur est appelé depuis l'analyseur, verrou du terminal tenu : la table des couleurs a son propre petit verrou (ou un `ArcSwap`-like en std : `RwLock`), jamais le verrou du terminal. **Commits** par sous-partie.

### Task 4 : présentation et composition

- `app` : `TomlConfigStore::in_config_dir()`, `LoadConfig` au démarrage (lecture synchrone : petits fichiers ; mesurer et journaliser la durée), `Services` gagne `config_store`, `opener`, et les problèmes de départ ; `SHELLING_UNICORNS_FONT` est retiré (remplacé par `font.family`) — garder la variable seulement si elle sert encore aux essais, sinon la supprimer.
- `window.rs` :
  - surveillance démarrée à l'ouverture ; `changed` → `UserEvent::ConfigChanged` → relecture (`LoadConfig`) → `apply(old, new)` : fonction pure qui rend la liste d'effets (`Rescale` si police ou taille change ; `Gamma` ; `Palette` si thème change ; `Keys` ; `Behaviour` pour copy_on_select / right_click_paste / close_on_exit / option_as_alt ; `NextSession` pour shell et scrollback, appliqués aux sessions ouvertes ensuite) ; la taille de police courante modifiée par Ctrl+= reste tant que `font.size` du fichier ne change pas ;
  - le gamma a son propre effet `Gamma` (uniforme mis à jour, image redessinée), **pas** de `Rescale` ;
  - thème : `TermPalette` refaite, `pane.set_colors(&theme)`, grille reconstruite ;
  - `set_cell_pixels` envoyé à chaque changement de métriques ;
  - bandeau des problèmes (couleur d'avertissement) : « config.toml : 2 problèmes — ligne 4 : … » (le premier en entier, le nombre des autres), bouton « Ouvrir » ; disparaît quand la configuration relue n'a plus de problème ;
  - action `OpenSettings` (Ctrl+, / Cmd+,) implémentée : `ensure_template` puis `opener.open(path)` ; une erreur → bandeau.
- `grid_renderer.rs` : `TEXT_GAMMA` devient un champ des uniformes (alignement : passer `Globals` à 32 octets si besoin) ; le test hors écran existant (≈ 73 pour 0,5 à 1,8) passe avec la valeur par défaut, et un cas à 1,0 rend ≈ 128.
- `keymap.rs` : `altgr = cfg!(windows)`. macOS : winit 0.30 le fait déjà — `winit::platform::macos::WindowExtMacOS::set_option_as_alt(OptionAsAlt::{None, OnlyLeft, OnlyRight, Both})` à la création de la fenêtre et à chaque changement de réglage (code `#[cfg(target_os = "macos")]`, une conversion pure `OptionAsAlt` du domaine → winit testable partout en la gardant hors cfg si le type winit est disponible sur toutes les plateformes, sinon un test macOS seulement) ; la touche arrive alors avec Alt et le caractère de base, que l'encodage Alt existant traite (`ESC` + caractère). Pas de logique maison.
- [ ] **Tests** : `apply` (chaque changement → ses effets, rien si identique, la taille Ctrl+= gardée), texte du bandeau (1 et plusieurs problèmes), `route` de `OpenSettings`, `conversion `OptionAsAlt`, gamma en uniforme (GPU). **Commits** par sous-partie.

### Task 5 : vérifications

- [ ] fmt, clippy `--workspace --all-targets --all-features -D warnings`, `cargo test --workspace`, `check-architecture.sh` (ajouter `toml` et `dirs-next` si le script a une liste pour l'infrastructure).
- [ ] App en release avec `SHELLING_UNICORNS_CONFIG_DIR` vers un dossier temporaire du scratchpad, **sans frappe ni clic** : 1) sans fichier ; 2) un fichier avec `font.size = 16`, `theme` d'un fichier de `themes/` ; 3) pendant que l'app tourne, réécrire le fichier (taille 11, gamma 1.2) et vérifier dans le journal que la relecture et le changement arrivent en moins de 2 s ; 4) un fichier faux (clé inconnue, valeur hors bornes) : journal et capture du bandeau si possible sans mettre la fenêtre au premier plan. Mémoire et temps de démarrage inchangés (± bruit).
- [ ] Brief : ligne « Configuration » de la table des crates (`notify` + `notify-debouncer-full`, surveillance du dossier) ; notes : le flash de la police de repli au démarrage quand `font.family` est réglée (la police configurée n'arrive qu'avec le chargement de fond, ≈ 300–400 ms) — le **corriger** si simple : résoudre la famille configurée (lecture de la base fontdb, sans l'index de couverture) avant la première image ou au début du fil de chargement, avec un événement dédié ; sinon le noter ; : fenêtre de réglages graphique (plus tard), profils.
- [ ] Liste de vérification manuelle pour l'utilisateur : Ctrl+, ouvre le modèle commenté ; changer `font.size`, `font.gamma`, `theme`, `font.family` et enregistrer : appliqué sans redémarrer ; une faute de frappe → bandeau avec la ligne ; un thème personnel dans `themes/` ; `printf '\e]11;?\a'` (ou équivalent pwsh) répond la couleur de fond ; macOS : `option_as_alt`.
