//! La souris sur la grille, sans winit : pixel → cellule, clics multiples,
//! molette, et l'aiguillage d'un événement vers l'application (souris
//! suivie) ou vers la sélection et le défilement locaux.

use std::time::{Duration, Instant};

use domain::grid::GridSize;
use domain::keys::Mods;
use domain::view::{SelectKind, SelectOp, Side, ViewPoint};
use domain::vt::{
    mouse_reported, wheel_route, MouseAction, MouseButton, MouseInput, MouseTracking, TermModes,
    WheelRoute,
};

/// Délai maximal entre deux clics d'un double ou triple clic.
const MULTI_CLICK: Duration = Duration::from_millis(400);

/// Lignes par cran de molette.
const LINES_PER_NOTCH_INT: i32 = 3;
const LINES_PER_NOTCH: f32 = LINES_PER_NOTCH_INT as f32;

/// Où est la grille, en pixels physiques.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridGeometry {
    /// Le coin haut gauche de la première cellule.
    pub origin: [f32; 2],
    /// Largeur et hauteur d'une cellule.
    pub cell: [f32; 2],
    pub size: GridSize,
}

impl GridGeometry {
    fn extent(&self) -> [f32; 2] {
        [
            f32::from(self.size.cols) * self.cell[0],
            f32::from(self.size.rows) * self.cell[1],
        ]
    }

    /// `pos` est sur une cellule de la grille.
    pub fn contains(&self, pos: [f32; 2]) -> bool {
        let [w, h] = self.extent();
        let [x, y] = [pos[0] - self.origin[0], pos[1] - self.origin[1]];
        (0.0..w).contains(&x) && (0.0..h).contains(&y)
    }

    /// La cellule sous `pos` (bornée à la grille) et la moitié visée.
    pub fn cell_at(&self, pos: [f32; 2]) -> ViewPoint {
        let index = |offset: f32, cell: f32, count: u16| -> (u16, f32) {
            let last = count.saturating_sub(1);
            // NaN, nul ou négatif : la première cellule.
            if cell.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
                || offset.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
            {
                return (0, 0.0);
            }
            let n = (offset / cell).floor();
            if n >= f32::from(last) + 1.0 {
                return (last, cell);
            }
            // Borné ci-dessus : la conversion ne perd rien.
            let n = n as u16;
            (n, offset - f32::from(n) * cell)
        };
        let (col, within) = index(pos[0] - self.origin[0], self.cell[0], self.size.cols);
        let (row, _) = index(pos[1] - self.origin[1], self.cell[1], self.size.rows);
        let side = if within >= self.cell[0] / 2.0 {
            Side::Right
        } else {
            Side::Left
        };
        ViewPoint { row, col, side }
    }
}

/// `pos` est sur un bord de redimensionnement de la fenêtre (taille
/// `window`) : `border` de chaque côté, `corner` aux coins du bas (comme
/// `unicorns_ui::window::resize_edges`). Ces bords restent à egui.
pub fn on_resize_edge(pos: [f32; 2], window: [f32; 2], border: f32, corner: f32) -> bool {
    let [x, y] = pos;
    let [w, h] = window;
    let near_side = x < border || x >= w - border || y < border || y >= h - border;
    let bottom_corner = y >= h - corner && (x < corner || x >= w - corner);
    near_side || bottom_corner
}

/// Compte les clics rapprochés sur une même cellule : 1, 2, 3, puis 1.
#[derive(Debug, Default)]
pub struct ClickCounter {
    last: Option<(Instant, u16, u16)>,
    count: u8,
}

impl ClickCounter {
    pub fn click(&mut self, at: ViewPoint, now: Instant) -> u8 {
        let follows = self.last.is_some_and(|(when, row, col)| {
            row == at.row && col == at.col && now.saturating_duration_since(when) <= MULTI_CLICK
        });
        self.count = if follows && self.count < 3 {
            self.count + 1
        } else {
            1
        };
        self.last = Some((now, at.row, at.col));
        self.count
    }
}

/// Un mouvement de molette : des crans (lignes) ou des pixels (pavé
/// tactile). Positif : vers le haut (remonte).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WheelDelta {
    Lines(f32),
    Pixels(f32),
}

/// Transforme la molette en lignes entières ; le reste attend le mouvement
/// suivant.
#[derive(Debug, Default)]
pub struct WheelAccumulator {
    pending: f32,
}

