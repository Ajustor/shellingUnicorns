//! Le GPU d'une fenêtre : instance, adaptateur, device et surface wgpu.

use std::sync::Arc;

use winit::window::Window;

use crate::timing::{self, Milestone, Steps};

/// Ce qui empêche d'obtenir un GPU pour la fenêtre.
#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("impossible de créer la surface de la fenêtre : {0}")]
    Surface(#[from] wgpu::CreateSurfaceError),
    #[error("aucun adaptateur GPU compatible : {0}")]
    Adapter(#[from] wgpu::RequestAdapterError),
    #[error("impossible d'ouvrir le device GPU : {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    #[error("la surface n'est pas prise en charge par l'adaptateur")]
    Unsupported,
}

/// Les backends essayés dans l'ordre, sans `WGPU_BACKEND`. Sous Windows,
/// Vulkan d'abord et seul : initialiser tous les backends (DX12 et OpenGL
/// en plus) coûtait 300 à 400 ms au démarrage, et la fenêtre s'affiche
/// environ 190 ms plus tôt qu'avec DX12 seul, dont la compilation des
/// shaders (FXC) coûte 250 ms (médianes de 6 lancements entrelacés, AMD
/// 780M, 18/12/2026). Puis DX12, puis OpenGL. Ailleurs, les backends
/// principaux (Vulkan, Metal), puis OpenGL seulement s'ils échouent.
#[cfg(windows)]
const BACKEND_ORDER: &[wgpu::Backends] = &[
    wgpu::Backends::VULKAN,
    wgpu::Backends::DX12,
    wgpu::Backends::GL,
];
#[cfg(not(windows))]
const BACKEND_ORDER: &[wgpu::Backends] = &[wgpu::Backends::PRIMARY, wgpu::Backends::GL];

/// Les drapeaux de l'instance : validation et débogage en debug ; rien en
/// release (le défaut de wgpu y garde la validation des appels indirects,
/// que la grille n'utilise pas). `WGPU_DEBUG`, `WGPU_VALIDATION`… les
/// changent ensuite (`with_env`).
fn instance_flags(debug: bool) -> wgpu::InstanceFlags {
    if debug {
        wgpu::InstanceFlags::debugging()
    } else {
        wgpu::InstanceFlags::empty()
    }
}

/// La taille des blocs de mémoire GPU : le préréglage économe de wgpu
/// (8 à 64 Mo au lieu de 128 à 256). Sur un GPU intégré, ces blocs sont de
/// la mémoire privée du processus : ≈ 180 Mo de moins sous Vulkan et DX12
/// (Radeon 780M, 22/12/2026) ; nos textures et tampons y tiennent largement.
const MEMORY_HINTS: wgpu::MemoryHints = wgpu::MemoryHints::MemoryUsage;

/// L'instance, la surface de `window` et un adaptateur qui la prend en
/// charge, sur `backends`.
fn open_adapter(
    window: &Arc<Window>,
    backends: wgpu::Backends,
    steps: &mut Steps,
) -> Result<(wgpu::Instance, wgpu::Surface<'static>, wgpu::Adapter), GpuError> {
    let mut descriptor =
        wgpu::InstanceDescriptor::new_with_display_handle(Box::new(Arc::clone(window)));
    descriptor.flags = instance_flags(cfg!(debug_assertions));
    let mut descriptor = descriptor.with_env();
    descriptor.backends = backends;
    let instance = wgpu::Instance::new(descriptor);
    steps.mark("instance wgpu");
    let surface = instance.create_surface(Arc::clone(window))?;
    steps.mark("surface créée");
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        force_fallback_adapter: false,
        compatible_surface: Some(&surface),
        ..Default::default()
    }))?;
    steps.mark("adaptateur");
    Ok((instance, surface, adapter))
}

/// Ce que donne la surface quand on lui demande une image.
pub enum Acquired {
    /// L'image où dessiner, à présenter ensuite.
    Frame(wgpu::SurfaceTexture),
    /// Pas d'image cette fois. `retry` : une nouvelle image devrait réussir
    /// (surface reconfigurée ou recréée, délai dépassé) ; sinon, on attend un
    /// événement (fenêtre masquée, surface irrécupérable).
    Skip { retry: bool },
}

/// Le device et la surface configurée d'une fenêtre.
pub struct Gpu {
    instance: wgpu::Instance,
    window: Arc<Window>,
    /// `None` seulement entre la perte de la surface et sa recréation.
    surface: Option<wgpu::Surface<'static>>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    /// La dernière image était `Suboptimal` : reconfigurer avant la suivante
    /// (impossible tant que l'image est tenue).
    needs_reconfigure: bool,
}

impl Gpu {
    /// Ouvre le GPU pour `window` et configure sa surface à la taille de la
    /// fenêtre. Mode de présentation : `Mailbox` si disponible (latence
    /// faible sans déchirure), sinon `Fifo` (toujours disponible).
    ///
    /// `WGPU_BACKEND`, s'il est donné, est suivi strictement (son erreur est
    /// rendue telle quelle). Sinon, les backends de [`BACKEND_ORDER`] sont
    /// essayés l'un après l'autre, chaque essai allant jusqu'à la surface
    /// configurée.
    pub fn new(window: Arc<Window>, steps: &mut Steps) -> Result<Self, GpuError> {
        if let Some(backends) = wgpu::Backends::from_env() {
            return Self::try_open(&window, backends, steps);
        }
        let mut last = GpuError::Unsupported;
        for &backends in BACKEND_ORDER {
            match Self::try_open(&window, backends, steps) {
                Ok(gpu) => return Ok(gpu),
                Err(error) => {
                    log::warn!("GPU {backends:?} : {error}");
                    last = error;
                }
            }
        }
        Err(last)
    }

