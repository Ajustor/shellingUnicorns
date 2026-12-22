//! La police du terminal : métriques de cellule et rastérisation des glyphes.

use domain::unicode::private_use;
use std::collections::HashMap;
use std::sync::Arc;
use swash::scale::image::Content;
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Angle, Format, Transform};

use application::ports::{FaceQuery, FontFace, SystemFonts};
use swash::{CacheKey, FontRef};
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
    /// Distance du haut de la cellule au haut du trait de soulignement.
    pub underline: f32,
    /// Distance du haut de la cellule au haut du trait de barré.
    pub strike: f32,
}

/// Le style d'un glyphe (par défaut : ni gras ni italique).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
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

/// Un glyphe rastérisé : un masque d'opacité de `width × height` octets
/// (ou, `color`, des pixels RGBA prémultipliés de 4 octets), placé à
/// `left` pixels de l'origine de la cellule et `top` pixels au-dessus de
/// la ligne de base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RasterGlyph {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
    pub color: bool,
}

/// Rastérise les glyphes d'une police à une taille donnée, avec repli
/// sur les polices du système pour les caractères qu'elle n'a pas.
pub struct Rasterizer {
    primary: Primary,
    context: ScaleContext,
    px: f32,
    metrics: CellMetrics,
    /// Les polices du système, une fois chargées (en arrière-plan).
    fonts: Option<Arc<dyn SystemFonts>>,
    /// Une clé de cache swash stable par police de repli : ses octets sont
    /// reprojetés à chaque appel, la clé garde les caches de swash.
    fallback_keys: HashMap<u64, CacheKey>,
    /// Les caractères que la principale fait semblant de ne pas avoir
    /// (tests du repli avec la seule police embarquée).
    #[cfg(test)]
    hidden: Vec<char>,
}

/// La police principale : l'embarquée, ou une police du système choisie
/// dans la configuration (ses octets prêtés à chaque appel).
enum Primary {
    Embedded(FontRef<'static>),
    System(Variants),
}

/// Les faces d'une police principale du système : la régulière, et les
/// vraies variantes que la famille a (les autres styles sont synthétisés).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variants {
    pub regular: FontFace,
    pub bold: Option<FontFace>,
    pub italic: Option<FontFace>,
    pub bold_italic: Option<FontFace>,
}

impl Variants {
    /// La face pour `style`, et ce qui reste à synthétiser.
    fn pick(&self, style: GlyphStyle) -> (&FontFace, GlyphStyle) {
        let none = GlyphStyle::default();
        let bold = GlyphStyle {
            bold: true,
            italic: false,
        };
        let italic = GlyphStyle {
            bold: false,
            italic: true,
        };
        match (style.bold, style.italic) {
            (true, true) => {
                if let Some(face) = &self.bold_italic {
                    (face, none)
                } else if let Some(face) = &self.bold {
                    (face, italic)
                } else if let Some(face) = &self.italic {
                    (face, bold)
                } else {
                    (&self.regular, style)
                }
            }
            (true, false) => self
                .bold
                .as_ref()
                .map_or((&self.regular, style), |f| (f, none)),
            (false, true) => self
                .italic
                .as_ref()
                .map_or((&self.regular, style), |f| (f, none)),
            (false, false) => (&self.regular, none),
        }
    }
}

/// La police principale à utiliser, selon la configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrimaryChoice {
    /// Pas de famille configurée : l'embarquée.
    Embedded,
    /// La famille configurée, trouvée.
    System(Variants),
    /// La famille configurée est introuvable : l'embarquée, et un message.
    Missing(String),
}

/// Cherche la famille `family` (configuration) parmi les polices du
/// système, avec ses vraies variantes grasse et italique.
pub fn choose_primary(fonts: &dyn SystemFonts, family: Option<&str>) -> PrimaryChoice {
    let Some(family) = family else {
        return PrimaryChoice::Embedded;
    };
    let query = |bold, italic| {
        fonts.family(&FaceQuery {
            family,
            bold,
            italic,
        })
    };
    match query(false, false) {
        Some(regular) => PrimaryChoice::System(Variants {
            regular,
            bold: query(true, false),
            italic: query(false, true),
            bold_italic: query(true, true),
        }),
        None => PrimaryChoice::Missing(family.to_string()),
    }
}

