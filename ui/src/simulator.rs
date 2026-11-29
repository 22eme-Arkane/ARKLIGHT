//! Page Simulateur : la scène en 3D avec le moteur de rendu d'ARKLIGHT (`arklight-render`).
//!
//! Les projecteurs de la bibliothèque d'ARKLIGHT sont dessinés avec leurs vrais modèles et
//! calculés par le moteur lumière d'ARKLIGHT (`arklight-core`) à partir des **trames DMX
//! réellement envoyées** par le moteur d'ARKLIGHT LIVE (commande `watch_dmx`) : on voit ce que
//! verraient les projecteurs branchés. Les projecteurs définis dans le show (lyres, matrices)
//! sont dessinés plus simplement, d'après l'état de chaque projecteur (niveau, couleur, pan, tilt).
//!
//! Placement : la position du plan de la page Lumière (vue de face) donne la largeur et la
//! hauteur ; les projecteurs sans position sont répartis sur un pont à 5 m, au-dessus de la scène.
//! Le rendu se fait dans la carte graphique de Slint (aucune copie) et seulement quand la page
//! est affichée.

use crate::AppWindow;
use slint::ComponentHandle;
use arklight_core::Project;
use arklight_core::engine::{Ctx, Lights, Universes};
use arklight_live_protocol::lighting::ChannelKind;
use arklight_live_protocol::show::Show;
use arklight_live_protocol::{DmxFrame, FixtureView};
use arklight_render::glam::{Mat4, Vec3};
use arklight_render::models::standard;
use arklight_render::stage::scene_from_project;
use arklight_render::{Beam, Camera, Item, Light, LightKind, Material, Renderer, Scene, mesh};
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// Trames DMX reçues du moteur (écrites par le fil de la liaison).
pub static FRAMES: Mutex<Vec<DmxFrame>> = Mutex::new(Vec::new());
/// Vrai quand la page Simulateur est affichée : la liaison demande les trames au moteur.
pub static WATCH: AtomicBool = AtomicBool::new(false);

/// Largeur de la scène (m) et hauteur du pont.
const STAGE_WIDTH: f64 = 10.0;
const TRUSS_HEIGHT: f64 = 5.0;
const TRUSS_Z: f64 = -1.0;
/// brume de la scène (faisceaux visibles)
const HAZE: f64 = 0.35;

/// Projecteur défini dans le show : dessiné d'après son état.
struct Custom {
    id: String,
    position: Vec3,
    kind: CustomKind,
    /// inclinaison au repos (angle d'Euler X, voir `rest_tilt`)
    tilt: f32,
}

enum CustomKind {
    /// lyre : pan et tilt
    Moving,
    /// projecteur fixe (PAR, découpe)
    Fixed,
    /// matrice de pixels : panneau tourné vers le public
    Panel { cols: u32, rows: u32 },
}

/// Inclinaison au repos selon la hauteur (angle d'Euler X ; faisceau selon +Z) : au pont, vers
/// le sol et un peu vers le public ; à mi-hauteur, vers le public ; au sol, vers le haut.
fn rest_tilt(height: f64) -> f32 {
    if height >= 3.5 {
        1.15
    } else if height >= 1.2 {
        0.2
    } else {
        -0.6
    }
}

/// Vues de la page, cadrées sur la scène (pont à 5 m, public vers +Z).
fn camera(name: &str) -> Camera {
    let target = Vec3::new(0.0, 2.4, -0.5);
    let eye = match name {
        "front" => Vec3::new(0.0, 2.8, 13.0),
        "top" => Vec3::new(0.0, 17.0, 0.5),
        "side" => Vec3::new(13.0, 3.0, -0.5),
        _ => Vec3::new(5.0, 5.0, 12.0),
    };
    let d = eye - target;
    Camera { target, yaw: d.x.atan2(d.z), pitch: (d.y / d.length()).asin(), distance: d.length(), fov: 50.0 }
}

struct Sim {
    project: Project,
    customs: Vec<Custom>,
    lights: Lights,
    camera: Camera,
    scene: Scene,
    views: Vec<FixtureView>,
    dirty: bool,
    size: (u32, u32),
    started: Instant,
    show_key: String,
}

thread_local! {
    static SIM: RefCell<Sim> = RefCell::new(Sim {
        project: Project::default(),
        customs: Vec::new(),
        lights: Lights::default(),
        camera: camera("persp"),
        scene: Scene::default(),
        views: Vec::new(),
        dirty: true,
        size: (0, 0),
        started: Instant::now(),
        show_key: String::new(),
    });
}

