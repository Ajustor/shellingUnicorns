//! Les caractères dessinés par nous, à la taille exacte de la cellule :
//! cadres (U+2500–U+257F), blocs et ombrages (U+2580–U+259F), symboles
//! Powerline (U+E0B0–U+E0BF). Dessinés par la police, ils laissent des
//! joints entre cellules ; ici chaque trait passe par les mêmes pixels que
//! celui de la cellule voisine.

use crate::font::{CellMetrics, RasterGlyph};

/// `ch` est dessiné par nous plutôt que par la police.
pub fn draws(ch: char) -> bool {
    matches!(ch, '\u{2500}'..='\u{259F}' | '\u{E0B0}'..='\u{E0BF}')
}

/// Le masque de `ch` (opacité linéaire), de la taille exacte de la
/// cellule : `left = 0`, `top = baseline`, donc collé aux bords de la
/// cellule. `None` si `ch` n'est pas dessiné par nous.
pub fn mask(ch: char, metrics: &CellMetrics) -> Option<RasterGlyph> {
    if !draws(ch) {
        return None;
    }
    let mut canvas = Canvas::new(metrics);
    let code = u32::from(ch);
    match code {
        0x2500..=0x257F => canvas.box_drawing(code - 0x2500),
        0x2580..=0x259F => canvas.block(code - 0x2580),
        _ => canvas.powerline(code - 0xE0B0),
    }
    Some(RasterGlyph {
        left: 0,
        top: metrics.baseline as i32,
        width: canvas.w,
        height: canvas.h,
        data: canvas.data,
        color: false,
    })
}

/// L'épaisseur d'une branche de cadre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Weight {
    None,
    Light,
    Heavy,
    Double,
}

/// Les branches (haut, droite, bas, gauche) de U+2500 + l'indice, codées
/// `0`, `L` (fin), `H` (gras), `D` (double) ; vide : tirets, arrondis et
/// diagonales, dessinés à part.
const ARMS: [&str; 128] = [
    // 2500
    "0L0L", "0H0H", "L0L0", "H0H0", "", "", "", "", "", "", "", "", "0LL0", "0HL0", "0LH0", "0HH0",
    // 2510
    "00LL", "00LH", "00HL", "00HH", "LL00", "LH00", "HL00", "HH00", "L00L", "L00H", "H00L", "H00H",
    "LLL0", "LHL0", "HLL0", "LLH0", // 2520
    "HLH0", "HHL0", "LHH0", "HHH0", "L0LL", "L0LH", "H0LL", "L0HL", "H0HL", "H0LH", "L0HH", "H0HH",
    "0LLL", "0LLH", "0HLL", "0HLH", // 2530
    "0LHL", "0LHH", "0HHL", "0HHH", "LL0L", "LL0H", "LH0L", "LH0H", "HL0L", "HL0H", "HH0L", "HH0H",
    "LLLL", "LLLH", "LHLL", "LHLH", // 2540
    "HLLL", "LLHL", "HLHL", "HLLH", "HHLL", "LLHH", "LHHL", "HHLH", "LHHH", "HLHH", "HHHL", "HHHH",
    "", "", "", "", // 2550
    "0D0D", "D0D0", "0DL0", "0LD0", "0DD0", "00LD", "00DL", "00DD", "LD00", "DL00", "DD00", "L00D",
    "D00L", "D00D", "LDL0", "DLD0", // 2560
    "DDD0", "L0LD", "D0DL", "D0DD", "0DLD", "0LDL", "0DDD", "LD0D", "DL0L", "DD0D", "LDLD", "DLDL",
    "DDDD", "", "", "", // 2570
    "", "", "", "", "000L", "L000", "0L00", "00L0", "000H", "H000", "0H00", "00H0", "0H0L", "L0H0",
    "0L0H", "H0L0",
];

