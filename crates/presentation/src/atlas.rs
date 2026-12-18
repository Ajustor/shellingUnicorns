//! L'atlas des glyphes, côté CPU : où chaque glyphe est rangé dans la
//! texture, et ce qu'il reste à téléverser.

use std::collections::{HashMap, HashSet};

use etagere::{size2, AtlasAllocator};

use crate::font::{GlyphStyle, RasterGlyph};

/// Un glyphe : un caractère dans un style, sur une portée (cellules qu'il
/// peut occuper : un glyphe de repli est réduit à sa portée).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    pub ch: char,
    pub style: GlyphStyle,
    pub span: u8,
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
    /// L'atlas est plein à sa taille maximale : ce glyphe n'est pas dessiné
    /// (les autres restent à leur place ; éviction au jalon 4).
    Full,
}

/// Les emplacements des glyphes dans une texture `R8Unorm` carrée, qui
/// grandit par doublement jusqu'à `max_size`. Pleine à cette taille, elle
/// refuse les nouveaux glyphes sans se vider : on ne la vide qu'en
/// changeant de taille de police (nouvel atlas).
pub struct GlyphAtlas {
    allocator: AtlasAllocator,
    size: u32,
    max_size: u32,
    slots: HashMap<GlyphKey, Option<AtlasSlot>>,
    /// Les glyphes refusés, atlas plein : rastérisés une seule fois.
    refused: HashSet<GlyphKey>,
    uploads: Vec<Upload>,
}

/// Une marge d'un pixel autour de chaque glyphe, contre les débordements
/// d'échantillonnage.
const PADDING: u32 = 1;

impl GlyphAtlas {
    /// Un atlas de `size` px de côté, qui peut grandir jusqu'à `max_size`
    /// (`size` est ramené à `max_size` s'il le dépasse).
    pub fn new(size: u32, max_size: u32) -> Self {
        let size = size.min(max_size).max(1);
        Self {
            allocator: AtlasAllocator::new(size2(side(size), side(size))),
            size,
            max_size: max_size.max(size),
            slots: HashMap::new(),
            refused: HashSet::new(),
            uploads: Vec::new(),
        }
    }

    /// Le côté de la texture, en pixels.
    pub fn size(&self) -> u32 {
        self.size
    }

    /// Le glyphe `key`, rastérisé par `raster` la première fois.
    /// `Grown` : tous les emplacements donnés avant sont périmés, et `key`
    /// n'est pas rangé. `Full` : `key` n'a pas de place (et n'en aura pas).
    /// (Les atlas de l'app passent par [`Atlases::get_or_insert`].)
    #[cfg(test)]
    pub fn get_or_insert(
        &mut self,
        key: GlyphKey,
        raster: impl FnOnce() -> Option<RasterGlyph>,
    ) -> Lookup {
        match self.get(&key) {
            Some(found) => found,
            None => self.insert(key, raster()),
        }
    }

    /// Ce que l'atlas sait de `key` : rangé, sans dessin, refusé ; `None`
    /// s'il ne l'a jamais vu.
    pub fn get(&self, key: &GlyphKey) -> Option<Lookup> {
        if let Some(slot) = self.slots.get(key) {
            return Some(Lookup::Found(*slot));
        }
        self.refused.contains(key).then_some(Lookup::Full)
    }

    /// Range `glyph` (déjà rastérisé) sous `key`, comme `get_or_insert`.
    pub fn insert(&mut self, key: GlyphKey, glyph: Option<RasterGlyph>) -> Lookup {
        let Some(glyph) = glyph else {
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
                self.size = self.size.saturating_mul(2).min(self.max_size);
                self.allocator = AtlasAllocator::new(size2(side(self.size), side(self.size)));
                self.slots.clear();
                self.refused.clear();
                self.uploads.clear();
                Lookup::Grown
            }
            None => {
                if self.refused.is_empty() {
                    log::warn!(
                        "atlas des glyphes plein ({0} × {0} px) : des caractères ne seront pas dessinés",
                        self.size
                    );
                }
                self.refused.insert(key);
                Lookup::Full
            }
        }
    }

    /// Oublie les glyphes sans dessin et les refus (les polices du système
    /// viennent d'arriver : ils peuvent maintenant être dessinés) ; les
    /// glyphes rangés gardent leur place.
    pub fn forget_missing(&mut self) {
        self.slots.retain(|_, slot| slot.is_some());
        self.refused.clear();
    }

    /// Les masques à téléverser depuis le dernier appel.
    pub fn take_uploads(&mut self) -> Vec<Upload> {
        std::mem::take(&mut self.uploads)
    }
}

/// Les deux atlas de la grille : les masques d'opacité (`R8Unorm`) et
/// les glyphes en couleur, emoji (`Rgba8Unorm`, prémultiplié). Un glyphe
/// n'est rangé que dans l'un des deux, selon ce que la rastérisation rend.
pub struct Atlases {
    pub mask: GlyphAtlas,
    pub color: GlyphAtlas,
}

impl Atlases {
    pub fn new(mask: GlyphAtlas, color: GlyphAtlas) -> Self {
        Self { mask, color }
    }

    /// Le glyphe `key`, rastérisé par `raster` la première fois, et
    /// `true` s'il est dans l'atlas couleur.
    pub fn get_or_insert(
        &mut self,
        key: GlyphKey,
        raster: impl FnOnce() -> Option<RasterGlyph>,
    ) -> (Lookup, bool) {
        // Les masques d'abord : presque tous les glyphes y sont, une seule
        // recherche dans ce cas.
        if let Some(found) = self.mask.get(&key) {
            return (found, false);
        }
        if let Some(found) = self.color.get(&key) {
            return (found, true);
        }
        match raster() {
            Some(glyph) if glyph.color => (self.color.insert(key, Some(glyph)), true),
            glyph => (self.mask.insert(key, glyph), false),
        }
    }

