//! La boucle winit : une fenêtre sans cadre, egui-winit pour les entrées,
//! egui-wgpu pour le dessin. On redessine seulement quand egui le demande.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{ViewportEvent, ViewportId, ViewportInfo};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::{Window, WindowId};

use crate::gpu::Gpu;
use crate::{chrome, PresentationError};

/// Délai au-delà duquel egui ne demande en fait pas de nouvelle image.
const NO_REPAINT: Duration = Duration::from_secs(60 * 60);

/// L'application, avant et après la création de la fenêtre.
#[derive(Default)]
pub struct App {
    running: Option<Running>,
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
}

/// Ce qu'une image demande à la boucle.
struct FrameOutcome {
    close: bool,
    repaint_delay: Duration,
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
        let response = running.egui.on_window_event(&running.window, &event);
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                running.gpu.resize(size.width, size.height);
                running.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let outcome = running.frame();
                if outcome.close {
                    event_loop.exit();
                    return;
                }
                self.next_repaint = if outcome.repaint_delay.is_zero() {
                    running.window.request_redraw();
                    None
                } else if outcome.repaint_delay < NO_REPAINT {
                    Some(Instant::now() + outcome.repaint_delay)
                } else {
                    None
                };
            }
            _ => {}
        }
        if response.repaint {
            running.window.request_redraw();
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

        Ok(Self {
            window,
            gpu,
            egui,
            renderer,
            viewport,
        })
    }

    /// Fait tourner egui une fois, applique ses commandes de fenêtre
    /// (déplacer, agrandir, fermer, redimensionner) et dessine l'image.
    fn frame(&mut self) -> FrameOutcome {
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
        self.paint(output.textures_delta, &primitives, pixels_per_point);

        FrameOutcome {
            close,
            repaint_delay,
        }
    }

    /// Envoie les textures et les triangles d'egui au GPU et présente l'image.
    /// Les textures sont envoyées même si l'image est sautée : egui ne les
    /// renvoie pas (l'atlas de la police n'est transmis qu'une fois).
    fn paint(
        &mut self,
        mut textures: egui::TexturesDelta,
        primitives: &[egui::ClippedPrimitive],
        pixels_per_point: f32,
    ) {
        for (id, deltas) in textures.set.drain() {
            for delta in deltas {
                self.renderer
                    .update_texture(&self.gpu.device, &self.gpu.queue, id, &delta);
            }
        }
        self.draw(primitives, pixels_per_point);
        // Après la soumission : wgpu garde en vie ce que l'image utilise encore.
        for id in textures.free.drain() {
            self.renderer.free_texture(&id);
        }
    }

    /// Dessine les triangles d'egui dans l'image suivante de la surface et la
    /// présente ; ne fait rien si la surface n'en donne pas.
    fn draw(&mut self, primitives: &[egui::ClippedPrimitive], pixels_per_point: f32) {
        let Some(frame) = self.gpu.acquire() else {
            return;
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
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
        {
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
        self.gpu
            .queue
            .submit(egui_commands.into_iter().chain([encoder.finish()]));
        self.window.pre_present_notify();
        self.gpu.queue.present(frame);
    }
}
