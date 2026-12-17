//! L'interface egui de la fenêtre : barre de titre unicorns-ui, zone
//! centrale (la grille du terminal au jalon 3) et bords de redimensionnement.

use domain::grid::{CellSize, GridSize};
use egui::RichText;
use unicorns_ui::title_bar::TitleBar;
use unicorns_ui::Palette;

/// Hauteur de la barre de titre, en points.
const TITLE_BAR_HEIGHT: f32 = 36.0;

/// Taille d'une cellule de la police par défaut, en points. Provisoire : au
/// jalon 3, elle viendra de la police chargée.
const CELL: CellSize = CellSize {
    width: 9.0,
    height: 18.0,
};

/// Dessine une image de l'interface.
pub fn ui(ui: &mut egui::Ui) {
    let p = Palette::of(ui);
    egui::Panel::top("title bar")
        .frame(egui::Frame::NONE)
        .exact_size(TITLE_BAR_HEIGHT)
        .show_separator_line(false)
        .show(ui, |ui| {
            TitleBar::new(&p).height(TITLE_BAR_HEIGHT).show(ui, |ui| {
                ui.label(RichText::new("shellingUnicorns").strong())
            });
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ui, |ui| {
            let available = ui.available_size();
            let grid = GridSize::fit(available.x, available.y, CELL);
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new(format!("{} × {}", grid.cols, grid.rows)).weak());
            });
        });
    // En dernier : les bords passent au-dessus du reste de l'interface.
    unicorns_ui::window::resize_edges(ui.ctx());
}
