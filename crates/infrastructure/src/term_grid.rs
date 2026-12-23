//! Copie des lignes visibles d'un `Term` d'alacritty dans un `GridBuffer`.
//! Les types d'alacritty ne sortent pas de ce module et de `local_session`.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Dimensions, Scroll as AlacScroll};
use alacritty_terminal::index::{Column, Point, Side as AlacSide};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{point_to_viewport, viewport_to_point, Config, TermMode};
use alacritty_terminal::vte::ansi::{
    Color, CursorShape as AlacShape, CursorStyle as AlacStyle, NamedColor,
};
use alacritty_terminal::Term;
use application::grid::{Cell, CellColor, CellFlags, CursorShape, GridBuffer, ScrollState};
use domain::color::Rgb;
use domain::cursor::CursorStyle;
use domain::grid::GridSize;
use domain::view::{Scroll, SelectKind, SelectOp, Side, ViewPoint};
use domain::vt::{MouseTracking, TermModes};

/// La taille d'un terminal, en cellules, pour alacritty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TermDims {
    pub cols: usize,
    pub rows: usize,
}

impl TermDims {
    pub fn of(size: GridSize) -> Self {
        Self {
            cols: usize::from(size.cols.max(1)),
            rows: usize::from(size.rows.max(1)),
        }
    }
}

impl Dimensions for TermDims {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

fn clamp(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX).max(1)
}

/// La couleur symbolique, et si elle demande l'atténuation (`Dim*`).
fn map_color(color: Color) -> (CellColor, bool) {
    match color {
        Color::Spec(rgb) => (
            CellColor::Rgb(Rgb {
                r: rgb.r,
                g: rgb.g,
                b: rgb.b,
            }),
            false,
        ),
        Color::Indexed(i) => (CellColor::Indexed(i), false),
        Color::Named(named) => match named {
            NamedColor::Foreground
            | NamedColor::Background
            | NamedColor::Cursor
            | NamedColor::BrightForeground => (CellColor::Default, false),
            NamedColor::DimForeground => (CellColor::Default, true),
            NamedColor::DimBlack => (CellColor::Indexed(0), true),
            NamedColor::DimRed => (CellColor::Indexed(1), true),
            NamedColor::DimGreen => (CellColor::Indexed(2), true),
            NamedColor::DimYellow => (CellColor::Indexed(3), true),
            NamedColor::DimBlue => (CellColor::Indexed(4), true),
            NamedColor::DimMagenta => (CellColor::Indexed(5), true),
            NamedColor::DimCyan => (CellColor::Indexed(6), true),
            NamedColor::DimWhite => (CellColor::Indexed(7), true),
            // Black (0) … BrightWhite (15).
            other => (
                CellColor::Indexed(u8::try_from(other as usize).unwrap_or(7)),
                false,
            ),
        },
    }
}

fn map_flags(flags: Flags) -> CellFlags {
    let pairs = [
        (Flags::BOLD, CellFlags::BOLD),
        (Flags::ITALIC, CellFlags::ITALIC),
        (Flags::ALL_UNDERLINES, CellFlags::UNDERLINE),
        (Flags::INVERSE, CellFlags::INVERSE),
        (Flags::DIM, CellFlags::DIM),
        (Flags::STRIKEOUT, CellFlags::STRIKE),
        (Flags::HIDDEN, CellFlags::HIDDEN),
        (Flags::WIDE_CHAR, CellFlags::WIDE),
        // Pas `LEADING_WIDE_CHAR_SPACER` : c'est la case vide laissée en fin
        // de ligne quand un caractère large passe à la ligne suivante, pas
        // la moitié droite d'un caractère large.
        (Flags::WIDE_CHAR_SPACER, CellFlags::WIDE_SPACER),
    ];
    let mut out = CellFlags::empty();
    for (theirs, ours) in pairs {
        if flags.intersects(theirs) {
            out.insert(ours);
        }
    }
    out
}

