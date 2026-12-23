//! GridBuffer : les lignes visibles d'une session, dans un type neutre que
//! la présentation dessine sans voir les types d'alacritty_terminal.

use std::ops::BitOr;

use domain::color::Rgb;
use domain::grid::GridSize;

/// La couleur d'une cellule, résolue par la présentation avec le thème.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellColor {
    /// L'avant-plan ou le fond du thème.
    #[default]
    Default,
    /// Une des 256 couleurs indexées (0 à 15 : celles du thème).
    Indexed(u8),
    Rgb(Rgb),
}

/// Les attributs d'une cellule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct CellFlags(u16);

impl CellFlags {
    pub const BOLD: Self = Self(1);
    pub const ITALIC: Self = Self(1 << 1);
    pub const UNDERLINE: Self = Self(1 << 2);
    pub const INVERSE: Self = Self(1 << 3);
    pub const DIM: Self = Self(1 << 4);
    pub const STRIKE: Self = Self(1 << 5);
    pub const HIDDEN: Self = Self(1 << 6);
    /// Le caractère occupe deux cellules (CJK, emoji) : celle-ci et la suivante.
    pub const WIDE: Self = Self(1 << 7);
    /// La moitié droite d'un caractère large : rien à dessiner.
    pub const WIDE_SPACER: Self = Self(1 << 8);
    /// Dans la sélection (posé par l'instantané).
    pub const SELECTED: Self = Self(1 << 9);

    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    pub fn remove(&mut self, other: Self) {
        self.0 &= !other.0;
    }
}

impl BitOr for CellFlags {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Une cellule de la grille.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: CellColor,
    pub bg: CellColor,
    pub flags: CellFlags,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: CellColor::Default,
            bg: CellColor::Default,
            flags: CellFlags::empty(),
        }
    }
}

/// La forme du curseur demandée par le programme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorShape {
    #[default]
    Block,
    Underline,
    Bar,
    /// Un contour de cellule, le glyphe visible dedans (fenêtre sans focus).
    HollowBlock,
}

/// Le curseur, en ligne et colonne de la grille visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub row: u16,
    pub col: u16,
    pub shape: CursorShape,
    /// Dessiné : ni caché (DECTCEM) ni hors de la vue.
    pub visible: bool,
    /// Le programme demande un curseur clignotant (DECSCUSR, mode 12).
    pub blinking: bool,
    /// `row` et `col` sont sa case dans la vue (même caché) : faux quand
    /// l'historique remonté le met hors de la vue. L'IME s'y place.
    pub in_view: bool,
}

impl Default for Cursor {
    fn default() -> Self {
        Self {
            row: 0,
            col: 0,
            shape: CursorShape::Block,
            visible: true,
            blinking: false,
            in_view: true,
        }
    }
}

/// Où en est la vue dans l'historique.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScrollState {
    /// Lignes de l'historique au-dessus de la vue (0 : en bas).
    pub offset: u32,
    /// Lignes de l'historique en tout.
    pub history: u32,
}

/// Les lignes visibles d'une session, ligne par ligne.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridBuffer {
    size: GridSize,
    cells: Vec<Cell>,
    pub cursor: Cursor,
    pub scroll: ScrollState,
}

impl GridBuffer {
    pub fn new(size: GridSize) -> Self {
        Self {
            size,
            cells: vec![Cell::default(); area(size)],
            cursor: Cursor::default(),
            scroll: ScrollState::default(),
        }
    }

    pub fn size(&self) -> GridSize {
        self.size
    }

    /// Change la taille et vide la grille (le prochain instantané la remplit).
    /// Garde l'allocation quand elle suffit.
    pub fn resize(&mut self, size: GridSize) {
        self.size = size;
        self.cells.clear();
        self.cells.resize(area(size), Cell::default());
        self.cursor = Cursor::default();
        self.scroll = ScrollState::default();
    }

    /// Vide la grille sans changer sa taille.
    pub fn clear(&mut self) {
        self.cells.fill(Cell::default());
        self.cursor = Cursor::default();
        self.scroll = ScrollState::default();
    }

    pub fn cell(&self, row: u16, col: u16) -> Option<&Cell> {
        self.index(row, col).and_then(|i| self.cells.get(i))
    }

    pub fn cell_mut(&mut self, row: u16, col: u16) -> Option<&mut Cell> {
        self.index(row, col).and_then(|i| self.cells.get_mut(i))
    }

    /// Les cellules de la ligne `row`.
    pub fn row(&self, row: u16) -> Option<&[Cell]> {
        if row >= self.size.rows {
            return None;
        }
        let cols = usize::from(self.size.cols);
        let start = usize::from(row) * cols;
        self.cells.get(start..start + cols)
    }

    /// Les cellules de la ligne `row`, à remplir d'un bloc (instantané).
    pub fn row_mut(&mut self, row: u16) -> Option<&mut [Cell]> {
        if row >= self.size.rows {
            return None;
        }
        let cols = usize::from(self.size.cols);
        let start = usize::from(row) * cols;
        self.cells.get_mut(start..start + cols)
    }

    /// Toutes les cellules, ligne après ligne.
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// Le texte de la ligne `row`, sans les blancs de fin ni la moitié droite
    /// des caractères larges (pour les tests et la copie).
    pub fn row_text(&self, row: u16) -> String {
        self.row(row)
            .map(|cells| {
                let text: String = cells
                    .iter()
                    .filter(|c| !c.flags.contains(CellFlags::WIDE_SPACER))
                    .map(|c| c.ch)
                    .collect();
                text.trim_end().to_string()
            })
            .unwrap_or_default()
    }