/// Le texte de la bande d'information quand la famille est introuvable.
pub fn missing_font_text(family: &str) -> String {
    format!("Police « {family} » introuvable : Cascadia Mono PL utilisée.")
}

/// La taille de rastérisation et la cellule de `font` à environ
/// `requested` pixels par em : la taille est ajustée pour que l'avance
/// tombe sur un nombre entier de pixels (la cellule fait alors exactement
/// l'avance, sans joint entre deux caractères de cadre voisins, à toute
/// échelle d'écran).
fn cell_metrics(font: FontRef<'_>, requested: f32) -> Result<(f32, CellMetrics), FontError> {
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
    let height = (scaled.ascent + scaled.descent + scaled.leading)
        .ceil()
        .max(1.0);
    let baseline = (scaled.ascent + scaled.leading / 2.0).round();
    let stroke = scaled.stroke_size.round().clamp(1.0, height);
    // Les décalages de la police partent de la ligne de base, vers le
    // haut ; on les veut depuis le haut de la cellule, trait compris
    // dans la cellule.
    let inside = |offset: f32| (baseline - offset).round().clamp(0.0, height - stroke);
    Ok((
        px,
        CellMetrics {
            width,
            height,
            baseline,
            stroke,
            underline: inside(scaled.underline_offset),
            strike: inside(scaled.strikeout_offset),
        },
    ))
}

/// Le facteur (au plus 1) qui fait tenir un glyphe de `size` pixels dans
/// `span` cellules de large et une de haut.
pub fn fit_scale(size: [f32; 2], span: u8, metrics: &CellMetrics) -> f32 {
    let room = metrics.width * f32::from(span.max(1));
    let mut scale = 1.0_f32;
    if size[0] > room {
        scale = scale.min(room / size[0]);
    }
    if size[1] > metrics.height {
        scale = scale.min(metrics.height / size[1]);
    }
    scale
}

/// Rend `glyph` de `font` à `px` pixels par em, dans `style` (gras et
/// italique synthétiques).
fn render(
    context: &mut ScaleContext,
    font: FontRef<'_>,
    glyph: u16,
    px: f32,
    style: GlyphStyle,
    hint: bool,
) -> Option<RasterGlyph> {
    let mut scaler = context.builder(font).size(px).hint(hint).build();
    let mut render = Render::new(&[
        Source::ColorOutline(0),
        Source::ColorBitmap(StrikeWith::BestFit),
        Source::Outline,
    ]);
    render.format(Format::Alpha);
    if style.bold {
        render.embolden(px / 24.0);
    }
    // Gras et italique peuvent dépasser la cellule à droite : le
    // dépassement est coupé au dessin (`instances`), voulu.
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
    let color = image.content == Content::Color;
    let mut data = image.data;
    // Les couches COLR sont composées par swash en prémultiplié (« over »
    // de `bitmap::blit`, vérifié par un test sur Segoe UI Emoji) ; les
    // images PNG (sbix, CBDT) arrivent en alpha droit : prémultipliées ici,
    // pour un seul format dans l'atlas couleur.
    if color && matches!(image.source, Source::ColorBitmap(_)) {
        for px in data.as_chunks_mut::<4>().0 {
            let a = u16::from(px[3]);
            for c in &mut px[..3] {
                *c = ((u16::from(*c) * a + 127) / 255) as u8;
            }
        }
    }
    Some(RasterGlyph {
        left: image.placement.left,
        top: image.placement.top,
        width: image.placement.width,
        height: image.placement.height,
        data,
        color,
    })
}

impl Rasterizer {
    /// La police embarquée (ou toute police en mémoire) `data` à environ
    /// `requested` pixels par em (voir [`cell_metrics`]).
    pub fn new(data: &'static [u8], requested: f32) -> Result<Self, FontError> {
        let font = FontRef::from_index(data, 0).ok_or(FontError)?;
        let (px, metrics) = cell_metrics(font, requested)?;
        Ok(Self::with_primary(
            Primary::Embedded(font),
            px,
            metrics,
            None,
        ))
    }

