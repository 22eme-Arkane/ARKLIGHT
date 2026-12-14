//! Sortie vidéo : composition des couches dans le canvas, puis mapping vers une ou plusieurs
//! sorties (fenêtres plein écran sur les sorties de la carte graphique), rendu par wgpu.
//!
//! Tourne sur le fil principal (boucle d'événements winit), au rythme de l'écran (synchro
//! verticale). Chaque image : position de l'horloge → images des clips → envoi à la carte
//! graphique si elles ont changé → composition dans le canvas → chaque sortie dessine ses
//! surfaces (maillages préparés à l'avance) → affichage. Aucune lecture de fichier ni décodage
//! ici ; quand le show change, seuls quelques tampons de sommets et masques sont renvoyés.

use super::hap::TexFormat;
use super::mapping::{MaskBitmap, PreparedMapping, PreparedOutput, Vertex};
use crate::show::{LayerFrame, MAX_LAYERS};

/// Première couche de l'aperçu live (scène, case ou pattern joué dans le moniteur « Aperçu ») :
/// après les couches de la sortie et celle du média en aperçu, jamais composées dans le canvas.
const PREVIEW_BASE: usize = MAX_LAYERS + 1;
use crate::shared::{Shared, lock};
use arklight_live_protocol::mapping::OutputScreen;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::monitor::MonitorHandle;
use winit::window::{Fullscreen, Window, WindowId};

/// Écran de la sortie par défaut (show sans mapping), choisi au lancement du moteur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// plein écran sur le 2e écran s'il existe, sinon fenêtre
    Auto,
    /// fenêtre sur l'écran principal (pour travailler) ; toutes les sorties en fenêtres
    Window,
    /// plein écran sur l'écran n (à partir de 1)
    Index(usize),
}

/// Format du canvas (image de travail) : lisible aussi par le pixel mapping.
const CANVAS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Lance la sortie ; rend la main quand le moteur s'arrête.
pub fn run(shared: Arc<Shared>, screen: Screen) -> Result<(), String> {
    crate::priority::raise_thread(crate::priority::Level::AboveNormal);
    let event_loop = EventLoop::new().map_err(|e| format!("boucle d'événements : {e}"))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App { shared, screen, frames: Vec::with_capacity(MAX_LAYERS), preview_frames: Vec::with_capacity(MAX_LAYERS), gpu: None, outputs: Vec::new(), mapping_seen: 0, failed: false, stats: Stats::new(), output_seen: true, next_offscreen: Instant::now() };
    event_loop.run_app(&mut app).map_err(|e| format!("sortie vidéo : {e}"))
}

/// Ressources partagées par toutes les sorties.
struct Gpu {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// une pipeline par mode de fusion (rang de `Blend::ALL`)
    layer_pipelines: Vec<wgpu::RenderPipeline>,
    layer_layout: wgpu::BindGroupLayout,
    map_layout: wgpu::BindGroupLayout,
    map_shader: wgpu::ShaderModule,
    map_pipeline_layout: wgpu::PipelineLayout,
    /// pipelines des surfaces, par format d'écran
    map_pipelines: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    sampler: wgpu::Sampler,
    /// une couche par piste vidéo, de la plus basse à la plus haute
    layers: Vec<Layer>,
    canvas: Canvas,
    /// réglages des surfaces (mire de calage)
    map_params: wgpu::Buffer,
    /// masque « tout visible » des sorties sans masque
    no_mask: wgpu::Texture,
    /// canvas réduit pour la lumière (pixel mapping, palette), relu sans bloquer
    thumb: Thumb,
    /// moniteurs de l'interface : sortie réduite et média en aperçu, relus sans bloquer
    monitors: Monitors,
    /// mire de contrôle posée dans le canvas (essais du pixel mapping)
    card_shown: bool,
    bc_supported: bool,
    name: String,
}

struct Thumb {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    buffer: wgpu::Buffer,
    /// relecture en cours, et prête
    in_flight: bool,
    ready: Arc<std::sync::atomic::AtomicBool>,
    last: Instant,
}

/// Une image relue par la carte graphique sans attendre (moniteurs).
struct Readback {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    buffer: wgpu::Buffer,
    size: [u32; 2],
    in_flight: bool,
    ready: Arc<std::sync::atomic::AtomicBool>,
    seq: u64,
}

/// Moniteurs : réduction du canvas (sortie) et rendu du média en aperçu, à la même taille.
struct Monitors {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    program: Readback,
    preview: Readback,
    /// sortie après mapping (surfaces de la première sortie, comme sur son écran)
    output: Readback,
    /// surfaces de la première sortie, dessinées pour le moniteur (même sans fenêtre de sortie)
    target: Option<OutTarget>,
    last: Instant,
}

struct Canvas {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: [u32; 2],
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
    /// effets vidéo du clip montré, et temps de l'horloge (stroboscope)
    effects: crate::show::Effects,
    /// place dans le canvas, cadrage, fusion
    place: crate::show::Placement,
    beat: f32,
}

/// Une sortie : sa fenêtre, son écran et ses surfaces prêtes à dessiner.
struct OutWin {
    id: String,
    screen: OutputScreen,
    label: String,
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    target: OutTarget,
}

