//! La boucle winit : une fenêtre sans cadre, egui-winit pour la souris et
//! la taille, le clavier et l'IME vers le shell, egui-wgpu pour le dessin.
//! On redessine seulement quand egui ou la session le demandent, au plus
//! une fois par rafraîchissement de l'écran.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use application::grid::GridBuffer;
use application::ports::{Clipboard, ConfigStore, Notify, Opener, SystemFonts, Watch};
use application::use_cases::load_config::LoadConfig;
use domain::config::{Config, ConfigIssue, FONT_SIZE_RANGE};
use domain::grid::{CellSize, GridSize};
use domain::keys::{Action, Key, KeyBindings, Mods, NamedKey, Platform};
use domain::view::{Scroll, SelectOp};
use domain::vt::{encode_key, KeyInput, MouseButton};
use egui::{ViewportEvent, ViewportId, ViewportInfo};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, KeyEvent, Modifiers, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::monitor::MonitorHandle;
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{Window, WindowId};

use crate::atlas::{Atlases, GlyphAtlas};
use crate::blink::{self, BlinkClock, LoopWake};
use crate::chrome::ChromeState;
use crate::flow::FlowStats;
use crate::font::{
    choose_primary, missing_font_text, PrimaryChoice, Rasterizer, Variants, EMBEDDED,
};
use crate::gpu::{Acquired, Gpu};
use crate::grid_renderer::{AtlasFrame, GridRenderer};
use crate::ime::{ImeOutcome, ImeState};
use crate::instances::{Frame, Quads};
use crate::keymap::{self, KeyParts, Route};
use crate::latency::Latency;
use crate::mouse::{
    on_resize_edge, route_wheel, Command, GridGeometry, NotchAccumulator, Pointer, PointerSettings,
    WheelAccumulator, WheelDelta, WheelOutcome,
};
use crate::palette::TermPalette;
use crate::pane::{Pane, PaneEvent, PaneState};
use crate::settings::{self, Effect};
use crate::timing::{self, Milestone, Steps};
use crate::update_news::{restart_flow, BadgeAction, RestartFlow, UpdateNews};
use crate::wake::Wake;
use crate::{chrome, fonts_loader, PresentationError, Services};

/// Délai au-delà duquel egui ne demande en fait pas de nouvelle image.
const NO_REPAINT: Duration = Duration::from_secs(60 * 60);

/// Fréquence supposée quand l'écran ne donne pas la sienne, en millihertz.
const DEFAULT_REFRESH_MILLIHERTZ: u32 = 60_000;

/// Côté de l'atlas des glyphes au départ et au plus, en pixels (au plus
/// aussi la plus grande texture du GPU).
const ATLAS_SIZE: u32 = 1024;
const ATLAS_MAX_SIZE: u32 = 2048;

/// Côté de l'atlas des emoji au départ : petit (en RGBA, 1024² pèse
/// 4 Mo), il grandit au besoin jusqu'au même maximum.
const COLOR_ATLAS_SIZE: u32 = 256;

/// Des atlas vides, masques et couleur, jusqu'à `max` pixels de côté.
fn new_atlases(max: u32) -> Atlases {
    Atlases::new(
        GlyphAtlas::new(ATLAS_SIZE, max),
        GlyphAtlas::new(COLOR_ATLAS_SIZE, max),
    )
}

/// La taille de la police en pixels physiques : `points` (configuration)
/// × 4/3 (convention 96 ppp des terminaux) × facteur d'échelle de l'écran.
fn font_pixels(points: f32, scale_factor: f64) -> f32 {
    points * 4.0 / 3.0 * scale_factor as f32
}

/// La taille de la police après `action` : un point de plus ou de moins,
/// dans les bornes de la configuration, ou `default` (celle de la
/// configuration). Les autres actions la laissent.
fn next_font_size(current: f32, action: Action, default: f32) -> f32 {
    let (min, max) = (*FONT_SIZE_RANGE.start(), *FONT_SIZE_RANGE.end());
    match action {
        Action::FontLarger => (current + 1.0).clamp(min, max),
        Action::FontSmaller => (current - 1.0).clamp(min, max),
        Action::FontReset => default.clamp(min, max),
        _ => current,
    }
}

/// Ce que les sessions envoient à la boucle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserEvent {
    /// Une session a changé (sortie, titre, fin du processus).
    SessionChanged,
    /// Les polices du système sont chargées.
    FontsLoaded,
    /// config.toml ou un thème a changé sur le disque.
    ConfigChanged,
    /// Une nouvelle du fil des mises à jour.
    Update,
}

/// L'application, avant et après la création de la fenêtre.
pub struct App {
    /// Les ports et la configuration, gardés jusqu'à l'ouverture de la
    /// fenêtre.
    services: Option<Services>,
    proxy: EventLoopProxy<UserEvent>,
    running: Option<Running>,
    /// Quand dessiner la prochaine image, si elle est différée.
    next_repaint: Option<Instant>,
    /// La première erreur fatale, rendue par `run()` après la boucle.
    pub error: Option<PresentationError>,
    /// « Redémarrer maintenant » confirmé : la boucle s'est arrêtée pour
    /// relancer la nouvelle version.
    restart: bool,
}

impl App {
    pub fn new(services: Services, proxy: EventLoopProxy<UserEvent>) -> Self {
        Self {
            services: Some(services),
            proxy,
            running: None,
            next_repaint: None,
            error: None,
            restart: false,
        }
    }

    /// La fenêtre s'est fermée pour redémarrer (« Redémarrer maintenant »).
    pub fn restart_requested(&self) -> bool {
        self.restart
    }
}

/// Ce que la fenêtre garde du fil des mises à jour.
struct UpdateReceiver {
    news: std::sync::mpsc::Receiver<UpdateNews>,
    set_policy: Box<dyn Fn(domain::update::UpdatePolicy) + Send>,
    site_url: String,
}

