//! La boucle winit : une fenêtre sans cadre, egui-winit pour les entrées,
//! egui-wgpu pour le dessin. On redessine seulement quand egui le demande,
//! au plus une fois par rafraîchissement de l'écran.

use std::sync::Arc;
use std::time::{Duration, Instant};

use application::grid::GridBuffer;
use domain::grid::{CellSize, GridSize};
use domain::theme::Theme;
use egui::{ViewportEvent, ViewportId, ViewportInfo};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::monitor::MonitorHandle;
use winit::window::{Window, WindowId};

use crate::atlas::GlyphAtlas;
use crate::font::{Rasterizer, EMBEDDED};
use crate::gpu::{Acquired, Gpu};
use crate::grid_renderer::GridRenderer;
use crate::instances::{Frame, Quads};
use crate::palette::TermPalette;
use crate::{chrome, demo, PresentationError, Services};

/// Délai au-delà duquel egui ne demande en fait pas de nouvelle image.
const NO_REPAINT: Duration = Duration::from_secs(60 * 60);

/// Fréquence supposée quand l'écran ne donne pas la sienne, en millihertz.
const DEFAULT_REFRESH_MILLIHERTZ: u32 = 60_000;

/// Taille de la police du terminal, en points.
const FONT_POINTS: f32 = 13.0;

/// Côté de l'atlas des glyphes au départ et au plus, en pixels (au plus
/// aussi la plus grande texture du GPU).
const ATLAS_SIZE: u32 = 1024;
const ATLAS_MAX_SIZE: u32 = 2048;

/// La taille de la police en pixels physiques : points × 4/3 (convention
/// 96 ppp des terminaux) × facteur d'échelle de l'écran.
fn font_pixels(scale_factor: f64) -> f32 {
    FONT_POINTS * 4.0 / 3.0 * scale_factor as f32
}

/// Ce que les sessions envoient à la boucle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserEvent {
    /// Une session a changé (sortie, titre, fin du processus).
    // Envoyé par le réveil des sessions, branché à la Task 5 du jalon 3c.
    #[allow(dead_code)]
    SessionChanged,
}

/// L'application, avant et après la création de la fenêtre.
pub struct App {
    /// Les ports et la configuration, gardés jusqu'à l'ouverture de la
    /// fenêtre.
    // Lus quand le panneau est branché (Task 5 du jalon 3c).
    #[allow(dead_code)]
    services: Option<Services>,
    #[allow(dead_code)]
    proxy: EventLoopProxy<UserEvent>,
    running: Option<Running>,
    /// Quand dessiner la prochaine image, si elle est différée.
    next_repaint: Option<Instant>,
    /// La première erreur fatale, rendue par `run()` après la boucle.
    pub error: Option<PresentationError>,
}

impl App {
    pub fn new(services: Services, proxy: EventLoopProxy<UserEvent>) -> Self {
        Self {
            services: Some(services),
            proxy,
            running: None,
            next_repaint: None,
            error: None,
        }
    }
}

/// La fenêtre ouverte et tout ce qui la dessine.
struct Running {
    window: Arc<Window>,
    gpu: Gpu,
    egui: egui_winit::State,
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
    /// La police à la taille de l'écran actuel.
    rasterizer: Rasterizer,
    atlas: GlyphAtlas,
    /// Côté maximal de l'atlas : `ATLAS_MAX_SIZE` ou la limite du GPU.
    atlas_max: u32,
    palette: TermPalette,
    grid_renderer: GridRenderer,
    /// La grille affichée (démonstration jusqu'au jalon 3c).
    grid: GridBuffer,
    /// Les quads de la dernière image, réutilisés d'une image à l'autre.
    quads: Quads,
}