fn weights(code: &str) -> Option<[Weight; 4]> {
    let mut out = [Weight::None; 4];
    if code.len() != 4 {
        return None;
    }
    for (slot, c) in out.iter_mut().zip(code.chars()) {
        *slot = match c {
            'L' => Weight::Light,
            'H' => Weight::Heavy,
            'D' => Weight::Double,
            _ => Weight::None,
        };
    }
    Some(out)
}

/// Le début d'un trait d'épaisseur `th` centré sur `len` pixels.
fn start(len: u32, th: u32) -> u32 {
    len.saturating_sub(th) / 2
}

/// Les bandes (début, fin) d'un trait de poids `w` en travers d'une
/// longueur `len` : une pour fin et gras, deux pour double.
fn bands(len: u32, w: Weight, t: u32) -> Vec<(u32, u32)> {
    match w {
        Weight::None => Vec::new(),
        Weight::Light => {
            let s = start(len, t);
            vec![(s, s + t)]
        }
        Weight::Heavy => {
            let s = start(len, 2 * t);
            vec![(s, s + 2 * t)]
        }
        Weight::Double => {
            let s = start(len, 3 * t);
            vec![(s, s + t), (s + 2 * t, s + 3 * t)]
        }
    }
}

/// Où une branche s'arrête au centre, selon les branches de l'autre axe
/// (`before` : haut ou gauche, `after` : bas ou droite) sur `len` pixels.
/// Rend (début de la branche « après », fin de la branche « avant ») pour
/// le trait `stroke` sur `strokes` de la branche. `through` : la branche
/// opposée existe (un trait simple traverse alors le double, ╪ ╫).
fn junction(
    len: u32,
    t: u32,
    (before, after): (Weight, Weight),
    (stroke, strokes): (usize, usize),
    through: bool,
) -> (u32, u32) {
    match before.max(after) {
        Weight::None | Weight::Light => {
            let s = start(len, t);
            (s, s + t)
        }
        Weight::Heavy => {
            let s = start(len, 2 * t);
            (s, s + 2 * t)
        }
        Weight::Double => {
            let s = start(len, 3 * t);
            let outer = (s, s + 3 * t);
            let inner = (s + 2 * t, s + t);
            let inside = if strokes == 2 {
                // Premier trait (haut ou gauche) : du côté de `before`.
                if stroke == 0 {
                    before == Weight::Double
                } else {
                    after == Weight::Double
                }
            } else {
                before == Weight::Double && after == Weight::Double && !through
            };
            if inside {
                inner
            } else {
                outer
            }
        }
    }
}

/// Sur-échantillonnage des formes lissées, par côté de pixel.
const SAMPLES: u32 = 4;

/// Le masque en cours de dessin.
struct Canvas {
    w: u32,
    h: u32,
    /// Épaisseur d'un trait fin.
    t: u32,
    data: Vec<u8>,
}

impl Canvas {
    fn new(metrics: &CellMetrics) -> Self {
        let w = (metrics.width.round() as u32).max(1);
        let h = (metrics.height.round() as u32).max(1);
        let t = (metrics.stroke.round() as u32).clamp(1, w.min(h));
        Self {
            w,
            h,
            t,
            data: vec![0; (w * h) as usize],
        }
    }

    /// Remplit le rectangle `[x0, x1) × [y0, y1)` (borné à la cellule).
    fn rect(&mut self, x0: u32, y0: u32, x1: u32, y1: u32) {
        let (x1, y1) = (x1.min(self.w), y1.min(self.h));
        for y in y0..y1 {
            let row = (y * self.w) as usize;
            for x in x0..x1 {
                self.data[row + x as usize] = 255;
            }
        }
    }

    fn fill(&mut self, alpha: u8) {
        self.data.fill(alpha);
    }

