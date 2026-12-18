//! La police du terminal : métriques de cellule et rastérisation des glyphes.

use swash::scale::image::Content;
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Angle, Format, Transform};
use swash::FontRef;
use thiserror::Error;

/// Cascadia Mono PL (licence OFL, voir `assets/fonts/OFL-CascadiaCode.txt`).
pub const EMBEDDED: &[u8] = include_bytes!("../assets/fonts/CascadiaMonoPL-Regular.ttf");

/// Les données ne sont pas une police lisible.
#[derive(Debug, Error)]
#[error("police illisible")]
pub struct FontError;

/// La taille d'une cellule, en pixels physiques.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellMetrics {
    pub width: f32,
    pub height: f32,
    /// Distance du haut de la cellule à la ligne de base.
    pub baseline: f32,
    /// Épaisseur des soulignés et barrés (au moins 1 px).
    pub stroke: f32,
}

/// Le style d'un glyphe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphStyle {
    pub bold: bool,
    pub italic: bool,
}

impl GlyphStyle {
    /// Ni gras ni italique (les cellules construisent leur style attribut
    /// par attribut : seuls les tests s'en servent).
    #[cfg(test)]
    pub const REGULAR: Self = Self {
        bold: false,
        italic: false,
    };
}

/// Un glyphe rastérisé : un masque d'opacité de `width × height` octets,
/// placé à `left` pixels de l'origine de la cellule et `top` pixels
/// au-dessus de la ligne de base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RasterGlyph {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Rastérise les glyphes d'une police à une taille donnée.
pub struct Rasterizer {
    font: FontRef<'static>,
    context: ScaleContext,
    px: f32,
    metrics: CellMetrics,
}

impl Rasterizer {
    /// La police `data` à environ `requested` pixels par em : la taille est
    /// ajustée pour que l'avance tombe sur un nombre entier de pixels (la
    /// cellule fait alors exactement l'avance, sans joint entre deux
    /// caractères de cadre voisins, à toute échelle d'écran).
    pub fn new(data: &'static [u8], requested: f32) -> Result<Self, FontError> {
        let font = FontRef::from_index(data, 0).ok_or(FontError)?;
        let units_per_em = f32::from(font.metrics(&[]).units_per_em);
        let advance_units = font
            .glyph_metrics(&[])
            .advance_width(font.charmap().map('M'));
        if !(units_per_em > 0.0 && advance_units > 0.0) {
            return Err(FontError);
        }
        let width = (advance_units * requested / units_per_em).round().max(1.0);
        let px = width * units_per_em / advance_units;
        let scaled = font.metrics(&[]).scale(px);
        let metrics = CellMetrics {
            width,
            height: (scaled.ascent + scaled.descent + scaled.leading)
                .ceil()
                .max(1.0),
            baseline: (scaled.ascent + scaled.leading / 2.0).round(),
            stroke: scaled.stroke_size.round().max(1.0),
        };
        Ok(Self {
            font,
            context: ScaleContext::new(),
            px,
            metrics,
        })
    }

    pub fn metrics(&self) -> CellMetrics {
        self.metrics
    }

    /// La taille de rastérisation, en pixels par em.
    pub fn px(&self) -> f32 {
        self.px
    }

