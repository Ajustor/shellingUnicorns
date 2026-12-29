//! shellingUnicorns : un terminal rapide et léger de la suite Unicorns.
//! Composition root : choisit les implémentations et lance la fenêtre.

// Pas de console noire derrière la fenêtre sous Windows, en release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod guard;
mod updates;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use application::use_cases::load_config::LoadConfig;
use domain::keys::Platform;
use domain::launch::{parse_args, Launch, LaunchError, USAGE};
use domain::update::Version;
use infrastructure::clipboard::SystemClipboard;
use infrastructure::config::TomlConfigStore;
use infrastructure::local_session::LocalSessionFactory;
use infrastructure::opener::SystemOpener;
use infrastructure::shell_detector::SystemShellDetector;
use infrastructure::system_fonts::FontdbFonts;
use infrastructure::update::install::restore_previous;
use infrastructure::update::state::UpdateState;
use presentation::Exit;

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

/// Les arguments, sans le nom du binaire ; un argument qui n'est pas de
/// l'Unicode valide est refusé (il serait déformé en le passant au
/// programme).
fn args() -> Result<Vec<String>, LaunchError> {
    std::env::args_os()
        .skip(1)
        .map(|arg| {
            arg.into_string()
                .map_err(|arg| LaunchError::NotUnicode(arg.to_string_lossy().into_owned()))
        })
        .collect()
}

