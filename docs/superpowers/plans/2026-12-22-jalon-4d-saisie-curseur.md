# Jalon 4d — Saisie (IME, touches mortes, pavé numérique), curseur, marges : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** la saisie est complète (F3 du brief) : IME avec texte en composition dessiné au curseur, touches mortes AZERTY sans caractère perdu ni doublé, pavé numérique en mode application, Ctrl/Alt sur les dispositions non latines, les lacunes VT connues ; le curseur suit ce que demandent les programmes (forme, creux, caché, clignotement) et se dessine creux quand la fenêtre n'a pas le focus ; une marge réglable entoure la grille.

**Références :** `docs/BRIEF.md` (F3, « Le clavier brut », tests manuels « Touches mortes `^` et `¨`, IME japonais », risque « Touches mortes et IME avec winit ») ; `docs/superpowers/notes-jalons-3-4.md` (« Branchement (jalon 3c) » : dispositions non latines, lacunes VT, curseur large, curseur creux ; « Configuration (relevé au 4c) » : Option de macOS côté) ; `crates/domain/src/{vt.rs,keys.rs,config.rs}`, `crates/application/src/grid.rs` (`Cursor`, `CursorShape`), `crates/infrastructure/src/term_grid.rs` (curseur, modes), `crates/presentation/src/{keymap.rs,window.rs,instances.rs,grid_renderer.rs,chrome.rs,settings.rs}`, `crates/infrastructure/src/config/{parse.rs,template.rs}` ; sources winit 0.30 (`event::Ime`, `Window::set_ime_allowed`, `set_ime_cursor_area`, `KeyEvent::location`, `KeyLocation`, `ModifiersKeyState`), alacritty_terminal 0.26 (`CursorShape::HollowBlock/Hidden`, `TermMode::LINE_FEED_NEW_LINE`).

**Environnement et règles :** comme au 4c : `RUSTC_WRAPPER=` devant cargo, Git Bash, LF, petits commits qui passent clippy chacun, `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`, ne pas pousser, TDD (rouge d'abord), pas d'`unwrap()` hors tests, `unsafe` interdit, architecture vérifiée, ne jamais affaiblir un test, pas de frappe ni de clic simulés ni de fenêtre mise au premier plan, ne pas écrire dans `%APPDATA%\shellingUnicorns` (essais : `SHELLING_UNICORNS_CONFIG_DIR` dans le scratchpad), arrêter seulement ses propres PID.

**Fini quand :** tests verts ; en release, aucun changement mesurable du démarrage, de la mémoire ni du coût d'une image au repos (le clignotement ne réveille la boucle qu'au rythme du clignotement, et pas du tout fenêtre sans focus ou réduite) ; liste de vérification manuelle remise.

---

### Task 1 : curseur (domaine, infrastructure, rendu)