    /// Voir [`GlyphAtlas::forget_missing`].
    pub fn forget_missing(&mut self) {
        self.mask.forget_missing();
        self.color.forget_missing();
    }
}

fn side(n: u32) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::{GlyphStyle, RasterGlyph};

    fn key(ch: char) -> GlyphKey {
        GlyphKey {
            ch,
            style: GlyphStyle::REGULAR,
            span: 1,
        }
    }

    fn glyph(w: u32, h: u32) -> RasterGlyph {
        RasterGlyph {
            left: 1,
            top: 10,
            width: w,
            height: h,
            data: vec![200; (w * h) as usize],
            color: false,
        }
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
        assert_eq!(
            (slot.width, slot.height, slot.left, slot.top),
            (8, 12, 1, 10)
        );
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
            if let Lookup::Found(Some(slot)) = atlas.get_or_insert(key(ch), || Some(glyph(20, 30)))
            {
                slots.push(slot);
            }
        }
        assert_eq!(slots.len(), 4);
        assert!(
            slots.iter().all(|s| s.x >= 1 && s.y >= 1),
            "marge au bord de la texture"
        );
        for (i, a) in slots.iter().enumerate() {
            for b in &slots[i + 1..] {
                let apart = a.x + a.width <= b.x
                    || b.x + b.width <= a.x
                    || a.y + a.height <= b.y
                    || b.y + b.height <= a.y;
                assert!(apart, "{a:?} / {b:?}");
                // Au moins un pixel vide entre deux voisins : l'échantillonnage
                // ne déborde pas sur le glyphe d'à côté.
                let gap = a.x + a.width < b.x
                    || b.x + b.width < a.x
                    || a.y + a.height < b.y
                    || b.y + b.height < a.y;
                assert!(gap, "collés : {a:?} / {b:?}");
            }
        }
    }

    /// Remplit un atlas 64 → 128 de glyphes 30×30 (32×32 avec la marge) :
    /// rend les emplacements gardés après la croissance et le premier
    /// caractère refusé.
    fn fill(atlas: &mut GlyphAtlas) -> (Vec<(GlyphKey, AtlasSlot)>, Option<GlyphKey>, bool) {
        let mut placed = Vec::new();
        let mut grew = false;
        let mut refused = None;
        for i in 0..200_u32 {
            let k = key(char::from_u32(0x4E00 + i).expect("caractère"));
            match atlas.get_or_insert(k, || Some(glyph(30, 30))) {
                Lookup::Found(Some(slot)) => placed.push((k, slot)),
                Lookup::Found(None) => {}
                Lookup::Grown => {
                    grew = true;
                    placed.clear();
                }
                Lookup::Full => {
                    refused.get_or_insert(k);
                }
            }
        }
        (placed, refused, grew)
    }

    #[test]
    fn plein_il_grandit_une_fois_puis_refuse_sans_se_vider() {
        let mut atlas = GlyphAtlas::new(64, 128);
        let (placed, refused, grew) = fill(&mut atlas);
        assert!(grew);
        assert!(refused.is_some(), "l'atlas plein refuse");
        assert_eq!(atlas.size(), 128);
        assert!(!placed.is_empty());
        // Rien n'est vidé : les glyphes rangés restent à leur place, sans
        // nouvelle rastérisation, et leurs masques sont encore à téléverser.
        for (k, slot) in &placed {
            let again = atlas.get_or_insert(*k, || panic!("déjà rangé : {k:?}"));
            assert_eq!(again, Lookup::Found(Some(*slot)));
        }
        assert_eq!(atlas.take_uploads().len(), placed.len());
    }

    #[test]
    fn un_glyphe_refuse_n_est_pas_rasterise_de_nouveau() {
        let mut atlas = GlyphAtlas::new(64, 128);
        let (_, refused, _) = fill(&mut atlas);
        let refused = refused.expect("un refus");
        let mut calls = 0;
        for _ in 0..3 {
            let found = atlas.get_or_insert(refused, || {
                calls += 1;
                Some(glyph(30, 30))
            });
            assert_eq!(found, Lookup::Full);
        }
        assert_eq!(calls, 0);
    }

    /// Les polices du système arrivent : ce qui n'avait rien à dessiner ou
    /// n'avait pas de place est redemandé, le reste garde sa place.
    #[test]
    fn oublier_les_manques_redemande_les_vides_et_les_refus() {
        let mut atlas = GlyphAtlas::new(64, 128);
        let (placed, refused, _) = fill(&mut atlas);
        let refused = refused.expect("un refus");
        assert_eq!(atlas.get_or_insert(key('?'), || None), Lookup::Found(None));
        atlas.forget_missing();
        let mut calls = 0;
        atlas.get_or_insert(key('?'), || {
            calls += 1;
            None
        });
        atlas.get_or_insert(refused, || {
            calls += 1;
            None
        });
        assert_eq!(calls, 2, "le vide et le refus sont redemandés");
        for (k, slot) in &placed {
            let again = atlas.get_or_insert(*k, || panic!("déjà rangé : {k:?}"));
            assert_eq!(again, Lookup::Found(Some(*slot)));
        }
    }
}
