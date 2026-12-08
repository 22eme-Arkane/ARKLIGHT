//! Panneau de gauche de la page Simulateur (lot S2 du portage d'ARKLIGHT PC,
//! `docs/SIMULATEUR_PLAN.md`), repris d'ARKLIGHT (`library_panel.rs`, `scene_panel.rs`,
//! `left.slint`) :
//!
//! - **Bibliothèque** : onglets Lumières / Pieds / Grip / Décor ; projecteurs par marque
//!   (tungstène et HMI à part), par type, par nom ou par puissance ; marques et catégories
//!   repliables (une recherche déplie tout) ; « + » (posé sur le pont ou au sol) ou glisser dans
//!   la vue 3D (posé sous la souris). Un projecteur ajouté entre au **patch**, à l'adresse libre
//!   suivante.
//! - **Liste Scène** : groupes du show, projecteurs (pastille de leur couleur, patch et ses
//!   conflits), objets (repliables) ; recherche (nom, modèle, patch, groupes) et tri ; clic pour
//!   choisir (Ctrl / Maj : ajouter), menu par clic droit.

use crate::engine_link::EngineLink;
use crate::lang::tr;
use crate::{AppWindow, SimLeft, SimLibRow, SimSceneRow};
use arklight_core::document::Edit;
use arklight_core::library::{FixtureType, Library};
use arklight_live_protocol::show::{FixtureGroup, Show};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

/// Choix gardés d'une séance à l'autre : onglet et tri de la bibliothèque, groupes repliés, tri
/// de la liste Scène, objets repliés.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Prefs {
    #[serde(default)]
    pub tab: usize,
    #[serde(default)]
    pub sort: usize,
    #[serde(default)]
    pub folded: Vec<String>,
    #[serde(default)]
    pub scene_sort: usize,
    #[serde(default)]
    pub objects_folded: bool,
}

#[derive(Default)]
struct State {
    prefs: Prefs,
    search: String,
    scene_search: String,
    library: Option<Rc<VecModel<SimLibRow>>>,
    scene: Option<Rc<VecModel<SimSceneRow>>>,
}

thread_local! {
    static ST: RefCell<State> = RefCell::new(State::default());
}

// ------------------------------------------------------------------ bibliothèque

/// Types de projecteurs (ordre et libellés d'ARKLIGHT).
const CATEGORIES: [(&str, &str, &str); 10] = [
    ("tube", "Tubes", "Tubes"),
    ("bar", "Barres", "Bars"),
    ("panel", "Panneaux / Briques", "Panels / Bricks"),
    ("fresnel", "Fresnels", "Fresnels"),
    ("spot", "Spots / COB", "Spots / COB"),
    ("open-face", "Open face", "Open face"),
    ("par", "PAR / Spots", "PAR / Spots"),
    ("multi", "Multi-lampes", "Multi-lamp"),
    ("bulb", "Ampoules", "Bulbs"),
    ("device", "Boîtiers (AsteraBox…)", "Boxes (AsteraBox…)"),
];
/// Icônes de projecteurs (`ui/slint/icons/lib/fixture-*.svg`) ; les autres types : « panel ».
const FIXTURE_ICONS: [&str; 8] = ["tube", "par", "bulb", "panel", "fresnel", "spot", "open-face", "multi"];
const GRIP_FAMILIES: [&str; 6] = ["frame", "flag", "bounce", "stand", "box", "bag"];
const PROP_CATEGORIES: [&str; 8] = ["people", "animals", "vehicles", "furniture", "set", "outdoor", "props", "filmset"];

/// Libellé d'une catégorie de décor ou d'une famille de grip.
pub fn category_label(cat: &str) -> &'static str {
    match cat {
        "people" => tr("Personnages", "People"),
        "animals" => tr("Animaux", "Animals"),
        "vehicles" => tr("Véhicules", "Vehicles"),
        "furniture" => tr("Mobilier", "Furniture"),
        "set" => tr("Décor et architecture", "Set and architecture"),
        "outdoor" => tr("Extérieur et nature", "Outdoor and nature"),
        "props" => tr("Accessoires", "Props"),
        "filmset" => tr("Plateau (caméra, son…)", "Film set (camera, sound…)"),
        "frame" => tr("Cadres", "Frames"),
        "flag" => tr("Drapeaux", "Flags"),
        "bounce" => tr("Réflecteurs", "Reflectors"),
        "stand" => tr("Pieds seuls", "Stands"),
        "box" => tr("Cubes", "Apple boxes"),
        "bag" => tr("Sacs", "Sandbags"),
        _ => "",
    }
}

fn fixture_category(id: &str) -> &'static str {
    CATEGORIES.iter().find(|c| c.0 == id).map_or("", |c| tr(c.1, c.2))
}

fn traditional_label() -> &'static str {
    tr("Tungstène & HMI", "Tungsten & HMI")
}

/// Marque d'un projecteur dans la bibliothèque ; tungstène et HMI ont leur propre section.
fn group_of(t: &FixtureType) -> &str {
    if matches!(t.technology.as_deref(), Some("tungsten" | "hmi")) { traditional_label() } else { &t.brand }
}

fn lux_of(t: &FixtureType) -> f64 {
    t.output.as_ref().and_then(|o| o.lux_at1m).unwrap_or(0.0)
}

fn extra_str<'a>(t: &'a FixtureType, key: &str) -> Option<&'a str> {
    t.extra.get(key).and_then(Value::as_str)
}

/// Comparaison sans tenir compte de la casse.
fn coll(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

/// Nombre lisible (« 12 400 » en français, « 12,400 » en anglais).
fn thousands(n: f64) -> String {
    let digits = format!("{}", n.round() as i64);
    let sep = tr("\u{202f}", ",");
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push_str(sep);
        }
        out.push(c);
    }
    out
}

fn line(kind: &str, id: &str, label: &str) -> SimLibRow {
    SimLibRow { kind: kind.into(), id: id.into(), label: label.into(), ..Default::default() }
}

