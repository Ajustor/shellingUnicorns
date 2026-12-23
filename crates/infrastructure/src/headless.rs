//! Un terminal sans PTY ni fil, nourri à la main : l'analyse et la copie
//! d'écran de [`crate::local_session`], seules (bancs d'essai de la
//! grille). Les types d'alacritty restent à l'intérieur.

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use alacritty_terminal::Term;
use application::grid::GridBuffer;
use domain::cursor::CursorStyle;
use domain::grid::GridSize;

use crate::term_grid::{snapshot, term_config, TermDims};

/// Un `Term` d'alacritty et son analyseur, sans processus.
pub struct HeadlessTerm {
    term: Term<VoidListener>,
    parser: Processor<StdSyncHandler>,
}

impl HeadlessTerm {
    /// Un terminal de `size` cellules et `scrollback` lignes d'historique.
    pub fn new(size: GridSize, scrollback: usize) -> Self {
        Self {
            term: Term::new(
                term_config(scrollback, CursorStyle::Block, false),
                &TermDims::of(size),
                VoidListener,
            ),
            parser: Processor::new(),
        }
    }

    /// Analyse `bytes` comme s'ils venaient du programme.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.term, bytes);
    }

    /// Copie l'écran dans `grid`, comme chaque image.
    pub fn snapshot_into(&self, grid: &mut GridBuffer) {
        snapshot(&self.term, grid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nourri_puis_copie() {
        let size = GridSize { cols: 20, rows: 3 };
        let mut term = HeadlessTerm::new(size, 100);
        term.feed(b"licorne\r\n\x1b[31mrouge\x1b[0m");
        let mut grid = GridBuffer::new(GridSize::MIN);
        term.snapshot_into(&mut grid);
        assert_eq!(grid.size(), size);
        assert!(grid.row_text(0).starts_with("licorne"));
        assert!(grid.row_text(1).starts_with("rouge"));
    }
}