/// Ce qu'une sortie dessine (aussi utilisé pour le rendu de contrôle hors écran).
struct OutTarget {
    vertices: Option<wgpu::Buffer>,
    count: u32,
    /// masque gardé avec la sortie
    _mask: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

struct Stats {
    window_start: Instant,
    window_frames: u32,
    last_presented: Instant,
    /// images pas prêtes déjà détaillées dans le journal
    late_logged: u32,
    /// vidéo principale au dernier rendu : clip, image, position dans le clip (en temps)
    main: Option<(usize, u32, f64)>,
    /// sur la seconde en cours : images du clip changées, images que la vitesse demandait, sauts
    main_changes: u32,
    main_ideal: f64,
    main_jumps: u32,
    main_fps: f64,
}

impl Stats {
    fn new() -> Self {
        Self { window_start: Instant::now(), window_frames: 0, last_presented: Instant::now(), late_logged: 0, main: None, main_changes: 0, main_ideal: 0.0, main_jumps: 0, main_fps: 0.0 }
    }
}

struct App {
    shared: Arc<Shared>,
    screen: Screen,
    /// couches visibles (réutilisé d'une image à l'autre)
    frames: Vec<LayerFrame>,
    /// couches de l'aperçu live (réutilisé d'une image à l'autre)
    preview_frames: Vec<LayerFrame>,
    gpu: Option<Gpu>,
    outputs: Vec<OutWin>,
    /// mapping déjà envoyé à la carte graphique (adresse du mapping préparé)
    mapping_seen: usize,
    failed: bool,
    stats: Stats,
    /// fenêtres de sortie voulues lors de la dernière mise à jour
    output_seen: bool,
    /// prochaine image du rendu hors écran (sortie coupée)
    next_offscreen: Instant,
}

/// Rendu hors écran (sortie coupée) : 60 images par seconde.
const OFFSCREEN_PERIOD: Duration = Duration::from_micros(16_667);

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_none() && !self.failed {
            self.sync_outputs(event_loop);
        }
    }

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                // en lecture, la sortie ne se ferme pas par erreur ; sinon, fermer la fenêtre coupe
                // la sortie vidéo (Affichage → Sortie vidéo pour la rouvrir) : le moteur continue
                if self.shared.transport().playing {
                    lock(&self.shared.video).last_error = "fermeture de la sortie refusée pendant la lecture".into();
                } else {
                    self.shared.video_output.store(false, Ordering::Relaxed);
                    lock(&self.shared.video).output_off = true;
                }
            }
            WindowEvent::Resized(size) => {
                if let (Some(gpu), Some(o)) = (&self.gpu, self.outputs.iter_mut().find(|o| o.window.id() == id)) {
                    if size.width > 0 && size.height > 0 {
                        o.config.width = size.width;
                        o.config.height = size.height;
                        o.surface.configure(&gpu.device, &o.config);
                    }
                }
            }
            // une image complète (canvas et toutes les sorties) au rythme de la première sortie
            WindowEvent::RedrawRequested if self.outputs.first().is_some_and(|o| o.window.id() == id) => self.redraw(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.shared.quitting() {
            event_loop.exit();
            return;
        }
        if !self.failed {
            self.sync_outputs(event_loop);
        }
        match self.outputs.first() {
            Some(o) => o.window.request_redraw(),
            // sortie coupée : rendu hors écran à 60 i/s (moniteurs, pixel mapping)
            None if self.gpu.is_some() && !self.failed => {
                let now = Instant::now();
                if self.next_offscreen > now {
                    std::thread::sleep(self.next_offscreen - now);
                }
                self.next_offscreen = Instant::now().max(self.next_offscreen + OFFSCREEN_PERIOD);
                self.redraw();
            }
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

    /// Fenêtres et surfaces selon le mapping du show : création, fermeture, nouvelles géométries.
    fn sync_outputs(&mut self, event_loop: &ActiveEventLoop) {
        let mapping = self.shared.prepared().mapping.clone();
        let key = Arc::as_ptr(&mapping) as usize;
        let enabled = self.shared.video_output.load(Ordering::Relaxed);
        if key == self.mapping_seen && enabled == self.output_seen && self.gpu.is_some() {
            return;
        }
        self.output_seen = enabled;
        // écran voulu pour chaque sortie (la sortie par défaut suit l'option du moteur)
        let wanted: Vec<(&PreparedOutput, OutputScreen)> = mapping
            .outputs
            .iter()
            .map(|o| {
                let screen = match (self.screen, mapping.default) {
                    (Screen::Window, _) => OutputScreen::Window,
                    (Screen::Index(n), true) => OutputScreen::Screen { index: n as u32 },
                    (_, _) => o.screen,
                };
                (o, screen)
            })
            .filter(|_| enabled)
            .collect();
        if wanted.is_empty() && self.gpu.is_none() {
            // sortie coupée dès le départ : carte graphique sans fenêtre
            match Gpu::new(None, mapping.canvas) {
                Ok(gpu) => self.gpu = Some(gpu),
                Err(e) => return self.fail(e),
            }
        }
        let same = wanted.len() == self.outputs.len() && wanted.iter().zip(&self.outputs).all(|((o, s), w)| o.id == w.id && *s == w.screen);
        if same && !enabled {
            // coupée dès le démarrage (aucune fenêtre à fermer) : l'état le dit quand même
            let mut v = lock(&self.shared.video);
            v.running = self.gpu.is_some();
            v.output_off = true;
            v.output = "sortie vidéo coupée (rendu pour les moniteurs)".into();
            if let Some(gpu) = &self.gpu {
                v.gpu = gpu.name.clone();
            }
        }
        if !same {
            // fenêtres refaites (rare : sorties ajoutées, retirées ou changées d'écran)
            self.outputs.clear();
            let monitors: Vec<MonitorHandle> = event_loop.available_monitors().collect();
            let primary = event_loop.primary_monitor();
            let mut used: Vec<usize> = Vec::new();
            for (o, screen) in &wanted {
                let target = pick_monitor(*screen, &monitors, primary.as_ref(), &used);
                if let Some((n, _)) = &target {
                    used.push(*n);
                }
                let mut attrs = Window::default_attributes().with_title(format!("ArkLight — {}", o.name)).with_inner_size(LogicalSize::new(960.0, 540.0));
                let label = match &target {
                    Some((n, m)) => {
                        attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(Some(m.clone()))));
                        let s = m.size();
                        format!("{} : écran {} · {}×{}", o.name, n + 1, s.width, s.height)
                    }
                    None => format!("{} : fenêtre", o.name),
                };
                let window = match event_loop.create_window(attrs) {
                    Ok(w) => Arc::new(w),
                    Err(e) => return self.fail(format!("fenêtre de sortie : {e}")),
                };
                if target.is_some() {
                    window.set_cursor_visible(false);
                }
                if self.gpu.is_none() {
                    match Gpu::new(Some(window.clone()), mapping.canvas) {
                        Ok(gpu) => self.gpu = Some(gpu),
                        Err(e) => return self.fail(e),
                    }
                }
                let Some(gpu) = &mut self.gpu else { return };
                let surface = match gpu.instance.create_surface(window.clone()) {
                    Ok(s) => s,
                    Err(e) => return self.fail(format!("surface de sortie : {e}")),
                };
                let size = window.inner_size();
                let Some(mut config) = surface.get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1)) else {
                    return self.fail("cette carte graphique ne peut pas afficher dans la fenêtre".into());
                };
                // format sans correction sRVB : les images vidéo sont déjà encodées
                if let Some(f) = surface.get_capabilities(&gpu.adapter).formats.iter().find(|f| !f.is_srgb()) {
                    config.format = *f;
                }
                config.present_mode = wgpu::PresentMode::AutoVsync;
                surface.configure(&gpu.device, &config);
                gpu.pipeline_for(config.format);
                let target = gpu.make_target(o);
                self.outputs.push(OutWin { id: o.id.clone(), screen: *screen, label, window, surface, config, target });
            }
            let mut v = lock(&self.shared.video);
            v.running = self.gpu.is_some();
            v.output_off = !enabled;
            v.output = if enabled {
                self.outputs.iter().map(|o| o.label.clone()).collect::<Vec<_>>().join(" · ")
            } else {
                "sortie vidéo coupée (rendu pour les moniteurs)".into()
            };
            if let Some(gpu) = &self.gpu {
                v.gpu = gpu.name.clone();
                if !gpu.bc_supported {
                    v.last_error = "la carte graphique ne lit pas les textures BC (HAP)".into();
                }
            }
            println!("[vidéo] sorties : {}", v.output);
        } else if let Some(gpu) = &mut self.gpu {
            // mêmes fenêtres : nouvelles géométries et nouveaux masques seulement
            for (w, (o, _)) in self.outputs.iter_mut().zip(&wanted) {
                w.target = gpu.make_target(o);
            }
        }
        if let Some(gpu) = &mut self.gpu {
            if gpu.canvas.size != mapping.canvas {
                gpu.canvas = Canvas::new(&gpu.device, mapping.canvas);
                gpu.thumb.bind_group = thumb_bind_group(&gpu.device, &gpu.thumb.layout, &gpu.canvas.view, &gpu.sampler);
                // moniteurs : reliés au nouveau canvas, à ses proportions (sinon image figée)
                gpu.monitors.rebind(&gpu.device, &gpu.canvas, &gpu.sampler);
                gpu.card_shown = false;
                for (w, (o, _)) in self.outputs.iter_mut().zip(&wanted) {
                    w.target = gpu.make_target(o);
                }
            }
        }
        // moniteur « sortie » : surfaces de la première sortie, au format du canvas
        if let Some(gpu) = &mut self.gpu {
            gpu.pipeline_for(CANVAS_FORMAT);
            let target = mapping.outputs.first().map(|o| gpu.make_target(o));
            gpu.monitors.target = target;
        }
        self.mapping_seen = key;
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
                l.effects = f.effects;
                l.place = f.place;
                l.beat = beats as f32;
            }
        }
        // mesure de la lecture de la vidéo principale (première couche visible qui n'est pas une image fixe)
        {
            let s = &mut self.stats;
            match self.frames.iter().find(|f| !f.clip.still && f.opacity > 0.0) {
                Some(f) => {
                    let ptr = Arc::as_ptr(&f.clip) as usize;
                    let n = f.clip.frame_count().max(1) as i64;
                    let index = f.clip.frame_at(f.local);
                    if let Some((p, last, last_local)) = s.main
                        && p == ptr
                    {
                        let d = (index as i64 - last as i64).rem_euclid(n);
                        if d > 0 {
                            s.main_changes += 1;
                        }
                        // en arrière, ou plus de 4 images d'un coup (hors fin de boucle) : un saut
                        if d > 4 && d < n - 4 {
                            s.main_jumps += 1;
                        }
                        let dl = f.local - last_local;
                        if (0.0..1.0).contains(&dl) {
                            s.main_ideal += dl * n as f64 / f.clip.loop_beats.max(1e-6);
                        }
                    }
                    s.main = Some((ptr, index, f.local));
                    s.main_fps = f.clip.track.fps;
                }
                None => s.main = None,
            }
        }
        // moniteurs de l'interface : le média en aperçu est monté avant la composition (ses
        // réglages sont écrits avec ceux des autres couches)
        let watching = self.shared.monitor_watchers.load(Ordering::Relaxed) > 0;
        let preview = if watching { lock(&self.shared.preview).clone() } else { None };
        if let Some(clip) = &preview {
            let at = lock(&self.shared.preview_clock).beats(beats, clip.media_bpm);
            let key = (Arc::as_ptr(clip) as usize, clip.frame_at(at));
            let shown = gpu.layers.get(MAX_LAYERS).and_then(|l| l.shown);
            if shown != Some(key)
                && let Some(frame) = clip.ready(key.1)
            {
                gpu.upload(MAX_LAYERS, &frame.data, frame.format, clip.track.width, clip.track.height);
                if let Some(l) = gpu.layers.get_mut(MAX_LAYERS) {
                    l.shown = Some(key);
                }
            }
            if let Some(l) = gpu.layers.get_mut(MAX_LAYERS) {
                l.visible = l.shown.is_some();
                l.opacity = 1.0;
            }
        }
        // aperçu live : scène, case ou pattern composé à part (mêmes effets, même séquenceur)
        let live_preview = if watching { self.shared.preview_live_now(&show, &live) } else { None };
        for layer in gpu.layers.iter_mut().skip(PREVIEW_BASE) {
            layer.visible = false;
        }
        if let Some((pbeats, psnap)) = &live_preview {
            show.layers_at(*pbeats, psnap, &mut self.preview_frames);
            for f in &self.preview_frames {
                let slot = PREVIEW_BASE + f.slot;
                let key = (Arc::as_ptr(&f.clip) as usize, f.clip.frame_at(f.local));
                if gpu.layers.get(slot).and_then(|l| l.shown) != Some(key)
                    && let Some(frame) = f.clip.ready(key.1)
                {
                    gpu.upload(slot, &frame.data, frame.format, f.clip.track.width, f.clip.track.height);
                    if let Some(l) = gpu.layers.get_mut(slot) {
                        l.shown = Some(key);
                    }
                }
                if let Some(l) = gpu.layers.get_mut(slot) {
                    l.visible = l.shown.is_some();
                    l.opacity = f.opacity as f32;
                    l.effects = f.effects;
                    l.place = f.place;
                    l.beat = *pbeats as f32;
                }
            }
        }
        let preview_on = preview.is_some() || live_preview.is_some();
        let test = self.shared.test_pattern.load(Ordering::Relaxed);
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("image") });
        let mut mp = [0u8; 16];
        mp[..4].copy_from_slice(&(if test { 1.0f32 } else { 0.0 }).to_le_bytes());
        gpu.queue.write_buffer(&gpu.map_params, 0, &mp);
        if self.shared.test_card.load(Ordering::Relaxed) {
            // mire de contrôle à la place des clips (posée une fois)
            if !gpu.card_shown {
                let card = test_card(gpu.canvas.size);
                gpu.queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: &gpu.canvas.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    &card,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(gpu.canvas.size[0] * 4), rows_per_image: Some(gpu.canvas.size[1]) },
                    wgpu::Extent3d { width: gpu.canvas.size[0], height: gpu.canvas.size[1], depth_or_array_layers: 1 },
                );
                gpu.card_shown = true;
            }
        } else {
            gpu.card_shown = false;
            gpu.compose(&mut encoder);
        }
        // canvas réduit pour la lumière, ~30 fois par seconde
        let start_thumb = gpu.thumb.encode(&mut encoder);
        let start_monitors = watching && gpu.encode_monitors(&mut encoder, preview_on, live_preview.is_some());
        // chaque sortie : ses surfaces sur son écran
        let mut frames = Vec::with_capacity(self.outputs.len());
        let mut presented = Presented::Yes;
        for o in &mut self.outputs {
            match o.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(f) => {
                    let view = f.texture.create_view(&wgpu::TextureViewDescriptor::default());
                    gpu.draw_output(&mut encoder, &view, o.config.format, &o.target);
                    frames.push(f);
                }
                wgpu::CurrentSurfaceTexture::Suboptimal(f) => {
                    drop(f);
                    o.surface.configure(&gpu.device, &o.config);
                    presented = Presented::Skipped;
                }
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    o.surface.configure(&gpu.device, &o.config);
                    presented = Presented::Skipped;
                }
                _ => presented = Presented::Skipped,
            }
        }
        gpu.queue.submit([encoder.finish()]);
        for f in frames {
            gpu.queue.present(f);
        }
        if start_thumb {
            gpu.thumb.request();
        }
        if start_monitors {
            gpu.monitors.program.request();
            gpu.monitors.output.request();
            if preview_on {
                gpu.monitors.preview.request();
            }
        }
        for (i, rb) in [&mut gpu.monitors.program, &mut gpu.monitors.preview, &mut gpu.monitors.output].into_iter().enumerate() {
            if let Some(rgba) = rb.collect(&gpu.device) {
                rb.seq += 1;
                lock(&self.shared.monitor_frames)[i] = crate::monitors::MonitorFrame { width: rb.size[0], height: rb.size[1], seq: rb.seq, rgba: Arc::new(rgba) };
            }
        }
        if !preview_on && watching {
            // plus d'aperçu : l'image précédente ne doit pas rester
            let mut frames = lock(&self.shared.monitor_frames);
            if !frames[1].rgba.is_empty() {
                frames[1] = crate::monitors::MonitorFrame { seq: frames[1].seq + 1, ..Default::default() };
            }
        }
        if let Some(colors) = gpu.thumb.collect(&gpu.device) {
            let palette = self.shared.video_colors().palette;
            self.shared.set_video_colors(super::colors::VideoColors { palette, ..colors });
        }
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
        v.test_pattern = test;
        // sortie réduite ou masquée : rien n'est projeté, il faut que ça se voie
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
            v.clip_fps = s.main_changes as f64 / elapsed;
            v.clip_native_fps = if s.main.is_some() { s.main_fps } else { 0.0 };
            v.clip_rate = if s.main_fps > 0.0 && s.main.is_some() { s.main_ideal / elapsed / s.main_fps } else { 0.0 };
            v.clip_jumps = s.main_jumps;
            s.window_frames = 0;
            s.main_changes = 0;
            s.main_ideal = 0.0;
            s.main_jumps = 0;
            s.window_start = now;
        }
    }
}

