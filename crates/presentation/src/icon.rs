//! L'icône de l'app (la licorne à l'invite `>_`) pour la fenêtre, la barre
//! des tâches et la barre de titre. En RGBA brut, 64 × 64, écrite par
//! `scripts/make_icon.py` : pas de décodeur PNG dans la présentation.

/// Le côté de l'icône, en pixels.
pub const ICON_SIDE: u32 = 64;

/// L'icône en octets RGBA, ligne par ligne.
pub const ICON_RGBA: &[u8] = include_bytes!("../../../assets/icon-64.rgba");

/// L'icône de la fenêtre et de la barre des tâches. `None` (et un journal)
/// si winit la refuse : la fenêtre s'ouvre alors sans.
pub fn window_icon() -> Option<winit::window::Icon> {
    match winit::window::Icon::from_rgba(ICON_RGBA.to_vec(), ICON_SIDE, ICON_SIDE) {
        Ok(icon) => Some(icon),
        Err(e) => {
            log::warn!("icône de la fenêtre refusée : {e}");
            None
        }
    }
}

/// L'icône pour egui (barre de titre).
pub fn color_image() -> egui::ColorImage {
    let side = ICON_SIDE as usize;
    egui::ColorImage::from_rgba_unmultiplied([side, side], ICON_RGBA)
}

/// Ajoute l'icône aux attributs de la fenêtre (et, sous Windows, à ceux
/// de la barre des tâches).
pub fn with_icon(attributes: winit::window::WindowAttributes) -> winit::window::WindowAttributes {
    let icon = window_icon();
    #[cfg(windows)]
    let attributes = {
        use winit::platform::windows::WindowAttributesExtWindows;
        attributes.with_taskbar_icon(icon.clone())
    };
    attributes.with_window_icon(icon)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_icone_fait_64_sur_64_en_rgba() {
        assert_eq!(ICON_RGBA.len(), 64 * 64 * 4);
    }

    #[test]
    fn winit_accepte_l_icone() {
        assert!(window_icon().is_some());
    }

    #[test]
    fn l_image_d_egui_a_la_taille_de_l_icone() {
        assert_eq!(color_image().resolution(), [64, 64]);
    }

    #[test]
    fn les_coins_sont_transparents_et_le_centre_opaque() {
        let alpha = |x: usize, y: usize| ICON_RGBA[(y * 64 + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(32, 32), 255);
    }
}
