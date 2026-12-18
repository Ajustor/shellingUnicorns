//! L'interface egui de la fenêtre : barre de titre unicorns-ui, zone
//! centrale (transparente : la grille du terminal est dessinée dessous par
//! notre pipeline) et bords de redimensionnement.

use egui::RichText;
use unicorns_ui::title_bar::TitleBar;
use unicorns_ui::Palette;

/// Hauteur de la barre de titre, en points.
const TITLE_BAR_HEIGHT: f32 = 36.0;

/// Dessine une image de l'interface et rend le rectangle de la zone de la
/// grille, en points.
pub fn ui(ui: &mut egui::Ui) -> egui::Rect {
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
    let grid = egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| ui.max_rect())
        .inner;
    // En dernier : les bords passent au-dessus du reste de l'interface.
    unicorns_ui::window::resize_edges(ui.ctx());
    grid
}
