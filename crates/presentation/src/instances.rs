//! Un GridBuffer → les quads à dessiner (fonds, glyphes, décorations,
//! curseur), en pixels physiques.

use application::grid::{CellFlags, CursorShape, GridBuffer};
use bytemuck::{Pod, Zeroable};
use domain::unicode::{cell_width, private_use};

use crate::atlas::{Atlases, GlyphKey, Lookup};
use crate::font::{CellMetrics, GlyphStyle, RasterGlyph};
use crate::palette::TermPalette;
use crate::procedural;

/// Un rectangle plein.
pub const KIND_SOLID: u32 = 0;
/// Un glyphe de police : l'opacité vient de l'atlas, par la courbe du
/// texte (gamma).
pub const KIND_GLYPH: u32 = 1;
/// Un masque dessiné par nous (cadres, blocs, Powerline) : opacité
/// linéaire, sans gamma (un ombrage à 50 % reste à 50 %).
pub const KIND_MASK: u32 = 2;
/// Un glyphe en couleur (emoji) : les pixels de l'atlas couleur, ni
/// teintés ni passés par le gamma.
pub const KIND_COLOR: u32 = 3;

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
    /// La fenêtre a le focus ; sans, le curseur est un contour.
    pub focused: bool,
    /// Pixels par point : l'épaisseur du contour du curseur.
    pub scale: f32,
    /// Le texte en composition de l'IME, dessiné au curseur (caché).
    pub preedit: Option<Preedit<'a>>,
}

/// Le texte en composition et la position de son curseur (octets), si
/// l'IME la donne.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preedit<'a> {
    pub text: &'a str,
    pub caret: Option<usize>,
}

/// Où dessiner une composition de `text` pour le curseur en colonne
/// `cursor_col` d'une grille de `cols` colonnes : la colonne de départ et
/// les cellules du début à sauter. Elle commence au curseur si elle tient
/// jusqu'au bord droit ; sinon elle recule pour finir au bord ; plus large
/// que la grille, elle montre le côté du curseur de l'IME (`caret`,
/// octets ; la fin sans lui).
pub fn preedit_span(text: &str, caret: Option<usize>, cursor_col: u16, cols: u16) -> (u16, u16) {
    let width = |s: &str| -> u16 {
        s.chars()
            .fold(0u16, |n, ch| n.saturating_add(u16::from(cell_width(ch))))
    };
    let total = width(text);
    if cursor_col.saturating_add(total) <= cols {
        return (cursor_col, 0);
    }
    if total <= cols {
        return (cols - total, 0);
    }
    // Le curseur de l'IME en cellules (la fin sans lui, ou s'il ne tombe
    // pas entre deux caractères).
    let caret = caret.and_then(|at| text.get(..at)).map_or(total, width);
    (0, caret.saturating_sub(cols).min(total - cols))
}

/// L'atlas a dû grandir pendant la construction : les instances sont
/// périmées, recommencer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasChanged;

fn solid(pos: [f32; 2], size: [f32; 2], color: [f32; 4]) -> Instance {
    Instance {
        pos,
        size,
        uv: [0.0; 2],
        color,
        kind: KIND_SOLID,
    }
}

/// La cellule est un blanc où une icône peut déborder.
fn cells_blank(cell: Option<&application::grid::Cell>) -> bool {
    cell.is_some_and(|c| {
        matches!(c.ch, ' ' | '\0')
            && !c.flags.contains(CellFlags::WIDE)
            && !c.flags.contains(CellFlags::WIDE_SPACER)
    })
}

/// Les quads d'une image, et un tampon de travail : gardés d'une image à
/// l'autre, ils ne sont réalloués que pour grandir.
#[derive(Debug, Default)]
pub struct Quads {
    quads: Vec<Instance>,
    /// Soulignés et barrés, dessinés après tous les glyphes.
    decorations: Vec<Instance>,
    /// Les quads que le curseur change : (indice, allumé, éteint).
    cursor: Vec<CursorPatch>,
}

/// Un quad touché par le curseur : son indice, puis le quad curseur
/// allumé (tel que construit) et éteint.
type CursorPatch = (usize, Instance, Instance);

impl Quads {
    /// Les quads de la dernière construction, dans l'ordre de dessin.
    pub fn as_slice(&self) -> &[Instance] {
        &self.quads
    }

    /// Les quads à réécrire pour allumer (`visible`) ou éteindre le
    /// curseur, sans reconstruire la grille (clignotement) : son bloc ou
    /// ses traits, et ce qu'il inverse dessous. Au plus quatre.
    pub fn cursor_patches(&self, visible: bool) -> impl Iterator<Item = (usize, Instance)> + '_ {
        self.cursor
            .iter()
            .map(move |&(index, on, off)| (index, if visible { on } else { off }))
    }

    /// Construit les quads de `grid`, en recommençant tant que l'atlas
    /// grandit. Chaque croissance double sa taille jusqu'au maximum, donc
    /// le nombre de passes est borné ; au-delà de `MAX_PASSES` (jamais
    /// atteint en pratique), rien n'est dessiné plutôt que des
    /// emplacements périmés.
    pub fn build_with_retry(
        &mut self,
        grid: &GridBuffer,
        frame: &Frame<'_>,
        atlas: &mut Atlases,
        raster: &mut dyn FnMut(char, GlyphStyle, u8) -> Option<RasterGlyph>,
    ) {
        /// Plus de doublements qu'il n'en faut pour passer de 1 px à
        /// `u32::MAX`.
        const MAX_PASSES: u32 = 33;
        for _ in 0..MAX_PASSES {
            if self.build(grid, frame, atlas, raster).is_ok() {
                return;
            }
        }
        log::warn!("atlas des glyphes : la grille n'a pas pu être construite");
        self.quads.clear();
    }

    /// Une passe de construction ; `AtlasChanged` si l'atlas a grandi
    /// entre-temps (quads périmés).
    pub fn build(
        &mut self,
        grid: &GridBuffer,
        frame: &Frame<'_>,
        atlas: &mut Atlases,
        raster: &mut dyn FnMut(char, GlyphStyle, u8) -> Option<RasterGlyph>,
    ) -> Result<(), AtlasChanged> {
        build_instances(
            grid,
            frame,
            atlas,
            raster,
            &mut self.quads,
            &mut self.decorations,
            &mut self.cursor,
        )
    }
}

