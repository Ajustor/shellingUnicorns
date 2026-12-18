# Jalon 4b — Polices : cadres dessinés, taille réglable, repli et emoji : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Plus aucun caractère vide ni joint visible : cadres, blocs et symboles Powerline dessinés par nous à la taille exacte des cellules ; taille de police réglable au clavier et à la molette ; repli sur les polices du système (CJK, symboles Nerd Font de l'invite, emoji en couleur) ; police principale choisie dans la configuration.

**Architecture:**
- **Domaine** : rien de neuf sauf, si utile, la classification pure des caractères dessinés par nous (`procedural::kind(ch)` peut vivre en présentation : c'est du rendu).
- **Application** : un port `SystemFonts` (découverte des polices du système, données en lecture seule).
- **Infrastructure** : `FontdbFonts` sur `fontdb` 0.24 (déjà dans le registre local), découverte et choix de la police qui contient un caractère.
- **Présentation** : `procedural.rs` (masques des cadres), `font.rs` devient une chaîne de polices (principale + replis), deux atlas (masques R8 et couleur RGBA), trois sortes d'instances de glyphes dans le shader.

**Ordre des tâches :** glyphes dessinés → taille de police → port et découverte → repli → emoji en couleur → police principale choisie. Chacune laisse l'app utilisable.

**Hors périmètre (noté pour plus tard) :** grappes de graphèmes (séquences ZWJ 👨‍👩‍👧, drapeaux, teintes de peau, marques combinantes, sélecteur de variation U+FE0F) — `Cell` ne porte qu'un `char` ; seul le premier caractère est dessiné. Ligatures (hors périmètre de la v1, brief). Rendu sous-pixel (ClearType). Barre de réglages graphique (4c).

**Références :** `docs/BRIEF.md` (F7, « Rendu GPU de la grille », table des crates : `fontdb` 0.24) ; `docs/superpowers/notes-jalons-3-4.md` (« Rendu de la grille ») ; essai du 18/12 (ci-dessous) ; sources `~/.cargo/registry/src/*/{fontdb-0.24.0,swash-0.2.11}` ; code existant `crates/presentation/src/{font.rs,atlas.rs,instances.rs,grid_renderer.rs,window.rs,keymap.rs,mouse.rs}`.

**Essai du 18/12/2026** (swash 0.2.11, 23,89 px, cellule 14 × 28) :
| Caractère | Police | Résultat |
| --- | --- | --- |
| 🦄 U+1F984, ☺ U+263A | `C:\Windows\Fonts\seguiemj.ttf` (COLR/CPAL + glyf) | `Content::Color`, 24 × 24, left 4–5, top 21 ; tous les pixels ont r,g,b ≤ a (**probablement prémultiplié : à vérifier par un test**) |
| 漢 U+6F22 | `msyh.ttc` | masque 24 × 23, left 0, top 20 |
| カ U+30AB | `YuGothR.ttc` | masque 17 × 18 |
| U+E0B6, U+F07B | `%LOCALAPPDATA%\Microsoft\Windows\Fonts\CaskaydiaCoveNerdFont-Regular.ttf` | masques 15 × 29 (déborde la cellule) et 23 × 21 |
`fontdb::Database::load_system_fonts` lit aussi le dossier de polices de l'utilisateur sous Windows (`AppData\Local\Microsoft\Windows\Fonts`). fontdb ne dit pas quelle police contient un caractère : il faut lire la table `cmap` (ttf-parser, dépendance de fontdb).

**Environnement :** `RUSTC_WRAPPER=` devant cargo, Git Bash sous Windows, LF, commits avec `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`, ne pas pousser, pas d'`unwrap()` hors tests, `unsafe` interdit dans nos crates (le `memmap` interne de fontdb est permis). Pas de frappe ni de clic simulés. API différente du plan : suivre les sources, adapter au minimum, signaler. Ne jamais affaiblir un test. **Les tests ne dépendent pas des polices du système** (la CI en a peu) : faux `SystemFonts` ; un test qui lit une vraie police du système se saute (message) si elle est absente.

**Fini quand :** tests verts ; dans l'app, l'invite oh-my-posh de l'utilisateur s'affiche avec ses icônes, les cadres de htop/vim/lazygit n'ont plus de joints, 漢字 et 🦄 s'affichent, Ctrl+= / Ctrl+- / Ctrl+0 et Ctrl+molette changent la taille ; démarrage toujours sans attente visible ; mémoire mesurée (gestionnaire des tâches ou journal) une fois les replis utilisés.

---

### Task 1 : glyphes dessinés (cadres, blocs, Powerline) et sortes d'instances

Le shader applique aujourd'hui `pow(a, TEXT_GAMMA)` à tout glyphe : un ombrage à 50 % sortirait à 29 %. Il faut des sortes distinctes :
- `KIND_SOLID` (0) inchangé ;
- `KIND_GLYPH` (1) : couverture de police, avec le gamma ;
- `KIND_MASK` (2) : masque dessiné par nous, opacité linéaire (sans gamma) ;
- `KIND_COLOR` (3, Task 5) : couleur de l'atlas couleur, non teintée.

`procedural.rs` (pur) : `fn draws(ch) -> bool` et `fn mask(ch, metrics) -> Option<RasterGlyph>` (masque de la taille exacte de la cellule, `left = 0`, `top = baseline`, donc collé aux bords ; pas de découpe). Caractères :
- U+2500–U+257F : traits fins, gras, doubles, tiretés (2, 3, 4 tirets), coins arrondis ╭╮╯╰ (quart de cercle anticrénelé), diagonales ╱╲╳ ; épaisseur fine = `stroke` (au moins 1 px), grasse = 2 × fine ; les traits passent par le centre de la cellule arrondi au pixel, de sorte qu'un trait horizontal se raccorde exactement à son voisin et un vertical à celui de la ligne suivante ;
- U+2580–U+259F : demi-blocs, huitièmes, quadrants, ombrages ░▒▓ (opacité 25 %, 50 %, 75 % : remplissage uniforme, pas de motif) ;
- Powerline U+E0B0–U+E0B3 (triangles pleins et creux), U+E0B4–U+E0B7 (demi-disques pleins et creux), U+E0B8–U+E0BF (triangles en diagonale) : bords anticrénelés (sur-échantillonnage 4×4 ou distance au bord).
Les glyphes dessinés passent par l'atlas (clé `GlyphKey` avec le style ; gras = même masque), en `KIND_MASK`, et ne sont jamais coupés ni décalés par le gras/l'italique.

- [ ] **Tests** (rouges d'abord) : `─` couvre toute la largeur à la ligne médiane et rien ailleurs ; `│` toute la hauteur ; `┼` les deux ; épaisseur grasse ≥ 2 × fine ; `█` plein partout ; `▀` moitié haute pleine, basse vide ; `░` ≈ 25 % partout ; `` (E0B0) plein à gauche au milieu, vide en haut à droite, symétrique haut/bas ; `╭` : pixel du coin intérieur vide, raccord exact avec `─` à droite et `│` en bas (mêmes colonnes/lignes de pixels) ; pour plusieurs `CellMetrics` (impair, pair, 1,25 ×) le trait fin est toujours à la même ligne entre `─`, `┼`, `├`. `instances` : un `─` produit un `KIND_MASK` exactement à la cellule. GPU (test hors écran existant) : un `KIND_MASK` à 50 % sort à ≈ 50 % (pas 29 %).
- [ ] **Commit** `feat(presentation): cadres, blocs et symboles Powerline dessinés à la taille des cellules`.

---

### Task 2 : taille de police réglable

- Actions `FontLarger`, `FontSmaller`, `FontReset` implémentées (`keymap::implemented`) : ±1 pt, bornes celles de la configuration (6 à 72 pt, voir `domain::config`), reset → `config.font_size`. **Ctrl+molette** (Cmd+molette sur macOS) : un cran = ±1 pt, intercepté **avant** `wheel_route` (même en mode souris d'une application).
- Changement de taille = même chemin que le changement d'échelle (`rescale`) : nouveau `Rasterizer`, atlas(es) vidé(s) **y compris les entrées « rien à dessiner » et `refused`**, nouvelle taille de grille → `pane.set_size` (le PTY est redimensionné), image redessinée. Une fonction pure `next_font_size(current, action, config) -> f32` testée.
- [ ] **Tests** : `next_font_size` (bornes, reset), `route` : Ctrl+= / Ctrl+- / Ctrl+0 → actions ; la molette avec Ctrl ne part pas à l'application ni à l'historique (fonction d'aiguillage de la molette testée). **Commit** `feat(presentation): taille de police au clavier et à la molette`.

---

### Task 3 : port `SystemFonts` et découverte (fontdb)

```rust
// application::ports
/// Les octets d'une police (fichier projeté en mémoire ou copie), partagés.
pub type FontBytes = Arc<dyn AsRef<[u8]> + Send + Sync>;
pub struct FontFace { pub data: FontBytes, pub index: u32, pub family: String }
pub struct FaceQuery<'a> { pub family: &'a str, pub bold: bool, pub italic: bool }

pub trait SystemFonts: Send + Sync {
    /// Une police de cette famille (variante grasse/italique si elle existe).
    fn family(&self, query: &FaceQuery<'_>) -> Option<FontFace>;
    /// Une police du système qui contient `ch` (ordre : liste préférée de la
    /// plateforme, polices « Nerd Font » d'abord pour la zone privée
    /// U+E000–U+F8FF et U+F0000+, puis toutes les autres).
    fn covering(&self, ch: char) -> Option<FontFace>;
}
```
- Faux `FakeFonts` dans `fakes` : table `char → FontFace` et familles, avec des octets de police de test. **Police de test :** la police embarquée de `presentation` n'est pas visible depuis `application` ; les tests de `presentation` construisent leurs `FontFace` à partir de `EMBEDDED` (Cascadia sert alors de « repli » pour des caractères qu'on fait passer pour absents de la principale via un faux, ce qui suffit à tester la chaîne).
- `infrastructure::system_fonts::FontdbFonts` :
  - `FontdbFonts::load()` (appelée **hors du fil de l'interface**) : `Database::load_system_fonts`, données partagées sans copie (`make_shared_face_data` / `Source::SharedFile` projeté en mémoire — vérifier dans les sources ce qui est sûr et ce que ça coûte ; ne jamais copier `msyh.ttc` (20 Mo) sur le tas) ;
  - `covering` : ordre préféré par plateforme (Windows : Segoe UI Emoji, Segoe UI Symbol, polices dont la famille contient « Nerd Font » (pour la zone privée), Microsoft YaHei, Yu Gothic, Malgun Gothic, SimSun, puis le reste ; macOS : Apple Color Emoji, Menlo, PingFang SC, Hiragino Sans, Apple SD Gothic Neo, Symbols Nerd Font ; Linux : Noto Color Emoji, Noto Sans CJK, DejaVu Sans, Symbols Nerd Font, puis le reste) ; vérifier la couverture par la `cmap` (ttf-parser) ; **cache `char → Option<ID>`**, ratés compris ; cache des faces déjà ouvertes ;
  - `family` : requête fontdb (`Query` avec poids/style), `None` si absente.
  - `fontdb` (features : sans `fontconfig` si ça tire des dépendances lourdes ? vérifier ; sous Linux, garder `fontconfig` pour trouver les polices, c'est du Rust pur) dans `infrastructure/Cargo.toml` ; `check-architecture.sh` : vérifier qu'aucune règle n'interdit fontdb hors presentation, et que presentation ne dépend pas de fontdb.
- [ ] **Tests** : unitaires sur l'ordre et le cache avec un `Database` construit à partir de la police embarquée chargée en binaire (`load_font_data`) ; un test « système » qui charge les vraies polices et cherche 漢 et 🦄, **sauté** s'il ne trouve aucune police (CI) ; durée de `load()` journalisée. **Commit** `feat: polices du système derrière un port (fontdb)`.

---

### Task 4 : repli dans le rendu

- `Services` gagne `fonts: Arc<dyn SystemFonts>` **chargé en arrière-plan** : `app` passe une fabrique ou un `OnceLock` rempli par un fil lancé au démarrage, après la création de la fenêtre ; à la fin du chargement, réveil de la boucle (`UserEvent`), et **toutes les entrées « rien à dessiner » (`None`) et `refused` de l'atlas sont oubliées**, puis la grille est reconstruite. Avant la fin du chargement, un caractère absent de la principale n'est pas dessiné (comme aujourd'hui).
- `font.rs` : `FontChain` = principale (embarquée ou choisie, Task 6) + replis ouverts à la demande (`FontRef` sur les octets partagés, `ScaleContext` commun). `rasterize(ch, style)` : principale si sa `cmap` contient `ch`, sinon `covering(ch)`.
- **Ajustement d'un glyphe de repli** : mise à l'échelle pour tenir dans la portée (1 cellule, 2 si `WIDE`) en largeur et en hauteur, sans dépasser la taille de la principale ; ligne de base de la principale ; centré horizontalement. Un glyphe de la zone privée (icône Nerd Font) suivi d'une cellule vide **peut déborder dans cette cellule** (comme les terminaux qui affichent bien les invites) ; sinon il est réduit à une cellule.
- [ ] **Tests** (faux `SystemFonts`) : un caractère absent de la principale est rastérisé par le repli ; il tient dans sa cellule (ou ses deux) ; une icône PUA suivie d'un blanc a jusqu'à 2 cellules, suivie d'un caractère 1 seule ; après « polices chargées », un `None` mémorisé est redemandé ; aucun appel au repli pour un caractère de la principale. **Commit** `feat(presentation): repli sur les polices du système (CJK, symboles)`.

---

### Task 5 : emoji en couleur

- Second atlas `GlyphAtlas` en RGBA (4 octets par pixel ; généraliser `GlyphAtlas`/`Upload` avec le nombre d'octets par pixel) et seconde texture `Rgba8Unorm` dans `GridRenderer` (liaison 3) ; `KIND_COLOR` lit cette texture.
- **Prémultiplication** : vérifier par un test ce que swash rend pour `Content::Color` (un pixel de bord connu) ; le shader rend une couleur non prémultipliée (`ALPHA_BLENDING`), en divisant si besoin.
- Pas de teinte ni de gamma ; sous un curseur bloc, l'emoji garde ses couleurs ; un emoji (souvent `WIDE`) est mis à l'échelle comme un glyphe de repli.
- [ ] **Tests** : `Content::Color` va dans l'atlas couleur et produit un `KIND_COLOR` ; un masque de police n'y va jamais ; GPU hors écran : un pixel couleur semi-transparent connu sort à la bonne valeur sur un fond connu ; le curseur bloc ne change pas la couleur d'un `KIND_COLOR`. **Commit** `feat(presentation): emoji en couleur (atlas RGBA)`.

---

### Task 6 : police principale choisie dans la configuration

- `config.font_family = Some(nom)` → `fonts.family(nom, régulier)` ; trouvée : elle devient la principale, avec ses vraies variantes grasse et italique si `family(nom, bold/italic)` les trouve (sinon gras et italique synthétiques comme aujourd'hui) ; introuvable : police embarquée + avertissement dans le bandeau d'information (« Police « X » introuvable : Cascadia Mono PL utilisée. »). Le choix se fait quand les polices sont chargées (la première image utilise l'embarquée ; bascule ensuite, une seule fois).
- Une police principale non monospace est acceptée, avec un avertissement dans le journal.
- [ ] **Tests** (faux) : famille trouvée → principale ; variantes réelles utilisées pour le gras ; introuvable → embarquée + texte du bandeau. **Commit** `feat(presentation): police principale choisie dans la configuration`.

---

### Task 7 : vérifications

- [ ] fmt, clippy `--workspace --all-targets --all-features -D warnings`, `cargo test --workspace`, `check-architecture.sh`.
- [ ] App en release, **sans frappe ni clic** : journal (durée de chargement des polices, pas d'erreur wgpu, pas d'images au repos), mémoire du processus après l'arrivée de l'invite (`Get-Process` → `WorkingSet64`, `PrivateMemorySize64`) avant/après le 4b ; capture de la fenêtre si elle peut être prise sans la mettre au premier plan, sinon le dire.
- [ ] Notes : graphèmes, ligatures, LRU de l'atlas (déjà noté), réglage du gamma (4c).
- [ ] Liste de vérification manuelle pour l'utilisateur : invite oh-my-posh (icônes, arrondis), `htop` et `vim` (cadres sans joints), `echo 漢字 カナ 한글 🦄 ☺ ✓`, Ctrl+= / Ctrl+- / Ctrl+0 et Ctrl+molette (la fenêtre garde sa taille, la grille change), `font_family = "CaskaydiaCove Nerd Font"` (quand la configuration TOML existera au 4c : à ce stade, tester par une variable d'environnement de débogage si l'implémenteur en ajoute une, sinon reporter).
