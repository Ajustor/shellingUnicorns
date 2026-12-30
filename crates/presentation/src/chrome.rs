//! L'interface egui de la fenêtre : barre de titre unicorns-ui avec les
//! onglets, bandes de fin du processus et de shell introuvable, zone
//! centrale (transparente : la grille du terminal est dessinée dessous par
//! notre pipeline) et bords de redimensionnement.

use std::path::Path;

use application::grid::ScrollState;
use domain::grid::{CellSize, GridSize};
use domain::session::ExitStatus;
use egui::{Color32, RichText};
use unicorns_ui::dialog::{buttons, Dialog};
use unicorns_ui::tabs::{TabEvent, TabStrip, TabView};
use unicorns_ui::title_bar::TitleBar;
use unicorns_ui::Palette;

use crate::pane::PaneState;
use crate::update_news::UpdateNews;

/// Hauteur de la barre de titre, en points.
const TITLE_BAR_HEIGHT: f32 = 36.0;

/// La place gardée à droite du titre pour la pastille de mise à jour, en
/// points : un long titre est coupé avant elle.
const BADGE_ROOM: f32 = 150.0;

/// Le titre quand le programme n'en demande pas.
const APP_TITLE: &str = "shellingUnicorns";

/// Un onglet tel que la barre le montre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabInfo {
    /// La clé rendue par la barre (l'identifiant de l'onglet).
    pub key: u64,
    pub active: bool,
    pub label: String,
    pub tooltip: Option<String>,
}

/// L'onglet `key` : son étiquette est le titre demandé par le programme
/// (OSC 0/2), sinon le nom du profil ; son info-bulle, le profil et le
/// dossier annoncé par le shell, s'il est connu.
pub fn tab_info(
    key: u64,
    active: bool,
    title: Option<String>,
    profile: Option<&str>,
    dir: Option<&Path>,
) -> TabInfo {
    let label = title
        .filter(|t| !t.trim().is_empty())
        .or_else(|| profile.map(str::to_string))
        .unwrap_or_else(|| APP_TITLE.to_string());
    let dir = dir.map(|dir| dir.display().to_string());
    let tooltip = match (profile, dir) {
        (Some(profile), Some(dir)) => Some(format!("{profile} — {dir}")),
        (Some(profile), None) => Some(profile.to_string()),
        (None, dir) => dir,
    };
    TabInfo {
        key,
        active,
        label,
        tooltip,
    }
}

/// Ce que l'interface montre du panneau.
#[derive(Debug, Clone, Default)]
pub struct ChromeState {
    /// Le titre demandé par le programme.
    pub title: Option<String>,
    /// Bande d'avertissement (fin du processus, échec du lancement).
    pub warning: Option<String>,
    /// Bande d'information (shell préféré introuvable).
    pub info: Option<String>,
    /// L'étiquette de l'historique quand la vue est remontée.
    pub scroll: Option<String>,
    /// Bande de la configuration (problèmes, ouverture ratée), avec le
    /// bouton « Ouvrir ».
    pub config: Option<String>,
    /// La dernière nouvelle des mises à jour (pastille de la barre de titre).
    pub update: Option<UpdateNews>,
    /// Le dialogue « Redémarrer maintenant ? » est ouvert pour cette nouvelle.
    pub restart_dialog: Option<UpdateNews>,
    /// Les onglets, dans l'ordre de la barre.
    pub tabs: Vec<TabInfo>,
    /// La confirmation « Fermer N onglets ? » est ouverte, pour N onglets.
    pub close_dialog: Option<usize>,
}

/// Ce que l'interface rend à la fenêtre.
#[derive(Debug, Clone)]
pub struct ChromeOutput {
    /// La zone de la grille, en points.
    pub grid: egui::Rect,
    /// Le bouton « Ouvrir » de la bande de la configuration a été cliqué.
    pub open_settings: bool,
    /// La pastille de mise à jour a été cliquée.
    pub update_clicked: bool,
    /// Le dialogue de redémarrage : `Some(true)` confirmé, `Some(false)`
    /// annulé (Annuler, Échap, clic à côté), `None` sinon.
    pub restart: Option<bool>,
    /// Ce qui a été fait aux onglets dans la barre.
    pub tab_events: Vec<TabEvent>,
    /// Le bouton `+` a été cliqué.
    pub new_tab: bool,
    /// La confirmation de fermeture : comme `restart`.
    pub close: Option<bool>,
}