impl WheelAccumulator {
    pub fn lines(&mut self, delta: WheelDelta, cell_height: f32) -> i32 {
        let lines = match delta {
            WheelDelta::Lines(notches) => notches * LINES_PER_NOTCH,
            WheelDelta::Pixels(px) if cell_height > 0.0 => px / cell_height,
            WheelDelta::Pixels(_) => 0.0,
        };
        if !lines.is_finite() {
            return 0;
        }
        // Changement de sens : la fraction de l'autre sens est oubliée.
        if self.pending * lines < 0.0 {
            self.pending = 0.0;
        }
        self.pending += lines;
        // Une petite marge : 0,2 + 0,2 + 0,2… arrive bien à une ligne.
        let whole = (self.pending + self.pending.signum() * 1e-4).trunc();
        self.pending -= whole;
        whole.clamp(-1000.0, 1000.0) as i32
    }
}

/// Où va la molette : la taille de la police (Ctrl, Cmd sous macOS) ou la
/// grille (défilement, flèches, application).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelTarget {
    FontSize,
    Grid,
}

pub fn wheel_target(mods: Mods, macos: bool) -> WheelTarget {
    let zoom = if macos { mods.logo } else { mods.ctrl };
    if zoom {
        WheelTarget::FontSize
    } else {
        WheelTarget::Grid
    }
}

/// Pixels de pavé tactile pour un cran de Ctrl+molette (taille de la
/// police) : fixe, pas la hauteur des cellules, qui change avec le zoom.
pub const PIXELS_PER_NOTCH: f32 = 50.0;

/// Transforme la molette en crans entiers (taille de la police : un cran,
/// un point) ; au pavé tactile, un cran vaut `PIXELS_PER_NOTCH` pixels.
#[derive(Debug, Default)]
pub struct NotchAccumulator {
    lines: WheelAccumulator,
}

impl NotchAccumulator {
    pub fn notches(&mut self, delta: WheelDelta) -> i32 {
        // Des « lignes » d'un cran de haut : le reste attend.
        let delta = match delta {
            WheelDelta::Lines(notches) => WheelDelta::Lines(notches / LINES_PER_NOTCH),
            WheelDelta::Pixels(px) => WheelDelta::Pixels(px),
        };
        self.lines.lines(delta, PIXELS_PER_NOTCH)
    }
}

/// Ce qu'un mouvement de molette sur la grille demande.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WheelOutcome {
    /// Changer la taille de la police de tant de points (positif : plus
    /// grand).
    FontSteps(i32),
    /// Les commandes de la grille.
    Grid(Vec<Command>),
}

/// L'aiguillage complet de la molette : Ctrl (Cmd) d'abord, avant même le
/// mode souris de l'application ; sinon le pointeur.
pub fn route_wheel(
    delta: WheelDelta,
    mods: Mods,
    macos: bool,
    at: ViewPoint,
    modes: TermModes,
    cell_height: f32,
    (pointer, wheel, notches): (&mut Pointer, &mut WheelAccumulator, &mut NotchAccumulator),
) -> WheelOutcome {
    match wheel_target(mods, macos) {
        WheelTarget::FontSize => WheelOutcome::FontSteps(notches.notches(delta)),
        WheelTarget::Grid => {
            let lines = wheel.lines(delta, cell_height);
            WheelOutcome::Grid(pointer.wheel(lines, at, mods, modes))
        }
    }
}

/// Les réglages de la souris (configuration).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PointerSettings {
    /// Copier dès que la sélection est faite (au relâché).
    pub copy_on_select: bool,
    /// Clic droit : copie la sélection (et l'efface) ou colle.
    pub right_click_paste: bool,
}

/// Ce que la fenêtre doit faire d'un événement de la souris.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// À l'application (encodé par la session selon ses modes).
    Report(MouseInput),
    Select(SelectOp),
    /// Copier la sélection, s'il y en a une.
    CopySelection,
    /// Clic droit : copier et effacer la sélection s'il y en a une, sinon
    /// coller.
    RightClick,
    /// Défiler dans l'historique (positif : remonte).
    Scroll(i32),
    /// Des flèches haut ou bas (molette sur l'écran alternatif).
    Arrows {
        up: bool,
        count: u32,
    },
}

/// Les boutons tenus et où vont leurs événements, fixé au premier appui.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Held {
    /// Le bouton du premier appui (celui de la sélection locale).
    button: MouseButton,
    to_app: bool,
    /// Pour l'application : tous les boutons tenus ([`bit`]), chacun
    /// rapporté à son relâché.
    mask: u8,
}

const BUTTONS: [MouseButton; 3] = [MouseButton::Left, MouseButton::Middle, MouseButton::Right];

fn bit(button: MouseButton) -> u8 {
    match button {
        MouseButton::Left => 1,
        MouseButton::Middle => 2,
        MouseButton::Right => 4,
    }
}

