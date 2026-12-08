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
//!
//! Comme dans ARKLIGHT : clic sur un projecteur pour le choisir (Ctrl : ajouter), glisser un
//! projecteur choisi pour le déplacer (au sol ; Maj : en hauteur), « Plan 2D » (plan de feu
//! d'`arklight-plot`, vu de dessus) ; l'image de la sortie vidéo est projetée sur un écran au
//! lointain.

use crate::AppWindow;
use crate::stage::{HAZE, place, rest_tilt};
use slint::ComponentHandle;
use arklight_core::Project;
use arklight_core::engine::{Ctx, Lights, Universes};
use arklight_live_protocol::lighting::ChannelKind;
use arklight_live_protocol::show::Show;
use arklight_live_protocol::{DmxFrame, FixtureView};
use arklight_render::glam::{Mat4, Vec3};
use arklight_render::models::standard;
use arklight_render::stage::scene_from_project;
use arklight_render::{Beam, Camera, FloorImage, Item, Light, LightKind, Material, Pick, Renderer, Scene, mesh};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Trames DMX reçues du moteur (écrites par le fil de la liaison).
pub static FRAMES: Mutex<Vec<DmxFrame>> = Mutex::new(Vec::new());
/// Vrai quand la page Simulateur est affichée : la liaison demande les trames au moteur.
pub static WATCH: AtomicBool = AtomicBool::new(false);

/// écran vidéo au lointain : largeur (m), bas, profondeur
const SCREEN_WIDTH: f32 = 8.0;
const SCREEN_BOTTOM: f32 = 1.2;
const SCREEN_Z: f32 = -2.9;
/// couleur de la sélection (émeraude)
const SELECT_COLOR: u32 = 0x10b981;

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
    /// projecteurs choisis (ids du show)
    selection: Vec<String>,
    /// appui en cours : (x, y, projecteur touché, Ctrl)
    press: Option<(f32, f32, Option<String>, bool)>,
    /// déplacement en cours
    drag: Option<Drag>,
    /// vue « Plan 2D » (plan de feu de dessus) au lieu de la 3D, et son cadrage
    plan: bool,
    plan_view: arklight_plot::View,
    plan_fitted: bool,
    plan_drawn: Instant,
    /// écran vidéo au lointain, et dernière image posée
    screen: bool,
    screen_seq: u64,
    /// affichage (réglages de la fenêtre, pas du show) : halo des sources, surbrillance
    bloom: bool,
    highlight: bool,
    /// outil Tourner (pan / tilt) au lieu de Déplacer ; aimant : pas de 10 cm et de 5°
    rotate: bool,
    snap: bool,
    /// faisceaux dans la brume (affichage)
    beams: bool,
    /// étiquettes : nom et ligne de patch (« Fix 3 · DMX 0.010–020 ») de chaque projecteur
    names: HashMap<String, (String, String)>,
    /// images rendues pendant la dernière seconde (i/s)
    frames: u32,
    fps_since: Instant,
    /// voir par la caméra (C) : caméra de la scène suivie et vue libre à retrouver
    look: Option<(String, Camera)>,
    /// image de fond du plan au sol de la vue 3D : (adresse, pixels, largeur, hauteur)
    floor_cache: Option<(String, std::sync::Arc<Vec<u8>>, u32, u32)>,
    /// vignette du plan ouvert (PNG en data URL), reprise de la vue 3D après chaque modification
    thumb: Option<String>,
    thumb_due: bool,
    thumb_at: Instant,
}

/// Déplacement de projecteurs : positions de départ, point saisi et plan de glissement.
struct Drag {
    start: Vec<(String, [f64; 3])>,
    /// rotations de départ (outil Tourner)
    rot: Vec<(String, [f64; 3])>,
    /// point saisi (monde) et position de la souris à l'appui
    grab: Vec3,
    x0: f32,
    y0: f32,
    /// mètres par point de l'écran à la distance du point saisi
    k: f32,
    /// glissement au sol, ou en hauteur (Maj)
    vertical: bool,
    moved: bool,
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
        selection: Vec::new(),
        press: None,
        drag: None,
        plan: false,
        plan_view: arklight_plot::View { cx: 0.0, cz: 0.0, s: 40.0, w: 800.0, h: 600.0 },
        plan_fitted: false,
        plan_drawn: Instant::now(),
        screen: true,
        screen_seq: 0,
        bloom: true,
        highlight: false,
        rotate: false,
        snap: false,
        beams: true,
        names: HashMap::new(),
        frames: 0,
        fps_since: Instant::now(),
        look: None,
        floor_cache: None,
        thumb: None,
        thumb_due: true,
        thumb_at: Instant::now(),
    });
}

/// Nouveau show (ou patch, scène changés) : projet ARKLIGHT de la scène et projecteurs du show.
pub fn show_changed(show: &Show) {
    let key = serde_json::to_string(&(&show.fixtures, &show.fixture_types, show.dmx.universe, &show.underlay, &show.stage_objects, &show.stage)).unwrap_or_default();
    SIM.with_borrow_mut(|sim| {
        if sim.show_key == key {
            return;
        }
        sim.show_key = key;
        let lib = arklight_core::library();
        let count = show.fixtures.len();
        sim.customs.clear();
        // projecteurs définis dans le show (lyres, matrices) : dessinés à part, d'après le patch
        for (i, f) in show.fixtures.iter().enumerate().filter(|(_, f)| lib.fixture(&f.fixture).is_none()) {
            let pos = place(f.position, f.depth, i, count);
            let def = show.fixture_types.iter().find(|d| f.fixture.strip_prefix("show:") == Some(d.id.as_str()));
            let kind = match def {
                Some(d) if d.has(ChannelKind::Pan) || d.has(ChannelKind::Tilt) => CustomKind::Moving,
                Some(d) if d.pixel_count() > 1 => CustomKind::Panel { cols: d.cols.max(1), rows: d.rows.max(1) },
                _ => CustomKind::Fixed,
            };
            sim.customs.push(Custom { id: f.id.clone(), position: Vec3::new(pos[0] as f32, pos[1] as f32, pos[2] as f32), kind, tilt: rest_tilt(pos[1]) });
        }
        // projecteurs de la bibliothèque, objets, ambiance, plan : la scène ARKLIGHT du show
        sim.project = crate::stage::project_of(show);
        sim.thumb_due = true;
        sim.names = show
            .fixtures
            .iter()
            .map(|f| {
                let mut sub = Vec::new();
                if let Some(n) = sim.project.fixtures.iter().find(|x| x.id == f.id).and_then(|x| x.settings.fixture_number) {
                    sub.push(format!("Fix {n}"));
                }
                let n = crate::lighting_view::footprint_of(show, f).max(1);
                let u = f.universe.unwrap_or(show.dmx.universe);
                sub.push(if n > 1 { format!("DMX {u}.{:03}–{:03}", f.address, f.address as usize + n - 1) } else { format!("DMX {u}.{:03}", f.address) });
                (f.id.clone(), (f.name.clone(), sub.join(" · ")))
            })
            .collect();
        sim.lights.clear();
        let (project, customs) = (&sim.project, &sim.customs);
        let keep: Vec<String> = sim.selection.iter().filter(|id| project.fixtures.iter().any(|f| &f.id == *id) || project.objects.iter().any(|o| &o.id == *id) || customs.iter().any(|c| &c.id == *id)).cloned().collect();
        sim.selection = keep;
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
    // trames DMX demandées au moteur : simulateur, ou moniteur DMX de la page Lumière
    WATCH.store(visible || (app.get_current_page() == "light" && app.get_dmx_view()), Ordering::Relaxed);
    crate::sim_midi::WATCH.store(app.get_current_page() == "simulator", Ordering::Relaxed);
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
        // nouvelle image de la sortie vidéo pour l'écran
        let seq = crate::monitors::PROGRAM_SEQ.load(Ordering::Relaxed);
        let screen_changed = sim.screen && seq != sim.screen_seq;
        if changed || sim.dirty || screen_changed {
            sim.screen_seq = seq;
            sim.scene = scene_from_project(&sim.project, &sim.lights);
            sim.scene.bloom = sim.bloom;
            sim.scene.highlight = sim.highlight;
            if !sim.beams {
                sim.scene.beams.clear();
            }
            // fond de scène centré (le cyclo d'ARKLIGHT est fait pour un plateau de tournage)
            let backdrop = Material { receive_shadow: true, double_sided: true, ..standard(0x2a2d33, 0.95, 0.0) };
            sim.scene.items.push(Item { mesh: mesh::plane(16.0, 8.0), transform: Mat4::from_translation(Vec3::new(0.0, 4.0, -3.0)), material: backdrop });
            add_customs(&mut sim.scene, &sim.customs, &sim.views);
            // projecteurs choisis : contour émeraude
            let outlines: Vec<Item> = sim.scene.picks.iter().filter(|p| sim.selection.contains(&p.id)).flat_map(|p| arklight_render::outline(p.lo, p.hi, SELECT_COLOR)).collect();
            sim.scene.items.extend(outlines);
            if sim.screen {
                sim.scene.floor_image = screen_image(seq);
            } else {
                sim.scene.floor_image = underlay_floor(&mut sim.floor_cache, &sim.project);
            }
            sim.dirty = true;
            app.window().request_redraw();
        }
    });
    if visible && app.get_current_page() == "simulator" {
        draw_plan(app);
        follow_lens(app);
        labels(app);
    }
}

