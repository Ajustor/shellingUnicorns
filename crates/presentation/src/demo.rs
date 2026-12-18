//! Une grille de démonstration du rendu, en attendant le vrai shell
//! (retirée au jalon 3c).

use application::grid::{CellColor, CellFlags, CursorShape, GridBuffer};
use domain::color::Rgb;
use domain::grid::GridSize;

/// Une grille de `size` qui montre chaque rendu : gras, 16 couleurs,
/// 256 couleurs, vraies couleurs, attributs, caractères larges, cadres,
/// symboles Powerline et curseur. Tronquée à la taille.
pub fn grid(size: GridSize) -> GridBuffer {
    let mut g = GridBuffer::new(size);
    put(
        &mut g,
        0,
        0,
        "shellingUnicorns — démonstration du rendu",
        CellFlags::BOLD,
        CellColor::Default,
    );
    for i in 0..16_u8 {
        let col = u16::from(i) * 2;
        put(
            &mut g,
            1,
            col,
            "  ",
            CellFlags::empty(),
            CellColor::Indexed(i),
        );
    }
    for i in 16..=255_u8 {
        put(
            &mut g,
            2,
            u16::from(i - 16),
            " ",
            CellFlags::empty(),
            CellColor::Indexed(i),
        );
    }
    let cols = size.cols;
    for col in 0..cols {
        let t = u32::from(col) * 255 / u32::from(cols.max(1));
        let level = |n: u32| u8::try_from(n.min(255)).unwrap_or(u8::MAX);
        let color = Rgb {
            r: level(t),
            g: level(255 - t),
            b: level(128 + t / 2),
        };
        put(
            &mut g,
            3,
            col,
            " ",
            CellFlags::empty(),
            CellColor::Rgb(color),
        );
    }
    let mut col = 0;
    for (word, flags) in [
        ("gras", CellFlags::BOLD),
        ("italique", CellFlags::ITALIC),
        ("souligné", CellFlags::UNDERLINE),
        ("barré", CellFlags::STRIKE),
        ("inverse", CellFlags::INVERSE),
        ("atténué", CellFlags::DIM),
    ] {
        col = put(&mut g, 4, col, word, flags, CellColor::Default);
        col = put(&mut g, 4, col, " ", CellFlags::empty(), CellColor::Default);
    }
    let mut col = 0;
    for ch in "漢字 カナ".chars() {
        col = if ch == ' ' {
            col + 1
        } else {
            put_wide(&mut g, 5, col, ch)
        };
    }
    put(
        &mut g,
        6,
        0,
        "┌──┬──┐ │▌▐│ █▓▒░",
        CellFlags::empty(),
        CellColor::Default,
    );
    for (col, ch, fg, bg) in [
        (0, '\u{E0A0}', CellColor::Indexed(0), CellColor::Indexed(5)),
        (1, ' ', CellColor::Default, CellColor::Indexed(5)),
        (2, '\u{E0B0}', CellColor::Indexed(5), CellColor::Indexed(4)),
        (3, '\u{E0B1}', CellColor::Indexed(0), CellColor::Indexed(4)),
        (4, '\u{E0B2}', CellColor::Indexed(6), CellColor::Indexed(4)),
        (5, '\u{E0B3}', CellColor::Indexed(0), CellColor::Indexed(6)),
    ] {
        if let Some(cell) = g.cell_mut(7, col) {
            cell.ch = ch;
            cell.fg = fg;
            cell.bg = bg;
        }
    }
    g.cursor.row = 9;
    g.cursor.col = 2;
    g.cursor.shape = CursorShape::Block;
    g.cursor.visible = g.cell(9, 2).is_some();
    g
}

/// Écrit `text` à partir de (`row`, `col`), une cellule par caractère, et
/// rend la colonne suivante. Ce qui dépasse est perdu.
fn put(g: &mut GridBuffer, row: u16, col: u16, text: &str, flags: CellFlags, bg: CellColor) -> u16 {
    let mut col = col;
    for ch in text.chars() {
        if let Some(cell) = g.cell_mut(row, col) {
            cell.ch = ch;
            cell.flags = flags;
            cell.bg = bg;
        }
        col = col.saturating_add(1);
    }
    col
}

/// Écrit un caractère large sur deux cellules, s'il tient, et rend la
/// colonne suivante.
fn put_wide(g: &mut GridBuffer, row: u16, col: u16, ch: char) -> u16 {
    if g.cell(row, col.saturating_add(1)).is_none() {
        return col.saturating_add(2);
    }
    if let Some(cell) = g.cell_mut(row, col) {
        cell.ch = ch;
        cell.flags = CellFlags::WIDE;
    }
    if let Some(cell) = g.cell_mut(row, col + 1) {
        cell.ch = ' ';
        cell.flags = CellFlags::WIDE_SPACER;
    }
    col.saturating_add(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::grid::{CellFlags, CursorShape};

    #[test]
    fn la_grille_a_la_taille_demandee_et_montre_chaque_rendu() {
        let g = grid(GridSize { cols: 80, rows: 24 });
        assert_eq!(g.size(), GridSize { cols: 80, rows: 24 });
        assert_eq!(g.row_text(0), "shellingUnicorns — démonstration du rendu");
        assert!(g
            .cell(0, 0)
            .is_some_and(|c| c.flags.contains(CellFlags::BOLD)));
        assert_eq!(g.cell(1, 0).map(|c| c.bg), Some(CellColor::Indexed(0)));
        assert_eq!(g.cell(1, 31).map(|c| c.bg), Some(CellColor::Indexed(15)));
        assert_eq!(g.cell(2, 0).map(|c| c.bg), Some(CellColor::Indexed(16)));
        assert!(g
            .cell(3, 0)
            .is_some_and(|c| matches!(c.bg, CellColor::Rgb(_))));
        assert_eq!(
            g.row_text(4),
            "gras italique souligné barré inverse atténué"
        );
        assert!(g
            .cell(4, 5)
            .is_some_and(|c| c.flags.contains(CellFlags::ITALIC)));
        assert_eq!(g.row_text(5), "漢字 カナ");
        assert!(g
            .cell(5, 0)
            .is_some_and(|c| c.flags.contains(CellFlags::WIDE)));
        assert!(g
            .cell(5, 1)
            .is_some_and(|c| c.flags.contains(CellFlags::WIDE_SPACER)));
        assert_eq!(g.row_text(6), "┌──┬──┐ │▌▐│ █▓▒░");
        assert_eq!(g.row_text(7), "\u{E0A0} \u{E0B0}\u{E0B1}\u{E0B2}\u{E0B3}");
        assert!((0..10).any(|col| g.cell(7, col).is_some_and(|c| c.bg != CellColor::Default)));
        assert!(g.cursor.visible);
        assert_eq!(
            (g.cursor.row, g.cursor.col, g.cursor.shape),
            (9, 2, CursorShape::Block)
        );
    }

    #[test]
    fn une_grille_trop_petite_est_tronquee_sans_paniquer() {
        let g = grid(GridSize { cols: 1, rows: 1 });
        assert_eq!(g.size(), GridSize { cols: 1, rows: 1 });
        assert_eq!(g.row_text(0), "s");
        assert!(!g.cursor.visible, "le curseur est hors de la grille");
        let g = grid(GridSize { cols: 20, rows: 8 });
        assert_eq!(g.row_text(0), "shellingUnicorns — d");
    }
}