/// Un dossier de `-d` relatif est résolu contre le dossier courant ; s'il
/// ne peut pas l'être, il est gardé tel quel (la session dira qu'il
/// n'existe pas).
fn absolute_dir(dir: PathBuf) -> PathBuf {
    std::path::absolute(&dir).unwrap_or(dir)
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Relance `exe` avec les arguments de ce lancement, détaché (le dossier
/// courant est celui du processus).
fn relaunch(exe: &Path) {
    let spawned = std::process::Command::new(exe)
        .args(std::env::args_os().skip(1))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    match spawned {
        Ok(_) => log::info!("relance de {}", exe.display()),
        Err(e) => log::error!("relance de {} impossible : {e}", exe.display()),
    }
}

/// La fin, une seule fois, quelle que soit la sortie de la boucle : le MSI
/// en attente s'installe (relancé seulement après « Redémarrer
/// maintenant ») ; sinon un redémarrage relance l'exécutable, déjà
/// remplacé au même chemin.
fn finish(exit: Exit, control: Option<&updates::UpdateControl>, exe: Option<&Path>) {
    let restart = exit == Exit::Restart;
    // Un remplacement en cours n'est jamais coupé (l'exécutable peut être
    // absent un instant).
    if let Some(control) = control {
        control.gate.wait();
    }
    let pending = control.map(|c| &c.pending);
    match pending {
        Some(pending) if pending.is_waiting() => pending.run_on_quit(restart),
        _ => {
            if let (true, Some(exe)) = (restart, exe) {
                relaunch(exe);
            }
        }
    }
}

fn main() -> anyhow::Result<()> {
    let started = std::time::Instant::now();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .format_timestamp_millis()
        .init();
    // Capturé une seule fois : sous Linux, `current_exe()` lit
    // /proc/self/exe, qui finit par « (deleted) » une fois le fichier
    // remplacé.
    let exe = match std::env::current_exe() {
        Ok(exe) => Some(exe),
        Err(e) => {
            log::warn!("exécutable introuvable ({e}) : ni garde ni mises à jour");
            None
        }
    };
    let current: Option<Version> = env!("CARGO_PKG_VERSION").parse().ok();
    // La ligne de commande, la journalisation prête (une erreur y est
    // aussi écrite : en release sous Windows, pas de console).
    let (command, start_dir) = match args().and_then(parse_args) {
        Ok(Launch::Shell { cwd }) => (None, cwd.map(absolute_dir)),
        Ok(Launch::Command(mut profile)) => {
            // Le dossier de `-d`, rendu absolu ; sinon, lancé depuis un
            // terminal, le programme part du dossier courant, pas du
            // dossier personnel.
            profile.cwd = match profile.cwd.take() {
                Some(dir) => Some(absolute_dir(dir)),
                None => std::env::current_dir().ok(),
            };
            (Some(profile), None)
        }
        Ok(Launch::Help) => {
            println!("{USAGE}");
            return Ok(());
        }
        Ok(Launch::Version) => {
            println!("shellingUnicorns {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Err(error) => {
            log::error!("ligne de commande : {error}");
            eprintln!("shelling-unicorns : {error}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    // Au niveau info : visible avec le filtre par défaut (la cible du
    // binaire est `shelling_unicorns`, pas `app`).
    log::info!("shellingUnicorns {} : démarrage", env!("CARGO_PKG_VERSION"));
    // La garde de l'essai d'une nouvelle version : seulement sur le chemin
    // qui ouvre une fenêtre (pas pour --help, --version, ni une erreur
    // d'usage, sortis plus haut).
    let trial = exe.clone().zip(current);
    // Tenu jusqu'à la fin de l'essai (première image ou fenêtre montrée) :
    // l'essai de cette version vit.
    let mut trial_lock = None;
    if let Some((exe, current)) = &trial {
        let (next, lock) = guard::launch_guard(exe, *current, now(), &restore_previous);
        if next == guard::Guarded::Relaunch {
            relaunch(exe);
            return Ok(());
        }
        trial_lock = lock;
    }
    if let Some(profile) = &command {
        // Le programme seul en info : les arguments peuvent être privés.
        log::info!("commande : {}", profile.program);
        log::debug!("arguments de la commande : {:?}", profile.args);
        log::debug!("dossier de la commande : {:?}", profile.cwd);
    }
    if let Some(dir) = &start_dir {
        // En debug : un chemin peut être privé.
        log::debug!("dossier de départ : {}", dir.display());
    }
    // config.toml (dossier de l'OS, ou SHELLING_UNICORNS_CONFIG_DIR pour
    // les essais) : petits fichiers, lus avant la fenêtre.
    let platform = platform();
    let config_start = std::time::Instant::now();
    let config_store = Arc::new(TomlConfigStore::in_config_dir(platform));
    let loaded = LoadConfig {
        store: config_store.as_ref(),
        platform,
    }
    .execute();
    log::info!(
        "configuration lue en {:.1} ms ({}) : {} problème(s)",
        config_start.elapsed().as_secs_f64() * 1000.0,
        config_store
            .dir()
            .map_or_else(|| "pas de dossier".into(), |dir| dir.display().to_string()),
        loaded.issues.len()
    );
    // Le premier jalon du démarrage (les suivants : `presentation`).
    log::info!(
        "démarrage : configuration lue à {:.1} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    for issue in &loaded.issues {
        log::warn!("configuration : {issue}");
    }
    let config = loaded.config;
    let (control, updates) = match &trial {
        Some((exe, current)) => updates::start(
            config.updates,
            exe.clone(),
            UpdateState::for_exe(exe),
            *current,
        )
        .unzip(),
        None => (None, None),
    };
    let on_first_frame = trial.clone().map(|(exe, current)| {
        Box::new(move || {
            guard::first_frame(&exe, current);
            // L'essai est fini : son verrou est rendu.
            drop(trial_lock);
        }) as Box<dyn FnOnce() + Send>
    });
    let services = presentation::Services {
        sessions: Box::new(LocalSessionFactory::new(config.scrollback)),
        shells: Box::new(SystemShellDetector::default()),
        // Ouvert au premier usage : rien au démarrage.
        clipboard: Box::new(SystemClipboard::new()),
        // Appelé sur un fil à part, la fenêtre ouverte.
        fonts: Box::new(|| std::sync::Arc::new(FontdbFonts::load())),
        config,
        command,
        start_dir,
        config_issues: loaded.issues,
        config_store,
        opener: Box::new(SystemOpener { platform }),
        platform,
        started,
        #[cfg(feature = "memstats")]
        heap: Some(heap_bytes),
        #[cfg(not(feature = "memstats"))]
        heap: None,
        updates,
        on_first_frame,
    };
    let result = presentation::run(services);
    finish(
        result.as_ref().map_or(Exit::Closed, |exit| *exit),
        control.as_ref(),
        exe.as_deref(),
    );
    result?;
    Ok(())
}
