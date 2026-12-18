//! La vue d'un terminal : défilement dans l'historique et sélection.

/// Déplacement de la vue dans l'historique. `Lines(n)` : n > 0 remonte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    Lines(i32),
    PageUp,
    PageDown,
    Top,
    Bottom,
}

/// La moitié d'une cellule visée par le pointeur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    #[default]
    Left,
    Right,
}

/// Une cellule de la vue (ligne 0 = haut de la vue, pas de l'historique)
/// et la moitié de la cellule visée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ViewPoint {
    pub row: u16,
    pub col: u16,
    pub side: Side,
}

/// La forme d'une sélection : simple (clic et tirer), mot (double-clic),
/// ligne (triple-clic), bloc (Alt).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectKind {
    #[default]
    Simple,
    Word,
    Line,
    Block,
}

/// Ce qu'on fait de la sélection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectOp {
    Start { at: ViewPoint, kind: SelectKind },
    Extend(ViewPoint),
    Clear,
}