fn fixture_row(t: &FixtureType, brand: bool, lux: bool) -> SimLibRow {
    let model = extra_str(t, "model").filter(|m| *m != t.name);
    let lx = (lux && lux_of(t) > 0.0).then(|| format!("{} lx", thousands(lux_of(t))));
    let md: Vec<String> = [brand.then(|| t.brand.clone()), model.map(str::to_owned), lx].into_iter().flatten().collect();
    let mut badges = Vec::new();
    if t.extra.get("provisional").and_then(Value::as_bool).unwrap_or(false) {
        badges.push(tr("prov.", "prov."));
    }
    if t.technology.as_deref() == Some("hmi") {
        badges.push("HMI");
    }
    match extra_str(t, "confidence") {
        Some("vérifié") | None => {}
        Some("estimé") => badges.push(tr("est.", "est.")),
        Some(_) => badges.push("?"),
    }
    // sans DMX (ampoule, tungstène sur gradateur…) : pas pilotable par le show
    if t.dmx.modes.is_empty() {
        badges.push(tr("sans DMX", "no DMX"));
    }
    let icon = if FIXTURE_ICONS.contains(&t.category.as_str()) { t.category.as_str() } else { "panel" };
    SimLibRow {
        kind: "fixture".into(),
        id: t.id.as_str().into(),
        label: t.name.as_str().into(),
        sub: md.join(" · ").into(),
        icon: format!("fixture-{icon}").into(),
        badge: badges.join(" ").into(),
        ..Default::default()
    }
}

/// Lignes de la bibliothèque pour l'onglet et le tri choisis, et le nombre d'éléments de chaque onglet.
pub fn library_rows(lib: &Library, search: &str, p: &Prefs) -> (Vec<SimLibRow>, Vec<i32>) {
    let q = search.trim().to_lowercase();
    let has = |text: String| q.is_empty() || text.to_lowercase().contains(&q);
    let lights: Vec<&FixtureType> = lib
        .fixtures
        .iter()
        .filter(|t| has(format!("{} {} {} {}", t.brand, t.name, extra_str(t, "model").unwrap_or(""), t.technology.as_deref().unwrap_or(""))))
        .collect();
    let stands: Vec<_> = lib
        .grip
        .iter()
        .filter(|g| g.family.as_deref() == Some("stand") && has(format!("{} {} {}", tr("pied", "stand"), g.name, g.short.as_deref().unwrap_or(""))))
        .collect();
    let grip: Vec<_> = lib.grip.iter().filter(|g| g.family.as_deref() != Some("stand") && has(format!("grip {} {}", g.name, g.short.as_deref().unwrap_or("")))).collect();
    let decor: Vec<_> = lib
        .props
        .iter()
        .filter(|t| has(format!("{} {} {}", category_label(t.category.as_deref().unwrap_or("")), t.name, t.short.as_deref().unwrap_or(""))))
        .collect();
    let counts = vec![lights.len() as i32, stands.len() as i32, grip.len() as i32, decor.len() as i32];

    let mut out: Vec<SimLibRow> = Vec::new();
    // en-tête repliable ; vrai si le groupe est replié
    let header = |out: &mut Vec<SimLibRow>, key: &str, count: usize| {
        let folded = q.is_empty() && p.folded.iter().any(|f| f == key);
        out.push(SimLibRow { kind: "brand".into(), id: key.into(), label: key.into(), count: count as i32, folded, ..Default::default() });
        folded
    };
    match p.tab {
        0 => match p.sort {
            2 | 3 => {
                let mut list = lights.clone();
                if p.sort == 2 {
                    list.sort_by(|a, b| coll(&a.name, &b.name).then_with(|| coll(&a.brand, &b.brand)));
                } else {
                    list.sort_by(|a, b| lux_of(b).total_cmp(&lux_of(a)).then_with(|| coll(&a.name, &b.name)));
                }
                out.extend(list.into_iter().map(|t| fixture_row(t, true, p.sort == 3)));
            }
            1 => {
                for (cat, _, _) in CATEGORIES {
                    let mut items: Vec<_> = lights.iter().filter(|t| t.category == cat).collect();
                    if items.is_empty() || header(&mut out, fixture_category(cat), items.len()) {
                        continue;
                    }
                    items.sort_by(|a, b| coll(&a.brand, &b.brand).then_with(|| coll(&a.name, &b.name)));
                    out.extend(items.into_iter().map(|t| fixture_row(t, true, false)));
                }
            }
            _ => {
                let mut brands: Vec<&str> = Vec::new();
                for t in &lights {
                    if !brands.contains(&group_of(t)) {
                        brands.push(group_of(t));
                    }
                }
                let trad = traditional_label();
                brands.sort_by(|a, b| (*a == trad).cmp(&(*b == trad)).then_with(|| coll(a, b)));
                for brand in brands {
                    let of_brand: Vec<_> = lights.iter().filter(|t| group_of(t) == brand).collect();
                    if header(&mut out, brand, of_brand.len()) {
                        continue;
                    }
                    for (cat, _, _) in CATEGORIES {
                        let items: Vec<_> = of_brand.iter().filter(|t| t.category == cat).collect();
                        if items.is_empty() {
                            continue;
                        }
                        out.push(line("cat", "", fixture_category(cat)));
                        out.extend(items.into_iter().map(|t| fixture_row(t, false, false)));
                    }
                }
            }
        },
        1 => {
            out.push(line(
                "note",
                "",
                tr(
                    "Pieds seuls (pour un drapeau, une pince…). Les projecteurs ont déjà leur pied, réglable dans l'inspecteur.",
                    "Stands only (for a flag, a clamp…). Fixtures already have their own stand, adjustable in the inspector.",
                ),
            ));
            out.extend(stands.iter().map(|g| SimLibRow { kind: "grip".into(), id: g.id.as_str().into(), label: g.name.as_str().into(), icon: "grip-stand".into(), ..Default::default() }));
        }
        2 => {
            for fam in GRIP_FAMILIES {
                let items: Vec<_> = grip.iter().filter(|g| g.family.as_deref() == Some(fam)).collect();
                if items.is_empty() {
                    continue;
                }
                out.push(line("cat", "", category_label(fam)));
                out.extend(items.into_iter().map(|g| SimLibRow { kind: "grip".into(), id: g.id.as_str().into(), label: g.name.as_str().into(), icon: format!("grip-{fam}").into(), ..Default::default() }));
            }
        }
        _ => {
            for cat in PROP_CATEGORIES {
                let items: Vec<_> = decor.iter().filter(|t| t.category.as_deref() == Some(cat)).collect();
                if items.is_empty() || header(&mut out, category_label(cat), items.len()) {
                    continue;
                }
                out.extend(items.into_iter().map(|t| SimLibRow { kind: "prop".into(), id: t.id.as_str().into(), label: t.name.as_str().into(), icon: format!("prop-{cat}").into(), ..Default::default() }));
            }
        }
    }
    if !out.iter().any(|r| matches!(r.kind.as_str(), "fixture" | "grip" | "prop")) && !out.iter().any(|r| r.folded) {
        out.push(line("empty", "", tr("Rien ne correspond à la recherche", "Nothing matches the search")));
    }
    (out, counts)
}