/// Écran d'une sortie : (numéro à partir de 0, écran), ou fenêtre (`None`). Deux sorties ne se
/// partagent pas un écran : la seconde passe en fenêtre.
fn pick_monitor(screen: OutputScreen, monitors: &[MonitorHandle], primary: Option<&MonitorHandle>, used: &[usize]) -> Option<(usize, MonitorHandle)> {
    let free = |i: &usize| !used.contains(i);
    match screen {
        OutputScreen::Window => None,
        OutputScreen::Screen { index } => {
            let i = (index as usize).saturating_sub(1);
            monitors.get(i).filter(|_| free(&i)).map(|m| (i, m.clone()))
        }
        OutputScreen::Auto => monitors.iter().enumerate().find(|(i, m)| Some(*m) != primary && free(i)).map(|(i, m)| (i, m.clone())),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Presented {
    Yes,
    /// fenêtre cachée, réduite ou en cours de redimensionnement
    Skipped,
}

/// Réglages d'une couche (voir `Params` dans shader.wgsl) : 8 nombres, 2 × 4 pour les effets, 4.
const PARAMS_SIZE: u64 = 96;

impl Canvas {
    fn new(device: &wgpu::Device, size: [u32; 2]) -> Canvas {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("canvas"),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: CANVAS_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Canvas { texture, view, size }
    }
}

impl Gpu {
    /// Carte graphique et ressources communes ; `window` : première sortie (pour choisir une
    /// carte capable d'y afficher), `None` pour un rendu hors écran.
    fn new(window: Option<Arc<Window>>, canvas: [u32; 2]) -> Result<Gpu, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let probe = match &window {
            Some(w) => Some(instance.create_surface(w.clone()).map_err(|e| format!("surface de sortie : {e}"))?),
            None => None,
        };
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: probe.as_ref(),
            ..Default::default()
        }))
        .map_err(|e| format!("aucune carte graphique utilisable : {e}"))?;
        drop(probe);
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

        let uniform_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };

        // étage 1 : couches → canvas
        let layer_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("couches"), source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()) });
        let layer_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("couches"), entries: &[tex_entry(0), sampler_entry(1), uniform_entry(2)] });
        let layer_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("couches"), bind_group_layouts: &[Some(&layer_layout)], immediate_size: 0 });
        // modes de fusion faits par la carte graphique (le shader prépare la couleur pour chacun)
        let comp = |src, dst, operation| wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation };
        let keep_alpha = comp(wgpu::BlendFactor::Zero, wgpu::BlendFactor::One, wgpu::BlendOperation::Add);
        use wgpu::{BlendFactor as F, BlendOperation as O};
        let blends = [
            wgpu::BlendState::ALPHA_BLENDING,
            wgpu::BlendState { color: comp(F::One, F::One, O::Add), alpha: keep_alpha },
            wgpu::BlendState { color: comp(F::OneMinusDst, F::One, O::Add), alpha: keep_alpha },
            wgpu::BlendState { color: comp(F::Zero, F::Src, O::Add), alpha: keep_alpha },
            wgpu::BlendState { color: comp(F::One, F::One, O::Max), alpha: keep_alpha },
            wgpu::BlendState { color: comp(F::One, F::One, O::Min), alpha: keep_alpha },
        ];
        let layer_pipelines: Vec<wgpu::RenderPipeline> = blends
            .iter()
            .map(|blend| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("couches"),
                    layout: Some(&layer_pipeline_layout),
                    vertex: wgpu::VertexState { module: &layer_shader, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &layer_shader,
                        entry_point: Some("fs_main"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState { format: CANVAS_FORMAT, blend: Some(*blend), write_mask: wgpu::ColorWrites::ALL })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            })
            .collect();

        // étage 2 : canvas → surfaces de chaque sortie
        let map_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("mapping"), source: wgpu::ShaderSource::Wgsl(include_str!("mapping.wgsl").into()) });
        let map_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("mapping"), entries: &[tex_entry(0), sampler_entry(1), tex_entry(2), uniform_entry(3)] });
        let map_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("mapping"), bind_group_layouts: &[Some(&map_layout)], immediate_size: 0 });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sortie"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let small = |label, format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        // texture noire en attendant la première image ; masque « tout visible »
        let black = small("noir", wgpu::TextureFormat::Rgba8Unorm);
        let no_mask = small("sans masque", wgpu::TextureFormat::R8Unorm);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &no_mask, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &[255],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(1), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );
        // en plus : la couche du média en aperçu et celles de l'aperçu live (moniteur), jamais
        // composées dans le canvas
        let layers = (0..PREVIEW_BASE + MAX_LAYERS)
            .map(|_| {
                let params = device.create_buffer(&wgpu::BufferDescriptor { label: Some("couche"), size: PARAMS_SIZE, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
                let bind_group = layer_bind_group(&device, &layer_layout, &black, &sampler, &params);
                Layer { params, bind_group, texture: None, shown: None, visible: false, opacity: 1.0, effects: [[0.0; 2]; 4], place: crate::show::Placement::default(), beat: 0.0 }
            })
            .collect();
        let map_params = device.create_buffer(&wgpu::BufferDescriptor { label: Some("mapping"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let canvas = Canvas::new(&device, canvas);
        let thumb = Thumb::new(&device, &canvas, &sampler, tex_entry(0), sampler_entry(1));
        let monitors = Monitors::new(&device, &canvas, &sampler, tex_entry(0), sampler_entry(1));
        Ok(Gpu {
            instance,
            adapter,
            device,
            queue,
            layer_pipelines,
            layer_layout,
            map_layout,
            map_shader,
            map_pipeline_layout,
            map_pipelines: Vec::new(),
            sampler,
            layers,
            canvas,
            map_params,
            no_mask,
            thumb,
            monitors,
            card_shown: false,
            bc_supported,
            name: format!("{} ({:?})", info.name, info.backend),
        })
    }

    /// Pipeline des surfaces pour un format d'écran (créé une fois par format).
    fn pipeline_for(&mut self, format: wgpu::TextureFormat) {
        if self.map_pipelines.iter().any(|(f, _)| *f == format) {
            return;
        }
        let attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x4, 4 => Float32x4];
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mapping"),
            layout: Some(&self.map_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &self.map_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Vertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &self.map_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        self.map_pipelines.push((format, pipeline));
    }

    /// Sommets et masque d'une sortie, envoyés à la carte graphique (à chaque nouveau mapping).
    fn make_target(&self, o: &PreparedOutput) -> OutTarget {
        use wgpu::util::DeviceExt;
        let vertices = (!o.vertices.is_empty()).then(|| {
            self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("surfaces"), contents: bytemuck::cast_slice(&o.vertices), usage: wgpu::BufferUsages::VERTEX })
        });
        let mask = match &o.mask {
            Some(m) => self.mask_texture(m),
            None => self.no_mask.clone(),
        };
        let mask_view = mask.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mapping"),
            layout: &self.map_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&self.canvas.view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&mask_view) },
                wgpu::BindGroupEntry { binding: 3, resource: self.map_params.as_entire_binding() },
            ],
        });
        OutTarget { vertices, count: o.vertices.len() as u32, _mask: mask, bind_group }
    }

    fn mask_texture(&self, m: &MaskBitmap) -> wgpu::Texture {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("masque"),
            size: wgpu::Extent3d { width: m.width, height: m.height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        // lignes alignées sur 256 octets pour l'envoi
        let row = m.width.div_ceil(256) * 256;
        let mut padded = vec![0u8; (row * m.height) as usize];
        for y in 0..m.height as usize {
            let src = &m.data[y * m.width as usize..(y + 1) * m.width as usize];
            padded[y * row as usize..y * row as usize + m.width as usize].copy_from_slice(src);
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &padded,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(m.height) },
            wgpu::Extent3d { width: m.width, height: m.height, depth_or_array_layers: 1 },
        );
        texture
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
                TexFormat::Rgba8 => wgpu::TextureFormat::Rgba8Unorm,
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
            layer.bind_group = layer_bind_group(&self.device, &self.layer_layout, &texture, &self.sampler, &layer.params);
            layer.texture = Some((texture, format, width, height));
        }
        let Some((texture, ..)) = &layer.texture else { return };
        if format == TexFormat::Rgba8 {
            // titres : taille déjà multiple de 4, une ligne de pixels par rangée
            if data.len() < (width * height * 4) as usize {
                return;
            }
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height) },
                wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            );
            return;
        }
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

    /// Étage 1 : couches dans le canvas (proportions gardées, bandes noires).
    fn compose(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let out_aspect = self.canvas.size[0] as f32 / self.canvas.size[1].max(1) as f32;
        for layer in &self.layers {
            let (scale, uv_scale, ycocg, has, use_alpha) = match &layer.texture {
                Some((_, format, w, h)) if layer.visible => {
                    let clip_aspect = *w as f32 / *h as f32;
                    // cadrage : image entière (bandes noires), canvas rempli, ou étirée
                    let wide = clip_aspect > out_aspect;
                    let base = match layer.place.fit {
                        1 if wide => [clip_aspect / out_aspect, 1.0],
                        1 => [1.0, out_aspect / clip_aspect],
                        2 => [1.0, 1.0],
                        _ if wide => [1.0, out_aspect / clip_aspect],
                        _ => [clip_aspect / out_aspect, 1.0],
                    };
                    let scale = [base[0] * layer.place.sx, base[1] * layer.place.sy];
                    let uv = [*w as f32 / (w.div_ceil(4) * 4) as f32, *h as f32 / (h.div_ceil(4) * 4) as f32];
                    let alpha = matches!(format, TexFormat::Bc3 | TexFormat::Bc7 | TexFormat::Rgba8);
                    (scale, uv, if *format == TexFormat::Bc3YCoCg { 1.0 } else { 0.0 }, 1.0, if alpha { 1.0 } else { 0.0 })
                }
                _ => ([1.0, 1.0], [1.0, 1.0], 0.0, 0.0, 0.0),
            };
            let mut p = [0u8; PARAMS_SIZE as usize];
            let (tw, th) = layer.texture.as_ref().map(|(_, _, w, h)| (*w as f32, *h as f32)).unwrap_or((1.0, 1.0));
            let e = layer.effects;
            let pl = layer.place;
            let values = [
                scale[0], scale[1], uv_scale[0], uv_scale[1], ycocg, has, layer.opacity, use_alpha, e[0][0], e[0][1], e[1][0], e[1][1], e[2][0], e[2][1], e[3][0], e[3][1], layer.beat, tw, th,
                pl.blend as f32, pl.x, pl.y, pl.rot, out_aspect,
            ];
            for (i, v) in values.iter().enumerate() {
                p[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
            }
            self.queue.write_buffer(&layer.params, 0, &p);
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("canvas"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.canvas.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        // de la plus basse à la plus haute, mélangées par leur opacité et leur mode de fusion
        for layer in self.layers.iter().take(MAX_LAYERS).filter(|l| l.visible && l.texture.is_some()) {
            let Some(pipeline) = self.layer_pipelines.get(layer.place.blend as usize).or(self.layer_pipelines.first()) else { break };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &layer.bind_group, &[]);
            pass.draw(0..6, 0..1);
        }
    }

    /// Moniteurs : sortie réduite et média en aperçu, copiés pour relecture (si la relecture
    /// précédente est finie et date de plus de 40 ms). Renvoie vrai si une relecture est à demander.
    fn encode_monitors(&mut self, encoder: &mut wgpu::CommandEncoder, preview: bool, live_preview: bool) -> bool {
        if self.monitors.program.in_flight || self.monitors.preview.in_flight || self.monitors.output.in_flight || self.monitors.last.elapsed() < Duration::from_millis(40) {
            return false;
        }
        {
            let mut p = monitor_pass(encoder, &self.monitors.program.view);
            p.set_pipeline(&self.monitors.pipeline);
            p.set_bind_group(0, &self.monitors.bind_group, &[]);
            p.draw(0..3, 0..1);
        }
        self.monitors.program.copy(encoder);
        // sortie après mapping : les surfaces de la première sortie ; sans mapping, le canvas
        match &self.monitors.target {
            Some(target) => self.draw_output(encoder, &self.monitors.output.view, CANVAS_FORMAT, target),
            None => {
                let mut p = monitor_pass(encoder, &self.monitors.output.view);
                p.set_pipeline(&self.monitors.pipeline);
                p.set_bind_group(0, &self.monitors.bind_group, &[]);
                p.draw(0..3, 0..1);
            }
        }
        self.monitors.output.copy(encoder);
        if preview {
            {
                let mut p = monitor_pass(encoder, &self.monitors.preview.view);
                if live_preview {
                    // aperçu live : ses couches, de la plus basse à la plus haute, comme le canvas
                    for layer in self.layers.iter().skip(PREVIEW_BASE).filter(|l| l.visible && l.texture.is_some()) {
                        let Some(pipeline) = self.layer_pipelines.get(layer.place.blend as usize).or(self.layer_pipelines.first()) else { break };
                        p.set_pipeline(pipeline);
                        p.set_bind_group(0, &layer.bind_group, &[]);
                        p.draw(0..6, 0..1);
                    }
                } else if let Some((layer, pipeline)) = self.layers.get(MAX_LAYERS).filter(|l| l.visible && l.texture.is_some()).zip(self.layer_pipelines.first()) {
                    p.set_pipeline(pipeline);
                    p.set_bind_group(0, &layer.bind_group, &[]);
                    p.draw(0..6, 0..1);
                }
            }
            self.monitors.preview.copy(encoder);
        }
        self.monitors.last = Instant::now();
        true
    }

    /// Étage 2 : les surfaces d'une sortie, sur fond noir.
    fn draw_output(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, format: wgpu::TextureFormat, target: &OutTarget) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("sortie"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let (Some(pipeline), Some(vertices)) = (self.map_pipelines.iter().find(|(f, _)| *f == format).map(|(_, p)| p), &target.vertices) else { return };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &target.bind_group, &[]);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.draw(0..target.count, 0..1);
    }
}