    /// Une police principale du système, à environ `requested` pixels par
    /// em ; ses octets sont prêtés par `fonts` à chaque rastérisation.
    pub fn system(
        fonts: Arc<dyn SystemFonts>,
        variants: Variants,
        requested: f32,
    ) -> Result<Self, FontError> {
        let mut measured = Err(FontError);
        fonts.with_data(&variants.regular, &mut |data, index| {
            measured = FontRef::from_index(data, index as usize)
                .ok_or(FontError)
                .and_then(|font| cell_metrics(font, requested));
        });
        let (px, metrics) = measured?;
        Ok(Self::with_primary(
            Primary::System(variants),
            px,
            metrics,
            Some(fonts),
        ))
    }

    fn with_primary(
        primary: Primary,
        px: f32,
        metrics: CellMetrics,
        fonts: Option<Arc<dyn SystemFonts>>,
    ) -> Self {
        Self {
            primary,
            context: ScaleContext::new(),
            px,
            metrics,
            fonts,
            fallback_keys: HashMap::new(),
            #[cfg(test)]
            hidden: Vec::new(),
        }
    }

    pub fn metrics(&self) -> CellMetrics {
        self.metrics
    }

    /// La taille de rastérisation, en pixels par em.
    pub fn px(&self) -> f32 {
        self.px
    }

    /// Les polices du système, pour le repli.
    pub fn set_fonts(&mut self, fonts: Arc<dyn SystemFonts>) {
        self.fonts = Some(fonts);
    }

    /// La principale fait semblant de ne pas avoir `chars`.
    #[cfg(test)]
    pub fn hide(&mut self, chars: &[char]) {
        self.hidden.extend_from_slice(chars);
    }

    /// Le glyphe de `ch` par la principale : `None` si elle ne l'a pas
    /// (au repli alors), `Some(None)` si elle l'a sans rien à dessiner.
    fn rasterize_primary(&mut self, ch: char, style: GlyphStyle) -> Option<Option<RasterGlyph>> {
        #[cfg(test)]
        if self.hidden.contains(&ch) {
            return None;
        }
        match &self.primary {
            Primary::Embedded(font) => {
                let font = *font;
                let glyph = font.charmap().map(ch);
                (glyph != 0).then(|| render(&mut self.context, font, glyph, self.px, style, true))
            }
            Primary::System(variants) => {
                let (face, synthetic) = variants.pick(style);
                let (face, regular) = (face.clone(), variants.regular.clone());
                // La variante n'a pas le caractère : la régulière, style
                // synthétisé.
                self.rasterize_face(&face, ch, synthetic).or_else(|| {
                    (face != regular)
                        .then(|| self.rasterize_face(&regular, ch, style))
                        .flatten()
                })
            }
        }
    }

    /// Le glyphe de `ch` dans la face du système `face`, comme
    /// [`Self::rasterize_primary`].
    fn rasterize_face(
        &mut self,
        face: &FontFace,
        ch: char,
        style: GlyphStyle,
    ) -> Option<Option<RasterGlyph>> {
        let fonts = Arc::clone(self.fonts.as_ref()?);
        let key = *self.fallback_keys.entry(face.id).or_default();
        let (context, px) = (&mut self.context, self.px);
        let mut out = None;
        fonts.with_data(face, &mut |data, index| {
            let Some(mut font) = FontRef::from_index(data, index as usize) else {
                return;
            };
            font.key = key;
            let glyph = font.charmap().map(ch);
            if glyph != 0 {
                out = Some(render(context, font, glyph, px, style, true));
            }
        });
        out
    }

    /// Le masque de `ch` sur `span` cellules (2 : caractère large, ou icône
    /// suivie d'un blanc), ou `None` s'il n'y a rien à dessiner (espace,
    /// caractère absent de la principale et des polices du système).
    pub fn rasterize(&mut self, ch: char, style: GlyphStyle, span: u8) -> Option<RasterGlyph> {
        if let Some(found) = self.rasterize_primary(ch, style) {
            return found;
        }
        let fonts = Arc::clone(self.fonts.as_ref()?);
        let face = fonts.covering(ch)?;
        let key = *self.fallback_keys.entry(face.id).or_default();
        let mut out = None;
        fonts.with_data(&face, &mut |data, index| {
            let Some(mut font) = FontRef::from_index(data, index as usize) else {
                return;
            };
            font.key = key;
            out = self.fallback(font, ch, style, span);
        });
        out
    }

