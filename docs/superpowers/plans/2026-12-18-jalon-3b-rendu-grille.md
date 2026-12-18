# Jalon 3b — Polices, atlas et rendu GPU de la grille : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Dessiner un `GridBuffer` dans la fenêtre avec notre pipeline wgpu (fonds, texte, curseur, soulignés), la police embarquée Cascadia Mono PL, sous l'interface egui ; montré sur une grille de démonstration (le vrai shell est branché au 3c).

**Architecture:** Tout est dans `presentation`. Les parties testables sans GPU sont séparées : `font` (métriques de cellule et rastérisation swash), `atlas` (placement etagere et cache des glyphes, côté CPU), `palette` (couleurs symboliques → RVBA avec le thème), `instances` (un `GridBuffer` → une liste de quads). La partie GPU (`grid_renderer`) ne fait que téléverser et dessiner, en un seul appel instancié dans la passe existante, avant egui. Le panneau central d'egui devient transparent : la grille se voit dessous.

**Hors périmètre (jalon 4) :** polices de repli et emoji couleur (fontdb), sélection, historique, souris, taille de police réglable, dessin procédural des caractères de cadre, suivi des lignes sales. Un caractère absent de la police n'est pas dessiné.

**Tech Stack:** swash 0.2, etagere 0.3, bytemuck 1 (`derive`), wgpu 30, egui 0.38.

**Références :** `docs/superpowers/notes-api-jalon-3.md` (section polices, atlas, wgpu : **à lire**), essais compilés `docs/superpowers/essais-api/{gpu_probe.rs,font_probe.rs}` (le pipeline de `gpu_probe.rs` a tourné sans erreur de validation sur un adaptateur sans fenêtre), `docs/BRIEF.md` « Rendu GPU de la grille ». Code existant : `crates/presentation/src/{window.rs,gpu.rs,chrome.rs}`.

**Environnement :** `RUSTC_WRAPPER=` devant cargo, Git Bash sous Windows, LF, commits avec la ligne `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`, ne pas pousser. Si une API diffère du plan, suivre les essais et les sources (`~/.cargo/registry/src/*/`), adapter au minimum et le signaler. Ne jamais affaiblir un test.

**Fini quand :** les tests passent ; `cargo run -p app` montre la grille de démonstration nette (texte, 16 couleurs + 256 + vraies couleurs, gras, italique, souligné, barré, inverse, caractères larges, cadres et symboles Powerline, curseur) sous la barre de titre, qui suit le redimensionnement et le changement d'échelle de l'écran ; une image est dessinée seulement quand il le faut (pas de boucle).

---

## Structure des fichiers

| Fichier | Rôle |
| --- | --- |
| `crates/presentation/assets/fonts/CascadiaMonoPL-Regular.ttf` | déjà commité (avec `OFL-CascadiaCode.txt`) |
| `crates/presentation/src/font.rs` | `CellMetrics`, `GlyphStyle`, `RasterGlyph`, `Rasterizer` |
| `crates/presentation/src/atlas.rs` | `GlyphKey`, `AtlasSlot`, `GlyphAtlas` (CPU) |
| `crates/presentation/src/palette.rs` | `TermPalette` : `CellColor` → `[f32; 4]` |
| `crates/presentation/src/instances.rs` | `Instance` (Pod), `build_instances` |
| `crates/presentation/src/grid_renderer.rs` | pipeline, tampons, texture de l'atlas, dessin |
| `crates/presentation/src/demo.rs` | grille de démonstration (retirée au 3c) |
| `crates/presentation/src/{chrome.rs,window.rs}` | panneau transparent, zone de la grille, branchement |
| `scripts/check-architecture.sh` | `swash etagere bytemuck` permis dans presentation |

---

### Task 1 : dépendances et police (font.rs)

Taille en pixels = taille en points × 4/3 × facteur d'échelle de l'écran (convention 96 ppp des terminaux). La cellule : largeur = avance de `M` arrondie au pixel ; hauteur = `ceil(ascent + descent + leading)` ; ligne de base = `round(ascent + leading / 2)` depuis le haut de la cellule. Gras par épaississement (`Render::embolden`), italique par inclinaison de 12° (transformation `zeno`), comme le font les terminaux sans variantes de police.

**Files:** workspace `Cargo.toml` (`swash = "0.2"`, `etagere = "0.3"`, `bytemuck = { version = "1", features = ["derive"] }`), `crates/presentation/Cargo.toml` (les trois), `scripts/check-architecture.sh` (ajouter `swash etagere bytemuck` à la ligne `check presentation`), `crates/presentation/src/lib.rs` (`mod font;` — privé, comme les modules suivants), Create `crates/presentation/src/font.rs`.

- [ ] **Step 1 : tests** (rouges)

