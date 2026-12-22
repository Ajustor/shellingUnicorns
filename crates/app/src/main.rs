//! shellingUnicorns : un terminal rapide et léger de la suite Unicorns.
//! Composition root : choisit les implémentations et lance la fenêtre.

// Pas de console noire derrière la fenêtre sous Windows, en release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use domain::config::Config;
use domain::keys::Platform;
use infrastructure::clipboard::SystemClipboard;
use infrastructure::local_session::LocalSessionFactory;
use infrastructure::shell_detector::SystemShellDetector;
use infrastructure::system_fonts::FontdbFonts;

fn platform() -> Platform {
    if cfg!(target_os = "macos") {
        Platform::MacOs
    } else if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Linux
    }
}

/// Le tas Rust compté (feature `memstats`, mesure seulement) : `cap`
/// enveloppe l'allocateur du système, sans `unsafe` de notre côté.
#[cfg(feature = "memstats")]
#[global_allocator]
static HEAP: cap::Cap<std::alloc::System> = cap::Cap::new(std::alloc::System, usize::MAX);

#[cfg(feature = "memstats")]
fn heap_bytes() -> usize {
    HEAP.allocated()
}

fn main() -> anyhow::Result<()> {
    let started = std::time::Instant::now();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .format_timestamp_millis()
        .init();
    // Au niveau info : visible avec le filtre par défaut (la cible du
    // binaire est `shelling_unicorns`, pas `app`).
    log::info!("shellingUnicorns {} : démarrage", env!("CARGO_PKG_VERSION"));
    // La configuration TOML arrive au jalon 4 : les défauts d'ici là.
    let mut config = Config::defaults(platform());
    // Débogage, en attendant la configuration TOML (4c) : la police
    // principale par son nom de famille.
    if let Ok(family) = std::env::var("SHELLING_UNICORNS_FONT") {
        let family = family.trim();
        if !family.is_empty() {
            config.font_family = Some(family.to_string());
        }
    }
    let services = presentation::Services {
        sessions: Box::new(LocalSessionFactory {
            scrollback: usize::try_from(config.scrollback).unwrap_or(usize::MAX),
        }),
        shells: Box::new(SystemShellDetector::default()),
        // Ouvert au premier usage : rien au démarrage.
        clipboard: Box::new(SystemClipboard::new()),
        // Appelé sur un fil à part, la fenêtre ouverte.
        fonts: Box::new(|| std::sync::Arc::new(FontdbFonts::load())),
        config,
        started,
        #[cfg(feature = "memstats")]
        heap: Some(heap_bytes),
        #[cfg(not(feature = "memstats"))]
        heap: None,
    };
    presentation::run(services)?;
    Ok(())
}