    /// Le masque de `ch`, ou `None` s'il n'y a rien à dessiner (espace,
    /// caractère absent de la police).
    pub fn rasterize(&mut self, ch: char, style: GlyphStyle) -> Option<RasterGlyph> {
        let glyph = self.font.charmap().map(ch);
        if glyph == 0 {
            return None;
        }
        let mut scaler = self
            .context
            .builder(self.font)
            .size(self.px)
            .hint(true)
            .build();
        let mut render = Render::new(&[
            Source::ColorOutline(0),
            Source::ColorBitmap(StrikeWith::BestFit),
            Source::Outline,
        ]);
        render.format(Format::Alpha);
        if style.bold {
            render.embolden(self.px / 24.0);
        }
        if style.italic {
            render.transform(Some(Transform::skew(
                Angle::from_degrees(12.0),
                Angle::ZERO,
            )));
        }
        let image = render.render(&mut scaler, glyph)?;
        if image.placement.width == 0 || image.placement.height == 0 {
            return None;
        }
        // Un glyphe en couleur (emoji) : seule son opacité est gardée, la
        // couleur arrive au jalon 4.
        let data = match image.content {
            Content::Color => image
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|px| px[3])
                .collect(),
            Content::Mask | Content::SubpixelMask => image.data,
        };
        Some(RasterGlyph {
            left: image.placement.left,
            top: image.placement.top,
            width: image.placement.width,
            height: image.placement.height,
            data,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raster() -> Rasterizer {
        Rasterizer::new(EMBEDDED, 13.0 * 4.0 / 3.0).expect("police embarquée lisible")
    }

    fn ink(glyph: &RasterGlyph) -> u64 {
        glyph.data.iter().map(|&a| u64::from(a)).sum()
    }

    #[test]
    fn la_cellule_a_des_dimensions_de_police_a_chasse_fixe() {
        let m = raster().metrics();
        assert!(m.width >= 8.0 && m.width <= 12.0, "{m:?}");
        assert!(
            m.height > m.width * 1.6 && m.height < m.width * 2.6,
            "{m:?}"
        );
        assert!(m.baseline > 0.0 && m.baseline < m.height, "{m:?}");
        assert_eq!(m.width, m.width.round());
        assert_eq!(m.height, m.height.round());
    }

    #[test]
    fn la_cellule_grandit_avec_la_taille() {
        let small = Rasterizer::new(EMBEDDED, 12.0).expect("police").metrics();
        let large = Rasterizer::new(EMBEDDED, 24.0).expect("police").metrics();
        assert!(large.width > small.width && large.height > small.height);
    }

    #[test]
    fn une_lettre_a_de_l_encre_et_un_masque_de_sa_taille() {
        let glyph = raster()
            .rasterize('A', GlyphStyle::REGULAR)
            .expect("A existe");
        assert!(glyph.width > 0 && glyph.height > 0);
        assert_eq!(glyph.data.len(), (glyph.width * glyph.height) as usize);
        assert!(ink(&glyph) > 0);
    }

    #[test]
    fn un_espace_n_a_rien_a_dessiner() {
        assert_eq!(raster().rasterize(' ', GlyphStyle::REGULAR), None);
    }

    #[test]
    fn un_caractere_absent_de_la_police_n_est_pas_dessine() {
        assert_eq!(raster().rasterize('\u{10FFFD}', GlyphStyle::REGULAR), None);
    }

    #[test]
    fn les_symboles_powerline_et_les_cadres_sont_dans_la_police() {
        let mut r = raster();
        for ch in ['\u{E0B0}', '\u{E0A0}', '─', '│', '█'] {
            assert!(r.rasterize(ch, GlyphStyle::REGULAR).is_some(), "{ch:?}");
        }
    }

    #[test]
    fn le_gras_a_plus_d_encre_et_l_italique_penche() {
        let mut r = raster();
        let regular = r.rasterize('H', GlyphStyle::REGULAR).expect("H");
        let bold = r
            .rasterize(
                'H',
                GlyphStyle {
                    bold: true,
                    italic: false,
                },
            )
            .expect("H gras");
        let italic = r
            .rasterize(
                'H',
                GlyphStyle {
                    bold: false,
                    italic: true,
                },
            )
            .expect("H italique");
        assert!(ink(&bold) > ink(&regular));
        assert!(italic.width > regular.width);
    }

    /// L'avance de `M` à `px` pixels par em.
    fn advance_at(px: f32) -> f32 {
        let font = FontRef::from_index(EMBEDDED, 0).expect("police");
        font.glyph_metrics(&[])
            .scale(px)
            .advance_width(font.charmap().map('M'))
    }

    #[rstest::rstest]
    fn l_avance_tombe_sur_un_pixel_entier_a_chaque_echelle(
        #[values(1.0, 1.25, 1.5, 1.75, 2.0)] scale: f32,
    ) {
        let requested = 13.0 * 4.0 / 3.0 * scale;
        let r = Rasterizer::new(EMBEDDED, requested).expect("police");
        let m = r.metrics();
        // La cellule fait exactement l'avance : pas de joint entre deux
        // caractères de cadre voisins.
        assert!(
            (advance_at(r.px()) - m.width).abs() < 0.01,
            "{} px : avance {} ≠ {}",
            r.px(),
            advance_at(r.px()),
            m.width
        );
        // Et la taille demandée est approchée à moins d'un pixel d'avance.
        assert!(
            (advance_at(requested) - m.width).abs() <= 1.0,
            "{requested} px → {m:?}"
        );
    }

    #[test]
    fn des_donnees_qui_ne_sont_pas_une_police_sont_refusees() {
        assert!(Rasterizer::new(b"pas une police", 16.0).is_err());
    }
}