- `CursorShape` gagne `HollowBlock` ; `Cursor` gagne `wide: bool` (la cellule sous le curseur porte `WIDE`) ; `Hidden` d'alacritty → `visible = false` (au lieu d'un bloc).
- Dessin (`instances.rs`) : `HollowBlock` = contour d'un pixel arrondi à l'échelle (max(1, round(scale))) sans masquer le glyphe ; bloc, contour et souligné couvrent deux cellules si `wide` ; la barre reste à gauche.
- Fenêtre sans focus : tout curseur visible se dessine en `HollowBlock` (comme les autres terminaux), jamais clignotant.
- Clignotement : si `cursor.blinking` (DECSCUSR impair, ou réglage) et la fenêtre a le focus, le curseur alterne visible/caché toutes les 530 ms ; toute frappe ou sortie remet la phase à « visible ». La boucle winit passe en `ControlFlow::WaitUntil(prochain basculement)` seulement dans ce cas ; sinon `Wait` comme aujourd'hui. Basculer ne reconstruit pas les quads de la grille : seulement l'instance du curseur (ou un drapeau d'uniforme) — mesurer.
- Réglage `[cursor]` : `style = "block" | "bar" | "underline"` (défaut block), `blink = false` (défaut ; vrai = clignote quand le programme n'a rien demandé) ; DECSCUSR du programme l'emporte, DECSCUSR 0 revient au réglage. Ajout au modèle commenté, à `RawConfig`/`Config`, aux effets (`Cursor`) du rechargement.
- [ ] **Tests** : conversion des formes (y compris Hidden et HollowBlock) ; `wide` lu de la cellule ; instances : creux (4 côtés, glyphe gardé), large (2 cellules), sans focus → creux ; horloge du clignotement en fonction pure (`blink_phase(now, last_activity) -> (visible, next_toggle)`) ; DECSCUSR 0 → réglage ; parsing et bornes de `[cursor]` ; effet `Cursor` au rechargement. **Commits** par sous-partie.

### Task 2 : IME et touches mortes

- `window.set_ime_allowed(true)` à la création ; `WindowEvent::Ime` :
  - `Preedit(text, range)` : garder le texte de composition ; le dessiner **au curseur**, par-dessus la grille, dans la police de la grille, souligné, fond de la couleur de fond (il peut déborder sur plusieurs cellules, largeur de chaque caractère selon `unicode-width`-like du domaine s'il existe, sinon 2 pour les larges CJK : réutiliser ce que la grille sait déjà) ; le curseur réel est caché pendant la composition ; `Preedit("")` efface.
  - `Commit(text)` : envoyé au shell comme une saisie de texte (même chemin que le texte d'une touche : défilement en bas, sélection effacée, `encode` sans modificateur) ; jamais en double avec un `KeyboardInput` qui porterait le même texte (winit 0.30 : pendant une composition, les `KeyboardInput` arrivent quand même ; ignorer leur texte tant que l'IME est en composition — vérifier dans les sources et par un test de la machine d'état).
  - `Enabled`/`Disabled` : état suivi.
  - `set_ime_cursor_area(position du curseur, taille d'une cellule)` à chaque déplacement du curseur ou changement de métriques, pour que la fenêtre de candidats se place au curseur.
- Touches mortes : `Key::Dead` est ignoré et le caractère composé arrive dans `KeyEvent::text` de la touche suivante (`^` puis `e` → `ê` ; `^` puis espace → `^` ; `^` puis `z` → `^z`). Vérifier ce comportement dans un test de `to_input` sur les `KeyParts` que winit 0.30 produit sous Windows (lire `platform_impl/windows/keyboard.rs` pour savoir quels événements et textes arrivent) ; corriger si un caractère est perdu ou doublé.
- La machine d'état de saisie (`ImeState` en présentation : composition en cours, texte) est pure et testée.
- [ ] **Tests** : machine d'état IME (preedit, commit, preedit vide, KeyboardInput pendant la composition ignoré, Disabled efface) ; largeur et position du texte de composition (cellules couvertes) ; touches mortes (les trois cas ci-dessus, et `¨` puis `i` → `ï`). **Commits**.

### Task 3 : clavier, lacunes VT

- **Pavé numérique** : `KeyInput` gagne `keypad: bool` (winit `KeyEvent::location == KeyLocation::Numpad`). En `app_keypad` (DECKPAM) : chiffres `ESC O p`…`ESC O y`, `.` `ESC O n`, `+` `ESC O k`, `-` `ESC O m`, `*` `ESC O j`, `/` `ESC O o`, Entrée `ESC O M`, `=` `ESC O X` (conventions xterm) ; hors mode, le texte normal. Avec Verr. Num. désactivé, winit donne déjà des touches nommées (flèches…) : inchangé.
- **Dispositions non latines** : Ctrl/Alt + lettre dont le caractère n'est pas ASCII (`с` cyrillique) → retomber sur la touche physique (`KeyCode::KeyA`…`KeyZ`, chiffres) pour l'octet de contrôle / la lettre après `ESC`. Le texte non modifié reste celui de la disposition.
- **Lacunes** : Alt+Maj+Tab → `ESC ESC [ Z` ; F13–F24 (xterm : `ESC [ 25 ~` … avec modificateurs ; reprendre la table xterm F13=`ESC [ 1 ; 2 P`… — choisir la convention de xterm `modifyFunctionKeys` par défaut et la documenter) ; mode LNM (`TermModes.line_feed`, depuis `TermMode::LINE_FEED_NEW_LINE`) : Entrée envoie `\r\n`.
- **macOS, côté d'Option** : avec `option_as_alt` réglé sur un seul côté (ou `none`), Option de l'autre côté ne doit pas ajouter Alt : utiliser `ModifiersKeyState` (winit `Modifiers::lalt_state()/ralt_state()`) pour décider ; logique pure testée partout (`alt_applies(option_as_alt, left_pressed, right_pressed) -> bool`), branchement `#[cfg(target_os = "macos")]`.
- [ ] **Tests** (rstest) : table du pavé en mode application et normal ; Ctrl+`с` (physique KeyC) → `0x03`, Alt+`ф` (physique KeyA) → `ESC a` ; Alt+Maj+Tab ; F13–F24 avec et sans modificateurs ; LNM ; `alt_applies`. **Commits**.

### Task 4 : marges

- Réglage `[window] padding = 4` (en points logiques, 0 à 64, défaut 4 ; problème au-delà) : espace entre le bord de la zone du terminal (sous la barre de titre) et la grille, rempli par la couleur de fond du thème. La taille de la grille (colonnes, lignes) se calcule sur la zone moins la marge ; la souris et la sélection en tiennent compte (`geometry()`) ; l'IME aussi (`set_ime_cursor_area`).
- Le reste en bas et à droite (zone non multiple de la cellule) reste de la couleur de fond, comme aujourd'hui.
- Rechargement à chaud : effet `Padding` → redimensionner la grille.
- [ ] **Tests** : calcul de la grille avec marge (dont zone plus petite qu'une cellule après marge : garder la dernière taille valide) ; conversion pixel → cellule avec marge ; parsing et bornes ; effet au rechargement ; modèle commenté. **Commits**.

### Task 5 : vérifications

- [ ] fmt, clippy `--workspace --all-targets --all-features -D warnings`, `cargo test --workspace`, `check-architecture.sh`.
- [ ] Release, `SHELLING_UNICORNS_CONFIG_DIR` dans le scratchpad, sans frappe ni clic : démarrage et mémoire comparés à master (3 essais chacun) ; avec `cursor.blink = true`, compter les images dessinées en 10 s fenêtre au premier plan… impossible sans la mettre au premier plan : mesurer plutôt avec la fenêtre réduite (0 image attendue) et vérifier dans le journal (trace de débogage du nombre d'images, derrière `RUST_LOG=debug`) que le réveil suit 530 ms quand la fenêtre a le focus si l'utilisateur la met lui-même au premier plan — sinon le laisser à la liste manuelle.
- [ ] Notes : ce qui reste (IME sous Wayland/macOS à vérifier, glyphes de composition très longs, etc.).
- [ ] Liste de vérification manuelle : IME japonais (Microsoft IME : `nihongo` → candidats au curseur, validation, annulation par Échap), touches mortes `^` `¨` en AZERTY (`ê`, `ï`, `^` seul, `^z`), pavé numérique dans `vim` (mode application) et dans le shell, Ctrl+C en disposition russe, curseur : barre dans `vim` en insertion (`printf '\e[6 q'`), clignotant (`printf '\e[5 q'`), creux quand on clique ailleurs, caché (`printf '\e[?25l'`), sur `漢` il couvre deux cellules ; marge : `[window] padding = 12` appliqué à chaud.
