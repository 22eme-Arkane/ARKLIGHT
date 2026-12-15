//! Page Mapping : modèles affichés et édition du mapping (sorties, surfaces, masques).
//!
//! Les éditeurs de la page n'ont qu'une zone de clic chacun ; ici on décide ce qui est saisi
//! (coin, point de grille, point de masque, zone du canvas) et on modifie le show. Pendant un
//! glissé, le show est modifié localement à chaque mouvement et envoyé au moteur au plus 20 fois
//! par seconde (puis au relâché) ; les shows renvoyés par le moteur pendant le glissé sont ignorés
//! pour que la poignée ne saute pas en arrière.

use crate::engine_link::EngineLink;
use crate::show_view;
use crate::{AppWindow, MapHandle, MapOutput, MapShape};
use arklight_live_protocol::mapping::{Facade, Mapping, Mask, OutputDef, OutputScreen, Surface, Warp};
use crate::facade::{self, Quad};
use arklight_live_protocol::{Action, Show};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Sel {
    output: String,
    /// surface ou masque choisi
    shape: String,
    /// autres surfaces ou masques choisis avec lui (Ctrl / Maj + clic dans la liste, retour du 14/12)
    more: Vec<String>,
    adding: bool,
    drag: Option<Drag>,
    /// point de masque visé par le dernier clic droit (« Supprimer le point »)
    ctx_point: Option<usize>,
    last_send: Option<Instant>,
    pending: bool,
}

#[derive(Clone, Copy)]
enum Drag {
    /// point d'une surface (coin ou point de grille) ou d'un masque, par son rang
    Point(usize),
    /// zone du canvas : déplacée (point saisi, zone de départ) ou redimensionnée
    Move([f64; 2], [f64; 4]),
    Resize,
    /// surface ou masque entier déplacé sur la sortie (dernière position du pointeur)
    Shift([f64; 2]),
    /// coin du calage de la façade (image de la caméra)
    Calib(usize),
}

/// Distance d'un point à un segment (sortie en 16:9 : y compté à sa vraie taille).
fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let k = 9.0 / 16.0;
    let (px, py, ax, ay, bx, by) = (p[0], p[1] * k, a[0], a[1] * k, b[0], b[1] * k);
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (px - ax - t * dx).hypot(py - ay - t * dy)
}

/// Point le plus proche parmi `pts` (à moins de `max` de la sortie).
fn near_point(pts: &[[f64; 2]], x: f64, y: f64, max: f64) -> Option<usize> {
    pts.iter()
        .enumerate()
        .map(|(i, p)| (i, (p[0] - x).hypot((p[1] - y) * 9.0 / 16.0)))
        .filter(|(_, d)| *d < max)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Décale tous les points d'une surface ou d'un masque.
fn shift_shape(o: &mut OutputDef, id: &str, dx: f64, dy: f64) {
    let mv = |p: &mut [f64; 2]| {
        p[0] += dx;
        p[1] += dy;
    };
    if let Some(s) = o.surfaces.iter_mut().find(|s| s.id == id) {
        match &mut s.warp {
            Warp::Corners { points } => points.iter_mut().for_each(mv),
            Warp::Grid { points, .. } => points.iter_mut().for_each(mv),
        }
    }
    if let Some(k) = o.masks.iter_mut().find(|k| k.id == id) {
        k.points.iter_mut().for_each(mv);
    }
}

/// Masque tout fait : rectangle ou ellipse au centre de la sortie.
fn preset_mask(kind: &str) -> Vec<[f64; 2]> {
    match kind {
        "ellipse" => (0..32)
            .map(|i| {
                let a = i as f64 / 32.0 * std::f64::consts::TAU;
                [0.5 + 0.2 * a.cos(), 0.5 + 0.3 * a.sin()]
            })
            .collect(),
        _ => vec![[0.3, 0.25], [0.7, 0.25], [0.7, 0.75], [0.3, 0.75]],
    }
}

thread_local! {
    static SEL: RefCell<Sel> = RefCell::new(Sel::default());
}

/// Un glissé est en cours (les shows reçus du moteur sont alors ignorés).
pub fn dragging() -> bool {
    SEL.with(|s| s.borrow().drag.is_some())
}

fn current_output<'a>(m: &'a Mapping, sel: &Sel) -> Option<&'a OutputDef> {
    m.outputs.iter().find(|o| o.id == sel.output).or(m.outputs.first())
}

/// Points saisissables d'une forme (sur la sortie).
fn points_of(o: &OutputDef, id: &str) -> Vec<[f64; 2]> {
    if let Some(s) = o.surfaces.iter().find(|s| s.id == id) {
        return match &s.warp {
            Warp::Corners { points } => points.to_vec(),
            Warp::Grid { points, .. } => points.clone(),
        };
    }
    o.masks.iter().find(|m| m.id == id).map(|m| m.points.clone()).unwrap_or_default()
}

/// Contour d'une surface (bords échantillonnés) en commandes de tracé, repère 1600 × 900 : aux
/// proportions de l'éditeur (16:9), sinon le tracé gardait ses proportions carrées et une surface
/// pleine sortie paraissait plus petite que la vidéo (retour du 13/12).
fn outline(points: &[[f64; 2]], closed: bool) -> String {
    let mut out = String::new();
    for (i, p) in points.iter().enumerate() {
        out.push_str(&format!("{} {:.1} {:.1} ", if i == 0 { "M" } else { "L" }, p[0] * 1600.0, p[1] * 900.0));
    }
    if closed && points.len() > 2 {
        out.push('Z');
    }
    out
}

fn surface_outline(s: &Surface) -> Vec<[f64; 2]> {
    let n = 16;
    let mut pts = Vec::with_capacity(4 * n);
    for i in 0..n {
        pts.push(s.warp.map(i as f64 / n as f64, 0.0));
    }
    for i in 0..n {
        pts.push(s.warp.map(1.0, i as f64 / n as f64));
    }
    for i in 0..n {
        pts.push(s.warp.map(1.0 - i as f64 / n as f64, 1.0));
    }
    for i in 0..n {
        pts.push(s.warp.map(0.0, 1.0 - i as f64 / n as f64));
    }
    pts
}

fn screen_key(s: OutputScreen) -> String {
    match s {
        OutputScreen::Auto => "auto".into(),
        OutputScreen::Window => "window".into(),
        OutputScreen::Screen { index } => index.to_string(),
    }
}