/// Voir par la caméra (comme ARKLIGHT, touche C) : `id` donnée, sinon la caméra choisie, sinon la
/// première de la scène ; sans `id` et déjà en vue caméra : retour à la vue libre. Faux : aucune
/// caméra dans la scène.
pub fn look(app: &AppWindow, id: Option<&str>) -> bool {
    let found = SIM.with_borrow_mut(|sim| {
        if sim.look.is_some() && id.is_none() {
            if let Some((_, saved)) = sim.look.take() {
                sim.camera = saved;
            }
            sim.dirty = true;
            return true;
        }
        let target = match id {
            Some(id) => Some(id.to_owned()),
            None => sim.selection.iter().find(|s| sim.scene.lenses.iter().any(|l| &l.id == *s)).cloned().or_else(|| sim.scene.lenses.first().map(|l| l.id.clone())),
        };
        let Some(target) = target else { return false };
        sim.plan = false;
        let saved = sim.look.take().map_or(sim.camera, |l| l.1);
        sim.look = Some((target, saved));
        true
    });
    app.set_sim_plan(SIM.with_borrow(|sim| sim.plan));
    follow_lens(app);
    app.window().request_redraw();
    found
}

/// Vue caméra quittée (Échap, vue choisie, orbite) : la vue reste où elle est, sauf `restore`.
pub fn stop_look(app: &AppWindow, restore: bool) {
    SIM.with_borrow_mut(|sim| {
        if let Some((_, saved)) = sim.look.take() {
            if restore {
                sim.camera = saved;
            }
            sim.dirty = true;
        }
    });
    let v = slint::ComponentHandle::global::<crate::SimView>(app);
    if !v.get_look_label().is_empty() {
        v.set_look_label("".into());
    }
}

pub fn looking() -> bool {
    SIM.with_borrow(|sim| sim.look.is_some())
}

/// Ids des caméras de la scène.
pub fn camera_ids() -> Vec<String> {
    SIM.with_borrow(|sim| sim.scene.lenses.iter().map(|l| l.id.clone()).collect())
}

/// La vue suit l'objectif de la caméra regardée (ARKLIGHT `follow_lens`) : position, visée, champ
/// selon la focale et le capteur ; cadre 16/9 dans la vue.
fn follow_lens(app: &AppWindow) {
    let v = slint::ComponentHandle::global::<crate::SimView>(app);
    let (vw, vh) = (app.get_sim_width(), app.get_sim_height().max(1.0));
    let out = SIM.with_borrow_mut(|sim| {
        let (id, _) = sim.look.clone()?;
        let lens = sim.scene.lenses.iter().find(|l| l.id == id).cloned();
        let o = sim.project.objects.iter().find(|o| o.id == id).cloned();
        let (Some(lens), Some(o)) = (lens, o) else {
            if let Some((_, saved)) = sim.look.take() {
                sim.camera = saved;
                sim.dirty = true;
            }
            return Some(None);
        };
        let props = o.props.as_object().cloned().unwrap_or_default();
        let sensor = props.get("sensor").and_then(Value::as_str);
        // capteurs en millimètres (16/9)
        let (sw, sh) = match sensor {
            Some("ff") => (36.0f32, 20.25f32),
            Some("m43") => (17.3, 9.73),
            _ => (24.89, 14.0),
        };
        let focal = props.get("focal").and_then(Value::as_f64).unwrap_or(35.0).max(4.0) as f32;
        let (hfov, vfov) = (2.0 * (sw / (2.0 * focal)).atan(), 2.0 * (sh / (2.0 * focal)).atan());
        let aspect = sw / sh;
        let view = vw / vh;
        let wide = view >= aspect;
        let fov = if wide { vfov } else { 2.0 * ((hfov / 2.0).tan() / view).atan() };
        let f = lens.forward.normalize_or(Vec3::Z);
        let cam = Camera { target: lens.position + f, yaw: (-f.x).atan2(-f.z), pitch: (-f.y).clamp(-1.0, 1.0).asin(), distance: 1.0, fov: fov.to_degrees() };
        let c = &sim.camera;
        if (cam.target - c.target).length() > 1e-5 || (cam.fov - c.fov).abs() > 1e-4 || (cam.yaw - c.yaw).abs() > 1e-5 || (cam.pitch - c.pitch).abs() > 1e-5 || c.distance != 1.0 {
            sim.camera = cam;
            sim.dirty = true;
        }
        let name = match sensor {
            Some("ff") => crate::lang::tr("Plein format", "Full frame"),
            Some("m43") => "Micro 4/3",
            _ => "Super 35",
        };
        let label = format!("{} · {} mm · {name} — {}", o.name, focal.round(), crate::lang::tr("Échap pour sortir", "Esc to leave"));
        Some(Some((label, if wide { aspect / view } else { 1.0 }, if wide { 1.0 } else { view / aspect })))
    });
    match out {
        Some(Some((label, w, h))) => {
            if v.get_look_label() != label.as_str() {
                v.set_look_label(label.into());
            }
            v.set_look_w(w);
            v.set_look_h(h);
            app.window().request_redraw();
        }
        Some(None) => v.set_look_label("".into()),
        None => {
            if !v.get_look_label().is_empty() {
                v.set_look_label("".into());
            }
        }
    }
}