/// Les modes du terminal, traduits d'alacritty. Les trois modes de suivi
/// de la souris s'excluent chez alacritty ; par prudence, le plus large
/// l'emporte.
pub(crate) fn modes<L>(term: &Term<L>) -> TermModes {
    let mode = *term.mode();
    let mouse = if mode.contains(TermMode::MOUSE_MOTION) {
        MouseTracking::Motion
    } else if mode.contains(TermMode::MOUSE_DRAG) {
        MouseTracking::Drag
    } else if mode.contains(TermMode::MOUSE_REPORT_CLICK) {
        MouseTracking::Click
    } else {
        MouseTracking::Off
    };
    TermModes {
        app_cursor: mode.contains(TermMode::APP_CURSOR),
        app_keypad: mode.contains(TermMode::APP_KEYPAD),
        mouse,
        sgr_mouse: mode.contains(TermMode::SGR_MOUSE),
        utf8_mouse: mode.contains(TermMode::UTF8_MOUSE),
        bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
        focus_events: mode.contains(TermMode::FOCUS_IN_OUT),
        alt_screen: mode.contains(TermMode::ALT_SCREEN),
        alternate_scroll: mode.contains(TermMode::ALTERNATE_SCROLL),
        line_feed: mode.contains(TermMode::LINE_FEED_NEW_LINE),
    }
}

const APP_CURSOR: u32 = 1;
const APP_KEYPAD: u32 = 1 << 1;
const SGR_MOUSE: u32 = 1 << 2;
const UTF8_MOUSE: u32 = 1 << 3;
const BRACKETED_PASTE: u32 = 1 << 4;
const FOCUS_EVENTS: u32 = 1 << 5;
const ALT_SCREEN: u32 = 1 << 6;
const ALTERNATE_SCROLL: u32 = 1 << 7;
/// Deux bits pour le suivi de la souris.
const MOUSE_SHIFT: u32 = 8;
/// Après les deux bits de la souris.
const LINE_FEED: u32 = 1 << 10;

/// Les modes dans un mot, pour les publier dans un atomique.
pub(crate) fn pack_modes(modes: TermModes) -> u32 {
    let flags = [
        (modes.app_cursor, APP_CURSOR),
        (modes.app_keypad, APP_KEYPAD),
        (modes.sgr_mouse, SGR_MOUSE),
        (modes.utf8_mouse, UTF8_MOUSE),
        (modes.bracketed_paste, BRACKETED_PASTE),
        (modes.focus_events, FOCUS_EVENTS),
        (modes.alt_screen, ALT_SCREEN),
        (modes.alternate_scroll, ALTERNATE_SCROLL),
        (modes.line_feed, LINE_FEED),
    ];
    let mouse = match modes.mouse {
        MouseTracking::Off => 0,
        MouseTracking::Click => 1,
        MouseTracking::Drag => 2,
        MouseTracking::Motion => 3,
    };
    flags
        .iter()
        .filter(|(on, _)| *on)
        .fold(mouse << MOUSE_SHIFT, |bits, (_, bit)| bits | bit)
}

/// L'inverse de [`pack_modes`].
pub(crate) fn unpack_modes(bits: u32) -> TermModes {
    let on = |bit: u32| bits & bit != 0;
    TermModes {
        app_cursor: on(APP_CURSOR),
        app_keypad: on(APP_KEYPAD),
        mouse: match (bits >> MOUSE_SHIFT) & 3 {
            1 => MouseTracking::Click,
            2 => MouseTracking::Drag,
            3 => MouseTracking::Motion,
            _ => MouseTracking::Off,
        },
        sgr_mouse: on(SGR_MOUSE),
        utf8_mouse: on(UTF8_MOUSE),
        bracketed_paste: on(BRACKETED_PASTE),
        focus_events: on(FOCUS_EVENTS),
        alt_screen: on(ALT_SCREEN),
        alternate_scroll: on(ALTERNATE_SCROLL),
        line_feed: on(LINE_FEED),
    }
}

/// Déplace la vue dans l'historique.
pub(crate) fn scroll<L: EventListener>(term: &mut Term<L>, scroll: Scroll) {
    term.scroll_display(match scroll {
        Scroll::Lines(n) => AlacScroll::Delta(n),
        Scroll::PageUp => AlacScroll::PageUp,
        Scroll::PageDown => AlacScroll::PageDown,
        Scroll::Top => AlacScroll::Top,
        Scroll::Bottom => AlacScroll::Bottom,
    });
}