/// Modèles de la page Mapping.
pub fn refresh(app: &AppWindow, show: &Show) {
    let m = &show.mapping;
    SEL.with(|sel| {
        let mut sel = sel.borrow_mut();
        if !m.outputs.iter().any(|o| o.id == sel.output) {
            sel.output = m.outputs.first().map(|o| o.id.clone()).unwrap_or_default();
        }
        let outputs: Vec<MapOutput> = m
            .outputs
            .iter()
            .map(|o| MapOutput {
                id: o.id.as_str().into(),
                name: o.name.as_str().into(),
                screen: screen_key(o.screen).into(),
                selected: o.id == sel.output,
                info: format!(
                    "{} · {} surface(s){}",
                    match o.screen {
                        OutputScreen::Auto => "écran auto".to_string(),
                        OutputScreen::Window => "fenêtre".to_string(),
                        OutputScreen::Screen { index } => format!("écran {index}"),
                    },
                    o.surfaces.len(),
                    if o.masks.is_empty() { String::new() } else { format!(", {} masque(s)", o.masks.len()) }
                )
                .into(),
            })
            .collect();
        app.set_map_outputs(ModelRc::from(Rc::new(VecModel::from(outputs))));
        app.set_map_canvas(format!("{}×{}", m.canvas[0], m.canvas[1]).into());
        let Some(o) = current_output(m, &sel) else {
            facade_refresh(app, None);
            app.set_map_shapes(ModelRc::default());
            app.set_map_handles(ModelRc::default());
            app.set_map_sel_kind("".into());
            app.set_map_sel_screen("".into());
            return;
        };
        app.set_map_sel_screen(screen_key(o.screen).into());
        if !o.surfaces.iter().any(|s| s.id == sel.shape) && !o.masks.iter().any(|k| k.id == sel.shape) {
            sel.shape.clear();
            sel.adding = false;
        }
        sel.more.retain(|id| o.surfaces.iter().any(|s| &s.id == id) || o.masks.iter().any(|k| &k.id == id));
        let mut shapes: Vec<MapShape> = o
            .surfaces
            .iter()
            .map(|s| MapShape {
                id: s.id.as_str().into(),
                name: s.name.as_str().into(),
                kind: "surface".into(),
                outline: outline(&surface_outline(s), true).into(),
                sx: s.source[0] as f32,
                sy: s.source[1] as f32,
                sw: s.source[2] as f32,
                sh: s.source[3] as f32,
                selected: s.id == sel.shape || sel.more.contains(&s.id),
                enabled: s.enabled,
            })
            .collect();
        shapes.extend(o.masks.iter().map(|k| MapShape {
            id: k.id.as_str().into(),
            name: k.name.as_str().into(),
            kind: "mask".into(),
            outline: outline(&k.points, true).into(),
            sx: 0.0,
            sy: 0.0,
            sw: 0.0,
            sh: 0.0,
            selected: k.id == sel.shape || sel.more.contains(&k.id),
            enabled: k.enabled,
        }));
        app.set_map_shape_count(shapes.iter().filter(|s| s.selected).count() as i32);
        app.set_map_shapes(ModelRc::from(Rc::new(VecModel::from(shapes))));
        let handles: Vec<MapHandle> = points_of(o, &sel.shape).iter().map(|p| MapHandle { x: p[0] as f32, y: p[1] as f32 }).collect();
        app.set_map_handles(ModelRc::from(Rc::new(VecModel::from(handles))));
        app.set_map_adding_points(sel.adding);
        facade_refresh(app, o.facade.as_ref());
        match (o.surfaces.iter().find(|s| s.id == sel.shape), o.masks.iter().find(|k| k.id == sel.shape)) {
            (Some(s), _) => {
                app.set_map_sel_kind("surface".into());
                app.set_map_sel_name(s.name.as_str().into());
                app.set_map_sel_opacity(s.opacity as f32);
                app.set_map_sel_grid(matches!(s.warp, Warp::Grid { .. }));
                app.set_map_sel_enabled(s.enabled);
                let b = s.blend;
                let floats = |v: &[f64]| ModelRc::from(Rc::new(VecModel::from(v.iter().map(|x| *x as f32).collect::<Vec<_>>())));
                app.set_map_sel_src(floats(&s.source));
                app.set_map_sel_blends(floats(&b));
                app.set_map_sel_blend(format!("G {:.0} % · H {:.0} % · D {:.0} % · B {:.0} %", b[0] * 100.0, b[1] * 100.0, b[2] * 100.0, b[3] * 100.0).into());
            }
            (_, Some(k)) => {
                app.set_map_sel_kind("mask".into());
                app.set_map_sel_name(k.name.as_str().into());
                app.set_map_sel_invert(k.invert);
                app.set_map_sel_enabled(k.enabled);
            }
            _ => app.set_map_sel_kind("".into()),
        }
    });
}

/// Modifie la sortie choisie, réaffiche et envoie au moteur (au plus 20 fois par seconde
/// pendant un glissé ; `force` : tout de suite).
fn change_output(app: &AppWindow, link: &EngineLink, force: bool, f: impl FnOnce(&mut OutputDef, &mut Sel)) {
    let id = SEL.with(|s| s.borrow().output.clone());
    let show = show_view::edit_local(app, |show| {
        if let Some(o) = show.mapping.outputs.iter_mut().find(|o| o.id == id) {
            SEL.with(|s| f(o, &mut s.borrow_mut()));
        }
    });
    if let Some(show) = show {
        refresh(app, &show);
        send(link, show, force);
    }
}

fn send(link: &EngineLink, show: Show, force: bool) {
    let go = SEL.with(|s| {
        let mut s = s.borrow_mut();
        let due = force || s.last_send.is_none_or(|t| t.elapsed() >= Duration::from_millis(50));
        if due {
            s.last_send = Some(Instant::now());
            s.pending = false;
        } else {
            s.pending = true;
        }
        due
    });
    if go {
        link.send(arklight_live_protocol::Command::SetShow { show: Box::new(show) });
    }
}

fn change_mapping(app: &AppWindow, link: &EngineLink, f: impl FnOnce(&mut Mapping, &mut Sel)) {
    let show = show_view::edit_local(app, |show| SEL.with(|s| f(&mut show.mapping, &mut s.borrow_mut())));
    if let Some(show) = show {
        refresh(app, &show);
        send(link, show, true);
    }
}

