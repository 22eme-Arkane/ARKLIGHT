//! Plan de feu 2D du simulateur (bouton « Plan 2D ») : l'éditeur du plan d'ARKLIGHT
//! (`arklight-plot`), porté depuis `arklight-desktop/src/plot_view.rs` : outils de dessin (formes,
//! textes, flèches, cotes), sélection et déplacement des projecteurs et des objets, réglages de
//! l'élément choisi (couleur, remplissage, pointillés, trait, hauteur du volume 3D), affichage du
//! plan, fond et cartouche, calage de l'image de fond par deux points, impression (plan, liste du
//! matériel, patch).
//!
//! Le geste modifie la scène affichée ; il entre dans le show (et l'historique) au relâché.

use crate::AppWindow;
use crate::engine_link::EngineLink;
use arklight_core::Project;
use arklight_core::document::{Document, Edit};
use arklight_plot::{Ctx as EdCtx, EditOp, Editor, Handle, ItemChange, Key as EdKey, Modifiers, PlotItem, PlotOptions, Selection, Tool, View, apply_op, edit_item, kind_name, plot_item};
use serde_json::Value;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;

/// Réglages d'affichage du plan, dans l'ordre du menu « Affichage du plan ».
pub const PLOT_FLAGS: [&str; 20] = [
    "names", "fixtures", "addresses", "supports", "beams", "grid", "underlay", "stands", "grip", "sandbags", "studio", "annotations", "people", "animals", "vehicles", "furniture", "set", "outdoor", "props", "filmset",
];

fn flag<'a>(o: &'a mut PlotOptions, key: &str) -> Option<&'a mut bool> {
    Some(match key {
        "names" => &mut o.names,
        "fixtures" => &mut o.fixtures,
        "addresses" => &mut o.addresses,
        "supports" => &mut o.supports,
        "beams" => &mut o.beams,
        "grid" => &mut o.grid,
        "underlay" => &mut o.underlay,
        "stands" => &mut o.stands,
        "grip" => &mut o.grip,
        "sandbags" => &mut o.sandbags,
        "studio" => &mut o.studio,
        "annotations" => &mut o.annotations,
        "people" => &mut o.people,
        "animals" => &mut o.animals,
        "vehicles" => &mut o.vehicles,
        "furniture" => &mut o.furniture,
        "set" => &mut o.set,
        "outdoor" => &mut o.outdoor,
        "props" => &mut o.props,
        "filmset" => &mut o.filmset,
        _ => return None,
    })
}

/// État de l'éditeur du plan.
#[derive(Default)]
struct Plan {
    editor: Editor,
    options: PlotOptions,
    /// élément du plan choisi (forme, texte, flèche…)
    plot_id: Option<String>,
    /// bouton gauche enfoncé sur le plan (geste de l'éditeur)
    down: Option<Modifiers>,
    /// scène modifiée depuis le dernier enregistrement dans le show
    changed: bool,
}

thread_local! {
    static PLAN: RefCell<Plan> = RefCell::new(Plan::default());
}

/// Textes du plan traduits (dictionnaire d'ARKLIGHT).
pub fn translate(s: &str) -> String {
    crate::lang::t(s)
}

/// Sélection de la page vue par l'éditeur.
fn selection_of(project: &Project, ids: &[String], plot_id: Option<String>) -> Selection {
    Selection {
        fixtures: ids.iter().filter(|id| project.fixtures.iter().any(|f| &f.id == *id)).cloned().collect(),
        object_id: ids.iter().find(|id| project.objects.iter().any(|o| &o.id == *id)).cloned(),
        plot_id,
    }
}

/// Ce que le plan dessine en plus de la scène : réglages d'affichage, sélection, poignées, tracé en
/// cours, cadre de sélection.
pub struct Decor {
    pub options: PlotOptions,
    pub sel: Selection,
    pub handles: Vec<Handle>,
    pub preview: Option<PlotItem>,
    pub marquee: Option<String>,
}

pub fn decor(project: &Project, view: View, ids: &[String]) -> Decor {
    PLAN.with_borrow(|p| {
        let sel = selection_of(project, ids, p.plot_id.clone());
        let handles = p.editor.handles(&EdCtx { project, view, options: &p.options, sel: &sel });
        Decor { options: p.options.clone(), sel, handles, preview: p.editor.preview(), marquee: p.editor.marquee_svg(&view) }
    })
}