/// Replie ou déplie un groupe.
fn toggle_fold(p: &mut Prefs, key: &str) {
    if let Some(i) = p.folded.iter().position(|f| f == key) {
        p.folded.remove(i);
    } else {
        p.folded.push(key.to_owned());
    }
}

// ------------------------------------------------------------------ liste Scène

/// Minuscules sans accents (recherche).
pub fn norm(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' | 'ì' => 'i',
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'ÿ' => 'y',
            c => c,
        })
        .collect()
}

/// Nom du modèle d'un projecteur du patch (bibliothèque d'ARKLIGHT ou profil du show).
fn model_name(show: &Show, fixture: &str) -> String {
    if let Some(id) = fixture.strip_prefix("show:") {
        return show.fixture_types.iter().find(|t| t.id == id).map(|t| t.name.clone()).unwrap_or_else(|| id.to_owned());
    }
    match arklight_core::library().fixture(fixture) {
        Some(t) if t.name.starts_with(&t.brand) => t.name.clone(),
        Some(t) => format!("{} {}", t.brand, t.name),
        None => fixture.to_owned(),
    }
}

/// Couleur d'aperçu (pastille de la liste Scène) d'une couleur linéaire.
fn swatch(rgb: [f64; 3]) -> slint::Color {
    let m = rgb.iter().cloned().fold(1e-6, f64::max);
    let c = |v: f64| ((v / m).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
    slint::Color::from_rgb_u8(c(rgb[0]), c(rgb[1]), c(rgb[2]))
}

/// Ce qu'un objet de scène est (nom du modèle) et son icône.
fn object_kind(type_id: &str) -> (String, String) {
    let lib = arklight_core::library();
    match (lib.prop(type_id), lib.grip(type_id)) {
        (Some(t), _) => (format!("prop-{}", t.category.as_deref().unwrap_or("props")), t.short.clone().unwrap_or_else(|| t.name.clone())),
        (None, Some(g)) => (format!("grip-{}", g.family.as_deref().unwrap_or("box")), "grip".to_owned()),
        _ => (String::new(), String::new()),
    }
}

/// Lignes de la liste Scène et texte du compteur (« (24 · 3 sélectionnés) »).
pub fn scene_rows(show: &Show, objects: &[arklight_core::project::SceneObject], selection: &[String], color: &dyn Fn(&str) -> [f64; 3], search: &str, p: &Prefs) -> (Vec<SimSceneRow>, String) {
    let all = &show.fixtures;
    let q = norm(search.trim());
    let owners = crate::lighting_view::fixture_conflicts(show);
    let groups_of = |id: &str| show.groups.iter().filter(|g| g.fixtures.iter().any(|x| x == id)).map(|g| g.name.clone()).collect::<Vec<_>>();
    let universe_of = |f: &arklight_live_protocol::show::FixturePatch| f.universe.unwrap_or(show.dmx.universe);
    let patch_label = |f: &arklight_live_protocol::show::FixturePatch| format!("{}.{:03}", universe_of(f), f.address);
    let matches = |f: &arklight_live_protocol::show::FixturePatch| {
        let text = [f.name.clone(), model_name(show, &f.fixture), patch_label(f), format!("u{}", universe_of(f)), groups_of(&f.id).join(" ")].join(" ");
        norm(&text).contains(&q)
    };
    let by_name = |a: &&arklight_live_protocol::show::FixturePatch, b: &&arklight_live_protocol::show::FixturePatch| norm(&a.name).cmp(&norm(&b.name));
    let mut list: Vec<_> = all.iter().filter(|f| q.is_empty() || matches(f)).collect();
    match p.scene_sort {
        1 => list.sort_by(by_name),
        2 => list.sort_by(|a, b| universe_of(a).cmp(&universe_of(b)).then(a.address.cmp(&b.address)).then_with(|| by_name(a, b))),
        3 => list.sort_by(|a, b| norm(&model_name(show, &a.fixture)).cmp(&norm(&model_name(show, &b.fixture))).then_with(|| by_name(a, b))),
        _ => {}
    }
    let selected = |id: &str| selection.iter().any(|s| s == id);
    let multi = selection.len() > 1;
    let mut out = Vec::new();
    let section = |label: &str| SimSceneRow { kind: "section".into(), name: label.into(), ..Default::default() };

    let groups: Vec<&FixtureGroup> = show.groups.iter().filter(|g| q.is_empty() || norm(&g.name).contains(&q)).collect();
    if !groups.is_empty() {
        out.push(section(tr("GROUPES", "GROUPS")));
        for g in groups {
            let members: Vec<_> = g.fixtures.iter().filter(|id| all.iter().any(|f| f.id == **id)).collect();
            let n_sel = members.iter().filter(|id| selected(id)).count();
            out.push(SimSceneRow {
                kind: "group".into(),
                id: g.id.as_str().into(),
                name: g.name.as_str().into(),
                count: members.len() as i32,
                selected: !members.is_empty() && n_sel == members.len(),
                partial: n_sel > 0 && n_sel < members.len(),
                ..Default::default()
            });
        }
        out.push(section(tr("PROJECTEURS", "FIXTURES")));
    }
    if all.is_empty() {
        out.push(SimSceneRow {
            kind: "empty".into(),
            name: tr("Glisse un projecteur de la bibliothèque dans la vue 3D, ou clique sur son « + ».", "Drag a fixture from the library into the 3D view, or click its “+”.").into(),
            ..Default::default()
        });
    } else if list.is_empty() {
        out.push(SimSceneRow { kind: "empty".into(), name: tr("Aucun projecteur ne correspond à la recherche.", "No fixture matches the search.").into(), ..Default::default() });
    }
    for f in list {
        let rgb = color(&f.id);
        let problems: Vec<String> = owners.get(&f.id).cloned().unwrap_or_default();
        out.push(SimSceneRow {
            kind: "fixture".into(),
            id: f.id.as_str().into(),
            name: f.name.as_str().into(),
            sub: groups_of(&f.id).join(" · ").into(),
            patch: format!("{}{}", if problems.is_empty() { "" } else { "! " }, patch_label(f)).into(),
            warn: !problems.is_empty(),
            tip: problems.join("\n").into(),
            swatch: swatch(rgb),
            lit: rgb.iter().any(|v| *v > 1e-3),
            selected: selected(&f.id),
            primary: multi && selection.first().is_some_and(|s| *s == f.id),
            ..Default::default()
        });
    }

    let objects: Vec<_> = objects
        .iter()
        .filter(|o| {
            let (_, short) = object_kind(&o.type_id);
            q.is_empty() || norm(&format!("{} {short}", o.name)).contains(&q)
        })
        .collect();
    if !objects.is_empty() {
        let folded = p.objects_folded && q.is_empty();
        out.push(SimSceneRow {
            kind: "fold".into(),
            name: if crate::lang::english() { format!("OBJECTS AND SET ({})", objects.len()) } else { format!("OBJETS ET DÉCOR ({})", objects.len()) }.into(),
            folded,
            ..Default::default()
        });
        if !folded {
            let cameras = crate::simulator::camera_ids();
            for o in objects {
                let (icon, short) = object_kind(&o.type_id);
                out.push(SimSceneRow { kind: "object".into(), id: o.id.as_str().into(), name: o.name.as_str().into(), sub: short.into(), icon: icon.into(), selected: selected(&o.id), camera: cameras.contains(&o.id), ..Default::default() });
            }
        }
    }
    let count = if all.is_empty() {
        String::new()
    } else if selection.len() > 1 {
        if crate::lang::english() { format!("({} · {} selected)", all.len(), selection.len()) } else { format!("({} · {} sélectionnés)", all.len(), selection.len()) }
    } else {
        format!("({})", all.len())
    };
    (out, count)
}

// ------------------------------------------------------------------ fenêtre

/// Remplace les lignes d'un modèle sur place (la liste garde son défilement).
fn update_model<T: Clone + PartialEq + 'static>(model: &Rc<VecModel<T>>, rows: Vec<T>) {
    if model.row_count() != rows.len() {
        model.set_vec(rows);
        return;
    }
    for (i, r) in rows.into_iter().enumerate() {
        if model.row_data(i).as_ref() != Some(&r) {
            model.set_row_data(i, r);
        }
    }
}

