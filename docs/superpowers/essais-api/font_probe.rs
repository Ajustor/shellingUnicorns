use std::sync::Arc;

use etagere::{size2, AtlasAllocator, BucketedAtlasAllocator};
use fontdb::{Database, Family, Query, ID};
use swash::scale::image::{Content, Image};
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::Format;
use swash::FontRef;

pub fn cell_metrics(font: &FontRef, px: f32) -> (f32, f32, f32, f32) {
    let metrics = font.metrics(&[]).scale(px); // Metrics, scaled to px
    let gm = font.glyph_metrics(&[]).scale(px);
    let m = font.charmap().map('M');
    let advance = gm.advance_width(m);
    let line_height = metrics.ascent + metrics.descent + metrics.leading;
    (advance, metrics.ascent, metrics.descent, line_height)
}

fn render(ctx: &mut ScaleContext, font: FontRef, px: f32, ch: char) -> Option<Image> {
    let glyph = font.charmap().map(ch);
    if glyph == 0 {
        return None; // .notdef: not in this font
    }
    let mut scaler = ctx.builder(font).size(px).hint(true).build();
    Render::new(&[
        Source::ColorOutline(0),
        Source::ColorBitmap(StrikeWith::BestFit),
        Source::Outline,
    ])
    .format(Format::Alpha)
    .render(&mut scaler, glyph)
}

/// First face (in db order) whose charmap has `ch`.
fn fallback_for(db: &Database, ch: char) -> Option<ID> {
    db.faces().find_map(|face| {
        db.with_face_data(face.id, |data, index| {
            FontRef::from_index(data, index as usize).map(|f| f.charmap().map(ch) != 0)
        })
        .flatten()
        .filter(|has| *has)
        .map(|_| face.id)
    })
}

pub fn run() {
    let bytes: Arc<Vec<u8>> = Arc::new(std::fs::read("C:/Windows/Fonts/CascadiaMono.ttf").unwrap_or_default());
    let Some(font) = FontRef::from_index(&bytes, 0) else { println!("no font"); return };
    let (adv, asc, desc, lh) = cell_metrics(&font, 16.0);
    println!("Cascadia Mono 16px: advance(M)={adv} ascent={asc} descent={desc} line_height={lh} monospace={}", font.metrics(&[]).is_monospace);
    let mut ctx = ScaleContext::new();
    for ch in ['A', '─', '\u{e0b0}', 'g'] {
        match render(&mut ctx, font, 16.0, ch) {
            Some(img) => println!("  {ch:?}: content={:?} placement=({},{} {}x{}) bytes={}", img.content, img.placement.left, img.placement.top, img.placement.width, img.placement.height, img.data.len()),
            None => println!("  {ch:?}: not in font"),
        }
    }

    let mut db = Database::new();
    let t = std::time::Instant::now();
    db.load_system_fonts();
    println!("fontdb: {} faces in {:?}", db.len(), t.elapsed());
    let id = db.query(&Query { families: &[Family::Name("Cascadia Mono"), Family::Monospace], ..Query::default() });
    println!("query Cascadia Mono -> {:?}", id.and_then(|id| db.face(id)).map(|f| (&f.post_script_name, f.monospaced)));
    let t = std::time::Instant::now();
    for ch in ['😀', '漢'] {
        let found = fallback_for(&db, ch);
        let name = found.and_then(|id| db.face(id)).map(|f| f.post_script_name.clone());
        println!("fallback {ch:?} -> {name:?}");
        if let Some(id) = found {
            db.with_face_data(id, |data, index| {
                if let Some(f) = FontRef::from_index(data, index as usize) {
                    if let Some(img) = render(&mut ctx, f, 16.0, ch) {
                        println!("   rendered content={:?} {}x{} (Color => RGBA 4 bytes/px: {})", img.content, img.placement.width, img.placement.height, img.data.len());
                        let _ = matches!(img.content, Content::Mask | Content::Color | Content::SubpixelMask);
                    }
                }
            });
        }
    }
    println!("fallback scan took {:?}", t.elapsed());

    let mut atlas = AtlasAllocator::new(size2(1024, 1024));
    let a = atlas.allocate(size2(10, 18));
    println!("atlas alloc {:?}", a.map(|a| (a.rectangle.min, a.rectangle.max, a.rectangle.width())));
    println!("empty alloc -> {:?}", atlas.allocate(size2(0, 0)).is_some());
    atlas.clear();
    let mut b = BucketedAtlasAllocator::new(size2(512, 512));
    println!("bucketed {:?}", b.allocate(size2(9, 17)).map(|a| a.rectangle));
    b.clear();
}
