//! Fenêtre de shellingUnicorns : boucle winit, rendu wgpu, interface egui +
//! unicorns-ui. Pas d'eframe : on garde la main sur la boucle et le GPU
//! (voir docs/BRIEF.md, « Choix techniques »).

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "branché à la grille en tâche 6 du jalon 3b")
)]
mod atlas;
mod chrome;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "branché à la grille en tâche 6 du jalon 3b")
)]
mod font;
mod gpu;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "branché à la grille en tâche 6 du jalon 3b")
)]
mod grid_renderer;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "branché à la grille en tâche 6 du jalon 3b")
)]
mod instances;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "branché à la grille en tâche 6 du jalon 3b")
)]
mod palette;
mod window;

use winit::event_loop::{ControlFlow, EventLoop};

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
}

/// Ouvre la fenêtre et rend la main quand elle est fermée.
pub fn run() -> Result<(), PresentationError> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = window::App::default();
    event_loop.run_app(&mut app)?;
    match app.error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
