//! Couleurs symboliques des cellules → couleurs à dessiner, avec le thème.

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
/// Les couleurs du thème sont prises telles quelles : la surface n'est pas
/// sRGB.
#[derive(Debug, Clone, PartialEq)]
pub struct TermPalette {
    indexed: [[f32; 4]; 256],
    foreground: [f32; 4],
    background: [f32; 4],
    cursor: [f32; 4],
    selection: [f32; 4],
}

fn rgba(c: Rgb) -> [f32; 4] {
    [
        f32::from(c.r) / 255.0,
        f32::from(c.g) / 255.0,
        f32::from(c.b) / 255.0,
        1.0,
    ]
}

/// `a` à `t`, `b` à `1 − t` (opaque).
fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] * t + b[0] * (1.0 - t),
        a[1] * t + b[1] * (1.0 - t),
        a[2] * t + b[2] * (1.0 - t),
        1.0,
    ]
}

/// La couleur indexée `i` hors du thème (16 à 255) : cube 6×6×6 puis gris.
fn xterm(i: usize) -> Rgb {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    if i < 232 {
        let n = i - 16;
        Rgb {
            r: LEVELS[n / 36],
            g: LEVELS[(n / 6) % 6],
            b: LEVELS[n % 6],
        }
    } else {
        let level = u8::try_from(8 + 10 * (i - 232)).unwrap_or(u8::MAX);
        Rgb {
            r: level,
            g: level,
            b: level,
        }
    }
}

impl TermPalette {
    pub fn new(theme: &Theme) -> Self {
        let mut indexed = [[0.0; 4]; 256];
        for (i, slot) in indexed.iter_mut().enumerate() {
            *slot = rgba(theme.ansi.get(i).copied().unwrap_or_else(|| xterm(i)));
        }
        Self {
            indexed,
            foreground: rgba(theme.foreground),
            background: rgba(theme.background),
            cursor: rgba(theme.cursor),
            selection: rgba(theme.selection),
        }
    }

    pub fn background(&self) -> [f32; 4] {
        self.background
    }

    pub fn cursor(&self) -> [f32; 4] {
        self.cursor
    }

    /// Le fond des cellules sélectionnées.
    pub fn selection(&self) -> [f32; 4] {
        self.selection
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
            let bg =
                (cell.bg != CellColor::Default).then(|| self.resolve(cell.bg, Layer::Background));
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

#[cfg(test)]
mod tests {
    use super::*;
    use application::grid::{Cell, CellFlags};
    use domain::color::Rgb;
    use domain::theme::Theme;
    use rstest::rstest;

    fn rgba(hex: u32) -> [f32; 4] {
        let c = Rgb::hex(hex);
        [
            f32::from(c.r) / 255.0,
            f32::from(c.g) / 255.0,
            f32::from(c.b) / 255.0,
            1.0,
        ]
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
        assert_eq!(
            p.resolve(CellColor::Default, Layer::Foreground),
            rgba(0xece7ff)
        );
        assert_eq!(
            p.resolve(CellColor::Default, Layer::Background),
            p.background()
        );
        assert_eq!(
            p.background(),
            rgba(
                u32::from(t.background.r) << 16
                    | u32::from(t.background.g) << 8
                    | u32::from(t.background.b)
            )
        );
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

    #[test]
    fn la_selection_prend_la_couleur_du_theme() {
        assert_eq!(palette().selection(), rgba(0x3a2c63));
    }
}
