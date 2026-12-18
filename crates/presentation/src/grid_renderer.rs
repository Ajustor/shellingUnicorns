//! Le moteur GPU de la grille : un pipeline wgpu qui dessine les quads de
//! `instances` en un seul appel instancié, avec l'atlas des glyphes en
//! texture `R8Unorm`.

use crate::atlas::Upload;
use crate::instances::Instance;

/// La courbe de la couverture des glyphes : `a = couverture^TEXT_GAMMA`.
/// L'anticrénelage en niveaux de gris, sans le renfort de contraste de
/// DirectWrite, paraît plus gras en clair sur foncé ; 1,8 a été choisi par
/// l'utilisateur à l'œil contre Windows Terminal. Deviendra un réglage au
/// jalon 4c.
const TEXT_GAMMA: f32 = 1.8;

const SHADER: &str = r#"
struct Globals { screen: vec2<f32>, atlas: vec2<f32> };
@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var atlas_tex: texture_2d<f32>;
@group(0) @binding(2) var atlas_smp: sampler;

struct Instance {
    @location(0) pos: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) kind: u32,
};
struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) kind: u32,
};
@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Instance) -> VsOut {
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let px = inst.pos + corner * inst.size;
    var out: VsOut;
    out.clip = vec4<f32>(px / globals.screen * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.uv = (inst.uv + corner * inst.size) / globals.atlas;
    out.color = inst.color;
    out.kind = inst.kind;
    return out;
}
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (in.kind == 0u) { return in.color; }
    let coverage = textureSample(atlas_tex, atlas_smp, in.uv).r;
    // Glyphe de police : la courbe du texte ; masque dessiné : linéaire.
    var a = coverage;
    if (in.kind == 1u) { a = pow(coverage, TEXT_GAMMA); }
    return vec4<f32>(in.color.rgb, in.color.a * a);
}
"#;

/// Le shader, avec `TEXT_GAMMA` en constante WGSL (une seule source : la
/// constante Rust).
fn shader_source() -> String {
    // `{:?}` garde toujours un point décimal (1.8, 2.0) : un littéral f32 en WGSL.
    format!("const TEXT_GAMMA: f32 = {TEXT_GAMMA:?};\n{SHADER}")
}

const ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x4, 4 => Uint32
];

/// Taille d'une instance dans le tampon, en octets.
const STRIDE: wgpu::BufferAddress = std::mem::size_of::<Instance>() as wgpu::BufferAddress;

/// Instances que le tampon peut tenir au départ.
const INITIAL_CAPACITY: u64 = 4096;

/// Le pipeline de la grille et ses ressources GPU.
pub struct GridRenderer {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    atlas_texture: wgpu::Texture,
    atlas_size: u32,
    instances: wgpu::Buffer,
    /// Instances que `instances` peut tenir.
    capacity: u64,
    /// Instances préparées pour la prochaine passe.
    count: u32,
}

impl GridRenderer {
    /// Pipeline pour des images au format `format`, atlas carré de `atlas_size`.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, atlas_size: u32) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("grille"),
            source: wgpu::ShaderSource::Wgsl(shader_source().into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("grille"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("grille"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("grille"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: STRIDE,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &ATTRIBUTES,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grille : uniformes"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let atlas_texture = atlas_texture(device, atlas_size);
        let bind_group = bind_group(
            device,
            &bind_group_layout,
            &uniforms,
            &atlas_texture,
            &sampler,
        );
        let instances = instance_buffer(device, INITIAL_CAPACITY);
        Self {
            pipeline,
            bind_group_layout,
            sampler,
            uniforms,
            bind_group,
            atlas_texture,
            atlas_size,
            instances,
            capacity: INITIAL_CAPACITY,
            count: 0,
        }
    }

    /// Recrée la texture de l'atlas (et le groupe de liaisons) si sa taille
    /// a changé ; téléverse les masques ; écrit les uniformes (toujours)
    /// et les instances (tampon agrandi au besoin, par doublement ; `None`
    /// garde celles de l'image précédente).
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: [u32; 2],
        atlas_size: u32,
        uploads: &[Upload],
        instances: Option<&[Instance]>,
    ) {
        if atlas_size != self.atlas_size {
            // Le contenu est perdu : l'atlas CPU s'est vidé et retéléverse tout.
            self.atlas_texture = atlas_texture(device, atlas_size);
            self.atlas_size = atlas_size;
            self.bind_group = bind_group(
                device,
                &self.bind_group_layout,
                &self.uniforms,
                &self.atlas_texture,
                &self.sampler,
            );
        }
        for upload in uploads {
            if upload.width == 0 || upload.height == 0 || upload.data.is_empty() {
                continue;
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: upload.x,
                        y: upload.y,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &upload.data,
                // Non aligné sur 256 : permis pour write_texture.
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(upload.width),
                    rows_per_image: Some(upload.height),
                },
                wgpu::Extent3d {
                    width: upload.width,
                    height: upload.height,
                    depth_or_array_layers: 1,
                },
            );
        }
        let atlas = atlas_size as f32;
        let globals = [screen[0] as f32, screen[1] as f32, atlas, atlas];
        queue.write_buffer(&self.uniforms, 0, bytemuck::cast_slice(&globals));

        // `None` : les quads de l'image précédente restent dans le tampon.
        let Some(instances) = instances else {
            return;
        };
        let needed = instances.len() as u64;
        if needed > self.capacity {
            let mut capacity = self.capacity.max(1);
            while capacity < needed {
                capacity = capacity.saturating_mul(2);
            }
            self.instances = instance_buffer(device, capacity);
            self.capacity = capacity;
        }
        if !instances.is_empty() {
            queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(instances));
        }
        self.count = u32::try_from(instances.len()).unwrap_or(u32::MAX);
    }