/// Entrée de mise en page : une texture lue par le fragment shader.
fn tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
        count: None,
    }
}

/// Entrée de mise en page : un échantillonneur filtrant.
fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None }
}

fn thumb_bind_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, canvas: &wgpu::TextureView, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("réduction"),
        layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(canvas) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) }],
    })
}

/// Passe de rendu d'un moniteur, sur fond noir.
fn monitor_pass<'a>(encoder: &'a mut wgpu::CommandEncoder, view: &wgpu::TextureView) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("moniteur"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

impl Readback {
    fn new(device: &wgpu::Device, size: [u32; 2], label: &str) -> Readback {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: CANVAS_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        // 512 points × 4 octets = 2048 octets par ligne : déjà aligné sur 256
        let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: (size[0] * 4 * size[1]) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        Readback { texture, view, buffer, size, in_flight: false, ready: Arc::new(std::sync::atomic::AtomicBool::new(false)), seq: 0 }
    }

    fn copy(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &self.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &self.buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(self.size[0] * 4), rows_per_image: Some(self.size[1]) } },
            wgpu::Extent3d { width: self.size[0], height: self.size[1], depth_or_array_layers: 1 },
        );
    }

    fn request(&mut self) {
        let ready = self.ready.clone();
        self.buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            if r.is_ok() {
                ready.store(true, std::sync::atomic::Ordering::Release);
            }
        });
        self.in_flight = true;
    }

    /// Image relue, si elle est prête (sans attendre la carte graphique).
    fn collect(&mut self, device: &wgpu::Device) -> Option<Vec<u8>> {
        if !self.in_flight {
            return None;
        }
        let _ = device.poll(wgpu::PollType::Poll);
        if !self.ready.swap(false, std::sync::atomic::Ordering::Acquire) {
            return None;
        }
        let data = self.buffer.slice(..).get_mapped_range().ok().map(|d| d.to_vec());
        self.buffer.unmap();
        self.in_flight = false;
        data
    }
}

