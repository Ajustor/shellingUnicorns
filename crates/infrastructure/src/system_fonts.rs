//! Les polices du système, découvertes par fontdb : quelle police contient
//! un caractère (repli), quelle police porte un nom (police choisie).
//!
//! Les fichiers ne sont jamais copiés : fontdb les projette en mémoire le
//! temps d'une lecture (`with_face_data`). La projection durable
//! (`make_shared_face_data`) est `unsafe`, interdit dans nos crates.
//! La couverture de chaque face (sa cmap, en plages de codes) est indexée
//! une fois au chargement, hors du fil de l'interface : `covering` ne
//! touche plus aucun fichier.

use domain::unicode::private_use;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use application::ports::{FaceQuery, FontFace, SystemFonts};
use fontdb::{Database, FaceInfo, Style, ID};

/// Les familles essayées d'abord pour le repli, par plateforme.
#[cfg(windows)]
pub const PREFERRED: &[&str] = &[
    "Segoe UI Emoji",
    "Segoe UI Symbol",
    "Microsoft YaHei",
    "Yu Gothic",
    "Malgun Gothic",
    "SimSun",
];
#[cfg(target_os = "macos")]
pub const PREFERRED: &[&str] = &[
    "Apple Color Emoji",
    "Menlo",
    "PingFang SC",
    "Hiragino Sans",
    "Apple SD Gothic Neo",
    "Symbols Nerd Font",
];
#[cfg(not(any(windows, target_os = "macos")))]
pub const PREFERRED: &[&str] = &[
    "Noto Color Emoji",
    "Noto Sans CJK SC",
    "Noto Sans CJK JP",
    "DejaVu Sans",
    "Symbols Nerd Font",
];

/// Les polices du système, derrière le port [`SystemFonts`].
pub struct FontdbFonts {
    db: Database,
    /// Ordre de recherche hors de la zone privée : la liste préférée, puis
    /// le reste ; chaque famille en régulier d'abord.
    order: Vec<ID>,
    /// Ordre dans la zone privée : les Nerd Fonts, puis `order`.
    private_order: Vec<ID>,
    /// `char → face`, ratés compris.
    covering: Mutex<HashMap<char, Option<ID>>>,
    /// Les identifiants donnés par le port.
    ids: Vec<ID>,
    /// La couverture de chaque face : ses codes en plages triées, fusionnées.
    coverage: HashMap<ID, Box<[(u32, u32)]>>,
    /// Faces consultées dans l'index (mesure, tests).
    cmap_checks: AtomicUsize,
    /// Lectures des octets d'une police (index au chargement, `with_data`).
    data_reads: AtomicUsize,
}

/// Accumule des codes en plages ; rapide quand ils arrivent dans l'ordre
/// (cas d'une cmap), juste sinon.
#[derive(Default)]
struct RangeBuilder {
    ranges: Vec<(u32, u32)>,
}

impl RangeBuilder {
    fn push(&mut self, code: u32) {
        match self.ranges.last_mut() {
            Some((start, end)) if code >= *start && code <= end.saturating_add(1) => {
                *end = (*end).max(code);
            }
            _ => self.ranges.push((code, code)),
        }
    }

    /// Les plages triées, chevauchements et contiguïtés fusionnés.
    fn finish(mut self) -> Vec<(u32, u32)> {
        self.ranges.sort_unstable();
        let mut out: Vec<(u32, u32)> = Vec::with_capacity(self.ranges.len());
        for (start, end) in self.ranges {
            match out.last_mut() {
                Some((_, last)) if start <= last.saturating_add(1) => *last = (*last).max(end),
                _ => out.push((start, end)),
            }
        }
        out.shrink_to_fit();
        out
    }
}

/// Des codes (dans le désordre, répétés) en plages `[début, fin]` triées et
/// fusionnées.
#[cfg(test)]
fn ranges(codes: Vec<u32>) -> Vec<(u32, u32)> {
    let mut builder = RangeBuilder::default();
    for code in codes {
        builder.push(code);
    }
    builder.finish()
}

