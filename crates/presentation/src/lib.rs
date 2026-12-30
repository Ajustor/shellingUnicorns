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
mod icon;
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
mod tab;
mod timing;
pub mod update_news;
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

/// Le réveil de la boucle, posé par la fenêtre dès qu'elle existe.
pub type Waker = std::sync::Arc<std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>>;

/// Le lien avec le fil des mises à jour (créé par l'app).
pub struct UpdateLink {
    /// Les nouvelles du fil.
    pub news: std::sync::mpsc::Receiver<update_news::UpdateNews>,
    /// Rempli par la fenêtre dès que la boucle existe : réveille la boucle
    /// quand une nouvelle arrive.
    pub waker: Waker,
    /// La politique relue dans config.toml (effet `Updates`).
    pub set_policy: Box<dyn Fn(domain::update::UpdatePolicy) + Send>,
    /// La page du site (nouvelle version seulement annoncée).
    pub site_url: String,
}

/// Comment la fenêtre s'est fermée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Closed,
    /// « Redémarrer maintenant » confirmé : l'app relance la nouvelle version.
    Restart,
}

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
    /// Le fil des mises à jour, s'il tourne.
    pub updates: Option<UpdateLink>,
    /// Appelé une fois, à la première image présentée ou quand la fenêtre
    /// est montrée, le premier des deux (fin de l'essai d'une nouvelle
    /// version).
    pub on_first_frame: Option<Box<dyn FnOnce() + Send>>,
}

/// Ouvre la fenêtre et rend la main quand elle est fermée, en disant
/// comment.
pub fn run(services: Services) -> Result<Exit, PresentationError> {
    timing::set_start(services.started);
    let event_loop = EventLoop::<window::UserEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = window::App::new(services, event_loop.create_proxy());
    event_loop.run_app(&mut app)?;
    let exit = if app.restart_requested() {
        Exit::Restart
    } else {
        Exit::Closed
    };
    app.error.map_or(Ok(exit), Err)
}