/// Étiquettes des projecteurs (comme ARKLIGHT) : nom, numéro et adresse au-dessus de chacun, à
/// leur place dans la vue 3D.
fn labels(app: &AppWindow) {
    use slint::Model;
    let v = slint::ComponentHandle::global::<crate::SimView>(app);
    let (w, h) = (app.get_sim_width(), app.get_sim_height());
    let on = (v.get_show_labels() || v.get_show_patch()) && w >= 2.0 && h >= 2.0;
    let list: Vec<crate::SimLabel> = if !on {
        Vec::new()
    } else {
        SIM.with_borrow(|sim| {
            if sim.plan {
                return Vec::new();
            }
            let vp = sim.camera.view_proj(w / h);
            sim.scene
                .picks
                .iter()
                .filter(|p| !p.object)
                .filter_map(|p| {
                    let (name, sub) = sim.names.get(&p.id)?;
                    let top = Vec3::new((p.lo.x + p.hi.x) / 2.0, p.hi.y + 0.05, (p.lo.z + p.hi.z) / 2.0);
                    let c = vp * top.extend(1.0);
                    if c.w <= 0.01 {
                        return None;
                    }
                    let (x, y) = ((c.x / c.w * 0.5 + 0.5) * w, (0.5 - c.y / c.w * 0.5) * h);
                    if !(0.0..=w).contains(&x) || !(0.0..=h).contains(&y) {
                        return None;
                    }
                    Some(crate::SimLabel { x, y, name: name.as_str().into(), sub: sub.as_str().into(), selected: sim.selection.contains(&p.id) })
                })
                .collect()
        })
    };
    let model = v.get_labels();
    let same = model.row_count() == list.len() && list.iter().enumerate().all(|(i, l)| model.row_data(i).is_some_and(|m| m == *l));
    if !same {
        v.set_labels(slint::ModelRc::new(slint::VecModel::from(list)));
    }
}

/// Plein écran de la vue (F11 ; Échap en sort) : fenêtre en plein écran, barres masquées.
pub fn set_full(app: &AppWindow, on: bool) {
    app.window().set_fullscreen(on);
    app.set_sim_full(on);
    SIM.with_borrow_mut(|sim| sim.dirty = true);
}

/// Image de fond du plan au sol de la vue 3D (« Afficher au sol dans la vue 3D », ARKLIGHT
/// `floor_image`) : décodée une fois (2048 pixels de large au plus), placée et tournée comme sur le plan.
fn underlay_floor(cache: &mut Option<(String, std::sync::Arc<Vec<u8>>, u32, u32)>, project: &Project) -> Option<FloorImage> {
    let u = project.extra.get("plot")?.get("underlay")?;
    if u.get("floor3d").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let url = u.get("url")?.as_str()?.to_owned();
    let num = |k: &str, d: f64| u.get(k).and_then(Value::as_f64).unwrap_or(d);
    let aspect = num("aspect", 1.0).max(0.01);
    if cache.as_ref().map(|c| c.0.as_str()) != Some(url.as_str()) {
        let w: u32 = 2048;
        let h = ((w as f64 / aspect).round() as u32).clamp(1, 2048);
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{w}" height="{h}"><image width="{w}" height="{h}" preserveAspectRatio="none" xlink:href="{url}"/></svg>"#);
        let rgba = arklight_plot::rasterize(&svg, w, h);
        if rgba.len() != (w * h * 4) as usize {
            return None;
        }
        *cache = Some((url.clone(), std::sync::Arc::new(rgba), w, h));
    }
    let (_, rgba, w, h) = cache.as_ref()?;
    let (cx, cz, width) = (num("x", 0.0) as f32, num("z", 0.0) as f32, num("width", 20.0) as f32);
    let height = width / aspect as f32;
    let r = (num("rotation", 0.0) as f32).to_radians();
    let at = |u: f32, v: f32| Vec3::new(cx + u * r.cos() + v * r.sin(), 0.004, cz + u * r.sin() - v * r.cos());
    let (hw, hh) = (width / 2.0, height / 2.0);
    Some(FloorImage { key: format!("fond-{}-{}", url.len(), url.get(url.len().saturating_sub(32)..).unwrap_or("")), rgba: rgba.clone(), width: *w, height: *h, corners: [at(-hw, hh), at(hw, hh), at(hw, -hh), at(-hw, -hh)], opacity: num("opacity", 0.8) as f32 })
}

/// Écran vidéo au lointain : la dernière image de la sortie (avant mapping), en 16:9 ou aux
/// proportions de l'image.
fn screen_image(seq: u64) -> Option<FloorImage> {
    let (rgba, w, h) = crate::monitors::PROGRAM.lock().ok().and_then(|p| p.clone())?;
    if w == 0 || h == 0 || rgba.len() != (w * h * 4) as usize {
        return None;
    }
    let height = SCREEN_WIDTH * h as f32 / w as f32;
    let (l, r, b, t) = (-SCREEN_WIDTH / 2.0, SCREEN_WIDTH / 2.0, SCREEN_BOTTOM, SCREEN_BOTTOM + height);
    Some(FloorImage {
        key: format!("sortie-{seq}"),
        rgba,
        width: w,
        height: h,
        corners: [Vec3::new(l, t, SCREEN_Z), Vec3::new(r, t, SCREEN_Z), Vec3::new(r, b, SCREEN_Z), Vec3::new(l, b, SCREEN_Z)],
        opacity: 1.0,
    })
}

/// Position actuelle d'un projecteur dans la scène.
fn world_of(sim: &Sim, id: &str) -> Option<[f64; 3]> {
    sim.project
        .fixtures
        .iter()
        .find(|f| f.id == id)
        .map(|f| f.position)
        .or_else(|| sim.customs.iter().find(|c| c.id == id).map(|c| [c.position.x as f64, c.position.y as f64, c.position.z as f64]))
        .or_else(|| sim.project.objects.iter().find(|o| o.id == id).map(|o| o.position))
}

fn is_object(sim: &Sim, id: &str) -> bool {
    sim.project.objects.iter().any(|o| o.id == id)
}

fn set_world(sim: &mut Sim, id: &str, p: [f64; 3]) {
    if let Some(f) = sim.project.fixtures.iter_mut().find(|f| f.id == id) {
        f.position = p;
    }
    if let Some(c) = sim.customs.iter_mut().find(|c| c.id == id) {
        c.position = Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
        c.tilt = rest_tilt(p[1]);
    }
    if let Some(o) = sim.project.objects.iter_mut().find(|o| o.id == id) {
        o.position = p;
    }
}

/// Projecteur sous la souris : 3D (rayon et pièces du modèle) ou plan (le plus proche, à 60 cm).
fn hit(sim: &Sim, x: f32, y: f32, w: f32, h: f32) -> Option<(String, Vec3)> {
    if sim.plan {
        let [wx, wz] = to_plan_world(&sim.plan_view, x, y);
        let all = sim
            .project
            .fixtures
            .iter()
            .map(|f| (f.id.clone(), f.position))
            .chain(sim.customs.iter().map(|c| (c.id.clone(), [c.position.x as f64, c.position.y as f64, c.position.z as f64])))
            .chain(sim.project.objects.iter().map(|o| (o.id.clone(), o.position)));
        return all
            .map(|(id, p)| (id, p, (p[0] - wx).hypot(p[2] - wz)))
            .filter(|(_, _, d)| *d < 0.6)
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(id, p, _)| (id, Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32)));
    }
    let (origin, dir) = sim.camera.ray(x, y, w, h);
    arklight_render::pick(&sim.scene, origin, dir).map(|(p, t)| (p.id.clone(), origin + dir * t))
}

