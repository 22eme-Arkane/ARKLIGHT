//! Séquences et plans du simulateur (lot S8, `docs/SIMULATEUR_PLAN.md`), repris d'ARKLIGHT : un
//! projet contient des séquences, chacune ses plans ; chaque plan a son propre plan de feu
//! (projecteurs, grip, décor, ambiance, plan 2D). Le travail est fait par `arklight_core::plans`
//! (le `Document` d'ARKLIGHT) sur la scène du show (`Show::stage`).
//!
//! Le plan ouvert est la scène du show : ses projecteurs sont dans le patch (et pilotés par le
//! moteur) ; ceux des autres plans attendent dans la scène, hors du patch, et y reviennent (même
//! identifiant, mêmes groupes) quand leur plan s'ouvre. Chaque geste est une étape d'annulation.

use crate::engine_link::EngineLink;
use crate::lang::tr;
use crate::{AppWindow, SimPlanCard, SimPlans, SimSeqRow};
use arklight_core::document::Document;
use arklight_core::plans::{SequenceInfo, Start};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Taille des vignettes des plans (pixels, 16/9).
const THUMB_W: u32 = 192;
const THUMB_H: u32 = 108;

thread_local! {
    /// vignettes déjà décodées (adresse data URL → image)
    static THUMBS: RefCell<HashMap<String, slint::Image>> = RefCell::new(HashMap::new());
}

/// Vignette d'une image de la vue 3D : recadrée au centre en 16/9, réduite par moyenne, en PNG
/// (data URL, comme les vignettes d'ARKLIGHT).
pub fn thumbnail(rgba: &[u8], w: u32, h: u32) -> Option<String> {
    if w == 0 || h == 0 || rgba.len() < (w * h * 4) as usize {
        return None;
    }
    let (cw, ch) = if w * 9 > h * 16 { (h * 16 / 9, h) } else { (w, w * 9 / 16) };
    let (x0, y0) = ((w - cw) / 2, (h - ch) / 2);
    let mut out = vec![0u8; (THUMB_W * THUMB_H * 4) as usize];
    for ty in 0..THUMB_H {
        for tx in 0..THUMB_W {
            let (sx0, sx1) = (x0 + tx * cw / THUMB_W, x0 + ((tx + 1) * cw / THUMB_W).max(tx * cw / THUMB_W + 1));
            let (sy0, sy1) = (y0 + ty * ch / THUMB_H, y0 + ((ty + 1) * ch / THUMB_H).max(ty * ch / THUMB_H + 1));
            let mut acc = [0u32; 3];
            let mut n = 0u32;
            for y in sy0..sy1.min(h) {
                for x in sx0..sx1.min(w) {
                    let i = ((y * w + x) * 4) as usize;
                    for k in 0..3 {
                        acc[k] += rgba[i + k] as u32;
                    }
                    n += 1;
                }
            }
            let o = ((ty * THUMB_W + tx) * 4) as usize;
            for k in 0..3 {
                out[o + k] = (acc[k] / n.max(1)) as u8;
            }
            out[o + 3] = 255;
        }
    }
    let mut png = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png, THUMB_W, THUMB_H);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().ok()?;
        w.write_image_data(&out).ok()?;
    }
    Some(format!("data:image/png;base64,{}", arklight_ai::base64_encode(&png)))
}

/// Image d'une vignette (PNG en data URL), décodée une fois.
fn thumb_image(url: &str) -> Option<slint::Image> {
    if let Some(img) = THUMBS.with_borrow(|t| t.get(url).cloned()) {
        return Some(img);
    }
    let data = arklight_ai::base64_decode(url.strip_prefix("data:image/png;base64,")?)?;
    let mut reader = png::Decoder::new(std::io::Cursor::new(data)).read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buf[..(w * h * 4) as usize].to_vec(),
        png::ColorType::Rgb => buf[..(w * h * 3) as usize].chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        _ => return None,
    };
    let img = slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(&rgba, w, h));
    THUMBS.with_borrow_mut(|t| {
        if t.len() > 200 {
            t.clear();
        }
        t.insert(url.to_owned(), img.clone());
    });
    Some(img)
}

/// Nom d'une séquence ou d'un plan dans la langue de l'interface (« Séquence 2 » → « Sequence 2 »).
fn shown(name: &str) -> String {
    if !crate::lang::english() {
        return name.to_owned();
    }
    for (fr, en) in [("Séquence ", "Sequence "), ("Plan ", "Shot ")] {
        if let Some(n) = name.strip_prefix(fr).filter(|n| n.parse::<u32>().is_ok()) {
            return format!("{en}{n}");
        }
    }
    name.to_owned()
}

