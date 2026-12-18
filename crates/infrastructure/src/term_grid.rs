//! Copie des lignes visibles d'un `Term` d'alacritty dans un `GridBuffer`.
//! Les types d'alacritty ne sortent pas de ce module et de `local_session`.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{point_to_viewport, TermMode};
use alacritty_terminal::vte::ansi::{Color, CursorShape as AlacShape, NamedColor};
use alacritty_terminal::Term;
use application::grid::{Cell, CellColor, CellFlags, CursorShape, GridBuffer};
use domain::color::Rgb;
use domain::grid::GridSize;
use domain::vt::TermModes;

/// La taille d'un terminal, en cellules, pour alacritty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TermDims {
    pub cols: usize,
    pub rows: usize,
}

impl TermDims {
    pub fn of(size: GridSize) -> Self {
        Self {
            cols: usize::from(size.cols.max(1)),
            rows: usize::from(size.rows.max(1)),
        }
    }
}

impl Dimensions for TermDims {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

fn clamp(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX).max(1)
}

/// La couleur symbolique, et si elle demande l'atténuation (`Dim*`).
fn map_color(color: Color) -> (CellColor, bool) {
    match color {
        Color::Spec(rgb) => (
            CellColor::Rgb(Rgb {
                r: rgb.r,
                g: rgb.g,
                b: rgb.b,
            }),
            false,
        ),
        Color::Indexed(i) => (CellColor::Indexed(i), false),
        Color::Named(named) => match named {
            NamedColor::Foreground
            | NamedColor::Background
            | NamedColor::Cursor
            | NamedColor::BrightForeground => (CellColor::Default, false),
            NamedColor::DimForeground => (CellColor::Default, true),
            NamedColor::DimBlack => (CellColor::Indexed(0), true),
            NamedColor::DimRed => (CellColor::Indexed(1), true),
            NamedColor::DimGreen => (CellColor::Indexed(2), true),
            NamedColor::DimYellow => (CellColor::Indexed(3), true),
            NamedColor::DimBlue => (CellColor::Indexed(4), true),
            NamedColor::DimMagenta => (CellColor::Indexed(5), true),
            NamedColor::DimCyan => (CellColor::Indexed(6), true),
            NamedColor::DimWhite => (CellColor::Indexed(7), true),
            // Black (0) … BrightWhite (15).
            other => (
                CellColor::Indexed(u8::try_from(other as usize).unwrap_or(7)),
                false,
            ),
        },
    }
}

fn map_flags(flags: Flags) -> CellFlags {
    let pairs = [
        (Flags::BOLD, CellFlags::BOLD),
        (Flags::ITALIC, CellFlags::ITALIC),
        (Flags::ALL_UNDERLINES, CellFlags::UNDERLINE),
        (Flags::INVERSE, CellFlags::INVERSE),
        (Flags::DIM, CellFlags::DIM),
        (Flags::STRIKEOUT, CellFlags::STRIKE),
        (Flags::HIDDEN, CellFlags::HIDDEN),
        (Flags::WIDE_CHAR, CellFlags::WIDE),
        // Pas `LEADING_WIDE_CHAR_SPACER` : c'est la case vide laissée en fin
        // de ligne quand un caractère large passe à la ligne suivante, pas
        // la moitié droite d'un caractère large.
        (Flags::WIDE_CHAR_SPACER, CellFlags::WIDE_SPACER),
    ];
    let mut out = CellFlags::empty();
    for (theirs, ours) in pairs {
        if flags.intersects(theirs) {
            out.insert(ours);
        }
    }
    out
}

/// Les modes qui changent l'encodage des touches.
pub(crate) fn modes<L>(term: &Term<L>) -> TermModes {
    TermModes {
        app_cursor: term.mode().contains(TermMode::APP_CURSOR),
        ..TermModes::OFF
    }
}