    /// Ajoute la forme `inside` (coordonnées en pixels, l'origine au coin
    /// haut gauche), lissée par sur-échantillonnage.
    fn shape(&mut self, inside: impl Fn(f32, f32) -> bool) {
        let step = 1.0 / SAMPLES as f32;
        for y in 0..self.h {
            for x in 0..self.w {
                let mut hits = 0;
                for sy in 0..SAMPLES {
                    for sx in 0..SAMPLES {
                        let px = x as f32 + (sx as f32 + 0.5) * step;
                        let py = y as f32 + (sy as f32 + 0.5) * step;
                        if inside(px, py) {
                            hits += 1;
                        }
                    }
                }
                let alpha = (hits * 255 + SAMPLES * SAMPLES / 2) / (SAMPLES * SAMPLES);
                let i = (y * self.w + x) as usize;
                self.data[i] = self.data[i].max(alpha as u8);
            }
        }
    }

    /// Un segment de `a` à `b`, d'épaisseur `th`.
    fn line(&mut self, a: (f32, f32), b: (f32, f32), th: f32) {
        self.shape(|x, y| segment_distance((x, y), a, b) <= th / 2.0);
    }

    fn box_drawing(&mut self, index: u32) {
        let t = self.t;
        match index {
            // Tirets : (poids, horizontal, nombre).
            0x04 => self.dashes(Weight::Light, true, 3),
            0x05 => self.dashes(Weight::Heavy, true, 3),
            0x06 => self.dashes(Weight::Light, false, 3),
            0x07 => self.dashes(Weight::Heavy, false, 3),
            0x08 => self.dashes(Weight::Light, true, 4),
            0x09 => self.dashes(Weight::Heavy, true, 4),
            0x0A => self.dashes(Weight::Light, false, 4),
            0x0B => self.dashes(Weight::Heavy, false, 4),
            0x4C => self.dashes(Weight::Light, true, 2),
            0x4D => self.dashes(Weight::Heavy, true, 2),
            0x4E => self.dashes(Weight::Light, false, 2),
            0x4F => self.dashes(Weight::Heavy, false, 2),
            // Arrondis ╭ ╮ ╯ ╰ : (vers la droite ?, vers le bas ?).
            0x6D => self.rounded(true, true),
            0x6E => self.rounded(false, true),
            0x6F => self.rounded(false, false),
            0x70 => self.rounded(true, false),
            // Diagonales ╱ ╲ ╳.
            0x71..=0x73 => {
                let (w, h) = (self.w as f32, self.h as f32);
                if index != 0x72 {
                    self.line((0.0, h), (w, 0.0), t as f32);
                }
                if index != 0x71 {
                    self.line((0.0, 0.0), (w, h), t as f32);
                }
            }
            _ => {
                if let Some(arms) = ARMS.get(index as usize).and_then(|code| weights(code)) {
                    self.arms(arms);
                }
            }
        }
    }

    /// Les branches (haut, droite, bas, gauche) d'un caractère de cadre.
    fn arms(&mut self, [up, right, down, left]: [Weight; 4]) {
        let (w, h, t) = (self.w, self.h, self.t);
        // Branches horizontales : rangées de leurs traits, et où elles
        // s'arrêtent au centre selon les branches verticales.
        for (arm, toward_right) in [(right, true), (left, false)] {
            let strokes = bands(h, arm, t);
            let n = strokes.len();
            for (i, (y0, y1)) in strokes.into_iter().enumerate() {
                let through = left != Weight::None && right != Weight::None;
                let (from, to) = junction(w, t, (up, down), (i, n), through);
                if toward_right {
                    self.rect(from, y0, w, y1);
                } else {
                    self.rect(0, y0, to, y1);
                }
            }
        }
        for (arm, toward_bottom) in [(down, true), (up, false)] {
            let strokes = bands(w, arm, t);
            let n = strokes.len();
            for (i, (x0, x1)) in strokes.into_iter().enumerate() {
                let through = up != Weight::None && down != Weight::None;
                let (from, to) = junction(h, t, (left, right), (i, n), through);
                if toward_bottom {
                    self.rect(x0, from, x1, h);
                } else {
                    self.rect(x0, 0, x1, to);
                }
            }
        }
    }