/// Séquences et plans de la scène du show.
fn info() -> Option<(Vec<SequenceInfo>, String)> {
    let show = crate::show_view::current()?;
    let doc = Document::new(crate::stage::project_of(&show), None);
    Some((doc.plan_info(), doc.current_plan_id()))
}

/// Met à jour le sélecteur de plan et la fenêtre « Séquences et plans… ».
pub fn refresh(app: &AppWindow) {
    let Some((seqs, current)) = info() else { return };
    let g = app.global::<SimPlans>();
    let mut list = Vec::new();
    let mut index = 0;
    for s in &seqs {
        for p in &s.plans {
            if p.id == current {
                index = list.len();
                g.set_label(format!("{} › {}", shown(&s.name), shown(&p.name)).into());
            }
            list.push(slint::SharedString::from(format!("{} › {}", shown(&s.name), shown(&p.name))));
        }
    }
    g.set_list(ModelRc::from(Rc::new(VecModel::from(list))));
    g.set_index(index as i32);
    if !g.get_open() {
        return;
    }
    let live = crate::simulator::thumbnail();
    let rows: Vec<SimSeqRow> = seqs
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let plans: Vec<SimPlanCard> = s
                .plans
                .iter()
                .map(|p| {
                    let url = if p.current { live.clone().or_else(|| p.thumbnail.clone()) } else { p.thumbnail.clone() };
                    let image = url.as_deref().and_then(thumb_image);
                    let sub = format!("{} {} · {} {}", p.fixtures, tr("projecteur(s)", "fixture(s)"), p.objects, tr("objet(s)", "object(s)"));
                    SimPlanCard { id: p.id.as_str().into(), name: shown(&p.name).into(), sub: sub.into(), has_thumb: image.is_some(), thumb: image.unwrap_or_default(), current: p.current }
                })
                .collect();
            SimSeqRow { id: s.id.as_str().into(), name: shown(&s.name).into(), index: i as i32, plans: ModelRc::from(Rc::new(VecModel::from(plans))) }
        })
        .collect();
    g.set_seqs(ModelRc::from(Rc::new(VecModel::from(rows))));
}

fn start(arg: &str) -> Start {
    match arg {
        "decor" => Start::Decor,
        "empty" => Start::Empty,
        _ => Start::Copy,
    }
}

/// Le plan qu'on quitte garde la vignette de sa vue 3D.
fn keep_thumb(doc: &mut Document) {
    if let Some(t) = crate::simulator::thumbnail() {
        let cur = doc.current_plan_id();
        doc.set_plan_thumbnail(&cur, &t);
    }
}

/// Une modification des plans, rangée dans le show (une étape d'annulation) ; vrai si faite.
fn change(app: &AppWindow, link: &EngineLink, f: impl FnOnce(&mut Document) -> bool) -> bool {
    let mut switched = false;
    let done = crate::stage::edit_if(app, link, |doc| {
        let before = doc.current_plan_id();
        keep_thumb(doc);
        let ok = f(doc);
        switched = ok && doc.current_plan_id() != before;
        (ok, ok)
    })
    .unwrap_or(false);
    if switched {
        crate::simulator::forget_thumbnail();
    }
    if done {
        crate::sim_panels::refresh(app);
    }
    done
}

/// Nom actuel d'une séquence ou d'un plan.
fn name_of(id: &str) -> String {
    info().map(|(seqs, _)| seqs.into_iter().find_map(|s| if s.id == id { Some(s.name) } else { s.plans.into_iter().find(|p| p.id == id).map(|p| p.name) }).unwrap_or_default()).unwrap_or_default()
}