/// Réglages d'affichage du plan (exports).
pub fn options() -> PlotOptions {
    PLAN.with_borrow(|p| p.options.clone())
}

/// Appelle l'éditeur avec le contexte de la scène, puis applique ce qu'il demande.
fn with_editor(app: &AppWindow, f: impl FnOnce(&mut Editor, &EdCtx) -> Vec<EditOp>) -> bool {
    let ops = crate::simulator::with_plan(|project, view, ids| {
        PLAN.with_borrow_mut(|p| {
            let sel = selection_of(project, ids, p.plot_id.clone());
            let ctx = EdCtx { project, view: *view, options: &p.options, sel: &sel };
            f(&mut p.editor, &ctx)
        })
    });
    apply_ops(app, ops)
}

/// Applique les opérations de l'éditeur à la scène affichée : sélection, projecteurs et objets
/// (modifications du `Document` d'ARKLIGHT), éléments du plan.
fn apply_ops(app: &AppWindow, ops: Vec<EditOp>) -> bool {
    if ops.is_empty() {
        return false;
    }
    let mut chosen = None;
    let mut changed = false;
    for op in ops {
        match op {
            EditOp::Select(s) => {
                let mut ids = s.fixtures;
                ids.extend(s.object_id);
                PLAN.with_borrow_mut(|p| p.plot_id = s.plot_id);
                chosen = Some(ids);
            }
            EditOp::Doc(e) => {
                crate::simulator::with_plan(|project, _, _| {
                    let mut doc = Document::new(std::mem::take(project), None);
                    doc.apply(e);
                    *project = doc.project;
                });
                changed = true;
            }
            op => {
                crate::simulator::with_plan(|project, _, _| {
                    if let Some(plot) = apply_op(project.extra.get("plot"), &op) {
                        let mut doc = Document::new(std::mem::take(project), None);
                        doc.apply(Edit::Plot { plot, key: op.history_key(), label: op.label() });
                        *project = doc.project;
                    }
                });
                changed = true;
            }
        }
    }
    if changed {
        PLAN.with_borrow_mut(|p| p.changed = true);
    }
    if let Some(ids) = chosen {
        crate::simulator::select(app, ids);
        crate::sim_panels::refresh(app);
    }
    refresh(app);
    true
}

/// La scène modifiée entre dans le show (une étape d'annulation).
fn commit(app: &AppWindow, link: &EngineLink) {
    if !PLAN.with_borrow_mut(|p| std::mem::take(&mut p.changed)) {
        return;
    }
    let project = crate::simulator::project();
    crate::stage::edit(app, link, move |doc| doc.project = project);
    crate::sim_panels::refresh(app);
    refresh(app);
}

/// Un geste de l'éditeur est en cours (bouton gauche enfoncé sur le plan).
pub fn active() -> bool {
    PLAN.with_borrow(|p| p.down.is_some())
}

/// Bouton gauche enfoncé, déplacé, relâché sur le plan (pixels de la vue).
pub fn down(app: &AppWindow, x: f32, y: f32, ctrl: bool, shift: bool) -> bool {
    let m = Modifiers { ctrl, shift };
    let p = crate::simulator::plan_point(x, y);
    PLAN.with_borrow_mut(|s| s.down = Some(m));
    with_editor(app, |e, c| e.pointer_down(c, p, m));
    true
}

pub fn moved(app: &AppWindow, x: f32, y: f32) {
    let Some(m) = PLAN.with_borrow(|p| p.down) else { return };
    let p = crate::simulator::plan_point(x, y);
    with_editor(app, |e, c| e.pointer_move(c, p, m));
}

pub fn up(app: &AppWindow, link: &EngineLink, x: f32, y: f32) {
    if PLAN.with_borrow_mut(|p| p.down.take()).is_none() {
        return;
    }
    let p = crate::simulator::plan_point(x, y);
    with_editor(app, |e, c| e.pointer_up(c, p));
    commit(app, link);
}