impl Monitors {
    /// Relie les moniteurs à un nouveau canvas (ses proportions), sans recompiler le shader.
    fn rebind(&mut self, device: &wgpu::Device, canvas: &Canvas, sampler: &wgpu::Sampler) {
        self.bind_group = thumb_bind_group(device, &self.layout, &canvas.view, sampler);
        let size = Self::size(canvas);
        self.program = Readback::new(device, size, "moniteur timeline");
        self.preview = Readback::new(device, size, "moniteur média");
        self.output = Readback::new(device, size, "moniteur sortie");
    }

    /// Même proportions que le canvas, 512 points de large, hauteur paire.
    fn size(canvas: &Canvas) -> [u32; 2] {
        let w = crate::monitors::WIDTH;
        [w, ((w as f64 * canvas.size[1] as f64 / canvas.size[0].max(1) as f64 / 2.0).round() as u32 * 2).clamp(16, 1024)]
    }

    fn new(device: &wgpu::Device, canvas: &Canvas, sampler: &wgpu::Sampler, tex: wgpu::BindGroupLayoutEntry, samp: wgpu::BindGroupLayoutEntry) -> Monitors {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("moniteur"), source: wgpu::ShaderSource::Wgsl(include_str!("monitor.wgsl").into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("moniteur"), entries: &[tex, samp] });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("moniteur"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("moniteur"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: CANVAS_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let bind_group = thumb_bind_group(device, &layout, &canvas.view, sampler);
        // même proportions que le canvas, 512 points de large, hauteur paire
        let w = crate::monitors::WIDTH;
        let h = ((w as f64 * canvas.size[1] as f64 / canvas.size[0].max(1) as f64 / 2.0).round() as u32 * 2).clamp(16, 1024);
        Monitors {
            pipeline,
            layout,
            bind_group,
            program: Readback::new(device, [w, h], "moniteur timeline"),
            preview: Readback::new(device, [w, h], "moniteur média"),
            output: Readback::new(device, [w, h], "moniteur sortie"),
            target: None,
            last: Instant::now(),
        }
    }
}

impl Thumb {
    fn new(device: &wgpu::Device, canvas: &Canvas, sampler: &wgpu::Sampler, tex: wgpu::BindGroupLayoutEntry, samp: wgpu::BindGroupLayoutEntry) -> Thumb {
        use super::colors::{THUMB_HEIGHT, THUMB_WIDTH};
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("réduction"), source: wgpu::ShaderSource::Wgsl(include_str!("thumb.wgsl").into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("réduction"), entries: &[tex, samp] });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("réduction"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("réduction"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: CANVAS_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("canvas réduit"),
            size: wgpu::Extent3d { width: THUMB_WIDTH, height: THUMB_HEIGHT, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: CANVAS_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        // 128 points × 4 octets = 512 octets par ligne : déjà aligné sur 256
        let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some("canvas réduit"), size: (THUMB_WIDTH * 4 * THUMB_HEIGHT) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let bind_group = thumb_bind_group(device, &layout, &canvas.view, sampler);
        Thumb { pipeline, layout, bind_group, texture, view, buffer, in_flight: false, ready: Arc::new(std::sync::atomic::AtomicBool::new(false)), last: Instant::now() }
    }

    /// Réduit le canvas et le copie pour relecture (si aucune relecture n'est en cours et que
    /// la dernière date de plus de 33 ms). Renvoie vrai si une relecture est à demander.
    fn encode(&mut self, encoder: &mut wgpu::CommandEncoder) -> bool {
        use super::colors::{THUMB_HEIGHT, THUMB_WIDTH};
        if self.in_flight || self.last.elapsed() < Duration::from_millis(33) {
            return false;
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("réduction"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.view,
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
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &self.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &self.buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(THUMB_WIDTH * 4), rows_per_image: Some(THUMB_HEIGHT) } },
            wgpu::Extent3d { width: THUMB_WIDTH, height: THUMB_HEIGHT, depth_or_array_layers: 1 },
        );
        self.last = Instant::now();
        true
    }

    /// Demande la relecture (après l'envoi des commandes).
    fn request(&mut self) {
        let ready = self.ready.clone();
        self.buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            if r.is_ok() {
                ready.store(true, std::sync::atomic::Ordering::Release);
            }
        });
        self.in_flight = true;
    }