/// Le point de la grille (historique compris) sous une cellule de la vue,
/// borné à la vue.
fn grid_point<L>(term: &Term<L>, at: ViewPoint) -> (Point, AlacSide) {
    let row = usize::from(at.row).min(term.screen_lines().saturating_sub(1));
    let col = usize::from(at.col).min(term.columns().saturating_sub(1));
    let point = viewport_to_point(term.grid().display_offset(), Point::new(row, Column(col)));
    let side = match at.side {
        Side::Left => AlacSide::Left,
        Side::Right => AlacSide::Right,
    };
    (point, side)
}

/// Commence, étend ou efface la sélection. Elle est gardée en coordonnées
/// de la grille : elle suit son contenu quand la vue ou le texte défilent.
pub(crate) fn select<L>(term: &mut Term<L>, op: SelectOp) {
    match op {
        SelectOp::Start { at, kind } => {
            let (point, side) = grid_point(term, at);
            let ty = match kind {
                SelectKind::Simple => SelectionType::Simple,
                SelectKind::Word => SelectionType::Semantic,
                SelectKind::Line => SelectionType::Lines,
                SelectKind::Block => SelectionType::Block,
            };
            term.selection = Some(Selection::new(ty, point, side));
        }
        SelectOp::Extend(at) => {
            let (point, side) = grid_point(term, at);
            if let Some(selection) = term.selection.as_mut() {
                selection.update(point, side);
            }
        }
        SelectOp::Clear => term.selection = None,
    }
}

/// Une sélection non vide existe (son étendue se calcule, sans le texte).
pub(crate) fn has_selection<L>(term: &Term<L>) -> bool {
    term.selection
        .as_ref()
        .is_some_and(|selection| selection.to_range(term).is_some())
}

/// Le texte sélectionné, lignes jointes par `\n`, sans blancs de fin de
/// ligne (alacritty en garde quand des cellules colorées les portent) ni
/// retour final (alacritty en ajoute un aux sélections de lignes). `None`
/// si la sélection est vide.
pub(crate) fn selection_text<L>(term: &Term<L>) -> Option<String> {
    let raw = term.selection_to_string()?;
    let text = raw
        .trim_end_matches('\n')
        .split('\n')
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    (!text.is_empty()).then_some(text)
}

/// La configuration d'un `Term` : son historique, et le curseur réglé
/// (celui que donne alacritty tant que le programme n'en demande pas, et
/// après DECSCUSR 0).
pub(crate) fn term_config(scrollback: usize, cursor: CursorStyle, blink: bool) -> Config {
    let shape = match cursor {
        CursorStyle::Block => AlacShape::Block,
        CursorStyle::Bar => AlacShape::Beam,
        CursorStyle::Underline => AlacShape::Underline,
    };
    Config {
        scrolling_history: scrollback,
        default_cursor_style: AlacStyle {
            shape,
            blinking: blink,
        },
        ..Config::default()
    }
}

/// La forme du curseur d'alacritty ; `None` : caché.
fn cursor_shape(shape: AlacShape) -> Option<CursorShape> {
    match shape {
        AlacShape::Block => Some(CursorShape::Block),
        AlacShape::Underline => Some(CursorShape::Underline),
        AlacShape::Beam => Some(CursorShape::Bar),
        AlacShape::HollowBlock => Some(CursorShape::HollowBlock),
        AlacShape::Hidden => None,
    }
}

