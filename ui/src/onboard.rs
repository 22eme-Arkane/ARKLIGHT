//! Face avant du projecteur choisi (page Lumière, vue « Face avant ») : écran, touches, molettes
//! et voyants simulés par `arklight-onboard` d'ARKLIGHT (Astera à écran, à bouton, AsteraBox,
//! panneaux ARRI, Aputure…). Reprise de `arklight-desktop/src/onboard_panel.rs` (même auteur,
//! Apache-2.0) : l'écran est dessiné en SVG puis rendu en image (`arklight-plot`).
//!
//! Le projecteur est reconstruit à partir du patch (`FixturePatch`) comme dans le simulateur. Ce
//! qu'un geste change revient au patch : univers, adresse et mode DMX dans leurs champs, les autres
//! réglages du menu dans `FixturePatch::onboard` ; l'état simulé (allumage, réglage manuel) reste
//! dans l'interface (en show, le DMX du moteur commande le projecteur).

use crate::engine_link::EngineLink;
use crate::show_view;
use crate::{AppWindow, FaceCell, FaceItem, FacePanel, FaceRow, RemoteKey};
use arklight_core::engine::Runtime;
use arklight_core::library::library;
use arklight_core::project::Fixture;
use arklight_live_protocol::show::{FixturePatch, Show};
use arklight_onboard::screen::{Align, Palette};
use arklight_onboard::{DisplaySpec, Element, Env, Leds, Outcome, Prim, Screen};
use serde_json::{Map, Value};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::time::Instant;

struct State {
    onboard: arklight_onboard::Onboard,
    runtimes: HashMap<String, Runtime>,
    /// état simulé de chaque projecteur (`Fixture::state`)
    states: HashMap<String, Value>,
    /// angle affiché des molettes (degrés)
    angles: HashMap<String, f32>,
    clock: Instant,
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        let s = st.get_or_insert_with(|| State { onboard: arklight_onboard::Onboard::new(), runtimes: HashMap::new(), states: HashMap::new(), angles: HashMap::new(), clock: Instant::now() });
        f(s)
    })
}

/// Projecteur de la bibliothèque reconstruit à partir du patch (réglages du menu compris).
fn fixture_of(show: &Show, f: &FixturePatch, state: Option<&Value>) -> Option<Fixture> {
    let ty = library().fixture(&f.fixture)?;
    let mut settings = f.onboard.clone();
    settings.insert("universe".into(), Value::from(f.universe.unwrap_or(show.dmx.universe)));
    settings.insert("dmxAddress".into(), Value::from(f.address));
    if !f.mode.is_empty() {
        settings.insert("dmxMode".into(), Value::from(f.mode.clone()));
    }
    // en show, le projecteur est piloté en DMX par câble
    settings.entry("source").or_insert_with(|| Value::from("dmx"));
    settings.entry("wired").or_insert_with(|| Value::from(true));
    settings.entry("crmxLinked").or_insert_with(|| Value::from(false));
    let state = state.cloned().unwrap_or_else(|| serde_json::json!({ "power": true }));
    let mut fx: Fixture = serde_json::from_value(serde_json::json!({ "id": f.id, "type": f.fixture, "name": f.name, "settings": settings, "state": state })).ok()?;
    fx.apply_defaults(ty);
    Some(fx)
}

/// Projecteurs de la bibliothèque du show, dans l'ordre du patch.
fn fixtures_of(show: &Show, states: &HashMap<String, Value>) -> Vec<Fixture> {
    show.fixtures.iter().filter_map(|f| fixture_of(show, f, states.get(&f.id))).collect()
}

/// Univers où le moteur envoie du DMX (les projecteurs y voient un signal).
fn live_universes(show: &Show) -> HashSet<u32> {
    show.fixtures.iter().map(|f| f.universe.unwrap_or(show.dmx.universe) as u32).collect()
}

/// Une image du moteur lumière d'ARKLIGHT : entrée du projecteur (câble, CRMX, autonome) et
/// présence du signal, lues par l'écran (« XLR-DMX: LINK OK »). Les trames elles-mêmes ne sont pas
/// nécessaires : le moteur d'ArkLight envoie sur tous les univers du patch.
fn run_light(f: &Fixture, live: &HashSet<u32>, time: f64, rt: &mut Runtime) {
    let Some(ty) = library().fixture(&f.type_id) else { return };
    let dmx = arklight_core::engine::Universes::new();
    let ctx = arklight_core::engine::Ctx { dmx: &dmx, live, time };
    let mut out = vec![0.0; ty.pixels.max(1) * 3];
    let _ = arklight_core::engine::compute_output(f, ty, &ctx, &mut out, rt);
}

