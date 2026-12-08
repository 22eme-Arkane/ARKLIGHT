//! Scène ARKLIGHT du show (lot S1 du portage d'ARKLIGHT PC, `docs/SIMULATEUR_PLAN.md`).
//!
//! `Show::stage` garde un **projet ARKLIGHT** (`arklight_core::Project`, en JSON) : placement 3D
//! et réglages physiques des projecteurs de la bibliothèque, objets, grip, ambiance, plan 2D. Le
//! **patch** (`Show::fixtures`) reste la vérité du DMX pour le moteur : les projecteurs de la scène
//! ont les mêmes identifiants, et chaque modification de l'un est reportée dans l'autre.
//!
//! Les projecteurs définis dans le show (lyres, matrices : `show:<id>`) ne sont pas dans la
//! scène : le simulateur les dessine à part, d'après le patch.
//!
//! Édition comme dans ARKLIGHT : un `Document` sur la scène, une `Edit` par geste, le résultat
//! rangé dans le show (une étape d'annulation d'ArkLight, envoyée au moteur).

use crate::engine_link::EngineLink;
use crate::show_view;
use crate::AppWindow;
use arklight_core::Project;
use arklight_core::document::Document;
use arklight_live_protocol::show::{FixturePatch, Show};
use serde_json::{Value, json};
use std::cell::RefCell;

/// Largeur de la scène (m) et hauteur du pont, pour placer un projecteur venu du patch.
pub const STAGE_WIDTH: f64 = 10.0;
pub const TRUSS_HEIGHT: f64 = 5.0;
pub const TRUSS_Z: f64 = -1.0;
/// brume d'une scène neuve (faisceaux visibles)
pub const HAZE: f64 = 0.35;

/// Inclinaison au repos selon la hauteur (angle d'Euler X ; faisceau selon +Z) : au pont, vers
/// le sol et un peu vers le public ; à mi-hauteur, vers le public ; au sol, vers le haut.
pub fn rest_tilt(height: f64) -> f32 {
    if height >= 3.5 {
        1.15
    } else if height >= 1.2 {
        0.2
    } else {
        -0.6
    }
}

/// Position d'un projecteur du patch dans la scène (mètres, y vers le haut, public vers +Z) :
/// la position du plan de la page Lumière (vue de face) et la profondeur.
pub fn place(position: Option<[f64; 2]>, depth: Option<f64>, index: usize, count: usize) -> [f64; 3] {
    let z = depth.filter(|d| d.is_finite()).map(|d| d.clamp(-20.0, 20.0)).unwrap_or(TRUSS_Z);
    match position {
        Some([x, y]) => [(x.clamp(0.0, 1.0) - 0.5) * STAGE_WIDTH, 0.5 + (1.0 - y.clamp(0.0, 1.0)) * (TRUSS_HEIGHT + 0.5), z],
        None => {
            let t = if count <= 1 { 0.5 } else { index as f64 / (count - 1) as f64 };
            [(t - 0.5) * STAGE_WIDTH * 0.8, TRUSS_HEIGHT, z]
        }
    }
}

/// Inverse de `place` : position du plan (0..1, vu de face) et profondeur.
pub fn unplace(p: [f64; 3]) -> ([f64; 2], f64) {
    let x = (p[0] / STAGE_WIDTH + 0.5).clamp(0.0, 1.0);
    let y = (1.0 - (p[1] - 0.5) / (TRUSS_HEIGHT + 0.5)).clamp(0.0, 1.0);
    ([(x * 1000.0).round() / 1000.0, (y * 1000.0).round() / 1000.0], (p[2] * 100.0).round() / 100.0)
}

thread_local! {
    /// image de fond du plan lue une fois : (chemin, data URL, proportions)
    static UNDERLAY: RefCell<Option<(String, String, f64)>> = const { RefCell::new(None) };
}

/// Image de fond du plan (plan de la salle) en data URL, comme l'attend `arklight-plot`.
fn underlay_json(show: &Show) -> Value {
    let Some(u) = show.underlay.as_ref() else { return Value::Null };
    let cached = UNDERLAY.with(|c| c.borrow().as_ref().filter(|(p, _, _)| *p == u.path).map(|(_, url, aspect)| (url.clone(), *aspect)));
    let (url, aspect) = match cached {
        Some(v) => v,
        None => {
            let Ok(bytes) = std::fs::read(&u.path) else { return Value::Null };
            let mime = match std::path::Path::new(&u.path).extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
                Some("png") => "image/png",
                Some("webp") => "image/webp",
                _ => "image/jpeg",
            };
            let size = arklight_live_media::ffmpeg::probe_cached(std::path::Path::new(&u.path)).ok().map(|p| (p.width, p.height));
            let aspect = size.filter(|(w, h)| *w > 0 && *h > 0).map(|(w, h)| w as f64 / h as f64).unwrap_or(1.5);
            let url = arklight_plot::data_url(mime, &bytes);
            UNDERLAY.with(|c| *c.borrow_mut() = Some((u.path.clone(), url.clone(), aspect)));
            (url, aspect)
        }
    };
    json!({ "url": url, "x": u.x, "z": u.z, "width": u.width.max(0.5), "aspect": aspect, "rotation": u.rotation, "opacity": u.opacity.clamp(0.05, 1.0), "floor3d": u.floor3d })
}