/// Construit les quads de `grid` dans `out` (vidé d'abord), dans l'ordre de
/// dessin : fond de la zone, fonds des cellules (fusionnés par suites),
/// curseur bloc, glyphes, soulignés et barrés, curseurs barre et souligné.
/// `decorations` est un tampon de travail.
fn build_instances(
    grid: &GridBuffer,
    frame: &Frame<'_>,
    atlas: &mut Atlases,
    raster: &mut dyn FnMut(char, GlyphStyle, u8) -> Option<RasterGlyph>,
    out: &mut Vec<Instance>,
    decorations: &mut Vec<Instance>,
    patches: &mut Vec<CursorPatch>,
) -> Result<(), AtlasChanged> {
    out.clear();
    decorations.clear();
    patches.clear();
    let m = frame.metrics;
    let size = grid.size();
    let [ox, oy] = frame.origin;
    let cell_x = |col: u16| ox + f32::from(col) * m.width;
    let cell_y = |row: u16| oy + f32::from(row) * m.height;

    out.push(solid(
        frame.origin,
        [
            f32::from(size.cols) * m.width,
            f32::from(size.rows) * m.height,
        ],
        frame.palette.background(),
    ));

    // Fonds, fusionnés par suites.
    for row in 0..size.rows {
        let Some(cells) = grid.row(row) else { continue };
        let mut run: Option<(u16, [f32; 4])> = None;
        for (col, cell) in (0..size.cols).zip(cells) {
            // Sélectionnée : le fond de la sélection, le texte inchangé.
            let bg = if cell.flags.contains(CellFlags::SELECTED) {
                Some(frame.palette.selection())
            } else {
                frame.palette.cell_colors(cell).1
            };
            match (run, bg) {
                (Some((_, color)), Some(b)) if color == b => {}
                _ => {
                    if let Some((start, color)) = run.take() {
                        out.push(solid(
                            [cell_x(start), cell_y(row)],
                            [cell_x(col) - cell_x(start), m.height],
                            color,
                        ));
                    }
                    run = bg.map(|b| (col, b));
                }
            }
        }
        if let Some((start, color)) = run {
            out.push(solid(
                [cell_x(start), cell_y(row)],
                [cell_x(size.cols) - cell_x(start), m.height],
                color,
            ));
        }
    }

    // Le curseur sur la moitié droite d'un caractère large couvre le
    // caractère entier ; hors de la grille, il n'est pas dessiné.
    let mut cursor = grid.cursor;
    if cursor.col > 0
        && grid
            .cell(cursor.row, cursor.col)
            .is_some_and(|c| c.flags.contains(CellFlags::WIDE_SPACER))
    {
        cursor.col -= 1;
    }
    let cursor_cell = grid.cell(cursor.row, cursor.col);
    // Pas de composition à une case périmée (historique remonté).
    let preedit = frame
        .preedit
        .filter(|p| !p.text.is_empty() && cursor.in_view);
    let cursor_visible = cursor.visible && cursor_cell.is_some() && preedit.is_none();
    let cursor_span = if cursor_cell.is_some_and(|c| c.flags.contains(CellFlags::WIDE)) {
        2.0
    } else {
        1.0
    };
    // Sans focus, tout curseur est un contour.
    let shape = if frame.focused {
        cursor.shape
    } else {
        CursorShape::HollowBlock
    };
    let block = cursor_visible && shape == CursorShape::Block;
    // Indices des soulignés et barrés inversés par le bloc, dans
    // `decorations` (décalés à l'ajout).
    let mut decoration_patches: [Option<(usize, Instance, Instance)>; 2] = [None; 2];
    if block {
        let on = solid(
            [cell_x(cursor.col), cell_y(cursor.row)],
            [m.width * cursor_span, m.height],
            frame.palette.cursor(),
        );
        patches.push((out.len(), on, hidden(on)));
        out.push(on);
    }

    // Glyphes, puis décorations.
    for row in 0..size.rows {
        let Some(cells) = grid.row(row) else { continue };
        for (col, cell) in (0..size.cols).zip(cells) {
            if cell.flags.contains(CellFlags::WIDE_SPACER) {
                continue;
            }
            let (plain_fg, _) = frame.palette.cell_colors(cell);
            let under_block = block && cursor.row == row && cursor.col == col;
            let fg = if under_block {
                frame.palette.background()
            } else {
                plain_fg
            };
            // Les cellules que le glyphe peut occuper : deux pour un
            // caractère large, et pour une icône (zone privée) suivie d'un
            // blanc, qui peut y déborder.
            let cells: u8 = if cell.flags.contains(CellFlags::WIDE)
                || (private_use(cell.ch)
                    && col + 1 < size.cols
                    && cells_blank(grid.cell(row, col + 1)))
            {
                2
            } else {
                1
            };
            // Soulignés et barrés : les cellules du caractère seulement (pas
            // le blanc où une icône déborde, qui a les siens).
            let width = if cell.flags.contains(CellFlags::WIDE) {
                m.width * 2.0
            } else {
                m.width
            };
            let (x0, y0) = (cell_x(col), cell_y(row));
            let lines = [
                (CellFlags::UNDERLINE, m.underline),
                (CellFlags::STRIKE, m.strike),
            ];
            for (slot, (flag, y)) in decoration_patches.iter_mut().zip(lines) {
                if cell.flags.contains(flag) {
                    let on = solid([x0, y0 + y], [width, m.stroke], fg);
                    if under_block {
                        *slot = Some((
                            decorations.len(),
                            on,
                            Instance {
                                color: plain_fg,
                                ..on
                            },
                        ));
                    }
                    decorations.push(on);
                }
            }
            if cell.ch == ' ' || cell.ch == '\0' {
                continue;
            }
            let style = GlyphStyle {
                bold: cell.flags.contains(CellFlags::BOLD),
                italic: cell.flags.contains(CellFlags::ITALIC),
            };
            let Some(quad) = glyph(
                GlyphAt {
                    ch: cell.ch,
                    style,
                    cells,
                    origin: [x0, y0],
                    fg,
                },
                &m,
                atlas,
                raster,
            )?
            else {
                continue;
            };
            if under_block && quad.kind != KIND_COLOR {
                patches.push((
                    out.len(),
                    quad,
                    Instance {
                        color: plain_fg,
                        ..quad
                    },
                ));
            }
            out.push(quad);
        }
    }
    let base = out.len();
    patches.extend(
        decoration_patches
            .into_iter()
            .flatten()
            .map(|(index, on, off)| (base + index, on, off)),
    );
    // `append` vide le tampon sans lui rendre sa mémoire.
    out.append(decorations);

    if cursor_visible && !block {
        let (x, y) = (cell_x(cursor.col), cell_y(cursor.row));
        let color = frame.palette.cursor();
        let width = m.width * cursor_span;
        let thickness = (m.width / 8.0).round().clamp(1.0, 2.0);
        // Le contour : un pixel arrondi à l'échelle.
        let line = frame.scale.round().max(1.0);
        let outline = [
            solid([x, y], [width, line], color),
            solid([x, y + m.height - line], [width, line], color),
            solid([x, y], [line, m.height], color),
            solid([x + width - line, y], [line, m.height], color),
        ];
        let underline = [solid(
            [x, y + m.height - thickness],
            [width, thickness],
            color,
        )];
        let bar = [solid([x, y], [thickness, m.height], color)];
        let quads: &[Instance] = match shape {
            CursorShape::Underline => &underline,
            CursorShape::HollowBlock => &outline,
            CursorShape::Bar | CursorShape::Block => &bar,
        };
        for &on in quads {
            patches.push((out.len(), on, hidden(on)));
            out.push(on);
        }
    }
    if let (Some(p), Some(_)) = (preedit, cursor_cell) {
        let (start, skip) = preedit_span(p.text, p.caret, cursor.col, size.cols);
        let origin = [cell_x(start), cell_y(cursor.row)];
        let span = PreeditSpan {
            origin,
            room: size.cols.saturating_sub(start),
            skip,
        };
        push_preedit(p.text, span, frame, atlas, raster, out)?;
    }
    Ok(())
}