/// Le projecteur `id` a-t-il une face avant simulée ?
pub fn has_panel(show: &Show, id: &str) -> bool {
    show.fixtures.iter().find(|f| f.id == id).and_then(|f| library().fixture(&f.fixture)).is_some_and(|ty| arklight_onboard::Panel::for_type(ty).is_some())
}

/// Geste sur la face avant.
pub enum Gesture {
    Press(String),
    Release(String),
    Turn(String, i32),
    Shake,
}

/// Applique un geste sur la face avant du projecteur choisi.
pub fn gesture(app: &AppWindow, link: &EngineLink, g: Gesture) {
    let id = crate::lighting_view::selected_fixture();
    let Some(show) = show_view::current() else { return };
    let out = with_state(|s| {
        let time = s.clock.elapsed().as_secs_f64();
        let fixtures = fixtures_of(&show, &s.states);
        let f = fixtures.iter().find(|f| f.id == id)?;
        let live = live_universes(&show);
        let env = Env { time, fixtures: &fixtures, live: &live, app_connected: false };
        let rt = s.runtimes.entry(id.clone()).or_default();
        Some(match g {
            Gesture::Press(k) => s.onboard.press(f, rt, &env, &k),
            Gesture::Release(k) => s.onboard.release(f, rt, &env, &k),
            Gesture::Turn(k, n) => {
                *s.angles.entry(k.clone()).or_insert(0.0) += 15.0 * n as f32;
                s.onboard.turn(f, rt, &env, &k, n)
            }
            Gesture::Shake => {
                s.onboard.shake(f, rt, &env);
                Outcome::default()
            }
        })
    });
    if let Some(out) = out {
        apply_outcome(app, link, &id, out);
    }
    refresh(app, link);
}

/// Ce qu'un geste a changé : patch (univers, adresse, mode, réglages du menu) et état simulé.
fn apply_outcome(app: &AppWindow, link: &EngineLink, id: &str, out: Outcome) {
    if out.is_empty() {
        return;
    }
    if !out.state.is_empty() {
        with_state(|s| {
            let st = s.states.entry(id.to_string()).or_insert_with(|| serde_json::json!({ "power": true }));
            if let Value::Object(m) = st {
                m.extend(out.state.clone());
            }
        });
    }
    let mut patches: Vec<(String, Map<String, Value>)> = Vec::new();
    if !out.settings.is_empty() {
        patches.push((id.to_string(), out.settings.clone()));
    }
    for r in &out.others {
        if !r.settings.is_empty() {
            patches.push((r.id.clone(), r.settings.clone()));
        }
    }
    if !patches.is_empty() {
        show_view::edit_pub(app, link, |show| {
            for (fid, settings) in &patches {
                if let Some(f) = show.fixtures.iter_mut().find(|f| &f.id == fid) {
                    apply_settings(f, settings);
                }
            }
        });
    }
    // AsteraBox : projecteurs liés ou déliés, entrée à redétecter
    with_state(|s| {
        for r in out.others.iter().filter(|r| r.relatch) {
            let rt = s.runtimes.entry(r.id.clone()).or_default();
            s.onboard.relatch(&r.id, rt, r.unlinked);
        }
    });
}

/// Réglages du menu reportés dans le patch.
pub fn apply_settings(f: &mut FixturePatch, settings: &Map<String, Value>) {
    for (k, v) in settings {
        match k.as_str() {
            "dmxAddress" => {
                if let Some(a) = v.as_u64() {
                    f.address = a.clamp(1, 512) as u16;
                }
            }
            "universe" => {
                if let Some(u) = v.as_u64() {
                    f.universe = Some(u.min(u16::MAX as u64) as u16);
                }
            }
            "dmxMode" => {
                if let Some(m) = v.as_str() {
                    f.mode = m.to_string();
                }
            }
            // reconstruits à chaque fois
            "source" | "wired" if v == &Value::Bool(true) || v.as_str() == Some("dmx") => {}
            _ => {
                f.onboard.insert(k.clone(), v.clone());
            }
        }
    }
}