/// Déplacement (monde) pour la souris en (x, y) : plan 2D exact ; en 3D, à l'échelle du point
/// saisi, le long du sol (haut de l'écran : vers le lointain) ou en hauteur (Maj).
fn drag_delta(sim: &Sim, d: &Drag, x: f32, y: f32) -> Vec3 {
    if sim.plan {
        let [wx, wz] = to_plan_world(&sim.plan_view, x, y);
        return Vec3::new(wx as f32 - d.grab.x, 0.0, wz as f32 - d.grab.z);
    }
    let (dx, dy) = ((x - d.x0) * d.k, (y - d.y0) * d.k);
    let forward = (sim.camera.target - sim.camera.eye()).normalize_or(Vec3::NEG_Z);
    let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
    if d.vertical {
        right * dx + Vec3::Y * -dy
    } else {
        let ahead = Vec3::new(forward.x, 0.0, forward.z).normalize_or(Vec3::NEG_Z);
        right * dx + ahead * -dy
    }
}

fn to_plan_world(v: &arklight_plot::View, x: f32, y: f32) -> [f64; 2] {
    [v.cx + (x as f64 - v.w / 2.0) / v.s, v.cz + (y as f64 - v.h / 2.0) / v.s]
}

fn view_size(app: &AppWindow) -> (f32, f32) {
    (app.get_sim_width(), app.get_sim_height())
}

/// Appui sur la vue : vrai si un projecteur choisi est saisi (il sera déplacé), sinon la souris
/// fait tourner (ou décale, en plan) la vue.
pub fn press(app: &AppWindow, x: f32, y: f32, ctrl: bool, shift: bool) -> bool {
    let (w, h) = view_size(app);
    SIM.with_borrow_mut(|sim| {
        let found = hit(sim, x, y, w, h);
        sim.press = Some((x, y, found.as_ref().map(|f| f.0.clone()), ctrl));
        match found {
            Some((id, point)) if !ctrl && sim.selection.contains(&id) => {
                let start = sim.selection.iter().filter_map(|s| world_of(sim, s).map(|p| (s.clone(), p))).collect();
                let vertical = shift && !sim.plan;
                let k = 2.0 * (point - sim.camera.eye()).length() * (sim.camera.fov.to_radians() / 2.0).tan() / h.max(1.0);
                let rot = sim
                    .selection
                    .iter()
                    .filter_map(|s| sim.project.fixtures.iter().find(|f| &f.id == s).map(|f| f.rotation).or_else(|| sim.project.objects.iter().find(|o| &o.id == s).map(|o| o.rotation)).map(|r| (s.clone(), r)))
                    .collect();
                sim.drag = Some(Drag { start, rot, grab: point, x0: x, y0: y, k, vertical, moved: false });
                true
            }
            _ => false,
        }
    })
}

/// Glisser un projecteur saisi.
pub fn drag_to(app: &AppWindow, x: f32, y: f32) {
    SIM.with_borrow_mut(|sim| {
        let Some(d) = sim.drag.take() else { return };
        if sim.rotate && !sim.plan {
            // Tourner : la souris de côté fait le pan (Y), de haut en bas le tilt (X)
            let step = 5f64.to_radians();
            for (id, r) in &d.rot {
                let mut yaw = r[1] - (x - d.x0) as f64 * 0.01;
                let mut tilt = r[0] + (y - d.y0) as f64 * 0.01;
                if sim.snap {
                    yaw = (yaw / step).round() * step;
                    tilt = (tilt / step).round() * step;
                }
                if let Some(f) = sim.project.fixtures.iter_mut().find(|f| &f.id == id) {
                    f.rotation = [tilt, yaw, r[2]];
                } else if let Some(o) = sim.project.objects.iter_mut().find(|o| &o.id == id) {
                    o.rotation = [r[0], yaw, r[2]];
                }
            }
        } else {
            let delta = drag_delta(sim, &d, x, y);
            let snap = sim.snap;
            for (id, s) in &d.start {
                // un objet reste au sol (Maj : en hauteur, jusqu'à 10 m), un projecteur au-dessus de 20 cm
                let low = if is_object(sim, id) { 0.0 } else { 0.2 };
                let mut to = [s[0] + delta.x as f64, (s[1] + delta.y as f64).clamp(low, 12.0), (s[2] + delta.z as f64).clamp(-20.0, 20.0)];
                if snap {
                    to = to.map(|v| (v * 10.0).round() / 10.0);
                }
                set_world(sim, id, to);
            }
        }
        sim.dirty = true;
        sim.drag = Some(Drag { moved: true, ..d });
    });
    app.window().request_redraw();
}

/// Relâché : un clic sans glisser choisit (Ctrl : ajoute / retire) ; un déplacement est écrit
/// dans le show (position du plan et profondeur).
pub fn release(app: &AppWindow, link: &crate::engine_link::EngineLink, x: f32, y: f32) {
    let mut rotated: Vec<String> = Vec::new();
    let moved: Vec<(String, [f64; 3])> = SIM.with_borrow_mut(|sim| {
        let drag = sim.drag.take();
        if let Some(d) = drag.filter(|d| d.moved) {
            sim.press = None;
            if sim.rotate && !sim.plan {
                rotated = d.rot.iter().map(|(id, _)| id.clone()).collect();
                return Vec::new();
            }
            return d.start.iter().filter_map(|(id, _)| world_of(sim, id).map(|p| (id.clone(), p))).collect();
        }
        if let Some((px, py, hit, ctrl)) = sim.press.take()
            && (x - px).hypot(y - py) <= 4.0
        {
            match (hit, ctrl) {
                (Some(id), true) => {
                    if let Some(i) = sim.selection.iter().position(|s| *s == id) {
                        sim.selection.remove(i);
                    } else {
                        sim.selection.push(id);
                    }
                }
                (Some(id), false) => sim.selection = vec![id],
                (None, false) => sim.selection.clear(),
                (None, true) => {}
            }
            sim.dirty = true;
        }
        Vec::new()
    });
    if !moved.is_empty() {
        use arklight_core::document::{Changes, Edit};
        let (in_stage, customs): (Vec<_>, Vec<_>) = SIM.with_borrow(|sim| moved.iter().cloned().partition(|(id, _)| sim.project.fixtures.iter().any(|f| &f.id == id) || is_object(sim, id)));
        if !in_stage.is_empty() {
            let objects: Vec<String> = SIM.with_borrow(|sim| sim.project.objects.iter().map(|o| o.id.clone()).collect());
            crate::stage::edit(app, link, |doc| {
                let edits = in_stage
                    .iter()
                    .map(|(id, p)| {
                        let p = p.map(|v| (v * 100.0).round() / 100.0);
                        if objects.contains(id) {
                            Edit::UpdateObject { id: id.clone(), changes: Changes::moved(p, None) }
                        } else {
                            Edit::UpdateFixture { id: id.clone(), changes: Changes::moved(p, None) }
                        }
                    })
                    .collect();
                doc.apply(Edit::Batch(edits));
            });
        }
        if !customs.is_empty() {
            crate::show_view::edit_pub(app, link, |show| {
                for (id, p) in &customs {
                    if let Some(f) = show.fixtures.iter_mut().find(|f| &f.id == id) {
                        let (position, depth) = crate::stage::unplace(*p);
                        f.position = Some(position);
                        f.depth = Some(depth);
                    }
                }
            });
        }
    }
    if !rotated.is_empty() {
        use arklight_core::document::{Changes, Edit};
        let edits: Vec<Edit> = SIM.with_borrow(|sim| {
            rotated
                .iter()
                .filter_map(|id| {
                    let r3 = |r: [f64; 3]| r.map(|v| (v * 1000.0).round() / 1000.0);
                    if let Some(f) = sim.project.fixtures.iter().find(|f| &f.id == id) {
                        Some(Edit::UpdateFixture { id: id.clone(), changes: Changes { rotation: Some(r3(f.rotation)), ..Changes::default() } })
                    } else {
                        sim.project.objects.iter().find(|o| &o.id == id).map(|o| Edit::UpdateObject { id: id.clone(), changes: Changes { rotation: Some(r3(o.rotation)), ..Changes::default() } })
                    }
                })
                .collect()
        });
        if !edits.is_empty() {
            crate::stage::edit(app, link, |doc| doc.apply(Edit::Batch(edits)));
        }
    }
    selection_text(app);
    app.window().request_redraw();
}

