//! L'atlas des glyphes, côté CPU : où chaque glyphe est rangé dans la
//! texture, et ce qu'il reste à téléverser.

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

/// Les emplacements des glyphes dans une texture `R8Unorm` carrée, qui
/// grandit une fois jusqu'à `max_size` puis se vide quand elle est pleine.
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
    /// `Grown` et `Cleared` : tous les emplacements donnés avant sont
    /// périmés, et `key` n'est pas rangé.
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
                self.size = self.size.saturating_mul(2).min(self.max_size);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::{GlyphStyle, RasterGlyph};

    fn key(ch: char) -> GlyphKey {
        GlyphKey {
            ch,
            style: GlyphStyle::REGULAR,
        }
    }

    fn glyph(w: u32, h: u32) -> RasterGlyph {
        RasterGlyph {
            left: 1,
            top: 10,
            width: w,
            height: h,
            data: vec![200; (w * h) as usize],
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
        for (i, a) in slots.iter().enumerate() {
            for b in &slots[i + 1..] {
                let apart = a.x + a.width <= b.x
                    || b.x + b.width <= a.x
                    || a.y + a.height <= b.y
                    || b.y + b.height <= a.y;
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