/// Premier affichage : choix mémorisés, modèles des listes.
pub fn init(app: &AppWindow, prefs: Prefs) {
    let g = app.global::<SimLeft>();
    let library = Rc::new(VecModel::<SimLibRow>::default());
    let scene = Rc::new(VecModel::<SimSceneRow>::default());
    g.set_library(ModelRc::from(library.clone()));
    g.set_scene_rows(ModelRc::from(scene.clone()));
    ST.with_borrow_mut(|st| {
        st.prefs = prefs;
        st.library = Some(library);
        st.scene = Some(scene);
    });
    show_library(app);
}

/// Choix à mémoriser dans les réglages.
pub fn prefs() -> Prefs {
    ST.with_borrow(|st| st.prefs.clone())
}

fn show_library(app: &AppWindow) {
    ST.with_borrow(|st| {
        let (rows, counts) = library_rows(arklight_core::library(), &st.search, &st.prefs);
        let g = app.global::<SimLeft>();
        if let Some(m) = &st.library {
            update_model(m, rows);
        }
        g.set_lib_counts(ModelRc::new(VecModel::from(counts)));
        g.set_lib_tab(st.prefs.tab as i32);
        g.set_lib_sort(st.prefs.sort as i32);
    });
}

/// Liste Scène (show courant, sélection et couleurs du simulateur).
pub fn refresh(app: &AppWindow) {
    crate::sim_console::refresh(app);
    crate::sim_plans::refresh(app);
    let Some(show) = crate::show_view::current() else { return };
    let selection = crate::simulator::selection();
    let colors = crate::simulator::colors();
    let color = |id: &str| colors.iter().find(|(i, _)| i == id).map_or([0.0; 3], |(_, c)| *c);
    let objects = crate::simulator::objects_of_stage();
    ST.with_borrow(|st| {
        let (rows, count) = scene_rows(&show, &objects, &selection, &color, &st.scene_search, &st.prefs);
        if let Some(m) = &st.scene {
            update_model(m, rows);
        }
        let g = app.global::<SimLeft>();
        g.set_scene_count(count.into());
        g.set_scene_sort(st.prefs.scene_sort as i32);
        g.set_selected_count(selection.len() as i32);
    });
    // ambiance et affichage de la vue 3D
    let env = crate::simulator::project().environment;
    let (bloom, highlight, beams) = crate::simulator::display();
    let v = app.global::<crate::SimView>();
    v.set_haze(env.haze as f32);
    v.set_exposure_ev(env.exposure.max(1e-6).log2() as f32);
    v.set_ambient(env.ambient as f32);
    v.set_floor(env.floor);
    v.set_cyc(env.cyc);
    v.set_stands(env.extra.get("stands").and_then(Value::as_bool).unwrap_or(true));
    v.set_bloom(bloom);
    v.set_highlight(highlight);
    v.set_beams(beams);
    v.set_show_labels(env.extra.get("labels") == Some(&Value::Bool(true)));
    v.set_show_patch(env.extra.get("labelPatch") == Some(&Value::Bool(true)));
    if let Some(n) = crate::simulator::fps() {
        v.set_fps(format!("{n} i/s").into());
    }
    if crate::simulator::plan_on() {
        crate::plan2d::refresh(app);
    }
    // l'inspecteur suit la sélection et le show
    if app.get_sim_right() {
        crate::sim_inspector::refresh(app);
    }
}