/// L'aiguillage de la souris : un appui fixe la destination (application
/// ou sélection locale) jusqu'à son relâché, même si Maj ou les modes
/// changent entre-temps ; un mouvement n'est rapporté qu'au changement de
/// cellule.
#[derive(Debug)]
pub struct Pointer {
    settings: PointerSettings,
    clicks: ClickCounter,
    held: Option<Held>,
    /// Le dernier point vu : cellule rapportée, ou point de la sélection.
    last: Option<ViewPoint>,
    /// Lignes de molette pas encore rapportées (moins d'un cran).
    wheel_lines: i32,
}

fn same_cell(a: Option<ViewPoint>, b: ViewPoint) -> bool {
    a.is_some_and(|a| a.row == b.row && a.col == b.col)
}

fn report(action: MouseAction, at: ViewPoint, mods: Mods) -> Command {
    Command::Report(MouseInput {
        action,
        row: at.row,
        col: at.col,
        mods,
    })
}

impl Pointer {
    pub fn new(settings: PointerSettings) -> Self {
        Self {
            settings,
            clicks: ClickCounter::default(),
            held: None,
            last: None,
            wheel_lines: 0,
        }
    }

    /// Les réglages relus (configuration changée).
    pub fn set_settings(&mut self, settings: PointerSettings) {
        self.settings = settings;
    }

    /// Un bouton est tenu : les événements du pointeur vont au terminal
    /// jusqu'à son relâché, même hors de la grille.
    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    pub fn press(
        &mut self,
        button: MouseButton,
        at: ViewPoint,
        mods: Mods,
        modes: TermModes,
        now: Instant,
    ) -> Vec<Command> {
        match self.held.as_mut() {
            // Un autre bouton pendant un appui rapporté : rapporté aussi.
            Some(held) if held.to_app => {
                held.mask |= bit(button);
                return vec![report(MouseAction::Press(button), at, mods)];
            }
            // Pendant une sélection locale : ignoré.
            Some(_) => return Vec::new(),
            None => {}
        }
        let to_app = mouse_reported(modes, mods.shift);
        self.held = Some(Held {
            button,
            to_app,
            mask: bit(button),
        });
        self.last = Some(at);
        if to_app {
            return vec![report(MouseAction::Press(button), at, mods)];
        }
        match button {
            MouseButton::Left => {
                let kind = match self.clicks.click(at, now) {
                    1 if mods.alt => SelectKind::Block,
                    1 => SelectKind::Simple,
                    2 => SelectKind::Word,
                    _ => SelectKind::Line,
                };
                vec![Command::Select(SelectOp::Start { at, kind })]
            }
            MouseButton::Right if self.settings.right_click_paste => vec![Command::RightClick],
            MouseButton::Right | MouseButton::Middle => Vec::new(),
        }
    }

    pub fn moved(&mut self, at: ViewPoint, mods: Mods, modes: TermModes) -> Vec<Command> {
        match self.held {
            Some(Held {
                button,
                to_app: true,
                ..
            }) => {
                if same_cell(self.last, at) {
                    return Vec::new();
                }
                self.last = Some(at);
                vec![report(MouseAction::Move { held: Some(button) }, at, mods)]
            }
            Some(Held {
                button: MouseButton::Left,
                to_app: false,
                ..
            }) => {
                if self.last == Some(at) {
                    return Vec::new();
                }
                self.last = Some(at);
                vec![Command::Select(SelectOp::Extend(at))]
            }
            Some(_) => Vec::new(),
            None => {
                if modes.mouse != MouseTracking::Motion
                    || !mouse_reported(modes, mods.shift)
                    || same_cell(self.last, at)
                {
                    return Vec::new();
                }
                self.last = Some(at);
                vec![report(MouseAction::Move { held: None }, at, mods)]
            }
        }
    }

    pub fn release(&mut self, button: MouseButton, at: ViewPoint, mods: Mods) -> Vec<Command> {
        let Some(held) = self.held.as_mut() else {
            return Vec::new();
        };
        if held.to_app {
            held.mask &= !bit(button);
            if held.mask == 0 {
                self.held = None;
            }
            return vec![report(MouseAction::Release(button), at, mods)];
        }
        if held.button != button {
            return Vec::new();
        }
        self.held = None;
        if button == MouseButton::Left && self.settings.copy_on_select {
            vec![Command::CopySelection]
        } else {
            Vec::new()
        }
    }