```rust
//! La police du terminal : métriques de cellule et rastérisation des glyphes.

#[cfg(test)]
mod tests {
    use super::*;

    fn raster() -> Rasterizer {
        Rasterizer::new(EMBEDDED, 13.0 * 4.0 / 3.0).expect("police embarquée lisible")
    }

    fn ink(glyph: &RasterGlyph) -> u64 {
        glyph.data.iter().map(|&a| u64::from(a)).sum()
    }

    #[test]
    fn la_cellule_a_des_dimensions_de_police_a_chasse_fixe() {
        let m = raster().metrics();
        assert!(m.width >= 8.0 && m.width <= 12.0, "{m:?}");
        assert!(m.height > m.width * 1.6 && m.height < m.width * 2.6, "{m:?}");
        assert!(m.baseline > 0.0 && m.baseline < m.height, "{m:?}");
        assert_eq!(m.width, m.width.round());
        assert_eq!(m.height, m.height.round());
    }

    #[test]
    fn la_cellule_grandit_avec_la_taille() {
        let small = Rasterizer::new(EMBEDDED, 12.0).expect("police").metrics();
        let large = Rasterizer::new(EMBEDDED, 24.0).expect("police").metrics();
        assert!(large.width > small.width && large.height > small.height);
    }

    #[test]
    fn une_lettre_a_de_l_encre_et_un_masque_de_sa_taille() {
        let glyph = raster().rasterize('A', GlyphStyle::REGULAR).expect("A existe");
        assert!(glyph.width > 0 && glyph.height > 0);
        assert_eq!(glyph.data.len(), (glyph.width * glyph.height) as usize);
        assert!(ink(&glyph) > 0);
    }

    #[test]
    fn un_espace_n_a_rien_a_dessiner() {
        assert_eq!(raster().rasterize(' ', GlyphStyle::REGULAR), None);
    }

    #[test]
    fn un_caractere_absent_de_la_police_n_est_pas_dessine() {
        assert_eq!(raster().rasterize('\u{10FFFD}', GlyphStyle::REGULAR), None);
    }

    #[test]
    fn les_symboles_powerline_et_les_cadres_sont_dans_la_police() {
        let mut r = raster();
        for ch in ['\u{E0B0}', '\u{E0A0}', '─', '│', '█'] {
            assert!(r.rasterize(ch, GlyphStyle::REGULAR).is_some(), "{ch:?}");
        }
    }

    #[test]
    fn le_gras_a_plus_d_encre_et_l_italique_penche() {
        let mut r = raster();
        let regular = r.rasterize('H', GlyphStyle::REGULAR).expect("H");
        let bold = r.rasterize('H', GlyphStyle { bold: true, italic: false }).expect("H gras");
        let italic = r.rasterize('H', GlyphStyle { bold: false, italic: true }).expect("H italique");
        assert!(ink(&bold) > ink(&regular));
        assert!(italic.width > regular.width);
    }

    #[test]
    fn des_donnees_qui_ne_sont_pas_une_police_sont_refusees() {
        assert!(Rasterizer::new(b"pas une police", 16.0).is_err());
    }
}
```
Run `RUSTC_WRAPPER= cargo test -p presentation font` : FAIL (compilation).

- [ ] **Step 2 : implémenter** (au-dessus de `#[cfg(test)]`)

```rust
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Angle, Format, Transform};
use swash::FontRef;
use thiserror::Error;

/// Cascadia Mono PL (licence OFL, voir `assets/fonts/OFL-CascadiaCode.txt`).
pub const EMBEDDED: &[u8] = include_bytes!("../assets/fonts/CascadiaMonoPL-Regular.ttf");

/// Les données ne sont pas une police lisible.
#[derive(Debug, Error)]
#[error("police illisible")]
pub struct FontError;

/// La taille d'une cellule, en pixels physiques.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellMetrics {
    pub width: f32,
    pub height: f32,
    /// Distance du haut de la cellule à la ligne de base.
    pub baseline: f32,
    /// Épaisseur des soulignés et barrés (au moins 1 px).
    pub stroke: f32,
}

/// Le style d'un glyphe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphStyle {
    pub bold: bool,
    pub italic: bool,
}

impl GlyphStyle {
    pub const REGULAR: Self = Self { bold: false, italic: false };
}

/// Un glyphe rastérisé : un masque d'opacité de `width × height` octets,
/// placé à `left` pixels de l'origine de la cellule et `top` pixels
/// au-dessus de la ligne de base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RasterGlyph {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Rastérise les glyphes d'une police à une taille donnée.
pub struct Rasterizer {
    font: FontRef<'static>,
    context: ScaleContext,
    px: f32,
    metrics: CellMetrics,
}

impl Rasterizer {
    pub fn new(data: &'static [u8], px: f32) -> Result<Self, FontError> {
        let font = FontRef::from_index(data, 0).ok_or(FontError)?;
        let scaled = font.metrics(&[]).scale(px);
        let advance = font
            .glyph_metrics(&[])
            .scale(px)
            .advance_width(font.charmap().map('M'));
        let metrics = CellMetrics {
            width: advance.round().max(1.0),
            height: (scaled.ascent + scaled.descent + scaled.leading).ceil().max(1.0),
            baseline: (scaled.ascent + scaled.leading / 2.0).round(),
            stroke: scaled.stroke_size.round().max(1.0),
        };
        Ok(Self { font, context: ScaleContext::new(), px, metrics })
    }

    pub fn metrics(&self) -> CellMetrics {
        self.metrics
    }

    /// Le masque de `ch`, ou `None` s'il n'y a rien à dessiner (espace,
    /// caractère absent de la police).
    pub fn rasterize(&mut self, ch: char, style: GlyphStyle) -> Option<RasterGlyph> {
        let glyph = self.font.charmap().map(ch);
        if glyph == 0 {
            return None;
        }
        let mut scaler = self.context.builder(self.font).size(self.px).hint(true).build();
        let mut render = Render::new(&[
            Source::ColorOutline(0),
            Source::ColorBitmap(StrikeWith::BestFit),
            Source::Outline,
        ]);
        render.format(Format::Alpha);
        if style.bold {
            render.embolden(self.px / 24.0);
        }
        if style.italic {
            render.transform(Some(Transform::skew(Angle::from_degrees(12.0), Angle::ZERO)));
        }
        let image = render.render(&mut scaler, glyph)?;
        if image.placement.width == 0 || image.placement.height == 0 {
            return None;
        }
        Some(RasterGlyph {
            left: image.placement.left,
            top: image.placement.top,
            width: image.placement.width,
            height: image.placement.height,
            data: image.data,
        })
    }
}
```

Notes : si le glyphe sort en `Content::Color` (emoji), ne garder que le canal alpha (un octet sur quatre) : la couleur arrive au jalon 4. Si `Angle::from_degrees`/`Transform::skew` ont d'autres noms dans zeno 0.3, les trouver dans les sources ; l'inclinaison doit pencher vers la droite (le test `italic.width > regular.width` le vérifie). Si `Render::embolden` n'existe pas, épaissir en dessinant le glyphe deux fois avec 1 px de décalage (dans `instances`, Task 4) et le signaler.

- [ ] **Step 3 :** `RUSTC_WRAPPER= cargo test -p presentation font` : PASS (8). Clippy propre ; `bash scripts/check-architecture.sh` : OK.
- [ ] **Step 4 : Commit** `feat(presentation): police embarquée, métriques de cellule et rastérisation`

---

