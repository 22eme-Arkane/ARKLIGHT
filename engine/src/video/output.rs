//! Sortie vidéo : une fenêtre (plein écran sur la 2e sortie quand elle existe) rendue par wgpu.
//!
//! Tourne sur le fil principal (boucle d'événements winit), au rythme de l'écran (synchro
//! verticale). Chaque image : position de l'horloge → image du clip → envoi à la carte graphique
//! si elle a changé → affichage. Aucune lecture de fichier ni décodage ici.

use super::hap::TexFormat;
use crate::show::{LayerFrame, MAX_LAYERS};
use crate::shared::{Shared, lock};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Fullscreen, Window, WindowId};

/// Écran de sortie choisi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// plein écran sur le 2e écran s'il existe, sinon fenêtre
    Auto,
    /// fenêtre sur l'écran principal (pour travailler)
    Window,
    /// plein écran sur l'écran n (à partir de 1)
    Index(usize),
}

/// Lance la sortie ; rend la main quand le moteur s'arrête.
pub fn run(shared: Arc<Shared>, screen: Screen) -> Result<(), String> {
    crate::priority::raise_thread(crate::priority::Level::AboveNormal);
    let event_loop = EventLoop::new().map_err(|e| format!("boucle d'événements : {e}"))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App { shared, screen, frames: Vec::with_capacity(MAX_LAYERS), window: None, gpu: None, failed: false, fullscreen: false, stats: Stats::new() };
    event_loop.run_app(&mut app).map_err(|e| format!("sortie vidéo : {e}"))
}

struct Gpu {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// une couche par piste vidéo, de la plus basse à la plus haute
    layers: Vec<Layer>,
    bc_supported: bool,
    name: String,
}

/// Une couche de la composition : sa texture, ses réglages et l'image qu'elle montre.
struct Layer {
    params: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// texture du clip : (texture, format, largeur et hauteur réelles)
    texture: Option<(wgpu::Texture, TexFormat, u32, u32)>,
    /// image montée : (clip, numéro)
    shown: Option<(usize, u32)>,
    /// la couche a un clip à cet instant
    visible: bool,
    opacity: f32,
}

struct Stats {
    window_start: Instant,
    window_frames: u32,
    last_presented: Instant,
    /// images pas prêtes déjà détaillées dans le journal
    late_logged: u32,
}

impl Stats {
    fn new() -> Self {
        Self { window_start: Instant::now(), window_frames: 0, last_presented: Instant::now(), late_logged: 0 }
    }
}