fn fresh_id(m: &Mapping, prefix: &str) -> String {
    let used = |id: &str| m.outputs.iter().any(|o| o.id == id || o.surfaces.iter().any(|s| s.id == id) || o.masks.iter().any(|k| k.id == id));
    (1..).map(|n| format!("{prefix}{n}")).find(|id| !used(id)).unwrap_or_else(|| prefix.into())
}

/// Édition : (quoi, argument).
pub fn edit(app: &AppWindow, link: &EngineLink, what: &str, arg: &str) {
    match what {
        "test_pattern" => link.action(Action::SetTestPattern { on: arg == "on" }),
        "select_output" => {
            SEL.with(|s| {
                let mut s = s.borrow_mut();
                s.output = arg.into();
                s.shape.clear();
                s.adding = false;
            });
            show_view::with_current(|show| refresh(app, show));
        }
        // « ctrl:<id> » : ajouté ou retiré de la sélection ; « shift:<id> » : toute la suite depuis
        // l'élément choisi ; sinon lui seul
        "select" => {
            let order: Vec<String> = show_view::current()
                .and_then(|show| SEL.with(|s| current_output(&show.mapping, &s.borrow()).map(|o| o.surfaces.iter().map(|s| s.id.clone()).chain(o.masks.iter().map(|k| k.id.clone())).collect())))
                .unwrap_or_default();
            SEL.with(|s| {
                let mut s = s.borrow_mut();
                s.adding = false;
                if let Some(id) = arg.strip_prefix("ctrl:") {
                    if s.shape.is_empty() {
                        s.shape = id.into();
                    } else if s.shape == id {
                        // l'élément principal retiré : le suivant de la sélection prend sa place
                        s.shape = if s.more.is_empty() { String::new() } else { s.more.remove(0) };
                    } else if let Some(i) = s.more.iter().position(|m| m == id) {
                        s.more.remove(i);
                    } else {
                        s.more.push(id.into());
                    }
                } else if let Some(id) = arg.strip_prefix("shift:") {
                    let (a, b) = (order.iter().position(|x| *x == s.shape), order.iter().position(|x| x == id));
                    match (a, b) {
                        (Some(a), Some(b)) => {
                            let (lo, hi) = (a.min(b), a.max(b));
                            let anchor = s.shape.clone();
                            s.more = order[lo..=hi].iter().filter(|x| **x != anchor).cloned().collect();
                        }
                        _ => {
                            s.shape = id.into();
                            s.more.clear();
                        }
                    }
                } else {
                    s.shape = arg.into();
                    s.more.clear();
                }
            });
            show_view::with_current(|show| refresh(app, show));
        }
        "add_output" => change_mapping(app, link, |m, sel| {
            let id = fresh_id(m, "sortie");
            let n = m.outputs.len() + 1;
            let mut o = OutputDef { id: id.clone(), name: format!("Sortie {n}"), screen: OutputScreen::Auto, surfaces: Vec::new(), masks: Vec::new(), facade: None };
            // la surface prend toute la sortie, comme la vidéo (retour du 13/12)
            o.surfaces.push(Surface::rect(&format!("{id}-s1"), "Surface 1", [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0]));
            sel.output = id;
            sel.shape = o.surfaces[0].id.clone();
            m.outputs.push(o);
        }),
        "add_wall" => change_mapping(app, link, |m, sel| {
            let (cols, rows) = arg.split_once('x').and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?))).unwrap_or((2, 2));
            let id = fresh_id(m, "mur");
            let o = Mapping::tv_wall(&id, &format!("Mur de télés {cols}×{rows}"), cols, rows, 0.02);
            sel.output = id;
            sel.shape.clear();
            m.outputs.push(o);
        }),
        "delete_output" => change_mapping(app, link, |m, sel| {
            m.outputs.retain(|o| o.id != sel.output);
            sel.output = m.outputs.first().map(|o| o.id.clone()).unwrap_or_default();
            sel.shape.clear();
        }),
        "screen" => change_output(app, link, true, |o, _| {
            o.screen = match arg {
                "auto" => OutputScreen::Auto,
                "window" => OutputScreen::Window,
                n => OutputScreen::Screen { index: n.parse().unwrap_or(1) },
            }
        }),
        "add_surface" => {
            let id = SEL.with(|s| s.borrow().output.clone());
            change_mapping(app, link, |m, sel| {
                let sid = fresh_id(m, "surface");
                if let Some(o) = m.outputs.iter_mut().find(|o| o.id == id) {
                    let n = o.surfaces.len() + 1;
                    o.surfaces.push(Surface::rect(&sid, &format!("Surface {n}"), [0.0, 0.0, 1.0, 1.0], [0.25, 0.25, 0.5, 0.5]));
                    sel.shape = sid;
                }
            });
        }
        "add_mask" => {
            let id = SEL.with(|s| s.borrow().output.clone());
            change_mapping(app, link, |m, sel| {
                let mid = fresh_id(m, "masque");
                if let Some(o) = m.outputs.iter_mut().find(|o| o.id == id) {
                    let n = o.masks.len() + 1;
                    // « rect » / « ellipse » : forme toute faite ; sinon masque dessiné point par
                    // point (désactivé tant qu'il n'a pas 3 points)
                    let points = if arg.is_empty() { Vec::new() } else { preset_mask(arg) };
                    let enabled = points.len() >= 3;
                    o.masks.push(Mask { id: mid.clone(), name: format!("Masque {n}"), points, invert: false, enabled });
                    sel.shape = mid;
                    sel.adding = !enabled;
                }
            });
        }
        // fin du tracé d'un masque (clic droit, Entrée, Échap) : actif s'il a 3 points au moins,
        // sinon abandonné (retour du 14/12 : sans ça, chaque clic ajoutait un point)
        "finish_mask" => {
            if !adding() {
                return;
            }
            SEL.with(|s| s.borrow_mut().adding = false);
            change_output(app, link, true, |o, sel| {
                if let Some(k) = o.masks.iter_mut().find(|k| k.id == sel.shape) {
                    k.enabled = k.points.len() >= 3;
                }
                let id = sel.shape.clone();
                if o.masks.iter().any(|k| k.id == id && k.points.len() < 3) {
                    o.masks.retain(|k| k.id != id);
                    sel.shape.clear();
                }
            });
        }
        "adding" => {
            SEL.with(|s| {
                let mut s = s.borrow_mut();
                s.adding = !s.adding;
            });
            // fin de saisie : le masque s'active s'il a assez de points
            change_output(app, link, true, |o, sel| {
                if let Some(k) = o.masks.iter_mut().find(|k| k.id == sel.shape) {
                    k.enabled = k.points.len() >= 3;
                }
            });
        }
        "clear_points" => change_output(app, link, true, |o, sel| {
            if let Some(k) = o.masks.iter_mut().find(|k| k.id == sel.shape) {
                k.points.clear();
                k.enabled = false;
            }
        }),
        "invert" => change_output(app, link, true, |o, sel| {
            if let Some(k) = o.masks.iter_mut().find(|k| k.id == sel.shape) {
                k.invert = !k.invert;
            }
        }),
        "toggle" => change_output(app, link, true, |o, sel| {
            if let Some(s) = o.surfaces.iter_mut().find(|s| s.id == sel.shape) {
                s.enabled = !s.enabled;
            }
            if let Some(k) = o.masks.iter_mut().find(|k| k.id == sel.shape) {
                k.enabled = !k.enabled && k.points.len() >= 3;
            }
        }),
        // ── façade : photo ou webcam en fond de l'éditeur, calage, repérage des éléments ──
        "facade_photo" => {
            let Some(path) = crate::picture::pick() else { return };
            let path = path.to_string_lossy().into_owned();
            change_output(app, link, true, |o, _| o.facade = Some(Facade::photo(&path)));
        }
        "facade_camera" => change_output(app, link, true, |o, _| o.facade = Some(Facade::camera(arg))),
        "facade_cameras" => find_cameras(app),
        "facade_sens" => {
            if let Ok(v) = arg.parse::<f64>() {
                FACADE.with(|f| f.borrow_mut().sens = Some(v.clamp(0.0, 1.0)));
                app.set_map_facade_sens(v.clamp(0.0, 1.0) as f32);
            }
        }
        "facade_off" => {
            FACADE.with(|f| f.borrow_mut().mode.clear());
            change_output(app, link, true, |o, _| o.facade = None);
        }
        "facade_mode" => {
            FACADE.with(|f| {
                let mut f = f.borrow_mut();
                f.mode = if f.mode == arg { String::new() } else { arg.to_string() };
            });
            show_view::with_current(|show| refresh(app, show));
        }
        "facade_calib_reset" => change_output(app, link, true, |o, _| {
            if let Some(f) = &mut o.facade {
                f.corners = facade::FULL;
            }
        }),
        "facade_detect" => {
            let Some((frame, corners)) = facade_frame() else { return };
            let found: Vec<Quad> = facade::Analysis::with_sensitivity(&frame, facade_sens()).elements().iter().map(|q| facade::quad_to_output(&corners, q)).collect();
            let n = found.len();
            add_surfaces(app, link, found);
            set_facade_status(app, if n == 0 { crate::lang::tr("Aucun élément repéré : essaie la baguette (un clic sur l'élément).", "No element found: try the wand (one click on the element).").to_string() } else { format!("{n} {}", crate::lang::tr("élément(s) repéré(s), devenus des surfaces.", "element(s) found, turned into surfaces.")) });
        }
        // point de masque visé par le clic droit
        "delete_point" => change_output(app, link, true, |o, sel| {
            if let (Some(k), Some(i)) = (o.masks.iter_mut().find(|k| k.id == sel.shape), sel.ctx_point.take())
                && i < k.points.len()
            {
                k.points.remove(i);
                k.enabled = k.enabled && k.points.len() >= 3;
            }
        }),
        "duplicate" => {
            let id = SEL.with(|s| s.borrow().output.clone());
            change_mapping(app, link, |m, sel| {
                let new_id = fresh_id(m, if m.outputs.iter().any(|o| o.masks.iter().any(|k| k.id == sel.shape)) { "masque" } else { "surface" });
                let Some(o) = m.outputs.iter_mut().find(|o| o.id == id) else { return };
                if let Some(i) = o.surfaces.iter().position(|s| s.id == sel.shape) {
                    let mut s = o.surfaces[i].clone();
                    s.id = new_id.clone();
                    s.name = format!("{} (copie)", s.name);
                    o.surfaces.insert(i + 1, s);
                    sel.shape = new_id;
                } else if let Some(i) = o.masks.iter().position(|k| k.id == sel.shape) {
                    let mut k = o.masks[i].clone();
                    k.id = new_id.clone();
                    k.name = format!("{} (copie)", k.name);
                    o.masks.insert(i + 1, k);
                    sel.shape = new_id;
                }
            })
        }
        // ordre des surfaces (la dernière est dessinée par-dessus) et des masques
        "raise" | "lower" => change_output(app, link, true, |o, sel| {
            fn step<T>(v: &mut [T], i: usize, up: bool) {
                if up && i + 1 < v.len() {
                    v.swap(i, i + 1);
                } else if !up && i > 0 {
                    v.swap(i, i - 1);
                }
            }
            let up = what == "raise";
            if let Some(i) = o.surfaces.iter().position(|s| s.id == sel.shape) {
                step(&mut o.surfaces, i, up);
            } else if let Some(i) = o.masks.iter().position(|k| k.id == sel.shape) {
                step(&mut o.masks, i, up);
            }
        }),
        // l'élément choisi et tous ceux choisis avec lui
        "delete" => change_output(app, link, true, |o, sel| {
            let gone: Vec<String> = std::iter::once(sel.shape.clone()).chain(sel.more.drain(..)).collect();
            o.surfaces.retain(|s| !gone.contains(&s.id));
            o.masks.retain(|k| !gone.contains(&k.id));
            sel.shape.clear();
            sel.adding = false;
        }),
        "opacity" => change_output(app, link, true, |o, sel| {
            let d: f64 = arg.parse().unwrap_or(0.0);
            if let Some(s) = o.surfaces.iter_mut().find(|s| s.id == sel.shape) {
                s.opacity = ((s.opacity + d) * 10.0).round().clamp(0.0, 10.0) / 10.0;
            }
        }),
        "blend" => change_output(app, link, true, |o, sel| {
            // un clic : 0 → 5 → 10 → 15 → 20 % → 0
            let side: usize = arg.parse().unwrap_or(0).min(3);
            if let Some(s) = o.surfaces.iter_mut().find(|s| s.id == sel.shape) {
                let v = ((s.blend[side] * 100.0).round() as i32 + 5) % 25;
                s.blend[side] = v as f64 / 100.0;
            }
        }),
        "warp" => change_output(app, link, true, |o, sel| {
            if let Some(s) = o.surfaces.iter_mut().find(|s| s.id == sel.shape) {
                s.warp = match arg {
                    "corners" => {
                        let c = [s.warp.map(0.0, 0.0), s.warp.map(1.0, 0.0), s.warp.map(1.0, 1.0), s.warp.map(0.0, 1.0)];
                        Warp::Corners { points: c }
                    }
                    n => {
                        let n: u32 = n.parse().unwrap_or(3);
                        s.warp.to_grid(n, n)
                    }
                };
            }
        }),
        "reset_warp" => change_output(app, link, true, |o, sel| {
            if let Some(s) = o.surfaces.iter_mut().find(|s| s.id == sel.shape) {
                let c = [s.warp.map(0.0, 0.0), s.warp.map(1.0, 0.0), s.warp.map(1.0, 1.0), s.warp.map(0.0, 1.0)];
                let (x0, y0) = (c.iter().map(|p| p[0]).fold(1.0, f64::min), c.iter().map(|p| p[1]).fold(1.0, f64::min));
                let (x1, y1) = (c.iter().map(|p| p[0]).fold(0.0, f64::max), c.iter().map(|p| p[1]).fold(0.0, f64::max));
                s.warp = Warp::Corners { points: [[x0, y0], [x1, y0], [x1, y1], [x0, y1]] };
            }
        }),
        "opacity_set" => change_output(app, link, true, |o, sel| {
            let v: f64 = arg.parse().unwrap_or(1.0);
            if let Some(s) = o.surfaces.iter_mut().find(|s| s.id == sel.shape) {
                s.opacity = (v.clamp(0.0, 1.0) * 100.0).round() / 100.0;
            }
        }),
        w if w.starts_with("blend_set:") => {
            let side: usize = w["blend_set:".len()..].parse().unwrap_or(0).min(3);
            change_output(app, link, true, |o, sel| {
                let v: f64 = arg.parse().unwrap_or(0.0);
                if let Some(s) = o.surfaces.iter_mut().find(|s| s.id == sel.shape) {
                    s.blend[side] = (v.clamp(0.0, 0.5) * 100.0).round() / 100.0;
                }
            })
        }
        // zone du canvas de la tranche : x, y, largeur, hauteur (gardée dans le canvas)
        "src_x" | "src_y" | "src_w" | "src_h" => {
            let k = match what {
                "src_x" => 0,
                "src_y" => 1,
                "src_w" => 2,
                _ => 3,
            };
            change_output(app, link, true, |o, sel| {
                let v: f64 = arg.parse().unwrap_or(0.0);
                if let Some(s) = o.surfaces.iter_mut().find(|s| s.id == sel.shape) {
                    let mut r = s.source;
                    r[k] = (v.clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
                    r[2] = r[2].clamp(0.01, 1.0);
                    r[3] = r[3].clamp(0.01, 1.0);
                    r[0] = r[0].clamp(0.0, 1.0 - r[2]);
                    r[1] = r[1].clamp(0.0, 1.0 - r[3]);
                    s.source = r;
                }
            })
        }
        "source_full" => change_output(app, link, true, |o, sel| {
            if let Some(s) = o.surfaces.iter_mut().find(|s| s.id == sel.shape) {
                s.source = [0.0, 0.0, 1.0, 1.0];
            }
        }),
        _ => {}
    }
}