/// Où dessiner la composition : le coin de sa première cellule, les
/// cellules disponibles, les cellules du début sautées.
struct PreeditSpan {
    origin: [f32; 2],
    room: u16,
    skip: u16,
}

/// Le texte en composition à partir de `span.origin`, ses `span.skip`
/// premières cellules sautées, sur au plus `span.room` cellules (s'arrête
/// au premier caractère qui ne tient plus) : le fond, les glyphes à leur
/// largeur, un souligné.
fn push_preedit(
    text: &str,
    span: PreeditSpan,
    frame: &Frame<'_>,
    atlas: &mut Atlases,
    raster: &mut dyn FnMut(char, GlyphStyle, u8) -> Option<RasterGlyph>,
    out: &mut Vec<Instance>,
) -> Result<(), AtlasChanged> {
    let m = frame.metrics;
    let fg = frame
        .palette
        .cell_colors(&application::grid::Cell::default())
        .0;
    let PreeditSpan { origin, room, skip } = span;
    let background = out.len();
    out.push(solid(origin, [0.0, m.height], frame.palette.background()));
    let mut used: u16 = 0;
    let mut pos: u16 = 0;
    for ch in text.chars() {
        let cells = cell_width(ch);
        let start = pos;
        pos = pos.saturating_add(u16::from(cells));
        // Un caractère commencé avant la coupe est sauté entier.
        if start < skip {
            used = pos.saturating_sub(skip);
            continue;
        }
        if used + u16::from(cells) > room {
            break;
        }
        let at = GlyphAt {
            ch,
            style: GlyphStyle::default(),
            cells,
            origin: [origin[0] + f32::from(used) * m.width, origin[1]],
            fg,
        };
        if let Some(quad) = glyph(at, &m, atlas, raster)? {
            out.push(quad);
        }
        used += u16::from(cells);
    }
    let width = f32::from(used) * m.width;
    out[background].size[0] = width;
    out.push(solid(
        [origin[0], origin[1] + m.underline],
        [width, m.stroke],
        fg,
    ));
    Ok(())
}

/// Un glyphe à dessiner : son caractère, son style, les cellules qu'il
/// peut occuper, le coin haut gauche de sa première cellule, sa couleur.
struct GlyphAt {
    ch: char,
    style: GlyphStyle,
    cells: u8,
    origin: [f32; 2],
    fg: [f32; 4],
}

/// Le quad d'un glyphe (rangé dans l'atlas au besoin), ou `None` s'il n'y
/// a rien à dessiner (atlas plein, glyphe vide ou hors de ses cellules).
fn glyph(
    at: GlyphAt,
    m: &CellMetrics,
    atlas: &mut Atlases,
    raster: &mut dyn FnMut(char, GlyphStyle, u8) -> Option<RasterGlyph>,
) -> Result<Option<Instance>, AtlasChanged> {
    let GlyphAt {
        ch,
        style,
        cells,
        origin: [x0, y0],
        fg,
    } = at;
    // Cadres, blocs et Powerline : dessinés par nous, un seul masque
    // quel que soit le style (jamais penché ni épaissi).
    let drawn = procedural::draws(ch);
    let (lookup, in_color) = if drawn {
        let key = GlyphKey {
            ch,
            style: GlyphStyle::default(),
            span: 1,
        };
        atlas.get_or_insert(key, || procedural::mask(ch, m))
    } else {
        let key = GlyphKey {
            ch,
            style,
            span: cells,
        };
        atlas.get_or_insert(key, || raster(ch, style, cells))
    };
    // En couleur : ni teinte ni opacité (sous le curseur bloc aussi).
    let (kind, color) = match (in_color, drawn) {
        (true, _) => (KIND_COLOR, [1.0; 4]),
        (false, true) => (KIND_MASK, fg),
        (false, false) => (KIND_GLYPH, fg),
    };
    let slot = match lookup {
        Lookup::Found(Some(slot)) => slot,
        // Atlas plein : ce glyphe reste sans dessin, le reste suit.
        Lookup::Found(None) | Lookup::Full => return Ok(None),
        Lookup::Grown => return Err(AtlasChanged),
    };
    // Le glyphe, découpé au rectangle de sa cellule (deux pour un
    // caractère large). Voulu : ce qui dépasse à droite (pente de
    // l'italique, épaississement du gras) ou à gauche est coupé,
    // pour qu'une cellule ne déborde jamais sur sa voisine, qui
    // peut être redessinée sans elle.
    let gx = x0 + slot.left as f32;
    let gy = y0 + m.baseline - slot.top as f32;
    let left = gx.max(x0);
    let top = gy.max(y0);
    let right = (gx + slot.width as f32).min(x0 + m.width * f32::from(cells));
    let bottom = (gy + slot.height as f32).min(y0 + m.height);
    if right <= left || bottom <= top {
        return Ok(None);
    }
    Ok(Some(Instance {
        pos: [left, top],
        size: [right - left, bottom - top],
        uv: [slot.x as f32 + (left - gx), slot.y as f32 + (top - gy)],
        color,
        kind,
    }))
}