impl ChromeState {
    /// `profile` : le shell ouvert ; `missing_preferred` : le shell préféré
    /// introuvable.
    pub fn new(
        title: Option<String>,
        state: &PaneState,
        missing_preferred: Option<&str>,
        profile: Option<&str>,
    ) -> Self {
        Self {
            title: title.filter(|t| !t.trim().is_empty()),
            warning: warning_text(state, cfg!(windows)),
            info: missing_preferred.map(|missing| missing_text(missing, profile)),
            scroll: None,
            config: None,
            update: None,
            restart_dialog: None,
            tabs: Vec::new(),
            close_dialog: None,
        }
    }

    /// Avec les onglets de la barre.
    pub fn with_tabs(mut self, tabs: Vec<TabInfo>) -> Self {
        self.tabs = tabs;
        self
    }

    /// Avec la confirmation de fermeture, ouverte pour `tabs` onglets.
    pub fn with_close_dialog(mut self, tabs: Option<usize>) -> Self {
        self.close_dialog = tabs;
        self
    }

    /// Avec la pastille de mise à jour, et le dialogue s'il est ouvert.
    pub fn with_update(
        mut self,
        update: Option<UpdateNews>,
        restart_dialog: Option<UpdateNews>,
    ) -> Self {
        self.update = update;
        self.restart_dialog = restart_dialog;
        self
    }

    /// Avec la bande de la configuration.
    pub fn with_config(mut self, config: Option<String>) -> Self {
        self.config = config;
        self
    }

    /// Avec l'étiquette de l'historique (vue remontée).
    pub fn with_scroll(mut self, scroll: ScrollState) -> Self {
        self.scroll = scroll_label(scroll);
        self
    }

    /// Avec une information de plus dans la bande (police introuvable),
    /// après celle du shell.
    pub fn with_info(mut self, extra: Option<&str>) -> Self {
        if let Some(extra) = extra {
            self.info = Some(match self.info.take() {
                Some(info) => format!("{info} {extra}"),
                None => extra.to_string(),
            });
        }
        self
    }

    /// Le titre de la barre (et de la fenêtre).
    pub fn window_title(&self) -> &str {
        self.title.as_deref().unwrap_or(APP_TITLE)
    }
}

/// Le code de sortie tel qu'on l'écrit : en hexadécimal quand il est
/// négatif sous Windows (un NTSTATUS comme `0xC000013A`).
fn exit_code_text(code: i32, windows: bool) -> String {
    if windows && code < 0 {
        format!("0x{:08X}", code.cast_unsigned())
    } else {
        code.to_string()
    }
}

fn exit_text(status: ExitStatus, windows: bool) -> String {
    match status.code {
        Some(code) => format!(
            "Le processus s'est terminé (code {}). Entrée pour relancer.",
            exit_code_text(code, windows)
        ),
        None => "Le processus a été tué. Entrée pour relancer.".to_string(),
    }
}

/// Le texte de la bande d'avertissement, s'il y en a une.
fn warning_text(state: &PaneState, windows: bool) -> Option<String> {
    match state {
        PaneState::Exited(status) => Some(exit_text(*status, windows)),
        PaneState::Failed(message) => Some(format!(
            "Impossible de lancer le shell : {message}. Entrée pour réessayer."
        )),
        PaneState::Waiting | PaneState::Opening | PaneState::Running => None,
    }
}

fn missing_text(missing: &str, profile: Option<&str>) -> String {
    match profile {
        Some(profile) => format!("Shell « {missing} » introuvable : {profile} ouvert à la place."),
        None => format!("Shell « {missing} » introuvable."),
    }
}