fn clamp01(v: f32) -> f64 {
    (v as f64).clamp(0.0, 1.0)
}

/// Appui sur l'éditeur de la sortie : point à saisir, point de masque ajouté, ou forme choisie.
pub fn out_press(app: &AppWindow, link: &EngineLink, x: f32, y: f32) {
    // un glissé = une étape d'historique (Annuler)
    show_view::remember_for_undo();
    let (x, y) = (clamp01(x), clamp01(y));
    match FACADE.with(|f| f.borrow().mode.clone()).as_str() {
        // calage : le coin le plus proche suit le pointeur
        "calib" => {
            if let Some((_, corners)) = facade_frame()
                && let Some(i) = near_point(&corners, x, y, 0.08)
            {
                SEL.with(|s| s.borrow_mut().drag = Some(Drag::Calib(i)));
            }
            return;
        }
        // baguette : l'élément cliqué devient une surface
        "wand" => {
            if let Some((frame, corners)) = facade_frame() {
                let cam = arklight_live_protocol::mapping::homography(&corners).map(|m| apply_h(&m, x, y)).unwrap_or([x, y]);
                match facade::Analysis::with_sensitivity(&frame, facade_sens()).element_at(cam[0], cam[1]) {
                    Some(q) => {
                        add_surfaces(app, link, vec![facade::quad_to_output(&corners, &q)]);
                        set_facade_status(app, crate::lang::tr("Élément ajouté en surface.", "Element added as a surface.").into());
                    }
                    None => set_facade_status(app, crate::lang::tr("Pas d'élément net à cet endroit : clique bien à l'intérieur.", "No clear element there: click well inside it.").into()),
                }
            }
            return;
        }
        _ => {}
    }
    let adding = SEL.with(|s| s.borrow().adding);
    if adding {
        // tracé du masque : un clic sur le premier point ferme la forme (comme la plume)
        let mut closes = false;
        show_view::with_current(|show| {
            SEL.with(|s| {
                let s = s.borrow();
                closes = current_output(&show.mapping, &s).and_then(|o| o.masks.iter().find(|k| k.id == s.shape)).is_some_and(|k| k.points.len() >= 3 && near_point(&k.points[..1], x, y, 0.025).is_some());
            })
        });
        if closes {
            edit(app, link, "adding", "");
            return;
        }
        change_output(app, link, true, |o, sel| {
            if let Some(k) = o.masks.iter_mut().find(|k| k.id == sel.shape) {
                k.points.push([x, y]);
                k.enabled = k.points.len() >= 3;
            }
        });
        return;
    }
    let mut hit = None;
    let mut insert = None;
    let mut pick = None;
    show_view::with_current(|show| {
        SEL.with(|s| {
            let s = s.borrow();
            let Some(o) = current_output(&show.mapping, &s) else { return };
            // point le plus proche de la forme choisie (à moins de 3 % de la sortie)
            let pts = points_of(o, &s.shape);
            hit = near_point(&pts, x, y, 0.03);
            // masque choisi : un clic sur un de ses bords y ajoute un point
            if hit.is_none() && o.masks.iter().any(|k| k.id == s.shape) && pts.len() >= 3 {
                insert = (0..pts.len()).filter(|i| seg_dist([x, y], pts[*i], pts[(i + 1) % pts.len()]) < 0.012).map(|i| i + 1).next();
            }
            if hit.is_none() && insert.is_none() {
                // sinon : la forme sous le pointeur (la choisie d'abord, puis la plus haute)
                let under = |id: &str| {
                    o.masks.iter().find(|k| k.id == id).is_some_and(|k| k.points.len() >= 3 && inside(&k.points, x, y))
                        || o.surfaces.iter().find(|sf| sf.id == id).is_some_and(|sf| inside(&surface_outline(sf), x, y))
                };
                pick = if under(&s.shape) {
                    Some(s.shape.clone())
                } else {
                    o.masks
                        .iter()
                        .rev()
                        .find(|k| k.points.len() >= 3 && inside(&k.points, x, y))
                        .map(|k| k.id.clone())
                        .or_else(|| o.surfaces.iter().rev().find(|sf| inside(&surface_outline(sf), x, y)).map(|sf| sf.id.clone()))
                };
            }
        })
    });
    match (hit, insert, pick) {
        (Some(i), _, _) => SEL.with(|s| s.borrow_mut().drag = Some(Drag::Point(i))),
        (None, Some(i), _) => {
            change_output(app, link, true, |o, sel| {
                if let Some(k) = o.masks.iter_mut().find(|k| k.id == sel.shape)
                    && i <= k.points.len()
                {
                    k.points.insert(i, [x, y]);
                }
            });
            SEL.with(|s| s.borrow_mut().drag = Some(Drag::Point(i)));
        }
        (None, None, Some(id)) => {
            // la forme sous le pointeur est choisie et suit le glissé tout entière
            if SEL.with(|s| s.borrow().shape != id) {
                edit(app, link, "select", &id);
            }
            SEL.with(|s| s.borrow_mut().drag = Some(Drag::Shift([x, y])));
        }
        _ => {}
    }
}