pub fn double_click(app: &AppWindow, link: &EngineLink) {
    with_editor(app, |e, c| e.double_click(c));
    commit(app, link);
}

/// Échap, Entrée, Suppr pour l'éditeur ; vrai s'il s'en est servi.
pub fn key(app: &AppWindow, link: &EngineLink, key: &str) -> bool {
    let k = match key {
        "escape" => EdKey::Escape,
        "enter" => EdKey::Enter,
        "delete" => EdKey::Delete,
        _ => return false,
    };
    let ops = crate::simulator::with_plan(|project, view, ids| {
        PLAN.with_borrow_mut(|p| {
            let sel = selection_of(project, ids, p.plot_id.clone());
            p.editor.key(&EdCtx { project, view: *view, options: &p.options, sel: &sel }, k)
        })
    });
    match ops {
        Some(ops) => {
            apply_ops(app, ops);
            commit(app, link);
            crate::simulator::redraw(app);
            true
        }
        None => false,
    }
}

/// Un tracé ou un calage est en cours (Entrée le termine).
pub fn busy() -> bool {
    PLAN.with_borrow(|p| p.editor.busy())
}

/// Outil choisi (rang de `Tool::ALL`) ; les annotations s'affichent si elles étaient masquées.
pub fn set_tool(app: &AppWindow, index: usize) {
    let Some(tool) = Tool::ALL.get(index).copied() else { return };
    PLAN.with_borrow_mut(|p| {
        let Plan { editor, options, .. } = p;
        editor.set_tool(tool, options);
    });
    crate::simulator::redraw(app);
    refresh(app);
}

/// Réglage d'affichage inversé (« all », « equipment », « no-text », « none » : préréglages).
pub fn toggle_flag(app: &AppWindow, key: &str) {
    PLAN.with_borrow_mut(|p| match key {
        "all" => p.options = PlotOptions::show_all(),
        "equipment" => p.options = PlotOptions::equipment_only(),
        "no-text" => {
            let o = &mut p.options;
            (o.names, o.fixtures, o.addresses, o.supports) = (false, false, false, false);
        }
        "none" => {
            for k in PLOT_FLAGS {
                if let Some(v) = flag(&mut p.options, k) {
                    *v = false;
                }
            }
        }
        k => {
            if let Some(v) = flag(&mut p.options, k) {
                *v = !*v;
            }
        }
    });
    crate::simulator::redraw(app);
    refresh(app);
}

/// Réglage de l'élément choisi : « text », « color », « filled », « dash », « width », « size »,
/// « height », « delete », « duplicate ».
pub fn item_change(app: &AppWindow, link: &EngineLink, what: &str, arg: &str) {
    let Some(id) = PLAN.with_borrow(|p| p.plot_id.clone()) else { return };
    match what {
        "delete" => {
            with_editor(app, |e, c| e.remove(c, &id));
        }
        "duplicate" => {
            with_editor(app, |e, c| e.duplicate(c, &id));
        }
        _ => {
            let change = match what {
                "text" => ItemChange::Text(arg.to_owned()),
                "color" => ItemChange::Color(arg.to_owned()),
                "filled" => ItemChange::Filled(arg == "1"),
                "dash" => ItemChange::Dash(arg == "1"),
                "width" | "size" | "height" => {
                    let Ok(v) = arg.trim().replace(',', ".").parse::<f64>() else { return };
                    match what {
                        "width" => ItemChange::Width(v),
                        "size" => ItemChange::Size(v),
                        _ => ItemChange::Height(v.clamp(0.0, 100.0)),
                    }
                }
                _ => return,
            };
            let op = crate::simulator::with_plan(|project, _, _| plot_item(project, &id).and_then(|it| edit_item(it, &change)));
            let Some(op) = op else { return };
            apply_ops(app, vec![op]);
        }
    }
    commit(app, link);
    crate::simulator::redraw(app);
}