/// Dessine la face avant du projecteur choisi (appelé ~20 fois par seconde quand elle est montrée).
pub fn refresh(app: &AppWindow, link: &EngineLink) {
    let id = crate::lighting_view::selected_fixture();
    let panel = app.global::<FacePanel>();
    let Some(show) = show_view::current() else { return };
    let scale = app.window().scale_factor();
    let drawn = with_state(|s| {
        let time = s.clock.elapsed().as_secs_f64();
        let fixtures = fixtures_of(&show, &s.states);
        let f = fixtures.iter().find(|f| f.id == id)?;
        let live = live_universes(&show);
        let env = Env { time, fixtures: &fixtures, live: &live, app_connected: false };
        let rt = s.runtimes.entry(id.clone()).or_default();
        s.onboard.panel(f)?;
        run_light(f, &live, time, rt);
        let ticked = s.onboard.tick(f, rt, &env);
        let screen = s.onboard.display(f, rt, &env);
        let leds = s.onboard.leds(f, rt, &env);
        let hint = s.onboard.hint(f, rt, &env);
        let p = s.onboard.peek(&id)?;
        let face = p.face();
        let screen_img = face.display.as_ref().map(|spec| (screen_image(&screen, spec, scale), spec.w as f32 * spec.zoom.max(1.0) as f32, spec.h as f32 * spec.zoom.max(1.0) as f32));
        let astera = matches!(face.style.as_str(), "tube" | "ax2" | "v5square" | "quik" | "dual" | "art7" | "bulb" | "ax3" | "ax1");
        let held = |key: &str| p.held_for(key, time);
        let rows = rows(&face.rows, &leds, time, &held, &s.angles, !astera);
        Some((ticked, screen_img, face.style.clone(), rows, hint, face.note.clone()))
    });
    let Some((ticked, screen_img, style, rows, hint, note)) = drawn else {
        panel.set_panel_rows(ModelRc::default());
        panel.set_panel_style(SharedString::new());
        panel.set_panel_hint(SharedString::new());
        panel.set_panel_note(SharedString::new());
        return;
    };
    match screen_img {
        Some((img, w, h)) => {
            if let Some(img) = img {
                panel.set_panel_screen(img);
            }
            panel.set_panel_screen_width(w);
            panel.set_panel_screen_height(h);
        }
        None => {
            panel.set_panel_screen_width(0.0);
            panel.set_panel_screen_height(0.0);
        }
    }
    panel.set_panel_style(style.as_str().into());
    set_rows(&panel, rows);
    // ⏻ absent de la police de l'interface : nommé
    panel.set_panel_hint(hint.replace('⏻', "« marche »").as_str().into());
    panel.set_panel_note(note.as_str().into());
    // appui long, fin de message… : ce que le temps a changé
    apply_outcome(app, link, &id, ticked);
}

/// Rangées mises à jour sur place quand la face garde sa forme (une molette tournée à la souris
/// n'est pas recréée en plein geste).
fn set_rows(panel: &FacePanel, rows: Vec<FaceRow>) {
    let model = panel.get_panel_rows();
    let same = model.row_count() == rows.len()
        && rows.iter().enumerate().all(|(i, r)| {
            model.row_data(i).is_some_and(|o| {
                o.cells.row_count() == r.cells.row_count()
                    && (0..r.cells.row_count()).all(|j| match (o.cells.row_data(j), r.cells.row_data(j)) {
                        (Some(a), Some(b)) => a.col == b.col && a.row == b.row && a.items.row_count() == b.items.row_count(),
                        _ => false,
                    })
            })
        });
    if !same {
        panel.set_panel_rows(ModelRc::new(VecModel::from(rows)));
        return;
    }
    for (i, r) in rows.iter().enumerate() {
        let Some(o) = model.row_data(i) else { continue };
        for j in 0..r.cells.row_count() {
            let (Some(oc), Some(nc)) = (o.cells.row_data(j), r.cells.row_data(j)) else { continue };
            for k in 0..nc.items.row_count() {
                let Some(item) = nc.items.row_data(k) else { continue };
                if oc.items.row_data(k).as_ref() != Some(&item) {
                    oc.items.set_row_data(k, item);
                }
            }
        }
    }
}

// ── télécommandes infrarouges (reprises de `arklight-desktop/src/remote.rs`) ──

/// Couleur de l'anneau d'une touche de l'ARC1 (photos officielles).
fn arc1_ring(key: &str) -> u32 {
    match key {
        "RED" => 0xe53935,
        "ORANGE" => 0xfb8c00,
        "YELLOW" => 0xfdd835,
        "GREEN" => 0x43a047,
        "CYAN" => 0x00acc1,
        "BLUE" => 0x3949ab,
        "PINK" => 0xec407a,
        "MAGENTA" => 0x8e24aa,
        "WARM WHITE" => 0xfbc02d,
        _ => 0xd8dce0,
    }
}

/// Fond d'une touche de l'ARC3.
fn arc3_fill(key: &str) -> u32 {
    match key {
        "2400 K" => 0xd98a2b,
        "2700 K" => 0xe3a24a,
        "3000 K" => 0xe8b765,
        "3200 K" => 0xeec986,
        "3500 K" => 0xf2d9a6,
        "4000 K" => 0xf5e6c6,
        "4500 K" => 0xf6eedc,
        "5000 K" => 0xecedee,
        "5500 K" => 0xe3e6e9,
        "6000 K" => 0xd7dde3,
        "6500 K" => 0xc7d3df,
        "10000 K" => 0xa9c8ea,
        "BLUE MODE 1/2" | "BLUE MODE 2/2" => 0x2b2f7a,
        "MAX RUNTIME" => 0xd32f2f,
        _ => 0xf4f5f6,
    }
}