    /// Image réduite relue, si elle est prête (sans attendre la carte graphique).
    fn collect(&mut self, device: &wgpu::Device) -> Option<super::colors::VideoColors> {
        use super::colors::{THUMB_HEIGHT, THUMB_WIDTH};
        if !self.in_flight {
            return None;
        }
        let _ = device.poll(wgpu::PollType::Poll);
        if !self.ready.swap(false, std::sync::atomic::Ordering::Acquire) {
            return None;
        }
        let mut rgb = Vec::with_capacity((THUMB_WIDTH * THUMB_HEIGHT * 3) as usize);
        if let Ok(data) = self.buffer.slice(..).get_mapped_range() {
            for px in data.chunks_exact(4) {
                rgb.extend_from_slice(&px[..3]);
            }
        }
        self.buffer.unmap();
        self.in_flight = false;
        (rgb.len() == (THUMB_WIDTH * THUMB_HEIGHT * 3) as usize).then(|| super::colors::VideoColors { width: THUMB_WIDTH, height: THUMB_HEIGHT, rgb, palette: [[0.0; 3]; 5] })
    }
}

fn layer_bind_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, texture: &wgpu::Texture, sampler: &wgpu::Sampler, params: &wgpu::Buffer) -> wgpu::BindGroup {
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("couche"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
            wgpu::BindGroupEntry { binding: 2, resource: params.as_entire_binding() },
        ],
    })
}