    fn index(&self, row: u16, col: u16) -> Option<usize> {
        (row < self.size.rows && col < self.size.cols)
            .then(|| usize::from(row) * usize::from(self.size.cols) + usize::from(col))
    }
}

fn area(size: GridSize) -> usize {
    usize::from(size.cols) * usize::from(size.rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::grid::GridSize;

    fn size(cols: u16, rows: u16) -> GridSize {
        GridSize { cols, rows }
    }

    fn write(grid: &mut GridBuffer, row: u16, text: &str) {
        for (col, ch) in text.chars().enumerate() {
            let col = u16::try_from(col).expect("colonne de test");
            grid.cell_mut(row, col).expect("cellule de test").ch = ch;
        }
    }

    #[test]
    fn une_grille_neuve_est_vide() {
        let grid = GridBuffer::new(size(4, 2));
        assert_eq!(grid.size(), size(4, 2));
        assert_eq!(grid.row(0), Some(&[Cell::default(); 4][..]));
        assert_eq!(grid.row_text(1), "");
        assert_eq!(grid.cursor, Cursor::default());
    }

    #[test]
    fn on_lit_ce_qu_on_ecrit() {
        let mut grid = GridBuffer::new(size(10, 3));
        write(&mut grid, 1, "licorne");
        assert_eq!(grid.row_text(1), "licorne");
        assert_eq!(grid.cell(1, 0).map(|c| c.ch), Some('l'));
    }

    #[test]
    fn hors_de_la_grille_il_n_y_a_rien() {
        let mut grid = GridBuffer::new(size(4, 2));
        assert_eq!(grid.cell(2, 0), None);
        assert_eq!(grid.cell(0, 4), None);
        assert!(grid.cell_mut(0, 4).is_none());
        assert_eq!(grid.row(2), None);
        assert_eq!(grid.row_text(2), "");
    }

    #[test]
    fn redimensionner_vide_la_grille() {
        let mut grid = GridBuffer::new(size(4, 2));
        write(&mut grid, 0, "abcd");
        grid.cursor.col = 3;
        grid.resize(size(6, 3));
        assert_eq!(grid.size(), size(6, 3));
        assert_eq!(grid.row_text(0), "");
        assert_eq!(grid.row(2).map(<[Cell]>::len), Some(6));
        assert_eq!(grid.cursor, Cursor::default());
    }

    #[test]
    fn vider_garde_la_taille() {
        let mut grid = GridBuffer::new(size(4, 2));
        write(&mut grid, 0, "abcd");
        grid.clear();
        assert_eq!(grid.size(), size(4, 2));
        assert_eq!(grid.row_text(0), "");
    }

    #[test]
    fn le_texte_d_une_ligne_saute_la_moitie_droite_des_caracteres_larges() {
        let mut grid = GridBuffer::new(size(6, 1));
        write(&mut grid, 0, "a漢 b");
        if let Some(cell) = grid.cell_mut(0, 1) {
            cell.flags.insert(CellFlags::WIDE);
        }
        if let Some(cell) = grid.cell_mut(0, 2) {
            cell.flags.insert(CellFlags::WIDE_SPACER);
        }
        assert_eq!(grid.row_text(0), "a漢b");
    }

    #[test]
    fn un_curseur_par_defaut_est_visible_et_ne_clignote_pas() {
        let cursor = Cursor::default();
        assert!(cursor.visible);
        assert!(!cursor.blinking);
    }

    #[test]
    fn une_ligne_se_modifie_d_un_bloc() {
        let mut grid = GridBuffer::new(size(3, 2));
        let row = grid.row_mut(1).expect("ligne de test");
        assert_eq!(row.len(), 3);
        row[0].ch = 'a';
        row[2].ch = 'c';
        assert_eq!(grid.row_text(1), "a c");
        assert_eq!(grid.row_text(0), "");
        assert!(grid.row_mut(2).is_none());
    }

    #[test]
    fn toutes_les_cellules_ligne_apres_ligne() {
        let mut grid = GridBuffer::new(size(2, 2));
        write(&mut grid, 1, "xy");
        let chars: String = grid.cells().iter().map(|c| c.ch).collect();
        assert_eq!(chars, "  xy");
    }

    #[test]
    fn les_attributs_se_combinent() {
        let mut flags = CellFlags::BOLD | CellFlags::UNDERLINE;
        assert!(flags.contains(CellFlags::BOLD));
        assert!(flags.contains(CellFlags::BOLD | CellFlags::UNDERLINE));
        assert!(!flags.contains(CellFlags::ITALIC));
        flags.remove(CellFlags::BOLD);
        assert!(!flags.contains(CellFlags::BOLD));
        assert_eq!(CellFlags::default(), CellFlags::empty());
    }

    #[test]
    fn la_selection_a_son_propre_bit() {
        let all = [
            CellFlags::BOLD,
            CellFlags::ITALIC,
            CellFlags::UNDERLINE,
            CellFlags::INVERSE,
            CellFlags::DIM,
            CellFlags::STRIKE,
            CellFlags::HIDDEN,
            CellFlags::WIDE,
            CellFlags::WIDE_SPACER,
        ];
        for flag in all {
            assert!(!flag.contains(CellFlags::SELECTED));
        }
        assert_eq!(CellFlags::SELECTED, CellFlags(1 << 9));
    }

    #[test]
    fn une_grille_neuve_est_en_bas_sans_historique() {
        let mut grid = GridBuffer::new(size(4, 2));
        assert_eq!(grid.scroll, ScrollState::default());
        grid.scroll = ScrollState {
            offset: 3,
            history: 9,
        };
        grid.clear();
        assert_eq!(grid.scroll, ScrollState::default());
    }
}