/// Touches de la télécommande (`arc3` : ARC3, sinon ARC1), 4 × 7 dans l'ordre de lecture.
pub fn remote_keys(arc3: bool) -> Vec<RemoteKey> {
    use arklight_onboard::ir_remote::{ARC1_KEYS, ARC3_KEYS};
    let plan = if arc3 { ARC3_KEYS } else { ARC1_KEYS };
    plan.iter()
        .flatten()
        .map(|k| match k {
            None => RemoteKey { empty: true, ..RemoteKey::default() },
            Some(id) => {
                let label = if arc3 {
                    id.to_string()
                } else {
                    match *id {
                        "SPEED4" => "↑ 4".into(),
                        "SPEED3" => "↑ 3".into(),
                        "SPEED2" => "↑ 2".into(),
                        "SPEED1" => "↑ 1".into(),
                        "STOP" => "■".into(),
                        "RUN5" => "5h".into(),
                        "RUN8" => "8h".into(),
                        "RUN12" => "12h".into(),
                        other => other.to_string(),
                    }
                };
                let dark_text = arc3 && !(id.contains("BLUE") || id.contains("MAX"));
                let word = label.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(0) as i32;
                RemoteKey {
                    id: (*id).into(),
                    word,
                    label: label.into(),
                    ring: rgb(if arc3 { 0xb7bcc2 } else { arc1_ring(id) }),
                    fill: rgb(if arc3 { arc3_fill(id) } else { 0x08090a }),
                    ink: rgb(if dark_text { 0x222222 } else { 0xffffff }),
                    empty: false,
                }
            }
        })
        .collect()
}

/// Télécommande : changer de modèle, ou appuyer sur une touche (visée : le projecteur choisi ou
/// tous les Astera du patch) ; compte rendu « POWER ON → Tube 1 : OK · … ».
pub fn remote(app: &AppWindow, link: &EngineLink, what: &str, arg: &str) {
    let panel = app.global::<FacePanel>();
    if what == "model" {
        let arc3 = arg == "1";
        panel.set_remote_model(if arc3 { 1 } else { 0 });
        panel.set_remote_keys(ModelRc::new(VecModel::from(remote_keys(arc3))));
        panel.set_remote_feedback(SharedString::new());
        return;
    }
    let Some(show) = show_view::current() else { return };
    let lib = library();
    let all = panel.get_remote_all();
    let selected = crate::lighting_view::selected_fixture();
    let (feedback, outcomes) = with_state(|s| {
        let time = s.clock.elapsed().as_secs_f64();
        let fixtures = fixtures_of(&show, &s.states);
        let targets: Vec<&Fixture> = fixtures.iter().filter(|f| if all { lib.fixture(&f.type_id).is_some_and(|t| t.is_astera_v5()) } else { f.id == selected }).collect();
        if targets.is_empty() {
            return ("Vise un projecteur Astera : choisis-le dans le patch, ou « Tous les Astera ».".to_string(), Vec::new());
        }
        let mut results = Vec::new();
        let mut outcomes = Vec::new();
        for f in targets {
            let Some(ty) = lib.fixture(&f.type_id) else { continue };
            let rt = s.runtimes.entry(f.id.clone()).or_default();
            let ext = s.onboard.astera(&f.id);
            let r = arklight_onboard::apply_ir_key(f, ty, rt, ext, arg, time);
            let what = if r.accepted { "OK".to_owned() } else { "ignoré".to_owned() };
            results.push(format!("{} : {what}{}", f.name, r.note.map(|n| format!(" ({n})")).unwrap_or_default()));
            if let Some(out) = r.changes {
                outcomes.push((f.id.clone(), out));
            }
        }
        (format!("{arg} → {}", results.join(" · ")), outcomes)
    });
    for (id, out) in outcomes {
        apply_outcome(app, link, &id, out);
    }
    panel.set_remote_feedback(feedback.into());
}

/// Titre de la vue : « Tube 1 — Astera Titan Tube ».
pub fn title(show: &Show, id: &str) -> String {
    show.fixtures
        .iter()
        .find(|f| f.id == id)
        .map(|f| match library().fixture(&f.fixture) {
            Some(ty) => format!("{} — {}", f.name, ty.name),
            None => f.name.clone(),
        })
        .unwrap_or_default()
}

/// Le projecteur a été retiré du patch : son état simulé est oublié.
pub fn forget(id: &str) {
    with_state(|s| {
        s.onboard.forget(id);
        s.runtimes.remove(id);
        s.states.remove(id);
    });
}

