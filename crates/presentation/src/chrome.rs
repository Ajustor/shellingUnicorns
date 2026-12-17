//! L'interface egui de la fenêtre : barre de titre unicorns-ui, zone
//! centrale (la grille du terminal au jalon 3) et bords de redimensionnement.

use domain::grid::{CellSize, GridSize};
use egui::{CursorIcon, Rect, ResizeDirection, RichText, Sense, ViewportCommand};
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

/// Épaisseur des bords qui redimensionnent la fenêtre sans cadre, en points.
const RESIZE_BORDER: f32 = 5.0;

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
    resize_borders(ui);
}

/// Zones invisibles le long des bords et des coins : glisser l'une d'elles
/// redimensionne la fenêtre (winit, via egui-winit). Rien quand la fenêtre
/// est agrandie.
fn resize_borders(ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let r = ctx.content_rect();
    let b = RESIZE_BORDER;
    let zones = [
        (
            Rect::from_min_max(r.left_top(), r.left_top() + egui::vec2(b, b)),
            ResizeDirection::NorthWest,
            CursorIcon::ResizeNorthWest,
        ),
        (
            Rect::from_min_max(
                r.right_top() - egui::vec2(b, 0.0),
                r.right_top() + egui::vec2(0.0, b),
            ),
            ResizeDirection::NorthEast,
            CursorIcon::ResizeNorthEast,
        ),
        (
            Rect::from_min_max(
                r.left_bottom() - egui::vec2(0.0, b),
                r.left_bottom() + egui::vec2(b, 0.0),
            ),
            ResizeDirection::SouthWest,
            CursorIcon::ResizeSouthWest,
        ),
        (
            Rect::from_min_max(r.right_bottom() - egui::vec2(b, b), r.right_bottom()),
            ResizeDirection::SouthEast,
            CursorIcon::ResizeSouthEast,
        ),
        (
            Rect::from_min_max(
                r.left_top() + egui::vec2(b, 0.0),
                r.right_top() + egui::vec2(-b, b),
            ),
            ResizeDirection::North,
            CursorIcon::ResizeNorth,
        ),
        (
            Rect::from_min_max(
                r.left_bottom() + egui::vec2(b, -b),
                r.right_bottom() - egui::vec2(b, 0.0),
            ),
            ResizeDirection::South,
            CursorIcon::ResizeSouth,
        ),
        (
            Rect::from_min_max(
                r.left_top() + egui::vec2(0.0, b),
                r.left_bottom() + egui::vec2(b, -b),
            ),
            ResizeDirection::West,
            CursorIcon::ResizeWest,
        ),
        (
            Rect::from_min_max(
                r.right_top() + egui::vec2(-b, b),
                r.right_bottom() - egui::vec2(0.0, b),
            ),
            ResizeDirection::East,
            CursorIcon::ResizeEast,
        ),
    ];
    for (rect, direction, cursor) in zones {
        let id = egui::Id::unique(("resize border", format!("{direction:?}")));
        let response = ui.interact(rect, id, Sense::drag()).on_hover_cursor(cursor);
        if response.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}