### Task 2 : l'atlas des glyphes, côté CPU (atlas.rs)

Une texture `R8Unorm` carrée (1024 px au départ, 2048 au plus). Chaque glyphe est rastérisé une fois ; son emplacement est gardé (ou l'absence de glyphe, pour ne pas le redemander). Les masques à téléverser s'accumulent jusqu'à la prochaine image. Atlas plein : on l'agrandit une fois jusqu'à 2048, puis on le vide (tout se rastérise de nouveau).

**Files:** Create `crates/presentation/src/atlas.rs` ; `lib.rs` : `mod atlas;`.

- [ ] **Step 1 : tests** (rouges)

```rust
//! L'atlas des glyphes, côté CPU : où chaque glyphe est rangé dans la
//! texture, et ce qu'il reste à téléverser.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::{GlyphStyle, RasterGlyph};

    fn key(ch: char) -> GlyphKey {
        GlyphKey { ch, style: GlyphStyle::REGULAR }
    }

    fn glyph(w: u32, h: u32) -> RasterGlyph {
        RasterGlyph { left: 1, top: 10, width: w, height: h, data: vec![200; (w * h) as usize] }
    }

    #[test]
    fn un_glyphe_est_rasterise_une_fois_et_televerse_une_fois() {
        let mut atlas = GlyphAtlas::new(256, 1024);
        let mut calls = 0;
        for _ in 0..3 {
            let slot = atlas.get_or_insert(key('a'), || {
                calls += 1;
                Some(glyph(8, 12))
            });
            assert!(matches!(slot, Lookup::Found(Some(_))));
        }
        assert_eq!(calls, 1);
        assert_eq!(atlas.take_uploads().len(), 1);
        assert!(atlas.take_uploads().is_empty());
    }

    #[test]
    fn l_emplacement_garde_la_taille_et_le_decalage_du_glyphe() {
        let mut atlas = GlyphAtlas::new(256, 1024);
        let Lookup::Found(Some(slot)) = atlas.get_or_insert(key('a'), || Some(glyph(8, 12))) else {
            panic!("emplacement attendu");
        };
        assert_eq!((slot.width, slot.height, slot.left, slot.top), (8, 12, 1, 10));
        let uploads = atlas.take_uploads();
        assert_eq!((uploads[0].x, uploads[0].y), (slot.x, slot.y));
        assert_eq!(uploads[0].data.len(), 96);
    }

    #[test]
    fn un_glyphe_sans_dessin_est_retenu_comme_tel() {
        let mut atlas = GlyphAtlas::new(256, 1024);
        let mut calls = 0;
        for _ in 0..2 {
            let found = atlas.get_or_insert(key(' '), || {
                calls += 1;
                None
            });
            assert!(matches!(found, Lookup::Found(None)));
        }
        assert_eq!(calls, 1);
        assert!(atlas.take_uploads().is_empty());
    }

    #[test]
    fn deux_glyphes_ne_se_chevauchent_pas() {
        let mut atlas = GlyphAtlas::new(256, 1024);
        let mut slots = Vec::new();
        for ch in ['a', 'b', 'c', 'd'] {
            if let Lookup::Found(Some(slot)) = atlas.get_or_insert(key(ch), || Some(glyph(20, 30))) {
                slots.push(slot);
            }
        }
        assert_eq!(slots.len(), 4);
        for (i, a) in slots.iter().enumerate() {
            for b in &slots[i + 1..] {
                let apart = a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y;
                assert!(apart, "{a:?} / {b:?}");
            }
        }
    }

    #[test]
    fn plein_il_grandit_puis_il_se_vide() {
        let mut atlas = GlyphAtlas::new(64, 128);
        let mut grew = false;
        let mut cleared = false;
        for i in 0..200_u32 {
            let ch = char::from_u32(0x4E00 + i).expect("caractère");
            match atlas.get_or_insert(key(ch), || Some(glyph(30, 30))) {
                Lookup::Found(_) => {}
                Lookup::Grown => {
                    grew = true;
                    assert_eq!(atlas.size(), 128);
                }
                Lookup::Cleared => {
                    cleared = true;
                    break;
                }
            }
        }
        assert!(grew && cleared);
        assert_eq!(atlas.size(), 128);
        assert!(atlas.take_uploads().is_empty());
    }
}
```

`Lookup::Grown` et `Lookup::Cleared` disent à l'appelant que tous les emplacements donnés avant sont périmés : il recommence l'image (Task 4). Le glyphe demandé n'est pas rangé dans ces deux cas.

- [ ] **Step 2 : implémenter**

```rust
use std::collections::HashMap;

use etagere::{size2, AtlasAllocator};

use crate::font::{GlyphStyle, RasterGlyph};

/// Un glyphe : un caractère dans un style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    pub ch: char,
    pub style: GlyphStyle,
}

/// Où un glyphe est rangé dans la texture, et comment le placer dans la
/// cellule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasSlot {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
}

/// Un masque à copier dans la texture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Le résultat d'une recherche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup {
    /// Le glyphe, ou `None` s'il n'a rien à dessiner.
    Found(Option<AtlasSlot>),
    /// L'atlas a grandi : texture à recréer, image à recommencer.
    Grown,
    /// L'atlas était plein et a été vidé : image à recommencer.
    Cleared,
}

pub struct GlyphAtlas {
    allocator: AtlasAllocator,
    size: u32,
    max_size: u32,
    slots: HashMap<GlyphKey, Option<AtlasSlot>>,
    uploads: Vec<Upload>,
}

/// Une marge d'un pixel autour de chaque glyphe, contre les débordements
/// d'échantillonnage.
const PADDING: u32 = 1;

impl GlyphAtlas {
    pub fn new(size: u32, max_size: u32) -> Self {
        Self {
            allocator: AtlasAllocator::new(size2(side(size), side(size))),
            size,
            max_size: max_size.max(size),
            slots: HashMap::new(),
            uploads: Vec::new(),
        }
    }

    /// Le côté de la texture, en pixels.
    pub fn size(&self) -> u32 {
        self.size
    }

    /// Le glyphe `key`, rastérisé par `raster` la première fois.
    pub fn get_or_insert(
        &mut self,
        key: GlyphKey,
        raster: impl FnOnce() -> Option<RasterGlyph>,
    ) -> Lookup {
        if let Some(slot) = self.slots.get(&key) {
            return Lookup::Found(*slot);
        }
        let Some(glyph) = raster() else {
            self.slots.insert(key, None);
            return Lookup::Found(None);
        };
        let request = size2(
            side(glyph.width + 2 * PADDING),
            side(glyph.height + 2 * PADDING),
        );
        match self.allocator.allocate(request) {
            Some(allocation) => {
                let min = allocation.rectangle.min;
                let slot = AtlasSlot {
                    x: u32::try_from(min.x).unwrap_or(0) + PADDING,
                    y: u32::try_from(min.y).unwrap_or(0) + PADDING,
                    width: glyph.width,
                    height: glyph.height,
                    left: glyph.left,
                    top: glyph.top,
                };
                self.uploads.push(Upload {
                    x: slot.x,
                    y: slot.y,
                    width: glyph.width,
                    height: glyph.height,
                    data: glyph.data,
                });
                self.slots.insert(key, Some(slot));
                Lookup::Found(Some(slot))
            }
            None if self.size < self.max_size => {
                self.size = (self.size * 2).min(self.max_size);
                self.reset();
                Lookup::Grown
            }
            None => {
                self.reset();
                Lookup::Cleared
            }
        }
    }

    /// Les masques à téléverser depuis le dernier appel.
    pub fn take_uploads(&mut self) -> Vec<Upload> {
        std::mem::take(&mut self.uploads)
    }

    fn reset(&mut self) {
        self.allocator = AtlasAllocator::new(size2(side(self.size), side(self.size)));
        self.slots.clear();
        self.uploads.clear();
    }
}

fn side(n: u32) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}
```

- [ ] **Step 3 :** tests PASS (5), clippy propre. **Commit** `feat(presentation): atlas des glyphes (placement etagere, cache, croissance)`

---

### Task 3 : la palette (palette.rs)

Couleurs du thème telles quelles (la surface n'est pas sRGB, egui non plus) : `[r/255, g/255, b/255, 1]`. Index 0–15 : le thème ; 16–231 : cube 6×6×6 (niveaux 0, 95, 135, 175, 215, 255) ; 232–255 : gris `8 + 10·(i−232)`. Attributs : `INVERSE` échange avant-plan et fond (le `Default` du fond devient l'avant-plan du thème, et inversement) ; `DIM` mélange l'avant-plan à 60 % avec le fond ; `HIDDEN` donne à l'avant-plan la couleur du fond. Le gras ne change pas la couleur.

**Files:** Create `crates/presentation/src/palette.rs` ; `lib.rs` : `mod palette;`.

- [ ] **Step 1 : tests** (rouges)

```rust
//! Couleurs symboliques des cellules → couleurs à dessiner, avec le thème.

#[cfg(test)]
mod tests {
    use super::*;
    use application::grid::{Cell, CellFlags};
    use domain::color::Rgb;
    use domain::theme::Theme;
    use rstest::rstest;

    fn rgba(hex: u32) -> [f32; 4] {
        let c = Rgb::hex(hex);
        [f32::from(c.r) / 255.0, f32::from(c.g) / 255.0, f32::from(c.b) / 255.0, 1.0]
    }

    fn palette() -> TermPalette {
        TermPalette::new(&Theme::unicorns())
    }

    #[rstest]
    #[case(CellColor::Indexed(1), 0xf28b82)]
    #[case(CellColor::Indexed(15), 0xece7ff)]
    #[case(CellColor::Indexed(16), 0x000000)]
    #[case(CellColor::Indexed(21), 0x0000ff)]
    #[case(CellColor::Indexed(196), 0xff0000)]
    #[case(CellColor::Indexed(231), 0xffffff)]
    #[case(CellColor::Indexed(232), 0x080808)]
    #[case(CellColor::Indexed(255), 0xeeeeee)]
    #[case(CellColor::Rgb(Rgb::hex(0x123456)), 0x123456)]
    fn les_couleurs_indexees_et_vraies(#[case] color: CellColor, #[case] expected: u32) {
        assert_eq!(palette().resolve(color, Layer::Foreground), rgba(expected));
    }

    #[test]
    fn la_couleur_par_defaut_depend_du_plan() {
        let t = Theme::unicorns();
        let p = palette();
        assert_eq!(p.resolve(CellColor::Default, Layer::Foreground), rgba(0xece7ff));
        assert_eq!(p.resolve(CellColor::Default, Layer::Background), p.background());
        assert_eq!(p.background(), rgba(u32::from(t.background.r) << 16 | u32::from(t.background.g) << 8 | u32::from(t.background.b)));
    }

    #[test]
    fn inverse_echange_les_plans() {
        let p = palette();
        let mut cell = Cell::default();
        cell.flags.insert(CellFlags::INVERSE);
        let (fg, bg) = p.cell_colors(&cell);
        assert_eq!(fg, p.background());
        assert_eq!(bg, Some(p.resolve(CellColor::Default, Layer::Foreground)));
    }

    #[test]
    fn un_fond_par_defaut_n_est_pas_dessine() {
        assert_eq!(palette().cell_colors(&Cell::default()).1, None);
    }

    #[test]
    fn attenue_rapproche_du_fond_et_cache_disparait() {
        let p = palette();
        let mut dim = Cell::default();
        dim.flags.insert(CellFlags::DIM);
        let normal = p.cell_colors(&Cell::default()).0;
        let dimmed = p.cell_colors(&dim).0;
        assert!(dimmed[0] < normal[0] && dimmed[0] > p.background()[0]);
        let mut hidden = Cell::default();
        hidden.flags.insert(CellFlags::HIDDEN);
        assert_eq!(p.cell_colors(&hidden).0, p.background());
    }

    #[test]
    fn le_curseur_prend_la_couleur_du_theme() {
        assert_eq!(palette().cursor(), rgba(0x5adcff));
    }
}
```

- [ ] **Step 2 : implémenter**

```rust
use application::grid::{Cell, CellColor, CellFlags};
use domain::color::Rgb;
use domain::theme::Theme;

/// Le plan d'une couleur `Default` : l'avant-plan ou le fond du thème.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Foreground,
    Background,
}

/// Les 256 couleurs, l'avant-plan, le fond et le curseur, prêts à dessiner.
#[derive(Debug, Clone, PartialEq)]
pub struct TermPalette {
    indexed: [[f32; 4]; 256],
    foreground: [f32; 4],
    background: [f32; 4],
    cursor: [f32; 4],
}

fn rgba(c: Rgb) -> [f32; 4] {
    [f32::from(c.r) / 255.0, f32::from(c.g) / 255.0, f32::from(c.b) / 255.0, 1.0]
}

fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [a[0] * t + b[0] * (1.0 - t), a[1] * t + b[1] * (1.0 - t), a[2] * t + b[2] * (1.0 - t), 1.0]
}

impl TermPalette {
    pub fn new(theme: &Theme) -> Self {
        const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
        let mut indexed = [[0.0; 4]; 256];
        for (i, color) in theme.ansi.iter().enumerate() {
            indexed[i] = rgba(*color);
        }
        for i in 16..232_usize {
            let n = i - 16;
            indexed[i] = rgba(Rgb { r: LEVELS[n / 36], g: LEVELS[(n / 6) % 6], b: LEVELS[n % 6] });
        }
        for i in 232..256_usize {
            let level = u8::try_from(8 + 10 * (i - 232)).unwrap_or(u8::MAX);
            indexed[i] = rgba(Rgb { r: level, g: level, b: level });
        }
        Self {
            indexed,
            foreground: rgba(theme.foreground),
            background: rgba(theme.background),
            cursor: rgba(theme.cursor),
        }
    }

    pub fn background(&self) -> [f32; 4] {
        self.background
    }

    pub fn cursor(&self) -> [f32; 4] {
        self.cursor
    }

    pub fn resolve(&self, color: CellColor, layer: Layer) -> [f32; 4] {
        match color {
            CellColor::Default => match layer {
                Layer::Foreground => self.foreground,
                Layer::Background => self.background,
            },
            CellColor::Indexed(i) => self.indexed[usize::from(i)],
            CellColor::Rgb(c) => rgba(c),
        }
    }

    /// L'avant-plan d'une cellule et son fond, `None` quand c'est le fond
    /// du terminal (rien à dessiner).
    pub fn cell_colors(&self, cell: &Cell) -> ([f32; 4], Option<[f32; 4]>) {
        let (mut fg, bg) = if cell.flags.contains(CellFlags::INVERSE) {
            (
                self.resolve(cell.bg, Layer::Background),
                Some(self.resolve(cell.fg, Layer::Foreground)),
            )
        } else {
            let bg = (cell.bg != CellColor::Default).then(|| self.resolve(cell.bg, Layer::Background));
            (self.resolve(cell.fg, Layer::Foreground), bg)
        };
        let behind = bg.unwrap_or(self.background);
        if cell.flags.contains(CellFlags::DIM) {
            fg = mix(fg, behind, 0.6);
        }
        if cell.flags.contains(CellFlags::HIDDEN) {
            fg = behind;
        }
        (fg, bg)
    }
}
```
(`presentation` a besoin de `rstest` en dev-dependency : l'ajouter.)

- [ ] **Step 3 :** tests PASS, clippy. **Commit** `feat(presentation): palette du terminal (256 couleurs, inverse, atténué, caché)`

---

### Task 4 : les instances (instances.rs)

Un `GridBuffer` devient une liste de quads, dans l'ordre de dessin : (1) un quad de fond couvrant toute la zone ; (2) les fonds non par défaut, une suite de cellules de même couleur sur une ligne fusionnée en un quad ; (3) le curseur bloc ; (4) les glyphes, chacun découpé aux bords de sa cellule (deux cellules pour `WIDE`) ; (5) soulignés et barrés ; (6) les curseurs barre et souligné. Sous un curseur bloc visible, le glyphe prend la couleur du fond. Les cellules `WIDE_SPACER` ne dessinent pas de glyphe. Les positions sont des pixels physiques arrondis.

**Files:** Create `crates/presentation/src/instances.rs` ; `lib.rs` : `mod instances;`.

- [ ] **Step 1 : tests** (rouges) — avec une fausse rastérisation pour ne pas dépendre de la police :

```rust
//! Un GridBuffer → les quads à dessiner (fonds, glyphes, décorations,
//! curseur), en pixels physiques.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas::GlyphAtlas;
    use crate::font::{CellMetrics, GlyphStyle, RasterGlyph};
    use crate::palette::TermPalette;
    use application::grid::{CellColor, CellFlags, CursorShape, GridBuffer};
    use domain::grid::GridSize;
    use domain::theme::Theme;

    const M: CellMetrics = CellMetrics { width: 10.0, height: 20.0, baseline: 15.0, stroke: 1.0 };
    const ORIGIN: [f32; 2] = [5.0, 40.0];

    /// Chaque caractère visible : un masque 8×12, 1 px à droite, 12 px
    /// au-dessus de la ligne de base ; `─` déborde (13 px de large, 2 px à
    /// gauche).
    fn fake(ch: char, _style: GlyphStyle) -> Option<RasterGlyph> {
        match ch {
            ' ' => None,
            '─' => Some(RasterGlyph { left: -2, top: 6, width: 13, height: 2, data: vec![255; 26] }),
            _ => Some(RasterGlyph { left: 1, top: 12, width: 8, height: 12, data: vec![255; 96] }),
        }
    }

    fn build(grid: &GridBuffer) -> Vec<Instance> {
        let mut atlas = GlyphAtlas::new(512, 512);
        let mut out = Vec::new();
        let frame = Frame { origin: ORIGIN, metrics: M, palette: &TermPalette::new(&Theme::unicorns()) };
        build_instances(grid, &frame, &mut atlas, &mut fake, &mut out);
        out
    }

    fn kinds(out: &[Instance], kind: u32) -> Vec<&Instance> {
        out.iter().filter(|i| i.kind == kind).collect()
    }

    fn grid(cols: u16, rows: u16, text: &str) -> GridBuffer {
        let mut g = GridBuffer::new(GridSize { cols, rows });
        for (col, ch) in text.chars().enumerate() {
            g.cell_mut(0, u16::try_from(col).expect("col")).expect("cellule").ch = ch;
        }
        g.cursor.visible = false;
        g
    }

    #[test]
    fn le_premier_quad_couvre_toute_la_zone_avec_le_fond() {
        let out = build(&grid(4, 2, ""));
        assert_eq!(out[0].kind, KIND_SOLID);
        assert_eq!(out[0].pos, ORIGIN);
        assert_eq!(out[0].size, [40.0, 40.0]);
        assert_eq!(out[0].color, TermPalette::new(&Theme::unicorns()).background());
    }

    #[test]
    fn un_glyphe_par_caractere_visible_a_sa_place() {
        let out = build(&grid(4, 1, "a b"));
        let glyphs = kinds(&out, KIND_GLYPH);
        assert_eq!(glyphs.len(), 2);
        // Colonne 2 : x = 5 + 2·10 + 1 ; y = 40 + 15 − 12.
        assert_eq!(glyphs[1].pos, [26.0, 43.0]);
        assert_eq!(glyphs[1].size, [8.0, 12.0]);
    }

    #[test]
    fn un_glyphe_qui_deborde_est_coupe_au_bord_de_sa_cellule() {
        let out = build(&grid(3, 1, " ─"));
        let g = kinds(&out, KIND_GLYPH)[0];
        assert_eq!(g.pos[0], 15.0);
        assert_eq!(g.size[0], 10.0);
        // L'UV avance d'autant qu'on a coupé à gauche.
        let first_x = out.iter().find(|i| i.kind == KIND_GLYPH).map(|i| i.uv[0]).unwrap_or_default();
        assert!(first_x >= 2.0);
    }

    #[test]
    fn un_caractere_large_a_deux_cellules_pour_deborder() {
        let mut g = grid(4, 1, "漢 ");
        g.cell_mut(0, 0).expect("c").flags.insert(CellFlags::WIDE);
        g.cell_mut(0, 1).expect("c").flags.insert(CellFlags::WIDE_SPACER);
        g.cell_mut(0, 1).expect("c").ch = 'x';
        let out = build(&g);
        assert_eq!(kinds(&out, KIND_GLYPH).len(), 1, "la moitié droite ne dessine rien");
    }

    #[test]
    fn les_fonds_identiques_d_une_ligne_sont_fusionnes() {
        let mut g = grid(6, 1, "");
        for col in 1..4 {
            g.cell_mut(0, col).expect("c").bg = CellColor::Indexed(1);
        }
        g.cell_mut(0, 5).expect("c").bg = CellColor::Indexed(2);
        let solids = kinds(&build(&g), KIND_SOLID);
        // Le fond de la zone, puis deux suites.
        assert_eq!(solids.len(), 3);
        assert_eq!(solids[1].pos, [15.0, 40.0]);
        assert_eq!(solids[1].size, [30.0, 20.0]);
    }

    #[test]
    fn souligne_et_barre_ajoutent_un_trait() {
        let mut g = grid(2, 1, "ab");
        g.cell_mut(0, 0).expect("c").flags.insert(CellFlags::UNDERLINE);
        g.cell_mut(0, 1).expect("c").flags.insert(CellFlags::STRIKE);
        let solids = kinds(&build(&g), KIND_SOLID);
        assert_eq!(solids.len(), 3);
        assert!(solids.iter().all(|s| s.size[1] <= 2.0 || s.size == [20.0, 20.0]));
    }

    #[test]
    fn le_curseur_bloc_inverse_le_glyphe_dessous() {
        let mut g = grid(3, 1, "abc");
        g.cursor.visible = true;
        g.cursor.col = 1;
        g.cursor.shape = CursorShape::Block;
        let out = build(&g);
        let palette = TermPalette::new(&Theme::unicorns());
        let cursor = out.iter().find(|i| i.kind == KIND_SOLID && i.color == palette.cursor()).expect("curseur");
        assert_eq!(cursor.pos, [15.0, 40.0]);
        assert_eq!(cursor.size, [10.0, 20.0]);
        let under = kinds(&out, KIND_GLYPH)[1];
        assert_eq!(under.color, palette.background());
    }

    #[test]
    fn le_curseur_barre_est_fin_et_dessine_apres_le_texte() {
        let mut g = grid(3, 1, "abc");
        g.cursor.visible = true;
        g.cursor.shape = CursorShape::Bar;
        let out = build(&g);
        let last = out.last().expect("instances");
        assert_eq!(last.kind, KIND_SOLID);
        assert!(last.size[0] <= 2.0 && last.size[1] == 20.0);
    }

    #[test]
    fn un_curseur_cache_n_est_pas_dessine() {
        let palette = TermPalette::new(&Theme::unicorns());
        let out = build(&grid(3, 1, "abc"));
        assert!(out.iter().all(|i| i.color != palette.cursor()));
    }
}
```

- [ ] **Step 2 : implémenter**

```rust
use application::grid::{CellFlags, CursorShape, GridBuffer};
use bytemuck::{Pod, Zeroable};

use crate::atlas::{GlyphAtlas, GlyphKey, Lookup};
use crate::font::{CellMetrics, GlyphStyle, RasterGlyph};
use crate::palette::TermPalette;

/// Un rectangle plein.
pub const KIND_SOLID: u32 = 0;
/// Un glyphe : l'opacité vient de l'atlas.
pub const KIND_GLYPH: u32 = 1;

/// Un quad, tel que le shader le lit (40 + 4 octets, sans bourrage).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct Instance {
    /// Coin haut gauche, pixels physiques.
    pub pos: [f32; 2],
    pub size: [f32; 2],
    /// Coin haut gauche dans l'atlas, en pixels (glyphes seulement).
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub kind: u32,
}

/// Ce qui ne change pas pendant une image.
pub struct Frame<'a> {
    /// Coin haut gauche de la zone de la grille, pixels physiques.
    pub origin: [f32; 2],
    pub metrics: CellMetrics,
    pub palette: &'a TermPalette,
}

/// L'atlas a dû grandir ou se vider pendant la construction : les
/// instances sont périmées, recommencer (une fois suffit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasChanged;

fn solid(pos: [f32; 2], size: [f32; 2], color: [f32; 4]) -> Instance {
    Instance { pos, size, uv: [0.0; 2], color, kind: KIND_SOLID }
}

/// Construit les quads de `grid` dans `out` (vidé d'abord).
pub fn build_instances(
    grid: &GridBuffer,
    frame: &Frame<'_>,
    atlas: &mut GlyphAtlas,
    raster: &mut dyn FnMut(char, GlyphStyle) -> Option<RasterGlyph>,
    out: &mut Vec<Instance>,
) -> Result<(), AtlasChanged> {
    out.clear();
    let m = frame.metrics;
    let size = grid.size();
    let [ox, oy] = frame.origin;
    let cell_x = |col: u16| ox + f32::from(col) * m.width;
    let cell_y = |row: u16| oy + f32::from(row) * m.height;

    out.push(solid(
        frame.origin,
        [f32::from(size.cols) * m.width, f32::from(size.rows) * m.height],
        frame.palette.background(),
    ));

    // Fonds, fusionnés par suites.
    for row in 0..size.rows {
        let Some(cells) = grid.row(row) else { continue };
        let mut run: Option<(u16, [f32; 4])> = None;
        for (col, cell) in (0..size.cols).zip(cells) {
            let bg = frame.palette.cell_colors(cell).1;
            match (run, bg) {
                (Some((_, color)), Some(b)) if color == b => {}
                _ => {
                    if let Some((start, color)) = run.take() {
                        out.push(solid([cell_x(start), cell_y(row)], [cell_x(col) - cell_x(start), m.height], color));
                    }
                    run = bg.map(|b| (col, b));
                }
            }
        }
        if let Some((start, color)) = run {
            out.push(solid([cell_x(start), cell_y(row)], [cell_x(size.cols) - cell_x(start), m.height], color));
        }
    }

    let cursor = grid.cursor;
    let block = cursor.visible && cursor.shape == CursorShape::Block;
    if block {
        let wide = grid.cell(cursor.row, cursor.col).is_some_and(|c| c.flags.contains(CellFlags::WIDE));
        let w = if wide { 2.0 } else { 1.0 };
        out.push(solid([cell_x(cursor.col), cell_y(cursor.row)], [m.width * w, m.height], frame.palette.cursor()));
    }

    // Glyphes, puis décorations.
    let mut decorations = Vec::new();
    for row in 0..size.rows {
        let Some(cells) = grid.row(row) else { continue };
        for (col, cell) in (0..size.cols).zip(cells) {
            if cell.flags.contains(CellFlags::WIDE_SPACER) {
                continue;
            }
            let (mut fg, _) = frame.palette.cell_colors(cell);
            if block && cursor.row == row && cursor.col == col {
                fg = frame.palette.background();
            }
            let span = if cell.flags.contains(CellFlags::WIDE) { 2.0 } else { 1.0 };
            let (x0, y0) = (cell_x(col), cell_y(row));
            if cell.flags.contains(CellFlags::UNDERLINE) {
                decorations.push(solid([x0, y0 + m.baseline + m.stroke], [m.width * span, m.stroke], fg));
            }
            if cell.flags.contains(CellFlags::STRIKE) {
                decorations.push(solid([x0, y0 + (m.baseline * 0.65).round()], [m.width * span, m.stroke], fg));
            }
            if cell.ch == ' ' || cell.ch == '\0' {
                continue;
            }
            let style = GlyphStyle {
                bold: cell.flags.contains(CellFlags::BOLD),
                italic: cell.flags.contains(CellFlags::ITALIC),
            };
            let key = GlyphKey { ch: cell.ch, style };
            let slot = match atlas.get_or_insert(key, || raster(cell.ch, style)) {
                Lookup::Found(Some(slot)) => slot,
                Lookup::Found(None) => continue,
                Lookup::Grown | Lookup::Cleared => return Err(AtlasChanged),
            };
            // Le glyphe, découpé au rectangle de sa cellule.
            let gx = x0 + slot.left as f32;
            let gy = y0 + m.baseline - slot.top as f32;
            let left = gx.max(x0);
            let top = gy.max(y0);
            let right = (gx + slot.width as f32).min(x0 + m.width * span);
            let bottom = (gy + slot.height as f32).min(y0 + m.height);
            if right <= left || bottom <= top {
                continue;
            }
            out.push(Instance {
                pos: [left, top],
                size: [right - left, bottom - top],
                uv: [slot.x as f32 + (left - gx), slot.y as f32 + (top - gy)],
                color: fg,
                kind: KIND_GLYPH,
            });
        }
    }
    out.append(&mut decorations);

    if cursor.visible && !block {
        let (x, y) = (cell_x(cursor.col), cell_y(cursor.row));
        let thickness = (m.width / 8.0).round().max(1.0).min(2.0);
        out.push(match cursor.shape {
            CursorShape::Underline => solid([x, y + m.height - thickness], [m.width, thickness], frame.palette.cursor()),
            _ => solid([x, y], [thickness, m.height], frame.palette.cursor()),
        });
    }
    Ok(())
}
```

Ajuster les tests si une valeur du plan est fausse par rapport à la règle (signaler) ; la règle prime.

- [ ] **Step 3 :** tests PASS, clippy (`cast_precision_loss` etc. ne sont pas activés ; si clippy se plaint d'un `as`, préférer `f32::from` ou une conversion explicite). **Commit** `feat(presentation): quads de la grille (fonds fusionnés, glyphes découpés, curseur, décorations)`

---

### Task 5 : le moteur GPU (grid_renderer.rs)

Repris de `docs/superpowers/essais-api/gpu_probe.rs` (shader, disposition des liaisons, pipeline). Différences : uniformes `{ screen: vec2<f32>, atlas: vec2<f32> }` (16 octets) ; l'UV du shader est `(inst.uv + corner * inst.size) / globals.atlas` ; mélange `ALPHA_BLENDING` ; échantillonneur `Nearest` ; format de la surface donné par `Gpu::config.format`.

**Files:** Create `crates/presentation/src/grid_renderer.rs` ; `lib.rs` : `mod grid_renderer;`.

- [ ] **Step 1 : implémenter**

API publique (à respecter, l'implémentation suit l'essai) :

```rust
pub struct GridRenderer { /* pipeline, bind_group_layout, bind_group, uniforms,
                             instances (Buffer + capacité), atlas_texture, atlas_size,
                             count: u32 */ }

impl GridRenderer {
    /// Pipeline pour des images au format `format`, atlas carré de `atlas_size`.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, atlas_size: u32) -> Self;

    /// Recrée la texture de l'atlas (et le groupe de liaisons) si sa taille
    /// a changé ; téléverse les masques ; écrit les uniformes et les
    /// instances (tampon agrandi au besoin, par doublement).
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: [u32; 2],
        atlas_size: u32,
        uploads: &[crate::atlas::Upload],
        instances: &[crate::instances::Instance],
    );

    /// Dessine les instances préparées : un seul `draw(0..4, 0..count)`.
    pub fn paint(&self, pass: &mut wgpu::RenderPass<'static>);
}
```
Points d'attention :
- `queue.write_texture` pour chaque `Upload` (bytes_per_row = largeur, non aligné : permis pour `write_texture`) ; ignorer un masque vide.
- Recréer la texture quand `atlas_size` change : le contenu est perdu, ce qui est voulu (l'atlas CPU a tout vidé et retéléverse).
- `bytemuck::cast_slice(instances)` pour `write_buffer`. Rien à dessiner si `count == 0`.
- Pas de `unwrap()`.

- [ ] **Step 2 : test hors écran** (dans `grid_renderer.rs`, `#[cfg(test)]`) : obtenir un adaptateur sans fenêtre (`InstanceDescriptor::new_without_display_handle()`, comme l'essai) ; **s'il n'y en a pas (CI sans GPU), écrire un message et sortir du test sans échec**. Rendre dans une texture `Bgra8Unorm` 64×32 : un quad plein rouge à (0,0) 10×10 et un glyphe 8×8 entièrement opaque téléversé à (1,1) dans l'atlas, dessiné en vert à (20,0). Relire la texture (`copy_texture_to_buffer` avec `bytes_per_row` aligné sur 256, `map_async`, `device.poll`) et vérifier : pixel (5,5) rouge, pixel (24,4) vert, pixel (50,20) = couleur de `Clear`. Valider avec `push_error_scope(Validation)`.

- [ ] **Step 3 :** `RUSTC_WRAPPER= cargo test -p presentation` : PASS. Clippy. **Commit** `feat(presentation): moteur GPU de la grille (quads instanciés, atlas R8)`

---

### Task 6 : branchement et démonstration (chrome.rs, window.rs, demo.rs)

- `chrome::ui` : le `CentralPanel` n'a plus de remplissage (`Frame::NONE`) ni d'étiquette ; `ui` rend le rectangle de la zone centrale en points (`egui::Rect`), que la fenêtre convertit en pixels physiques (`× pixels_per_point`, arrondi).
- `demo::grid(size: GridSize) -> GridBuffer` : une grille de démonstration remplie selon la taille : ligne 0 `shellingUnicorns — démonstration du rendu` en gras ; ligne 1 les 16 couleurs (fond indexé 0–15, deux espaces chacune) ; ligne 2 un dégradé 256 couleurs (16–255, une cellule chacune, tronqué à la largeur) ; ligne 3 un dégradé de vraies couleurs ; ligne 4 `gras italique souligné barré inverse atténué` avec chaque attribut sur son mot ; ligne 5 `漢字 カナ` en caractères larges (`WIDE` + `WIDE_SPACER`) ; ligne 6 `┌──┬──┐ │▌▐│ █▓▒░` ; ligne 7 les symboles Powerline `\u{E0A0} \u{E0B0}\u{E0B1}\u{E0B2}\u{E0B3}` avec des fonds colorés ; curseur bloc visible en ligne 9, colonne 2. Un test : la grille a la taille demandée et contient ces textes (`row_text`) quand la taille le permet, et ne panique pas pour une grille 1×1.
- `window.rs` : `Running` garde `Rasterizer` (taille 13 pt × 4/3 × facteur d'échelle ; recréé sur `ScaleFactorChanged`), `GlyphAtlas::new(1024, 2048)`, `TermPalette::new(&Theme::unicorns())`, `GridRenderer`, un `GridBuffer` et un `Vec<Instance>` réutilisés. À chaque image, après `ctx.run_ui` (qui rend la zone) : calculer `GridSize::fit(largeur, hauteur, CellSize { width: m.width, height: m.height })` en pixels physiques ; refaire `demo::grid` seulement si la taille change ; `build_instances` (si `AtlasChanged`, recommencer une fois) ; `take_uploads` ; `renderer.prepare(...)` **avant** `begin_render_pass` ; dans la passe, `grid.paint(&mut pass)` puis `self.renderer.render(...)` d'egui. La couleur de `Clear` devient le fond du thème.
- Retirer de `chrome.rs` la constante provisoire `CELL`.

- [ ] **Step 1 :** test de `demo` (rouge), puis le code ; tests PASS.
- [ ] **Step 2 : vérification visuelle** : `RUSTC_WRAPPER= cargo run -p app` ; décrire ce qui s'affiche (ne pas demander de capture à l'utilisateur) ; vérifier dans les journaux (`RUST_LOG=debug`) que, fenêtre au repos, aucune image n'est dessinée après le démarrage ; redimensionner la fenêtre si possible par une commande, sinon le signaler.
- [ ] **Step 3 : toutes les vérifications** : fmt, `clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace`, `check-architecture.sh`.
- [ ] **Step 4 : Commit** `feat(presentation): la grille dessinée sous l'interface (démonstration)`
- [ ] **Step 5 : rapport** puis s'arrêter (3c ensuite).