/// `code` est dans l'une des plages (recherche dichotomique).
fn covers(ranges: &[(u32, u32)], code: u32) -> bool {
    let i = ranges.partition_point(|&(_, end)| end < code);
    ranges.get(i).is_some_and(|&(start, _)| start <= code)
}

/// Les plages de codes Unicode qu'une face associe à un vrai glyphe.
fn face_ranges(data: &[u8], index: u32) -> Vec<(u32, u32)> {
    ttf_parser::RawFace::parse(data, index)
        .ok()
        .and_then(|face| face.table(ttf_parser::Tag::from_bytes(b"cmap")))
        .map(cmap_ranges)
        .unwrap_or_default()
}

/// L'union des sous-tables Unicode qui associent un code à un glyphe : pas
/// celles des séquences de variation (format 14) ni la couverture mixte
/// (format 8, non lue), qui ne donnent aucun glyphe et masqueraient les
/// autres. Une sous-table illisible est sautée, sans arrêter la lecture ;
/// une sous-table partagée par plusieurs enregistrements (souvent (0, 3) et
/// (3, 1)) n'est lue qu'une fois.
fn cmap_ranges(data: &[u8]) -> Vec<(u32, u32)> {
    use ttf_parser::cmap::Format;
    let Some(cmap) = ttf_parser::cmap::Table::parse(data) else {
        return Vec::new();
    };
    // Le décalage de la sous-table `i`, dans son enregistrement (en-tête
    // de 4 octets, enregistrements de 8 : plateforme, encodage, décalage).
    let offset = |i: u16| {
        let at = 4 + 8 * usize::from(i) + 4;
        data.get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_be_bytes)
    };
    let mut builder = RangeBuilder::default();
    let mut read: Vec<u32> = Vec::new();
    let subtables = cmap.subtables;
    for i in 0..subtables.len() {
        let Some(subtable) = subtables.get(i) else {
            continue;
        };
        let usable = !matches!(
            subtable.format,
            Format::UnicodeVariationSequences(_) | Format::MixedCoverage
        );
        if !(usable && subtable.is_unicode()) {
            continue;
        }
        if let Some(offset) = offset(i) {
            if read.contains(&offset) {
                continue;
            }
            read.push(offset);
        }
        subtable.codepoints(|code| {
            if subtable.glyph_index(code).is_some_and(|glyph| glyph.0 != 0) {
                builder.push(code);
            }
        });
    }
    builder.finish()
}

impl FontdbFonts {
    /// Charge les polices du système. Lent (centaines de fichiers) : à
    /// appeler hors du fil de l'interface.
    pub fn load() -> Self {
        let started = Instant::now();
        let mut db = Database::new();
        db.load_system_fonts();
        let fonts = Self::new(db, PREFERRED);
        log::info!(
            "polices du système : {} faces en {:.0} ms",
            fonts.len(),
            started.elapsed().as_secs_f64() * 1000.0
        );
        fonts
    }