/// Bibliothèque : « tab », « sort », « fold », « search ».
pub fn lib_action(app: &AppWindow, what: &str, arg: &str) -> bool {
    ST.with_borrow_mut(|st| match what {
        "tab" => st.prefs.tab = arg.parse().unwrap_or(0).min(3),
        "sort" => st.prefs.sort = arg.parse().unwrap_or(0).min(3),
        "fold" => toggle_fold(&mut st.prefs, arg),
        "search" => st.search = arg.to_owned(),
        _ => {}
    });
    show_library(app);
    matches!(what, "tab" | "sort" | "fold")
}

/// Liste Scène : « search », « sort », « fold » (objets) ; vrai si un choix à mémoriser a changé.
pub fn scene_action(app: &AppWindow, what: &str, arg: &str) -> bool {
    ST.with_borrow_mut(|st| match what {
        "search" => st.scene_search = arg.to_owned(),
        "sort" => st.prefs.scene_sort = arg.parse().unwrap_or(0).min(3),
        "fold" => st.prefs.objects_folded = !st.prefs.objects_folded,
        _ => {}
    });
    refresh(app);
    matches!(what, "sort" | "fold")
}

/// Adresse libre pour un projecteur de `footprint` canaux (univers suivant si celui-ci est plein).
fn free_address(show: &Show, footprint: usize) -> (u16, u16) {
    let mut universe = show.dmx.universe;
    loop {
        let address = crate::lighting_view::next_address(show, universe);
        if address as usize + footprint <= 513 || universe >= show.dmx.universe + 32 {
            return (universe, address);
        }
        universe += 1;
    }
}

/// Ajoute un élément de la bibliothèque : « fixture » (au patch, à l'adresse libre suivante),
/// « grip », « prop » ; `at` : point du sol visé (glissé dans la vue), sinon place proposée.
pub fn add_item(app: &AppWindow, link: &EngineLink, kind: &str, id: &str, at: Option<[f64; 3]>) {
    let lib = arklight_core::library();
    let Some(show) = crate::show_view::current() else { return };
    let edit = match kind {
        "fixture" => {
            let Some(ty) = lib.fixture(id) else { return };
            let mode = ty.dmx.modes.first();
            let fp = mode.map_or(0, |m| m.footprint());
            let (universe, address) = free_address(&show, fp);
            let r3 = |v: f64| (v * 1000.0).round() / 1000.0;
            // « + » : sur le pont, réparti de gauche à droite ; glissé : au sol, sur son pied
            let position = match at {
                Some(p) => [r3(p[0]), 2.2, r3(p[2])],
                None => {
                    let n = show.fixtures.len() as f64;
                    [r3(-4.0 + (n * 1.5) % 8.5), crate::stage::TRUSS_HEIGHT, crate::stage::TRUSS_Z]
                }
            };
            let mut settings = serde_json::Map::new();
            settings.insert("universe".into(), json!(universe));
            settings.insert("dmxAddress".into(), json!(address));
            if let Some(m) = mode {
                settings.insert("dmxMode".into(), json!(m.id));
            }
            settings.insert("source".into(), json!("dmx"));
            settings.insert("wired".into(), json!(true));
            settings.insert("crmxLinked".into(), json!(false));
            Edit::AddFixture { type_id: id.to_owned(), position, rotation: [crate::stage::rest_tilt(position[1]) as f64, 0.0, 0.0], name: None, settings }
        }
        "grip" | "prop" => {
            let at = at.unwrap_or([0.0, 0.0, 1.0]);
            let yaw = lib.prop(id).and_then(|t| t.extra.get("yaw")).and_then(Value::as_f64).unwrap_or(0.0);
            let y = if lib.grip(id).is_some_and(|g| matches!(g.family.as_deref(), Some("frame" | "flag" | "bounce"))) { 1.5 } else { 0.0 };
            Edit::AddObject { type_id: id.to_owned(), position: [at[0], y, at[2]], rotation: [0.0, yaw, 0.0], name: None, props: serde_json::Map::new() }
        }
        _ => return,
    };
    let added = crate::stage::edit(app, link, |doc| doc.apply(edit)).flatten();
    if let Some(new) = added {
        crate::simulator::select(app, vec![new]);
    }
    refresh(app);
}

/// Ambiance de la scène (« haze », « exposure » en IL, « ambient ») : rangée dans le show.
pub fn set_env(app: &AppWindow, link: &EngineLink, key: &str, v: f32) {
    let value = if key == "exposure" { 2f64.powf(v as f64) } else { v as f64 };
    let mut m = serde_json::Map::new();
    m.insert(key.to_owned(), json!((value * 1000.0).round() / 1000.0));
    crate::stage::edit(app, link, |doc| doc.apply(Edit::Environment(m)));
    refresh(app);
}

/// Affichage : sol, cyclo, pieds, noms, adresses (dans le show) ; surbrillance, halo, faisceaux,
/// plein écran (dans la fenêtre).
pub fn set_flag(app: &AppWindow, link: &EngineLink, key: &str, on: bool) {
    if key == "full" {
        crate::simulator::set_full(app, on);
    } else if matches!(key, "bloom" | "highlight" | "beams") {
        crate::simulator::set_display(key, on);
    } else {
        let mut m = serde_json::Map::new();
        m.insert(key.to_owned(), json!(on));
        crate::stage::edit(app, link, |doc| doc.apply(Edit::Environment(m)));
    }
    refresh(app);
    app.window().request_redraw();
}