/// Outil (« rotate » : Tourner, sinon Déplacer) et aimant.
pub fn set_tool(rotate: bool, snap: bool) {
    SIM.with_borrow_mut(|sim| {
        sim.rotate = rotate;
        sim.snap = snap;
    });
}

/// Objets proposés dans « + Objet » (identifiants de la bibliothèque d'objets d'ARKLIGHT).
pub const OBJECT_KINDS: [&str; 18] = [
    "riser", "stairs", "column", "drape", "wall-flat", "flightcase", "crate", "mic-stand", "guitar", "piano", "bar-stool", "chair", "tv", "plant", "person-man", "person-woman", "barrier", "traffic-cone",
];

/// Objets de scène : « add:<modèle> » (posé au centre, 1 m vers le public), « rotate » (90° les
/// objets choisis), « delete » (les objets choisis).
pub fn objects(app: &AppWindow, link: &crate::engine_link::EngineLink, what: &str) {
    use arklight_core::document::{Changes, Edit};
    let chosen: Vec<(String, [f64; 3])> = SIM.with_borrow(|sim| sim.project.objects.iter().filter(|o| sim.selection.contains(&o.id)).map(|o| (o.id.clone(), o.rotation)).collect());
    if let Some(kind) = what.strip_prefix("add:") {
        let Some(t) = arklight_core::library().prop(kind) else { return };
        let n = SIM.with_borrow(|sim| sim.project.objects.iter().filter(|o| o.type_id == kind).count()) + 1;
        let name = format!("{} {n}", t.name);
        let added = crate::stage::edit(app, link, |doc| doc.apply(Edit::AddObject { type_id: kind.to_string(), position: [0.0, 0.0, 1.0], rotation: [0.0; 3], name: Some(name), props: serde_json::Map::new() })).flatten();
        if let Some(id) = added {
            SIM.with_borrow_mut(|sim| sim.selection = vec![id]);
        }
    } else if !chosen.is_empty() {
        crate::stage::edit(app, link, |doc| {
            let edits = match what {
                "rotate" => chosen.iter().map(|(id, r)| Edit::UpdateObject { id: id.clone(), changes: Changes { rotation: Some([r[0], (r[1] + std::f64::consts::FRAC_PI_2).rem_euclid(std::f64::consts::TAU), r[2]]), ..Changes::default() } }).collect(),
                "delete" => chosen.iter().map(|(id, _)| Edit::RemoveObject(id.clone())).collect(),
                _ => Vec::new(),
            };
            doc.apply(Edit::Batch(edits));
        });
    }
    selection_text(app);
    app.window().request_redraw();
}

/// Libellés des objets proposés (même ordre que `OBJECT_KINDS`).
pub fn object_labels() -> Vec<slint::SharedString> {
    OBJECT_KINDS.iter().map(|k| arklight_core::library().prop(k).map(|t| t.name.clone()).unwrap_or_else(|| k.to_string()).into()).collect()
}

/// Projecteurs et objets choisis (ids du show et de la scène).
pub fn selection() -> Vec<String> {
    SIM.with_borrow(|sim| sim.selection.clone())
}

/// Choisit ces projecteurs / objets (liste Scène, groupes, éléments ajoutés).
pub fn select(app: &AppWindow, ids: Vec<String>) {
    SIM.with_borrow_mut(|sim| {
        sim.selection = ids;
        sim.dirty = true;
    });
    selection_text(app);
    app.window().request_redraw();
}

/// Couleur actuelle de chaque projecteur (linéaire, niveau compris) : pastilles de la liste Scène.
pub fn colors() -> Vec<(String, [f64; 3])> {
    SIM.with_borrow(|sim| {
        let mut out: Vec<(String, [f64; 3])> = sim.project.fixtures.iter().map(|f| (f.id.clone(), sim.lights.get(&f.id).map_or([0.0; 3], |l| l.average()))).collect();
        out.extend(sim.customs.iter().map(|c| {
            let v = sim.views.iter().find(|v| v.id == c.id);
            (c.id.clone(), v.map_or([0.0; 3], |v| v.color.map(|x| x * v.level)))
        }));
        out
    })
}

/// Objets de la scène (liste Scène).
pub fn objects_of_stage() -> Vec<arklight_core::project::SceneObject> {
    SIM.with_borrow(|sim| sim.project.objects.clone())
}

/// Projecteurs de la scène et objets parmi ces identifiants.
pub fn stage_items(ids: &[String]) -> (Vec<arklight_core::Fixture>, Vec<arklight_core::project::SceneObject>) {
    SIM.with_borrow(|sim| {
        (
            sim.project.fixtures.iter().filter(|f| ids.contains(&f.id)).cloned().collect(),
            sim.project.objects.iter().filter(|o| ids.contains(&o.id)).cloned().collect(),
        )
    })
}

/// Identifiants des projecteurs et objets de la scène (pour retrouver ceux qu'une modification crée).
pub fn stage_ids() -> Vec<String> {
    SIM.with_borrow(|sim| sim.project.fixtures.iter().map(|f| f.id.clone()).chain(sim.project.objects.iter().map(|o| o.id.clone())).collect())
}

/// Identifiants apparus depuis `before` (la scène est relue du show modifié).
pub fn stage_ids_after(before: &[String]) -> Vec<String> {
    if let Some(show) = crate::show_view::current() {
        show_changed(&show);
    }
    stage_ids().into_iter().filter(|id| !before.contains(id)).collect()
}

/// Point du sol sous la souris (vue 3D, coordonnées de la vue), pour un élément glissé de la
/// bibliothèque ; aucun en plan 2D, hors de la vue ou au-dessus de l'horizon.
pub fn floor_point(app: &AppWindow, x: f32, y: f32) -> Option<[f64; 3]> {
    let (w, h) = view_size(app);
    if x < 0.0 || y < 0.0 || x > w || y > h {
        return None;
    }
    SIM.with_borrow(|sim| {
        if sim.plan {
            let p = to_plan_world(&sim.plan_view, x, y);
            return Some([p[0].clamp(-30.0, 30.0), 0.0, p[1].clamp(-30.0, 30.0)]);
        }
        let (origin, dir) = sim.camera.ray(x, y, w, h);
        if dir.y >= -1e-4 {
            return None;
        }
        let p = origin + dir * (-origin.y / dir.y);
        let r = |v: f32| ((v.clamp(-30.0, 30.0) as f64) * 100.0).round() / 100.0;
        Some([r(p.x), 0.0, r(p.z)])
    })
}