/// Scène neuve d'un show qui n'en a pas encore : ambiance d'une scène de concert, objets du show.
fn initial(show: &Show) -> Project {
    let objects: Vec<Value> = show
        .stage_objects
        .iter()
        .map(|o| json!({ "id": o.id, "type": o.kind, "name": o.name, "position": o.position, "rotation": [0.0, o.rotation.to_radians(), 0.0] }))
        .collect();
    serde_json::from_value(json!({
        "name": show.name,
        "environment": { "floor": true, "cyc": false, "stands": false, "haze": HAZE, "ambient": 0.25, "exposure": 1.0 },
        "objects": objects,
        "fixtures": [],
    }))
    .unwrap_or_default()
}

/// Projecteur de la scène créé depuis le patch.
fn fixture_from_patch(show: &Show, f: &FixturePatch, index: usize, count: usize) -> Option<arklight_core::project::Fixture> {
    let ty = arklight_core::library().fixture(&f.fixture)?;
    let pos = place(f.position, f.depth, index, count);
    let mut settings = f.onboard.clone();
    settings.insert("universe".into(), json!(f.universe.unwrap_or(show.dmx.universe)));
    settings.insert("dmxAddress".into(), json!(f.address));
    if !f.mode.is_empty() {
        settings.insert("dmxMode".into(), json!(f.mode));
    }
    settings.entry("source").or_insert_with(|| json!("dmx"));
    // Astera : câble DMX branché (sinon le projecteur reste en mode autonome)
    settings.entry("wired").or_insert_with(|| json!(true));
    settings.entry("crmxLinked").or_insert_with(|| json!(false));
    let mut fx: arklight_core::project::Fixture = serde_json::from_value(json!({
        "id": f.id, "type": f.fixture, "name": f.name, "position": pos,
        "rotation": [rest_tilt(pos[1]), 0.0, 0.0], "settings": settings, "state": { "power": true },
    }))
    .ok()?;
    fx.apply_defaults(ty);
    Some(fx)
}

/// Projet ARKLIGHT de la scène : celui du show (ou une scène neuve), accordé au patch, avec
/// l'image de fond du plan.
pub fn project_of(show: &Show) -> Project {
    let mut p: Project = show.stage.clone().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_else(|| initial(show));
    p.name = show.name.clone();
    // séquences et plans (S8) : une scène d'avant les plans est « Séquence 1 › Plan 1 », avec des
    // identifiants fixes pour qu'ils restent les mêmes d'une lecture à l'autre
    if !p.extra.get("sequences").and_then(Value::as_array).is_some_and(|s| !s.is_empty()) {
        p.extra.insert("sequences".into(), json!([{ "id": "s1", "name": "Séquence 1", "plans": [{ "id": "p1", "name": "Plan 1", "scene": null }] }]));
        p.extra.insert("current".into(), json!({ "seq": "s1", "plan": "p1" }));
    }
    let lib = arklight_core::library();
    let count = show.fixtures.len();
    let mut kept = Vec::new();
    for (i, f) in show.fixtures.iter().enumerate().filter(|(_, f)| lib.fixture(&f.fixture).is_some()) {
        match p.fixtures.iter().position(|x| x.id == f.id) {
            // déjà dans la scène : le patch donne l'adresse, l'univers, le mode et le nom
            Some(k) if p.fixtures[k].type_id == f.fixture => {
                let mut x = p.fixtures.remove(k);
                x.name = f.name.clone();
                x.settings.universe = Some(f.universe.unwrap_or(show.dmx.universe) as u32);
                x.settings.dmx_address = Some(f.address as u32);
                if !f.mode.is_empty() {
                    x.settings.dmx_mode = Some(f.mode.clone());
                }
                kept.push(x);
            }
            other => {
                if let Some(k) = other {
                    p.fixtures.remove(k);
                }
                if let Some(x) = fixture_from_patch(show, f, i, count) {
                    kept.push(x);
                }
            }
        }
    }
    // projecteurs retirés du patch : retirés de la scène
    p.fixtures = kept;
    let plot = p.extra.entry("plot").or_insert_with(|| json!({}));
    if let Value::Object(m) = plot {
        m.insert("underlay".into(), underlay_json(show));
    }
    p
}