/// La fenêtre ouverte et tout ce qui la dessine.
struct Running {
    window: Arc<Window>,
    gpu: Gpu,
    egui: egui_winit::State,
    /// L'icône de la barre de titre, chargée une fois.
    icon: egui::TextureHandle,
    renderer: egui_wgpu::Renderer,
    viewport: ViewportInfo,
    /// Durée d'un rafraîchissement de l'écran : l'écart minimal entre deux
    /// images.
    frame_interval: Duration,
    /// L'écran dont `frame_interval` vient.
    monitor: Option<MonitorHandle>,
    /// Quand la dernière image a été dessinée.
    last_frame: Option<Instant>,
    /// Images dessinées depuis l'ouverture (journal de debug).
    frames: u64,
    /// La taille de la police, en points (Ctrl+= / Ctrl+- la changent).
    font_points: f32,
    /// La taille de la configuration (Ctrl+0 y revient).
    default_font_points: f32,
    /// La police à la taille de l'écran actuel.
    rasterizer: Rasterizer,
    /// Les polices du système, remplies par le fil de chargement.
    fonts_slot: Arc<OnceLock<Arc<dyn SystemFonts>>>,
    /// Les polices du système, une fois arrivées.
    fonts: Option<Arc<dyn SystemFonts>>,
    /// La famille de la configuration (`None` : l'embarquée).
    font_family: Option<String>,
    /// La police principale du système, une fois trouvée.
    primary: Option<Variants>,
    /// La bande d'information de la police (famille introuvable).
    font_info: Option<String>,
    atlas: Atlases,
    /// Côté maximal de l'atlas : `ATLAS_MAX_SIZE` ou la limite du GPU.
    atlas_max: u32,
    palette: TermPalette,
    grid_renderer: GridRenderer,
    /// La grille affichée : la copie de la session.
    grid: GridBuffer,
    /// Les quads de la dernière image, réutilisés d'une image à l'autre.
    quads: Quads,
    /// Le terminal : la session, sa taille, sa fin.
    pane: Pane,
    /// Le réveil de la boucle par la session (regroupé).
    wake: Arc<Wake>,
    /// Les raccourcis de l'app.
    keys: KeyBindings,
    /// Le presse-papiers du système.
    clipboard: Box<dyn Clipboard>,
    /// L'aiguillage de la souris sur la grille.
    pointer: Pointer,
    wheel: WheelAccumulator,
    /// Les crans de Ctrl+molette (taille de la police).
    font_notches: NotchAccumulator,
    /// La dernière position du pointeur (pixels physiques).
    cursor_px: Option<[f32; 2]>,
    /// Les pixels par point de la dernière image.
    pixels_per_point: f32,
    /// Les modificateurs du dernier `ModifiersChanged`.
    modifiers: Modifiers,
    /// La fenêtre a le focus (dernier `Focused`) : sans, le curseur est
    /// un contour et ne clignote pas.
    focused: bool,
    /// La composition en cours de l'IME.
    ime: ImeState,
    /// La dernière frappe ou sortie : le clignotement repart allumé.
    blink: BlinkClock,
    /// Le curseur tel qu'il est dans le tampon du GPU (allumé ou éteint
    /// par le clignotement).
    cursor_lit: bool,
    /// La session est à relire (sortie, fin, ouverture finie, touche hors
    /// session, première image).
    session_stale: bool,
    /// Les quads sont à reconstruire (grille relue, zone déplacée, atlas
    /// reconstruit).
    quads_stale: bool,
    /// L'origine (pixels) de la zone de la dernière construction des quads.
    grid_origin: [f32; 2],
    /// La taille demandée au panneau à la dernière image.
    grid_size: Option<GridSize>,
    /// La zone IME donnée à la fenêtre (position et taille du curseur).
    ime_area: Option<([i32; 2], [u32; 2])>,
    /// Le titre donné à la fenêtre.
    title: String,
    /// Les étapes du démarrage (journal `debug`).
    steps: Steps,
    /// Le flot de sortie (octets, écart entre images), journalisé à la
    /// fermeture.
    flow: FlowStats,
    /// La latence touche → image, journalisée à la fermeture.
    latency: Latency,
    /// Les octets reçus de la session à la dernière copie de sa grille :
    /// ceux que l'image montre (flot et latence).
    shown_bytes: u64,
    /// Le compteur du tas Rust (feature `memstats` de l'app).
    heap: Option<fn() -> usize>,
    /// Une image avec du texte du shell a été dessinée (fin de la mesure
    /// du démarrage).
    text_shown: bool,
    /// La grille de cette image a du texte pour la première fois.
    text_pending: bool,
    /// La configuration en cours (comparée à la relue).
    config: Config,
    /// Ses problèmes (bandeau).
    config_issues: Vec<ConfigIssue>,
    /// L'échec de la dernière ouverture des réglages (bandeau).
    settings_error: Option<String>,
    config_store: Arc<dyn ConfigStore>,
    opener: Box<dyn Opener>,
    platform: Platform,
    /// La surveillance de la configuration, arrêtée avec la fenêtre.
    _watch: Option<Watch>,
    /// Le fil des mises à jour, s'il tourne.
    updates: Option<UpdateReceiver>,
    /// La dernière nouvelle des mises à jour (pastille).
    update_news: Option<UpdateNews>,
    /// Le dialogue « Redémarrer maintenant ? », ouvert pour cette nouvelle.
    restart_dialog: Option<UpdateNews>,
    /// Appelé à la première image présentée (fin de l'essai).
    on_first_frame: Option<Box<dyn FnOnce() + Send>>,
}

/// Les pixels d'une cellule, pour les réponses de la session (CSI 14 t).
fn cell_pixels(width: f32, height: f32) -> (u16, u16) {
    (width.round() as u16, height.round() as u16)
}

fn pointer_settings(config: &Config) -> PointerSettings {
    PointerSettings {
        copy_on_select: config.copy_on_select,
        right_click_paste: config.right_click_paste,
    }
}

/// Ce qu'une image demande à la boucle.
struct FrameOutcome {
    close: bool,
    repaint_delay: Duration,
    /// L'image a été sautée et une nouvelle tentative devrait réussir.
    retry: bool,
    /// « Redémarrer maintenant » : fermer pour relancer.
    restart: bool,
}

impl App {
    /// Dessine une image et applique ce qu'elle demande (fermer, image
    /// suivante).
    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        let Some(running) = self.running.as_mut() else {
            return;
        };
        self.next_repaint = None;
        let outcome = running.frame();
        if outcome.restart {
            self.restart = true;
            event_loop.exit();
            return;
        }
        if outcome.close {
            event_loop.exit();
            return;
        }
        if outcome.retry || outcome.repaint_delay.is_zero() {
            running.request_repaint(&mut self.next_repaint);
        } else if outcome.repaint_delay < NO_REPAINT {
            let at = Instant::now() + outcome.repaint_delay;
            self.next_repaint = Some(self.next_repaint.map_or(at, |next| next.min(at)));
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_some() {
            return;
        }
        let Some(services) = self.services.take() else {
            return;
        };
        match Running::open(event_loop, services, self.proxy.clone()) {
            Ok(running) => {
                let window = Arc::clone(&running.window);
                self.running = Some(running);
                // La fenêtre est créée invisible : la première image est
                // dessinée tout de suite (sans attendre un RedrawRequested,
                // qu'une fenêtre cachée peut ne pas recevoir), puis elle
                // apparaît, déjà peinte (pas d'éclair blanc ou noir).
                self.redraw(event_loop);
                // La première image a demandé la fermeture (shell fini
                // aussitôt) : pas d'apparition éclair.
                if event_loop.exiting() {
                    return;
                }
                window.set_visible(true);
                if let Some(running) = self.running.as_mut() {
                    running.steps.milestone(Milestone::WindowShown);
                    // Fenêtre montrée : l'essai a réussi, même si aucune
                    // image n'est encore présentée (lancée réduite, GPU qui
                    // réessaie).
                    running.end_trial();
                }
            }
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        let Some(running) = self.running.as_mut() else {
            return;
        };
        if event == UserEvent::FontsLoaded {
            if running.fonts_loaded() {
                running.request_repaint(&mut self.next_repaint);
            }
            return;
        }
        if event == UserEvent::Update {
            if running.poll_updates() {
                running.request_repaint(&mut self.next_repaint);
            }
            return;
        }
        if event == UserEvent::ConfigChanged {
            running.reload_config();
            if running.pane.poll_exit() == PaneEvent::Close {
                event_loop.exit();
                return;
            }
            running.request_repaint(&mut self.next_repaint);
            return;
        }
        running.session_stale = true;
        let minimized = running.window.is_minimized() == Some(true);
        // Réduite, la fenêtre ne dessine pas : pas un gel.
        if minimized {
            running.flow.suspend();
        } else {
            running.flow.woken(Instant::now());
        }
        if rearm_on_event(
            minimized,
            running.last_frame,
            Instant::now(),
            running.frame_interval,
        ) {
            running.wake.consumed();
        }
        if running.pane.poll_exit() == PaneEvent::Close {
            event_loop.exit();
            return;
        }
        if !minimized {
            running.request_repaint(&mut self.next_repaint);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(running) = self.running.as_mut() else {
            return;
        };
        // Le clavier et l'IME vont au shell, jamais à egui : avec sa
        // navigation au clavier, Tab puis Entrée actionneraient un bouton
        // de la barre de titre (réduire, fermer) pendant qu'on tape.
        match &event {
            // Le dialogue de redémarrage ouvert : le clavier est à lui
            // (Échap, Tab, Entrée), rien ne part au shell.
            WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_)
                if running.restart_dialog.is_some() => {}
            WindowEvent::KeyboardInput {
                event: key,
                is_synthetic,
                ..
            } => {
                // Synthétiques : les touches déjà enfoncées quand la fenêtre
                // prend le focus (elles seraient tapées une seconde fois).
                // Pendant une composition, les touches sont à l'IME.
                if !is_synthetic && running.ime.passes_keys() && running.key(key) {
                    running.request_repaint(&mut self.next_repaint);
                }
                return;
            }
            WindowEvent::Ime(ime) => {
                match running.ime.on_event(ime) {
                    ImeOutcome::Nothing => {}
                    ImeOutcome::Redraw => {
                        if running.ime.reveals_cursor(running.grid.scroll.offset) {
                            running.pane.scroll(Scroll::Bottom);
                            running.session_stale = true;
                        }
                        running.quads_stale = true;
                        running.request_repaint(&mut self.next_repaint);
                    }
                    ImeOutcome::Commit(text) => {
                        running.blink.activity(Instant::now());
                        running.pane.text(&text);
                        running.quads_stale = true;
                        running.request_repaint(&mut self.next_repaint);
                    }
                }
                return;
            }
            WindowEvent::ModifiersChanged(modifiers) => running.modifiers = *modifiers,
            // La souris sur la grille va au terminal ; ailleurs (barre de
            // titre, bords, bandes), à egui.
            WindowEvent::CursorMoved { position, .. } => {
                running.cursor_px = Some([position.x as f32, position.y as f32]);
                if running.restart_dialog.is_none() && running.pointer_moved() {
                    return;
                }
            }
            // Le dialogue ouvert : la souris est à lui, pas à la grille.
            WindowEvent::MouseInput { state, button, .. } => {
                if running.restart_dialog.is_none() && running.mouse_button(*state, *button) {
                    return;
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if running.restart_dialog.is_none() && running.mouse_wheel(*delta) {
                    return;
                }
            }
            WindowEvent::Focused(focused) => {
                // Un relâché peut ne jamais arriver une fois le focus perdu
                // (Alt+Tab pendant un tirer) : rien ne reste tenu.
                if !focused {
                    let commands = running.pointer.cancel();
                    running.run_mouse(commands);
                    // La composition est abandonnée (le clavier n'est jamais
                    // laissé avalé).
                    if running.ime.focus_lost() {
                        running.quads_stale = true;
                    }
                }
                running.pane.focus_changed(*focused);
                // Revenu au premier plan : le curseur allumé, phase pleine.
                running.blink.focus(*focused, Instant::now());
                log::debug!("focus : {focused}");
                if running.focused != *focused {
                    running.focused = *focused;
                    // Le curseur change de forme (plein ou contour).
                    running.quads_stale = true;
                    running.request_repaint(&mut self.next_repaint);
                }
            }
            _ => {}
        }
        // RedrawRequested ne passe pas par egui-winit : il y répond « à
        // redessiner », ce qui relancerait une image après chaque image.
        if matches!(event, WindowEvent::RedrawRequested) {
            self.redraw(event_loop);
            return;
        }

        let response = running.egui.on_window_event(&running.window, &event);
        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
                return;
            }
            WindowEvent::Resized(_) => {
                // La taille actuelle, pas celle de l'événement : il peut être
                // en retard sur la fenêtre.
                let size = running.window.inner_size();
                running.gpu.resize(size.width, size.height);
                running.request_repaint(&mut self.next_repaint);
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                running.refresh_monitor(true);
                running.rescale(scale_factor);
                running.request_repaint(&mut self.next_repaint);
            }
            // Changer d'écran peut changer la fréquence sans changer l'échelle.
            WindowEvent::Moved(_) => running.refresh_monitor(false),
            _ => {}
        }
        if response.repaint {
            running.request_repaint(&mut self.next_repaint);
        }
    }