/// Angles d'Euler (XYZ) qui tournent un projecteur placé en `from` vers `to` (faisceau selon +Z),
/// comme `actions::look_at` d'ARKLIGHT.
pub fn look_at(from: [f64; 3], to: Vec3) -> [f64; 3] {
    let r3 = |v: f64| (v * 1000.0).round() / 1000.0;
    let up = [0.0, 1.0, 0.0];
    let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let norm = |a: [f64; 3]| {
        let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        if l > 0.0 { [a[0] / l, a[1] / l, a[2] / l] } else { a }
    };
    let len2 = |a: [f64; 3]| a[0] * a[0] + a[1] * a[1] + a[2] * a[2];
    let mut z = [to.x as f64 - from[0], to.y as f64 - from[1], to.z as f64 - from[2]];
    if len2(z) == 0.0 {
        z[2] = 1.0;
    }
    z = norm(z);
    let mut x = cross(up, z);
    if len2(x) == 0.0 {
        z[2] += 0.0001;
        z = norm(z);
        x = cross(up, z);
    }
    let x = norm(x);
    let y = cross(z, x);
    let (m11, m12, m13) = (x[0], y[0], z[0]);
    let (m22, m23) = (y[1], z[1]);
    let (m32, m33) = (y[2], z[2]);
    let ry = m13.clamp(-1.0, 1.0).asin();
    let (rx, rz) = if m13.abs() < 0.9999999 { ((-m23).atan2(m33), (-m12).atan2(m11)) } else { (m32.atan2(m22), 0.0) };
    [r3(rx), r3(ry), r3(rz)]
}

/// « Viser » : les projecteurs choisis tournés vers le premier personnage de la scène, sinon le
/// milieu de la scène (à hauteur d'homme).
pub fn aim_edit() -> Option<arklight_core::document::Edit> {
    use arklight_core::document::{Changes, Edit};
    SIM.with_borrow(|sim| {
        let point = sim.scene.aims.iter().find(|a| a.person).or(sim.scene.aims.first()).map_or(Vec3::new(0.0, 1.6, 0.5), |a| a.point);
        let items: Vec<(String, Changes)> = sim
            .project
            .fixtures
            .iter()
            .filter(|f| sim.selection.contains(&f.id))
            .map(|f| (f.id.clone(), Changes { rotation: Some(look_at(f.position, point)), ..Changes::default() }))
            .collect();
        (!items.is_empty()).then_some(Edit::UpdateFixtures(items))
    })
}

/// « Poser au sol » : le bas de chaque élément choisi sur le sol (`drop_to_floor` d'ARKLIGHT).
pub fn drop_edit() -> Option<arklight_core::document::Edit> {
    use arklight_core::document::{Changes, Edit};
    SIM.with_borrow(|sim| {
        let mut edits = Vec::new();
        for id in &sim.selection {
            if let Some(f) = sim.project.fixtures.iter().find(|f| &f.id == id) {
                let Some(pick) = sim.scene.picks.iter().find(|p| p.id == *id) else { continue };
                let y = ((f.position[1] - pick.lo.y as f64) * 1000.0).round() / 1000.0;
                edits.push(Edit::UpdateFixture { id: id.clone(), changes: Changes::moved([f.position[0], y, f.position[2]], None) });
            } else if let Some(o) = sim.project.objects.iter().find(|o| &o.id == id) {
                edits.push(Edit::UpdateObject { id: id.clone(), changes: Changes::moved([o.position[0], 0.0, o.position[2]], None) });
            }
        }
        (!edits.is_empty()).then_some(Edit::Batch(edits))
    })
}

/// « Cadrer » : la vue 3D centrée sur la sélection (la caméra garde son orientation).
pub fn frame_selection() -> bool {
    SIM.with_borrow_mut(|sim| {
        let picks: Vec<_> = sim.scene.picks.iter().filter(|p| sim.selection.contains(&p.id)).collect();
        let Some(first) = picks.first() else { return false };
        let (mut lo, mut hi) = (first.lo, first.hi);
        for p in &picks {
            lo = lo.min(p.lo);
            hi = hi.max(p.hi);
        }
        let size = (hi - lo).length().max(0.5);
        sim.camera.target = (lo + hi) / 2.0;
        sim.camera.distance = size * 1.8 + 0.6;
        sim.dirty = true;
        true
    })
}

/// Affichage : « bloom » (halo des sources), « highlight » (surbrillance des projecteurs).
pub fn set_display(key: &str, on: bool) {
    SIM.with_borrow_mut(|sim| {
        match key {
            "bloom" => sim.bloom = on,
            "highlight" => sim.highlight = on,
            "beams" => sim.beams = on,
            _ => return,
        }
        sim.dirty = true;
    });
}

/// (halo, surbrillance, faisceaux)
pub fn display() -> (bool, bool, bool) {
    SIM.with_borrow(|sim| (sim.bloom, sim.highlight, sim.beams))
}

/// Images rendues par seconde (compteur de la barre d'état du simulateur).
pub fn fps() -> Option<u32> {
    SIM.with_borrow_mut(|sim| {
        let dt = sim.fps_since.elapsed().as_secs_f32();
        if dt < 1.0 {
            return None;
        }
        let n = (sim.frames as f32 / dt).round() as u32;
        sim.frames = 0;
        sim.fps_since = Instant::now();
        Some(n)
    })
}

/// Le projet ARKLIGHT de la scène, tel que le simulateur le montre.
pub fn project() -> Project {
    SIM.with_borrow(|sim| sim.project.clone())
}

/// État calculé d'un projecteur de la bibliothèque (entrée active, signal, lampe).
pub fn runtime(id: &str) -> Option<arklight_core::engine::Runtime> {
    SIM.with_borrow(|sim| sim.lights.runtime(id).cloned())
}

/// Dernière trame envoyée par le moteur dans cet univers.
pub fn dmx_frame(universe: u16) -> Option<[u8; 512]> {
    FRAMES.lock().ok().and_then(|g| g.iter().find(|f| f.universe == universe).map(|f| f.bytes()))
}

/// Univers dont le moteur envoie des trames.
pub fn live_universes() -> Vec<u32> {
    FRAMES.lock().map(|g| g.iter().map(|f| f.universe as u32).collect()).unwrap_or_default()
}

/// Texte de la sélection (barre de la page).
fn selection_text(app: &AppWindow) {
    let text = SIM.with_borrow(|sim| {
        let names: Vec<String> = sim
            .selection
            .iter()
            .map(|id| {
                sim.project
                    .fixtures
                    .iter()
                    .find(|f| &f.id == id)
                    .map(|f| f.name.clone())
                    .or_else(|| sim.project.objects.iter().find(|o| &o.id == id).map(|o| o.name.clone()))
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| id.clone())
            })
            .collect();
        names.join(", ")
    });
    app.set_sim_selection(text.into());
}

/// Vue 3D ou plan 2D ; écran vidéo affiché ou non.
pub fn set_plan(app: &AppWindow, on: bool) {
    if on {
        stop_look(app, true);
    }
    SIM.with_borrow_mut(|sim| {
        sim.plan = on;
        sim.dirty = true;
    });
    app.set_sim_plan(on);
    app.window().request_redraw();
}

pub fn set_screen(app: &AppWindow, on: bool) {
    SIM.with_borrow_mut(|sim| {
        sim.screen = on;
        sim.dirty = true;
    });
    app.set_sim_screen(on);
}