/// Clic droit sur l'éditeur de la sortie : choisit la forme visée et dit quel menu ouvrir
/// (« point », « surface », « mask » ou vide : rien sous le pointeur).
/// Un masque est en cours de tracé (chaque clic sur la sortie y ajoute un point).
pub fn adding() -> bool {
    SEL.with(|s| s.borrow().adding)
}

pub fn out_context(app: &AppWindow, link: &EngineLink, x: f32, y: f32) {
    let (x, y) = (clamp01(x), clamp01(y));
    let mut found = (String::new(), None, String::new());
    show_view::with_current(|show| {
        SEL.with(|s| {
            let s = s.borrow();
            let Some(o) = current_output(&show.mapping, &s) else { return };
            if let Some(k) = o.masks.iter().find(|k| k.id == s.shape)
                && let Some(i) = near_point(&k.points, x, y, 0.03)
            {
                found = (k.id.clone(), Some(i), "point".into());
                return;
            }
            if let Some(k) = o.masks.iter().rev().find(|k| k.points.len() >= 3 && inside(&k.points, x, y)) {
                found = (k.id.clone(), None, "mask".into());
            } else if let Some(sf) = o.surfaces.iter().rev().find(|sf| inside(&surface_outline(sf), x, y)) {
                found = (sf.id.clone(), None, "surface".into());
            }
        })
    });
    let (id, point, kind) = found;
    if !id.is_empty() && SEL.with(|s| s.borrow().shape != id) {
        edit(app, link, "select", &id);
    }
    SEL.with(|s| s.borrow_mut().ctx_point = point);
    app.set_map_ctx(kind.into());
}