/// Position d'un projecteur dans la scène (mètres, y vers le haut, public vers +Z).
fn place(position: Option<[f64; 2]>, index: usize, count: usize) -> [f64; 3] {
    match position {
        Some([x, y]) => [(x.clamp(0.0, 1.0) - 0.5) * STAGE_WIDTH, 0.5 + (1.0 - y.clamp(0.0, 1.0)) * (TRUSS_HEIGHT + 0.5), TRUSS_Z],
        None => {
            let t = if count <= 1 { 0.5 } else { index as f64 / (count - 1) as f64 };
            [(t - 0.5) * STAGE_WIDTH * 0.8, TRUSS_HEIGHT, TRUSS_Z]
        }
    }
}

/// Nouveau show (ou patch changé) : projet ARKLIGHT refait.
pub fn show_changed(show: &Show) {
    let key = serde_json::to_string(&(&show.fixtures, &show.fixture_types, show.dmx.universe)).unwrap_or_default();
    SIM.with_borrow_mut(|sim| {
        if sim.show_key == key {
            return;
        }
        sim.show_key = key;
        let lib = arklight_core::library();
        let count = show.fixtures.len();
        let mut fixtures = Vec::new();
        sim.customs.clear();
        for (i, f) in show.fixtures.iter().enumerate() {
            let pos = place(f.position, i, count);
            if lib.fixture(&f.fixture).is_some() {
                // faisceau vers le sol, un peu vers le public (angles d'Euler X, Y, Z ; sortie +Z)
                fixtures.push(serde_json::json!({
                    "id": f.id,
                    "type": f.fixture,
                    "name": f.name,
                    "position": pos,
                    "rotation": [rest_tilt(pos[1]), 0.0, 0.0],
                    "settings": {
                        "universe": f.universe.unwrap_or(show.dmx.universe),
                        "dmxAddress": f.address,
                        "dmxMode": f.mode,
                        "source": "dmx",
                        // Astera : câble DMX branché (sinon le projecteur reste en mode autonome)
                        "wired": true,
                    },
                    "state": { "power": true },
                }));
            } else {
                let def = show.fixture_types.iter().find(|d| f.fixture.strip_prefix("show:") == Some(d.id.as_str()));
                let kind = match def {
                    Some(d) if d.has(ChannelKind::Pan) || d.has(ChannelKind::Tilt) => CustomKind::Moving,
                    Some(d) if d.pixel_count() > 1 => CustomKind::Panel { cols: d.cols.max(1), rows: d.rows.max(1) },
                    _ => CustomKind::Fixed,
                };
                sim.customs.push(Custom { id: f.id.clone(), position: Vec3::new(pos[0] as f32, pos[1] as f32, pos[2] as f32), kind, tilt: rest_tilt(pos[1]) });
            }
        }
        let project = serde_json::json!({
            "name": show.name,
            "environment": { "floor": true, "cyc": false, "stands": false, "haze": HAZE, "ambient": 0.18, "exposure": 0.5 },
            "fixtures": fixtures,
        });
        sim.project = serde_json::from_value(project).unwrap_or_default();
        sim.lights.clear();
        sim.dirty = true;
    });
}

/// État des projecteurs (niveau, couleur, pan, tilt) reçu du moteur.
pub fn engine_state(views: &[FixtureView]) {
    SIM.with_borrow_mut(|sim| {
        if sim.views != views {
            sim.views = views.to_vec();
            sim.dirty = true;
        }
    });
}

/// Un moniteur affiché montre le simulateur (pages avec moniteurs).
fn in_monitor(app: &AppWindow) -> bool {
    app.get_monitors_open() && app.get_sim_monitor() && matches!(app.get_current_page().as_str(), "timeline" | "live" | "sequencer")
}

