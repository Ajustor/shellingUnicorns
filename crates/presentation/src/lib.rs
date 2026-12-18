//! Fenêtre de shellingUnicorns : boucle winit, rendu wgpu, interface egui +
//! unicorns-ui. Pas d'eframe : on garde la main sur la boucle et le GPU
//! (voir docs/BRIEF.md, « Choix techniques »).

mod atlas;
mod chrome;
mod demo;
mod font;
mod gpu;
mod grid_renderer;
mod instances;
// Branché à la fenêtre à la Task 5 du jalon 3c.
#[cfg_attr(not(test), allow(dead_code))]
mod keymap;
mod palette;
// Branché à la fenêtre à la Task 5 du jalon 3c.
#[cfg_attr(not(test), allow(dead_code))]
mod pane;
// Branché à la fenêtre à la Task 5 du jalon 3c.
#[cfg_attr(not(test), allow(dead_code))]
mod wake;
mod window;

use winit::event_loop::{ControlFlow, EventLoop};

pub use font::FontError;
pub use gpu::GpuError;

/// Ce qui empêche la fenêtre de s'ouvrir ou de tourner.
#[derive(Debug, thiserror::Error)]
pub enum PresentationError {
    #[error("boucle d'événements : {0}")]
    EventLoop(#[from] winit::error::EventLoopError),
    #[error("création de la fenêtre : {0}")]
    Window(#[from] winit::error::OsError),
    #[error(transparent)]
    Gpu(#[from] GpuError),
    #[error(transparent)]
    Font(#[from] FontError),
}

/// Ce que la composition donne à la fenêtre : les ports et la configuration.
pub struct Services {
    pub sessions: Box<dyn application::ports::SessionFactory>,
    pub shells: Box<dyn application::ports::ShellDetector>,
    pub config: domain::config::Config,
}

/// Ouvre la fenêtre et rend la main quand elle est fermée.
pub fn run(services: Services) -> Result<(), PresentationError> {
    let event_loop = EventLoop::<window::UserEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = window::App::new(services, event_loop.create_proxy());
    event_loop.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}