    /// Dessine les instances préparées : un seul `draw(0..4, 0..count)`.
    pub fn paint(&self, pass: &mut wgpu::RenderPass<'static>) {
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.instances.slice(..u64::from(self.count) * STRIDE));
        pass.draw(0..4, 0..self.count);
    }
}

fn atlas_texture(device: &wgpu::Device, size: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("atlas des glyphes"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    atlas: &wgpu::Texture,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    let view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("grille"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn instance_buffer(device: &wgpu::Device, capacity: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("grille : instances"),
        size: capacity * STRIDE,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas::Upload;
    use crate::instances::{Instance, KIND_GLYPH, KIND_MASK, KIND_SOLID};
    use std::sync::OnceLock;

    const W: u32 = 64;
    const H: u32 = 32;
    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
    const CLEAR: wgpu::Color = wgpu::Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    };

    /// Un device sans fenêtre, ou `None` s'il n'y a pas de GPU (CI).
    /// Un device sans fenêtre, un seul par processus de test, sur un seul
    /// backend (Vulkan sous Windows comme l'app, les principaux ailleurs).
    /// Créer et détruire plusieurs instances multi-backends au fil des
    /// tests faisait parfois avorter le processus à sa sortie
    /// (0xC0000409, environ 1 fois sur 150). Gardé dans un `static`, il
    /// n'est jamais détruit.
    fn headless() -> Option<&'static (wgpu::Device, wgpu::Queue)> {
        static GPU: OnceLock<Option<(wgpu::Device, wgpu::Queue)>> = OnceLock::new();
        GPU.get_or_init(|| {
            let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
            descriptor.backends = if cfg!(windows) {
                wgpu::Backends::VULKAN
            } else {
                wgpu::Backends::PRIMARY
            };
            let instance = wgpu::Instance::new(descriptor);
            let adapter = pollster::block_on(
                instance.request_adapter(&wgpu::RequestAdapterOptions::default()),
            )
            .ok()?;
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
        })
        .as_ref()
    }

    /// Les octets BGRA de l'image rendue, ligne par ligne.
    fn render(device: &wgpu::Device, queue: &wgpu::Queue, renderer: &GridRenderer) -> Vec<u8> {
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cible"),
            size: wgpu::Extent3d {
                width: W,
                height: H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        // 64 px × 4 octets = 256 : déjà aligné pour la copie.
        let bytes_per_row = W * 4;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("relecture"),
            size: u64::from(bytes_per_row * H),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("test"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(CLEAR),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            renderer.paint(&mut pass);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(H),
                },
            },
            wgpu::Extent3d {
                width: W,
                height: H,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        readback.map_async(wgpu::MapMode::Read, .., |result| result.expect("relecture"));
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("attente du GPU");
        let bytes = readback.get_mapped_range(..).expect("tampon relu").to_vec();
        readback.unmap();
        bytes
    }

    fn pixel(bytes: &[u8], x: u32, y: u32) -> [u8; 4] {
        let i = ((y * W + x) * 4) as usize;
        [bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]
    }

    #[test]
    fn un_quad_plein_et_un_glyphe_sont_dessines_a_leur_place() {
        let Some((device, queue)) = headless() else {
            println!("pas d'adaptateur GPU : test du moteur de la grille sauté");
            return;
        };
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut renderer = GridRenderer::new(device, FORMAT, 64);
        let uploads = [Upload {
            x: 1,
            y: 1,
            width: 8,
            height: 8,
            data: vec![255; 64],
        }];
        let instances = [
            Instance {
                pos: [0.0, 0.0],
                size: [10.0, 10.0],
                uv: [0.0; 2],
                color: [1.0, 0.0, 0.0, 1.0],
                kind: KIND_SOLID,
            },
            Instance {
                pos: [20.0, 0.0],
                size: [8.0, 8.0],
                uv: [1.0, 1.0],
                color: [0.0, 1.0, 0.0, 1.0],
                kind: KIND_GLYPH,
            },
        ];
        renderer.prepare(device, queue, [W, H], 64, &uploads, Some(&instances));
        let bytes = render(device, queue, &renderer);
        let error = pollster::block_on(scope.pop());
        assert!(error.is_none(), "erreur de validation : {error:?}");

        // BGRA.
        assert_eq!(pixel(&bytes, 5, 5), [0, 0, 255, 255], "rouge");
        assert_eq!(pixel(&bytes, 24, 4), [0, 255, 0, 255], "vert");
        assert_eq!(
            pixel(&bytes, 50, 20),
            [255, 0, 0, 255],
            "couleur d'effacement"
        );
    }

    /// La couverture d'un glyphe passe par une courbe : une demi-couverture
    /// en blanc sur noir donne ≈ 0,5^1,8 (≈ 73), la pleine reste pleine.
    #[test]
    fn la_couverture_des_glyphes_suit_le_gamma_du_texte() {
        let Some((device, queue)) = headless() else {
            println!("pas d'adaptateur GPU : test du gamma du texte sauté");
            return;
        };
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut renderer = GridRenderer::new(device, FORMAT, 64);
        let uploads = [
            Upload {
                x: 1,
                y: 1,
                width: 8,
                height: 8,
                data: vec![128; 64],
            },
            Upload {
                x: 20,
                y: 1,
                width: 8,
                height: 8,
                data: vec![255; 64],
            },
        ];
        let white = [1.0, 1.0, 1.0, 1.0];
        let instances = [
            Instance {
                pos: [0.0, 0.0],
                size: [W as f32, H as f32],
                uv: [0.0; 2],
                color: [0.0, 0.0, 0.0, 1.0],
                kind: KIND_SOLID,
            },
            Instance {
                pos: [10.0, 10.0],
                size: [8.0, 8.0],
                uv: [1.0, 1.0],
                color: white,
                kind: KIND_GLYPH,
            },
            Instance {
                pos: [40.0, 10.0],
                size: [8.0, 8.0],
                uv: [20.0, 1.0],
                color: white,
                kind: KIND_GLYPH,
            },
        ];
        renderer.prepare(device, queue, [W, H], 64, &uploads, Some(&instances));
        let bytes = render(device, queue, &renderer);
        let error = pollster::block_on(scope.pop());
        assert!(error.is_none(), "erreur de validation : {error:?}");

        let expected = (128.0_f32 / 255.0).powf(TEXT_GAMMA) * 255.0;
        assert!((expected - 73.0).abs() < 2.0, "{expected}");
        let half = pixel(&bytes, 14, 14);
        for channel in &half[..3] {
            assert!(
                (f32::from(*channel) - expected).abs() <= 3.0,
                "demi-couverture : {half:?}, attendu ≈ {expected}"
            );
        }
        assert_eq!(pixel(&bytes, 44, 14), [255, 255, 255, 255], "pleine");
    }

    /// Un masque dessiné par nous (ombrage, bords lissés) garde son opacité
    /// linéaire : 50 % sort à 50 %, pas 0,5^1,8.
    #[test]
    fn un_masque_dessine_par_nous_n_a_pas_de_gamma() {
        let Some((device, queue)) = headless() else {
            println!("pas d'adaptateur GPU : test des masques sauté");
            return;
        };
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut renderer = GridRenderer::new(device, FORMAT, 64);
        let uploads = [Upload {
            x: 1,
            y: 1,
            width: 8,
            height: 8,
            data: vec![128; 64],
        }];
        let instances = [
            Instance {
                pos: [0.0, 0.0],
                size: [W as f32, H as f32],
                uv: [0.0; 2],
                color: [0.0, 0.0, 0.0, 1.0],
                kind: KIND_SOLID,
            },
            Instance {
                pos: [10.0, 10.0],
                size: [8.0, 8.0],
                uv: [1.0, 1.0],
                color: [1.0, 1.0, 1.0, 1.0],
                kind: KIND_MASK,
            },
        ];
        renderer.prepare(device, queue, [W, H], 64, &uploads, Some(&instances));
        let bytes = render(device, queue, &renderer);
        let error = pollster::block_on(scope.pop());
        assert!(error.is_none(), "erreur de validation : {error:?}");
        let half = pixel(&bytes, 14, 14);
        for channel in &half[..3] {
            assert!(
                channel.abs_diff(128) <= 2,
                "demi-opacité : {half:?}, attendu ≈ 128"
            );
        }
    }
}