/// Mire de contrôle du canvas : cases colorées (teinte selon la case), lignes blanches entre les
/// cases. La couleur d'une case se calcule (`test_card_color`) : le contrôle peut vérifier où
/// chaque case arrive sur une sortie.
pub const TEST_CARD_COLS: u32 = 16;
pub const TEST_CARD_ROWS: u32 = 9;

pub fn test_card_color(col: u32, row: u32) -> [u8; 3] {
    let i = row * TEST_CARD_COLS + col;
    let h = (i as f64 * 0.618_033_988_75).fract() * 6.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    let v = 0.35 + 0.65 * ((row + col) % 2) as f64;
    [(r * v * 255.0) as u8, (g * v * 255.0) as u8, (b * v * 255.0) as u8]
}

fn test_card(size: [u32; 2]) -> Vec<u8> {
    let (w, h) = (size[0] as usize, size[1] as usize);
    let mut data = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let (c, r) = ((x * TEST_CARD_COLS as usize / w) as u32, (y * TEST_CARD_ROWS as usize / h) as u32);
            let line = x * TEST_CARD_COLS as usize % w < TEST_CARD_COLS as usize || y * TEST_CARD_ROWS as usize % h < TEST_CARD_ROWS as usize;
            let rgb = if line { [255, 255, 255] } else { test_card_color(c, r) };
            data[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    }
    data
}

