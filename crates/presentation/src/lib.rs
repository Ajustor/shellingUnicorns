//! Fenêtre de shellingUnicorns : boucle winit, rendu wgpu, interface egui +
//! unicorns-ui. Pas d'eframe : on garde la main sur la boucle et le GPU
//! (voir docs/BRIEF.md, « Choix techniques »).

mod atlas;
mod blink;
mod chrome;
mod flow;
mod font;
mod fonts_loader;
mod gpu;
mod grid_renderer;
mod ime;
mod instances;
mod keymap;
mod latency;
#[cfg(target_os = "macos")]
mod macos;
mod mouse;
mod palette;
mod pane;
mod procedural;
mod settings;
mod timing;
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

/// Le chargement des polices du système.
pub type FontsLoader =
    Box<dyn FnOnce() -> std::sync::Arc<dyn application::ports::SystemFonts> + Send>;

/// Ce que la composition donne à la fenêtre : les ports et la configuration.
pub struct Services {
    pub sessions: Box<dyn application::ports::SessionFactory>,
    pub shells: Box<dyn application::ports::ShellDetector>,
    pub clipboard: Box<dyn application::ports::Clipboard>,
    /// Charge les polices du système (lent) : appelée sur un fil à part
    /// une fois la fenêtre ouverte ; d'ici là, pas de repli.
    pub fonts: FontsLoader,
    pub config: domain::config::Config,
    /// Le programme de `-e`, lancé à la place du shell de la
    /// configuration (sans détection des shells).
    pub command: Option<domain::profile::Profile>,
    /// Le dossier de départ du shell (`-d`, déjà absolu) ; sans effet sur
    /// `command`, qui porte le sien.
    pub start_dir: Option<std::path::PathBuf>,
    /// Les problèmes de la configuration lue au démarrage (bandeau).
    pub config_issues: Vec<domain::config::ConfigIssue>,
    /// config.toml et les thèmes : relus quand ils changent.
    pub config_store: std::sync::Arc<dyn application::ports::ConfigStore>,
    /// Ouvre config.toml dans l'éditeur du système (Ctrl+,).
    pub opener: Box<dyn application::ports::Opener>,
    /// Pour relire la configuration (raccourcis et défauts du système).
    pub platform: domain::keys::Platform,
    /// Le début du processus (mesure du démarrage).
    pub started: std::time::Instant,
    /// Les octets du tas Rust en cours, si l'app les compte (feature
    /// `memstats`) : journalisés après la première image et l'invite.
    pub heap: Option<fn() -> usize>,
}

/// Ouvre la fenêtre et rend la main quand elle est fermée.
pub fn run(services: Services) -> Result<(), PresentationError> {
    timing::set_start(services.started);
    let event_loop = EventLoop::<window::UserEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = window::App::new(services, event_loop.create_proxy());
    event_loop.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}