/// Clic sur une ligne de la liste Scène : choisit (Ctrl / Maj : ajoute ou retire).
pub fn select_row(app: &AppWindow, id: &str, add: bool) {
    let mut sel = crate::simulator::selection();
    if add {
        if let Some(i) = sel.iter().position(|s| s == id) {
            sel.remove(i);
        } else {
            sel.push(id.to_owned());
        }
    } else {
        sel = vec![id.to_owned()];
    }
    crate::simulator::select(app, sel);
    refresh(app);
}

/// Menus de la liste Scène : groupes (« group-select », « group-select-add », « group-add »,
/// « group-remove », « group-delete »), sélection (« group », « duplicate », « delete »,
/// « rotate »).
pub fn row_action(app: &AppWindow, link: &EngineLink, what: &str, arg: &str) {
    let Some(show) = crate::show_view::current() else { return };
    let sel = crate::simulator::selection();
    let members = |id: &str| show.groups.iter().find(|g| g.id == id).map(|g| g.fixtures.clone()).unwrap_or_default();
    match what {
        "group-select" => crate::simulator::select(app, members(arg)),
        "group-select-add" => {
            let mut s = sel.clone();
            for id in members(arg) {
                if !s.contains(&id) {
                    s.push(id);
                }
            }
            crate::simulator::select(app, s);
        }
        "group-add" | "group-remove" => {
            let fixtures: Vec<String> = sel.iter().filter(|id| show.fixtures.iter().any(|f| &&f.id == id)).cloned().collect();
            crate::show_view::edit_pub(app, link, |s| {
                if let Some(g) = s.groups.iter_mut().find(|g| g.id == arg) {
                    if what == "group-add" {
                        for id in fixtures {
                            if !g.fixtures.contains(&id) {
                                g.fixtures.push(id);
                            }
                        }
                    } else {
                        g.fixtures.retain(|id| !fixtures.contains(id));
                    }
                }
            });
        }
        "group-delete" => crate::show_view::edit_pub(app, link, |s| s.groups.retain(|g| g.id != arg)),
        "group" => {
            let fixtures: Vec<String> = sel.iter().filter(|id| show.fixtures.iter().any(|f| &&f.id == id)).cloned().collect();
            if fixtures.is_empty() {
                return;
            }
            crate::show_view::edit_pub(app, link, |s| {
                let id = s.fresh_id("g");
                let n = s.groups.len() + 1;
                s.groups.push(FixtureGroup { id, name: format!("{} {n}", tr("Groupe", "Group")), fixtures });
            });
        }
        "duplicate" => duplicate(app, link, &show, &sel),
        "copy" | "cut" | "paste" => {
            clipboard(app, link, what);
        }
        "console" => crate::sim_console::open(app, true),
        "readdress" => {
            let mut result = (0, Vec::new());
            crate::show_view::edit_pub(app, link, |s| result = readdress(s, arg, &sel));
            let (moved, unplaced) = result;
            let mut msg = format!("{} : {moved}", tr("Projecteurs ré-adressés", "Fixtures readdressed"));
            if !unplaced.is_empty() {
                msg += &format!(" · {} {}", tr("sans place :", "no room:"), unplaced.join(", "));
            }
            app.set_engine_error(msg.into());
        }
        "delete" => delete(app, link, &show, &sel),
        "rotate" => crate::simulator::objects(app, link, "rotate"),
        "look" => {
            crate::simulator::look(app, Some(arg));
        }
        _ => {}
    }
    refresh(app);
}

/// Duplique la sélection : un projecteur de la bibliothèque est recopié dans la scène (réglages,
/// 50 cm à droite) puis patché à l'adresse libre suivante ; un objet, recopié ; un projecteur du
/// show (lyre, matrice), recopié dans le patch.
fn duplicate(app: &AppWindow, link: &EngineLink, show: &Show, sel: &[String]) {
    let (fixtures, objects) = crate::simulator::stage_items(sel);
    let customs: Vec<_> = show.fixtures.iter().filter(|f| sel.contains(&f.id) && arklight_core::library().fixture(&f.fixture).is_none()).cloned().collect();
    add_copies(app, link, show, &Clip { fixtures, objects, customs, pastes: 0 }, 0.5);
}

/// Presse-papiers de la scène (comme ARKLIGHT) : chaque collage décale de 30 cm et reçoit des
/// adresses DMX libres.
#[derive(Default, Clone)]
struct Clip {
    fixtures: Vec<arklight_core::Fixture>,
    objects: Vec<arklight_core::project::SceneObject>,
    /// projecteurs définis dans le show (lyres, matrices)
    customs: Vec<arklight_live_protocol::show::FixturePatch>,
    pastes: u32,
}

thread_local! {
    static CLIP: RefCell<Clip> = RefCell::new(Clip::default());
}

/// Copier / couper / coller de la scène (« copy », « cut », « paste ») ; faux : rien à faire.
pub fn clipboard(app: &AppWindow, link: &EngineLink, what: &str) -> bool {
    let Some(show) = crate::show_view::current() else { return false };
    let sel = crate::simulator::selection();
    match what {
        "copy" | "cut" => {
            let (fixtures, objects) = crate::simulator::stage_items(&sel);
            let customs: Vec<_> = show.fixtures.iter().filter(|f| sel.contains(&f.id) && arklight_core::library().fixture(&f.fixture).is_none()).cloned().collect();
            let n = fixtures.len() + objects.len() + customs.len();
            if n == 0 {
                app.set_engine_error(tr("Rien à copier : choisis des projecteurs ou des objets", "Nothing to copy: select fixtures or objects").into());
                return false;
            }
            CLIP.with_borrow_mut(|c| *c = Clip { fixtures, objects, customs, pastes: 0 });
            if what == "cut" {
                delete(app, link, &show, &sel);
            }
            app.set_engine_error(format!("{n} {}", if what == "cut" { tr("élément(s) coupé(s)", "item(s) cut") } else { tr("élément(s) copié(s)", "item(s) copied") }).into());
        }
        "paste" => {
            let clip = CLIP.with_borrow_mut(|c| {
                c.pastes += 1;
                c.clone()
            });
            if clip.fixtures.is_empty() && clip.objects.is_empty() && clip.customs.is_empty() {
                app.set_engine_error(tr("Le presse-papiers est vide : copie d'abord des projecteurs (Ctrl+C)", "The clipboard is empty: copy fixtures first (Ctrl+C)").into());
                return false;
            }
            add_copies(app, link, &show, &clip, 0.3 * clip.pastes as f64);
        }
        _ => return false,
    }
    refresh(app);
    true
}