    /// `count` tirets sur la longueur de la cellule ; un demi-vide à
    /// chaque bout, pour que deux cellules voisines gardent le rythme.
    fn dashes(&mut self, weight: Weight, horizontal: bool, count: u32) {
        let (len, across) = if horizontal {
            (self.w, self.h)
        } else {
            (self.h, self.w)
        };
        let segment = len as f32 / count as f32;
        let gap = (segment / 3.0).round().max(1.0);
        for (a, b) in bands(across, weight, self.t) {
            for i in 0..count {
                let s = (i as f32 * segment + gap / 2.0).round() as u32;
                let e = ((i + 1) as f32 * segment - gap / 2.0).round() as u32;
                let e = e.max(s + 1);
                if horizontal {
                    self.rect(s, a, e, b);
                } else {
                    self.rect(a, s, b, e);
                }
            }
        }
    }

    /// Un coin arrondi fin : un quart de cercle entre la branche
    /// horizontale (vers la droite ou la gauche) et la verticale (vers le
    /// bas ou le haut), prolongées en traits droits jusqu'aux bords sur
    /// les pixels mêmes de `─` et `│`.
    fn rounded(&mut self, right: bool, down: bool) {
        let (w, h, t) = (self.w, self.h, self.t);
        let (hx0, hx1) = (start(w, t), start(w, t) + t);
        let (vy0, vy1) = (start(h, t), start(h, t) + t);
        let half = t as f32 / 2.0;
        let cx = hx0 as f32 + half;
        let cy = vy0 as f32 + half;
        let room_x = if right { w as f32 - cx } else { cx };
        let room_y = if down { h as f32 - cy } else { cy };
        // Au moins un pixel de trait droit au bord : le raccord y est exact.
        let r = (room_x.min(room_y) - 1.0).max(half);
        let (sx, sy) = (
            if right { 1.0 } else { -1.0 },
            if down { 1.0 } else { -1.0 },
        );
        let (ccx, ccy) = (cx + sx * r, cy + sy * r);
        // Traits droits, des extrémités de l'arc aux bords.
        if right {
            self.rect(ccx.floor() as u32, vy0, w, vy1);
        } else {
            self.rect(0, vy0, ccx.ceil() as u32, vy1);
        }
        if down {
            self.rect(hx0, ccy.floor() as u32, hx1, h);
        } else {
            self.rect(hx0, 0, hx1, ccy.ceil() as u32);
        }
        self.shape(|x, y| {
            let (dx, dy) = (x - ccx, y - ccy);
            // Le quart tourné vers le centre de la cellule.
            if dx * sx > 0.0 || dy * sy > 0.0 {
                return false;
            }
            let d = (dx * dx + dy * dy).sqrt();
            (d - r).abs() <= half
        });
    }