/// Gestes de la barre et de la fenêtre « Séquences et plans… ».
pub fn act(app: &AppWindow, link: &EngineLink, what: &str, id: &str, arg: &str) {
    let g = app.global::<SimPlans>();
    match what {
        "show" => {
            g.set_open(true);
            refresh(app);
        }
        "close" => g.set_open(false),
        "pick" => {
            let target = info().and_then(|(seqs, _)| seqs.into_iter().flat_map(|s| s.plans).nth(arg.parse::<usize>().ok()?).map(|p| p.id));
            if let Some(target) = target {
                change(app, link, |d| d.switch_plan(&target));
            }
        }
        "open" => {
            change(app, link, |d| d.switch_plan(id));
            if arg != "stay" {
                g.set_open(false);
            }
        }
        "prev" | "next" => {
            change(app, link, |d| d.step_plan(what == "next"));
        }
        "new-plan" => {
            let seq = (!id.is_empty()).then_some(id);
            change(app, link, |d| d.new_plan_in(seq, start(arg)).is_some());
        }
        "new-seq" => {
            change(app, link, |d| d.new_sequence(start(arg)).is_some());
        }
        "rename" | "seq-rename" => {
            let title = if what == "rename" { tr("Renommer le plan (ex. « Plan 3 — contrechamp »)", "Rename the shot (e.g. “Shot 3 — reverse”)") } else { tr("Renommer la séquence (ex. « Séq. 12 — INT. CAFÉ — NUIT »)", "Rename the sequence (e.g. “Seq. 12 — INT. CAFÉ — NIGHT”)") };
            crate::ask_name(app, "sim_plan", id, &slint::SharedString::from(title), &name_of(id));
        }
        "duplicate" => {
            change(app, link, |d| d.duplicate_plan(id));
        }
        "move" => {
            let (seq, at) = arg.split_once(':').unwrap_or((arg, "end"));
            change(app, link, |d| d.move_plan(id, Some(seq), at.parse().ok()));
        }
        "seq-move" => {
            if let Ok(i) = arg.parse::<i32>() {
                change(app, link, |d| d.move_sequence(id, i.max(0) as usize));
            }
        }
        "delete" | "seq-delete" => {
            let name = name_of(id);
            let ok = change(app, link, |d| if what == "delete" { d.remove_plan(id) } else { d.remove_sequence(id) });
            let msg = match (ok, what) {
                (true, "delete") => format!("{} « {name} » {}", tr("Plan", "Shot"), tr("supprimé (Ctrl+Z pour l'annuler)", "deleted (Ctrl+Z to undo)")),
                (true, _) => format!("{} « {name} » {}", tr("Séquence", "Sequence"), tr("supprimée (Ctrl+Z pour l'annuler)", "deleted (Ctrl+Z to undo)")),
                (false, _) => tr("Le projet garde au moins un plan", "The project keeps at least one shot").to_owned(),
            };
            app.set_engine_error(msg.into());
        }
        _ => {}
    }
    if g.get_open() {
        refresh(app);
    }
}