/// Un nombre en groupes de trois chiffres (espaces insécables).
fn grouped(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

/// « ↑ 123 / 4 567 » : les lignes au-dessus de la vue sur l'historique,
/// seulement quand la vue est remontée.
pub fn scroll_label(scroll: ScrollState) -> Option<String> {
    (scroll.offset > 0)
        .then(|| format!("↑ {} / {}", grouped(scroll.offset), grouped(scroll.history)))
}

/// La taille de la grille avant toute image, pour lancer le shell tôt :
/// la fenêtre (`inner`, pixels physiques) moins la barre de titre et la
/// marge (`padding`, points), à l'échelle `pixels_per_point`, sans bande.
/// Calculée comme la zone de la première image (arrondis compris), pour
/// que le shell n'ait pas à être redimensionné juste après. `None` si
/// moins d'une cellule.
pub fn grid_size_estimate(
    inner: [u32; 2],
    pixels_per_point: f32,
    cell: CellSize,
    padding: u16,
) -> Option<GridSize> {
    let (_, [width, height]) = padded_area(
        [0.0, TITLE_BAR_HEIGHT],
        [
            inner[0] as f32 / pixels_per_point,
            inner[1] as f32 / pixels_per_point,
        ],
        padding,
        pixels_per_point,
    );
    (width >= cell.width && height >= cell.height).then(|| GridSize::fit(width, height, cell))
}

/// La grille dans la zone du terminal (`min`, `max` en points) : en
/// pixels physiques entiers (l'échantillonnage au plus proche et les
/// décalages entiers des glyphes en dépendent), la marge (`padding`
/// points, arrondie en pixels) retirée des quatre côtés. Rend l'origine et
/// la taille (jamais négative).
pub fn padded_area(
    min: [f32; 2],
    max: [f32; 2],
    padding: u16,
    pixels_per_point: f32,
) -> ([f32; 2], [f32; 2]) {
    let pad = (f32::from(padding) * pixels_per_point).round();
    let px = |v: f32| (v * pixels_per_point).round();
    let origin = [px(min[0]) + pad, px(min[1]) + pad];
    let size = [
        (px(max[0]) - pad - origin[0]).max(0.0),
        (px(max[1]) - pad - origin[1]).max(0.0),
    ];
    (origin, size)
}

/// Une bande en bas de la fenêtre, le texte dans `color`.
fn band(ui: &mut egui::Ui, id: &str, text: &str, color: egui::Color32) {
    let p = Palette::of(ui);
    egui::Panel::bottom(id.to_string())
        .frame(
            egui::Frame::NONE
                .fill(p.panel)
                .inner_margin(egui::Margin::symmetric(12, 6)),
        )
        .show_separator_line(false)
        .show(ui, |ui| {
            let color = unicorns_ui::kit::readable(ui, color);
            ui.label(RichText::new(text).color(color).strong());
        });
}

/// La bande de la configuration, couleur d'avertissement, avec le bouton
/// « Ouvrir » (config.toml dans l'éditeur). Rend `true` s'il est cliqué.
fn config_band(ui: &mut egui::Ui, text: &str) -> bool {
    let p = Palette::of(ui);
    egui::Panel::bottom("config band".to_string())
        .frame(
            egui::Frame::NONE
                .fill(p.panel)
                .inner_margin(egui::Margin::symmetric(12, 6)),
        )
        .show_separator_line(false)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let clicked = ui.button("Ouvrir").clicked();
                let color = unicorns_ui::kit::readable(ui, p.warning);
                // Une ligne, coupée à la largeur de la fenêtre : egui montre
                // le texte entier au survol d'un libellé tronqué.
                ui.add(egui::Label::new(RichText::new(text).color(color).strong()).truncate());
                clicked
            })
            .inner
        })
        .inner
}

/// La pastille de mise à jour, à droite du titre : discrète, son texte en
/// info-bulle. Rend `true` si elle est cliquée.
fn update_badge(ui: &mut egui::Ui, p: &Palette, news: UpdateNews) -> bool {
    ui.add_space(8.0);
    ui.add(
        egui::Button::new(RichText::new(news.label()).small().color(p.text_weak))
            .fill(p.panel)
            .corner_radius(4),
    )
    .on_hover_text(news.text())
    .clicked()
}

/// « Redémarrer maintenant ? » : `Some(true)` confirmé, `Some(false)`
/// annulé, `None` tant qu'il est ouvert. Annuler a le focus : Entrée ne
/// tue rien par mégarde.
fn restart_dialog(ctx: &egui::Context, news: UpdateNews) -> Option<bool> {
    let message = news.restart_message();
    confirm_dialog(
        ctx,
        "redémarrer",
        "Redémarrer maintenant ?",
        Some(&message),
        "Redémarrer",
    )
}

/// « Fermer N onglets ? » : comme le redémarrage, Annuler par défaut.
fn close_dialog(ctx: &egui::Context, tabs: usize) -> Option<bool> {
    confirm_dialog(ctx, "fermer", &close_title(tabs), None, "Fermer")
}

/// Le titre de la confirmation de fermeture.
fn close_title(tabs: usize) -> String {
    if tabs > 1 {
        format!("Fermer {tabs} onglets ?")
    } else {
        format!("Fermer {tabs} onglet ?")
    }
}