/// La scène telle qu'elle est rangée dans le show (sans l'image de fond, reprise du fichier).
fn stored(project: &Project) -> Option<Value> {
    let mut v = serde_json::to_value(project).ok()?;
    if let Some(plot) = v.get_mut("plot").and_then(Value::as_object_mut) {
        plot.remove("underlay");
    }
    if let Some(m) = v.as_object_mut() {
        m.remove("name");
    }
    // les autres plans non plus ne gardent pas l'image de fond (elle appartient au show)
    if let Some(seqs) = v.get_mut("sequences").and_then(Value::as_array_mut) {
        for s in seqs {
            let Some(plans) = s.get_mut("plans").and_then(Value::as_array_mut) else { continue };
            for p in plans {
                if let Some(plot) = p.get_mut("scene").and_then(|s| s.get_mut("plot")).and_then(Value::as_object_mut) {
                    plot.remove("underlay");
                }
            }
        }
    }
    Some(v)
}

/// Projecteurs rangés dans les autres plans du projet (absents du patch tant que leur plan n'est pas
/// ouvert : ils gardent leurs groupes).
fn in_other_plans(project: &Project) -> Vec<String> {
    let mut ids = Vec::new();
    for s in project.extra.get("sequences").and_then(Value::as_array).into_iter().flatten() {
        for p in s.get("plans").and_then(Value::as_array).into_iter().flatten() {
            for f in p.get("scene").and_then(|s| s.get("fixtures")).and_then(Value::as_array).into_iter().flatten() {
                if let Some(id) = f.get("id").and_then(Value::as_str) {
                    ids.push(id.to_owned());
                }
            }
        }
    }
    ids
}

/// Range la scène dans le show et reporte ses projecteurs dans le patch : ajoutés, retirés,
/// adresse / univers / mode, position du plan de la page Lumière.
pub fn apply_to_show(show: &mut Show, project: &Project) {
    let lib = arklight_core::library();
    // retirés de la scène : retirés du patch (et des groupes)
    let ids: Vec<&str> = project.fixtures.iter().map(|f| f.id.as_str()).collect();
    let gone: Vec<String> = show.fixtures.iter().filter(|f| lib.fixture(&f.fixture).is_some() && !ids.contains(&f.id.as_str())).map(|f| f.id.clone()).collect();
    show.fixtures.retain(|f| !gone.contains(&f.id));
    // retirés pour de bon (pas seulement rangés dans un autre plan) : retirés des groupes
    let elsewhere = in_other_plans(project);
    for g in &mut show.groups {
        g.fixtures.retain(|id| !gone.contains(id) || elsewhere.contains(id));
    }
    for x in &project.fixtures {
        let (position, depth) = unplace(x.position);
        let universe = x.settings.universe.map(|u| u.min(u16::MAX as u32) as u16);
        let address = x.settings.dmx_address.map(|a| a.clamp(1, 512) as u16);
        match show.fixtures.iter_mut().find(|f| f.id == x.id) {
            Some(f) => {
                f.name = x.name.clone();
                f.position = Some(position);
                f.depth = Some(depth);
                if let Some(a) = address {
                    f.address = a;
                }
                if universe.is_some() && universe != Some(show.dmx.universe) {
                    f.universe = universe;
                }
                if let Some(m) = &x.settings.dmx_mode {
                    f.mode = m.clone();
                }
            }
            None => show.fixtures.push(FixturePatch {
                id: x.id.clone(),
                name: x.name.clone(),
                fixture: x.type_id.clone(),
                mode: x.settings.dmx_mode.clone().unwrap_or_default(),
                address: address.unwrap_or(1),
                universe: universe.filter(|u| *u != show.dmx.universe),
                position: Some(position),
                depth: Some(depth),
                ..Default::default()
            }),
        }
    }
    // image de fond réglée sur le plan (largeur, place, rotation, opacité, calage) : dans le show
    match project.extra.get("plot").and_then(|p| p.get("underlay")) {
        Some(Value::Null) => show.underlay = None,
        Some(u) if u.is_object() => {
            if let Some(su) = show.underlay.as_mut() {
                let n = |k: &str, d: f64| u.get(k).and_then(Value::as_f64).unwrap_or(d);
                su.x = n("x", su.x);
                su.z = n("z", su.z);
                su.width = n("width", su.width).max(0.5);
                su.rotation = n("rotation", su.rotation);
                su.opacity = n("opacity", su.opacity).clamp(0.05, 1.0);
                su.floor3d = u.get("floor3d").and_then(Value::as_bool).unwrap_or(su.floor3d);
            }
        }
        _ => {}
    }
    show.stage = stored(project);
    // les objets vivent désormais dans la scène
    show.stage_objects.clear();
}