// ── dessin (repris d'ARKLIGHT) ──

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Couleur d'un nom de la palette (« fg », « dim », « accent »…) ou couleur CSS.
fn color(name: Option<&str>, pal: &Palette, default: &str) -> String {
    match name.unwrap_or(default) {
        "fg" => pal.fg.clone(),
        "bg" => pal.bg.clone(),
        "dim" => pal.dim.clone(),
        "accent" => pal.accent.clone(),
        "off" => pal.off.clone(),
        other => other.to_owned(),
    }
}

fn default_palette(spec: &DisplaySpec) -> Palette {
    spec.palette.clone().unwrap_or_else(|| match spec.kind {
        arklight_onboard::screen::DisplayKind::Lcd => Palette { bg: "#9fc23a".into(), fg: "#1b2410".into(), dim: "#5d7330".into(), accent: "#1b2410".into(), off: "#2a3020".into() },
        _ => Palette { bg: "#000000".into(), fg: "#e8f4ff".into(), dim: "#5b6b78".into(), accent: "#ffffff".into(), off: "#050607".into() },
    })
}

/// Écran en SVG, à la taille de l'écran simulé (pixels de l'écran).
fn screen_svg(screen: &Screen, spec: &DisplaySpec) -> String {
    let (w, h) = (spec.w, spec.h);
    let pal = default_palette(spec);
    let mut s = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#);
    match screen {
        Screen::None => {
            let _ = write!(s, r#"<rect width="{w}" height="{h}" fill="{}"/>"#, pal.off);
        }
        Screen::Text(t) => {
            if t.off {
                let _ = write!(s, r#"<rect width="{w}" height="{h}" fill="{}"/>"#, pal.off);
            } else {
                let fg = if t.dim { pal.dim.clone() } else { pal.fg.clone() };
                let _ = write!(s, r#"<rect width="{w}" height="{h}" fill="{}"/>"#, pal.bg);
                let mut y = 1.0;
                if let Some(i) = &t.icons {
                    // batterie (en haut à droite), prise, Bluetooth
                    let bw = 14.0;
                    let x = w - bw - 3.0;
                    let _ = write!(s, r#"<rect x="{x}" y="1.5" width="{bw}" height="6" fill="none" stroke="{fg}" stroke-width="1"/><rect x="{}" y="3" width="1.5" height="3" fill="{fg}"/>"#, x + bw);
                    let fill = (bw - 2.0) * (i.battery / 100.0).clamp(0.0, 1.0);
                    let _ = write!(s, r#"<rect x="{}" y="2.5" width="{fill}" height="4" fill="{fg}"/>"#, x + 1.0);
                    if i.plug {
                        let _ = write!(s, r#"<text x="{}" y="7.5" font-family="Consolas" font-size="8" fill="{fg}">⚡</text>"#, x - 9.0);
                    }
                    if i.bt {
                        let _ = write!(s, r#"<text x="2" y="7.5" font-family="Consolas" font-size="8" fill="{fg}">ʙ{}</text>"#, if i.bt_waves { " )))" } else { "" });
                    }
                    y = 10.0;
                }
                let n = t.lines.len().max(1) as f64;
                let size = if t.big { ((h - y) / n * 0.62).min(18.0) } else { ((h - y) / n * 0.72).min(10.0) };
                let step = (h - y) / n;
                for (k, l) in t.lines.iter().enumerate() {
                    let top = y + step * k as f64;
                    let base = top + step / 2.0 + size * 0.36;
                    let size = if l.emphasis { size * 1.3 } else { size };
                    // la ligne tient dans la largeur de l'écran (police à chasse fixe : 0,55 em par lettre)
                    let chars = (l.text.chars().count() + l.value.as_ref().map_or(0, |v| v.chars().count() + 1)).max(1) as f64;
                    let size = size.min((w - 6.0) / (chars * 0.55));
                    let (bgc, txt) = if l.inverse || l.selected { (Some(fg.clone()), pal.bg.clone()) } else { (None, fg.clone()) };
                    if let Some(b) = bgc {
                        let _ = write!(s, r#"<rect x="0" y="{top}" width="{w}" height="{step}" fill="{b}"/>"#);
                    }
                    let anchor = if t.big { "middle" } else { "start" };
                    let x = if t.big { w / 2.0 } else { 3.0 };
                    let _ = write!(s, r#"<text x="{x}" y="{base}" font-family="Consolas" font-size="{size}" text-anchor="{anchor}" fill="{txt}">{}</text>"#, esc(&l.text));
                    if let Some(v) = &l.value {
                        let _ = write!(s, r#"<text x="{}" y="{base}" font-family="Consolas" font-size="{size}" text-anchor="end" fill="{txt}">{}</text>"#, w - 3.0, esc(v));
                    }
                }
            }
        }
        Screen::Draw(d) => {
            let _ = write!(s, r#"<rect width="{w}" height="{h}" fill="{}"/>"#, if d.off { &pal.off } else { &pal.bg });
            if !d.off {
                let _ = write!(s, r#"<g opacity="{}">"#, if d.dim { 0.45 } else { 1.0 });
                for p in &d.prims {
                    match p {
                        Prim::Rect(r) => {
                            let fill = r.fill.as_deref().map_or("none".to_owned(), |c| color(Some(c), &pal, "fg"));
                            let stroke = r.stroke.as_deref().map_or("none".to_owned(), |c| color(Some(c), &pal, "fg"));
                            let _ = write!(s, r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{fill}" stroke="{stroke}" stroke-width="1"/>"#, r.x, r.y, r.w, r.h);
                        }
                        Prim::Line(l) => {
                            let _ = write!(s, r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="{}"/>"#, l.x1, l.y1, l.x2, l.y2, color(l.color.as_deref(), &pal, "fg"), l.w.unwrap_or(1.0));
                        }
                        Prim::Ring(r) => {
                            let width = r.w.unwrap_or(2.0);
                            let track = color(r.track.as_deref(), &pal, "dim");
                            let _ = write!(s, r#"<circle cx="{}" cy="{}" r="{}" fill="none" stroke="{track}" stroke-width="{width}"/>"#, r.x, r.y, r.r);
                            let v = r.v.clamp(0.0, 1.0);
                            if v > 0.0 {
                                let c = std::f64::consts::TAU * r.r;
                                let _ = write!(
                                    s,
                                    r#"<circle cx="{}" cy="{}" r="{}" fill="none" stroke="{}" stroke-width="{width}" stroke-dasharray="{} {}" transform="rotate(-90 {} {})"/>"#,
                                    r.x,
                                    r.y,
                                    r.r,
                                    color(r.color.as_deref(), &pal, "accent"),
                                    c * v,
                                    c,
                                    r.x,
                                    r.y
                                );
                            }
                        }
                        Prim::Text(t) => {
                            let fg = color(t.color.as_deref(), &pal, "fg");
                            let anchor = match t.align {
                                Align::Left => "start",
                                Align::Center => "middle",
                                Align::Right => "end",
                            };
                            let family = if t.font.as_deref() == Some("seg") || t.font.as_deref() == Some("mono") { "Consolas" } else { "Segoe UI" };
                            let weight = if t.bold { "700" } else { "400" };
                            let base = t.y + t.s * 0.82;
                            if t.inv {
                                let tw = t.w.unwrap_or(t.text.chars().count() as f64 * t.s * 0.6);
                                let x0 = match t.align {
                                    Align::Left => t.x - 1.0,
                                    Align::Center => t.x - tw / 2.0 - 1.0,
                                    Align::Right => t.x - tw - 1.0,
                                };
                                let _ = write!(s, r#"<rect x="{x0}" y="{}" width="{}" height="{}" fill="{fg}"/>"#, t.y - 1.0, tw + 2.0, t.s + 2.0);
                            }
                            let fill = if t.inv { pal.bg.clone() } else { fg };
                            // trop long pour sa place : le texte est resserré
                            let est = t.text.chars().count() as f64 * t.s * 0.6;
                            let fit = match t.w {
                                Some(w) if est > w => format!(r#" textLength="{w}" lengthAdjust="spacingAndGlyphs""#),
                                _ => String::new(),
                            };
                            let spacing = t.spacing.map_or(String::new(), |sp| format!(r#" letter-spacing="{sp}""#));
                            let _ = write!(s, r#"<text x="{}" y="{base}" font-family="{family}" font-weight="{weight}" font-size="{}" text-anchor="{anchor}" fill="{fill}"{fit}{spacing}>{}</text>"#, t.x, t.s, esc(&t.text));
                        }
                    }
                }
                s.push_str("</g>");
            }
        }
    }
    s.push_str("</svg>");
    s
}

/// Image de l'écran (agrandie de `zoom` × `scale`).
fn screen_image(screen: &Screen, spec: &DisplaySpec, scale: f32) -> Option<slint::Image> {
    let svg = screen_svg(screen, spec);
    let z = spec.zoom.max(1.0) * scale as f64;
    let (pw, ph) = ((spec.w * z).round() as u32, (spec.h * z).round() as u32);
    let rgba = arklight_plot::rasterize(&svg, pw, ph);
    if rgba.len() != (pw * ph * 4) as usize {
        return None;
    }
    Some(slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&rgba, pw, ph)))
}

fn led_color(name: &str) -> slint::Color {
    let (r, g, b) = match name {
        "red" => (255, 59, 48),
        "green" => (52, 211, 89),
        "blue" => (64, 140, 255),
        "yellow" | "amber" | "orange" => (255, 184, 48),
        "white" => (240, 240, 240),
        "cyan" => (60, 220, 230),
        "magenta" | "purple" => (220, 80, 230),
        _ => {
            let hex = name.trim_start_matches('#');
            let v = u32::from_str_radix(hex, 16).unwrap_or(0xffffff);
            ((v >> 16) as u8, (v >> 8) as u8, v as u8)
        }
    };
    slint::Color::from_rgb_u8(r, g, b)
}

fn item(kind: &str, id: &str, label: &str) -> FaceItem {
    FaceItem { kind: kind.into(), id: id.into(), label: label.into(), ..FaceItem::default() }
}

fn rgb(hex: u32) -> slint::Color {
    slint::Color::from_rgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Capuchon et bague d'une touche d'après sa forme (« round small », « yellow », « ring-red »…).
fn key_look(it: &mut FaceItem, shape: &str) {
    let has = |w: &str| shape.split_whitespace().any(|x| x == w);
    it.round = has("round");
    it.small = has("small");
    it.rect = has("rect");
    it.icon = has("icon");
    it.logo = has("logo");
    it.dual = has("dual-key");
    it.link = has("link-key");
    let (light, dark) = if has("yellow") {
        (0xffe680, 0xd9a400)
    } else if has("green") {
        (0x7be38f, 0x1f8a3a)
    } else if has("red") {
        (0xff8a80, 0xb3261e)
    } else if has("blue") {
        (0x8cc4ff, 0x1d5fc4)
    } else {
        (0x44484f, 0x121417)
    };
    it.cap_light = rgb(light);
    it.cap_dark = rgb(dark);
    let ring = shape.split_whitespace().find_map(|w| w.strip_prefix("ring-")).and_then(|c| match c {
        "red" => Some(0xd9342b),
        "yellow" => Some(0xf2c230),
        "orange" => Some(0xf28a30),
        "lightblue" => Some(0x8cc8ff),
        "blue" => Some(0x3d7bff),
        "darkblue" => Some(0x2340a8),
        _ => None,
    });
    it.ring = ring.map_or(slint::Color::from_argb_u8(255, 0, 0, 0), rgb);
}

/// Rangées de la face avant : cases (un élément ou une colonne), voyants allumés, angle des
/// molettes, durée des appuis. `wrap` : une rangée trop large passe à la ligne (faces des
/// marques ; les claviers Astera gardent leur disposition).
fn rows(rows: &[Vec<Element>], leds: &Leds, time: f64, held: &dyn Fn(&str) -> f64, angles: &HashMap<String, f32>, wrap: bool) -> Vec<FaceRow> {
    let one = |e: &Element| -> Option<FaceItem> {
        let mut it = match e {
            Element::Led { id, label, .. } => {
                let mut it = item("led", id, label);
                if let Some(l) = leds.get(id) {
                    // clignotement : allumé la moitié de chaque période
                    it.lit = l.blink_hz <= 0.0 || (time * l.blink_hz) % 1.0 < 0.5;
                    it.color = led_color(&l.color);
                }
                it
            }
            Element::Key { id, label, shape, alt, .. } => {
                let mut it = item("key", id, label);
                it.shape = shape.as_str().into();
                it.sub = alt.as_deref().unwrap_or_default().into();
                key_look(&mut it, shape);
                it.held = held(id) as f32;
                it
            }
            Element::Knob { id, label, push, pointer, cap, size } => {
                let mut it = item("knob", id, label);
                it.push = *push;
                it.pointer = *pointer || cap != "blue";
                it.size = size.as_str().into();
                it.angle = angles.get(id).copied().unwrap_or(0.0);
                let (light, dark) = match cap.as_str() {
                    "blue" => (0x6aa8ff, 0x1c4ea8),
                    "red" => (0xff7a6a, 0xa8261c),
                    _ => (0x3a3d43, 0x16181b),
                };
                it.cap_light = rgb(light);
                it.cap_dark = rgb(dark);
                it.ring = rgb(if cap == "yellow" { 0xe3b21c } else { 0x0b0c0e });
                it
            }
            Element::Text { text } => item("text", "", text),
            Element::Shake { label } => item("shake", "", label),
            Element::Display => item("display", "", ""),
            Element::IrWindow => item("ir", "", ""),
            Element::Slider => item("slider", "", ""),
            Element::Col { .. } => return None,
        };
        // faces des marques : légendes en capitales
        if wrap {
            it.label = it.label.to_uppercase().into();
        }
        Some(it)
    };
    let cell = |e: &Element| -> Option<FaceCell> {
        match e {
            Element::Col { items, row } => {
                let list: Vec<FaceItem> = items.iter().filter_map(one).collect();
                (!list.is_empty()).then(|| FaceCell { col: true, row: *row, items: ModelRc::new(VecModel::from(list)) })
            }
            e => one(e).map(|it| FaceCell { col: false, row: false, items: ModelRc::new(VecModel::from(vec![it])) }),
        }
    };
    // largeur à l'écran d'une case (pixels, à peu près)
    fn width(c: &FaceCell) -> f32 {
        let w = |it: &FaceItem| -> f32 {
            let chars = |t: &SharedString| t.chars().count() as f32;
            let text = chars(&it.label).max(chars(&it.sub)) * 5.5;
            match it.kind.as_str() {
                "key" => (if it.rect || it.round { 30f32 } else { 24.0 }).max(text.min(76.0)),
                "knob" => (match it.size.as_str() {
                    "l" => 58f32,
                    "s" => 34.0,
                    _ => 46.0,
                })
                .max(text.min(76.0)),
                "led" => 8f32.max(text),
                "display" => 200.0,
                _ => text + 4.0,
            }
        };
        let items: Vec<FaceItem> = c.items.iter().collect();
        if c.col && !c.row { items.iter().map(w).fold(0.0, f32::max) } else { items.iter().map(w).sum::<f32>() + 18.0 * items.len().saturating_sub(1) as f32 }
    }
    // la vue « Face avant » est large : les faces des marques passent à la ligne au-delà
    const BUDGET: f32 = 520.0;
    let mut out = Vec::new();
    for r in rows {
        let cells: Vec<FaceCell> = r.iter().filter_map(cell).collect();
        if !wrap {
            if !cells.is_empty() {
                out.push(FaceRow { cells: ModelRc::new(VecModel::from(cells)) });
            }
            continue;
        }
        let mut line: Vec<FaceCell> = Vec::new();
        let mut used = 0.0;
        for c in cells {
            let w = width(&c);
            if !line.is_empty() && used + 12.0 + w > BUDGET {
                out.push(FaceRow { cells: ModelRc::new(VecModel::from(std::mem::take(&mut line))) });
                used = 0.0;
            }
            used += if line.is_empty() { w } else { 12.0 + w };
            line.push(c);
        }
        if !line.is_empty() {
            out.push(FaceRow { cells: ModelRc::new(VecModel::from(line)) });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Le menu de la face avant change l'adresse DMX : elle revient dans le patch ; les autres
    /// réglages sont gardés dans `onboard`.
    #[test]
    fn settings_back_to_patch() {
        let mut f = FixturePatch { id: "t".into(), fixture: "astera.titan".into(), mode: "1".into(), address: 1, ..Default::default() };
        let mut m = Map::new();
        m.insert("dmxAddress".into(), Value::from(42));
        m.insert("universe".into(), Value::from(3));
        m.insert("dmxMode".into(), Value::from("2"));
        m.insert("brightness".into(), Value::from(80));
        m.insert("wired".into(), Value::from(true));
        apply_settings(&mut f, &m);
        assert_eq!((f.address, f.universe, f.mode.as_str()), (42, Some(3), "2"));
        assert_eq!(f.onboard.get("brightness"), Some(&Value::from(80)));
        assert!(!f.onboard.contains_key("wired"));
    }

    /// Télécommandes : 28 emplacements (4 × 7) ; l'ARC3 a des emplacements vides.
    #[test]
    fn remote_layouts() {
        assert_eq!(remote_keys(false).len(), 28);
        assert!(remote_keys(false).iter().all(|k| !k.empty));
        assert_eq!(remote_keys(true).iter().filter(|k| k.empty).count(), 2);
    }

    /// Un Titan du patch a une face avant (Astera à écran) ; on navigue dans son menu.
    #[test]
    fn titan_panel_from_patch() {
        let mut show = Show::empty("t");
        show.fixtures.push(FixturePatch { id: "t1".into(), name: "Tube 1".into(), fixture: "astera.titan".into(), mode: String::new(), address: 10, ..Default::default() });
        assert!(has_panel(&show, "t1"));
        let titan = show.fixtures.last().cloned().expect("titan");
        let fx = fixture_of(&show, &titan, None).expect("projecteur");
        assert_eq!(fx.settings.dmx_address, Some(10));
        let mut onboard = arklight_onboard::Onboard::new();
        let mut rt = Runtime::default();
        let fixtures = vec![fx.clone()];
        let live = live_universes(&show);
        for (time, down) in [(1.0, true), (1.1, false)] {
            let env = Env { time, fixtures: &fixtures, live: &live, app_connected: false };
            let _ = if down { onboard.press(&fx, &mut rt, &env, "enter") } else { onboard.release(&fx, &mut rt, &env, "enter") };
        }
        let env = Env { time: 1.2, fixtures: &fixtures, live: &live, app_connected: false };
        let Screen::Text(screen) = onboard.display(&fx, &mut rt, &env) else { panic!("écran texte attendu") };
        assert_eq!(screen.lines[1].text, "DMX ADDRESS");
    }
}