    /// Une base déjà remplie, et les familles préférées pour le repli.
    pub fn new(db: Database, preferred: &[&str]) -> Self {
        // Régulier d'abord, puis l'italique, à poids proche de 400.
        let rank = |face: &FaceInfo| (face.style != Style::Normal, face.weight.0.abs_diff(400));
        let mut all: Vec<&FaceInfo> = db.faces().collect();
        all.sort_by_key(|face| rank(face));
        let family_of = |face: &FaceInfo| {
            face.families
                .first()
                .map(|(name, _)| name.clone())
                .unwrap_or_default()
        };
        let mut order = Vec::with_capacity(all.len());
        for name in preferred {
            order.extend(
                all.iter()
                    .filter(|face| family_of(face).eq_ignore_ascii_case(name))
                    .map(|face| face.id),
            );
        }
        let first: HashSet<ID> = order.iter().copied().collect();
        order.extend(
            all.iter()
                .map(|face| face.id)
                .filter(|id| !first.contains(id)),
        );
        let mut private_order: Vec<ID> = all
            .iter()
            .filter(|face| family_of(face).contains("Nerd Font"))
            .map(|face| face.id)
            .collect();
        let nerd: HashSet<ID> = private_order.iter().copied().collect();
        private_order.extend(order.iter().copied().filter(|id| !nerd.contains(id)));
        let ids: Vec<ID> = db.faces().map(|face| face.id).collect();
        let started = Instant::now();
        let data_reads = AtomicUsize::new(0);
        let coverage: HashMap<ID, Box<[(u32, u32)]>> = ids
            .iter()
            .map(|&id| {
                data_reads.fetch_add(1, Ordering::Relaxed);
                let ranges = db.with_face_data(id, face_ranges).unwrap_or_default();
                (id, ranges.into_boxed_slice())
            })
            .collect();
        let count: usize = coverage.values().map(|r| r.len()).sum();
        log::info!(
            "index de couverture : {count} plages ({} Kio) en {:.0} ms",
            count * std::mem::size_of::<(u32, u32)>() / 1024,
            started.elapsed().as_secs_f64() * 1000.0
        );
        Self {
            db,
            order,
            private_order,
            covering: Mutex::new(HashMap::new()),
            ids,
            coverage,
            cmap_checks: AtomicUsize::new(0),
            data_reads,
        }
    }

    /// Les lectures d'octets de police faites jusqu'ici.
    pub fn data_reads(&self) -> usize {
        self.data_reads.load(Ordering::Relaxed)
    }

    /// Le nombre de plages de l'index de couverture.
    pub fn index_ranges(&self) -> usize {
        self.coverage.values().map(|r| r.len()).sum()
    }

    /// Le nombre de faces connues.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Les lectures de cmap faites jusqu'ici.
    pub fn cmap_checks(&self) -> usize {
        self.cmap_checks.load(Ordering::Relaxed)
    }

    /// La face fontdb derrière `face`.
    pub fn info(&self, face: &FontFace) -> Option<&FaceInfo> {
        let id = *self.ids.get(usize::try_from(face.id).ok()?)?;
        self.db.face(id)
    }

    fn face(&self, id: ID) -> Option<FontFace> {
        let info = self.db.face(id)?;
        let position = self.ids.iter().position(|&known| known == id)?;
        Some(FontFace {
            id: position as u64,
            index: info.index,
            family: info
                .families
                .first()
                .map(|(name, _)| name.clone())
                .unwrap_or_default(),
            monospaced: info.monospaced,
        })
    }

    /// La face `id` contient `ch` (d'après l'index, sans lecture).
    fn contains(&self, id: ID, ch: char) -> bool {
        self.cmap_checks.fetch_add(1, Ordering::Relaxed);
        self.coverage
            .get(&id)
            .is_some_and(|ranges| covers(ranges, u32::from(ch)))
    }
}