/// Fond et cartouche : « bg » (couleur, vide : auto), « u-width », « u-rotation », « u-opacity »,
/// « u-center », « u-floor » (image de fond), « production », « author ».
pub fn meta_change(app: &AppWindow, link: &EngineLink, key: &str, value: &str) {
    use serde_json::json;
    let center = crate::simulator::with_plan(|_, view, _| (view.cx, view.cz));
    let num = || value.trim().replace(',', ".").parse::<f64>().ok();
    let op = crate::simulator::with_plan(|project, _, _| {
        let plot = project.extra.get("plot");
        match key {
            "bg" => Some(arklight_plot::background_change((!value.is_empty()).then_some(value))),
            "u-width" => num().filter(|w| *w >= 0.5).and_then(|w| arklight_plot::underlay_change(plot, &json!({ "width": w }))),
            "u-rotation" => num().and_then(|r| arklight_plot::underlay_change(plot, &json!({ "rotation": r }))),
            "u-opacity" => num().and_then(|o| arklight_plot::underlay_change(plot, &json!({ "opacity": (o.clamp(0.05, 1.0) * 100.0).round() / 100.0 }))),
            "u-center" => arklight_plot::underlay_change(plot, &json!({ "x": center.0, "z": center.1 })),
            "u-floor" => arklight_plot::underlay_change(plot, &json!({ "floor3d": value == "1" })),
            "production" | "author" => Some(arklight_plot::title_change(plot, key, value.trim())),
            _ => None,
        }
    });
    let Some(op) = op else { return };
    apply_ops(app, vec![op]);
    commit(app, link);
    crate::simulator::redraw(app);
}

/// Calage de l'image de fond : deux clics sur le plan, puis la distance réelle.
pub fn start_calibration(app: &AppWindow) {
    PLAN.with_borrow_mut(|p| p.editor.start_calibration());
    crate::simulator::redraw(app);
    refresh(app);
}

pub fn apply_calibration(app: &AppWindow, link: &EngineLink, metres: &str) {
    let Some(m) = metres.trim().replace(',', ".").parse::<f64>().ok().filter(|m| *m > 0.0) else { return };
    with_editor(app, |e, c| e.apply_calibration(c, m));
    commit(app, link);
    crate::simulator::redraw(app);
}

pub fn cancel_calibration(app: &AppWindow) {
    PLAN.with_borrow_mut(|p| p.editor.cancel_calibration());
    crate::simulator::redraw(app);
    refresh(app);
}

/// Épaisseurs de trait et tailles de texte proposées (rangs des listes de la barre).
const WIDTHS: [f64; 5] = [1.0, 2.0, 3.0, 5.0, 8.0];
const SIZES: [f64; 6] = [12.0, 16.0, 20.0, 28.0, 40.0, 60.0];

fn nearest(list: &[f64], v: f64) -> i32 {
    list.iter().enumerate().min_by(|a, b| (a.1 - v).abs().total_cmp(&(b.1 - v).abs())).map_or(0, |(i, _)| i as i32)
}

