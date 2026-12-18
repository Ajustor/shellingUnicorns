# Faits d'API vérifiés pour le jalon 3 (18/12/2026)

Vérifiés sur les sources et par des essais compilés ou exécutés sous
Windows 11 (AMD 780M). Essais : `C:\Users\alexa\AppData\Local\Temp\claude\s\691840914253\scratchpad\api-probe`
(temporaire). [EXÉCUTÉ] = lancé ici ; [COMPILÉ] = compile ; [SOURCE] = lu.

Versions : alacritty_terminal 0.26.0 (`default-features = false`, sinon
serde), portable-pty 0.9.0, swash 0.2.11, fontdb 0.24.0, etagere 0.3.1,
wgpu 30.0.2 (31 existe : rester en 30), winit 0.30.13.

## alacritty_terminal 0.26 [EXÉCUTÉ]

- Chemins : `alacritty_terminal::{Term, Grid}`,
  `term::{Config, TermMode, TermDamage, RenderableContent, RenderableCursor, point_to_viewport}`,
  `term::cell::{Cell, Flags}`, `grid::{Dimensions, Scroll, Indexed}`,
  `index::{Point, Line, Column}`, `sync::FairMutex`,
  `event::{Event, EventListener, WindowSize}`,
  `vte::ansi::{Processor, StdSyncHandler, Color, NamedColor, Rgb, CursorShape, CursorStyle}`.
- `Term::new(config: Config, dimensions: &impl Dimensions, listener)`.
  `Config { scrolling_history, .. }` + `Default`. `TermSize` n'est public que
  pour les tests : implémenter `Dimensions` (`total_lines`, `screen_lines`,
  `columns`).
- `trait EventListener { fn send_event(&self, _: Event) {} }`. Vus : OSC 0 →
  `Title(String)` ; `ESC[6n` → `PtyWrite("\e[1;9R")` ; `ESC[c` →
  `PtyWrite("\e[?6c")` ; BEL → `Bell`. `Term` n'envoie jamais `Wakeup`.
  Pas d'accès public au titre : le capter dans l'écouteur. `send_event` est
  appelé **sous le verrou** du `Term` : l'écouteur ne verrouille jamais le
  `Term` et ne notifie pas.
- `Processor::<StdSyncHandler>::new()`, `advance(&mut *term, &bytes)`.
  Mises à jour synchronisées (`ESC[?2026h`) : les octets sont gardés ;
  `processor.sync_timeout().sync_timeout() -> Option<Instant>` donne
  l'échéance (~150 ms), puis `processor.stop_sync(&mut *term)`. Une lecture
  bloquante ne peut pas déclencher l'échéance : boucle avec `recv_timeout`.
- `FairMutex::{new, lock, lease, lock_unfair, try_lock_unfair}`.
- `term.renderable_content()` → `{ display_iter, selection, cursor: { shape, point }, display_offset, colors, mode }`.
  `display_iter` donne `Indexed<&Cell> { point, cell }` ; `point.line` est en
  coordonnées de grille : convertir par
  `point_to_viewport(display_offset, point) -> Option<Point<usize>>`.
- `Cell { c, fg: Color, bg: Color, flags: Flags, extra }` (pas `Copy`).
  Marques combinantes : `cell.zerowidth()`. `漢` : `WIDE_CHAR` puis cellule
  `' '` en `WIDE_CHAR_SPACER`. Flags : `INVERSE, BOLD, ITALIC, UNDERLINE,
  WIDE_CHAR, WIDE_CHAR_SPACER, DIM, HIDDEN, STRIKEOUT,
  LEADING_WIDE_CHAR_SPACER, DOUBLE_UNDERLINE, UNDERCURL, DOTTED_UNDERLINE,
  DASHED_UNDERLINE, ALL_UNDERLINES`.
- `Color::{Named(NamedColor), Spec(Rgb { r, g, b }), Indexed(u8)}`.
  `NamedColor` : `Black = 0 … BrightWhite = 15`, `Foreground = 256`,
  `Background`, `Cursor`, `DimBlack … DimWhite`, `BrightForeground`,
  `DimForeground`. Cellule par défaut : `fg = Named(Foreground)`,
  `bg = Named(Background)`. SGR 1;31 → `Named(Red)` + `BOLD`.
- Curseur : `CursorShape::{Block, Underline, Beam, HollowBlock, Hidden}`
  (`Hidden` tient compte de `SHOW_CURSOR`). Clignotement :
  `term.cursor_style().blinking`.
- `term.resize(dims)` (par valeur), `scroll_display(Scroll::…)`,
  `term.mode() -> &TermMode` (`APP_CURSOR`, `APP_KEYPAD`, `BRACKETED_PASTE`…).