/// Une confirmation : `Some(true)` confirmée (`confirm`, en rouge),
/// `Some(false)` annulée (Annuler, Échap, clic à côté), `None` tant
/// qu'elle est ouverte. Annuler a le focus : Entrée ne détruit rien par
/// mégarde.
fn confirm_dialog(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    message: Option<&str>,
    confirm: &str,
) -> Option<bool> {
    let response = Dialog::new(id, title).show(ctx, |ui| {
        if let Some(message) = message {
            ui.label(RichText::new(message).color(Palette::of(ui).text));
        }
        buttons(ui, |ui| {
            let confirm = unicorns_ui::kit::danger_button(ui, confirm, true);
            let cancel = ui.button("Annuler");
            if !cancel.has_focus() && !confirm.has_focus() {
                cancel.request_focus();
            }
            if cancel.clicked() {
                Some(false)
            } else if confirm.clicked() {
                Some(true)
            } else {
                None
            }
        })
    });
    match response.inner {
        None if response.dismissed => Some(false),
        choice => choice,
    }
}

/// Dessine une image de l'interface et rend la zone de la grille (en
/// points) et ce que l'utilisateur a demandé. `icon` est l'icône de l'app,
/// à gauche de la barre de titre.
pub fn ui(
    ui: &mut egui::Ui,
    state: &ChromeState,
    icon: Option<&egui::TextureHandle>,
) -> ChromeOutput {
    let p = Palette::of(ui);
    let (tab_events, new_tab, update_clicked) = egui::Panel::top("title bar")
        .frame(egui::Frame::NONE)
        .exact_size(TITLE_BAR_HEIGHT)
        .show_separator_line(false)
        .show(ui, |ui| {
            TitleBar::new(&p)
                .height(TITLE_BAR_HEIGHT)
                .icon(icon)
                .show(ui, |ui| {
                    let room = if state.update.is_some() {
                        BADGE_ROOM
                    } else {
                        0.0
                    };
                    let width = (ui.available_width() - room).max(0.0);
                    // Les onglets rétrécissent (puis défilent) : la pastille
                    // reste visible.
                    let (events, new_tab) = ui
                        .allocate_ui_with_layout(
                            egui::vec2(width, ui.available_height()),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| tab_strip(ui, &p, &state.tabs),
                        )
                        .inner;
                    let update = state.update.is_some_and(|news| update_badge(ui, &p, news));
                    (events, new_tab, update)
                })
        })
        .inner;
    if let Some(warning) = &state.warning {
        band(ui, "exit band", warning, p.warning);
    }
    if let Some(info) = &state.info {
        band(ui, "info band", info, p.accent);
    }
    let open_settings = state
        .config
        .as_deref()
        .is_some_and(|text| config_band(ui, text));
    let grid = egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| ui.max_rect())
        .inner;
    if let Some(label) = &state.scroll {
        // Discrète, en haut à droite de la zone ; les clics la traversent
        // (ils vont à la grille).
        egui::Area::new(egui::Id::unique("scroll label"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(grid.right_top() + egui::vec2(-10.0, 6.0))
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(p.panel)
                    .corner_radius(4)
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.label(RichText::new(label).small().color(p.text_weak));
                    });
            });
    }
    let restart = state
        .restart_dialog
        .and_then(|news| restart_dialog(ui.ctx(), news));
    let close = state
        .close_dialog
        .and_then(|tabs| close_dialog(ui.ctx(), tabs));
    // En dernier : les bords passent au-dessus du reste de l'interface.
    unicorns_ui::window::resize_edges(ui.ctx());
    ChromeOutput {
        grid,
        open_settings,
        update_clicked,
        restart,
        tab_events,
        new_tab,
        close,
    }
}