/// Ce qu'une image demande à la boucle.
struct FrameOutcome {
    close: bool,
    repaint_delay: Duration,
    /// L'image a été sautée et une nouvelle tentative devrait réussir.
    retry: bool,
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_some() {
            return;
        }
        match Running::open(event_loop) {
            Ok(running) => {
                running.window.request_redraw();
                self.running = Some(running);
            }
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(running) = self.running.as_mut() else {
            return;
        };
        // RedrawRequested ne passe pas par egui-winit : il y répond « à
        // redessiner », ce qui relancerait une image après chaque image.
        if matches!(event, WindowEvent::RedrawRequested) {
            self.next_repaint = None;
            let outcome = running.frame();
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

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        match (self.next_repaint, self.running.as_ref()) {
            (Some(at), Some(running)) if Instant::now() >= at => {
                self.next_repaint = None;
                running.window.request_redraw();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            (Some(at), Some(_)) => event_loop.set_control_flow(ControlFlow::WaitUntil(at)),
            _ => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }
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

impl Running {
    /// Crée la fenêtre sans cadre, son GPU et l'état egui, avec le look
    /// unicorns-ui.
    fn open(event_loop: &ActiveEventLoop) -> Result<Self, PresentationError> {
        let attributes = Window::default_attributes()
            .with_title("shellingUnicorns")
            .with_decorations(false)
            .with_inner_size(LogicalSize::new(960.0, 600.0))
            .with_min_inner_size(LogicalSize::new(400.0, 240.0));
        let window = Arc::new(event_loop.create_window(attributes)?);
        let gpu = Gpu::new(Arc::clone(&window))?;

        let ctx = egui::Context::default();
        unicorns_ui::install(
            &ctx,
            &unicorns_ui::Palettes::family(),
            egui::ThemePreference::System,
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
        let renderer = egui_wgpu::Renderer::new(
            &gpu.device,
            gpu.config.format,
            egui_wgpu::RendererOptions::default(),
        );
        let mut viewport = ViewportInfo::default();
        egui_winit::update_viewport_info(&mut viewport, egui.egui_ctx(), &window, true);
        let monitor = window.current_monitor();
        let frame_interval = frame_interval(monitor.as_ref());
        let rasterizer = Rasterizer::new(EMBEDDED, font_pixels(window.scale_factor()))?;
        log::info!(
            "police : {} px, cellule {:?}",
            rasterizer.px(),
            rasterizer.metrics()
        );
        let atlas_max = ATLAS_MAX_SIZE.min(gpu.device.limits().max_texture_dimension_2d);
        let atlas = GlyphAtlas::new(ATLAS_SIZE, atlas_max);
        let grid_renderer = GridRenderer::new(&gpu.device, gpu.config.format, atlas.size());

        Ok(Self {
            window,
            gpu,
            egui,
            renderer,
            viewport,
            frame_interval,
            monitor,
            last_frame: None,
            frames: 0,
            rasterizer,
            atlas,
            atlas_max,
            palette: TermPalette::new(&Theme::unicorns()),
            grid_renderer,
            grid: GridBuffer::new(GridSize::MIN),
            quads: Quads::default(),
        })
    }

    /// Recharge la police à la nouvelle échelle de l'écran. L'atlas repart
    /// de zéro : ses glyphes ont été rastérisés à l'ancienne taille.
    fn rescale(&mut self, scale_factor: f64) {
        match Rasterizer::new(EMBEDDED, font_pixels(scale_factor)) {
            Ok(rasterizer) => {
                self.rasterizer = rasterizer;
                self.atlas = GlyphAtlas::new(ATLAS_SIZE, self.atlas_max);
            }
            Err(error) => log::error!("police à l'échelle {scale_factor} : {error}"),
        }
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
        let ctx = self.egui.egui_ctx().clone();
        egui_winit::update_viewport_info(&mut self.viewport, &ctx, &self.window, false);
        let mut input = self.egui.take_egui_input(&self.window);
        input
            .viewports
            .insert(ViewportId::ROOT, self.viewport.clone());

        let mut grid_area = egui::Rect::NOTHING;
        let output = ctx.run_ui(input, |ui| grid_area = chrome::ui(ui));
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
        let close = self
            .viewport
            .events
            .iter()
            .any(|event| matches!(event, ViewportEvent::Close));
        self.viewport.events.clear();

        let pixels_per_point = output.pixels_per_point;
        let primitives = ctx.tessellate(output.shapes, pixels_per_point);
        // Même si l'image est sautée ensuite : les masques téléversés ne le
        // sont qu'une fois.
        self.prepare_grid(grid_area, pixels_per_point);
        let retry = self.paint(output.textures_delta, &primitives, pixels_per_point);

        FrameOutcome {
            close,
            repaint_delay,
            retry,
        }
    }

    /// Remplit la zone `area` (en points) de cellules : les quads de la
    /// grille, les nouveaux glyphes et les uniformes partent au GPU.
    fn prepare_grid(&mut self, area: egui::Rect, pixels_per_point: f32) {
        // En pixels physiques entiers : l'échantillonnage au plus proche et
        // les décalages entiers des glyphes en dépendent.
        let origin = [
            (area.min.x * pixels_per_point).round(),
            (area.min.y * pixels_per_point).round(),
        ];
        let width = (area.max.x * pixels_per_point).round() - origin[0];
        let height = (area.max.y * pixels_per_point).round() - origin[1];
        let metrics = self.rasterizer.metrics();
        let size = GridSize::fit(
            width,
            height,
            CellSize {
                width: metrics.width,
                height: metrics.height,
            },
        );
        if size != self.grid.size() {
            self.grid = demo::grid(size);
        }
        let frame = Frame {
            origin,
            metrics,
            palette: &self.palette,
        };
        let rasterizer = &mut self.rasterizer;
        let mut raster = |ch, style| rasterizer.rasterize(ch, style);
        self.quads
            .build_with_retry(&self.grid, &frame, &mut self.atlas, &mut raster);
        let uploads = self.atlas.take_uploads();
        self.grid_renderer.prepare(
            &self.gpu.device,
            &self.gpu.queue,
            [self.gpu.config.width, self.gpu.config.height],
            self.atlas.size(),
            &uploads,
            self.quads.as_slice(),
        );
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