/// Réponse à « Renommer… » (fenêtre de saisie d'un nom).
pub fn rename(app: &AppWindow, link: &EngineLink, id: &str, name: &str) {
    change(app, link, |d| d.rename_plan(id, name));
    if app.global::<SimPlans>().get_open() {
        refresh(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{apply_to_show, project_of};
    use arklight_live_protocol::show::Show;

    /// Un nouveau plan vide sort ses projecteurs du patch ; revenir au premier plan les y remet,
    /// avec leurs groupes ; l'image de fond n'est pas recopiée dans les plans rangés.
    #[test]
    fn plans_swap_the_patch_and_keep_groups() {
        let mut show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        let lib = arklight_core::library();
        let in_stage: Vec<String> = show.fixtures.iter().filter(|f| lib.fixture(&f.fixture).is_some()).map(|f| f.id.clone()).collect();
        assert!(!in_stage.is_empty());
        let grouped = show.groups.iter().find(|g| g.fixtures.iter().any(|id| in_stage.contains(id))).map(|g| g.id.clone());
        let mut doc = Document::new(project_of(&show), None);
        assert_eq!(doc.plan_info().len(), 1);
        let first = doc.current_plan_id();
        assert!(doc.new_plan(Start::Empty).is_some());
        apply_to_show(&mut show, &doc.project);
        assert!(show.fixtures.iter().all(|f| !in_stage.contains(&f.id)), "plan vide : projecteurs de la scène hors du patch");
        let stored = show.stage.clone().expect("scène").to_string();
        assert!(!stored.contains("data:image"), "image de fond rangée dans un plan");
        let mut doc = Document::new(project_of(&show), None);
        assert_eq!(doc.plan_info()[0].plans.len(), 2);
        assert!(doc.switch_plan(&first));
        apply_to_show(&mut show, &doc.project);
        for id in &in_stage {
            assert!(show.fixtures.iter().any(|f| &f.id == id), "{id} revenu au patch");
        }
        if let Some(g) = grouped {
            let g = show.groups.iter().find(|x| x.id == g).expect("groupe");
            assert!(g.fixtures.iter().any(|id| in_stage.contains(id)), "groupe gardé");
        }
    }

    /// Projets d'exemple d'ARKLIGHT (tournage de nuit, clip) devenus des shows d'ArkLight
    /// (`shows/exemple-*.json`). À relancer si ARKLIGHT change ses exemples :
    /// `cargo test -p arklight-live-ui make_examples -- --ignored`.
    #[test]
    #[ignore]
    fn make_examples() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ARKLIGHT PC/rust/crates/arklight-core/tests/data");
        for (file, name, out) in [("demo-night.json", "Exemple — tournage de nuit", "exemple-tournage-de-nuit.json"), ("demo-clip.json", "Exemple — clip", "exemple-clip.json")] {
            let text = std::fs::read_to_string(data.join(file)).expect("exemple d'ARKLIGHT");
            let mut project = arklight_core::Project::from_json(&text).expect("projet");
            // projecteurs réglés à la main (pas de console sur un tournage) : l'état propre de
            // chaque projecteur, même quand le moteur envoie son DMX
            let manual = |v: &mut serde_json::Value| {
                for f in v.get_mut("fixtures").and_then(serde_json::Value::as_array_mut).into_iter().flatten() {
                    f["settings"]["source"] = serde_json::json!("manual");
                    // Astera : ni câble ni CRMX, en autonome (leur propre couleur)
                    if f["type"].as_str().is_some_and(|t| t.starts_with("astera.")) {
                        f["settings"]["wired"] = serde_json::json!(false);
                        f["settings"]["crmxLinked"] = serde_json::json!(false);
                    }
                }
            };
            let mut v = serde_json::to_value(&project).expect("json");
            manual(&mut v);
            for s in v.get_mut("sequences").and_then(serde_json::Value::as_array_mut).into_iter().flatten() {
                for p in s.get_mut("plans").and_then(serde_json::Value::as_array_mut).into_iter().flatten() {
                    if let Some(scene) = p.get_mut("scene").filter(|x| x.is_object()) {
                        manual(scene);
                    }
                    if let Some(m) = p.as_object_mut() {
                        m.remove("thumbnail");
                    }
                }
            }
            if let Some(m) = v.as_object_mut() {
                for k in ["thumbnail", "savedAt", "_session"] {
                    m.remove(k);
                }
            }
            project = serde_json::from_value(v).expect("projet relu");
            let mut show = Show::empty(name);
            apply_to_show(&mut show, &project);
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../shows").join(out);
            std::fs::write(&path, serde_json::to_string_pretty(&show).expect("show")).expect("écriture");
            println!("{} : {} projecteurs, {} plans", path.display(), show.fixtures.len(), Document::new(project_of(&show), None).plan_info().iter().map(|s| s.plans.len()).sum::<usize>());
        }
    }

    /// Les exemples s'ouvrent avec leurs plans et leurs projecteurs allumés sans console.
    #[test]
    fn examples_open_with_their_plans() {
        for (text, plans) in [(include_str!("../../shows/exemple-tournage-de-nuit.json"), 1), (include_str!("../../shows/exemple-clip.json"), 3)] {
            let show: Show = serde_json::from_str(text).expect("show");
            let project = project_of(&show);
            assert!(!project.fixtures.is_empty());
            assert_eq!(Document::new(project.clone(), None).plan_info().iter().map(|s| s.plans.len()).sum::<usize>(), plans);
            let dmx: arklight_core::engine::Universes = show.fixtures.iter().map(|f| (f.universe.unwrap_or(show.dmx.universe) as u32, [0u8; 512])).collect();
            let live = dmx.keys().copied().collect();
            let mut lights = arklight_core::engine::Lights::default();
            // les Astera cherchent leur entrée quelques secondes avant de passer en autonome
            for t in 0..30 {
                lights.update(&project.fixtures, &arklight_core::engine::Ctx { dmx: &dmx, live: &live, time: t as f64 * 0.5 });
            }
            let lit = project.fixtures.iter().filter(|f| lights.get(&f.id).is_some_and(|l| l.average().iter().any(|v| *v > 0.01))).count();
            assert!(lit * 2 > project.fixtures.len(), "{lit} / {} allumés", project.fixtures.len());
        }
    }

    /// Vignette : PNG 16/9 relu en image.
    #[test]
    fn thumbnail_round_trip() {
        let (w, h) = (64u32, 48u32);
        let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % 255) as u8, 40, 200, 255]).collect();
        let url = thumbnail(&px, w, h).expect("vignette");
        let img = thumb_image(&url).expect("image");
        assert_eq!((img.size().width, img.size().height), (THUMB_W, THUMB_H));
    }
}
