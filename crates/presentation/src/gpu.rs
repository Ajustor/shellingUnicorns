//! Le GPU d'une fenêtre : instance, adaptateur, device et surface wgpu.

use std::sync::Arc;

use winit::window::Window;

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

/// Le device et la surface configurée d'une fenêtre.
pub struct Gpu {
    pub surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
}

impl Gpu {
    /// Ouvre le GPU pour `window` et configure sa surface à la taille de la
    /// fenêtre. Mode de présentation : `Mailbox` si disponible (latence
    /// faible sans déchirure), sinon `Fifo` (toujours disponible).
    pub fn new(window: Arc<Window>) -> Result<Self, GpuError> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(
                Box::new(Arc::clone(&window)),
            ));
        let size = window.inner_size();
        let surface = instance.create_surface(window)?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: Some(&surface),
            ..Default::default()
        }))?;
        log::info!("adaptateur GPU : {:?}", adapter.get_info());
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))?;

        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or(GpuError::Unsupported)?;
        let caps = surface.get_capabilities(&adapter);
        config.present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };
        // egui attend un format linéaire (non sRGB) : il fait lui-même la
        // conversion des couleurs. Sinon, mêmes couleurs délavées.
        let linear = config.format.remove_srgb_suffix();
        config.format = match egui_wgpu::preferred_framebuffer_format(&caps.formats) {
            Ok(format) => format,
            Err(_) if caps.formats.contains(&linear) => linear,
            Err(_) => config.format,
        };
        log::info!("format de la surface : {:?}", config.format);
        config.desired_maximum_frame_latency = 1;
        surface.configure(&device, &config);

        Ok(Self {
            surface,
            device,
            queue,
            config,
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
        self.surface.configure(&self.device, &self.config);
    }

    /// L'image suivante de la surface, ou `None` s'il faut sauter cette
    /// image (fenêtre masquée, surface à reconfigurer, délai dépassé).
    pub fn acquire(&mut self) -> Option<wgpu::SurfaceTexture> {
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => Some(frame),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                // Utilisable tout de suite ; on reconfigure pour l'image suivante.
                self.surface.configure(&self.device, &self.config);
                Some(frame)
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                None
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => None,
            wgpu::CurrentSurfaceTexture::Validation => {
                log::error!("image de surface refusée par la validation wgpu");
                None
            }
        }
    }
}
