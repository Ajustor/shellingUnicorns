//! Taille de la grille de texte : combien de cellules tiennent dans une surface.

/// Taille d'une cellule de texte, dans l'unité de la surface (points ou pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellSize {
    pub width: f32,
    pub height: f32,
}

/// Nombre de colonnes et de lignes de la grille, toujours au moins 1 × 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridSize {
    pub cols: u16,
    pub rows: u16,
}

impl GridSize {
    /// La plus petite grille : une cellule.
    pub const MIN: Self = Self { cols: 1, rows: 1 };

    /// Les cellules entières qui tiennent dans `width` × `height`, arrondies
    /// vers le bas, au moins 1 et au plus `u16::MAX` par axe. Une entrée
    /// invalide (négative, nulle, NaN, infinie) compte pour 1.
    pub fn fit(width: f32, height: f32, cell: CellSize) -> Self {
        Self {
            cols: count(width, cell.width),
            rows: count(height, cell.height),
        }
    }
}

/// Combien de `size` entiers tiennent dans `available`, entre 1 et `u16::MAX`.
fn count(available: f32, size: f32) -> u16 {
    if !available.is_finite() || !size.is_finite() || size <= 0.0 {
        return 1;
    }
    let n = (available / size).floor();
    if n < 1.0 {
        1
    } else if n >= f32::from(u16::MAX) {
        u16::MAX
    } else {
        // 1 <= n < u16::MAX : la conversion est exacte.
        n as u16
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    const CELL: CellSize = CellSize {
        width: 9.0,
        height: 18.0,
    };

    #[rstest]
    #[case::exact(720.0, 432.0, 80, 24)]
    #[case::arrondi_vers_le_bas(725.0, 449.9, 80, 24)]
    #[case::une_cellule(9.0, 18.0, 1, 1)]
    #[case::plus_petit_qu_une_cellule(5.0, 5.0, 1, 1)]
    #[case::surface_vide(0.0, 0.0, 1, 1)]
    #[case::surface_negative(-100.0, -50.0, 1, 1)]
    #[case::nan(f32::NAN, f32::NAN, 1, 1)]
    #[case::infini(f32::INFINITY, f32::INFINITY, 1, 1)]
    #[case::plafond(1.0e9, 1.0e9, u16::MAX, u16::MAX)]
    #[case::juste_sous_le_plafond(65534.0 * 9.0, 18.0, 65534, 1)]
    #[case::pile_au_plafond(65535.0 * 9.0, 18.0, u16::MAX, 1)]
    fn fit_compte_les_cellules_entieres(
        #[case] width: f32,
        #[case] height: f32,
        #[case] cols: u16,
        #[case] rows: u16,
    ) {
        assert_eq!(GridSize::fit(width, height, CELL), GridSize { cols, rows });
    }

    #[rstest]
    #[case::largeur_nulle(CellSize { width: 0.0, height: 18.0 }, GridSize { cols: 1, rows: 24 })]
    #[case::hauteur_negative(CellSize { width: 9.0, height: -1.0 }, GridSize { cols: 80, rows: 1 })]
    #[case::nan(CellSize { width: f32::NAN, height: f32::NAN }, GridSize::MIN)]
    fn une_cellule_invalide_donne_1_sur_l_axe_concerne(
        #[case] cell: CellSize,
        #[case] expected: GridSize,
    ) {
        assert_eq!(GridSize::fit(720.0, 432.0, cell), expected);
    }

    #[test]
    fn un_quotient_qui_deborde_est_plafonne() {
        let cell = CellSize {
            width: 1.0e-30,
            height: 18.0,
        };
        assert_eq!(
            GridSize::fit(1.0e30, 18.0, cell),
            GridSize {
                cols: u16::MAX,
                rows: 1
            }
        );
    }
}