    /// Abandonne ce qui est tenu (fenêtre qui perd le focus, relâché hors
    /// de la grille) : les boutons tenus pour l'application lui sont
    /// rapportés relâchés au dernier point, une sélection locale s'arrête
    /// là où elle est.
    pub fn cancel(&mut self) -> Vec<Command> {
        let Some(held) = self.held.take() else {
            return Vec::new();
        };
        if !held.to_app {
            return Vec::new();
        }
        let at = self.last.unwrap_or_default();
        BUTTONS
            .into_iter()
            .filter(|&b| held.mask & bit(b) != 0)
            .map(|b| report(MouseAction::Release(b), at, Mods::NONE))
            .collect()
    }

    /// `lines` entières de molette (positif : vers le haut).
    pub fn wheel(
        &mut self,
        lines: i32,
        at: ViewPoint,
        mods: Mods,
        modes: TermModes,
    ) -> Vec<Command> {
        if lines == 0 {
            return Vec::new();
        }
        let up = lines > 0;
        let count = lines.unsigned_abs();
        match wheel_route(modes, mods.shift) {
            WheelRoute::Scroll => vec![Command::Scroll(lines)],
            WheelRoute::Arrows => vec![Command::Arrows { up, count }],
            WheelRoute::Report => {
                // Un événement par cran, comme xterm : les lignes
                // s'accumulent (même sens) jusqu'à un cran.
                if self.wheel_lines.signum() != lines.signum() {
                    self.wheel_lines = 0;
                }
                self.wheel_lines += lines;
                let notches = self.wheel_lines / LINES_PER_NOTCH_INT;
                self.wheel_lines -= notches * LINES_PER_NOTCH_INT;
                let action = if up {
                    MouseAction::WheelUp
                } else {
                    MouseAction::WheelDown
                };
                (0..notches.unsigned_abs())
                    .map(|_| report(action, at, mods))
                    .collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::keys::Mods;
    use domain::view::{SelectKind, SelectOp, Side};
    use domain::vt::{MouseAction, MouseButton, MouseInput, MouseTracking, TermModes};
    use rstest::rstest;
    use std::time::{Duration, Instant};

    const GEO: GridGeometry = GridGeometry {
        origin: [10.0, 40.0],
        cell: [8.0, 16.0],
        size: GridSize { cols: 80, rows: 24 },
    };

    fn vp(row: u16, col: u16, side: Side) -> ViewPoint {
        ViewPoint { row, col, side }
    }

    #[rstest]
    #[case([10.0, 40.0], vp(0, 0, Side::Left))]
    #[case([13.9, 40.0], vp(0, 0, Side::Left))]
    #[case([14.0, 40.0], vp(0, 0, Side::Right))]
    #[case([18.0, 56.0], vp(1, 1, Side::Left))]
    #[case([0.0, 0.0], vp(0, 0, Side::Left))]
    #[case([5000.0, 5000.0], vp(23, 79, Side::Right))]
    #[case([10.0 + 8.0 * 80.0 - 1.0, 41.0], vp(0, 79, Side::Right))]
    fn la_cellule_sous_le_pointeur_est_bornee(#[case] pos: [f32; 2], #[case] expected: ViewPoint) {
        assert_eq!(GEO.cell_at(pos), expected);
    }

    #[test]
    fn la_zone_de_la_grille() {
        assert!(GEO.contains([10.0, 40.0]));
        assert!(GEO.contains([649.0, 423.0]));
        assert!(!GEO.contains([650.0, 100.0]), "après la dernière colonne");
        assert!(!GEO.contains([9.0, 100.0]));
        assert!(!GEO.contains([100.0, 39.0]));
        assert!(!GEO.contains([100.0, 424.0]));
    }

    #[test]
    fn les_bords_de_redimensionnement() {
        let window = [800.0, 600.0];
        let edge = |x, y| on_resize_edge([x, y], window, 4.0, 8.0);
        assert!(edge(2.0, 300.0) && edge(798.0, 300.0) && edge(400.0, 598.0));
        assert!(edge(400.0, 2.0));
        assert!(edge(6.0, 594.0), "coin bas gauche, plus large");
        assert!(!edge(6.0, 300.0) && !edge(400.0, 300.0));
    }

    #[test]
    fn deux_puis_trois_clics_rapproches_sur_la_meme_cellule() {
        let mut clicks = ClickCounter::default();
        let t = Instant::now();
        let here = vp(3, 4, Side::Left);
        assert_eq!(clicks.click(here, t), 1);
        // L'autre moitié de la même cellule compte comme la même.
        assert_eq!(
            clicks.click(vp(3, 4, Side::Right), t + Duration::from_millis(200)),
            2
        );
        assert_eq!(clicks.click(here, t + Duration::from_millis(400)), 3);
        assert_eq!(
            clicks.click(here, t + Duration::from_millis(500)),
            1,
            "un quatrième revient à 1"
        );
    }

    #[test]
    fn trop_lent_ou_ailleurs_recommence_a_un() {
        let mut clicks = ClickCounter::default();
        let t = Instant::now();
        let here = vp(3, 4, Side::Left);
        assert_eq!(clicks.click(here, t), 1);
        assert_eq!(clicks.click(here, t + Duration::from_millis(401)), 1);
        assert_eq!(
            clicks.click(vp(3, 5, Side::Left), t + Duration::from_millis(450)),
            1
        );
    }

    #[test]
    fn la_molette_en_lignes_et_en_pixels() {
        let mut wheel = WheelAccumulator::default();
        assert_eq!(wheel.lines(WheelDelta::Lines(1.0), 16.0), 3);
        assert_eq!(wheel.lines(WheelDelta::Lines(-2.0), 16.0), -6);
        // Un pavé tactile : des pixels accumulés en hauteur de cellule.
        assert_eq!(wheel.lines(WheelDelta::Pixels(10.0), 16.0), 0);
        assert_eq!(wheel.lines(WheelDelta::Pixels(10.0), 16.0), 1);
        assert_eq!(wheel.lines(WheelDelta::Pixels(-4.0), 16.0), 0);
        assert_eq!(wheel.lines(WheelDelta::Pixels(-16.0), 16.0), -1);
        // Des fractions de ligne aussi.
        let mut wheel = WheelAccumulator::default();
        assert_eq!(wheel.lines(WheelDelta::Lines(0.2), 16.0), 0);
        assert_eq!(wheel.lines(WheelDelta::Lines(0.2), 16.0), 1);
    }

    const LOCAL: TermModes = TermModes::OFF;
    const CLICK: TermModes = TermModes {
        mouse: MouseTracking::Click,
        ..TermModes::OFF
    };
    const MOTION: TermModes = TermModes {
        mouse: MouseTracking::Motion,
        ..TermModes::OFF
    };
    const SHIFT: Mods = Mods::SHIFT;
    const ALT: Mods = Mods {
        alt: true,
        ..Mods::NONE
    };

    fn pointer(copy_on_select: bool, right_click_paste: bool) -> Pointer {
        Pointer::new(PointerSettings {
            copy_on_select,
            right_click_paste,
        })
    }

    fn report(action: MouseAction, at: ViewPoint, mods: Mods) -> Command {
        Command::Report(MouseInput {
            action,
            row: at.row,
            col: at.col,
            mods,
        })
    }

    #[test]
    fn clic_simple_double_triple_et_alt() {
        let mut p = pointer(false, false);
        let t = Instant::now();
        let a = vp(1, 2, Side::Left);
        let start = |kind| vec![Command::Select(SelectOp::Start { at: a, kind })];
        let left = MouseButton::Left;
        assert_eq!(
            p.press(left, a, Mods::NONE, LOCAL, t),
            start(SelectKind::Simple)
        );
        p.release(left, a, Mods::NONE);
        let t2 = t + Duration::from_millis(100);
        assert_eq!(
            p.press(left, a, Mods::NONE, LOCAL, t2),
            start(SelectKind::Word)
        );
        p.release(left, a, Mods::NONE);
        let t3 = t + Duration::from_millis(200);
        assert_eq!(
            p.press(left, a, Mods::NONE, LOCAL, t3),
            start(SelectKind::Line)
        );
        p.release(left, a, Mods::NONE);
        let t4 = t + Duration::from_secs(2);
        assert_eq!(p.press(left, a, ALT, LOCAL, t4), start(SelectKind::Block));
    }

    #[test]
    fn tirer_etend_la_selection_a_chaque_changement_de_point() {
        let mut p = pointer(false, false);
        let a = vp(1, 2, Side::Left);
        p.press(MouseButton::Left, a, Mods::NONE, LOCAL, Instant::now());
        assert_eq!(p.moved(a, Mods::NONE, LOCAL), vec![], "même point");
        let b = vp(1, 2, Side::Right);
        assert_eq!(
            p.moved(b, Mods::NONE, LOCAL),
            vec![Command::Select(SelectOp::Extend(b))]
        );
        let c = vp(3, 0, Side::Left);
        assert_eq!(
            p.moved(c, Mods::NONE, LOCAL),
            vec![Command::Select(SelectOp::Extend(c))]
        );
        assert_eq!(p.release(MouseButton::Left, c, Mods::NONE), vec![]);
        assert_eq!(p.moved(a, Mods::NONE, LOCAL), vec![], "relâché : plus rien");
    }

    #[test]
    fn copie_a_la_selection_au_relache() {
        let mut p = pointer(true, false);
        let a = vp(0, 0, Side::Left);
        p.press(MouseButton::Left, a, Mods::NONE, LOCAL, Instant::now());
        assert_eq!(
            p.release(MouseButton::Left, a, Mods::NONE),
            vec![Command::CopySelection]
        );
    }

    #[test]
    fn les_reglages_changent_a_chaud() {
        let a = vp(0, 0, Side::Left);
        let mut p = pointer(false, false);
        p.set_settings(PointerSettings {
            copy_on_select: false,
            right_click_paste: true,
        });
        assert_eq!(
            p.press(MouseButton::Right, a, Mods::NONE, LOCAL, Instant::now()),
            vec![Command::RightClick]
        );
    }

    #[test]
    fn le_clic_droit_selon_le_reglage() {
        let a = vp(0, 0, Side::Left);
        let mut p = pointer(false, true);
        assert_eq!(
            p.press(MouseButton::Right, a, Mods::NONE, LOCAL, Instant::now()),
            vec![Command::RightClick]
        );
        assert_eq!(p.release(MouseButton::Right, a, Mods::NONE), vec![]);
        let mut p = pointer(false, false);
        assert_eq!(
            p.press(MouseButton::Right, a, Mods::NONE, LOCAL, Instant::now()),
            vec![]
        );
    }

    #[test]
    fn souris_suivie_tout_va_a_l_application() {
        let mut p = pointer(true, true);
        let a = vp(2, 3, Side::Left);
        let b = vp(2, 4, Side::Left);
        let left = MouseButton::Left;
        assert_eq!(
            p.press(left, a, Mods::NONE, CLICK, Instant::now()),
            vec![report(MouseAction::Press(left), a, Mods::NONE)]
        );
        assert_eq!(p.moved(vp(2, 3, Side::Right), Mods::NONE, CLICK), vec![]);
        assert_eq!(
            p.moved(b, Mods::NONE, CLICK),
            vec![report(
                MouseAction::Move { held: Some(left) },
                b,
                Mods::NONE
            )]
        );
        // Pas de copie à la sélection : le relâché va à l'application.
        assert_eq!(
            p.release(left, b, Mods::NONE),
            vec![report(MouseAction::Release(left), b, Mods::NONE)]
        );
        let right = MouseButton::Right;
        assert_eq!(
            p.press(right, a, Mods::NONE, CLICK, Instant::now()),
            vec![report(MouseAction::Press(right), a, Mods::NONE)]
        );
    }

    #[test]
    fn la_destination_est_fixee_a_l_appui() {
        // Appui rapporté, puis l'application coupe la souris en cours de
        // route : le mouvement et le relâché vont quand même à elle.
        let mut p = pointer(false, false);
        let a = vp(0, 0, Side::Left);
        let b = vp(0, 5, Side::Left);
        let left = MouseButton::Left;
        p.press(left, a, Mods::NONE, CLICK, Instant::now());
        assert_eq!(
            p.moved(b, SHIFT, LOCAL),
            vec![report(MouseAction::Move { held: Some(left) }, b, SHIFT)]
        );
        assert_eq!(
            p.release(left, b, SHIFT),
            vec![report(MouseAction::Release(left), b, SHIFT)]
        );
        // Et l'inverse : appui local avec Maj, la souris suivie ensuite.
        let mut p = pointer(false, false);
        p.press(left, a, SHIFT, CLICK, Instant::now());
        assert_eq!(
            p.moved(b, Mods::NONE, CLICK),
            vec![Command::Select(SelectOp::Extend(b))]
        );
        assert_eq!(p.release(left, b, Mods::NONE), vec![]);
    }

    #[test]
    fn maj_garde_la_selection_locale_quand_la_souris_est_suivie() {
        let mut p = pointer(false, false);
        let a = vp(1, 1, Side::Left);
        assert_eq!(
            p.press(MouseButton::Left, a, SHIFT, CLICK, Instant::now()),
            vec![Command::Select(SelectOp::Start {
                at: a,
                kind: SelectKind::Simple
            })]
        );
    }

    #[test]
    fn les_mouvements_sans_bouton_seulement_en_mode_motion() {
        let mut p = pointer(false, false);
        let a = vp(1, 1, Side::Left);
        let b = vp(1, 2, Side::Left);
        assert_eq!(p.moved(a, Mods::NONE, CLICK), vec![]);
        assert_eq!(
            p.moved(a, Mods::NONE, MOTION),
            vec![report(MouseAction::Move { held: None }, a, Mods::NONE)]
        );
        assert_eq!(p.moved(a, Mods::NONE, MOTION), vec![], "même cellule");
        assert_eq!(
            p.moved(b, Mods::NONE, MOTION),
            vec![report(MouseAction::Move { held: None }, b, Mods::NONE)]
        );
        assert_eq!(p.moved(a, SHIFT, MOTION), vec![], "Maj : local");
    }

    #[rstest]
    #[case(LOCAL, Mods::NONE, 3, vec![Command::Scroll(3)])]
    #[case(CLICK, SHIFT, -3, vec![Command::Scroll(-3)])]
    #[case(
        TermModes { alt_screen: true, alternate_scroll: true, ..TermModes::OFF },
        Mods::NONE,
        -2,
        vec![Command::Arrows { up: false, count: 2 }]
    )]
    #[case(CLICK, Mods::NONE, 0, vec![])]
    fn la_molette_selon_les_modes(
        #[case] modes: TermModes,
        #[case] mods: Mods,
        #[case] lines: i32,
        #[case] expected: Vec<Command>,
    ) {
        let mut p = pointer(false, false);
        assert_eq!(p.wheel(lines, vp(0, 0, Side::Left), mods, modes), expected);
    }

    /// Comme xterm : un événement par cran (3 lignes), pas par ligne
    /// (vim défile déjà de 3 lignes par événement).
    #[test]
    fn la_molette_rapportee_un_evenement_par_cran() {
        let mut p = pointer(false, false);
        let a = vp(4, 5, Side::Left);
        let up = report(MouseAction::WheelUp, a, Mods::NONE);
        let down = report(MouseAction::WheelDown, a, Mods::NONE);
        assert_eq!(p.wheel(6, a, Mods::NONE, CLICK), vec![up, up]);
        assert_eq!(p.wheel(-3, a, Mods::NONE, CLICK), vec![down]);
        // Un pavé tactile : les lignes s'accumulent jusqu'à un cran.
        assert_eq!(p.wheel(1, a, Mods::NONE, CLICK), vec![]);
        assert_eq!(p.wheel(2, a, Mods::NONE, CLICK), vec![up]);
        // Un changement de sens repart de zéro.
        assert_eq!(p.wheel(2, a, Mods::NONE, CLICK), vec![]);
        assert_eq!(p.wheel(-2, a, Mods::NONE, CLICK), vec![]);
        assert_eq!(p.wheel(-1, a, Mods::NONE, CLICK), vec![down]);
    }

    #[test]
    fn tenu_tant_qu_un_bouton_n_est_pas_relache() {
        let mut p = pointer(false, false);
        let a = vp(0, 0, Side::Left);
        assert!(!p.is_held());
        p.press(MouseButton::Left, a, Mods::NONE, LOCAL, Instant::now());
        assert!(p.is_held());
        // Un autre bouton pendant une sélection locale : ignoré.
        assert_eq!(
            p.press(MouseButton::Right, a, Mods::NONE, LOCAL, Instant::now()),
            vec![]
        );
        assert_eq!(p.release(MouseButton::Right, a, Mods::NONE), vec![]);
        assert!(p.is_held());
        p.release(MouseButton::Left, a, Mods::NONE);
        assert!(!p.is_held());
    }

    #[test]
    fn annuler_relache_ce_qui_va_a_l_application() {
        let mut p = pointer(false, false);
        let a = vp(2, 3, Side::Left);
        let b = vp(2, 6, Side::Left);
        let left = MouseButton::Left;
        p.press(left, a, Mods::NONE, CLICK, Instant::now());
        p.moved(b, Mods::NONE, CLICK);
        assert_eq!(
            p.cancel(),
            vec![report(MouseAction::Release(left), b, Mods::NONE)]
        );
        assert!(!p.is_held());
        assert_eq!(p.cancel(), vec![], "rien de tenu : rien à annuler");
    }

    #[test]
    fn annuler_une_selection_locale_ne_rapporte_rien() {
        let mut p = pointer(true, false);
        let a = vp(0, 0, Side::Left);
        p.press(MouseButton::Left, a, Mods::NONE, LOCAL, Instant::now());
        assert_eq!(p.cancel(), vec![]);
        assert!(!p.is_held());
        assert_eq!(p.moved(vp(1, 1, Side::Left), Mods::NONE, LOCAL), vec![]);
    }

    #[test]
    fn chaque_bouton_tenu_pour_l_application_est_relache() {
        let mut p = pointer(false, false);
        let a = vp(0, 0, Side::Left);
        let (left, right) = (MouseButton::Left, MouseButton::Right);
        p.press(left, a, Mods::NONE, CLICK, Instant::now());
        p.press(right, a, Mods::NONE, CLICK, Instant::now());
        assert_eq!(
            p.release(left, a, Mods::NONE),
            vec![report(MouseAction::Release(left), a, Mods::NONE)]
        );
        assert!(p.is_held(), "le bouton droit est encore tenu");
        assert_eq!(
            p.release(right, a, Mods::NONE),
            vec![report(MouseAction::Release(right), a, Mods::NONE)]
        );
        assert!(!p.is_held());
        // Annuler avec deux boutons tenus : deux relâchés.
        p.press(left, a, Mods::NONE, CLICK, Instant::now());
        p.press(right, a, Mods::NONE, CLICK, Instant::now());
        assert_eq!(
            p.cancel(),
            vec![
                report(MouseAction::Release(left), a, Mods::NONE),
                report(MouseAction::Release(right), a, Mods::NONE)
            ]
        );
    }

    #[test]
    fn la_molette_oublie_la_fraction_quand_elle_change_de_sens() {
        let mut wheel = WheelAccumulator::default();
        assert_eq!(wheel.lines(WheelDelta::Pixels(10.0), 16.0), 0);
        assert_eq!(wheel.lines(WheelDelta::Pixels(-10.0), 16.0), 0);
        assert_eq!(wheel.lines(WheelDelta::Pixels(-6.0), 16.0), -1);
    }

    #[rstest]
    #[case::ctrl(Mods::CTRL, false, WheelTarget::FontSize)]
    #[case::ctrl_maj(Mods::CTRL_SHIFT, false, WheelTarget::FontSize)]
    #[case::rien(Mods::NONE, false, WheelTarget::Grid)]
    #[case::maj(Mods::SHIFT, false, WheelTarget::Grid)]
    #[case::cmd_macos(Mods { logo: true, ..Mods::NONE }, true, WheelTarget::FontSize)]
    #[case::ctrl_macos(Mods::CTRL, true, WheelTarget::Grid)]
    #[case::logo_ailleurs(Mods { logo: true, ..Mods::NONE }, false, WheelTarget::Grid)]
    fn ctrl_molette_change_la_taille_de_la_police(
        #[case] mods: Mods,
        #[case] macos: bool,
        #[case] target: WheelTarget,
    ) {
        assert_eq!(wheel_target(mods, macos), target);
    }

    /// Avec Ctrl, la molette ne va ni à l'application (souris suivie) ni à
    /// l'historique : l'aiguillage ne voit jamais l'événement.
    #[test]
    fn ctrl_molette_ne_part_pas_a_l_application() {
        let modes = TermModes {
            mouse: MouseTracking::Click,
            ..TermModes::default()
        };
        let mut pointer = Pointer::new(PointerSettings::default());
        let mut wheel = WheelAccumulator::default();
        let mut notches = NotchAccumulator::default();
        let commands = route_wheel(
            WheelDelta::Lines(1.0),
            Mods::CTRL,
            false,
            vp(0, 0, Side::Left),
            modes,
            16.0,
            (&mut pointer, &mut wheel, &mut notches),
        );
        assert_eq!(commands, WheelOutcome::FontSteps(1));
        let commands = route_wheel(
            WheelDelta::Lines(-2.0),
            Mods::CTRL,
            false,
            vp(0, 0, Side::Left),
            modes,
            16.0,
            (&mut pointer, &mut wheel, &mut notches),
        );
        assert_eq!(commands, WheelOutcome::FontSteps(-2));
        // Sans Ctrl : à l'application.
        let commands = route_wheel(
            WheelDelta::Lines(1.0),
            Mods::NONE,
            false,
            vp(0, 0, Side::Left),
            modes,
            16.0,
            (&mut pointer, &mut wheel, &mut notches),
        );
        assert!(
            matches!(commands, WheelOutcome::Grid(ref c) if matches!(c[..], [Command::Report(_)]))
        );
    }

    #[test]
    fn un_cran_est_un_point_meme_au_pave_tactile() {
        let mut notches = NotchAccumulator::default();
        // Au pavé tactile, un cran = un nombre fixe de pixels, quelle que
        // soit la taille des cellules (qui change justement avec le zoom).
        let px = PIXELS_PER_NOTCH;
        assert_eq!(notches.notches(WheelDelta::Pixels(px * 0.4)), 0);
        assert_eq!(notches.notches(WheelDelta::Pixels(px * 0.6)), 1);
        assert_eq!(notches.notches(WheelDelta::Pixels(px * 2.0)), 2);
        assert_eq!(notches.notches(WheelDelta::Lines(0.5)), 0);
        assert_eq!(notches.notches(WheelDelta::Lines(0.5)), 1);
        assert_eq!(notches.notches(WheelDelta::Lines(-1.0)), -1);
    }
}