    /// Un glyphe de police de repli, ajusté à sa portée : réduit (jamais
    /// agrandi) pour tenir dans `span` cellules en largeur et une en
    /// hauteur, sur la ligne de base de la principale, centré ; une icône
    /// de la zone privée est centrée dans sa première cellule si elle y
    /// tient, sinon elle part du bord gauche et déborde dans la seconde.
    fn fallback(
        &mut self,
        font: FontRef<'_>,
        ch: char,
        style: GlyphStyle,
        span: u8,
    ) -> Option<RasterGlyph> {
        let glyph = font.charmap().map(ch);
        if glyph == 0 {
            return None;
        }
        let m = self.metrics;
        let span = span.max(1);
        let room = m.width * f32::from(span);
        // Sans hinting : le glyphe est mis à l'échelle de toute façon, et
        // le programme d'une grosse police CJK coûte cher à chaque appel.
        let mut px = self.px;
        let mut image = render(&mut self.context, font, glyph, px, style, false)?;
        // L'arrondi des bords peut ajouter un pixel : quelques essais.
        for _ in 0..4 {
            let size = [image.width as f32, image.height as f32];
            let scale = fit_scale(size, span, &m);
            if scale >= 1.0 {
                break;
            }
            px *= scale * 0.98;
            image = render(&mut self.context, font, glyph, px, style, false)?;
        }
        let width = image.width as f32;
        // Une icône : centrée dans sa cellule si elle y tient ; plus
        // large, elle part du bord gauche et déborde dans le blanc suivant.
        let centred_in = if private_use(ch) { m.width } else { room };
        image.left = if private_use(ch) && width > m.width {
            0
        } else {
            ((centred_in - width) / 2.0).round().max(0.0) as i32
        };
        let baseline = m.baseline as i32;
        let height = image.height as i32;
        let floor = baseline - m.height as i32;
        if image.top > baseline {
            image.top = baseline;
        }
        if image.top - height < floor {
            image.top = floor + height;
        }
        Some(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::fakes::FakeFonts;
    use std::sync::Arc;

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
            .rasterize('A', GlyphStyle::REGULAR, 1)
            .expect("A existe");
        assert!(glyph.width > 0 && glyph.height > 0);
        assert_eq!(glyph.data.len(), (glyph.width * glyph.height) as usize);
        assert!(ink(&glyph) > 0);
    }

    #[test]
    fn un_espace_n_a_rien_a_dessiner() {
        assert_eq!(raster().rasterize(' ', GlyphStyle::REGULAR, 1), None);
    }

    #[test]
    fn un_caractere_absent_de_la_police_n_est_pas_dessine() {
        assert_eq!(
            raster().rasterize('\u{10FFFD}', GlyphStyle::REGULAR, 1),
            None
        );
    }

    #[test]
    fn les_symboles_powerline_et_les_cadres_sont_dans_la_police() {
        let mut r = raster();
        for ch in ['\u{E0B0}', '\u{E0A0}', '─', '│', '█'] {
            assert!(r.rasterize(ch, GlyphStyle::REGULAR, 1).is_some(), "{ch:?}");
        }
    }

    #[test]
    fn le_gras_a_plus_d_encre_et_l_italique_penche() {
        let mut r = raster();
        let regular = r.rasterize('H', GlyphStyle::REGULAR, 1).expect("H");
        let bold = r
            .rasterize(
                'H',
                GlyphStyle {
                    bold: true,
                    italic: false,
                },
                1,
            )
            .expect("H gras");
        let italic = r
            .rasterize(
                'H',
                GlyphStyle {
                    bold: false,
                    italic: true,
                },
                1,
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

    #[rstest::rstest]
    fn souligne_et_barre_viennent_de_la_police_et_restent_dans_la_cellule(
        #[values(12.0, 17.333, 21.667, 26.0, 30.333, 34.667)] px: f32,
    ) {
        let m = Rasterizer::new(EMBEDDED, px).expect("police").metrics();
        // Le soulignement sous la ligne de base, le barré au-dessus.
        assert!(m.underline > m.baseline, "{m:?}");
        assert!(m.strike < m.baseline && m.strike >= 0.0, "{m:?}");
        assert!(m.underline + m.stroke <= m.height, "{m:?}");
        assert_eq!(m.underline, m.underline.round());
        assert_eq!(m.strike, m.strike.round());
        // Le barré passe vers le milieu des minuscules (x-height / 2).
        let font = FontRef::from_index(EMBEDDED, 0).expect("police");
        let scaled = font
            .metrics(&[])
            .scale(Rasterizer::new(EMBEDDED, px).expect("police").px());
        let mid_x = m.baseline - scaled.x_height / 2.0;
        assert!(
            (m.strike + m.stroke / 2.0 - mid_x).abs() <= 2.0,
            "{m:?} milieu {mid_x}"
        );
    }

    #[test]
    fn des_donnees_qui_ne_sont_pas_une_police_sont_refusees() {
        assert!(Rasterizer::new(b"pas une police", 16.0).is_err());
    }

    /// Un faux système dont la seule police est la police embarquée : elle
    /// sert de repli aux caractères que la principale « n'a pas ».
    fn with_fallback(hidden: &[char]) -> (Rasterizer, application::fakes::Log<char>) {
        let mut fonts = FakeFonts::default();
        let face = fonts.add_face("Repli", false, false, true, Arc::new(EMBEDDED));
        for &ch in hidden {
            fonts.cover(ch, &face);
        }
        let calls = fonts.covering_calls();
        let mut r = raster();
        r.hide(hidden);
        r.set_fonts(Arc::new(fonts));
        (r, calls)
    }

    #[test]
    fn un_caractere_absent_de_la_principale_est_rasterise_par_le_repli() {
        let mut alone = raster();
        alone.hide(&['A']);
        assert_eq!(
            alone.rasterize('A', GlyphStyle::REGULAR, 1),
            None,
            "pas de repli"
        );
        let (mut r, calls) = with_fallback(&['A']);
        let glyph = r
            .rasterize('A', GlyphStyle::REGULAR, 1)
            .expect("par le repli");
        assert!(ink(&glyph) > 0);
        assert_eq!(calls.all(), vec!['A']);
    }

    #[test]
    fn aucun_appel_au_repli_pour_un_caractere_de_la_principale() {
        let (mut r, calls) = with_fallback(&['A']);
        r.rasterize('B', GlyphStyle::REGULAR, 1).expect("B");
        r.rasterize('\u{E0A0}', GlyphStyle::REGULAR, 2)
            .expect("icône Powerline");
        assert!(calls.all().is_empty());
    }

    #[rstest::rstest]
    fn un_glyphe_de_repli_tient_dans_sa_portee(
        #[values('W', '@', '│', '█', 'g', '\u{E0A0}')] ch: char,
        #[values(1, 2)] span: u8,
    ) {
        let (mut r, _) = with_fallback(&[ch]);
        let m = r.metrics();
        let g = r.rasterize(ch, GlyphStyle::REGULAR, span).expect("dessiné");
        let room = m.width * f32::from(span);
        assert!(g.left >= 0, "{g:?}");
        assert!(
            g.left as f32 + g.width as f32 <= room,
            "{ch:?} {g:?} / {room}"
        );
        assert!(g.top as f32 <= m.baseline, "{ch:?} dépasse en haut : {g:?}");
        assert!(
            g.top as f32 - g.height as f32 >= m.baseline - m.height,
            "{ch:?} dépasse en bas : {g:?} / {m:?}"
        );
    }

    #[test]
    fn un_caractere_large_de_repli_est_centre_sur_ses_deux_cellules() {
        let (mut r, _) = with_fallback(&['M']);
        let m = r.metrics();
        let g = r.rasterize('M', GlyphStyle::REGULAR, 2).expect("M");
        let center = g.left as f32 + g.width as f32 / 2.0;
        assert!((center - m.width).abs() <= 1.0, "{g:?} / {m:?}");
    }

    #[rstest::rstest]
    #[case([30.0, 10.0], 1, 14.0 / 30.0)]
    #[case([30.0, 10.0], 2, 28.0 / 30.0)]
    #[case([10.0, 40.0], 2, 28.0 / 40.0)]
    #[case([10.0, 10.0], 1, 1.0)]
    #[case([56.0, 56.0], 2, 0.5)]
    #[case([60.0, 56.0], 2, 28.0 / 60.0)]
    fn la_reduction_d_un_glyphe_de_repli(
        #[case] size: [f32; 2],
        #[case] span: u8,
        #[case] expected: f32,
    ) {
        let m = CellMetrics {
            width: 14.0,
            height: 28.0,
            baseline: 22.0,
            stroke: 1.0,
            underline: 23.0,
            strike: 15.0,
        };
        assert!((fit_scale(size, span, &m) - expected).abs() < 1e-4);
    }

    #[test]
    fn un_glyphe_de_police_n_est_jamais_en_couleur() {
        let g = raster().rasterize('A', GlyphStyle::REGULAR, 1).expect("A");
        assert!(!g.color);
        assert_eq!(g.data.len(), (g.width * g.height) as usize);
    }

    /// Ce que swash rend pour un emoji COLR (Segoe UI Emoji) : du RGBA
    /// prémultiplié (chaque canal ≤ alpha, et des pixels de bord colorés
    /// à demi transparents). Sauté sans la police (hors Windows, CI).
    #[test]
    fn un_emoji_est_rendu_en_couleur_premultipliee() {
        let path = std::path::Path::new("C:/Windows/Fonts/seguiemj.ttf");
        let Ok(bytes) = std::fs::read(path) else {
            println!("{} absente : test des emoji sauté", path.display());
            return;
        };
        let mut fonts = FakeFonts::default();
        let face = fonts.add_face("Segoe UI Emoji", false, false, false, Arc::new(bytes));
        fonts.cover('🦄', &face);
        let mut r = raster();
        r.set_fonts(Arc::new(fonts));
        let g = r.rasterize('🦄', GlyphStyle::REGULAR, 2).expect("🦄");
        assert!(g.color);
        assert_eq!(g.data.len(), (g.width * g.height * 4) as usize);
        let pixels = g.data.as_chunks::<4>().0;
        for px in pixels {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3], "{px:?}");
        }
        let edge = pixels
            .iter()
            .find(|px| px[3] > 0 && px[3] < 200 && px[..3].iter().any(|&c| c > 0))
            .expect("un pixel de bord coloré à demi transparent");
        println!("pixel de bord : {edge:?}");
        // Tient dans ses deux cellules.
        let m = r.metrics();
        assert!(g.left >= 0 && g.left as f32 + g.width as f32 <= 2.0 * m.width);
    }

    /// Un faux système où « Ma Police » existe en régulier (et en gras si
    /// `bold`), sur les octets de la police embarquée.
    fn system_with(bold: bool) -> FakeFonts {
        let mut fonts = FakeFonts::default();
        fonts.add_face("Ma Police", false, false, true, Arc::new(EMBEDDED));
        if bold {
            fonts.add_face("Ma Police", true, false, true, Arc::new(EMBEDDED));
        }
        fonts
    }

    #[test]
    fn une_famille_trouvee_devient_la_principale() {
        let fonts = system_with(true);
        let PrimaryChoice::System(variants) = choose_primary(&fonts, Some("ma police")) else {
            panic!("famille trouvée");
        };
        assert_eq!(variants.regular.family, "Ma Police");
        assert!(variants.bold.is_some());
        assert_eq!(variants.italic, None);
        assert_eq!(choose_primary(&fonts, None), PrimaryChoice::Embedded);
    }

    #[test]
    fn une_famille_introuvable_garde_l_embarquee_avec_un_message() {
        let fonts = system_with(false);
        assert_eq!(
            choose_primary(&fonts, Some("Absente")),
            PrimaryChoice::Missing("Absente".into())
        );
        assert_eq!(
            missing_font_text("Absente"),
            "Police « Absente » introuvable : Cascadia Mono PL utilisée."
        );
    }

    #[test]
    fn la_principale_du_systeme_dessine_et_a_les_memes_cellules() {
        let fonts: Arc<dyn SystemFonts> = Arc::new(system_with(false));
        let PrimaryChoice::System(variants) = choose_primary(&*fonts, Some("Ma Police")) else {
            panic!("famille trouvée");
        };
        let requested = 13.0 * 4.0 / 3.0;
        let mut r = Rasterizer::system(Arc::clone(&fonts), variants, requested).expect("lisible");
        // Mêmes octets que l'embarquée : mêmes cellules, mêmes glyphes.
        assert_eq!(r.metrics(), raster().metrics());
        assert_eq!(
            r.rasterize('A', GlyphStyle::REGULAR, 1),
            raster().rasterize('A', GlyphStyle::REGULAR, 1)
        );
    }

    /// Avec une vraie face grasse, le gras n'est pas épaissi par nous (les
    /// faces du faux ont les mêmes octets : autant d'encre) ; sans, il
    /// l'est.
    #[rstest::rstest]
    fn le_gras_reel_est_pris_dans_la_famille(#[values(true, false)] real_bold: bool) {
        let fonts: Arc<dyn SystemFonts> = Arc::new(system_with(real_bold));
        let PrimaryChoice::System(variants) = choose_primary(&*fonts, Some("Ma Police")) else {
            panic!("famille trouvée");
        };
        let mut r = Rasterizer::system(fonts, variants, 13.0 * 4.0 / 3.0).expect("lisible");
        let regular = r.rasterize('H', GlyphStyle::REGULAR, 1).expect("H");
        let bold = r
            .rasterize(
                'H',
                GlyphStyle {
                    bold: true,
                    italic: false,
                },
                1,
            )
            .expect("H gras");
        if real_bold {
            assert_eq!(ink(&bold), ink(&regular), "la face grasse, sans synthèse");
        } else {
            assert!(ink(&bold) > ink(&regular), "gras synthétique");
        }
    }

    /// Deux polices de repli dans le même rastériseur (emoji, lettre,
    /// emoji) : chacune garde ses caches swash, chaque glyphe sort comme
    /// d'un rastériseur neuf. Sauté sans Segoe UI Emoji.
    #[test]
    fn deux_polices_de_repli_alternees_ne_se_melangent_pas() {
        let Ok(emoji) = std::fs::read("C:/Windows/Fonts/seguiemj.ttf") else {
            println!("Segoe UI Emoji absente : test sauté");
            return;
        };
        let emoji: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(emoji);
        let build = || {
            let mut fonts = FakeFonts::default();
            let e = fonts.add_face("Segoe UI Emoji", false, false, false, Arc::clone(&emoji));
            let c = fonts.add_face("Repli", false, false, true, Arc::new(EMBEDDED));
            fonts.cover('🦄', &e);
            fonts.cover('A', &c);
            let mut r = raster();
            r.hide(&['A']);
            r.set_fonts(Arc::new(fonts));
            r
        };
        let mut shared = build();
        let sequence = [('🦄', 2), ('A', 1), ('🦄', 1), ('A', 2)];
        for (ch, span) in sequence {
            let got = shared.rasterize(ch, GlyphStyle::REGULAR, span);
            let fresh = build().rasterize(ch, GlyphStyle::REGULAR, span);
            assert!(got.is_some(), "{ch:?}");
            assert_eq!(got, fresh, "{ch:?} sur {span}");
        }
    }

    /// Une icône étroite (au plus une cellule) reste centrée dans sa
    /// cellule même quand elle a le droit de déborder.
    #[rstest::rstest]
    fn une_icone_etroite_est_centree_dans_une_cellule(#[values(1, 2)] span: u8) {
        let (mut r, _) = with_fallback(&['\u{E0A0}']);
        let m = r.metrics();
        let g = r
            .rasterize('\u{E0A0}', GlyphStyle::REGULAR, span)
            .expect("icône");
        assert!(g.width as f32 <= m.width, "{g:?}");
        let center = g.left as f32 + g.width as f32 / 2.0;
        assert!((center - m.width / 2.0).abs() <= 1.0, "{g:?} / {m:?}");
    }
}