/// Barre du plan (global `SimPlan`) : outil, indication, affichage, élément choisi, fond et cartouche.
pub fn refresh(app: &AppWindow) {
    let g = app.global::<crate::SimPlan>();
    let project = crate::simulator::project();
    PLAN.with_borrow(|p| {
        g.set_tool(Tool::ALL.iter().position(|t| *t == p.editor.tool()).unwrap_or(0) as i32);
        // (le symbole ⟳ de la poignée manque aux polices de l'interface)
        g.set_hint(translate(p.editor.hint()).replace(" ⟳", "").into());
        let mut o = p.options.clone();
        let flags: Vec<bool> = PLOT_FLAGS.iter().map(|k| flag(&mut o, k).is_some_and(|v| *v)).collect();
        g.set_flags(ModelRc::new(VecModel::from(flags)));
        g.set_calib_active(p.editor.calibration().is_some());
        g.set_calib_ready(p.editor.calibration_ready());
        let item = p.plot_id.as_deref().and_then(|id| plot_item(&project, id));
        match item {
            Some(it) => {
                let kind = it.get("kind").and_then(Value::as_str).unwrap_or("");
                let style = it.get("style").cloned().unwrap_or(Value::Null);
                let filled = match style.get("fill") {
                    Some(Value::String(s)) => !s.is_empty() && s != "none",
                    Some(Value::Bool(b)) => *b,
                    _ => false,
                };
                g.set_item_kind(translate(kind_name(kind).unwrap_or(kind)).into());
                g.set_item_text(it.get("text").and_then(Value::as_str).unwrap_or("").into());
                g.set_item_is_text(kind == "text");
                g.set_item_closed(arklight_plot::is_closed(kind));
                g.set_item_filled(filled);
                g.set_item_color(style.get("stroke").and_then(Value::as_str).unwrap_or("").to_lowercase().into());
                g.set_item_dash(style.get("dash").and_then(Value::as_bool).unwrap_or(false));
                g.set_item_width(nearest(&WIDTHS, style.get("width").and_then(Value::as_f64).unwrap_or(2.0)));
                g.set_item_size(nearest(&SIZES, style.get("size").and_then(Value::as_f64).unwrap_or(16.0)));
                let h = it.get("height").and_then(Value::as_f64).unwrap_or(0.0);
                g.set_item_height(if h > 0.0 { format!("{h}").into() } else { "".into() });
            }
            None => g.set_item_kind("".into()),
        }
    });
    let plot = project.extra.get("plot").cloned().unwrap_or(Value::Null);
    let u = plot.get("underlay").filter(|u| u.is_object());
    let title = plot.get("title").cloned().unwrap_or(Value::Null);
    g.set_bg(plot.get("background").and_then(Value::as_str).unwrap_or("").into());
    g.set_has_underlay(u.is_some());
    if let Some(u) = u {
        let n = |k: &str, d: f64| u.get(k).and_then(Value::as_f64).unwrap_or(d);
        g.set_u_width(format!("{}", (n("width", 20.0) * 100.0).round() / 100.0).into());
        g.set_u_rotation(format!("{}", (n("rotation", 0.0) * 10.0).round() / 10.0).into());
        g.set_u_opacity(n("opacity", 0.6) as f32);
        g.set_u_floor(u.get("floor3d").and_then(Value::as_bool) == Some(true));
    }
    g.set_production(title.get("production").and_then(Value::as_str).unwrap_or("").into());
    g.set_author(title.get("author").and_then(Value::as_str).unwrap_or("").into());
}

/// « Imprimer / PDF (plan + liste + patch) » (`printSheet` d'ARKLIGHT) : une page HTML (plan en
/// SVG, liste du matériel, patch DMX, A4 paysage) ouverte dans le navigateur, qui lance
/// l'impression ; « Microsoft Print to PDF » en fait un PDF. Message pour la barre d'état.
pub fn print_sheet(project: &Project, viewport: &dyn arklight_plot::Viewport) -> String {
    use crate::lang::tr;
    let html = sheet_html(project, viewport);
    let dir = std::env::temp_dir().join("ArkLight");
    let path = dir.join(format!("{}-impression.html", arklight_plot::slug(project)));
    match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, html)) {
        Ok(()) => {
            // essais automatiques : la feuille est écrite, pas ouverte
            if std::env::var_os("ARKLIGHT_SMOKE").is_none() {
                let _ = std::process::Command::new("explorer").arg(&path).spawn();
            }
            tr("Feuille ouverte dans le navigateur : impression, ou « Microsoft Print to PDF » pour un PDF", "Sheet opened in the browser: print it, or use “Microsoft Print to PDF” for a PDF").into()
        }
        Err(e) => format!("{} {e}", tr("Échec de l'enregistrement :", "Could not save:")),
    }
}