    /// Tous les chemins de sortie passent ici (fin du processus, fermeture
    /// de la fenêtre) : les résumés des mesures.
    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(running) = self.running.as_ref() {
            let summary = running.flow.summary(running.pane.bytes_received());
            log::info!("{}", summary.line());
            match running.latency.summary() {
                Some(summary) => log::info!("{}", summary.line()),
                None => log::info!("latence : touche → image, aucune frappe mesurée"),
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Le clignotement du curseur : un réveil à son prochain
        // basculement, seulement s'il clignote (focus, pas réduite).
        let Some(running) = self.running.as_ref() else {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        };
        let blink = running
            .blink_state()
            .map(|(lit, at)| (lit != running.cursor_lit, at));
        match blink::wake(self.next_repaint, blink, Instant::now()) {
            LoopWake::Redraw => {
                self.next_repaint = None;
                running.window.request_redraw();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            LoopWake::Until(at) => event_loop.set_control_flow(ControlFlow::WaitUntil(at)),
            LoopWake::Wait => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }
}

/// Le réveil doit-il être réarmé par l'événement de session lui-même ?
/// Quand les images viennent, c'est l'image qui le réarme (juste avant de
/// relire la session) : un seul réveil par image, même sous un flot. Mais
/// une fenêtre réduite, cachée ou couverte ne reçoit pas d'image, et
/// `WM_PAINT` n'arrive sous Windows que quand la file est vide : sans
/// réarmement ici, la fin du processus, notifiée après une sortie, ne
/// réveillerait plus la boucle. D'où : réduite, aucune image encore, ou
/// pas d'image depuis plus de 4 rafraîchissements.
fn rearm_on_event(
    minimized: bool,
    last_frame: Option<Instant>,
    now: Instant,
    frame_interval: Duration,
) -> bool {
    minimized
        || last_frame.is_none_or(|last| now.saturating_duration_since(last) > frame_interval * 4)
}

/// La durée d'un rafraîchissement de `monitor`, 60 Hz si l'écran est
/// inconnu ou ne la donne pas.
fn frame_interval(monitor: Option<&MonitorHandle>) -> Duration {
    let millihertz = monitor
        .and_then(|monitor| monitor.refresh_rate_millihertz())
        .filter(|&mhz| mhz > 0)
        .unwrap_or(DEFAULT_REFRESH_MILLIHERTZ);
    log::info!(
        "fréquence de l'écran : {} Hz",
        f64::from(millihertz) / 1000.0
    );
    Duration::from_secs_f64(1000.0 / f64::from(millihertz))
}

/// Le nom de l'app pour le bureau : `WM_CLASS` sous X11, `app_id` sous
/// Wayland. Le même que le `.desktop` écrit par `scripts/install.sh`
/// (`shellingUnicorns.desktop`, `StartupWMClass=shellingUnicorns`), pour
/// que le bureau associe la fenêtre à son entrée et à son icône.
const APP_ID: &str = "shellingUnicorns";

#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
fn with_app_id(attributes: winit::window::WindowAttributes) -> winit::window::WindowAttributes {
    // X11 et Wayland lisent le même champ : un seul appel suffit.
    use winit::platform::x11::WindowAttributesExtX11;
    attributes.with_name(APP_ID, APP_ID)
}

#[cfg(not(all(unix, not(target_vendor = "apple"), not(target_os = "android"))))]
fn with_app_id(attributes: winit::window::WindowAttributes) -> winit::window::WindowAttributes {
    let _ = APP_ID;
    attributes
}

impl Running {
    /// Crée la fenêtre sans cadre, son GPU et l'état egui, avec le look
    /// unicorns-ui.
    fn open(
        event_loop: &ActiveEventLoop,
        services: Services,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Result<Self, PresentationError> {
        let mut steps = Steps::new(services.started);
        steps.mark("boucle prête");
        let attributes = with_app_id(crate::icon::with_icon(Window::default_attributes()))
            .with_title("shellingUnicorns")
            .with_decorations(false)
            .with_inner_size(LogicalSize::new(960.0, 600.0))
            .with_min_inner_size(LogicalSize::new(400.0, 240.0))
            // Montrée après la première image (voir `resumed`).
            .with_visible(false);
        let window = Arc::new(event_loop.create_window(attributes)?);
        // Directement, pas par egui-winit : il ne la change que quand un
        // champ de texte d'egui prend ou perd le focus (aucun ici).
        window.set_ime_allowed(true);
        steps.mark("fenêtre créée");

        // Le shell d'abord : il se lance sur son fil pendant que le GPU
        // s'ouvre ici, à la taille que la première image donnera à la zone.
        let font_points = services.config.font_size;
        let rasterizer =
            Rasterizer::new(EMBEDDED, font_pixels(font_points, window.scale_factor()))?;
        log::info!(
            "police : {} px, cellule {:?}",
            rasterizer.px(),
            rasterizer.metrics()
        );
        let Services {
            sessions,
            shells,
            clipboard,
            fonts: load_fonts,
            config,
            command,
            start_dir,
            config_issues,
            config_store,
            opener,
            platform,
            heap,
            updates,
            on_first_frame,
            ..
        } = services;
        #[cfg(target_os = "macos")]
        crate::macos::set_option_as_alt(&window, config.option_as_alt);
        let watch = {
            let proxy = Mutex::new(proxy.clone());
            let changed = move || {
                let proxy = proxy.lock().unwrap_or_else(PoisonError::into_inner);
                // La boucle est fermée : plus personne à prévenir.
                let _ = proxy.send_event(UserEvent::ConfigChanged);
            };
            match config_store.watch(Box::new(changed)) {
                Ok(watch) => Some(watch),
                Err(error) => {
                    log::warn!("configuration non surveillée : {error}");
                    None
                }
            }
        };
        steps.mark("surveillance de la configuration");
        // Le fil des mises à jour réveille la boucle à chaque nouvelle.
        let updates = updates.map(|link| {
            let proxy = Mutex::new(proxy.clone());
            let wake: Box<dyn Fn() + Send + Sync> = Box::new(move || {
                let proxy = proxy.lock().unwrap_or_else(PoisonError::into_inner);
                // La boucle est fermée : plus personne à prévenir.
                let _ = proxy.send_event(UserEvent::Update);
            });
            if link.waker.set(wake).is_err() {
                log::warn!("mises à jour : réveil déjà posé");
            }
            UpdateReceiver {
                news: link.news,
                set_policy: link.set_policy,
                site_url: link.site_url,
            }
        });
        // Les polices du système sur un fil à part : la première image
        // n'attend pas (le repli vient après, à l'arrivée).
        let fonts_slot: Arc<OnceLock<Arc<dyn SystemFonts>>> = Arc::new(OnceLock::new());
        {
            let proxy = proxy.clone();
            let spawned = fonts_loader::spawn(
                load_fonts,
                Arc::clone(&fonts_slot),
                move || {
                    timing::milestone(Milestone::SystemFonts, None);
                    // La boucle est fermée : plus personne à prévenir.
                    let _ = proxy.send_event(UserEvent::FontsLoaded);
                },
                || log::error!("polices du système : le chargement a échoué, pas de repli"),
            );
            if let Err(error) = spawned {
                log::warn!("polices du système : fil non lancé ({error}), pas de repli");
            }
        }
        let wake = Arc::new(Wake::new(move || {
            // La boucle est fermée : plus personne à réveiller.
            let _ = proxy.send_event(UserEvent::SessionChanged);
        }));
        let mut pane = Pane::new(
            sessions,
            shells,
            config.shell.clone(),
            config.close_on_exit,
            Arc::clone(&wake) as Arc<dyn Notify>,
        );
        pane.set_command(command);
        pane.set_start_dir(start_dir);
        let metrics = rasterizer.metrics();
        pane.set_colors(&config.theme);
        pane.set_default_cursor(config.cursor_style, config.cursor_blink);
        let (cell_w, cell_h) = cell_pixels(metrics.width, metrics.height);
        pane.set_cell_pixels(cell_w, cell_h);
        let inner = window.inner_size();
        let grid_size = chrome::grid_size_estimate(
            [inner.width, inner.height],
            window.scale_factor() as f32,
            CellSize {
                width: metrics.width,
                height: metrics.height,
            },
            config.padding,
        );
        if let Some(size) = grid_size {
            pane.set_size(size);
        }
        steps.mark("police et shell lancé");

        let gpu = Gpu::new(Arc::clone(&window), &mut steps)?;

        let ctx = egui::Context::default();
        // Ctrl +/− sont des raccourcis du terminal (taille de la police au
        // jalon 4) ; le zoom d'egui désaccorderait aussi la grille et sa zone.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        unicorns_ui::install(
            &ctx,
            &unicorns_ui::Palettes::family(),
            egui::ThemePreference::System,
        );
        steps.mark("egui + unicorns_ui::install");
        let icon = ctx.load_texture(
            "icône",
            crate::icon::color_image(),
            egui::TextureOptions::LINEAR,
        );
        let max_texture_side = gpu.device.limits().max_texture_dimension_2d as usize;
        let egui = egui_winit::State::new(
            ctx,
            ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(max_texture_side),
        );
        steps.mark("egui_winit::State");
        let renderer = egui_wgpu::Renderer::new(
            &gpu.device,
            gpu.config.format,
            egui_wgpu::RendererOptions::default(),
        );
        steps.mark("egui_wgpu::Renderer");
        let mut viewport = ViewportInfo::default();
        egui_winit::update_viewport_info(&mut viewport, egui.egui_ctx(), &window, true);
        let monitor = window.current_monitor();
        let frame_interval = frame_interval(monitor.as_ref());
        steps.mark("écran");
        let atlas_max = ATLAS_MAX_SIZE.min(gpu.device.limits().max_texture_dimension_2d);
        let atlas = new_atlases(atlas_max);
        let mut grid_renderer = GridRenderer::new(
            &gpu.device,
            gpu.config.format,
            atlas.mask.size(),
            atlas.color.size(),
        );
        grid_renderer.set_gamma(config.font_gamma);
        steps.mark("GridRenderer");

        let pixels_per_point = window.scale_factor() as f32;
        Ok(Self {
            window,
            gpu,
            egui,
            icon,
            renderer,
            viewport,
            frame_interval,
            monitor,
            last_frame: None,
            frames: 0,
            font_points,
            default_font_points: font_points,
            rasterizer,
            fonts_slot,
            fonts: None,
            font_family: config.font_family.clone(),
            primary: None,
            font_info: None,
            atlas,
            atlas_max,
            palette: TermPalette::new(&config.theme),
            grid_renderer,
            grid: GridBuffer::new(GridSize::MIN),
            quads: Quads::default(),
            pane,
            wake,
            keys: config.keys.clone(),
            clipboard,
            pointer: Pointer::new(pointer_settings(&config)),
            wheel: WheelAccumulator::default(),
            font_notches: NotchAccumulator::default(),
            cursor_px: None,
            pixels_per_point,
            modifiers: Modifiers::default(),
            focused: false,
            ime: ImeState::default(),
            blink: BlinkClock::new(Instant::now()),
            cursor_lit: true,
            session_stale: true,
            quads_stale: true,
            grid_origin: [0.0; 2],
            grid_size,
            ime_area: None,
            title: String::new(),
            steps,
            flow: FlowStats::default(),
            latency: Latency::default(),
            shown_bytes: 0,
            heap,
            text_shown: false,
            text_pending: false,
            config,
            config_issues,
            settings_error: None,
            config_store,
            opener,
            platform,
            _watch: watch,
            updates,
            update_news: None,
            restart_dialog: None,
            on_first_frame,
        })
    }

    /// config.toml ou un thème a changé : relit la configuration et
    /// applique ce qui a changé ; le bandeau suit ses problèmes.
    fn reload_config(&mut self) {
        let start = Instant::now();
        let loaded = LoadConfig {
            store: self.config_store.as_ref(),
            platform: self.platform,
        }
        .reload(&self.config);
        let old = std::mem::replace(&mut self.config, loaded.config);
        let effects = settings::apply(&old, &self.config);
        log::info!(
            "configuration relue en {:.1} ms : {} changement(s), {} problème(s)",
            start.elapsed().as_secs_f64() * 1000.0,
            effects.len(),
            loaded.issues.len()
        );
        for issue in &loaded.issues {
            log::warn!("configuration : {issue}");
        }
        self.config_issues = loaded.issues;
        // Le fichier a été relu : l'échec d'une ouverture passée ne vaut
        // plus (sinon le bandeau resterait sur une configuration propre).
        self.settings_error = None;
        let mut rescale = false;
        // La police en cours, rendue si la nouvelle ne se charge pas.
        let saved = (
            self.font_points,
            self.default_font_points,
            self.font_family.clone(),
            self.primary.clone(),
            self.font_info.clone(),
        );
        for effect in effects {
            let new = &self.config;
            match effect {
                Effect::FontFamily => {
                    log::info!(
                        "réglage : font.family {:?} → {:?}",
                        old.font_family,
                        new.font_family
                    );
                    self.font_family = new.font_family.clone();
                    self.primary = None;
                    self.font_info = None;
                    self.resolve_primary();
                    rescale = true;
                }
                Effect::FontSize => {
                    log::info!("réglage : font.size {} → {}", old.font_size, new.font_size);
                    self.font_points =
                        settings::font_points_after(self.font_points, old.font_size, new.font_size);
                    self.default_font_points = new.font_size;
                    rescale = true;
                }
                Effect::Gamma => {
                    log::info!(
                        "réglage : font.gamma {} → {}",
                        old.font_gamma,
                        new.font_gamma
                    );
                    self.grid_renderer.set_gamma(new.font_gamma);
                }
                Effect::Palette => {
                    log::info!(
                        "réglage : thème « {} » → « {} »",
                        old.theme.name,
                        new.theme.name
                    );
                    self.palette = TermPalette::new(&new.theme);
                    self.pane.set_colors(&new.theme);
                    self.quads_stale = true;
                }
                Effect::Keys => {
                    log::info!("réglage : raccourcis");
                    self.keys = new.keys.clone();
                }
                Effect::Pointer => {
                    log::info!(
                        "réglage : copy_on_select {}, right_click_paste {}",
                        new.copy_on_select,
                        new.right_click_paste
                    );
                    self.pointer.set_settings(pointer_settings(new));
                }
                Effect::CloseOnExit => {
                    log::info!(
                        "réglage : close_on_exit {:?} → {:?}",
                        old.close_on_exit,
                        new.close_on_exit
                    );
                    self.pane.set_close_on_exit(new.close_on_exit);
                }
                Effect::OptionAsAlt => {
                    log::info!(
                        "réglage : macos.option_as_alt {:?} → {:?}",
                        old.option_as_alt,
                        new.option_as_alt
                    );
                    #[cfg(target_os = "macos")]
                    crate::macos::set_option_as_alt(&self.window, new.option_as_alt);
                }
                Effect::Cursor => {
                    log::info!(
                        "réglage : cursor.style {:?}, cursor.blink {}",
                        new.cursor_style,
                        new.cursor_blink
                    );
                    self.pane
                        .set_default_cursor(new.cursor_style, new.cursor_blink);
                    // Le curseur se relit dans la session.
                    self.session_stale = true;
                }
                Effect::Padding => {
                    log::info!("réglage : window.padding {} → {}", old.padding, new.padding);
                    // La zone change : grille, PTY et quads suivent à la
                    // prochaine image (`prepare_grid`).
                    self.quads_stale = true;
                }
                Effect::NextSession => {
                    log::info!(
                        "réglage : shell {:?}, scrollback {} (sessions ouvertes ensuite)",
                        new.shell,
                        new.scrollback
                    );
                    self.pane.set_preferred(new.shell.clone());
                    self.pane.set_scrollback(new.scrollback);
                }
                Effect::Updates => {
                    log::info!("réglage : updates {:?} → {:?}", old.updates, new.updates);
                    if let Some(updates) = &self.updates {
                        (updates.set_policy)(new.updates);
                    }
                }
            }
        }
        if !rescale {
            return;
        }
        if self.rescale(self.window.scale_factor()) {
            log::info!(
                "police : {} pt, cellule {:?}",
                self.font_points,
                self.rasterizer.metrics()
            );
        } else {
            // Le rastériseur et l'atlas sont restés ceux d'avant : la
            // police décrite doit l'être aussi (zoom, repli, nom affiché).
            log::warn!("police non chargée : la précédente reste");
            (
                self.font_points,
                self.default_font_points,
                self.font_family,
                self.primary,
                self.font_info,
            ) = saved;
            // Et la configuration retenue aussi : la prochaine relecture du
            // même fichier réessaiera.
            self.config.font_family = old.font_family;
            self.config.font_size = old.font_size;
        }
    }

    /// Valide l'essai d'une nouvelle version, une seule fois (première
    /// image présentée ou fenêtre montrée, la première des deux).
    fn end_trial(&mut self) {
        if let Some(on_first_frame) = self.on_first_frame.take() {
            on_first_frame();
        }
    }

    /// Vide les nouvelles du fil des mises à jour et garde la dernière.
    /// Rend `true` si elle a changé.
    fn poll_updates(&mut self) -> bool {
        let Some(updates) = &self.updates else {
            return false;
        };
        let latest = updates.news.try_iter().last();
        match latest {
            Some(news) if Some(news) != self.update_news => {
                log::info!("mises à jour : {}", news.text());
                self.update_news = Some(news);
                true
            }
            _ => false,
        }
    }

    /// Un clic sur la pastille : le site, ou le redémarrage (demandé s'il
    /// tuerait le shell). Rend `true` s'il faut redémarrer tout de suite.
    fn update_clicked(&mut self) -> bool {
        let Some(news) = self.update_news else {
            return false;
        };
        match news.action() {
            BadgeAction::OpenSite => {
                if let Some(updates) = &self.updates {
                    if let Err(error) = self.opener.open_url(&updates.site_url) {
                        log::warn!("mises à jour : site non ouvert : {error}");
                    }
                }
                false
            }
            BadgeAction::Restart => {
                let live = usize::from(matches!(
                    self.pane.state(),
                    PaneState::Running | PaneState::Opening
                ));
                match restart_flow(live) {
                    RestartFlow::Now => true,
                    RestartFlow::Ask => {
                        self.restart_dialog = Some(news);
                        false
                    }
                }
            }
        }
    }

    /// Ctrl+, : le modèle s'il le faut, puis config.toml dans l'éditeur.
    fn open_settings(&mut self) {
        self.settings_error =
            settings::open_settings(self.config_store.as_ref(), self.opener.as_ref()).err();
        if let Some(error) = &self.settings_error {
            log::warn!("réglages : {error}");
        }
        // Le bandeau apparaît ou disparaît : la touche ne redessine pas
        // d'elle-même.
        self.window.request_redraw();
    }

    /// Recharge la police à la nouvelle échelle de l'écran. L'atlas repart
    /// de zéro : ses glyphes ont été rastérisés à l'ancienne taille.
    /// Rend `false` si la police n'a pas pu être chargée (l'ancienne reste).
    fn rescale(&mut self, scale_factor: f64) -> bool {
        match self.new_rasterizer(font_pixels(self.font_points, scale_factor)) {
            Ok(rasterizer) => {
                self.rasterizer = rasterizer;
                let metrics = self.rasterizer.metrics();
                let (width, height) = cell_pixels(metrics.width, metrics.height);
                self.pane.set_cell_pixels(width, height);
                // Un nouvel atlas : ni les glyphes, ni les « rien à
                // dessiner », ni les refus ne valent à la nouvelle taille.
                self.atlas = new_atlases(self.atlas_max);
                // Les quads pointent dans l'ancien atlas ; la taille de la
                // grille (et du PTY) suit à la prochaine image.
                self.quads_stale = true;
                true
            }
            Err(error) => {
                log::error!("police à l'échelle {scale_factor} : {error}");
                false
            }
        }
    }

    /// La police à `px` pixels par em : la principale du système si elle a
    /// été trouvée (l'embarquée si elle devient illisible), avec le repli.
    fn new_rasterizer(&self, px: f32) -> Result<Rasterizer, PresentationError> {
        if let (Some(variants), Some(fonts)) = (&self.primary, &self.fonts) {
            match Rasterizer::system(Arc::clone(fonts), variants.clone(), px) {
                Ok(rasterizer) => return Ok(rasterizer),
                Err(error) => log::warn!(
                    "police « {} » : {error}, police embarquée utilisée",
                    variants.regular.family
                ),
            }
        }
        let mut rasterizer = Rasterizer::new(EMBEDDED, px)?;
        if let Some(fonts) = &self.fonts {
            rasterizer.set_fonts(Arc::clone(fonts));
        }
        Ok(rasterizer)
    }

    /// Le tas Rust, si l'app le compte (feature `memstats`).
    fn log_heap(&self, when: &str) {
        if let Some(heap) = self.heap {
            log::info!(
                "tas Rust ({when}) : {:.1} Mo",
                heap() as f64 / (1024.0 * 1024.0)
            );
        }
    }

    /// Les polices du système sont arrivées : le repli est branché, ce que
    /// l'atlas n'avait pas pu dessiner est redemandé, et la police de la
    /// configuration remplace l'embarquée (une seule fois). Rend `true` si
    /// l'image est à refaire.
    fn fonts_loaded(&mut self) -> bool {
        let Some(fonts) = self.fonts_slot.get().cloned() else {
            return false;
        };
        self.rasterizer.set_fonts(Arc::clone(&fonts));
        self.fonts = Some(Arc::clone(&fonts));
        self.atlas.forget_missing();
        self.quads_stale = true;
        if self.resolve_primary() {
            // Nouvelles cellules : même chemin qu'un changement d'échelle
            // (atlas neufs, grille et PTY redimensionnés).
            self.rescale(self.window.scale_factor());
        }
        true
    }

    /// Cherche la famille de la configuration parmi les polices du système
    /// (si elles sont arrivées) : la principale, ou l'information « police
    /// introuvable ». Rend `true` si une police du système a été choisie
    /// (la fenêtre doit refaire sa police).
    fn resolve_primary(&mut self) -> bool {
        let Some(fonts) = self.fonts.clone() else {
            return false;
        };
        match choose_primary(&*fonts, self.font_family.as_deref()) {
            PrimaryChoice::System(variants) => {
                if !variants.regular.monospaced {
                    log::warn!(
                        "police « {} » : pas à chasse fixe, les caractères peuvent mal tenir dans les cellules",
                        variants.regular.family
                    );
                }
                log::info!(
                    "police « {} » (gras {}, italique {})",
                    variants.regular.family,
                    if variants.bold.is_some() {
                        "réel"
                    } else {
                        "synthétique"
                    },
                    if variants.italic.is_some() {
                        "réelle"
                    } else {
                        "synthétique"
                    },
                );
                self.primary = Some(variants);
                true
            }
            PrimaryChoice::Embedded => false,
            PrimaryChoice::Missing(family) => {
                log::warn!("police « {family} » introuvable : police embarquée utilisée");
                self.font_info = Some(missing_font_text(&family));
                false
            }
        }
    }

    /// Change la taille de la police (en points) : même chemin qu'un
    /// changement d'échelle de l'écran. Rend `true` si elle a changé.
    fn set_font_points(&mut self, points: f32) -> bool {
        if points == self.font_points {
            return false;
        }
        let previous = std::mem::replace(&mut self.font_points, points);
        if !self.rescale(self.window.scale_factor()) {
            // L'ancienne police reste : sa taille aussi.
            self.font_points = previous;
            return false;
        }
        log::info!(
            "police : {points} pt, cellule {:?}",
            self.rasterizer.metrics()
        );
        true
    }

    /// Relit la fréquence de l'écran de la fenêtre : toujours si `force`,
    /// sinon seulement si la fenêtre a changé d'écran.
    fn refresh_monitor(&mut self, force: bool) {
        let monitor = self.window.current_monitor();
        if force || monitor != self.monitor {
            self.frame_interval = frame_interval(monitor.as_ref());
            self.monitor = monitor;
        }
    }

    /// Le clignotement du curseur maintenant : `None` s'il ne clignote
    /// pas (allumé, pas de réveil), sinon s'il est allumé et le prochain
    /// basculement.
    fn blink_state(&self) -> Option<(bool, Instant)> {
        let cursor = self.grid.cursor;
        let state = blink::Cursor {
            blinking: cursor.blinking,
            visible: cursor.visible,
            composing: self.ime.preedit().is_some(),
            focused: self.focused,
            running: *self.pane.state() == PaneState::Running,
        };
        let minimized = || self.window.is_minimized() == Some(true);
        self.blink.state(state, minimized, Instant::now())
    }

    /// Le curseur doit-il être allumé maintenant (clignotement) ?
    fn cursor_lit_now(&self) -> bool {
        self.blink_state().is_none_or(|(lit, _)| lit)
    }

    /// Une touche : un raccourci de l'app est consommé, le reste va au
    /// panneau. Rend `true` si une image est à redessiner sans que la
    /// session le dise (touche hors session : relance, nouvel échec).
    fn key(&mut self, event: &KeyEvent) -> bool {
        let without_modifiers = event.key_without_modifiers();
        let parts = KeyParts {
            logical: &event.logical_key,
            without_modifiers: &without_modifiers,
            physical: event.physical_key,
            text: event.text.as_deref(),
            pressed: event.state == ElementState::Pressed,
            location: event.location,
        };
        // macOS : Option du côté non réglé compose, sans Alt.
        #[cfg(target_os = "macos")]
        let state = keymap::option_modifiers(
            self.modifiers.state(),
            self.config.option_as_alt,
            self.modifiers.lalt_state(),
            self.modifiers.ralt_state(),
        );
        #[cfg(not(target_os = "macos"))]
        let state = self.modifiers.state();
        let Some(input) = keymap::to_input(&parts, state, self.platform) else {
            return false;
        };
        let pane = &self.pane;
        let has_selection = || pane.has_selection();
        match keymap::route(&self.keys, &input, keymap::implemented, has_selection) {
            Route::Shell => {}
            Route::Action(action) => {
                self.action(action);
                return false;
            }
        }
        // En cours ou en ouverture, la session dira elle-même quand
        // redessiner ; sinon (relance, nouvel échec) c'est à nous.
        let live = matches!(self.pane.state(), PaneState::Running | PaneState::Opening);
        self.blink.activity(Instant::now());
        // `^` puis Entrée : l'accent en attente part d'abord.
        if let Some(accent) = keymap::pending_accent(&parts) {
            self.pane.text(accent);
        }
        // Seulement une touche qui envoie des octets (pas Maj, Ctrl ou
        // une touche morte seule) : l'écho attendu est le sien.
        let sends = self.pane.state() == &PaneState::Running
            && encode_key(&input, self.pane.modes()).is_some_and(|bytes| !bytes.is_empty());
        if sends {
            self.latency.key(Instant::now(), self.pane.bytes_received());
        }
        self.pane.key(&input);
        if live {
            false
        } else {
            self.session_stale = true;
            true
        }
    }

    /// La grille affichée, en pixels physiques (avant la première image :
    /// rien).
    fn geometry(&self) -> Option<GridGeometry> {
        self.grid_size?;
        let m = self.rasterizer.metrics();
        Some(GridGeometry {
            origin: self.grid_origin,
            cell: [m.width, m.height],
            size: self.grid.size(),
        })
    }

    /// `pos` est sur la grille, hors des bords de redimensionnement
    /// (qui restent à egui).
    fn over_grid(&self, geometry: &GridGeometry, pos: [f32; 2]) -> bool {
        if !geometry.contains(pos) {
            return false;
        }
        if !unicorns_ui::window::resizable(self.egui.egui_ctx()) {
            return true;
        }
        let size = self.window.inner_size();
        let ppp = self.pixels_per_point;
        !on_resize_edge(
            pos,
            [size.width as f32, size.height as f32],
            unicorns_ui::window::BORDER * ppp,
            // Les coins du bas d'unicorns-ui (8 points).
            8.0 * ppp,
        )
    }

    /// Le pointeur a bougé : rend `true` s'il est pris par le terminal (un
    /// bouton tenu depuis un appui sur la grille) ; sans bouton, egui le
    /// voit aussi.
    fn pointer_moved(&mut self) -> bool {
        let (Some(pos), Some(geometry)) = (self.cursor_px, self.geometry()) else {
            return false;
        };
        let held = self.pointer.is_held();
        if held || self.over_grid(&geometry, pos) {
            let mods = keymap::mods(self.modifiers.state());
            let commands = self
                .pointer
                .moved(geometry.cell_at(pos), mods, self.pane.modes());
            self.run_mouse(commands);
        }
        held
    }

    /// Un bouton : un appui sur la grille la prend jusqu'à son relâché
    /// (même hors de la fenêtre). Rend `true` si le terminal l'a pris.
    fn mouse_button(&mut self, state: ElementState, button: winit::event::MouseButton) -> bool {
        let button = match button {
            winit::event::MouseButton::Left => MouseButton::Left,
            winit::event::MouseButton::Right => MouseButton::Right,
            winit::event::MouseButton::Middle => MouseButton::Middle,
            _ => return self.pointer.is_held(),
        };
        let (Some(pos), Some(geometry)) = (self.cursor_px, self.geometry()) else {
            return false;
        };
        let at = geometry.cell_at(pos);
        let mods = keymap::mods(self.modifiers.state());
        let commands = match state {
            ElementState::Pressed if self.pointer.is_held() || self.over_grid(&geometry, pos) => {
                self.pointer
                    .press(button, at, mods, self.pane.modes(), Instant::now())
            }
            ElementState::Released if self.pointer.is_held() => {
                let mut commands = self.pointer.release(button, at, mods);
                // Relâché hors de la grille : plus rien ne reste tenu (les
                // autres boutons rapportés sont relâchés aussi).
                if !self.over_grid(&geometry, pos) {
                    commands.extend(self.pointer.cancel());
                }
                commands
            }
            _ => return false,
        };
        self.run_mouse(commands);
        true
    }

    /// La molette sur la grille : défilement, flèches ou application.
    fn mouse_wheel(&mut self, delta: MouseScrollDelta) -> bool {
        let (Some(pos), Some(geometry)) = (self.cursor_px, self.geometry()) else {
            return false;
        };
        if !self.pointer.is_held() && !self.over_grid(&geometry, pos) {
            return false;
        }
        let delta = match delta {
            MouseScrollDelta::LineDelta(_, y) => WheelDelta::Lines(y),
            MouseScrollDelta::PixelDelta(p) => WheelDelta::Pixels(p.y as f32),
        };
        let mods = keymap::mods(self.modifiers.state());
        let outcome = route_wheel(
            delta,
            mods,
            cfg!(target_os = "macos"),
            geometry.cell_at(pos),
            self.pane.modes(),
            geometry.cell[1],
            (&mut self.pointer, &mut self.wheel, &mut self.font_notches),
        );
        match outcome {
            WheelOutcome::Grid(commands) => self.run_mouse(commands),
            WheelOutcome::FontSteps(steps) => {
                let action = if steps > 0 {
                    Action::FontLarger
                } else {
                    Action::FontSmaller
                };
                let mut points = self.font_points;
                for _ in 0..steps.unsigned_abs() {
                    points = next_font_size(points, action, self.default_font_points);
                }
                if self.set_font_points(points) {
                    self.window.request_redraw();
                }
            }
        }
        true
    }

    /// Exécute ce que l'aiguillage de la souris demande.
    fn run_mouse(&mut self, commands: Vec<Command>) {
        for command in commands {
            match command {
                Command::Report(input) => self.pane.mouse(&input),
                Command::Select(op) => self.pane.select(op),
                Command::CopySelection => {
                    self.copy_selection();
                }
                Command::RightClick => {
                    if self.copy_selection() {
                        self.pane.select(SelectOp::Clear);
                    } else {
                        self.paste_clipboard();
                    }
                }
                Command::Scroll(lines) => self.pane.scroll(Scroll::Lines(lines)),
                Command::Arrows { up, count } => {
                    let arrow = KeyInput {
                        key: Key::Named(if up { NamedKey::Up } else { NamedKey::Down }),
                        mods: Mods::NONE,
                        text: None,
                        altgr: false,
                        keypad: false,
                    };
                    for _ in 0..count {
                        self.pane.key(&arrow);
                    }
                }
            }
        }
    }

    /// Une action de l'app (raccourci). Les changements de vue et de
    /// sélection reviennent par la notification de la session.
    fn action(&mut self, action: Action) {
        log::debug!("action {action}");
        match action {
            Action::Copy => {
                self.copy_selection();
            }
            Action::Paste => self.paste_clipboard(),
            Action::ScrollPageUp => self.pane.scroll(Scroll::PageUp),
            Action::ScrollPageDown => self.pane.scroll(Scroll::PageDown),
            Action::ScrollToTop => self.pane.scroll(Scroll::Top),
            Action::ScrollToBottom => self.pane.scroll(Scroll::Bottom),
            Action::FontLarger | Action::FontSmaller | Action::FontReset => {
                let points = next_font_size(self.font_points, action, self.default_font_points);
                if self.set_font_points(points) {
                    self.window.request_redraw();
                }
            }
            Action::OpenSettings => self.open_settings(),
            // jalon 6a : branché par la tâche des onglets
            Action::NewTab
            | Action::ClosePane
            | Action::NextTab
            | Action::PreviousTab
            | Action::GoToTab1
            | Action::GoToTab2
            | Action::GoToTab3
            | Action::GoToTab4
            | Action::GoToTab5
            | Action::GoToTab6
            | Action::GoToTab7
            | Action::GoToTab8
            | Action::GoToTab9 => {}
        }
    }

    /// Copie la sélection dans le presse-papiers ; rend `true` s'il y en
    /// avait une.
    fn copy_selection(&mut self) -> bool {
        let Some(text) = self.pane.selection_text() else {
            return false;
        };
        if let Err(error) = self.clipboard.set_text(&text) {
            log::warn!("copie : {error}");
        }
        true
    }

    /// Colle le texte du presse-papiers (filtré par la session).
    fn paste_clipboard(&mut self) {
        match self.clipboard.text() {
            Ok(Some(text)) => self.pane.paste(&text),
            Ok(None) => log::debug!("collage : presse-papiers sans texte"),
            Err(error) => log::debug!("collage : {error}"),
        }
    }

    /// Demande une image, tout de suite si un rafraîchissement de l'écran
    /// s'est écoulé depuis la dernière, sinon à la fin de ce
    /// rafraîchissement (`next_repaint`, attendu par `about_to_wait`).
    fn request_repaint(&self, next_repaint: &mut Option<Instant>) {
        let earliest = self.last_frame.map(|last| last + self.frame_interval);
        match earliest {
            Some(at) if Instant::now() < at => {
                *next_repaint = Some(next_repaint.map_or(at, |next| next.min(at)));
            }
            _ => self.window.request_redraw(),
        }
    }

    /// Fait tourner egui une fois, applique ses commandes de fenêtre
    /// (déplacer, agrandir, fermer, redimensionner) et dessine l'image.
    fn frame(&mut self) -> FrameOutcome {
        self.last_frame = Some(Instant::now());
        self.frames += 1;
        log::debug!("image {}", self.frames);
        // La session d'abord : la barre de titre et les bandes de cette
        // image montrent son état à jour (fin du processus, titre).
        let mut close = self.refresh_session() == PaneEvent::Close;
        let state_before = self.pane.state().clone();
        self.poll_updates();
        let ctx = self.egui.egui_ctx().clone();
        egui_winit::update_viewport_info(&mut self.viewport, &ctx, &self.window, false);
        let mut input = self.egui.take_egui_input(&self.window);
        input
            .viewports
            .insert(ViewportId::ROOT, self.viewport.clone());

        let chrome_state = ChromeState::new(
            self.pane.title(),
            self.pane.state(),
            self.pane.missing_preferred.as_deref(),
            self.pane.profile(),
        )
        .with_scroll(self.grid.scroll)
        .with_info(self.font_info.as_deref())
        .with_config(settings::banner(
            &self.config_issues,
            self.settings_error.as_deref(),
        ))
        .with_update(self.update_news, self.restart_dialog);
        if chrome_state.window_title() != self.title {
            self.title = chrome_state.window_title().to_string();
            self.window.set_title(&self.title);
        }
        let mut grid_area = egui::Rect::NOTHING;
        let mut open_settings = false;
        let mut update_clicked = false;
        let mut restart_choice = None;
        let icon = &self.icon;
        let output = ctx.run_ui(input, |ui| {
            let chrome = chrome::ui(ui, &chrome_state, Some(icon));
            grid_area = chrome.grid;
            open_settings = chrome.open_settings;
            update_clicked = chrome.update_clicked;
            restart_choice = chrome.restart;
        });
        if open_settings {
            self.open_settings();
        }
        let mut restart = false;
        let mut repaint_now = false;
        if update_clicked {
            restart = self.update_clicked();
            repaint_now = true;
        }
        match restart_choice {
            Some(true) => {
                log::info!("mises à jour : redémarrage confirmé");
                self.restart_dialog = None;
                restart = true;
            }
            Some(false) => {
                self.restart_dialog = None;
                repaint_now = true;
            }
            None => {}
        }
        if self.frames == 1 {
            self.steps.mark("image 1 : egui");
        }
        self.egui
            .handle_platform_output(&self.window, output.platform_output);

        let mut viewport_output = output.viewport_output;
        let (commands, repaint_delay) = viewport_output
            .remove(&ViewportId::ROOT)
            .map(|v| (v.commands, v.repaint_delay))
            .unwrap_or_default();
        let mut actions = Vec::new();
        egui_winit::process_viewport_commands(
            &ctx,
            &mut self.viewport,
            commands,
            &self.window,
            &mut actions,
        );
        close |= self
            .viewport
            .events
            .iter()
            .any(|event| matches!(event, ViewportEvent::Close));
        self.viewport.events.clear();

        let pixels_per_point = output.pixels_per_point;
        self.pixels_per_point = pixels_per_point;
        let primitives = ctx.tessellate(output.shapes, pixels_per_point);
        // Même si l'image est sautée ensuite : les masques téléversés ne le
        // sont qu'une fois.
        if self.prepare_grid(grid_area, pixels_per_point) == PaneEvent::Close {
            close = true;
        }
        // L'état a changé après la mise en page (relu après un
        // redimensionnement) : l'interface de cette image est en retard.
        let mut repaint_delay = repaint_delay;
        if *self.pane.state() != state_before || repaint_now {
            repaint_delay = Duration::ZERO;
        }
        if self.frames == 1 {
            self.steps.mark("image 1 : grille");
        }
        let retry = self.paint(output.textures_delta, &primitives, pixels_per_point);
        if !retry {
            let (now, bytes) = (Instant::now(), self.shown_bytes);
            self.flow.frame(now, bytes);
            if let Some(latency) = self.latency.frame(now, bytes) {
                log::debug!(
                    "latence : touche → image {:.1} ms",
                    latency.as_secs_f64() * 1000.0
                );
            }
        }
        if self.frames == 1 {
            self.steps.milestone(Milestone::FirstFrame);
            self.log_heap("première image");
        }
        // La première image vraiment présentée valide l'essai d'une
        // nouvelle version (une seule fois).
        if !retry {
            self.end_trial();
        }
        if self.text_pending && !retry {
            self.text_pending = false;
            self.text_shown = true;
            self.steps.milestone(Milestone::FirstText);
            self.log_heap("invite affichée");
        }

        FrameOutcome {
            close,
            repaint_delay,
            retry,
            restart,
        }
    }

    /// Remplit la zone `area` (en points) de la grille du panneau : donne
    /// sa taille au panneau, relit la session si elle a changé, et envoie
    /// les quads (s'ils ont changé), les nouveaux glyphes et les uniformes
    /// au GPU. Rend `Close` si le processus vient de se terminer et que le
    /// panneau doit se fermer.
    fn prepare_grid(&mut self, area: egui::Rect, pixels_per_point: f32) -> PaneEvent {
        // En pixels physiques entiers, la marge retirée (le fond de
        // l'image la remplit).
        let (origin, [width, height]) = chrome::padded_area(
            area.min.into(),
            area.max.into(),
            self.config.padding,
            pixels_per_point,
        );
        let metrics = self.rasterizer.metrics();
        // Jamais de taille dégénérée pour la session (fenêtre réduite, zone
        // plus petite qu'une cellule) : elle garde la dernière valide.
        let minimized = self.window.is_minimized() == Some(true);
        if !minimized && width >= metrics.width && height >= metrics.height {
            let size = GridSize::fit(
                width,
                height,
                CellSize {
                    width: metrics.width,
                    height: metrics.height,
                },
            );
            if self.grid_size != Some(size) {
                self.grid_size = Some(size);
                self.pane.set_size(size);
                // Relue tout de suite, à la nouvelle taille.
                self.session_stale = true;
            }
        }
        let event = self.refresh_session();
        if origin != self.grid_origin {
            self.grid_origin = origin;
            self.quads_stale = true;
        }

        let rebuilt = self.quads_stale;
        if rebuilt {
            log::debug!("quads reconstruits");
            self.quads_stale = false;
            let frame = Frame {
                origin,
                metrics,
                palette: &self.palette,
                focused: self.focused,
                scale: pixels_per_point,
                preedit: self.ime.view(),
            };
            let rasterizer = &mut self.rasterizer;
            let mut raster = |ch, style, span| rasterizer.rasterize(ch, style, span);
            self.quads
                .build_with_retry(&self.grid, &frame, &mut self.atlas, &mut raster);
        }
        let uploads = self.atlas.mask.take_uploads();
        let color_uploads = self.atlas.color.take_uploads();
        self.grid_renderer.prepare(
            &self.gpu.device,
            &self.gpu.queue,
            [self.gpu.config.width, self.gpu.config.height],
            AtlasFrame::new(self.atlas.mask.size(), &uploads),
            AtlasFrame::new(self.atlas.color.size(), &color_uploads),
            rebuilt.then(|| self.quads.as_slice()),
        );
        // Les quads construits ont le curseur allumé ; le clignotement ne
        // réécrit que les siens.
        if rebuilt {
            self.cursor_lit = true;
        }
        let lit = self.cursor_lit_now();
        if lit != self.cursor_lit {
            log::debug!("curseur {}", if lit { "allumé" } else { "éteint" });
            self.grid_renderer
                .patch(&self.gpu.queue, self.quads.cursor_patches(lit));
            self.cursor_lit = lit;
        }
        if rebuilt {
            self.place_ime(origin, metrics.width, metrics.height);
        }
        event
    }

    /// Relit la session si elle a changé : la copie de sa grille, sa fin
    /// (`Close` si le panneau doit se fermer).
    fn refresh_session(&mut self) -> PaneEvent {
        if !self.session_stale {
            return PaneEvent::None;
        }
        self.session_stale = false;
        // Avant la lecture : une sortie arrivée pendant la copie redemandera
        // un réveil.
        self.wake.consumed();
        // Avant la copie : une sortie arrivée pendant la copie sera
        // comptée à l'image suivante, jamais à une image qui ne la montre
        // pas.
        self.shown_bytes = self.pane.bytes_received();
        let event = self.pane.refresh(&mut self.grid);
        self.quads_stale = true;
        // Une sortie rallume le curseur.
        self.blink.activity(Instant::now());
        if !self.text_shown && self.grid.cells().iter().any(|cell| cell.ch != ' ') {
            self.text_pending = true;
        }
        event
    }

    /// Place la fenêtre de composition de l'IME sur le curseur, seulement
    /// quand il a bougé (sous Wayland, chaque appel renvoie un `Preedit`,
    /// donc une image).
    fn place_ime(&mut self, origin: [f32; 2], cell_width: f32, cell_height: f32) {
        let cursor = self.grid.cursor;
        // Hors de la vue : pas de case où placer l'IME (la composition
        // ramène la vue en bas).
        if !cursor.in_view {
            return;
        }
        let x = origin[0] + f32::from(cursor.col) * cell_width;
        let y = origin[1] + f32::from(cursor.row) * cell_height;
        let area = (
            [x.round() as i32, y.round() as i32],
            [cell_width.ceil() as u32, cell_height.ceil() as u32],
        );
        if self.ime_area != Some(area) {
            self.ime_area = Some(area);
            let ([x, y], [w, h]) = area;
            self.window
                .set_ime_cursor_area(PhysicalPosition::new(x, y), PhysicalSize::new(w, h));
        }
    }

    /// Envoie les textures et les triangles d'egui au GPU, puis dessine et
    /// présente l'image de la surface. Les envois ont lieu même si l'image
    /// est sautée : egui ne les refait pas (l'atlas de la police n'est
    /// transmis qu'une fois). L'image de la surface est tenue le moins
    /// longtemps possible. Rend `true` si l'image sautée est à retenter.
    fn paint(
        &mut self,
        mut textures: egui::TexturesDelta,
        primitives: &[egui::ClippedPrimitive],
        pixels_per_point: f32,
    ) -> bool {
        for (id, deltas) in textures.set.drain() {
            for delta in deltas {
                self.renderer
                    .update_texture(&self.gpu.device, &self.gpu.queue, id, &delta);
            }
        }
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.gpu.config.width, self.gpu.config.height],
            pixels_per_point,
        };
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("image"),
            });
        let egui_commands = self.renderer.update_buffers(
            &self.gpu.device,
            &self.gpu.queue,
            &mut encoder,
            primitives,
            &screen,
        );