/// Les onglets sur le dégradé de la barre de titre, puis le bouton `+`
/// (comme ceux de browsingUnicorns : glyphe Phosphor blanc de 16 points).
/// Rend ce qui a été fait aux onglets et si `+` a été cliqué.
fn tab_strip(ui: &mut egui::Ui, p: &Palette, tabs: &[TabInfo]) -> (Vec<TabEvent>, bool) {
    let views: Vec<TabView> = tabs
        .iter()
        .map(|tab| TabView {
            key: tab.key,
            active: tab.active,
            label: &tab.label,
            icon: None,
            icon_color: None,
            modified: false,
            tooltip: tab.tooltip.as_deref(),
        })
        .collect();
    let strip = TabStrip {
        on_gradient: true,
        shrink: true,
        ..TabStrip::new(egui::Id::unique("onglets"))
    };
    let mut new_tab = false;
    let out = strip.show(
        ui,
        &views,
        p,
        |_, _| {},
        |ui| {
            new_tab = unicorns_ui::kit::icon_button(
                ui,
                RichText::new(egui_phosphor::regular::PLUS)
                    .color(Color32::WHITE)
                    .size(16.0),
                "Nouvel onglet",
            )
            .clicked();
        },
    );
    (out.events, new_tab)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case::zero(0, true, "0")]
    #[case::positif(3, true, "3")]
    #[case::ctrl_c_windows(-1_073_741_510, true, "0xC000013A")]
    #[case::negatif_ailleurs(-1, false, "-1")]
    fn le_code_de_sortie(#[case] code: i32, #[case] windows: bool, #[case] expected: &str) {
        assert_eq!(exit_code_text(code, windows), expected);
    }

    #[test]
    fn la_bande_de_fin() {
        assert_eq!(
            warning_text(&PaneState::Exited(ExitStatus { code: Some(3) }), false).as_deref(),
            Some("Le processus s'est terminé (code 3). Entrée pour relancer.")
        );
        assert_eq!(
            warning_text(&PaneState::Exited(ExitStatus { code: None }), true).as_deref(),
            Some("Le processus a été tué. Entrée pour relancer.")
        );
        assert_eq!(
            warning_text(&PaneState::Failed("introuvable".into()), true).as_deref(),
            Some("Impossible de lancer le shell : introuvable. Entrée pour réessayer.")
        );
        assert_eq!(warning_text(&PaneState::Running, true), None);
        assert_eq!(warning_text(&PaneState::Waiting, true), None);
    }

    #[test]
    fn la_bande_du_shell_introuvable() {
        let state = ChromeState::new(None, &PaneState::Running, Some("zsh"), Some("pwsh"));
        assert_eq!(
            state.info.as_deref(),
            Some("Shell « zsh » introuvable : pwsh ouvert à la place.")
        );
        assert_eq!(state.warning, None);
    }

    #[test]
    fn la_bande_de_la_police_introuvable() {
        let state = ChromeState::new(None, &PaneState::Running, None, None).with_info(Some(
            "Police « X » introuvable : Cascadia Mono PL utilisée.",
        ));
        assert_eq!(
            state.info.as_deref(),
            Some("Police « X » introuvable : Cascadia Mono PL utilisée.")
        );
        // Avec le shell introuvable : les deux, dans la même bande.
        let state = ChromeState::new(None, &PaneState::Running, Some("zsh"), Some("pwsh"))
            .with_info(Some(
                "Police « X » introuvable : Cascadia Mono PL utilisée.",
            ));
        assert_eq!(
            state.info.as_deref(),
            Some(
                "Shell « zsh » introuvable : pwsh ouvert à la place. \
                 Police « X » introuvable : Cascadia Mono PL utilisée."
            )
        );
        let state = ChromeState::new(None, &PaneState::Running, None, None).with_info(None);
        assert_eq!(state.info, None);
    }

    #[test]
    fn la_grille_estimee_avant_la_premiere_image() {
        let cell = CellSize {
            width: 15.0,
            height: 30.0,
        };
        // 1440 × 900 px à 150 % : barre de titre de 54 px, reste 846 px.
        assert_eq!(
            grid_size_estimate([1440, 900], 1.5, cell, 0),
            Some(GridSize { cols: 96, rows: 28 })
        );
        assert_eq!(
            grid_size_estimate([960, 600], 1.0, cell, 0),
            Some(GridSize { cols: 64, rows: 18 })
        );
        // Fenêtre sans taille (réduite) ou plus petite qu'une cellule.
        assert_eq!(grid_size_estimate([0, 0], 1.0, cell, 0), None);
        assert_eq!(grid_size_estimate([10, 600], 1.0, cell, 0), None);
        assert_eq!(grid_size_estimate([960, 50], 1.0, cell, 0), None);
    }

    /// La marge (points) est retirée des quatre côtés, arrondie en pixels.
    #[test]
    fn la_zone_de_la_grille_moins_la_marge() {
        let (origin, size) = padded_area([0.0, 36.0], [960.0, 600.0], 4, 1.5);
        // Zone : (0, 54) à (1440, 900) px ; marge 6 px.
        assert_eq!(origin, [6.0, 60.0]);
        assert_eq!(size, [1428.0, 834.0]);
        // Sans marge : la zone arrondie.
        assert_eq!(
            padded_area([0.0, 36.0], [960.0, 600.0], 0, 1.5),
            ([0.0, 54.0], [1440.0, 846.0])
        );
        // Plus de marge que de zone : rien.
        assert_eq!(padded_area([0.0, 0.0], [10.0, 10.0], 8, 1.0).1, [0.0, 0.0]);
    }

    /// La souris suit l'origine décalée par la marge : la marge n'est pas
    /// dans la grille, et la première cellule commence après elle.
    #[test]
    fn les_pixels_de_la_souris_tombent_apres_la_marge() {
        use crate::mouse::GridGeometry;
        let (origin, _) = padded_area([0.0, 36.0], [960.0, 600.0], 12, 1.0);
        let geometry = GridGeometry {
            origin,
            cell: [10.0, 20.0],
            size: GridSize { cols: 80, rows: 24 },
        };
        assert!(!geometry.contains([5.0, 50.0]));
        assert!(geometry.contains([12.0, 48.0]));
        let at = geometry.cell_at([12.0 + 25.0, 48.0 + 45.0]);
        assert_eq!((at.col, at.row), (2, 2));
    }

    #[test]
    fn la_grille_estimee_tient_compte_de_la_marge() {
        let cell = CellSize {
            width: 15.0,
            height: 30.0,
        };
        // 960 − 2 × 4 = 952 px : 63 colonnes au lieu de 64.
        assert_eq!(
            grid_size_estimate([960, 600], 1.0, cell, 4),
            Some(GridSize { cols: 63, rows: 18 })
        );
        // Comme la première image : la zone sous la barre de titre, moins
        // la marge (pas de redimensionnement du PTY juste après).
        for (inner, ppp, padding) in [([1440, 900], 1.5, 4), ([961, 601], 1.25, 13)] {
            let (_, [w, h]) = padded_area(
                [0.0, TITLE_BAR_HEIGHT],
                [inner[0] as f32 / ppp, inner[1] as f32 / ppp],
                padding,
                ppp,
            );
            assert_eq!(
                grid_size_estimate(inner, ppp, cell, padding),
                Some(GridSize::fit(w, h, cell))
            );
        }
        // Une marge qui ne laisse pas une cellule.
        assert_eq!(grid_size_estimate([60, 300], 1.0, cell, 25), None);
    }

    #[test]
    fn le_titre_par_defaut() {
        let state = ChromeState::new(None, &PaneState::Running, None, Some("pwsh"));
        assert_eq!(state.window_title(), "shellingUnicorns");
        let state = ChromeState::new(Some("  ".into()), &PaneState::Running, None, None);
        assert_eq!(state.window_title(), "shellingUnicorns");
        let state = ChromeState::new(Some("vim".into()), &PaneState::Running, None, None);
        assert_eq!(state.window_title(), "vim");
        assert_eq!(state.info, None);
    }

    #[test]
    fn l_etiquette_de_l_historique() {
        use application::grid::ScrollState;
        assert_eq!(scroll_label(ScrollState::default()), None);
        assert_eq!(
            scroll_label(ScrollState {
                offset: 0,
                history: 500
            }),
            None
        );
        assert_eq!(
            scroll_label(ScrollState {
                offset: 123,
                history: 4567
            })
            .as_deref(),
            Some("↑ 123 / 4\u{a0}567")
        );
        assert_eq!(
            scroll_label(ScrollState {
                offset: 1_000_000,
                history: 1_000_000
            })
            .as_deref(),
            Some("↑ 1\u{a0}000\u{a0}000 / 1\u{a0}000\u{a0}000")
        );
    }

    #[test]
    fn la_bande_de_la_configuration() {
        let state = ChromeState::new(None, &PaneState::Running, None, None);
        assert_eq!(state.config, None);
        let state = state.with_config(Some("config.toml : fonte : ligne 2 : clé inconnue".into()));
        assert_eq!(
            state.config.as_deref(),
            Some("config.toml : fonte : ligne 2 : clé inconnue")
        );
        // Les autres bandes n'en changent pas.
        assert_eq!(state.warning, None);
        assert_eq!(state.info, None);
    }

    /// Une image sans GPU, fenêtre de `width` × 600 points : la zone de la
    /// grille, et le texte de la bande de la configuration tel que dessiné
    /// (sa largeur, coupé ou non).
    fn frame_with_config(width: f32, config: Option<&str>) -> (egui::Rect, Option<(f32, bool)>) {
        let ctx = egui::Context::default();
        let state = ChromeState::new(None, &PaneState::Running, None, None)
            .with_config(config.map(Into::into));
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 600.0),
            )),
            ..Default::default()
        };
        let mut grid = egui::Rect::NOTHING;
        let mut output = ctx.run_ui(input, |ui| grid = super::ui(ui, &state, None).grid);
        output.textures_delta.clear();
        let band = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.job.text.starts_with("config.toml") => {
                    Some((text.galley.rect.width(), text.galley.elided))
                }
                _ => None,
            });
        (grid, band)
    }

    /// Un long problème tient sur une ligne, coupé à la largeur de la
    /// fenêtre (le texte entier au survol, comme tout libellé tronqué
    /// d'egui) : la grille ne rétrécit pas plus que pour un court.
    #[test]
    fn un_long_probleme_tient_sur_une_ligne() {
        let (short, band) = frame_with_config(500.0, Some("config.toml : fonte : ligne 2"));
        assert_eq!(band.map(|(_, elided)| elided), Some(false));
        let long =
            "config.toml : font.family : ligne 3 : « Une police au nom très long » introuvable ; "
                .repeat(4);
        let (truncated, band) = frame_with_config(500.0, Some(&long));
        let (without, _) = frame_with_config(500.0, None);
        assert!(short.height() < without.height());
        assert_eq!(truncated.height(), short.height());
        let (drawn, elided) = band.expect("la bande");
        assert!(elided, "texte coupé");
        assert!(drawn < 500.0, "dessiné sur {drawn}");
    }

    /// Une image sans GPU de `width` points de large : la zone de la
    /// grille, et le rectangle de l'étiquette de la pastille s'il est dessiné.
    fn frame_with_update(
        width: f32,
        title: Option<&str>,
        update: Option<UpdateNews>,
    ) -> (egui::Rect, Option<egui::Rect>) {
        let ctx = egui::Context::default();
        let tabs = vec![tab_info(0, true, title.map(Into::into), Some("pwsh"), None)];
        let state = ChromeState::new(title.map(Into::into), &PaneState::Running, None, None)
            .with_update(update, None)
            .with_tabs(tabs);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 600.0),
            )),
            ..Default::default()
        };
        let mut grid = egui::Rect::NOTHING;
        let mut output = ctx.run_ui(input, |ui| grid = super::ui(ui, &state, None).grid);
        output.textures_delta.clear();
        let badge = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.job.text == "v0.1.1 prête" => {
                    Some(text.visual_bounding_rect().intersect(clipped.clip_rect))
                }
                _ => None,
            });
        (grid, badge)
    }

    const V011: domain::update::Version = domain::update::Version {
        major: 0,
        minor: 1,
        patch: 1,
    };

    #[test]
    fn la_pastille_ne_change_ni_la_barre_ni_la_grille() {
        let (without, badge) = frame_with_update(800.0, None, None);
        assert!(badge.is_none());
        let (with, badge) = frame_with_update(800.0, None, Some(UpdateNews::NextLaunch(V011)));
        assert!(badge.is_some(), "la pastille est dessinée");
        assert_eq!(with, without);
    }

    /// Un long titre d'onglet (chemin, commande) : l'onglet rétrécit, la
    /// pastille reste visible.
    #[test]
    fn un_long_titre_ne_cache_pas_la_pastille() {
        let title = "C:\\un\\chemin\\très\\long ".repeat(20);
        let (_, badge) = frame_with_update(400.0, Some(&title), Some(UpdateNews::NextLaunch(V011)));
        let badge = badge.expect("la pastille est dessinée");
        // Entière, dans la barre, avant les boutons de la fenêtre.
        assert!(badge.width() > 20.0, "{badge:?}");
        assert!(
            badge.max.x <= 400.0 && badge.max.y <= TITLE_BAR_HEIGHT,
            "{badge:?}"
        );
    }

    #[test]
    fn l_etiquette_et_l_info_bulle_d_un_onglet() {
        let dir = std::path::PathBuf::from("projet");
        let tab = tab_info(3, true, Some("vim".into()), Some("pwsh"), Some(&dir));
        assert_eq!(tab.key, 3);
        assert!(tab.active);
        assert_eq!(tab.label, "vim");
        assert_eq!(tab.tooltip.as_deref(), Some("pwsh — projet"));
        // Sans titre (ou blanc) : le nom du profil.
        let tab = tab_info(0, false, Some("  ".into()), Some("pwsh"), None);
        assert_eq!(tab.label, "pwsh");
        assert_eq!(tab.tooltip.as_deref(), Some("pwsh"));
        // Ni titre ni profil (le shell se lance) : le nom de l'app.
        let tab = tab_info(0, false, None, None, None);
        assert_eq!(tab.label, "shellingUnicorns");
        assert_eq!(tab.tooltip, None);
    }

    #[test]
    fn le_titre_de_la_confirmation_de_fermeture() {
        assert_eq!(close_title(2), "Fermer 2 onglets ?");
        assert_eq!(close_title(12), "Fermer 12 onglets ?");
        assert_eq!(close_title(1), "Fermer 1 onglet ?");
    }

    /// Une image de 800 × 600 points avec `tabs` onglets (le premier actif)
    /// et `events` : ce que l'interface rend, et le rectangle de chaque
    /// onglet dessiné.
    fn frame_with_tabs(
        ctx: &egui::Context,
        labels: &[&str],
        events: Vec<egui::Event>,
    ) -> (ChromeOutput, Vec<egui::Rect>) {
        let tabs = labels
            .iter()
            .enumerate()
            .map(|(i, label)| tab_info(i as u64 + 10, i == 0, Some((*label).into()), None, None))
            .collect();
        let state = ChromeState::new(None, &PaneState::Running, None, None).with_tabs(tabs);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = None;
        let mut output = ctx.run_ui(input, |ui| out = Some(super::ui(ui, &state, None)));
        output.textures_delta.clear();
        let rects = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if labels.contains(&text.galley.text()) => {
                    Some(text.visual_bounding_rect())
                }
                _ => None,
            })
            .collect();
        (out.expect("une image"), rects)
    }

    #[test]
    fn les_onglets_sont_dans_la_barre_de_titre() {
        let ctx = egui::Context::default();
        let (out, rects) = frame_with_tabs(&ctx, &["pwsh", "bash"], Vec::new());
        assert_eq!(rects.len(), 2, "{rects:?}");
        for rect in &rects {
            assert!(rect.bottom() <= TITLE_BAR_HEIGHT, "{rect:?}");
        }
        // La grille commence sous la barre, comme sans onglets.
        assert_eq!(out.grid.top(), TITLE_BAR_HEIGHT);
        assert!(out.tab_events.is_empty());
        assert!(!out.new_tab);
    }

    #[test]
    fn un_clic_sur_un_onglet_l_active() {
        let ctx = egui::Context::default();
        let (_, rects) = frame_with_tabs(&ctx, &["pwsh", "bash"], Vec::new());
        let at = rects[1].center();
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame_with_tabs(
            &ctx,
            &["pwsh", "bash"],
            vec![egui::Event::PointerMoved(at), press(true)],
        );
        let (out, _) = frame_with_tabs(&ctx, &["pwsh", "bash"], vec![press(false)]);
        assert_eq!(out.tab_events, vec![TabEvent::Activate(11)]);
    }

    /// La confirmation de fermeture, image après image : `events` à la
    /// dernière. Rend ce que la dernière image a décidé.
    fn close_frames(events: Vec<egui::Event>) -> Option<bool> {
        let ctx = egui::Context::default();
        let state =
            ChromeState::new(None, &PaneState::Running, None, None).with_close_dialog(Some(3));
        let mut close = None;
        for events in [Vec::new(), Vec::new(), events] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| close = super::ui(ui, &state, None).close);
            output.textures_delta.clear();
        }
        close
    }

    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn la_confirmation_de_fermeture_attend_et_annule() {
        assert_eq!(close_frames(Vec::new()), None);
        assert_eq!(close_frames(vec![key(egui::Key::Escape)]), Some(false));
        // Annuler a le focus : Entrée ne ferme rien.
        assert_ne!(close_frames(vec![key(egui::Key::Enter)]), Some(true));
    }

    /// Le dialogue de redémarrage, image après image : `events` à la
    /// dernière. Rend ce que la dernière image a décidé.
    fn restart_frames(events: Vec<egui::Event>) -> Option<bool> {
        use domain::update::Version;
        let news = UpdateNews::NextLaunch(Version {
            major: 0,
            minor: 1,
            patch: 1,
        });
        let ctx = egui::Context::default();
        let state = ChromeState::new(None, &PaneState::Running, None, None)
            .with_update(Some(news), Some(news));
        let mut restart = None;
        for events in [Vec::new(), Vec::new(), events] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| restart = super::ui(ui, &state, None).restart);
            output.textures_delta.clear();
        }
        restart
    }

    #[test]
    fn le_dialogue_reste_ouvert_sans_reponse() {
        assert_eq!(restart_frames(Vec::new()), None);
    }

    #[test]
    fn echap_annule_le_redemarrage() {
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert_eq!(restart_frames(vec![escape]), Some(false));
    }

    #[test]
    fn entree_ne_redemarre_pas_par_megarde() {
        let enter = egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert_ne!(restart_frames(vec![enter]), Some(true));
    }
}