struct App {
    shared: Arc<Shared>,
    screen: Screen,
    /// couches visibles (réutilisé d'une image à l'autre)
    frames: Vec<LayerFrame>,
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    failed: bool,
    fullscreen: bool,
    stats: Stats,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() || self.failed {
            return;
        }
        let monitors: Vec<_> = event_loop.available_monitors().collect();
        let primary = event_loop.primary_monitor();
        let target = match self.screen {
            Screen::Window => None,
            Screen::Index(n) => monitors.get(n.saturating_sub(1)).cloned().map(|m| (n, m)),
            Screen::Auto if monitors.len() >= 2 => {
                monitors.iter().enumerate().find(|(_, m)| Some(*m) != primary.as_ref()).map(|(i, m)| (i + 1, m.clone()))
            }
            Screen::Auto => None,
        };
        let mut attrs = Window::default_attributes().with_title("ARKLIGHT LIVE — sortie vidéo").with_inner_size(LogicalSize::new(960.0, 540.0));
        let label = match &target {
            Some((n, m)) => {
                attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(Some(m.clone()))));
                self.fullscreen = true;
                let s = m.size();
                format!("Écran {n} · {}×{}", s.width, s.height)
            }
            None => "Fenêtre".to_string(),
        };
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => return self.fail(format!("fenêtre de sortie : {e}")),
        };
        if self.fullscreen {
            window.set_cursor_visible(false);
        }
        match Gpu::new(window.clone()) {
            Ok(gpu) => {
                let mut v = lock(&self.shared.video);
                v.running = true;
                v.output = label;
                v.gpu = gpu_name(&gpu);
                if !gpu.bc_supported {
                    v.last_error = "la carte graphique ne lit pas les textures BC (HAP)".into();
                }
                drop(v);
                self.gpu = Some(gpu);
            }
            Err(e) => return self.fail(e),
        }
        self.window = Some(window);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                // en lecture, la sortie ne se ferme pas par erreur
                if self.shared.transport().playing {
                    lock(&self.shared.video).last_error = "fermeture de la sortie refusée pendant la lecture".into();
                } else {
                    self.shared.request_quit();
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(gpu) = &mut self.gpu {
                    gpu.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.shared.quitting() {
            event_loop.exit();
            return;
        }
        match &self.window {
            Some(w) => w.request_redraw(),
            // pas de sortie possible : le moteur continue (DMX, commandes) sans vidéo
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

impl App {
    fn fail(&mut self, message: String) {
        eprintln!("[vidéo] {message} — le moteur continue sans sortie vidéo");
        self.failed = true;
        let mut v = lock(&self.shared.video);
        v.running = false;
        v.last_error = message;
    }

    fn redraw(&mut self) {
        let Some(gpu) = &mut self.gpu else { return };
        let beats = self.shared.transport().beats;
        let (show, live) = self.shared.show_and_live();
        let mut late = false;
        show.layers_at(beats, &live, &mut self.frames);
        for layer in &mut gpu.layers {
            layer.visible = false;
        }
        for f in &self.frames {
            let key = (Arc::as_ptr(&f.clip) as usize, f.clip.frame_at(f.local));
            let shown = gpu.layers.get(f.slot).and_then(|l| l.shown);
            if shown != Some(key) {
                match f.clip.ready(key.1) {
                    Some(frame) => {
                        gpu.upload(f.slot, &frame.data, frame.format, f.clip.track.width, f.clip.track.height);
                        if let Some(l) = gpu.layers.get_mut(f.slot) {
                            l.shown = Some(key);
                        }
                    }
                    // image pas prête : la couche garde sa dernière image
                    None => {
                        late = true;
                        // diagnostic (les 20 premières fois) : quelle image, où, dans quel état
                        if self.stats.late_logged < 20 {
                            self.stats.late_logged += 1;
                            let cached = lock(&f.clip.cache).len();
                            let name = f.clip.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            println!("[vidéo] image pas prête : {name} image {} (couche {}, position {:.3} dans le clip) au temps {beats:.3}, {cached} image(s) en cache, déjà montrée : {}", key.1, f.slot, f.local, shown.is_some());
                        }
                    }
                }
            }
            if let Some(l) = gpu.layers.get_mut(f.slot) {
                // une couche qui n'a encore jamais rien montré reste masquée
                l.visible = l.shown.is_some();
                l.opacity = f.opacity as f32;
            }
        }
        let presented = gpu.render();
        if presented == Presented::Skipped {
            std::thread::sleep(Duration::from_millis(16));
        }
        let now = Instant::now();
        let hidden_for = match presented {
            Presented::Yes => {
                self.stats.last_presented = now;
                Duration::ZERO
            }
            Presented::Skipped => now.duration_since(self.stats.last_presented),
        };

        let s = &mut self.stats;
        s.window_frames += 1;
        let mut v = lock(&self.shared.video);
        if presented == Presented::Yes {
            v.frames += 1;
        }
        if late {
            v.late_frames += 1;
        }
        v.layers = self.frames.len() as u32;
        // fenêtre réduite ou masquée : rien n'est projeté, il faut que ça se voie
        let hidden = hidden_for > Duration::from_secs(1);
        if hidden != v.hidden {
            v.hidden = hidden;
            if hidden {
                v.hidden_count += 1;
                eprintln!("[vidéo] sortie masquée ou réduite : plus rien n'est affiché");
            } else {
                eprintln!("[vidéo] sortie de nouveau affichée");
            }
        }
        let elapsed = now.duration_since(s.window_start).as_secs_f64();
        if elapsed >= 1.0 {
            v.fps = s.window_frames as f64 / elapsed;
            s.window_frames = 0;
            s.window_start = now;
        }
    }
}

fn gpu_name(gpu: &Gpu) -> String {
    gpu.name.clone()
}

#[derive(Debug, PartialEq, Eq)]
enum Presented {
    Yes,
    /// fenêtre cachée, réduite ou en cours de redimensionnement
    Skipped,
}

const PARAMS_SIZE: u64 = 32;

impl Gpu {
    fn new(window: Arc<Window>) -> Result<Gpu, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone()).map_err(|e| format!("surface de sortie : {e}"))?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .map_err(|e| format!("aucune carte graphique utilisable : {e}"))?;
        let info = adapter.get_info();
        println!("[vidéo] carte graphique : {} ({:?})", info.name, info.backend);
        let bc_supported = adapter.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        let required_features = if bc_supported { wgpu::Features::TEXTURE_COMPRESSION_BC } else { wgpu::Features::empty() };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("sortie"),
            required_features,
            ..Default::default()
        }))
        .map_err(|e| format!("carte graphique : {e}"))?;
        // par défaut wgpu s'arrête sur une erreur : ici on la note et on continue
        device.on_uncaptured_error(Arc::new(|e| eprintln!("[vidéo] erreur carte graphique : {e}")));
        device.set_device_lost_callback(|reason, msg| eprintln!("[vidéo] carte graphique perdue ({reason:?}) : {msg}"));

        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("cette carte graphique ne peut pas afficher dans la fenêtre")?;
        let caps = surface.get_capabilities(&adapter);
        // format sans correction sRVB : les images vidéo sont déjà encodées
        if let Some(f) = caps.formats.iter().find(|f| !f.is_srgb()) {
            config.format = *f;
        }
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&device, &config);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sortie"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sortie"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sortie"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sortie"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: config.format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sortie"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // texture noire en attendant la première image
        let black = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("noir"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let layers = (0..MAX_LAYERS)
            .map(|_| {
                let params = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("couche"),
                    size: PARAMS_SIZE,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let bind_group = make_bind_group(&device, &layout, &black, &sampler, &params);
                Layer { params, bind_group, texture: None, shown: None, visible: false, opacity: 1.0 }
            })
            .collect();
        Ok(Gpu { surface, device, queue, config, pipeline, layout, sampler, layers, bc_supported, name: format!("{} ({:?})", info.name, info.backend) })
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return; // fenêtre réduite : on garde la configuration
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    /// Envoie une image à la carte graphique pour la couche `slot` (recrée sa texture si le
    /// format change).
    fn upload(&mut self, slot: usize, data: &[u8], format: TexFormat, width: u32, height: u32) {
        if !self.bc_supported {
            return;
        }
        let Some(layer) = self.layers.get_mut(slot) else { return };
        let same = matches!(&layer.texture, Some((_, f, w, h)) if *f == format && *w == width && *h == height);
        if !same {
            let wgpu_format = match format {
                TexFormat::Bc1 => wgpu::TextureFormat::Bc1RgbaUnorm,
                TexFormat::Bc3 | TexFormat::Bc3YCoCg => wgpu::TextureFormat::Bc3RgbaUnorm,
                TexFormat::Bc7 => wgpu::TextureFormat::Bc7RgbaUnorm,
            };
            // taille arrondie aux blocs de 4×4 ; la marge est coupée par les coordonnées de texture
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("clip"),
                size: wgpu::Extent3d { width: width.div_ceil(4) * 4, height: height.div_ceil(4) * 4, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu_format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            layer.bind_group = make_bind_group(&self.device, &self.layout, &texture, &self.sampler, &layer.params);
            layer.texture = Some((texture, format, width, height));
        }
        let Some((texture, ..)) = &layer.texture else { return };
        let blocks_w = width.div_ceil(4);
        let blocks_h = height.div_ceil(4);
        let row = blocks_w * format.block_bytes() as u32;
        if data.len() < (row * blocks_h) as usize {
            return;
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(blocks_h) },
            wgpu::Extent3d { width: blocks_w * 4, height: blocks_h * 4, depth_or_array_layers: 1 },
        );
    }

    fn render(&mut self) -> Presented {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => {
                drop(f);
                self.surface.configure(&self.device, &self.config);
                return Presented::Skipped;
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return Presented::Skipped;
            }
            _ => return Presented::Skipped,
        };

        // réglages de chaque couche ; proportions gardées (bandes noires plutôt que déformation)
        let out_aspect = self.config.width as f32 / self.config.height.max(1) as f32;
        for layer in &self.layers {
            let (scale, uv_scale, ycocg, has, use_alpha) = match &layer.texture {
                Some((_, format, w, h)) if layer.visible => {
                    let clip_aspect = *w as f32 / *h as f32;
                    let scale = if clip_aspect > out_aspect { [1.0, out_aspect / clip_aspect] } else { [clip_aspect / out_aspect, 1.0] };
                    let uv = [*w as f32 / (w.div_ceil(4) * 4) as f32, *h as f32 / (h.div_ceil(4) * 4) as f32];
                    let alpha = matches!(format, TexFormat::Bc3 | TexFormat::Bc7);
                    (scale, uv, if *format == TexFormat::Bc3YCoCg { 1.0 } else { 0.0 }, 1.0, if alpha { 1.0 } else { 0.0 })
                }
                _ => ([1.0, 1.0], [1.0, 1.0], 0.0, 0.0, 0.0),
            };
            let mut p = [0u8; PARAMS_SIZE as usize];
            for (i, v) in [scale[0], scale[1], uv_scale[0], uv_scale[1], ycocg, has, layer.opacity, use_alpha].iter().enumerate() {
                p[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
            }
            self.queue.write_buffer(&layer.params, 0, &p);
        }

        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("sortie") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sortie"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            // de la plus basse à la plus haute, mélangées par leur opacité
            for layer in self.layers.iter().filter(|l| l.visible && l.texture.is_some()) {
                pass.set_bind_group(0, &layer.bind_group, &[]);
                pass.draw(0..6, 0..1);
            }
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        Presented::Yes
    }
}

fn make_bind_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, texture: &wgpu::Texture, sampler: &wgpu::Sampler, params: &wgpu::Buffer) -> wgpu::BindGroup {
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sortie"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
            wgpu::BindGroupEntry { binding: 2, resource: params.as_entire_binding() },
        ],
    })
}