/// 30 fois par seconde : lumière recalculée (si la page est affichée).
pub fn tick(app: &AppWindow) {
    let visible = app.get_current_page() == "simulator" || in_monitor(app);
    WATCH.store(visible, Ordering::Relaxed);
    if !visible {
        return;
    }
    let frames: Vec<DmxFrame> = FRAMES.lock().map(|g| g.clone()).unwrap_or_else(|e| e.into_inner().clone());
    SIM.with_borrow_mut(|sim| {
        let mut dmx = Universes::new();
        let mut live = HashSet::new();
        for f in &frames {
            dmx.insert(f.universe as u32, f.bytes());
            live.insert(f.universe as u32);
        }
        let ctx = Ctx { dmx: &dmx, live: &live, time: sim.started.elapsed().as_secs_f64() };
        let changed = sim.lights.update(&sim.project.fixtures, &ctx);
        if changed || sim.dirty {
            sim.scene = scene_from_project(&sim.project, &sim.lights);
            // fond de scène centré (le cyclo d'ARKLIGHT est fait pour un plateau de tournage)
            let backdrop = Material { receive_shadow: true, double_sided: true, ..standard(0x2a2d33, 0.95, 0.0) };
            sim.scene.items.push(Item { mesh: mesh::plane(16.0, 8.0), transform: Mat4::from_translation(Vec3::new(0.0, 4.0, -3.0)), material: backdrop });
            add_customs(&mut sim.scene, &sim.customs, &sim.views);
            sim.dirty = true;
            app.window().request_redraw();
        }
    });
}

/// Projecteurs du show : corps, spot et faisceau dans la brume.
fn add_customs(scene: &mut Scene, customs: &[Custom], views: &[FixtureView]) {
    for c in customs {
        let body = Material { cast_shadow: false, ..standard(0x1c1f23, 0.55, 0.35) };
        let Some(v) = views.iter().find(|v| v.id == c.id) else {
            scene.items.push(Item { mesh: mesh::boxed(0.3, 0.3, 0.3), transform: Mat4::from_translation(c.position), material: body });
            continue;
        };
        let rgb = [v.color[0] as f32 * v.level as f32, v.color[1] as f32 * v.level as f32, v.color[2] as f32 * v.level as f32];
        let m = rgb[0].max(rgb[1]).max(rgb[2]);
        // matrice : panneau de pixels tourné vers le public (couleur moyenne), lumière diffuse
        if let CustomKind::Panel { cols, rows } = c.kind {
            let cell = 0.12;
            let (w, h) = (cols as f32 * cell, rows as f32 * cell);
            let at = Mat4::from_translation(c.position);
            scene.items.push(Item { mesh: mesh::boxed(w + 0.06, h + 0.06, 0.08), transform: at, material: body });
            let glow = Material { emissive_gain: 1.0, emissive: if m > 0.0 { rgb.map(|x| x * 2.5) } else { [0.0; 3] }, ..standard(0x111111, 0.3, 0.0) };
            for r in 0..rows {
                for k in 0..cols {
                    let x = -w / 2.0 + (k as f32 + 0.5) * cell;
                    let y = h / 2.0 - (r as f32 + 0.5) * cell;
                    scene.items.push(Item { mesh: mesh::plane(cell * 0.8, cell * 0.8), transform: at * Mat4::from_translation(Vec3::new(x, y, 0.045)), material: glow });
                }
            }
            if m > 1e-3 {
                scene.lights.push(Light { position: c.position + Vec3::new(0.0, 0.0, 0.3), direction: Vec3::Z, color: rgb.map(|x| x / m), candela: 400.0 * m * (cols * rows) as f32 / 16.0, kind: LightKind::Point, shadow: false });
            }
            continue;
        }
        // direction : lyre (pan 540°, tilt 270°, au repos vers le bas) ou inclinaison au repos
        let dir = if matches!(c.kind, CustomKind::Moving) {
            let t = ((v.tilt - 0.5) * 270.0).to_radians() as f32;
            let p = ((v.pan - 0.5) * 540.0).to_radians() as f32;
            Vec3::new(t.sin() * p.sin(), -t.cos(), t.sin() * p.cos()).normalize_or(Vec3::NEG_Y)
        } else {
            Vec3::new(0.0, -c.tilt.sin(), c.tilt.cos())
        };
        let rot = Mat4::from_quat(arklight_render::glam::Quat::from_rotation_arc(Vec3::Z, dir));
        let root = Mat4::from_translation(c.position) * rot;
        scene.items.push(Item { mesh: mesh::boxed(0.32, 0.32, 0.4), transform: root, material: body });
        let lens = Material { emissive_gain: 1.0, emissive: if m > 0.0 { rgb.map(|x| x / m * m.min(1.0) * 3.0) } else { [0.0; 3] }, ..standard(0x111111, 0.2, 0.0) };
        scene.items.push(Item { mesh: mesh::circle(0.12, 24), transform: root * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.205)), material: lens });
        if m <= 1e-3 {
            continue;
        }
        let half = if matches!(c.kind, CustomKind::Moving) { 0.12 } else { 0.3 };
        let color = rgb.map(|x| x / m);
        scene.lights.push(Light { position: c.position + dir * 0.25, direction: dir, color, candela: 9000.0 * m, kind: LightKind::Spot { angle: half, penumbra: 0.3 }, shadow: false });
        let length = 9.0;
        scene.beams.push(Beam {
            mesh: mesh::beam(0.1, 0.1 + length * half.tan(), length),
            transform: root * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.2)),
            color,
            intensity: m.min(1.5) * HAZE as f32,
            half_angle: half,
            occluders: Vec::new(),
        });
    }
}

