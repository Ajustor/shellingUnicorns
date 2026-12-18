//! La boucle winit : une fenêtre sans cadre, egui-winit pour les entrées,
//! egui-wgpu pour le dessin. On redessine seulement quand egui le demande,
//! au plus une fois par rafraîchissement de l'écran.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{ViewportEvent, ViewportId, ViewportInfo};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::monitor::MonitorHandle;
use winit::window::{Window, WindowId};

use crate::gpu::{Acquired, Gpu};
use crate::{chrome, PresentationError};

/// Délai au-delà duquel egui ne demande en fait pas de nouvelle image.
const NO_REPAINT: Duration = Duration::from_secs(60 * 60);

/// Fréquence supposée quand l'écran ne donne pas la sienne, en millihertz.
const DEFAULT_REFRESH_MILLIHERTZ: u32 = 60_000;

/// L'application, avant et après la création de la fenêtre.
#[derive(Default)]
pub struct App {
    running: Option<Running>,
    /// Quand dessiner la prochaine image, si elle est différée.
    next_repaint: Option<Instant>,
    /// La première erreur fatale, rendue par `run()` après la boucle.
    pub error: Option<PresentationError>,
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
}

/// Ce qu'une image demande à la boucle.
struct FrameOutcome {
    close: bool,
    repaint_delay: Duration,
    /// L'image a été sautée et une nouvelle tentative devrait réussir.
    retry: bool,
}

impl ApplicationHandler for App {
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
            WindowEvent::ScaleFactorChanged { .. } => running.refresh_monitor(true),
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
        })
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

        let output = ctx.run_ui(input, chrome::ui);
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
        let retry = self.paint(output.textures_delta, &primitives, pixels_per_point);

        FrameOutcome {
            close,
            repaint_delay,
            retry,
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
            // Au jalon 3, la grille du terminal sera dessinée dans cette même
            // passe, avant egui.
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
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
