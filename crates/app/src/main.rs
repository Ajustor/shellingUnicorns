//! shellingUnicorns : un terminal rapide et léger de la suite Unicorns.
//! Composition root : choisit les implémentations et lance la fenêtre.

// Pas de console noire derrière la fenêtre sous Windows, en release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    log::info!("shellingUnicorns {}", env!("CARGO_PKG_VERSION"));
    presentation::run()?;
    Ok(())
}