fn inside(pts: &[[f64; 2]], x: f64, y: f64) -> bool {
    let mut c = false;
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        if ((a[1] <= y && y < b[1]) || (b[1] <= y && y < a[1])) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            c = !c;
        }
    }
    c
}

pub fn out_move(app: &AppWindow, link: &EngineLink, x: f32, y: f32) {
    let (x, y) = (clamp01(x), clamp01(y));
    if let Some(Drag::Calib(i)) = SEL.with(|s| s.borrow().drag) {
        change_output(app, link, false, |o, _| {
            if let Some(f) = &mut o.facade
                && let Some(c) = f.corners.get_mut(i)
            {
                *c = [x, y];
            }
        });
        return;
    }
    if let Some(Drag::Shift(last)) = SEL.with(|s| s.borrow().drag) {
        let (dx, dy) = (x - last[0], y - last[1]);
        SEL.with(|s| s.borrow_mut().drag = Some(Drag::Shift([x, y])));
        change_output(app, link, false, |o, sel| shift_shape(o, &sel.shape, dx, dy));
        return;
    }
    let Some(Drag::Point(i)) = SEL.with(|s| s.borrow().drag) else { return };
    change_output(app, link, false, |o, sel| {
        if let Some(s) = o.surfaces.iter_mut().find(|s| s.id == sel.shape) {
            match &mut s.warp {
                Warp::Corners { points } => {
                    if let Some(p) = points.get_mut(i) {
                        *p = [x, y];
                    }
                }
                Warp::Grid { points, .. } => {
                    if let Some(p) = points.get_mut(i) {
                        *p = [x, y];
                    }
                }
            }
        }
        if let Some(k) = o.masks.iter_mut().find(|k| k.id == sel.shape) {
            if let Some(p) = k.points.get_mut(i) {
                *p = [x, y];
            }
        }
    });
}

/// Fin d'un glissé : la dernière position part au moteur.
pub fn release(link: &EngineLink) {
    let pending = SEL.with(|s| {
        let mut s = s.borrow_mut();
        let was = s.drag.take().is_some();
        was && s.pending
    });
    if pending {
        if let Some(show) = show_view::current() {
            send(link, show, true);
        }
    }
}