        let (frame, retry) = match self.gpu.acquire() {
            Acquired::Frame(frame) => (Some(frame), false),
            Acquired::Skip { retry } => (None, retry),
        };
        if let Some(frame) = &frame {
            let view = frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            // La grille d'abord, egui par-dessus (sa zone centrale est
            // transparente).
            let [r, g, b, a] = self.palette.background().map(f64::from);
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            self.grid_renderer.paint(&mut pass);
            self.renderer.render(&mut pass, primitives, &screen);
        }
        // Soumis même sans image : les tampons d'egui restent à jour.
        self.gpu
            .queue
            .submit(egui_commands.into_iter().chain([encoder.finish()]));
        if let Some(frame) = frame {
            self.window.pre_present_notify();
            self.gpu.queue.present(frame);
        }

        // Après la soumission : wgpu garde en vie ce que l'image utilise encore.
        for id in textures.free.drain() {
            self.renderer.free_texture(&id);
        }
        retry
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(10);

    #[test]
    fn la_taille_de_la_police_en_pixels() {
        // Points × 4/3 (96 ppp) × échelle de l'écran.
        assert_eq!(font_pixels(12.0, 1.0), 16.0);
        assert_eq!(font_pixels(12.0, 1.5), 24.0);
        assert_eq!(font_pixels(13.5, 2.0), 36.0);
    }