    fn block(&mut self, index: u32) {
        let (w, h) = (self.w, self.h);
        // Fractions de la hauteur et de la largeur, en huitièmes.
        let lower = |k: u32| h - (h * k + 4) / 8;
        let left = |k: u32| (w * k + 4) / 8;
        let (mx, my) = (left(4), lower(4));
        match index {
            // ▀
            0x00 => self.rect(0, 0, w, my),
            // ▁ à █ : k huitièmes en bas.
            0x01..=0x08 => self.rect(0, lower(index), w, h),
            // ▉ à ▏ : 7 à 1 huitièmes à gauche.
            0x09..=0x0F => self.rect(0, 0, left(16 - index), h),
            // ▐
            0x10 => self.rect(mx, 0, w, h),
            0x11 => self.fill(64),
            0x12 => self.fill(128),
            0x13 => self.fill(191),
            // ▔ ▕
            0x14 => self.rect(0, 0, w, h - lower(1)),
            0x15 => self.rect(w - left(1), 0, w, h),
            // Quadrants ▖ ▗ ▘ ▙ ▚ ▛ ▜ ▝ ▞ ▟ : (haut gauche, haut droite,
            // bas gauche, bas droite).
            _ => {
                let quadrants: [bool; 4] = match index {
                    0x16 => [false, false, true, false],
                    0x17 => [false, false, false, true],
                    0x18 => [true, false, false, false],
                    0x19 => [true, false, true, true],
                    0x1A => [true, false, false, true],
                    0x1B => [true, true, true, false],
                    0x1C => [true, true, false, true],
                    0x1D => [false, true, false, false],
                    0x1E => [false, true, true, false],
                    _ => [false, true, true, true],
                };
                let [ul, ur, ll, lr] = quadrants;
                if ul {
                    self.rect(0, 0, mx, my);
                }
                if ur {
                    self.rect(mx, 0, w, my);
                }
                if ll {
                    self.rect(0, my, mx, h);
                }
                if lr {
                    self.rect(mx, my, w, h);
                }
            }
        }
    }

    fn powerline(&mut self, index: u32) {
        let (w, h) = (self.w as f32, self.h as f32);
        let t = self.t as f32;
        let mid = h / 2.0;
        // Les formes vers la gauche sont le miroir de celles vers la droite.
        let mirror = matches!(index, 0x2 | 0x3 | 0x6 | 0x7);
        let fx = move |x: f32| if mirror { w - x } else { x };
        match index {
            // ◀ ▶ pleins.
            0x0 | 0x2 => self.shape(|x, y| fx(x) <= w * (1.0 - (y - mid).abs() / mid)),
            // Chevrons fins.
            0x1 | 0x3 => {
                let (a, b, c) = ((fx(0.0), 0.0), (fx(w), mid), (fx(0.0), h));
                self.shape(|x, y| {
                    segment_distance((x, y), a, b).min(segment_distance((x, y), b, c)) <= t / 2.0
                });
            }
            // Demi-disques pleins.
            0x4 | 0x6 => self.shape(|x, y| {
                let (dx, dy) = (fx(x) / w, (y - mid) / mid);
                dx * dx + dy * dy <= 1.0
            }),
            // Demi-cercles fins.
            0x5 | 0x7 => self.shape(|x, y| {
                let (dx, dy) = (fx(x) / w, (y - mid) / mid);
                let (ix, iy) = (fx(x) / (w - t).max(1.0), (y - mid) / (mid - t).max(1.0));
                dx * dx + dy * dy <= 1.0 && ix * ix + iy * iy > 1.0
            }),
            // Triangles en diagonale.
            0x8 => self.shape(|x, y| y / h >= x / w),
            0xA => self.shape(|x, y| y / h >= 1.0 - x / w),
            0xC => self.shape(|x, y| y / h <= 1.0 - x / w),
            0xE => self.shape(|x, y| y / h <= x / w),
            // Séparateurs en diagonale.
            0x9 | 0xF => self.line((0.0, 0.0), (w, h), t),
            _ => self.line((0.0, h), (w, 0.0), t),
        }
    }
}