/// Feuille d'impression : plan, liste du matériel, patch DMX (HTML qui s'imprime à l'ouverture).
fn sheet_html(project: &Project, viewport: &dyn arklight_plot::Viewport) -> String {
    use crate::lang::tr;
    let opts = arklight_plot::PlotSvgOptions { options: options(), date: arklight_plot::Stamp::now_utc().date(), viewport: Some(viewport), tr: Some(&translate), ..Default::default() };
    let svg = arklight_plot::plot_svg(project, &opts);
    let list = arklight_plot::build_equipment_list(project, Some(viewport));
    let patch = arklight_plot::build_patch(project);
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let production = project.extra.get("plot").and_then(|p| p.get("title")).and_then(|t| t.get("production")).and_then(Value::as_str).unwrap_or("");
    let title = if production.is_empty() { project.name.as_str() } else { production };
    let t = |s: &str| esc(&translate(s));
    let mut html = format!(
        "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\"><title>{plot} — {title}</title>\n<style>\n  body {{ font: 12px \"Segoe UI\", Arial, sans-serif; color: #111; margin: 0; }}\n  .page {{ page-break-after: always; padding: 10mm; }}\n  .page:last-child {{ page-break-after: auto; }}\n  svg {{ width: 100%; height: auto; border: 1px solid #ccc; }}\n  h1 {{ font-size: 18px; margin: 0 0 4mm; }} h2 {{ font-size: 14px; margin: 6mm 0 2mm; }}\n  table {{ border-collapse: collapse; width: 100%; }} th, td {{ border: 1px solid #bbb; padding: 3px 6px; text-align: left; }}\n  th {{ background: #f0f0f0; }} td.q {{ text-align: right; width: 18mm; font-weight: 700; }}\n  @page {{ size: A4 landscape; margin: 8mm; }}\n</style></head><body>\n<div class=\"page\">{svg}</div>\n<div class=\"page\"><h1>{list_title} — {title}</h1>\n",
        lang = tr("fr", "en"),
        plot = t("Plan de feu"),
        title = esc(title),
        list_title = t("Liste du matériel"),
    );
    for s in &list.sections {
        html += &format!("<h2>{}</h2><table><tr><th>{}</th><th>{}</th><th>{}</th></tr>", t(&s.title), t("Désignation"), t("Qté"), t("Remarques"));
        for r in &s.rows {
            html += &format!("<tr><td>{}</td><td class=\"q\">{}</td><td>{}</td></tr>", t(&r.name), r.qty, if r.note.is_empty() { String::new() } else { t(&r.note) });
        }
        html += "</table>";
    }
    html += &format!("\n<h2>{}</h2><table><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr>", t("Patch DMX"), t("Univers"), t("Adresses"), t("Projecteur"), t("Modèle"), t("Mode"));
    for p in &patch {
        html += &format!("<tr><td>{}</td><td>{}–{}</td><td>{}</td><td>{}</td><td>{}</td></tr>", p.universe, p.address, p.address as i64 + p.footprint as i64 - 1, esc(&p.name), esc(&p.model), esc(&p.mode));
    }
    html += "</table>\n</div>\n<script>window.addEventListener('load', () => setTimeout(() => window.print(), 400));</script>\n</body></html>";
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un rectangle tracé par l'éditeur entre dans le plan de la scène ; sa hauteur en fait un volume.
    #[test]
    fn editor_draws_into_the_stage() {
        let show: arklight_live_protocol::show::Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        let mut project = crate::stage::project_of(&show);
        let view = View { cx: 0.0, cz: 0.0, s: 40.0, w: 800.0, h: 600.0 };
        let mut editor = Editor::new();
        let mut options = PlotOptions::default();
        editor.set_tool(Tool::Rect, &mut options);
        let sel = Selection::default();
        let m = Modifiers::default();
        let mut ops = Vec::new();
        {
            let ctx = EdCtx { project: &project, view, options: &options, sel: &sel };
            ops.extend(editor.pointer_down(&ctx, [-1.0, -1.0], m));
            ops.extend(editor.pointer_move(&ctx, [2.0, 1.5], m));
            ops.extend(editor.pointer_up(&ctx, [2.0, 1.5]));
        }
        let mut added = false;
        for op in ops {
            if let Some(plot) = apply_op(project.extra.get("plot"), &op) {
                let mut doc = Document::new(project, None);
                doc.apply(Edit::Plot { plot, key: op.history_key(), label: op.label() });
                project = doc.project;
                added = true;
            }
        }
        assert!(added);
        assert_eq!(arklight_plot::plot_items(&project).len(), 1);
    }

    #[test]
    fn print_sheet_has_plot_list_and_patch() {
        let show: arklight_live_protocol::show::Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        let project = crate::stage::project_of(&show);
        let html = sheet_html(&project, &arklight_plot::ByHeight);
        assert!(html.contains("<svg"));
        assert!(html.contains("<table"));
        assert!(html.contains("window.print()"));
        // le patch reprend les projecteurs du show
        assert!(html.contains("PAR face"));
    }
}