/// Appui sur l'éditeur du canvas : poignée de taille, déplacement de la zone, ou autre surface.
pub fn canvas_press(app: &AppWindow, link: &EngineLink, x: f32, y: f32) {
    // un glissé = une étape d'historique (Annuler)
    show_view::remember_for_undo();
    let (x, y) = (clamp01(x), clamp01(y));
    let mut action = None;
    show_view::with_current(|show| {
        SEL.with(|s| {
            let s = s.borrow();
            let Some(o) = current_output(&show.mapping, &s) else { return };
            if let Some(sf) = o.surfaces.iter().find(|sf| sf.id == s.shape) {
                let [sx, sy, sw, sh] = sf.source;
                if (x - (sx + sw)).abs() < 0.03 && (y - (sy + sh)).abs() < 0.05 {
                    action = Some((None, Some(Drag::Resize)));
                    return;
                }
                if x >= sx && x <= sx + sw && y >= sy && y <= sy + sh {
                    action = Some((None, Some(Drag::Move([x, y], sf.source))));
                    return;
                }
            }
            let other = o.surfaces.iter().rev().find(|sf| {
                let [sx, sy, sw, sh] = sf.source;
                x >= sx && x <= sx + sw && y >= sy && y <= sy + sh
            });
            if let Some(sf) = other {
                action = Some((Some(sf.id.clone()), Some(Drag::Move([x, y], sf.source))));
            }
        })
    });
    if let Some((select, drag)) = action {
        if let Some(id) = select {
            edit(app, link, "select", &id);
        }
        SEL.with(|s| s.borrow_mut().drag = drag);
    }
}

pub fn canvas_move(app: &AppWindow, link: &EngineLink, x: f32, y: f32) {
    let drag = SEL.with(|s| s.borrow().drag);
    let (x, y) = (clamp01(x), clamp01(y));
    match drag {
        Some(Drag::Move(start, src)) => change_output(app, link, false, |o, sel| {
            if let Some(s) = o.surfaces.iter_mut().find(|s| s.id == sel.shape) {
                let nx = (src[0] + x - start[0]).clamp(0.0, 1.0 - src[2]);
                let ny = (src[1] + y - start[1]).clamp(0.0, 1.0 - src[3]);
                s.source = [nx, ny, src[2], src[3]];
            }
        }),
        Some(Drag::Resize) => change_output(app, link, false, |o, sel| {
            if let Some(s) = o.surfaces.iter_mut().find(|s| s.id == sel.shape) {
                s.source[2] = (x - s.source[0]).max(0.02);
                s.source[3] = (y - s.source[1]).max(0.02);
            }
        }),
        _ => {}
    }
}

// ── façade : photo ou webcam en fond de l'éditeur de sortie (retour du 13/12) ──────────────────

#[derive(Default)]
struct FacadeView {
    /// source chargée (« photo:<chemin> », « camera:<nom> » ou vide) et sa dernière image
    source: String,
    frame: Option<image::RgbaImage>,
    capture: Option<facade::Capture>,
    /// calage utilisé pour la dernière image affichée
    corners: Option<Quad>,
    /// mode de l'éditeur de sortie : vide, « calib » (calage) ou « wand » (baguette)
    mode: String,
    /// moyenne glissante des images de la webcam (bruit effacé)
    avg: Vec<f32>,
    /// sensibilité du repérage (0..1) ; `None` : 0,5
    sens: Option<f64>,
}

fn facade_sens() -> f64 {
    FACADE.with(|f| f.borrow().sens.unwrap_or(0.5))
}

thread_local! {
    static FACADE: RefCell<FacadeView> = RefCell::new(FacadeView::default());
}

/// Point (u, v) du carré unité envoyé par une homographie.
fn apply_h(m: &[f64; 9], u: f64, v: f64) -> [f64; 2] {
    let w = m[6] * u + m[7] * v + m[8];
    if w.abs() < 1e-12 {
        return [u, v];
    }
    [(m[0] * u + m[1] * v + m[2]) / w, (m[3] * u + m[4] * v + m[5]) / w]
}

/// Image de la façade et calage de l'écran choisi.
fn facade_frame() -> Option<(image::RgbaImage, Quad)> {
    let corners = show_view::current().and_then(|show| SEL.with(|s| current_output(&show.mapping, &s.borrow()).and_then(|o| o.facade.as_ref().map(|f| f.corners))))?;
    FACADE.with(|f| f.borrow().frame.clone()).map(|img| (img, corners))
}

fn set_facade_status(app: &AppWindow, text: String) {
    app.set_map_facade_status(text.into());
}

/// Charge la source de la façade de l'écran choisi si elle a changé, puis l'affiche.
fn facade_refresh(app: &AppWindow, f: Option<&Facade>) {
    let key = match f {
        Some(Facade { photo: Some(p), .. }) => format!("photo:{p}"),
        Some(Facade { camera: Some(c), .. }) => format!("camera:{c}"),
        _ => String::new(),
    };
    let changed = FACADE.with(|v| v.borrow().source != key);
    if changed {
        FACADE.with(|v| {
            let mut v = v.borrow_mut();
            v.capture = None;
            v.frame = None;
            v.avg.clear();
            v.corners = None;
            v.source = key.clone();
            if key.is_empty() {
                v.mode.clear();
            }
        });
        if let Some(path) = key.strip_prefix("photo:") {
            match crate::picture::load(Path::new(path), 1600).and_then(|p| image::load_from_memory(&p.bytes).map(|i| i.to_rgba8()).map_err(|e| e.to_string())) {
                Ok(img) => {
                    FACADE.with(|v| v.borrow_mut().frame = Some(img));
                    set_facade_status(app, crate::lang::tr("Photo de la façade : « Caler » pour poser ses 4 coins sur la mire projetée, puis la baguette ou « Repérer les éléments ».", "Facade photo: “Calibrate” to put its 4 corners on the projected test pattern, then the wand or “Find elements”.").into());
                }
                Err(e) => set_facade_status(app, format!("{} {e}", crate::lang::tr("Photo illisible :", "Unreadable photo:"))),
            }
        } else if let Some(name) = key.strip_prefix("camera:") {
            start_camera(app, name);
        }
    }
    show_facade(app, f.map(|f| f.corners));
}