/// La distance de `p` au segment `[a, b]`.
fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (abx, aby) = (b.0 - a.0, b.1 - a.1);
    let (apx, apy) = (p.0 - a.0, p.1 - a.1);
    let len2 = abx * abx + aby * aby;
    let k = if len2 > 0.0 {
        ((apx * abx + apy * aby) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (dx, dy) = (apx - k * abx, apy - k * aby);
    (dx * dx + dy * dy).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    /// Impaire, paire, et une échelle de 1,25 (trait de 2 px).
    const ODD: CellMetrics = CellMetrics {
        width: 9.0,
        height: 19.0,
        baseline: 15.0,
        stroke: 1.0,
        underline: 16.0,
        strike: 10.0,
    };
    const EVEN: CellMetrics = CellMetrics {
        width: 10.0,
        height: 20.0,
        baseline: 16.0,
        stroke: 1.0,
        underline: 17.0,
        strike: 10.0,
    };
    const SCALED: CellMetrics = CellMetrics {
        width: 12.0,
        height: 25.0,
        baseline: 20.0,
        stroke: 2.0,
        underline: 21.0,
        strike: 13.0,
    };

    struct Mask(RasterGlyph);

    impl Mask {
        fn of(ch: char, m: &CellMetrics) -> Self {
            Self(mask(ch, m).unwrap_or_else(|| panic!("{ch:?} est dessiné")))
        }
        fn at(&self, x: u32, y: u32) -> u8 {
            self.0.data[(y * self.0.width + x) as usize]
        }
        /// Les lignes qui ont de l'encre dans la colonne `x`.
        fn rows_in_col(&self, x: u32) -> Vec<u32> {
            (0..self.0.height).filter(|&y| self.at(x, y) > 0).collect()
        }
        /// Les colonnes qui ont de l'encre dans la ligne `y`.
        fn cols_in_row(&self, y: u32) -> Vec<u32> {
            (0..self.0.width).filter(|&x| self.at(x, y) > 0).collect()
        }
    }

    #[rstest]
    fn le_masque_a_la_taille_exacte_de_la_cellule(
        #[values('─', '│', '┼', '█', '░', '\u{E0B0}', '╭', '╳')] ch: char,
        #[values(ODD, EVEN, SCALED)] m: CellMetrics,
    ) {
        let g = Mask::of(ch, &m).0;
        assert_eq!((g.width, g.height), (m.width as u32, m.height as u32));
        assert_eq!((g.left, g.top), (0, m.baseline as i32));
        assert_eq!(g.data.len(), (g.width * g.height) as usize);
    }

    #[test]
    fn ce_qui_n_est_pas_dessine_par_nous() {
        assert!(!draws('a') && !draws('漢') && !draws('\u{E0A0}'));
        assert!(draws('─') && draws('▟') && draws('\u{E0BF}'));
        assert_eq!(mask('a', &EVEN), None);
    }

    #[rstest]
    fn le_trait_horizontal_couvre_la_largeur_a_la_ligne_mediane(
        #[values(ODD, EVEN, SCALED)] m: CellMetrics,
    ) {
        let g = Mask::of('─', &m);
        let rows = g.rows_in_col(0);
        assert_eq!(rows.len(), m.stroke as usize, "{rows:?}");
        for x in 0..g.0.width {
            assert_eq!(g.rows_in_col(x), rows, "colonne {x}");
            for &y in &rows {
                assert_eq!(g.at(x, y), 255);
            }
        }
        // Au milieu de la cellule.
        let mid = m.height / 2.0;
        assert!((rows[0] as f32 - mid).abs() <= m.stroke, "{rows:?}");
    }

    #[rstest]
    fn le_trait_vertical_couvre_toute_la_hauteur(#[values(ODD, EVEN, SCALED)] m: CellMetrics) {
        let g = Mask::of('│', &m);
        let cols = g.cols_in_row(0);
        assert_eq!(cols.len(), m.stroke as usize);
        for y in 0..g.0.height {
            assert_eq!(g.cols_in_row(y), cols, "ligne {y}");
        }
    }

    #[rstest]
    fn la_croix_a_les_deux_traits_aux_memes_pixels(#[values(ODD, EVEN, SCALED)] m: CellMetrics) {
        let cross = Mask::of('┼', &m);
        let h = Mask::of('─', &m);
        let v = Mask::of('│', &m);
        for y in 0..cross.0.height {
            for x in 0..cross.0.width {
                assert_eq!(cross.at(x, y), h.at(x, y).max(v.at(x, y)), "({x}, {y})");
            }
        }
    }

    #[rstest]
    fn le_trait_fin_est_a_la_meme_ligne_partout(#[values(ODD, EVEN, SCALED)] m: CellMetrics) {
        let reference = Mask::of('─', &m).rows_in_col(m.width as u32 - 1);
        for ch in ['┼', '├', '┌', '┬', '┴', '╶', '╭', '╰'] {
            let g = Mask::of(ch, &m);
            assert_eq!(
                g.rows_in_col(m.width as u32 - 1),
                reference,
                "{ch:?} au bord droit"
            );
        }
        let reference = Mask::of('│', &m).cols_in_row(m.height as u32 - 1);
        for ch in ['┼', '├', '┤', '┌', '┐', '┬', '╭', '╮'] {
            let g = Mask::of(ch, &m);
            assert_eq!(
                g.cols_in_row(m.height as u32 - 1),
                reference,
                "{ch:?} au bord bas"
            );
        }
    }

    #[rstest]
    fn le_gras_est_au_moins_deux_fois_le_fin(#[values(ODD, EVEN, SCALED)] m: CellMetrics) {
        let light = Mask::of('─', &m).rows_in_col(0).len();
        let heavy = Mask::of('━', &m).rows_in_col(0).len();
        assert!(heavy >= 2 * light, "{heavy} / {light}");
    }

    #[test]
    fn le_double_a_deux_traits_separes() {
        let g = Mask::of('═', &EVEN);
        let rows = g.rows_in_col(0);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert!(rows[1] > rows[0] + 1, "un vide entre les deux : {rows:?}");
    }

    #[rstest]
    fn le_bloc_plein_et_les_demi_blocs(#[values(ODD, EVEN, SCALED)] m: CellMetrics) {
        let full = Mask::of('█', &m);
        assert!(full.0.data.iter().all(|&a| a == 255));
        let upper = Mask::of('▀', &m);
        let lower = Mask::of('▄', &m);
        let (w, h) = (m.width as u32, m.height as u32);
        assert_eq!(upper.at(0, 0), 255);
        assert_eq!(upper.at(w - 1, h - 1), 0);
        // Les deux moitiés se complètent sans se chevaucher.
        for y in 0..h {
            for x in 0..w {
                assert_eq!(
                    u32::from(upper.at(x, y)) + u32::from(lower.at(x, y)),
                    255,
                    "({x}, {y})"
                );
            }
        }
        let left = Mask::of('▌', &m);
        let right = Mask::of('▐', &m);
        for y in 0..h {
            for x in 0..w {
                assert_eq!(u32::from(left.at(x, y)) + u32::from(right.at(x, y)), 255);
            }
        }
    }

    #[rstest]
    #[case('░', 64)]
    #[case('▒', 128)]
    #[case('▓', 191)]
    fn les_ombrages_sont_uniformes(#[case] ch: char, #[case] alpha: u8) {
        let g = Mask::of(ch, &EVEN);
        assert!(g.0.data.iter().all(|&a| a.abs_diff(alpha) <= 1), "{ch:?}");
    }

    #[rstest]
    fn le_triangle_powerline(#[values(ODD, EVEN, SCALED)] m: CellMetrics) {
        let g = Mask::of('\u{E0B0}', &m);
        let (w, h) = (m.width as u32, m.height as u32);
        assert_eq!(g.at(0, h / 2), 255, "plein à gauche au milieu");
        assert_eq!(g.at(w - 1, 0), 0, "vide en haut à droite");
        assert_eq!(g.at(w - 1, h - 1), 0, "vide en bas à droite");
        for y in 0..h {
            for x in 0..w {
                assert_eq!(g.at(x, y), g.at(x, h - 1 - y), "symétrie ({x}, {y})");
            }
        }
        // Le triangle vers la gauche est son miroir.
        let left = Mask::of('\u{E0B2}', &m);
        for y in 0..h {
            for x in 0..w {
                assert_eq!(g.at(x, y), left.at(w - 1 - x, y), "miroir ({x}, {y})");
            }
        }
    }

    #[rstest]
    fn les_demi_disques_et_les_bords_anticrenele(#[values(ODD, EVEN, SCALED)] m: CellMetrics) {
        let g = Mask::of('\u{E0B4}', &m);
        let (w, h) = (m.width as u32, m.height as u32);
        assert_eq!(g.at(0, h / 2), 255);
        assert_eq!(g.at(w - 1, 0), 0);
        // Des valeurs intermédiaires : le bord est lissé.
        assert!(g.0.data.iter().any(|&a| a > 0 && a < 255));
    }

    #[rstest]
    fn le_coin_arrondi_se_raccorde_aux_traits(#[values(ODD, EVEN, SCALED)] m: CellMetrics) {
        let corner = Mask::of('╭', &m);
        let (w, h) = (m.width as u32, m.height as u32);
        assert_eq!(corner.at(w - 1, h - 1), 0, "coin intérieur vide");
        assert_eq!(corner.at(0, 0), 0, "coin extérieur vide");
        let hline = Mask::of('─', &m);
        let vline = Mask::of('│', &m);
        // Mêmes lignes de pixels que ─ au bord droit, mêmes colonnes que │
        // au bord bas, à pleine opacité.
        assert_eq!(corner.rows_in_col(w - 1), hline.rows_in_col(w - 1));
        assert_eq!(corner.cols_in_row(h - 1), vline.cols_in_row(h - 1));
        for y in hline.rows_in_col(w - 1) {
            assert_eq!(corner.at(w - 1, y), 255);
        }
        // Rien sur les bords gauche et haut.
        assert!(corner.rows_in_col(0).is_empty());
        assert!(corner.cols_in_row(0).is_empty());
    }

    #[test]
    fn les_diagonales_vont_d_un_coin_a_l_autre() {
        let g = Mask::of('╱', &EVEN);
        let (w, h) = (EVEN.width as u32, EVEN.height as u32);
        assert!(g.at(0, h - 1) > 0 && g.at(w - 1, 0) > 0);
        assert_eq!(g.at(0, 0), 0);
        let x = Mask::of('╳', &EVEN);
        assert!(x.at(0, 0) > 0 && x.at(w - 1, h - 1) > 0 && x.at(0, h - 1) > 0);
    }

    #[test]
    fn chaque_caractere_de_la_plage_a_de_l_encre() {
        for code in (0x2500..=0x259F).chain(0xE0B0..=0xE0BF) {
            let ch = char::from_u32(code).expect("caractère");
            let g = Mask::of(ch, &EVEN);
            assert!(g.0.data.iter().any(|&a| a > 0), "{ch:?} U+{code:04X}");
        }
    }

    #[test]
    fn les_tirets_laissent_des_vides() {
        for ch in ['┄', '┈', '╌'] {
            let g = Mask::of(ch, &SCALED);
            let row = Mask::of('─', &SCALED).rows_in_col(0)[0];
            let gaps = (0..g.0.width).filter(|&x| g.at(x, row) == 0).count();
            assert!(gaps > 0, "{ch:?}");
        }
    }

    /// ╪ et ╫ : le trait simple traverse le double sans trou.
    #[rstest]
    fn le_trait_simple_traverse_le_double(#[values(ODD, EVEN, SCALED)] m: CellMetrics) {
        let cross = Mask::of('╪', &m);
        let cols = Mask::of('│', &m).cols_in_row(0);
        for y in 0..cross.0.height {
            for &x in &cols {
                assert_eq!(cross.at(x, y), 255, "╪ ({x}, {y})");
            }
        }
        let cross = Mask::of('╫', &m);
        let rows = Mask::of('─', &m).rows_in_col(0);
        for x in 0..cross.0.width {
            for &y in &rows {
                assert_eq!(cross.at(x, y), 255, "╫ ({x}, {y})");
            }
        }
    }
}