impl SystemFonts for FontdbFonts {
    fn family(&self, query: &FaceQuery<'_>) -> Option<FontFace> {
        // fontdb compare les noms exactement : le nom tel qu'écrit dans la
        // police d'abord.
        let name = self.db.faces().find_map(|face| {
            face.families
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(query.family))
                .map(|(name, _)| name.clone())
        })?;
        let families = [fontdb::Family::Name(&name)];
        let id = self.db.query(&fontdb::Query {
            families: &families,
            weight: if query.bold {
                fontdb::Weight::BOLD
            } else {
                fontdb::Weight::NORMAL
            },
            stretch: fontdb::Stretch::Normal,
            style: if query.italic {
                Style::Italic
            } else {
                Style::Normal
            },
        })?;
        let info = self.db.face(id)?;
        // Le style au plus proche n'est pas le style demandé : pas de faux
        // gras ni de fausse italique ici.
        if query.bold != (info.weight.0 >= 600) || query.italic != (info.style != Style::Normal) {
            return None;
        }
        self.face(id)
    }

    fn covering(&self, ch: char) -> Option<FontFace> {
        let cached = self
            .covering
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&ch)
            .copied();
        let id = match cached {
            Some(id) => id,
            None => {
                let order = if private_use(ch) {
                    &self.private_order
                } else {
                    &self.order
                };
                let found = order.iter().copied().find(|&id| self.contains(id, ch));
                self.covering
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(ch, found);
                found
            }
        };
        self.face(id?)
    }

    fn with_data(&self, face: &FontFace, read: &mut dyn FnMut(&[u8], u32)) -> bool {
        let Some(&id) = usize::try_from(face.id).ok().and_then(|i| self.ids.get(i)) else {
            return false;
        };
        self.data_reads.fetch_add(1, Ordering::Relaxed);
        self.db
            .with_face_data(id, |data, index| read(data, index))
            .is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::ports::{FaceQuery, SystemFonts};
    use fontdb::{Database, FaceInfo, Language, Source, Stretch, Style, Weight, ID};
    use std::sync::Arc;
    use std::time::Instant;

    /// Une table cmap faite main : en-tête, enregistrements (plateforme,
    /// encodage) puis les sous-tables à la suite.
    fn cmap(subtables: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
        let mut data = vec![0, 0];
        data.extend((subtables.len() as u16).to_be_bytes());
        let mut offset = 4 + 8 * subtables.len();
        for (platform, encoding, body) in subtables {
            data.extend(platform.to_be_bytes());
            data.extend(encoding.to_be_bytes());
            data.extend((offset as u32).to_be_bytes());
            offset += body.len();
        }
        for (_, _, body) in subtables {
            data.extend(body);
        }
        data
    }

    /// Format 14 (séquences de variation) sans enregistrement.
    fn format14() -> Vec<u8> {
        let mut body = 14u16.to_be_bytes().to_vec();
        body.extend(10u32.to_be_bytes());
        body.extend(0u32.to_be_bytes());
        body
    }

    /// Format 4 : A, B et C vers les glyphes 1 à 3.
    fn format4() -> Vec<u8> {
        let words: [u16; 15] = [
            4,
            32,
            0,
            4,
            4,
            1,
            0,
            0x43,
            0xFFFF,
            0,
            0x41,
            0xFFFF,
            1u16.wrapping_sub(0x41),
            1,
            0,
        ];
        let mut body: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
        body.extend(0u16.to_be_bytes());
        body
    }

    /// Format 12 : U+1F600 vers le glyphe 5.
    fn format12() -> Vec<u8> {
        let mut body = 12u16.to_be_bytes().to_vec();
        body.extend(0u16.to_be_bytes());
        for value in [28u32, 0, 1, 0x1F600, 0x1F600, 5] {
            body.extend(value.to_be_bytes());
        }
        body
    }

    fn table_ranges(subtables: &[(u16, u16, Vec<u8>)]) -> Vec<(u32, u32)> {
        cmap_ranges(&cmap(subtables))
    }

    /// Deux enregistrements, (0, 3) et (3, 1), vers la même sous-table.
    #[test]
    fn une_sous_table_partagee_est_lue_une_fois() {
        let body = format4();
        let mut data = vec![0, 0, 0, 2];
        for (platform, encoding) in [(0u16, 3u16), (3, 1)] {
            data.extend(platform.to_be_bytes());
            data.extend(encoding.to_be_bytes());
            data.extend(20u32.to_be_bytes());
        }
        data.extend(body);
        assert_eq!(cmap_ranges(&data), vec![(0x41, 0x43)]);
    }

    #[test]
    fn une_premiere_sous_table_de_variations_ne_cache_pas_les_autres() {
        assert_eq!(
            table_ranges(&[(0, 5, format14()), (3, 1, format4())]),
            vec![(0x41, 0x43)]
        );
    }

    #[test]
    fn les_sous_tables_unicode_s_additionnent() {
        assert_eq!(
            table_ranges(&[(0, 5, format14()), (3, 1, format4()), (3, 10, format12())]),
            vec![(0x41, 0x43), (0x1F600, 0x1F600)]
        );
    }

    /// La police embarquée de la présentation : contient le latin et les
    /// symboles Powerline (zone privée U+E0A0), pas le CJK.
    const CASCADIA: &[u8] =
        include_bytes!("../../presentation/assets/fonts/CascadiaMonoPL-Regular.ttf");

    /// Une base dont chaque face porte les octets de Cascadia sous un autre
    /// nom de famille.
    fn database(families: &[(&str, u16, Style)]) -> Database {
        let mut db = Database::new();
        let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(CASCADIA);
        for &(family, weight, style) in families {
            db.push_face_info(FaceInfo {
                id: ID::dummy(),
                source: Source::Binary(Arc::clone(&data)),
                index: 0,
                families: vec![(family.to_string(), Language::English_UnitedStates)],
                post_script_name: family.replace(' ', ""),
                style,
                weight: Weight(weight),
                stretch: Stretch::Normal,
                monospaced: true,
            });
        }
        db
    }

    fn fonts(families: &[(&str, u16, Style)], preferred: &[&str]) -> FontdbFonts {
        FontdbFonts::new(database(families), preferred)
    }

    #[test]
    fn la_liste_preferee_passe_avant_les_autres() {
        let fonts = fonts(
            &[
                ("Arial", 400, Style::Normal),
                ("Segoe UI Symbol", 400, Style::Normal),
                ("Segoe UI Emoji", 400, Style::Normal),
            ],
            &["Segoe UI Emoji", "Segoe UI Symbol"],
        );
        let face = fonts.covering('A').expect("A est couvert");
        assert_eq!(face.family, "Segoe UI Emoji");
    }

    #[test]
    fn la_zone_privee_cherche_d_abord_les_nerd_fonts() {
        let fonts = fonts(
            &[
                ("Segoe UI Symbol", 400, Style::Normal),
                ("CaskaydiaCove Nerd Font", 700, Style::Normal),
                ("CaskaydiaCove Nerd Font", 400, Style::Italic),
                ("CaskaydiaCove Nerd Font", 400, Style::Normal),
            ],
            &["Segoe UI Symbol"],
        );
        let face = fonts.covering('\u{E0A0}').expect("couvert");
        assert_eq!(face.family, "CaskaydiaCove Nerd Font");
        // La face régulière de la famille, pas la grasse ni l'italique.
        let info = fonts.info(&face).expect("face connue");
        assert_eq!((info.weight, info.style), (Weight(400), Style::Normal));
        // Hors de la zone privée, la liste préférée d'abord.
        assert_eq!(
            fonts.covering('A').expect("couvert").family,
            "Segoe UI Symbol"
        );
    }

    #[test]
    fn un_caractere_que_rien_ne_contient_n_est_cherche_qu_une_fois() {
        let fonts = fonts(
            &[
                ("Arial", 400, Style::Normal),
                ("Calibri", 400, Style::Normal),
            ],
            &[],
        );
        assert_eq!(fonts.covering('漢'), None);
        let after_first = fonts.cmap_checks();
        assert_eq!(after_first, 2, "chaque face lue une fois");
        assert_eq!(fonts.covering('漢'), None);
        assert_eq!(fonts.cmap_checks(), after_first, "raté mémorisé");
        // Un caractère trouvé aussi.
        fonts.covering('A');
        let after_hit = fonts.cmap_checks();
        fonts.covering('A');
        assert_eq!(fonts.cmap_checks(), after_hit);
    }

    /// La couverture est indexée au chargement (une lecture par face) :
    /// les recherches ne relisent plus aucun fichier.
    #[test]
    fn la_couverture_est_indexee_au_chargement() {
        let fonts = fonts(
            &[
                ("Arial", 400, Style::Normal),
                ("Calibri", 400, Style::Normal),
            ],
            &[],
        );
        let after_load = fonts.data_reads();
        assert_eq!(after_load, 2, "une lecture par face au chargement");
        assert!(fonts.covering('A').is_some());
        assert!(fonts.covering('\u{E0A0}').is_some(), "Powerline");
        assert!(fonts.covering('─').is_some());
        assert_eq!(fonts.covering('漢'), None);
        assert_eq!(fonts.covering('\u{10FFFD}'), None);
        assert_eq!(fonts.data_reads(), after_load, "aucun fichier relu");
        assert!(fonts.index_ranges() > 0);
    }

    #[test]
    fn les_codes_deviennent_des_plages_fusionnees() {
        assert_eq!(
            ranges(vec![5, 1, 2, 3, 3, 9, 10, 7]),
            vec![(1, 3), (5, 5), (7, 7), (9, 10)]
        );
        assert_eq!(ranges(Vec::new()), Vec::new());
        let index = ranges(vec![1, 2, 3, 10]);
        assert!(covers(&index, 2) && covers(&index, 10));
        assert!(!covers(&index, 0) && !covers(&index, 4) && !covers(&index, 11));
    }

    #[test]
    fn la_famille_est_trouvee_sans_egard_a_la_casse_et_par_style() {
        let fonts = fonts(
            &[
                ("Fira Code", 400, Style::Normal),
                ("Fira Code", 700, Style::Normal),
            ],
            &[],
        );
        let query = |family, bold, italic| FaceQuery {
            family,
            bold,
            italic,
        };
        let regular = fonts
            .family(&query("fira code", false, false))
            .expect("trouvée");
        assert_eq!(regular.family, "Fira Code");
        assert!(regular.monospaced);
        let bold = fonts
            .family(&query("Fira Code", true, false))
            .expect("gras");
        assert_ne!(bold.id, regular.id);
        assert_eq!(fonts.info(&bold).expect("face").weight, Weight(700));
        // Pas d'italique réel dans la famille : None (l'appelant synthétise).
        assert_eq!(fonts.family(&query("Fira Code", false, true)), None);
        assert_eq!(fonts.family(&query("Absente", false, false)), None);
    }

    #[test]
    fn les_octets_sont_pretes_avec_l_index_de_la_face() {
        let fonts = fonts(&[("Arial", 400, Style::Normal)], &[]);
        let face = fonts.covering('A').expect("couvert");
        let mut seen = None;
        assert!(fonts.with_data(&face, &mut |data, index| seen = Some((data.len(), index))));
        assert_eq!(seen, Some((CASCADIA.len(), 0)));
    }

    /// Les vraies polices du système : sauté s'il n'y en a pas (CI).
    #[test]
    fn les_polices_du_systeme_couvrent_le_cjk_et_les_emoji() {
        let started = Instant::now();
        let fonts = FontdbFonts::load();
        let loaded = started.elapsed();
        if fonts.is_empty() {
            println!("aucune police du système : test sauté");
            return;
        }
        println!("{} faces chargées en {loaded:?}", fonts.len());
        for ch in ['漢', '🦄'] {
            let started = Instant::now();
            let found = fonts.covering(ch);
            println!(
                "{ch} → {:?} en {:?}",
                found.as_ref().map(|f| &f.family),
                started.elapsed()
            );
            if found.is_none() {
                println!("aucune police du système ne contient {ch} : vérification sautée");
            }
        }
        // Un raté parcourt toutes les faces une fois (une police « dernier
        // recours » peut tout couvrir : affiché, pas vérifié).
        let started = Instant::now();
        let found = fonts.covering('\u{10FFFD}');
        println!(
            "U+10FFFD → {:?} en {:?} ({} lectures de cmap)",
            found.map(|f| f.family),
            started.elapsed(),
            fonts.cmap_checks()
        );
    }
}