/// Copie les lignes visibles et le curseur de `term` dans `grid`.
/// À appeler sous le verrou du `Term` : ne fait que copier.
pub(crate) fn snapshot<L: EventListener>(term: &Term<L>, grid: &mut GridBuffer) {
    let size = GridSize {
        cols: clamp(term.columns()),
        rows: clamp(term.screen_lines()),
    };
    if grid.size() == size {
        grid.clear();
    } else {
        grid.resize(size);
    }
    let blinking = term.cursor_style().blinking;
    let content = term.renderable_content();
    let offset = content.display_offset;
    for indexed in content.display_iter {
        let Some(point) = point_to_viewport(offset, indexed.point) else {
            continue;
        };
        let (Ok(row), Ok(col)) = (u16::try_from(point.line), u16::try_from(point.column.0)) else {
            continue;
        };
        if let Some(cell) = grid.cell_mut(row, col) {
            let (fg, dim) = map_color(indexed.cell.fg);
            let (bg, _) = map_color(indexed.cell.bg);
            let mut flags = map_flags(indexed.cell.flags);
            if dim {
                flags.insert(CellFlags::DIM);
            }
            *cell = Cell {
                ch: indexed.cell.c,
                fg,
                bg,
                flags,
            };
        }
    }
    let cursor = content.cursor;
    grid.cursor.blinking = blinking;
    grid.cursor.shape = match cursor.shape {
        AlacShape::Underline => CursorShape::Underline,
        AlacShape::Beam => CursorShape::Bar,
        AlacShape::Block | AlacShape::HollowBlock | AlacShape::Hidden => CursorShape::Block,
    };
    // Hors de la vue (historique remonté), le curseur n'est pas dessiné.
    let on_screen = point_to_viewport(offset, cursor.point)
        .filter(|_| cursor.shape != AlacShape::Hidden)
        .and_then(|point| {
            let row = u16::try_from(point.line).ok()?;
            let col = u16::try_from(point.column.0).ok()?;
            (row < size.rows && col < size.cols).then_some((row, col))
        });
    match on_screen {
        Some((row, col)) => {
            grid.cursor.row = row;
            grid.cursor.col = col;
            grid.cursor.visible = true;
        }
        None => grid.cursor.visible = false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::grid::Scroll;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
    use application::grid::{CellColor, CellFlags, CursorShape};
    use domain::color::Rgb;

    fn term(cols: usize, rows: usize, bytes: &[u8]) -> Term<VoidListener> {
        let mut term = Term::new(Config::default(), &TermDims { cols, rows }, VoidListener);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut term, bytes);
        term
    }

    fn grid_of(term: &Term<VoidListener>) -> GridBuffer {
        let mut grid = GridBuffer::new(GridSize { cols: 1, rows: 1 });
        snapshot(term, &mut grid);
        grid
    }

    #[test]
    fn le_texte_arrive_dans_la_grille() {
        let grid = grid_of(&term(20, 3, b"bonjour\r\nlicorne"));
        assert_eq!(grid.size(), GridSize { cols: 20, rows: 3 });
        assert_eq!(grid.row_text(0), "bonjour");
        assert_eq!(grid.row_text(1), "licorne");
        assert_eq!((grid.cursor.row, grid.cursor.col), (1, 7));
        assert!(grid.cursor.visible);
    }

    #[test]
    fn les_couleurs_sont_symboliques() {
        let grid = grid_of(&term(
            20,
            1,
            b"\x1b[31;44ma\x1b[0mb\x1b[38;5;200mc\x1b[38;2;1;2;3md",
        ));
        let cell = |col| *grid.cell(0, col).expect("cellule");
        assert_eq!(cell(0).fg, CellColor::Indexed(1));
        assert_eq!(cell(0).bg, CellColor::Indexed(4));
        assert_eq!(cell(1).fg, CellColor::Default);
        assert_eq!(cell(1).bg, CellColor::Default);
        assert_eq!(cell(2).fg, CellColor::Indexed(200));
        assert_eq!(cell(3).fg, CellColor::Rgb(Rgb { r: 1, g: 2, b: 3 }));
    }

    #[test]
    fn les_attributs_suivent() {
        let grid = grid_of(&term(10, 1, b"\x1b[1;3;4;7;9ma\x1b[0m\x1b[2mb"));
        let a = grid.cell(0, 0).expect("cellule").flags;
        for flag in [
            CellFlags::BOLD,
            CellFlags::ITALIC,
            CellFlags::UNDERLINE,
            CellFlags::INVERSE,
            CellFlags::STRIKE,
        ] {
            assert!(a.contains(flag));
        }
        assert!(grid
            .cell(0, 1)
            .expect("cellule")
            .flags
            .contains(CellFlags::DIM));
    }

    #[test]
    fn un_caractere_large_occupe_deux_cellules() {
        let grid = grid_of(&term(10, 1, "a漢b".as_bytes()));
        assert!(grid
            .cell(0, 1)
            .expect("cellule")
            .flags
            .contains(CellFlags::WIDE));
        assert!(grid
            .cell(0, 2)
            .expect("cellule")
            .flags
            .contains(CellFlags::WIDE_SPACER));
        assert_eq!(grid.row_text(0), "a漢b");
    }

    #[test]
    fn la_forme_du_curseur_et_son_clignotement() {
        let grid = grid_of(&term(10, 1, b"\x1b[5 q"));
        assert_eq!(grid.cursor.shape, CursorShape::Bar);
        assert!(grid.cursor.blinking);
        let grid = grid_of(&term(10, 1, b"\x1b[?25l"));
        assert!(!grid.cursor.visible);
    }

    #[test]
    fn le_curseur_hors_de_la_vue_est_cache() {
        let mut t = term(10, 3, b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7");
        assert!(grid_of(&t).cursor.visible);
        t.scroll_display(Scroll::Delta(3));
        let grid = grid_of(&t);
        assert_eq!(grid.row_text(0), "2");
        assert!(!grid.cursor.visible);
    }

    #[test]
    fn la_case_vide_avant_un_caractere_large_renvoye_a_la_ligne_n_est_pas_une_moitie() {
        let grid = grid_of(&term(4, 2, "abc漢".as_bytes()));
        let end = grid.cell(0, 3).expect("cellule").flags;
        assert!(!end.contains(CellFlags::WIDE_SPACER));
        assert!(!end.contains(CellFlags::WIDE));
        assert!(grid
            .cell(1, 0)
            .expect("cellule")
            .flags
            .contains(CellFlags::WIDE));
        assert_eq!(grid.row_text(1), "漢");
    }

    #[test]
    fn la_grille_suit_la_taille_du_terminal() {
        let mut t = term(10, 2, b"x");
        let mut grid = grid_of(&t);
        t.resize(TermDims { cols: 30, rows: 5 });
        snapshot(&t, &mut grid);
        assert_eq!(grid.size(), GridSize { cols: 30, rows: 5 });
        assert_eq!(grid.row_text(0), "x");
    }

    #[test]
    fn le_mode_curseur_application_se_lit() {
        assert!(!modes(&term(10, 1, b"")).app_cursor);
        assert!(modes(&term(10, 1, b"\x1b[?1h")).app_cursor);
    }
}