/// Plan 2D : le plan de feu d'`arklight-plot` (vu de dessus, faisceaux teintés), redessiné 5 fois
/// par seconde au plus ; les projecteurs définis dans le show y sont des ronds.
fn draw_plan(app: &AppWindow) {
    let scale = app.window().scale_factor();
    let (w, h) = view_size(app);
    let image = SIM.with_borrow_mut(|sim| {
        if !sim.plan || (sim.plan_drawn.elapsed().as_millis() < 200 && !sim.dirty) || w < 2.0 || h < 2.0 {
            return None;
        }
        sim.plan_view.w = w as f64;
        sim.plan_view.h = h as f64;
        if !sim.plan_fitted {
            sim.plan_view = arklight_plot::compute_fit(&sim.project, w as f64, h as f64);
            if sim.project.fixtures.is_empty() {
                sim.plan_view = arklight_plot::View { cx: 0.0, cz: 0.0, s: (w as f64 / 14.0).max(4.0), w: w as f64, h: h as f64 };
            }
            sim.plan_fitted = true;
        }
        // l'éditeur du plan d'ARKLIGHT : affichage, sélection, poignées, tracé en cours
        let decor = crate::plan2d::decor(&sim.project, sim.plan_view, &sim.selection);
        let live = Live(&sim.lights);
        let opts = arklight_plot::RenderOptions {
            theme: arklight_plot::ThemeName::Screen,
            options: decor.options,
            sel: decor.sel,
            preview: decor.preview,
            handles: decor.handles,
            viewport: Some(&live),
            tr: Some(&crate::plan2d::translate),
            underlay_href: None,
        };
        let mut body = arklight_plot::render_plot(&sim.project, &sim.plan_view, &opts);
        if let Some(m) = decor.marquee {
            body.push_str(&m);
        }
        // projecteurs du show (lyres, matrices) : un rond et leur nom
        let v = sim.plan_view;
        for c in &sim.customs {
            let (px, py) = ((c.position.x as f64 - v.cx) * v.s + v.w / 2.0, (c.position.z as f64 - v.cz) * v.s + v.h / 2.0);
            let chosen = sim.selection.contains(&c.id);
            let stroke = if chosen { "#10b981" } else { "#9aa3ad" };
            body.push_str(&format!(r##"<circle cx="{px:.1}" cy="{py:.1}" r="{:.1}" fill="#2b3038" stroke="{stroke}" stroke-width="2"/><text x="{px:.1}" y="{:.1}" fill="#c9ced6" font-size="11" text-anchor="middle">{}</text>"##, (0.15 * v.s).max(5.0), py + (0.15 * v.s).max(5.0) + 12.0, xml_escape(&c.id)));
        }
        sim.plan_drawn = Instant::now();
        let svg = arklight_plot::svg_document(&body, w as f64, h as f64);
        let (pw, ph) = ((w * scale).round().max(1.0) as u32, (h * scale).round().max(1.0) as u32);
        let rgba = arklight_plot::rasterize(&svg, pw, ph);
        (rgba.len() == (pw * ph * 4) as usize).then(|| slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&rgba, pw, ph)))
    });
    if let Some(image) = image {
        app.set_sim_view(image);
    }
}

/// Exports du plan de feu, ceux d'ARKLIGHT (`arklight-plot`) : plan en PDF, PNG ou SVG, liste
/// du matériel et patch DMX (CSV), scène MVR (GrandMA, Vectorworks, Capture…). Message pour la
/// barre d'état, ou rien si l'enregistrement est annulé.
pub fn export(what: &str) -> Option<String> {
    let options = crate::plan2d::options();
    // fichier préparé pendant la lecture de la scène ; la fenêtre d'enregistrement vient après
    let made: Result<(String, &str, &str, Vec<u8>), Option<String>> = SIM.with_borrow(|sim| {
        let (project, live) = (&sim.project, Live(&sim.lights));
        let base = arklight_plot::slug(project);
        let opts = || arklight_plot::PlotSvgOptions { options: options.clone(), date: arklight_plot::Stamp::now_utc().date(), viewport: Some(&live), tr: Some(&crate::plan2d::translate), ..Default::default() };
        Ok(match what {
            "svg" => (format!("{base}-plan.svg"), "SVG", "svg", arklight_plot::plot_svg(project, &opts()).into_bytes()),
            "png" => (format!("{base}-plan.png"), "PNG", "png", arklight_plot::svg_to_png(&arklight_plot::plot_svg(project, &opts()), 3508, 2480).ok_or(None)?),
            "pdf" => (format!("{base}-plan.pdf"), "PDF", "pdf", arklight_plot::plot_pdf(project, &opts())),
            "equipment" => {
                let list = arklight_plot::build_equipment_list(project, Some(&live));
                (format!("{base}-materiel.csv"), "CSV", "csv", arklight_plot::equipment_csv(&list, Some(&crate::plan2d::translate)).into_bytes())
            }
            "patch" => (format!("{base}-patch.csv"), "CSV", "csv", arklight_plot::patch_csv(&arklight_plot::build_patch(project), Some(&crate::plan2d::translate)).into_bytes()),
            "mvr" => {
                let mvr = arklight_plot::build_mvr(project, &arklight_plot::MvrOptions { provider: "ArkLight".into(), provider_version: env!("CARGO_PKG_VERSION").into(), ..Default::default() });
                if mvr.fixtures == 0 {
                    return Err(Some("MVR : aucun projecteur de la bibliothèque à exporter".into()));
                }
                (format!("{base}.mvr"), "MVR", "mvr", mvr.bytes)
            }
            _ => return Err(None),
        })
    });
    let (name, filter, ext, bytes) = match made {
        Ok(m) => m,
        Err(msg) => return msg,
    };
    let path = rfd::FileDialog::new().set_title("Exporter").add_filter(filter, &[ext]).set_file_name(name).save_file()?;
    Some(match std::fs::write(&path, bytes) {
        Ok(()) => format!("Exporté : {}", path.display()),
        Err(e) => format!("Échec de l'export : {e}"),
    })
}

/// Sortie des projecteurs (teinte des faisceaux sur le plan, liste du matériel).
struct Live<'a>(&'a Lights);

impl arklight_plot::Viewport for Live<'_> {
    fn output(&self, id: &str) -> Option<Vec<f64>> {
        self.0.get(id).map(|l| l.pixels.clone())
    }
}

/// Plan 2D : la scène, la vue et la sélection, pour l'éditeur du plan (`plan2d`) ; la vue est
/// redessinée ensuite.
pub(crate) fn with_plan<R>(f: impl FnOnce(&mut Project, &mut arklight_plot::View, &mut Vec<String>) -> R) -> R {
    SIM.with_borrow_mut(|sim| {
        let Sim { project, plan_view, selection, .. } = sim;
        let r = f(project, plan_view, selection);
        sim.dirty = true;
        r
    })
}

/// Point du plan (mètres) sous la souris (pixels de la vue).
pub fn plan_point(x: f32, y: f32) -> [f64; 2] {
    SIM.with_borrow(|sim| to_plan_world(&sim.plan_view, x, y))
}

pub fn plan_on() -> bool {
    SIM.with_borrow(|sim| sim.plan)
}

/// Un projecteur défini dans le show (lyre, matrice) sous la souris, sur le plan : il se déplace
/// comme avant (l'éditeur d'ARKLIGHT ne connaît que les projecteurs de sa bibliothèque).
pub fn custom_at(app: &AppWindow, x: f32, y: f32) -> bool {
    let (w, h) = view_size(app);
    SIM.with_borrow(|sim| hit(sim, x, y, w, h).is_some_and(|(id, _)| sim.customs.iter().any(|c| c.id == id)))
}

pub fn redraw(app: &AppWindow) {
    SIM.with_borrow_mut(|sim| sim.dirty = true);
    app.window().request_redraw();
}