- Dégâts : `term.damage()` (`#[must_use]`) puis `term.reset_damage()`.
- Son `EventLoop`/`tty` : écarté. Sous Windows, la sortie d'une commande qui
  se termine vite est perdue (grille vide avec `echo … & exit 7`).

## portable-pty 0.9 [EXÉCUTÉ sous Windows, SOURCE pour Unix]

- `native_pty_system().openpty(PtySize { rows, cols, pixel_width, pixel_height })`
  → `PtyPair { slave, master }` (erreurs `anyhow`).
- `CommandBuilder::new(prog)`, `.args`, `.env(k, v)`, `.cwd(dir)`.
  `slave.spawn_command(cmd) -> Box<dyn Child + Send + Sync>` (15 à 23 ms).
- `Child::{wait, try_wait, kill, clone_killer}` ;
  `ExitStatus::{exit_code() -> u32, signal() -> Option<&str>}`.
- `master.{resize, try_clone_reader, take_writer}` (`take_writer` une fois).
- **Windows (ConPTY)** : envoie d'abord `ESC[6n` et bloque l'enfant jusqu'à
  la réponse (l'écrivain doit exister avant la première lecture ; le `Term`
  répond par `PtyWrite`). Pas de fin de fichier quand l'enfant se termine :
  elle arrive quand le **master** est libéré. La sortie d'un enfant rapide
  est gardée. `WinChildKiller::kill` rend `Err` quand il réussit : ignorer
  le résultat.
- **Unix** : `EIO` → fin de fichier. Libérer le slave après le lancement.
  Libérer l'écrivain envoie `\n` + VEOF au shell : le garder jusqu'à la
  fermeture.

## Polices, atlas, wgpu, winit (jalon 3b et 3c)

- swash : `FontRef::from_index(&data, 0)`, `font.metrics(&[]).scale(px)`
  (`ascent`, `descent` positif, `leading`), avance
  `font.glyph_metrics(&[]).scale(px).advance_width(font.charmap().map('M'))`,
  rendu `Render::new(&[Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline]).format(zeno::Format::Alpha).render(&mut scaler, gid)`
  → `Image { content: Mask | Color, placement { left, top, width, height }, data }`.
  Les emoji sortent en `Color` (RGBA) : second atlas. Le `─` déborde de la
  cellule (left -1, largeur 12 pour 9,375) : découper par cellule ou
  dessiner les caractères de cadre nous-mêmes.
- fontdb : `load_system_fonts()` prend 0,8 s à froid : hors du fil
  principal. Pas de requête par caractère : parcourir les faces avec la
  charmap de swash, garder une liste de replis préférés et un cache.
- etagere : `AtlasAllocator::new(size2(w, h)).allocate(size2(w, h))` ; le
  rectangle rendu est plus grand que demandé : UV = `rectangle.min` + taille
  demandée. Taille nulle → `None`.
- wgpu 30 : `RenderPipelineDescriptor { …, multiview_mask, cache }`,
  `entry_point: Option<&str>`, `compilation_options`,
  `PipelineLayoutDescriptor { bind_group_layouts: &[Option<&BindGroupLayout>], immediate_size: 0 }`,
  `queue.write_texture(TexelCopyTextureInfo { … }, &bytes, TexelCopyBufferLayout { … }, Extent3d)`,
  `RenderPassColorAttachment { depth_slice: None, … }`. Instances : `bytemuck`
  (dérivation `Pod`, `unsafe_code` interdit). Surface non sRGB : couleurs du
  thème telles quelles. Un adaptateur sans fenêtre fonctionne ici.
- winit 0.30 : `KeyEvent { physical_key, logical_key: Key::{Named, Character, Dead, …}, text, location, state, repeat }`,
  `ModifiersChanged(Modifiers).state()`, `Ime::{Preedit, Commit, …}`,
  `KeyEventExtModifierSupplement::key_without_modifiers()`. AltGr sous
  Windows arrive comme Ctrl+Alt avec un `text` : préférer `text` s'il est
  imprimable.

## Polices embarquées

- Cascadia Code (OFL 1.1, nom réservé « Cascadia Code ») : la version de
  `C:\Windows\Fonts` n'a **pas** les symboles Powerline ; les variantes
  « PL » les ont. Choix : **Cascadia Mono PL** (pas de ligatures, inutiles
  sans moteur de mise en forme). Archive de la v2407.24 (150 Mo) :
  https://github.com/microsoft/cascadia-code/releases/download/v2407.24/CascadiaCode-2407.24.zip