/// Lance la lecture de la webcam ; chaque image remplace la précédente dans l'éditeur.
fn start_camera(app: &AppWindow, name: &str) {
    let Some(exe) = arklight_live_media::ffmpeg::find() else {
        set_facade_status(app, crate::lang::tr("FFmpeg introuvable : il lit la webcam (page Médias, « Installer FFmpeg »).", "FFmpeg not found: it reads the webcam (Media page, “Install FFmpeg”).").into());
        return;
    };
    let frames = app.as_weak();
    let ends = app.as_weak();
    let source = format!("camera:{name}");
    let source_end = source.clone();
    let started = facade::Capture::start(
        &exe,
        name,
        move |img| {
            let source = source.clone();
            let _ = frames.upgrade_in_event_loop(move |app| {
                // image d'une webcam qu'on ne regarde plus : ignorée
                if FACADE.with(|v| v.borrow().source == source) {
                    FACADE.with(|v| {
                        let mut v = v.borrow_mut();
                        let smooth = facade::accumulate(&mut v.avg, &img);
                        v.frame = Some(smooth);
                    });
                    let corners = show_view::current().and_then(|show| SEL.with(|s| current_output(&show.mapping, &s.borrow()).and_then(|o| o.facade.as_ref().map(|f| f.corners))));
                    show_facade(&app, corners);
                }
            });
        },
        move |err| {
            let _ = ends.upgrade_in_event_loop(move |app| {
                if FACADE.with(|v| v.borrow().source == source_end) {
                    FACADE.with(|v| v.borrow_mut().capture = None);
                    set_facade_status(&app, format!("{} {err}", crate::lang::tr("Webcam :", "Webcam:")));
                }
            });
        },
    );
    match started {
        Ok(c) => {
            FACADE.with(|v| v.borrow_mut().capture = Some(c));
            set_facade_status(app, format!("{} {name}", crate::lang::tr("Webcam :", "Webcam:")));
        }
        Err(e) => set_facade_status(app, format!("{} {e}", crate::lang::tr("Webcam :", "Webcam:"))),
    }
}

/// Image de la façade dans l'éditeur : brute pendant le calage (on y pose les coins), sinon
/// redressée dans le repère de la sortie.
fn show_facade(app: &AppWindow, corners: Option<Quad>) {
    let (frame, mode) = FACADE.with(|v| {
        let v = v.borrow();
        (v.frame.clone(), v.mode.clone())
    });
    app.set_map_facade_on(corners.is_some());
    app.set_map_facade_mode(mode.as_str().into());
    let corners = corners.unwrap_or(facade::FULL);
    let handles: Vec<MapHandle> = if mode == "calib" { corners.iter().map(|p| MapHandle { x: p[0] as f32, y: p[1] as f32 }).collect() } else { Vec::new() };
    app.set_map_facade_corners(ModelRc::from(Rc::new(VecModel::from(handles))));
    let Some(frame) = frame else {
        app.set_map_facade_image(slint::Image::default());
        return;
    };
    let shown = if mode == "calib" { image::imageops::resize(&frame, 640, 360, image::imageops::FilterType::Triangle) } else { facade::warp_to_output(&frame, &corners, 640, 360) };
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(shown.as_raw(), shown.width(), shown.height());
    app.set_map_facade_image(slint::Image::from_rgba8(buffer));
    FACADE.with(|v| v.borrow_mut().corners = Some(corners));
}

/// Cherche les webcams branchées (FFmpeg, en tâche de fond : une seconde environ).
fn find_cameras(app: &AppWindow) {
    let Some(exe) = arklight_live_media::ffmpeg::find() else {
        set_facade_status(app, crate::lang::tr("FFmpeg introuvable : il lit la webcam (page Médias, « Installer FFmpeg »).", "FFmpeg not found: it reads the webcam (Media page, “Install FFmpeg”).").into());
        return;
    };
    set_facade_status(app, crate::lang::tr("Recherche des webcams…", "Looking for webcams…").into());
    let weak = app.as_weak();
    let _ = std::thread::Builder::new().name("webcams".into()).spawn(move || {
        let list = facade::cameras(&exe);
        let _ = weak.upgrade_in_event_loop(move |app| {
            let n = list.len();
            let names: Vec<slint::SharedString> = list.into_iter().map(Into::into).collect();
            app.set_map_cameras(ModelRc::from(Rc::new(VecModel::from(names))));
            set_facade_status(&app, if n == 0 { crate::lang::tr("Aucune webcam trouvée : branche-la puis cherche de nouveau.", "No webcam found: plug it in and search again.").to_string() } else { format!("{n} {}", crate::lang::tr("webcam(s) : choisis-la dans le menu Webcam.", "webcam(s): pick it in the Webcam menu.")) });
        });
    });
}

/// Ajoute des surfaces posées sur des quadrilatères de la sortie ; chacune prend la zone du canvas
/// qui lui correspond (la vidéo plein cadre apparaît « à travers » les éléments).
fn add_surfaces(app: &AppWindow, link: &EngineLink, quads: Vec<Quad>) {
    if quads.is_empty() {
        return;
    }
    change_mapping(app, link, |m, sel| {
        let Some(oi) = m.outputs.iter().position(|o| o.id == sel.output) else { return };
        let mut last = String::new();
        for q in quads {
            let sid = fresh_id(m, "surface");
            let o = &mut m.outputs[oi];
            let n = o.surfaces.len() + 1;
            let (x0, y0) = (q.iter().map(|p| p[0]).fold(1.0, f64::min).clamp(0.0, 1.0), q.iter().map(|p| p[1]).fold(1.0, f64::min).clamp(0.0, 1.0));
            let (x1, y1) = (q.iter().map(|p| p[0]).fold(0.0, f64::max).clamp(0.0, 1.0), q.iter().map(|p| p[1]).fold(0.0, f64::max).clamp(0.0, 1.0));
            let mut s = Surface::rect(&sid, &format!("Élément {n}"), [x0, y0, (x1 - x0).max(0.01), (y1 - y0).max(0.01)], [0.0, 0.0, 1.0, 1.0]);
            s.warp = Warp::Corners { points: q };
            o.surfaces.push(s);
            last = sid;
        }
        sel.shape = last;
    });
}