/// « Imprimer / PDF (plan + liste + patch) ».
pub fn print_sheet() -> String {
    SIM.with_borrow(|sim| crate::plan2d::print_sheet(&sim.project, &Live(&sim.lights)))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Plan 2D : décaler (glisser dans le vide) et zoomer autour de la souris.
pub fn plan_pan(dx: f32, dy: f32) {
    SIM.with_borrow_mut(|sim| {
        let s = sim.plan_view.s;
        sim.plan_view.cx -= dx as f64 / s;
        sim.plan_view.cz -= dy as f64 / s;
        sim.dirty = true;
    });
}

pub fn plan_zoom(steps: f32, x: f32, y: f32) {
    SIM.with_borrow_mut(|sim| {
        let v = &mut sim.plan_view;
        let before = to_plan_world(v, x, y);
        v.s = (v.s * 1.15f64.powf(steps as f64)).clamp(4.0, 400.0);
        let after = to_plan_world(v, x, y);
        v.cx += before[0] - after[0];
        v.cz += before[1] - after[1];
        sim.dirty = true;
    });
}

/// Projecteurs du show : corps, spot et faisceau dans la brume.
fn add_customs(scene: &mut Scene, customs: &[Custom], views: &[FixtureView]) {
    for c in customs {
        let start = scene.items.len();
        add_custom(scene, c, views);
        let r = Vec3::splat(0.3);
        scene.picks.push(Pick { id: c.id.clone(), object: false, lo: c.position - r, hi: c.position + r, items: start..scene.items.len() });
    }
}

/// Un projecteur du show : corps, spot et faisceau dans la brume.
fn add_custom(scene: &mut Scene, c: &Custom, views: &[FixtureView]) {
    {
        let body = Material { cast_shadow: false, ..standard(0x1c1f23, 0.55, 0.35) };
        let Some(v) = views.iter().find(|v| v.id == c.id) else {
            scene.items.push(Item { mesh: mesh::boxed(0.3, 0.3, 0.3), transform: Mat4::from_translation(c.position), material: body });
            return;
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
            return;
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
            return;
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
        sim.look = None;
        sim.camera.orbit(dx, dy);
        sim.dirty = true;
    });
}

pub fn pan(dx: f32, dy: f32, height: f32) {
    SIM.with_borrow_mut(|sim| {
        sim.look = None;
        sim.camera.pan(dx, dy, height);
        sim.dirty = true;
    });
}

pub fn zoom(steps: f32) {
    SIM.with_borrow_mut(|sim| {
        sim.look = None;
        sim.camera.zoom(steps);
        sim.dirty = true;
    });
}

pub fn preset(name: &str) {
    if name == "frame" {
        SIM.with_borrow_mut(|sim| sim.look = None);
        frame_selection();
        return;
    }
    SIM.with_borrow_mut(|sim| {
        sim.look = None;
        sim.camera = camera(name);
        sim.dirty = true;
    });
}

/// Vignette du plan ouvert (prise sur la vue 3D), s'il y en a une.
pub fn thumbnail() -> Option<String> {
    SIM.with_borrow(|sim| sim.thumb.clone())
}

/// Un autre plan s'ouvre : l'ancienne vignette n'est plus la sienne.
pub fn forget_thumbnail() {
    SIM.with_borrow_mut(|sim| {
        sim.thumb = None;
        sim.thumb_due = true;
        sim.thumb_at = Instant::now() - Duration::from_secs(2);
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
                // page en plan 2D : l'image est celle du plan (les moniteurs restent en 3D)
                if on_page && SIM.with_borrow(|sim| sim.plan) {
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
                    sim.frames += 1;
                    let texture = r.render(&device, &queue, size, &sim.scene, &sim.camera);
                    // vignette du plan ouvert (séquences et plans), au plus une fois par seconde
                    if on_page && sim.thumb_due && sim.thumb_at.elapsed() > Duration::from_secs(1) {
                        sim.thumb_due = false;
                        sim.thumb_at = Instant::now();
                        if let Some(px) = arklight_render::read_rgba(&device, &queue, &texture) {
                            sim.thumb = crate::sim_plans::thumbnail(&px, texture.width(), texture.height());
                        }
                    }
                    Some(texture)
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
    use crate::stage::{TRUSS_Z, unplace};

    /// Exports d'ARKLIGHT faits sur la scène du show : plan PDF, patch, MVR.
    #[test]
    fn plan_exports_of_arklight() {
        let show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        show_changed(&show);
        let project = SIM.with_borrow(|sim| sim.project.clone());
        let opts = arklight_plot::PlotSvgOptions::default();
        assert!(arklight_plot::plot_pdf(&project, &opts).starts_with(b"%PDF"));
        let patch = arklight_plot::patch_csv(&arklight_plot::build_patch(&project), None);
        assert!(patch.lines().count() > 1, "{patch}");
        let mvr = arklight_plot::build_mvr(&project, &arklight_plot::MvrOptions::default());
        assert!(mvr.fixtures > 0 && mvr.bytes.starts_with(b"PK"));
    }

    /// Image de fond du plan : intégrée au projet d'ARKLIGHT et dessinée sous le plan.
    #[test]
    fn underlay_is_drawn_under_the_plan() {
        let dir = std::env::temp_dir().join(format!("arklight-fond-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("salle.png");
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#336699"/></svg>"##;
        std::fs::write(&png, arklight_plot::svg_to_png(svg, 40, 20).unwrap()).unwrap();
        let mut show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        show.underlay = Some(arklight_live_protocol::show::Underlay { path: png.to_string_lossy().into_owned(), x: 0.0, z: 0.0, width: 12.0, rotation: 0.0, opacity: 0.6, floor3d: false });
        show_changed(&show);
        let project = SIM.with_borrow(|sim| sim.project.clone());
        let svg = arklight_plot::render_plot(&project, &arklight_plot::View { cx: 0.0, cz: 0.0, s: 40.0, w: 800.0, h: 600.0 }, &arklight_plot::RenderOptions::default());
        assert!(svg.contains("data:image/png;base64"), "image de fond absente du plan");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Une position de la scène redonne la même position une fois écrite dans le show.
    /// Objets de scène : présents dans le projet ARKLIGHT du simulateur (rendus, sélectionnables) ;
    /// les modèles proposés existent dans la bibliothèque d'objets.
    #[test]
    fn stage_objects_reach_the_simulator() {
        for k in OBJECT_KINDS {
            assert!(arklight_core::library().prop(k).is_some(), "objet inconnu : {k}");
        }
        let mut show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        show.stage_objects.push(arklight_live_protocol::show::StageObject { id: "obj1".into(), kind: "riser".into(), name: "Praticable 1".into(), position: [1.0, 0.0, 2.0], rotation: 90.0 });
        show_changed(&show);
        SIM.with_borrow(|sim| {
            let o = sim.project.objects.iter().find(|o| o.id == "obj1").expect("objet dans le projet");
            assert_eq!((o.type_id.as_str(), o.position), ("riser", [1.0, 0.0, 2.0]));
            assert!((o.rotation[1] - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
            assert_eq!(world_of(sim, "obj1"), Some([1.0, 0.0, 2.0]));
            assert!(is_object(sim, "obj1") && !is_object(sim, &show.fixtures[0].id));
        });
    }

    #[test]
    fn moved_fixture_round_trips_through_the_show() {
        for p in [[1.5, 5.0, -1.0], [-4.0, 0.5, 2.5], [0.0, 3.2, -6.0]] {
            let (position, depth) = unplace(p);
            let back = place(Some(position), Some(depth), 0, 1);
            for k in 0..3 {
                assert!((back[k] - p[k]).abs() < 0.02, "{p:?} → {back:?}");
            }
        }
        assert_eq!(place(None, None, 0, 1)[2], TRUSS_Z, "sans profondeur : sur le pont");
    }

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