/// Contrôle du mapping sans vidéoprojecteur : la mire de contrôle est posée dans le canvas, et
/// chaque sortie du mapping est rendue hors écran (`width` × `height`) dans un fichier PNG de
/// `dir` (`<sortie>.png`). Renvoie les fichiers écrits.
pub fn render_test(mapping: &PreparedMapping, dir: &std::path::Path, width: u32, height: u32) -> Result<Vec<std::path::PathBuf>, String> {
    let mut gpu = Gpu::new(None, mapping.canvas)?;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    gpu.pipeline_for(format);
    let card = test_card(mapping.canvas);
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture: &gpu.canvas.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        &card,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(mapping.canvas[0] * 4), rows_per_image: Some(mapping.canvas[1]) },
        wgpu::Extent3d { width: mapping.canvas[0], height: mapping.canvas[1], depth_or_array_layers: 1 },
    );
    std::fs::create_dir_all(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    let mut written = Vec::new();
    for o in &mapping.outputs {
        let target = gpu.make_target(o);
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("contrôle"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let row = (width * 4).div_ceil(256) * 256;
        let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("lecture"), size: (row * height) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("contrôle") });
        gpu.draw_output(&mut encoder, &view, format, &target);
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &readback, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(height) } },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        gpu.queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().map_err(|e| e.to_string())?.map_err(|e| format!("lecture de l'image : {e}"))?;
        let data = slice.get_mapped_range().map_err(|e| format!("lecture de l'image : {e:?}"))?;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height as usize {
            pixels.extend_from_slice(&data[y * row as usize..y * row as usize + (width * 4) as usize]);
        }
        drop(data);
        readback.unmap();
        let safe: String = o.id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        let path = dir.join(format!("{safe}.png"));
        let file = std::fs::File::create(&path).map_err(|e| format!("{} : {e}", path.display()))?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().and_then(|mut w| w.write_image_data(&pixels)).map_err(|e| format!("{} : {e}", path.display()))?;
        written.push(path);
    }
    Ok(written)
}