    /// Ouvre tout le GPU sur `backends` : instance, surface, adaptateur,
    /// device et surface configurée. Rien n'est gardé d'un essai raté (une
    /// seule surface par fenêtre sur certains backends).
    fn try_open(
        window: &Arc<Window>,
        backends: wgpu::Backends,
        steps: &mut Steps,
    ) -> Result<Self, GpuError> {
        let window = Arc::clone(window);
        let size = window.inner_size();
        let (instance, surface, adapter) = open_adapter(&window, backends, steps)?;
        let info = adapter.get_info();
        log::info!("adaptateur GPU : {info:?}");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                memory_hints: MEMORY_HINTS,
                ..Default::default()
            }))?;
        steps.mark("device");
        // Par défaut, wgpu panique sur ces erreurs : on les journalise.
        device.on_uncaptured_error(Arc::new(|error: wgpu::Error| {
            log::error!("erreur wgpu : {error}");
        }));
        // Jalon 4 : recréer le device au lieu de rester figé.
        device.set_device_lost_callback(|reason, message| {
            log::error!("device GPU perdu ({reason:?}) : {message}");
        });

        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or(GpuError::Unsupported)?;
        steps.mark("configuration par défaut de la surface");
        let caps = surface.get_capabilities(&adapter);
        steps.mark("capacités de la surface");
        config.present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };
        // egui attend un format linéaire (non sRGB) : il fait lui-même la
        // conversion des couleurs. Sinon, couleurs délavées.
        config.format = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                matches!(
                    f,
                    wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
                )
            })
            .or_else(|| caps.formats.iter().copied().find(|f| !f.is_srgb()))
            .unwrap_or(config.format);
        log::info!(
            "surface : format {:?}, présentation {:?}",
            config.format,
            config.present_mode
        );
        config.desired_maximum_frame_latency = 1;
        surface.configure(&device, &config);
        steps.mark("surface configurée");
        timing::milestone(
            Milestone::GpuReady,
            Some(&format!("{:?}, {}", info.backend, info.name)),
        );

        Ok(Self {
            instance,
            window,
            surface: Some(surface),
            device,
            queue,
            config,
            needs_reconfigure: false,
        })
    }

    /// Reconfigure la surface après un redimensionnement. Une taille nulle
    /// (fenêtre réduite sous Windows) est ignorée.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        if let Some(surface) = &self.surface {
            surface.configure(&self.device, &self.config);
        }
        self.needs_reconfigure = false;
    }

    /// L'image suivante de la surface, ou pourquoi il n'y en a pas.
    pub fn acquire(&mut self) -> Acquired {
        let Some(surface) = &self.surface else {
            // Une recréation précédente a échoué : on retente.
            return self.recreate_surface();
        };
        if self.needs_reconfigure {
            surface.configure(&self.device, &self.config);
            self.needs_reconfigure = false;
        }
        match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => Acquired::Frame(frame),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                // Utilisable tout de suite ; on reconfigure avant l'image
                // suivante, une fois celle-ci rendue.
                self.needs_reconfigure = true;
                Acquired::Frame(frame)
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                // À la taille réelle de la fenêtre. Réduite ou sans taille
                // (fenêtre non affichée), on attend : le Resized du retour
                // redemandera une image.
                let size = self.window.inner_size();
                if size.width == 0 || size.height == 0 || self.window.is_minimized() == Some(true) {
                    return Acquired::Skip { retry: false };
                }
                self.config.width = size.width;
                self.config.height = size.height;
                surface.configure(&self.device, &self.config);
                Acquired::Skip { retry: true }
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                // Une surface perdue ne se reconfigure pas : on la recrée.
                log::warn!("surface perdue, recréation");
                self.recreate_surface()
            }
            wgpu::CurrentSurfaceTexture::Timeout => Acquired::Skip { retry: true },
            wgpu::CurrentSurfaceTexture::Occluded => Acquired::Skip { retry: false },
            wgpu::CurrentSurfaceTexture::Validation => {
                log::error!("image de surface refusée par la validation wgpu");
                Acquired::Skip { retry: false }
            }
        }
    }

    /// Remplace la surface par une neuve, configurée comme l'ancienne.
    /// L'ancienne est lâchée d'abord : certains backends n'acceptent qu'une
    /// surface par fenêtre.
    fn recreate_surface(&mut self) -> Acquired {
        self.surface = None;
        self.needs_reconfigure = false;
        match self.instance.create_surface(Arc::clone(&self.window)) {
            Ok(surface) => {
                surface.configure(&self.device, &self.config);
                self.surface = Some(surface);
                Acquired::Skip { retry: true }
            }
            Err(error) => {
                log::error!("impossible de recréer la surface : {error}");
                Acquired::Skip { retry: false }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// En release, ni validation ni débogage : leurs couches coûtent de la
    /// mémoire et du temps ; les variables `WGPU_*` les rallument.
    #[test]
    fn les_drapeaux_de_l_instance_suivent_la_compilation() {
        assert_eq!(instance_flags(false), wgpu::InstanceFlags::empty());
        assert!(instance_flags(true).contains(wgpu::InstanceFlags::VALIDATION));
    }

    /// Les blocs de mémoire GPU au plus petit préréglage de wgpu : sur un
    /// GPU intégré, ils comptent dans la mémoire privée du processus.
    #[test]
    fn la_memoire_gpu_est_allouee_par_petits_blocs() {
        assert!(matches!(MEMORY_HINTS, wgpu::MemoryHints::MemoryUsage));
    }
}