/// Copie les lignes visibles et le curseur de `term` dans `grid`.
/// À appeler sous le verrou du `Term` : ne fait que copier.
pub(crate) fn snapshot<L: EventListener>(term: &Term<L>, grid: &mut GridBuffer) {
    let size = GridSize {
        cols: clamp(term.columns()),
        rows: clamp(term.screen_lines()),
    };
    if grid.size() == size {
        grid.clear();
    } else {
        grid.resize(size);
    }
    let blinking = term.cursor_style().blinking;
    let content = term.renderable_content();
    let offset = content.display_offset;
    grid.scroll = ScrollState {
        offset: u32::try_from(offset).unwrap_or(u32::MAX),
        history: u32::try_from(term.history_size()).unwrap_or(u32::MAX),
    };
    // Calculée une fois par instantané (`renderable_content` l'a fait).
    let selection = content.selection;
    for indexed in content.display_iter {
        let Some(point) = point_to_viewport(offset, indexed.point) else {
            continue;
        };
        let (Ok(row), Ok(col)) = (u16::try_from(point.line), u16::try_from(point.column.0)) else {
            continue;
        };
        if let Some(cell) = grid.cell_mut(row, col) {
            let (fg, dim) = map_color(indexed.cell.fg);
            let (bg, _) = map_color(indexed.cell.bg);
            let mut flags = map_flags(indexed.cell.flags);
            if dim {
                flags.insert(CellFlags::DIM);
            }
            let selected = selection.is_some_and(|range| {
                range.contains(indexed.point)
                    // La moitié droite d'un caractère large sélectionnée
                    // sélectionne le caractère.
                    || (indexed.cell.flags.contains(Flags::WIDE_CHAR)
                        && range.contains(Point::new(indexed.point.line, indexed.point.column + 1)))
            });
            if selected {
                flags.insert(CellFlags::SELECTED);
            }
            *cell = Cell {
                ch: indexed.cell.c,
                fg,
                bg,
                flags,
            };
        }
    }
    let cursor = content.cursor;
    grid.cursor.blinking = blinking;
    let shape = cursor_shape(cursor.shape);
    if let Some(shape) = shape {
        grid.cursor.shape = shape;
    }
    // Hors de la vue (historique remonté) : ni dessiné ni placé. Caché
    // (DECTCEM) : pas dessiné, mais sa case reste (l'IME s'y place).
    let in_view = point_to_viewport(offset, cursor.point).and_then(|point| {
        let row = u16::try_from(point.line).ok()?;
        let col = u16::try_from(point.column.0).ok()?;
        (row < size.rows && col < size.cols).then_some((row, col))
    });
    match in_view {
        Some((row, col)) => {
            grid.cursor.row = row;
            grid.cursor.col = col;
            grid.cursor.in_view = true;
            grid.cursor.visible = shape.is_some();
        }
        None => {
            grid.cursor.in_view = false;
            grid.cursor.visible = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::grid::Scroll;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
    use application::grid::{CellColor, CellFlags, CursorShape, ScrollState};
    use domain::color::Rgb;
    use domain::cursor::CursorStyle;

    fn term(cols: usize, rows: usize, bytes: &[u8]) -> Term<VoidListener> {
        let mut term = Term::new(Config::default(), &TermDims { cols, rows }, VoidListener);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut term, bytes);
        term
    }

    fn grid_of(term: &Term<VoidListener>) -> GridBuffer {
        let mut grid = GridBuffer::new(GridSize { cols: 1, rows: 1 });
        snapshot(term, &mut grid);
        grid
    }

    #[test]
    fn le_texte_arrive_dans_la_grille() {
        let grid = grid_of(&term(20, 3, b"bonjour\r\nlicorne"));
        assert_eq!(grid.size(), GridSize { cols: 20, rows: 3 });
        assert_eq!(grid.row_text(0), "bonjour");
        assert_eq!(grid.row_text(1), "licorne");
        assert_eq!((grid.cursor.row, grid.cursor.col), (1, 7));
        assert!(grid.cursor.visible);
    }

    #[test]
    fn les_couleurs_sont_symboliques() {
        let grid = grid_of(&term(
            20,
            1,
            b"\x1b[31;44ma\x1b[0mb\x1b[38;5;200mc\x1b[38;2;1;2;3md",
        ));
        let cell = |col| *grid.cell(0, col).expect("cellule");
        assert_eq!(cell(0).fg, CellColor::Indexed(1));
        assert_eq!(cell(0).bg, CellColor::Indexed(4));
        assert_eq!(cell(1).fg, CellColor::Default);
        assert_eq!(cell(1).bg, CellColor::Default);
        assert_eq!(cell(2).fg, CellColor::Indexed(200));
        assert_eq!(cell(3).fg, CellColor::Rgb(Rgb { r: 1, g: 2, b: 3 }));
    }

    #[test]
    fn les_attributs_suivent() {
        let grid = grid_of(&term(10, 1, b"\x1b[1;3;4;7;9ma\x1b[0m\x1b[2mb"));
        let a = grid.cell(0, 0).expect("cellule").flags;
        for flag in [
            CellFlags::BOLD,
            CellFlags::ITALIC,
            CellFlags::UNDERLINE,
            CellFlags::INVERSE,
            CellFlags::STRIKE,
        ] {
            assert!(a.contains(flag));
        }
        assert!(grid
            .cell(0, 1)
            .expect("cellule")
            .flags
            .contains(CellFlags::DIM));
    }

    #[test]
    fn un_caractere_large_occupe_deux_cellules() {
        let grid = grid_of(&term(10, 1, "a漢b".as_bytes()));
        assert!(grid
            .cell(0, 1)
            .expect("cellule")
            .flags
            .contains(CellFlags::WIDE));
        assert!(grid
            .cell(0, 2)
            .expect("cellule")
            .flags
            .contains(CellFlags::WIDE_SPACER));
        assert_eq!(grid.row_text(0), "a漢b");
    }

    #[test]
    fn la_forme_du_curseur_et_son_clignotement() {
        let grid = grid_of(&term(10, 1, b"\x1b[5 q"));
        assert_eq!(grid.cursor.shape, CursorShape::Bar);
        assert!(grid.cursor.blinking);
        let grid = grid_of(&term(10, 1, b"\x1b[?25l"));
        assert!(!grid.cursor.visible);
    }

    #[rstest::rstest]
    #[case(AlacShape::Block, Some(CursorShape::Block))]
    #[case(AlacShape::Underline, Some(CursorShape::Underline))]
    #[case(AlacShape::Beam, Some(CursorShape::Bar))]
    #[case(AlacShape::HollowBlock, Some(CursorShape::HollowBlock))]
    #[case(AlacShape::Hidden, None)]
    fn les_formes_du_curseur(#[case] shape: AlacShape, #[case] expected: Option<CursorShape>) {
        assert_eq!(cursor_shape(shape), expected);
    }

    fn feed_term(t: &mut Term<VoidListener>, bytes: &[u8]) {
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(t, bytes);
    }

    fn cursor_of(t: &Term<VoidListener>) -> (CursorShape, bool) {
        let grid = grid_of(t);
        (grid.cursor.shape, grid.cursor.blinking)
    }

    /// Le réglage `[cursor]` vaut tant que le programme ne demande rien,
    /// et de nouveau après DECSCUSR 0.
    #[test]
    fn le_curseur_regle_vaut_sans_demande_du_programme() {
        let config = term_config(100, CursorStyle::Bar, true);
        assert_eq!(config.scrolling_history, 100);
        let mut t = Term::new(config, &TermDims { cols: 10, rows: 2 }, VoidListener);
        assert_eq!(cursor_of(&t), (CursorShape::Bar, true));
        feed_term(&mut t, b"\x1b[2 q");
        assert_eq!(cursor_of(&t), (CursorShape::Block, false));
        feed_term(&mut t, b"\x1b[0 q");
        assert_eq!(cursor_of(&t), (CursorShape::Bar, true));
    }

    /// Changé à chaud, le réglage vaut tout de suite sans toucher à ce que
    /// le programme a demandé ni à l'historique.
    #[test]
    fn le_curseur_regle_change_a_chaud() {
        let mut t = Term::new(
            term_config(100, CursorStyle::Block, false),
            &TermDims { cols: 10, rows: 2 },
            VoidListener,
        );
        t.set_options(term_config(100, CursorStyle::Underline, true));
        assert_eq!(cursor_of(&t), (CursorShape::Underline, true));
        feed_term(&mut t, b"\x1b[6 q");
        t.set_options(term_config(100, CursorStyle::Block, false));
        assert_eq!(cursor_of(&t), (CursorShape::Bar, false));
    }

    #[test]
    fn le_curseur_hors_de_la_vue_est_cache() {
        let mut t = term(10, 3, b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7");
        assert!(grid_of(&t).cursor.visible);
        assert!(grid_of(&t).cursor.in_view);
        t.scroll_display(Scroll::Delta(3));
        let grid = grid_of(&t);
        assert_eq!(grid.row_text(0), "2");
        assert!(!grid.cursor.visible);
        // Sa case n'est pas dans la vue : rien ne s'y place (IME).
        assert!(!grid.cursor.in_view);
    }

    /// Caché (DECTCEM), le curseur garde sa vraie case : l'IME s'y place.
    #[test]
    fn le_curseur_cache_garde_sa_case() {
        let grid = grid_of(&term(10, 3, b"ab\r\ncde\x1b[?25l"));
        assert!(!grid.cursor.visible);
        assert!(grid.cursor.in_view);
        assert_eq!((grid.cursor.row, grid.cursor.col), (1, 3));
    }

    #[test]
    fn la_case_vide_avant_un_caractere_large_renvoye_a_la_ligne_n_est_pas_une_moitie() {
        let grid = grid_of(&term(4, 2, "abc漢".as_bytes()));
        let end = grid.cell(0, 3).expect("cellule").flags;
        assert!(!end.contains(CellFlags::WIDE_SPACER));
        assert!(!end.contains(CellFlags::WIDE));
        assert!(grid
            .cell(1, 0)
            .expect("cellule")
            .flags
            .contains(CellFlags::WIDE));
        assert_eq!(grid.row_text(1), "漢");
    }

    #[test]
    fn la_grille_suit_la_taille_du_terminal() {
        let mut t = term(10, 2, b"x");
        let mut grid = grid_of(&t);
        t.resize(TermDims { cols: 30, rows: 5 });
        snapshot(&t, &mut grid);
        assert_eq!(grid.size(), GridSize { cols: 30, rows: 5 });
        assert_eq!(grid.row_text(0), "x");
    }

    #[test]
    fn le_mode_curseur_application_se_lit() {
        assert!(!modes(&term(10, 1, b"")).app_cursor);
        assert!(modes(&term(10, 1, b"\x1b[?1h")).app_cursor);
    }

    // --- Jalon 4a : modes, défilement, sélection. ---

    use domain::view::{Scroll as ViewScroll, SelectKind, SelectOp, Side, ViewPoint};
    use domain::vt::MouseTracking;

    fn feed(t: &mut Term<VoidListener>, bytes: &[u8]) {
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(t, bytes);
    }

    fn at(row: u16, col: u16) -> ViewPoint {
        ViewPoint {
            row,
            col,
            side: Side::Left,
        }
    }

    fn at_right(row: u16, col: u16) -> ViewPoint {
        ViewPoint {
            row,
            col,
            side: Side::Right,
        }
    }

    #[test]
    fn un_terminal_neuf_a_le_defilement_alternatif() {
        // alacritty active ALTERNATE_SCROLL (1007) par défaut.
        let m = modes(&term(10, 1, b""));
        assert!(m.alternate_scroll);
        assert_eq!(m.mouse, MouseTracking::Off);
        assert!(!m.alt_screen && !m.bracketed_paste && !m.sgr_mouse);
    }

    #[rstest::rstest]
    #[case(b"\x1b[?1000h", MouseTracking::Click)]
    #[case(b"\x1b[?1002h", MouseTracking::Drag)]
    #[case(b"\x1b[?1003h", MouseTracking::Motion)]
    #[case(b"\x1b[?1003h\x1b[?1000h", MouseTracking::Click)]
    #[case(b"\x1b[?1000h\x1b[?1000l", MouseTracking::Off)]
    fn les_modes_souris(#[case] bytes: &[u8], #[case] expected: MouseTracking) {
        assert_eq!(modes(&term(10, 1, bytes)).mouse, expected);
    }

    #[test]
    fn les_autres_modes_se_lisent() {
        let m = modes(&term(
            10,
            1,
            b"\x1b[?1h\x1b=\x1b[?1006h\x1b[?2004h\x1b[?1004h\x1b[?1049h",
        ));
        assert!(m.app_cursor && m.app_keypad && m.sgr_mouse);
        assert!(m.bracketed_paste && m.focus_events && m.alt_screen);
        assert!(modes(&term(10, 1, b"\x1b[?1005h")).utf8_mouse);
        assert!(!modes(&term(10, 1, b"\x1b[?1007l")).alternate_scroll);
    }

    #[test]
    fn le_mode_lnm_se_lit() {
        assert!(!modes(&term(10, 1, b"")).line_feed);
        assert!(modes(&term(10, 1, b"\x1b[20h")).line_feed);
        assert!(!modes(&term(10, 1, b"\x1b[20h\x1b[20l")).line_feed);
    }

    #[test]
    fn les_modes_tiennent_dans_un_mot() {
        let all = [
            TermModes::OFF,
            TermModes {
                app_cursor: true,
                mouse: MouseTracking::Motion,
                utf8_mouse: true,
                alt_screen: true,
                ..TermModes::OFF
            },
            TermModes {
                app_keypad: true,
                mouse: MouseTracking::Drag,
                sgr_mouse: true,
                bracketed_paste: true,
                focus_events: true,
                alternate_scroll: true,
                ..TermModes::OFF
            },
            TermModes {
                mouse: MouseTracking::Click,
                ..TermModes::OFF
            },
            TermModes {
                line_feed: true,
                mouse: MouseTracking::Motion,
                ..TermModes::OFF
            },
        ];
        for m in all {
            assert_eq!(unpack_modes(pack_modes(m)), m);
        }
    }

    fn numbered(lines: usize) -> Vec<u8> {
        (0..lines)
            .map(|i| format!("l{i}"))
            .collect::<Vec<_>>()
            .join("\r\n")
            .into_bytes()
    }

    #[test]
    fn l_instantane_suit_le_defilement() {
        let mut t = term(10, 3, &numbered(10));
        let grid = grid_of(&t);
        assert_eq!(
            grid.scroll,
            ScrollState {
                offset: 0,
                history: 7
            }
        );
        scroll(&mut t, ViewScroll::Lines(2));
        let grid = grid_of(&t);
        assert_eq!(grid.scroll.offset, 2);
        assert_eq!(grid.row_text(0), "l5");
        scroll(&mut t, ViewScroll::Top);
        assert_eq!(grid_of(&t).scroll.offset, 7);
        scroll(&mut t, ViewScroll::PageDown);
        assert_eq!(grid_of(&t).scroll.offset, 4);
        scroll(&mut t, ViewScroll::Lines(-1));
        assert_eq!(grid_of(&t).scroll.offset, 3);
        scroll(&mut t, ViewScroll::PageUp);
        assert_eq!(grid_of(&t).scroll.offset, 6);
        scroll(&mut t, ViewScroll::Bottom);
        assert_eq!(grid_of(&t).scroll.offset, 0);
    }

    #[test]
    fn une_sortie_pendant_qu_on_est_remonte_garde_le_contenu() {
        let mut t = term(10, 3, &numbered(10));
        scroll(&mut t, ViewScroll::Lines(2));
        feed(&mut t, b"\r\nl10");
        let grid = grid_of(&t);
        assert_eq!(grid.scroll.offset, 3);
        assert_eq!(grid.row_text(0), "l5");
    }

    #[test]
    fn un_mot_se_selectionne_au_double_clic() {
        let mut t = term(20, 2, b"un deux trois");
        select(
            &mut t,
            SelectOp::Start {
                at: at(0, 4),
                kind: SelectKind::Word,
            },
        );
        assert_eq!(selection_text(&t).as_deref(), Some("deux"));
        assert!(has_selection(&t));
        let grid = grid_of(&t);
        let selected = |c| {
            grid.cell(0, c)
                .expect("cellule")
                .flags
                .contains(CellFlags::SELECTED)
        };
        assert!((3..7).all(selected));
        assert!(!selected(2) && !selected(7));
    }

    #[test]
    fn une_ligne_entiere_sans_blancs_ni_retour_final() {
        let mut t = term(20, 2, b"ab cd   \x1b[42m  \x1b[0m\r\nsuite");
        select(
            &mut t,
            SelectOp::Start {
                at: at(0, 1),
                kind: SelectKind::Line,
            },
        );
        assert_eq!(selection_text(&t).as_deref(), Some("ab cd"));
    }

    #[test]
    fn un_clic_simple_ne_selectionne_rien() {
        let mut t = term(20, 2, b"abc");
        select(
            &mut t,
            SelectOp::Start {
                at: at(0, 1),
                kind: SelectKind::Simple,
            },
        );
        assert_eq!(selection_text(&t), None);
        assert!(!has_selection(&t));
        assert!(!grid_of(&t)
            .cells()
            .iter()
            .any(|c| c.flags.contains(CellFlags::SELECTED)));
    }

    #[test]
    fn une_selection_simple_sur_deux_lignes() {
        let mut t = term(20, 3, b"abc def\r\nghi");
        select(
            &mut t,
            SelectOp::Start {
                at: at(0, 4),
                kind: SelectKind::Simple,
            },
        );
        select(&mut t, SelectOp::Extend(at_right(1, 1)));
        assert_eq!(selection_text(&t).as_deref(), Some("def\ngh"));
        select(&mut t, SelectOp::Clear);
        assert_eq!(selection_text(&t), None);
    }

    #[test]
    fn un_bloc_avec_alt() {
        let mut t = term(20, 3, b"abcdef\r\nghijkl");
        select(
            &mut t,
            SelectOp::Start {
                at: at(0, 1),
                kind: SelectKind::Block,
            },
        );
        select(&mut t, SelectOp::Extend(at_right(1, 2)));
        assert_eq!(selection_text(&t).as_deref(), Some("bc\nhi"));
    }

    #[test]
    fn la_selection_suit_la_vue_remontee() {
        let mut t = term(10, 3, &numbered(10));
        scroll(&mut t, ViewScroll::Lines(2));
        select(
            &mut t,
            SelectOp::Start {
                at: at(1, 0),
                kind: SelectKind::Line,
            },
        );
        assert_eq!(selection_text(&t).as_deref(), Some("l6"));
        let grid = grid_of(&t);
        assert!(grid
            .cell(1, 0)
            .expect("cellule")
            .flags
            .contains(CellFlags::SELECTED));
        // La sélection reste sur son contenu quand la vue bouge.
        scroll(&mut t, ViewScroll::Bottom);
        assert_eq!(selection_text(&t).as_deref(), Some("l6"));
    }

    #[test]
    fn hors_de_la_grille_le_point_est_borne() {
        let mut t = term(5, 2, b"abcde\r\nfghij");
        select(
            &mut t,
            SelectOp::Start {
                at: at(9, 99),
                kind: SelectKind::Line,
            },
        );
        assert_eq!(selection_text(&t).as_deref(), Some("fghij"));
    }

    /// Ce que fait alacritty d'une sélection quand la sortie la touche
    /// (constaté, pour le rapport du jalon) : du texte écrit par-dessus la
    /// garde ; un effacement de ligne ou d'écran qui la touche l'efface ;
    /// l'écran alternatif l'efface.
    #[test]
    fn ce_que_la_sortie_fait_de_la_selection() {
        let line = SelectOp::Start {
            at: at(0, 0),
            kind: SelectKind::Line,
        };
        let mut t = term(20, 3, b"abc\r\ndef");
        select(&mut t, line);
        feed(&mut t, b"\x1b[1;1HXYZ");
        assert_eq!(
            selection_text(&t).as_deref(),
            Some("XYZ"),
            "écrit par-dessus"
        );

        let mut t = term(20, 3, b"abc\r\ndef");
        select(&mut t, line);
        feed(&mut t, b"\x1b[1;1H\x1b[2K");
        assert_eq!(selection_text(&t), None, "ligne effacée");

        let mut t = term(20, 3, b"abc\r\ndef");
        select(&mut t, line);
        feed(&mut t, b"\x1b[2J");
        assert_eq!(selection_text(&t), None, "écran effacé");

        let mut t = term(20, 3, b"abc\r\ndef");
        select(&mut t, line);
        feed(&mut t, b"\x1b[?1049h");
        assert_eq!(selection_text(&t), None, "écran alternatif");

        let mut t = term(20, 3, b"abc\r\ndef");
        select(&mut t, line);
        feed(&mut t, b"\r\n1\r\n2\r\n3");
        assert_eq!(
            selection_text(&t).as_deref(),
            Some("abc"),
            "défile avec le texte"
        );
    }
}