    #[rstest::rstest]
    #[case(12.0, Action::FontLarger, 13.0)]
    #[case(12.0, Action::FontSmaller, 11.0)]
    #[case(72.0, Action::FontLarger, 72.0)]
    #[case(71.5, Action::FontLarger, 72.0)]
    #[case(6.0, Action::FontSmaller, 6.0)]
    #[case(6.5, Action::FontSmaller, 6.0)]
    #[case(30.0, Action::FontReset, 14.0)]
    #[case(30.0, Action::Copy, 30.0)]
    fn la_taille_suivante_de_la_police(
        #[case] current: f32,
        #[case] action: Action,
        #[case] expected: f32,
    ) {
        assert_eq!(next_font_size(current, action, 14.0), expected);
    }

    #[test]
    fn le_reveil_est_rearme_par_l_evenement_quand_les_images_ne_viennent_pas() {
        let now = Instant::now();
        // Aucune image encore, ou fenêtre réduite : l'événement réarme.
        assert!(rearm_on_event(false, None, now, FRAME));
        assert!(rearm_on_event(true, Some(now), now, FRAME));
        // Pas d'image depuis plus de 4 rafraîchissements (cachée, couverte).
        assert!(rearm_on_event(false, Some(now - FRAME * 5), now, FRAME));
    }

    #[test]
    fn les_images_qui_viennent_rearment_le_reveil_elles_memes() {
        let now = Instant::now();
        assert!(!rearm_on_event(false, Some(now), now, FRAME));
        assert!(!rearm_on_event(false, Some(now - FRAME * 3), now, FRAME));
        assert!(!rearm_on_event(false, Some(now - FRAME * 4), now, FRAME));
    }
}