/// Ajoute des copies décalées de `dx` mètres (adresses libres, en tenant compte des copies
/// précédentes) et les choisit.
fn add_copies(app: &AppWindow, link: &EngineLink, show: &Show, clip: &Clip, dx: f64) {
    let shift = |p: [f64; 3]| [((p[0] + dx) * 1000.0).round() / 1000.0, p[1], p[2]];
    let mut created = Vec::new();
    if !clip.fixtures.is_empty() || !clip.objects.is_empty() {
        let mut patch = show.clone();
        let edits: Vec<Edit> = clip
            .fixtures
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let mode = f.settings.dmx_mode.clone().unwrap_or_default();
                let fp = arklight_core::library().fixture(&f.type_id).and_then(|t| t.mode(Some(&mode))).map_or(0, |m| m.footprint());
                let (universe, address) = free_address(&patch, fp);
                patch.fixtures.push(arklight_live_protocol::show::FixturePatch { id: format!("_copie{i}"), fixture: f.type_id.clone(), mode, address, universe: Some(universe), ..Default::default() });
                let mut settings = match serde_json::to_value(&f.settings) {
                    Ok(Value::Object(m)) => m,
                    _ => serde_json::Map::new(),
                };
                settings.insert("universe".into(), json!(universe));
                settings.insert("dmxAddress".into(), json!(address));
                settings.remove("fixtureNumber");
                Edit::AddFixture { type_id: f.type_id.clone(), position: shift(f.position), rotation: f.rotation, name: None, settings }
            })
            .chain(clip.objects.iter().map(|o| Edit::AddObject { type_id: o.type_id.clone(), position: shift(o.position), rotation: o.rotation, name: None, props: o.props.as_object().cloned().unwrap_or_default() }))
            .collect();
        let before: Vec<String> = crate::simulator::stage_ids();
        crate::stage::edit(app, link, |doc| doc.apply(Edit::Batch(edits)));
        created = crate::simulator::stage_ids_after(&before);
    }
    // projecteurs du show (lyres, matrices) : recopiés dans le patch
    if !clip.customs.is_empty() {
        let customs = clip.customs.clone();
        crate::show_view::edit_pub(app, link, |s| {
            for f in customs {
                let fp = crate::lighting_view::footprint_of(s, &f);
                let (universe, address) = free_address(s, fp);
                let id = (1..).map(|n| format!("{}c{n}", f.id)).find(|id| !s.fixtures.iter().any(|x| &x.id == id)).unwrap_or_default();
                let mut copy = f.clone();
                copy.id = id.clone();
                copy.name = format!("{} {}", f.name, tr("(copie)", "(copy)"));
                copy.address = address;
                copy.universe = (universe != s.dmx.universe).then_some(universe);
                if let Some([x, y]) = copy.position {
                    copy.position = Some([(x + 0.05).min(1.0), y]);
                }
                s.fixtures.push(copy);
                created.push(id);
            }
        });
    }
    if !created.is_empty() {
        crate::simulator::select(app, created);
    }
}

/// Ré-adressage du patch : « conflicts » (seulement les projecteurs qui chevauchent un précédent
/// ou dépassent le canal 512), « selection » ou « all » (à la suite, en contournant les autres).
/// Rend le nombre de projecteurs déplacés et ceux qui n'ont pas trouvé de place.
pub fn readdress(show: &mut Show, scope: &str, selection: &[String]) -> (usize, Vec<String>) {
    let base = show.dmx.universe;
    let fp: Vec<usize> = show.fixtures.iter().map(|f| crate::lighting_view::footprint_of(show, f).max(1)).collect();
    let uni = |f: &arklight_live_protocol::show::FixturePatch| f.universe.unwrap_or(base);
    let overlaps = |taken: &[(u16, usize, usize)], u: u16, a: usize, b: usize| taken.iter().any(|(tu, ta, tb)| *tu == u && a <= *tb && *ta <= b);
    // projecteurs à placer
    let mut movable = vec![false; show.fixtures.len()];
    match scope {
        "conflicts" => {
            let mut placed: Vec<(u16, usize, usize)> = Vec::new();
            for (i, f) in show.fixtures.iter().enumerate() {
                let (a, b) = (f.address.max(1) as usize, f.address.max(1) as usize + fp[i] - 1);
                if b > 512 || overlaps(&placed, uni(f), a, b) {
                    movable[i] = true;
                } else {
                    placed.push((uni(f), a, b));
                }
            }
        }
        "selection" => {
            for (i, f) in show.fixtures.iter().enumerate() {
                movable[i] = selection.contains(&f.id);
            }
        }
        _ => movable.iter_mut().for_each(|m| *m = true),
    }
    let mut taken: Vec<(u16, usize, usize)> = show.fixtures.iter().enumerate().filter(|(i, _)| !movable[*i]).map(|(i, f)| (uni(f), f.address.max(1) as usize, f.address.max(1) as usize + fp[i] - 1)).collect();
    // départ : univers du show (tout), là où commence la sélection, ou le début de l'univers (conflits)
    let first = show.fixtures.iter().enumerate().filter(|(i, _)| movable[*i]).map(|(_, f)| (uni(f), f.address.max(1) as usize)).min();
    let mut cursor: (u16, usize) = match scope {
        "all" => (base, 1),
        "selection" => first.unwrap_or((base, 1)),
        _ => (base, 1),
    };
    let (mut moved, mut unplaced) = (0, Vec::new());
    for i in 0..show.fixtures.len() {
        if !movable[i] {
            continue;
        }
        let width = fp[i];
        // un conflit cherche d'abord dans son propre univers
        let (mut u, mut a) = if scope == "conflicts" { (uni(&show.fixtures[i]), 1) } else { cursor };
        let mut found = None;
        for _ in 0..(64 * 512) {
            if a + width - 1 > 512 {
                if u >= base.saturating_add(63) {
                    break;
                }
                u += 1;
                a = 1;
                continue;
            }
            match taken.iter().filter(|(tu, ta, tb)| *tu == u && a <= *tb && *ta <= a + width - 1).map(|t| t.2).max() {
                Some(end) => a = end + 1,
                None => {
                    found = Some((u, a));
                    break;
                }
            }
        }
        let Some((u, a)) = found else {
            unplaced.push(show.fixtures[i].name.clone());
            continue;
        };
        taken.push((u, a, a + width - 1));
        if scope != "conflicts" {
            cursor = (u, a + width);
        }
        let f = &mut show.fixtures[i];
        if f.address as usize != a || uni(f) != u {
            moved += 1;
        }
        f.address = a as u16;
        f.universe = (u != base).then_some(u);
    }
    (moved, unplaced)
}