/// Modifie la scène comme ARKLIGHT (une `Edit` par geste) ; le résultat est rangé dans le show.
/// Renvoie ce que rend `f` (l'identifiant d'un élément créé…).
pub fn edit<R>(app: &AppWindow, link: &EngineLink, f: impl FnOnce(&mut Document) -> R) -> Option<R> {
    let show = show_view::current()?;
    let mut doc = Document::new(project_of(&show), None);
    let out = f(&mut doc);
    let project = doc.project;
    show_view::edit_pub(app, link, |s| apply_to_show(s, &project));
    Some(out)
}

/// Comme [`edit`], mais la scène n'est rangée dans le show que si `f` dit l'avoir changée (un outil
/// qui ne fait que lire ne crée pas d'étape d'annulation).
pub fn edit_if<R>(app: &AppWindow, link: &EngineLink, f: impl FnOnce(&mut Document) -> (R, bool)) -> Option<R> {
    let show = show_view::current()?;
    let mut doc = Document::new(project_of(&show), None);
    let (out, changed) = f(&mut doc);
    if changed {
        let project = doc.project;
        show_view::edit_pub(app, link, |s| apply_to_show(s, &project));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use arklight_core::document::{Changes, Edit};

    /// La scène rangée dans le show se relit telle quelle (ambiance, objets, rotations).
    #[test]
    fn stage_reads_back() {
        let mut show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        let mut doc = Document::new(project_of(&show), None);
        let mut m = serde_json::Map::new();
        m.insert("ambient".into(), json!(0.3));
        m.insert("cyc".into(), json!(false));
        doc.apply(Edit::Environment(m));
        apply_to_show(&mut show, &doc.project);
        let stored = show.stage.clone().expect("scène");
        let back: Result<Project, _> = serde_json::from_value(stored);
        assert!(back.is_ok(), "{:?}", back.err());
        let p = project_of(&show);
        assert_eq!(p.environment.ambient, 0.3);
        assert!(!p.environment.cyc);
    }

    /// Un show sans scène en reçoit une depuis le patch ; une modification de la scène revient
    /// dans le patch (position, adresse), un projecteur ajouté dans la scène entre au patch, un
    /// projecteur retiré en sort ; les objets passent dans la scène.
    #[test]
    fn stage_and_patch_stay_in_step() {
        let mut show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        show.stage_objects.push(arklight_live_protocol::show::StageObject { id: "obj1".into(), kind: "riser".into(), name: "Praticable".into(), position: [1.0, 0.0, 2.0], rotation: 0.0 });
        let lib = arklight_core::library();
        let library_ids: Vec<String> = show.fixtures.iter().filter(|f| lib.fixture(&f.fixture).is_some()).map(|f| f.id.clone()).collect();
        assert!(!library_ids.is_empty());
        let p = project_of(&show);
        assert_eq!(p.fixtures.iter().map(|f| f.id.clone()).collect::<Vec<_>>(), library_ids);
        assert_eq!(p.objects.len(), 1);
        let first = library_ids[0].clone();
        let mut doc = Document::new(p, None);
        doc.apply(Edit::UpdateFixture { id: first.clone(), changes: Changes { position: Some([2.0, 3.0, 1.5]), ..Changes::default() } });
        let mut settings = serde_json::Map::new();
        settings.insert("dmxAddress".into(), json!(300));
        doc.apply(Edit::UpdateFixture { id: first.clone(), changes: Changes { settings: Some(settings), ..Changes::default() } });
        let added = doc.apply(Edit::AddFixture { type_id: "astera.titan".into(), position: [0.0, 4.0, 0.0], rotation: [0.0; 3], name: Some("Titan neuf".into()), settings: serde_json::Map::new() }).expect("id");
        let last = library_ids.last().cloned().expect("dernier");
        doc.apply(Edit::RemoveFixtures(vec![last.clone()]));
        apply_to_show(&mut show, &doc.project);
        let f = show.fixtures.iter().find(|f| f.id == first).expect("premier");
        assert_eq!(f.address, 300);
        assert_eq!(f.depth, Some(1.5));
        assert!(show.fixtures.iter().any(|f| f.id == added && f.fixture == "astera.titan"));
        assert!(!show.fixtures.iter().any(|f| f.id == last));
        assert!(show.stage_objects.is_empty() && show.stage.is_some());
        // relu : la scène rangée redonne le même placement, et l'objet
        let again = project_of(&show);
        assert_eq!(again.fixtures.iter().find(|f| f.id == first).map(|f| f.position), Some([2.0, 3.0, 1.5]));
        assert_eq!(again.objects.len(), 1);
        assert!(serde_json::to_string(&show).expect("json").len() < 200_000, "la scène rangée reste légère");
    }
}