/// Souris : tourner autour (glisser), zoom (molette), vues prédéfinies.
pub fn orbit(dx: f32, dy: f32) {
    SIM.with_borrow_mut(|sim| {
        sim.camera.orbit(dx, dy);
        sim.dirty = true;
    });
}

pub fn pan(dx: f32, dy: f32, height: f32) {
    SIM.with_borrow_mut(|sim| {
        sim.camera.pan(dx, dy, height);
        sim.dirty = true;
    });
}

pub fn zoom(steps: f32) {
    SIM.with_borrow_mut(|sim| {
        sim.camera.zoom(steps);
        sim.dirty = true;
    });
}

pub fn preset(name: &str) {
    SIM.with_borrow_mut(|sim| {
        sim.camera = camera(name);
        sim.dirty = true;
    });
}

/// Branche le rendu 3D sur la carte graphique de Slint.
pub fn install(app: &AppWindow) -> Result<(), slint::SetRenderingNotifierError> {
    let weak = app.as_weak();
    let mut renderer: Option<Renderer> = None;
    app.window().set_rendering_notifier(move |rendering, api| {
        let slint::GraphicsAPI::WGPU30 { device, queue, .. } = api else { return };
        match rendering {
            slint::RenderingState::RenderingSetup => {
                renderer = Some(Renderer::new(&device));
                if let Some(app) = weak.upgrade() {
                    app.set_sim_gpu(device.adapter_info().name.into());
                }
            }
            slint::RenderingState::BeforeRendering => {
                let (Some(r), Some(app)) = (renderer.as_mut(), weak.upgrade()) else { return };
                let on_page = app.get_current_page() == "simulator";
                if !on_page && !in_monitor(&app) {
                    return;
                }
                let scale = app.window().scale_factor();
                let (w, h) = if on_page { (app.get_sim_width(), app.get_sim_height()) } else { (app.get_sim_monitor_width(), app.get_sim_monitor_height()) };
                let size = ((w * scale).round().max(1.0) as u32, (h * scale).round().max(1.0) as u32);
                let texture = SIM.with_borrow_mut(|sim| {
                    if !sim.dirty && sim.size == size {
                        return None;
                    }
                    sim.dirty = false;
                    sim.size = size;
                    Some(r.render(&device, &queue, size, &sim.scene, &sim.camera))
                });
                if let Some(texture) = texture
                    && let Ok(image) = slint::Image::try_from(texture)
                {
                    app.set_sim_view(image);
                }
            }
            slint::RenderingState::RenderingTeardown => renderer = None,
            _ => {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les projecteurs de la bibliothèque d'ARKLIGHT s'allument d'après les trames du moteur.
    #[test]
    fn library_fixtures_follow_dmx() {
        let show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        show_changed(&show);
        SIM.with_borrow_mut(|sim| {
            let mut dmx = Universes::new();
            dmx.insert(0, [255u8; 512]);
            dmx.insert(1, [255u8; 512]);
            let live: HashSet<u32> = [0, 1].into();
            for t in 0..5 {
                let ctx = Ctx { dmx: &dmx, live: &live, time: t as f64 * 0.5 };
                sim.lights.update(&sim.project.fixtures, &ctx);
            }
            for f in &sim.project.fixtures {
                let l = sim.lights.get(&f.id).expect("sortie");
                println!("{} {:?} {:?}", f.id, l.source, l.average());
                assert!(l.average().iter().any(|v| *v > 0.1), "{} éteint ({:?})", f.id, l.source);
            }
        });
    }
}