/// Supprime la sélection : projecteurs (de la scène et du patch), objets.
fn delete(app: &AppWindow, link: &EngineLink, show: &Show, sel: &[String]) {
    let (fixtures, objects) = crate::simulator::stage_items(sel);
    if !fixtures.is_empty() || !objects.is_empty() {
        let mut edits = Vec::new();
        if !fixtures.is_empty() {
            edits.push(Edit::RemoveFixtures(fixtures.iter().map(|f| f.id.clone()).collect()));
        }
        edits.extend(objects.iter().map(|o| Edit::RemoveObject(o.id.clone())));
        crate::stage::edit(app, link, |doc| doc.apply(Edit::Batch(edits)));
    }
    let customs: Vec<String> = show.fixtures.iter().filter(|f| sel.contains(&f.id) && arklight_core::library().fixture(&f.fixture).is_none()).map(|f| f.id.clone()).collect();
    if !customs.is_empty() {
        crate::show_view::edit_pub(app, link, |s| {
            s.fixtures.retain(|f| !customs.contains(&f.id));
            for g in &mut s.groups {
                g.fixtures.retain(|id| !customs.contains(id));
            }
        });
    }
    crate::simulator::select(app, Vec::new());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ré-adressage : les conflits seuls bougent, le premier garde sa place ; « tout » range le
    /// patch à la suite sans chevauchement.
    #[test]
    fn readdress_fixes_conflicts_then_packs() {
        let mut show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        let ids: Vec<String> = show.fixtures.iter().map(|f| f.id.clone()).collect();
        let before = show.fixtures[0].clone();
        // le deuxième projecteur posé sur le premier
        show.fixtures[1].address = before.address;
        show.fixtures[1].universe = before.universe;
        assert!(!crate::lighting_view::fixture_conflicts(&show).is_empty());
        let (moved, unplaced) = readdress(&mut show, "conflicts", &[]);
        assert!(moved >= 1 && unplaced.is_empty());
        assert!(crate::lighting_view::fixture_conflicts(&show).is_empty(), "plus de conflit");
        assert_eq!(show.fixtures[0].address, before.address, "le premier garde sa place");
        let (_, unplaced) = readdress(&mut show, "all", &[]);
        assert!(unplaced.is_empty());
        assert!(crate::lighting_view::fixture_conflicts(&show).is_empty());
        assert_eq!(show.fixtures[0].address, 1, "tout à la suite depuis 1");
        assert_eq!(show.fixtures.iter().map(|f| f.id.clone()).collect::<Vec<_>>(), ids, "ordre et projecteurs gardés");
    }

    /// La bibliothèque compte les quatre onglets, replie une marque, trouve un projecteur par sa
    /// recherche ; la liste Scène montre les groupes, les projecteurs du patch et leurs conflits.
    #[test]
    fn library_and_scene_rows() {
        let lib = arklight_core::library();
        let p = Prefs::default();
        let (rows, counts) = library_rows(lib, "", &p);
        assert!(counts.iter().all(|c| *c > 0), "{counts:?}");
        let brand = rows.iter().find(|r| r.kind == "brand").expect("marque").id.to_string();
        let mut folded = p.clone();
        toggle_fold(&mut folded, &brand);
        let (rows2, _) = library_rows(lib, "", &folded);
        assert!(rows2.len() < rows.len());
        let (found, _) = library_rows(lib, "titan", &p);
        assert!(found.iter().any(|r| r.kind == "fixture" && r.id.contains("titan")));
        for tab in 1..4 {
            let (rows, _) = library_rows(lib, "", &Prefs { tab, ..Prefs::default() });
            assert!(rows.iter().any(|r| matches!(r.kind.as_str(), "grip" | "prop")), "onglet {tab}");
        }

        let mut show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        let first = show.fixtures[0].id.clone();
        show.groups.push(FixtureGroup { id: "gx".into(), name: "Face".into(), fixtures: vec![first.clone()] });
        // deux projecteurs à la même adresse : conflit signalé
        let mut twin = show.fixtures[0].clone();
        twin.id = "twin".into();
        show.fixtures.push(twin);
        let (rows, count) = scene_rows(&show, &[], &[first.clone()], &|_| [0.0; 3], "", &Prefs::default());
        assert!(rows.iter().any(|r| r.kind == "group" && r.selected));
        assert!(rows.iter().any(|r| r.kind == "fixture" && r.id == "twin" && r.warn));
        assert_eq!(count, format!("({})", show.fixtures.len()));
        let (rows, _) = scene_rows(&show, &[], &[], &|_| [0.0; 3], "zzz-rien", &Prefs::default());
        assert!(rows.iter().any(|r| r.kind == "empty"));
    }
}