/// Un quad éteint : à la même place, sans surface.
fn hidden(quad: Instance) -> Instance {
    Instance {
        size: [0.0; 2],
        ..quad
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas::{Atlases, GlyphAtlas};
    use crate::font::{CellMetrics, GlyphStyle, RasterGlyph};
    use crate::palette::TermPalette;
    use application::grid::{CellColor, CellFlags, CursorShape, GridBuffer};
    use domain::grid::GridSize;
    use domain::theme::Theme;

    const M: CellMetrics = CellMetrics {
        width: 10.0,
        height: 20.0,
        baseline: 15.0,
        stroke: 1.0,
        underline: 17.0,
        strike: 9.0,
    };
    const ORIGIN: [f32; 2] = [5.0, 40.0];

    /// Chaque caractère visible : un masque 8×12, 1 px à droite, 12 px
    /// au-dessus de la ligne de base ; `~` déborde (13 px de large, 2 px à
    /// gauche). Les cadres (`─`) ne passent jamais par ici : dessinés par
    /// nous.
    fn fake(ch: char, _style: GlyphStyle, _span: u8) -> Option<RasterGlyph> {
        assert!(!crate::procedural::draws(ch), "{ch:?} est dessiné par nous");
        match ch {
            ' ' => None,
            // Une icône plus large qu'une cellule.
            '\u{F07B}' => Some(RasterGlyph {
                left: 0,
                top: 12,
                width: 15,
                height: 12,
                data: vec![255; 180],
                color: false,
            }),
            // Un emoji : RGBA prémultiplié.
            '🦄' => Some(RasterGlyph {
                left: 0,
                top: 12,
                width: 8,
                height: 12,
                data: vec![128; 8 * 12 * 4],
                color: true,
            }),
            '~' => Some(RasterGlyph {
                left: -2,
                top: 6,
                width: 13,
                height: 2,
                data: vec![255; 26],
                color: false,
            }),
            _ => Some(RasterGlyph {
                left: 1,
                top: 12,
                width: 8,
                height: 12,
                data: vec![255; 96],
                color: false,
            }),
        }
    }

    /// Un atlas des masques et un atlas couleur, de même taille.
    fn atlases(size: u32, max: u32) -> Atlases {
        Atlases::new(GlyphAtlas::new(size, max), GlyphAtlas::new(size, max))
    }

    fn build(grid: &GridBuffer) -> Vec<Instance> {
        build_with_atlas(grid).0
    }

    /// Les quads, et l'atlas où leurs glyphes sont rangés.
    fn build_with_atlas(grid: &GridBuffer) -> (Vec<Instance>, Atlases) {
        let (quads, atlas) = build_quads(grid, true, 1.0);
        (quads.as_slice().to_vec(), atlas)
    }

    /// Les quads (avec leurs retouches du curseur), fenêtre avec ou sans
    /// focus, à l'échelle `scale`.
    fn build_quads(grid: &GridBuffer, focused: bool, scale: f32) -> (Quads, Atlases) {
        build_full(grid, focused, scale, None)
    }

    fn build_full(
        grid: &GridBuffer,
        focused: bool,
        scale: f32,
        preedit: Option<&str>,
    ) -> (Quads, Atlases) {
        let preedit = preedit.map(|text| Preedit { text, caret: None });
        build_preedit(grid, focused, scale, preedit)
    }

    fn build_preedit(
        grid: &GridBuffer,
        focused: bool,
        scale: f32,
        preedit: Option<Preedit<'_>>,
    ) -> (Quads, Atlases) {
        let mut atlas = atlases(512, 512);
        let mut quads = Quads::default();
        let frame = Frame {
            origin: ORIGIN,
            metrics: M,
            palette: &TermPalette::new(&Theme::unicorns()),
            focused,
            scale,
            preedit,
        };
        quads
            .build(grid, &frame, &mut atlas, &mut fake)
            .expect("l'atlas suffit");
        (quads, atlas)
    }

    fn cursor_quads(out: &[Instance]) -> Vec<Instance> {
        let palette = TermPalette::new(&Theme::unicorns());
        out.iter()
            .filter(|i| i.kind == KIND_SOLID && i.color == palette.cursor())
            .copied()
            .collect()
    }

    fn with_cursor(mut g: GridBuffer, col: u16, shape: CursorShape) -> GridBuffer {
        g.cursor.visible = true;
        g.cursor.col = col;
        g.cursor.shape = shape;
        g
    }

    /// Les quatre côtés d'un contour de `width` × 20 px en `x`, épaisseur `t`.
    fn outline(x: f32, width: f32, t: f32) -> Vec<Instance> {
        let palette = TermPalette::new(&Theme::unicorns());
        let c = palette.cursor();
        vec![
            solid([x, 40.0], [width, t], c),
            solid([x, 60.0 - t], [width, t], c),
            solid([x, 40.0], [t, 20.0], c),
            solid([x + width - t, 40.0], [t, 20.0], c),
        ]
    }

    #[test]
    fn le_curseur_creux_est_un_contour_qui_garde_le_glyphe() {
        let g = with_cursor(grid(3, 1, "abc"), 1, CursorShape::HollowBlock);
        let out = build(&g);
        assert_eq!(cursor_quads(&out), outline(15.0, 10.0, 1.0));
        let palette = TermPalette::new(&Theme::unicorns());
        assert!(kinds(&out, KIND_GLYPH)
            .iter()
            .all(|i| i.color != palette.background()));
    }

    #[test]
    fn le_contour_suit_l_echelle_de_l_ecran() {
        let g = with_cursor(grid(3, 1, "abc"), 1, CursorShape::HollowBlock);
        let (quads, _) = build_quads(&g, true, 2.0);
        assert_eq!(cursor_quads(quads.as_slice()), outline(15.0, 10.0, 2.0));
        let (quads, _) = build_quads(&g, true, 1.25);
        assert_eq!(cursor_quads(quads.as_slice()), outline(15.0, 10.0, 1.0));
    }

    #[test]
    fn le_curseur_creux_couvre_les_deux_cellules_d_un_caractere_large() {
        let mut g = grid(4, 1, "漢 b");
        g.cell_mut(0, 0).expect("c").flags.insert(CellFlags::WIDE);
        g.cell_mut(0, 1)
            .expect("c")
            .flags
            .insert(CellFlags::WIDE_SPACER);
        let g = with_cursor(g, 0, CursorShape::HollowBlock);
        assert_eq!(cursor_quads(&build(&g)), outline(5.0, 20.0, 1.0));
    }

    #[rstest::rstest]
    fn sans_focus_tout_curseur_est_creux(
        #[values(CursorShape::Block, CursorShape::Bar, CursorShape::Underline)] shape: CursorShape,
    ) {
        let g = with_cursor(grid(3, 1, "abc"), 1, shape);
        let (quads, _) = build_quads(&g, false, 1.0);
        let out = quads.as_slice();
        assert_eq!(cursor_quads(out), outline(15.0, 10.0, 1.0));
        let palette = TermPalette::new(&Theme::unicorns());
        assert!(kinds(out, KIND_GLYPH)
            .iter()
            .all(|i| i.color != palette.background()));
    }

    /// Les quads après les retouches du curseur.
    fn patched(quads: &Quads, visible: bool) -> Vec<Instance> {
        let mut out = quads.as_slice().to_vec();
        for (index, instance) in quads.cursor_patches(visible) {
            out[index] = instance;
        }
        out
    }

    /// Sans les quads vides (le curseur éteint en laisse à sa place).
    fn drawn(out: Vec<Instance>) -> Vec<Instance> {
        out.into_iter()
            .filter(|i| i.size[0] > 0.0 && i.size[1] > 0.0)
            .collect()
    }

    /// Le clignotement retouche quelques quads au lieu de tout
    /// reconstruire : éteint, l'image est celle d'un curseur caché ;
    /// rallumé, celle d'avant.
    #[rstest::rstest]
    fn eteindre_le_curseur_retouche_ses_quads_seulement(
        #[values(
            CursorShape::Block,
            CursorShape::Bar,
            CursorShape::Underline,
            CursorShape::HollowBlock
        )]
        shape: CursorShape,
        #[values("abc", "a🦄c", "a c")] text: &str,
    ) {
        let g = with_cursor(grid(4, 1, text), 1, shape);
        let mut hidden = g.clone();
        hidden.cursor.visible = false;
        let (quads, _) = build_quads(&g, true, 1.0);
        assert_eq!(drawn(patched(&quads, false)), build(&hidden));
        assert_eq!(patched(&quads, true), quads.as_slice());
        assert!(quads.cursor_patches(false).count() <= 4);
    }

    #[test]
    fn un_curseur_cache_n_a_rien_a_retoucher() {
        let (quads, _) = build_quads(&grid(3, 1, "abc"), true, 1.0);
        assert_eq!(quads.cursor_patches(false).count(), 0);
    }

    fn kinds(out: &[Instance], kind: u32) -> Vec<&Instance> {
        out.iter().filter(|i| i.kind == kind).collect()
    }

    fn grid(cols: u16, rows: u16, text: &str) -> GridBuffer {
        let mut g = GridBuffer::new(GridSize { cols, rows });
        for (col, ch) in text.chars().enumerate() {
            g.cell_mut(0, u16::try_from(col).expect("col"))
                .expect("cellule")
                .ch = ch;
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
        assert_eq!(
            out[0].color,
            TermPalette::new(&Theme::unicorns()).background()
        );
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
        let (out, mut atlas) = build_with_atlas(&grid(3, 1, " ~"));
        let g = kinds(&out, KIND_GLYPH)[0];
        assert_eq!(g.pos[0], 15.0);
        assert_eq!(g.size[0], 10.0);
        // L'UV avance d'autant qu'on a coupé à gauche (2 px), pas en haut.
        let key = GlyphKey {
            ch: '~',
            style: GlyphStyle::REGULAR,
            span: 1,
        };
        let Lookup::Found(Some(slot)) = atlas.mask.get_or_insert(key, || panic!("déjà rangé"))
        else {
            panic!("~ est dans l'atlas");
        };
        assert_eq!(g.uv, [slot.x as f32 + 2.0, slot.y as f32]);
    }

    #[test]
    fn un_cadre_est_un_masque_dessine_exactement_a_sa_cellule() {
        let mut g = grid(3, 1, " ─");
        g.cell_mut(0, 1).expect("c").flags.insert(CellFlags::BOLD);
        let (out, mut atlas) = build_with_atlas(&g);
        assert!(kinds(&out, KIND_GLYPH).is_empty());
        let masks = kinds(&out, KIND_MASK);
        assert_eq!(masks.len(), 1);
        assert_eq!(masks[0].pos, [15.0, 40.0]);
        assert_eq!(masks[0].size, [M.width, M.height]);
        // Gras ou pas, le même masque.
        let key = GlyphKey {
            ch: '─',
            style: GlyphStyle::REGULAR,
            span: 1,
        };
        let Lookup::Found(Some(slot)) = atlas.mask.get_or_insert(key, || panic!("déjà rangé"))
        else {
            panic!("─ est dans l'atlas");
        };
        assert_eq!(masks[0].uv, [slot.x as f32, slot.y as f32]);
    }

    #[test]
    fn un_caractere_large_a_deux_cellules_pour_deborder() {
        let mut g = grid(4, 1, "漢 ");
        g.cell_mut(0, 0).expect("c").flags.insert(CellFlags::WIDE);
        g.cell_mut(0, 1)
            .expect("c")
            .flags
            .insert(CellFlags::WIDE_SPACER);
        g.cell_mut(0, 1).expect("c").ch = 'x';
        let out = build(&g);
        assert_eq!(
            kinds(&out, KIND_GLYPH).len(),
            1,
            "la moitié droite ne dessine rien"
        );
    }

    #[test]
    fn les_fonds_identiques_d_une_ligne_sont_fusionnes() {
        let mut g = grid(6, 1, "");
        for col in 1..4 {
            g.cell_mut(0, col).expect("c").bg = CellColor::Indexed(1);
        }
        g.cell_mut(0, 5).expect("c").bg = CellColor::Indexed(2);
        let out = build(&g);
        let solids = kinds(&out, KIND_SOLID);
        // Le fond de la zone, puis deux suites.
        assert_eq!(solids.len(), 3);
        assert_eq!(solids[1].pos, [15.0, 40.0]);
        assert_eq!(solids[1].size, [30.0, 20.0]);
    }

    #[test]
    fn souligne_et_barre_ajoutent_un_trait() {
        let mut g = grid(2, 1, "ab");
        g.cell_mut(0, 0)
            .expect("c")
            .flags
            .insert(CellFlags::UNDERLINE);
        g.cell_mut(0, 1).expect("c").flags.insert(CellFlags::STRIKE);
        let out = build(&g);
        let solids = kinds(&out, KIND_SOLID);
        assert_eq!(solids.len(), 3);
        assert!(solids
            .iter()
            .all(|s| s.size[1] <= 2.0 || s.size == [20.0, 20.0]));
        // Aux positions données par la police, depuis le haut de la cellule.
        assert_eq!(solids[1].pos, [5.0, 40.0 + M.underline]);
        assert_eq!(solids[1].size, [10.0, M.stroke]);
        assert_eq!(solids[2].pos, [15.0, 40.0 + M.strike]);
        assert_eq!(solids[2].size, [10.0, M.stroke]);
    }

    #[test]
    fn le_curseur_bloc_inverse_le_glyphe_dessous() {
        let mut g = grid(3, 1, "abc");
        g.cursor.visible = true;
        g.cursor.col = 1;
        g.cursor.shape = CursorShape::Block;
        let out = build(&g);
        let palette = TermPalette::new(&Theme::unicorns());
        let cursor = out
            .iter()
            .find(|i| i.kind == KIND_SOLID && i.color == palette.cursor())
            .expect("curseur");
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

    #[rstest::rstest]
    fn un_curseur_hors_de_la_grille_n_est_pas_dessine(
        #[values(CursorShape::Block, CursorShape::Bar, CursorShape::Underline)] shape: CursorShape,
        #[values((0, 3), (1, 0), (7, 9))] at: (u16, u16),
    ) {
        let mut g = grid(3, 1, "abc");
        g.cursor.visible = true;
        g.cursor.shape = shape;
        (g.cursor.row, g.cursor.col) = at;
        let palette = TermPalette::new(&Theme::unicorns());
        let out = build(&g);
        assert!(out.iter().all(|i| i.color != palette.cursor()));
        // Et le texte n'est pas inversé.
        assert!(kinds(&out, KIND_GLYPH)
            .iter()
            .all(|i| i.color != palette.background()));
    }

    #[test]
    fn le_curseur_sur_la_moitie_droite_d_un_caractere_large_couvre_le_caractere() {
        let mut g = grid(4, 1, "漢 b");
        g.cell_mut(0, 0).expect("c").flags.insert(CellFlags::WIDE);
        g.cell_mut(0, 1)
            .expect("c")
            .flags
            .insert(CellFlags::WIDE_SPACER);
        g.cursor.visible = true;
        g.cursor.shape = CursorShape::Block;
        g.cursor.col = 1;
        let out = build(&g);
        let palette = TermPalette::new(&Theme::unicorns());
        let cursor = out
            .iter()
            .find(|i| i.kind == KIND_SOLID && i.color == palette.cursor())
            .expect("curseur");
        assert_eq!(cursor.pos, [5.0, 40.0]);
        assert_eq!(cursor.size, [20.0, 20.0]);
        let glyphs = kinds(&out, KIND_GLYPH);
        assert_eq!(glyphs[0].color, palette.background(), "漢 inversé");
        assert_ne!(glyphs[1].color, palette.background(), "b normal");
    }

    #[test]
    fn un_atlas_qui_deborde_garde_les_glyphes_ranges_sans_recommencer() {
        // 100 caractères différents ; l'atlas (32 → 64 px) n'en tient
        // qu'une partie.
        let mut g = GridBuffer::new(GridSize { cols: 10, rows: 10 });
        for i in 0..100_u16 {
            let ch = char::from_u32(0x4E00 + u32::from(i)).expect("caractère");
            g.cell_mut(i / 10, i % 10).expect("cellule").ch = ch;
        }
        g.cursor.visible = false;
        let palette = TermPalette::new(&Theme::unicorns());
        let frame = Frame {
            origin: ORIGIN,
            metrics: M,
            palette: &palette,
            focused: true,
            scale: 1.0,
            preedit: None,
        };
        let mut atlas = atlases(32, 64);
        let calls = std::cell::Cell::new(0_u32);
        let mut raster = |ch, style, span| {
            calls.set(calls.get() + 1);
            fake(ch, style, span)
        };

        let mut quads = Quads::default();
        quads.build_with_retry(&g, &frame, &mut atlas, &mut raster);
        let first = quads.as_slice().to_vec();
        assert_eq!(atlas.mask.size(), 64, "grandi une fois jusqu'au maximum");
        let drawn = kinds(&first, KIND_GLYPH).len();
        assert!(drawn > 0 && drawn < 100, "{drawn} glyphes dessinés");
        // Une passe avant la croissance, une après : chaque caractère est
        // rastérisé au plus deux fois.
        assert!(calls.get() <= 200, "{} rastérisations", calls.get());

        // L'image suivante : les mêmes quads, sans vider l'atlas ni rien
        // rastériser de nouveau.
        let before = calls.get();
        quads.build_with_retry(&g, &frame, &mut atlas, &mut raster);
        assert_eq!(quads.as_slice(), first);
        assert_eq!(calls.get(), before);
    }

    #[test]
    fn les_tampons_servent_d_une_image_a_l_autre_sans_reallouer() {
        let mut g = grid(4, 2, "abcd");
        for col in 0..4 {
            g.cell_mut(0, col)
                .expect("c")
                .flags
                .insert(CellFlags::UNDERLINE);
        }
        let palette = TermPalette::new(&Theme::unicorns());
        let frame = Frame {
            origin: ORIGIN,
            metrics: M,
            palette: &palette,
            focused: true,
            scale: 1.0,
            preedit: None,
        };
        let mut atlas = atlases(512, 512);
        let mut quads = Quads::default();
        quads.build_with_retry(&g, &frame, &mut atlas, &mut fake);
        let first = quads.as_slice().to_vec();
        let buffers = (quads.quads.as_ptr(), quads.quads.capacity());
        let scratch = (quads.decorations.as_ptr(), quads.decorations.capacity());
        assert!(
            scratch.1 >= 4,
            "les soulignés passent par le tampon de travail"
        );
        quads.build_with_retry(&g, &frame, &mut atlas, &mut fake);
        assert_eq!(quads.as_slice(), first);
        assert_eq!((quads.quads.as_ptr(), quads.quads.capacity()), buffers);
        assert_eq!(
            (quads.decorations.as_ptr(), quads.decorations.capacity()),
            scratch
        );
    }

    #[test]
    fn la_selection_change_le_fond_pas_le_texte() {
        let mut g = grid(4, 1, "abcd");
        for col in 1..3 {
            g.cell_mut(0, col)
                .expect("c")
                .flags
                .insert(CellFlags::SELECTED);
        }
        let palette = TermPalette::new(&Theme::unicorns());
        let plain = build(&grid(4, 1, "abcd"));
        let out = build(&g);
        let solids = kinds(&out, KIND_SOLID);
        // Le fond de la zone, puis une suite de deux cellules sélectionnées.
        assert_eq!(solids.len(), 2);
        assert_eq!(solids[1].color, palette.selection());
        assert_eq!(solids[1].pos, [15.0, 40.0]);
        assert_eq!(solids[1].size, [20.0, 20.0]);
        let colors = |out: &[Instance]| {
            kinds(out, KIND_GLYPH)
                .iter()
                .map(|i| i.color)
                .collect::<Vec<_>>()
        };
        assert_eq!(colors(&out), colors(&plain));
    }

    #[test]
    fn le_curseur_bloc_passe_devant_la_selection() {
        let mut g = grid(3, 1, "abc");
        g.cell_mut(0, 1)
            .expect("c")
            .flags
            .insert(CellFlags::SELECTED);
        g.cursor.visible = true;
        g.cursor.col = 1;
        g.cursor.shape = CursorShape::Block;
        let palette = TermPalette::new(&Theme::unicorns());
        let out = build(&g);
        let selection = out
            .iter()
            .position(|i| i.kind == KIND_SOLID && i.color == palette.selection())
            .expect("fond de la sélection");
        let cursor = out
            .iter()
            .position(|i| i.kind == KIND_SOLID && i.color == palette.cursor())
            .expect("curseur");
        assert!(cursor > selection, "le curseur est dessiné par-dessus");
    }

    /// Les portées demandées au rastériseur, et les quads.
    fn spans(g: &GridBuffer) -> (Vec<(char, u8)>, Vec<Instance>) {
        let palette = TermPalette::new(&Theme::unicorns());
        let frame = Frame {
            origin: ORIGIN,
            metrics: M,
            palette: &palette,
            focused: true,
            scale: 1.0,
            preedit: None,
        };
        let mut atlas = atlases(512, 512);
        let mut asked = Vec::new();
        let mut raster = |ch, style, span| {
            asked.push((ch, span));
            fake(ch, style, span)
        };
        let mut quads = Quads::default();
        quads.build_with_retry(g, &frame, &mut atlas, &mut raster);
        (asked, quads.as_slice().to_vec())
    }

    #[test]
    fn une_icone_suivie_d_un_blanc_peut_deborder_dans_la_cellule_suivante() {
        let (asked, out) = spans(&grid(4, 1, "\u{F07B} a"));
        assert_eq!(asked, vec![('\u{F07B}', 2), ('a', 1)]);
        assert_eq!(kinds(&out, KIND_GLYPH)[0].size[0], 15.0, "pas coupée");
    }

    #[test]
    fn une_icone_suivie_d_un_caractere_reste_dans_sa_cellule() {
        let (asked, out) = spans(&grid(4, 1, "\u{F07B}a"));
        assert_eq!(asked[0], ('\u{F07B}', 1));
        assert_eq!(
            kinds(&out, KIND_GLYPH)[0].size[0],
            10.0,
            "coupée à la cellule"
        );
        // Au bord droit de la grille : une seule cellule.
        let (asked, _) = spans(&grid(1, 1, "\u{F07B}"));
        assert_eq!(asked[0], ('\u{F07B}', 1));
    }

    #[test]
    fn un_caractere_large_est_rasterise_sur_deux_cellules() {
        let mut g = grid(4, 1, "漢 ");
        g.cell_mut(0, 0).expect("c").flags.insert(CellFlags::WIDE);
        g.cell_mut(0, 1)
            .expect("c")
            .flags
            .insert(CellFlags::WIDE_SPACER);
        let (asked, _) = spans(&g);
        assert_eq!(asked, vec![('漢', 2)]);
    }

    #[test]
    fn un_emoji_va_dans_l_atlas_couleur_et_n_est_pas_teinte() {
        let (out, mut atlas) = build_with_atlas(&grid(3, 1, "a🦄"));
        let colors = kinds(&out, KIND_COLOR);
        assert_eq!(colors.len(), 1);
        assert_eq!(colors[0].color, [1.0; 4], "ni teinte ni opacité");
        assert_eq!(colors[0].pos, [15.0, 43.0]);
        let key = |ch| GlyphKey {
            ch,
            style: GlyphStyle::REGULAR,
            span: 1,
        };
        // L'emoji dans l'atlas couleur seulement, `a` dans celui des masques.
        assert!(matches!(
            atlas.color.get_or_insert(key('🦄'), || panic!("rangé")),
            Lookup::Found(Some(_))
        ));
        assert!(matches!(
            atlas.mask.get_or_insert(key('a'), || panic!("rangé")),
            Lookup::Found(Some(_))
        ));
        assert_eq!(
            atlas.color.get_or_insert(key('a'), || None),
            Lookup::Found(None),
            "un masque de police n'entre jamais dans l'atlas couleur"
        );
        assert_eq!(
            atlas
                .mask
                .take_uploads()
                .iter()
                .map(|u| u.data.len())
                .sum::<usize>(),
            96
        );
        assert_eq!(atlas.color.take_uploads()[0].data.len(), 8 * 12 * 4);
    }

    #[test]
    fn le_curseur_bloc_ne_change_pas_la_couleur_d_un_emoji() {
        let mut g = grid(3, 1, "🦄");
        g.cursor.visible = true;
        g.cursor.col = 0;
        g.cursor.shape = CursorShape::Block;
        let out = build(&g);
        assert_eq!(kinds(&out, KIND_COLOR)[0].color, [1.0; 4]);
    }

    /// Le souligné et le barré d'une icône qui déborde restent à sa
    /// cellule : la cellule blanche voisine a les siens.
    #[test]
    fn le_souligne_d_une_icone_qui_deborde_reste_a_sa_cellule() {
        let mut g = grid(4, 1, "\u{F07B} a");
        for flag in [CellFlags::UNDERLINE, CellFlags::STRIKE] {
            g.cell_mut(0, 0).expect("c").flags.insert(flag);
        }
        let (asked, out) = spans(&g);
        assert_eq!(asked[0], ('\u{F07B}', 2), "l'icône déborde");
        let lines: Vec<_> = kinds(&out, KIND_SOLID)
            .into_iter()
            .filter(|i| i.size[1] == M.stroke)
            .collect();
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|l| l.size[0] == M.width), "{lines:?}");
    }

    /// Le texte en composition de l'IME : au curseur, par-dessus la
    /// grille (fond, glyphes à leur largeur, souligné), le curseur caché.
    #[test]
    fn la_composition_est_dessinee_au_curseur_par_dessus_la_grille() {
        let g = with_cursor(grid(6, 1, "abcdef"), 1, CursorShape::Block);
        let (plain, _) = build_full(&g, true, 1.0, None);
        let (quads, _) = build_full(&g, true, 1.0, Some("にa"));
        let out = quads.as_slice();
        assert!(cursor_quads(out).is_empty(), "curseur caché");
        assert_eq!(quads.cursor_patches(false).count(), 0);
        let palette = TermPalette::new(&Theme::unicorns());
        // Après les quads de la grille (sans curseur).
        let mut hidden = g.clone();
        hidden.cursor.visible = false;
        let grid_part = build(&hidden);
        assert_eq!(&out[..grid_part.len()], &grid_part[..]);
        assert_ne!(out.len(), plain.as_slice().len());
        let over = &out[grid_part.len()..];
        // Le fond sur trois cellules (に en prend deux), puis les glyphes,
        // puis le souligné.
        assert_eq!(
            over[0],
            solid([15.0, 40.0], [30.0, 20.0], palette.background())
        );
        let glyphs: Vec<_> = over.iter().filter(|i| i.kind == KIND_GLYPH).collect();
        assert_eq!(glyphs.len(), 2);
        assert_eq!(glyphs[0].pos, [16.0, 43.0]);
        assert_eq!(glyphs[1].pos, [36.0, 43.0]);
        let fg = palette.cell_colors(&application::grid::Cell::default()).0;
        assert!(glyphs.iter().all(|i| i.color == fg));
        assert_eq!(
            *over.last().expect("souligné"),
            solid([15.0, 40.0 + M.underline], [30.0, M.stroke], fg)
        );
    }

    /// Jalon 4d (revue) : une composition qui ne tient pas jusqu'au bord
    /// recule pour finir au bord (avant : coupée au bord droit).
    #[test]
    fn la_composition_recule_pour_finir_au_bord_droit() {
        let g = with_cursor(grid(4, 1, ""), 1, CursorShape::Block);
        let (quads, _) = build_full(&g, true, 1.0, Some("ab漢"));
        let out = quads.as_slice();
        let palette = TermPalette::new(&Theme::unicorns());
        // Quatre cellules : depuis la colonne 0.
        assert_eq!(kinds(out, KIND_GLYPH).len(), 3);
        assert!(out.contains(&solid([5.0, 40.0], [40.0, 20.0], palette.background())));
    }

    #[rstest::rstest]
    #[case::tient(&"a".repeat(10), None, 40, 80, (40, 0))]
    #[case::recule(&"a".repeat(50), None, 40, 80, (30, 0))]
    #[case::large_en_derniere_colonne("漢a", None, 79, 80, (77, 0))]
    #[case::plus_large_la_fin(&"a".repeat(15), None, 3, 10, (0, 5))]
    #[case::plus_large_le_curseur_de_l_ime(&"a".repeat(15), Some(3), 3, 10, (0, 0))]
    #[case::plus_large_le_curseur_au_milieu(&"a".repeat(30), Some(18), 3, 10, (0, 8))]
    #[case::curseur_large_compte_double("漢漢漢漢漢漢", Some(9), 0, 4, (0, 2))]
    fn la_place_de_la_composition(
        #[case] text: &str,
        #[case] caret: Option<usize>,
        #[case] cursor_col: u16,
        #[case] cols: u16,
        #[case] expected: (u16, u16),
    ) {
        assert_eq!(preedit_span(text, caret, cursor_col, cols), expected);
    }

    /// Le curseur hors de la vue (historique remonté) : pas de composition
    /// dessinée à une case périmée.
    #[test]
    fn pas_de_composition_hors_de_la_vue() {
        let mut g = with_cursor(grid(6, 1, "abcdef"), 1, CursorShape::Block);
        g.cursor.visible = false;
        g.cursor.in_view = false;
        let (quads, _) = build_full(&g, true, 1.0, Some("にa"));
        let (hidden, _) = build_full(&g, true, 1.0, None);
        assert_eq!(quads.as_slice(), hidden.as_slice());
    }

    /// Le curseur caché (DECTCEM) mais dans la vue : la composition s'y
    /// dessine.
    #[test]
    fn la_composition_au_curseur_cache() {
        let mut g = with_cursor(grid(6, 1, "abcdef"), 1, CursorShape::Block);
        g.cursor.visible = false;
        let (quads, _) = build_full(&g, true, 1.0, Some("にa"));
        let (hidden, _) = build_full(&g, true, 1.0, None);
        assert_ne!(quads.as_slice(), hidden.as_slice());
    }

    /// Plus large que la grille : le côté du curseur de l'IME.
    #[test]
    fn la_composition_plus_large_montre_le_curseur_de_l_ime() {
        let g = with_cursor(grid(4, 1, ""), 2, CursorShape::Block);
        let preedit = Preedit {
            text: "abcdefgh",
            caret: None,
        };
        let (quads, _) = build_preedit(&g, true, 1.0, Some(preedit));
        // « efgh » en colonnes 0 à 3.
        let glyphs = kinds(quads.as_slice(), KIND_GLYPH);
        assert_eq!(glyphs.len(), 4);
        assert_eq!(glyphs[0].pos[0], 6.0);
    }
}
