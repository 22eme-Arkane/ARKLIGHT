//! Page Lumière : patch, plan de scène en direct, réglages avancés du cue choisi.

use crate::engine_link::EngineLink;
use crate::show_view;
use crate::{AppWindow, CueFxView, FixtureRow};
use arklight_live_protocol::lighting::{AudioBand, ColorFrom, FixtureDef, Movement, harmonies};
use arklight_live_protocol::show::{ClipContent, CueEffect, FixturePatch, LightCue, Show};
use arklight_live_protocol::FixtureView;
use slint::{Color, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
struct State {
    selected: String,
    dragging: bool,
    /// dernier état des projecteurs reçu du moteur
    views: Vec<FixtureView>,
    palette: Vec<[f64; 3]>,
}

thread_local! {
    static ST: RefCell<State> = RefCell::new(State::default());
}

fn rgb(c: [f64; 3], level: f64) -> Color {
    let v = |x: f64| (x.clamp(0.0, 1.0) * level.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::from_rgb_u8(v(c[0]), v(c[1]), v(c[2]))
}

/// Canaux occupés par un projecteur du patch.
fn footprint(show: &Show, f: &FixturePatch) -> usize {
    if let Some(id) = f.fixture.strip_prefix("show:") {
        return show.fixture_types.iter().find(|t| t.id == id).map(|t| t.footprint()).unwrap_or(1);
    }
    arklight_core::library().fixture(&f.fixture).and_then(|t| t.mode(Some(&f.mode))).map(|m| m.footprint()).unwrap_or(1)
}

/// Projecteur de chaque canal d'un univers (−1 : libre, −2 : plusieurs = conflit), d'après le
/// patch (rang du projecteur dans le show).
pub fn owners(show: &Show, universe: u16) -> Vec<i32> {
    let mut out = vec![-1i32; 512];
    for (i, f) in show.fixtures.iter().enumerate().filter(|(_, f)| f.universe.unwrap_or(show.dmx.universe) == universe) {
        let start = (f.address.max(1) as usize - 1).min(511);
        for c in out.iter_mut().skip(start).take(footprint(show, f)) {
            *c = if *c == -1 { i as i32 } else { -2 };
        }
    }
    out
}

/// Patch en série (« offset & gap » de Blackout) : `spec` = « nombre écart » ; les copies du
/// projecteur `id` sont posées à la suite, `écart` canaux libres entre deux, sans sortir de
/// l'univers ; elles rejoignent les groupes du modèle.
pub fn patch_series(show: &mut Show, id: &str, spec: &str) {
    let mut it = spec.split_whitespace().filter_map(|x| x.parse::<usize>().ok());
    let (count, gap) = (it.next().unwrap_or(0).min(64), it.next().unwrap_or(0).min(256));
    let Some(model) = show.fixtures.iter().find(|f| f.id == id).cloned() else { return };
    let width = footprint(show, &model);
    let base = model.name.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ').to_string();
    // numérotation à la suite des projecteurs de même nom (« Lyre 5 » après « Lyre 4 »)
    let mut number = show.fixtures.iter().filter_map(|f| f.name.strip_prefix(base.as_str()).and_then(|r| r.trim().parse::<usize>().ok())).max().unwrap_or(1);
    let universe = model.universe.unwrap_or(show.dmx.universe);
    // canaux déjà pris dans l'univers : les copies se posent à côté, jamais dessus
    let mut taken: Vec<(usize, usize)> = show
        .fixtures
        .iter()
        .filter(|f| f.universe.unwrap_or(show.dmx.universe) == universe)
        .map(|f| (f.address as usize, f.address as usize + footprint(show, f) - 1))
        .collect();
    let mut address = model.address as usize;
    let mut added = Vec::new();
    for _ in 0..count {
        address += width + gap;
        while let Some(&(_, end)) = taken.iter().find(|(a, b)| address <= *b && *a <= address + width - 1) {
            address = end + 1 + gap;
        }
        if address + width > 513 {
            break;
        }
        taken.push((address, address + width - 1));
        number += 1;
        let k = number - 2;
        let mut f = model.clone();
        let mut n = show.fixtures.len() + added.len() + 1;
        let new_id = loop {
            let candidate = format!("{}-{n}", model.id);
            if !show.fixtures.iter().any(|x| x.id == candidate) && !added.iter().any(|x: &FixturePatch| x.id == candidate) {
                break candidate;
            }
            n += 1;
        };
        f.id = new_id;
        f.name = format!("{base} {}", k + 2);
        f.address = address as u16;
        f.position = model.position.map(|[x, y]| [(x + 0.08 * (k + 1) as f64).min(1.0), y]);
        added.push(f);
    }
    for g in &mut show.groups {
        if g.fixtures.iter().any(|f| f == id) {
            g.fixtures.extend(added.iter().map(|f| f.id.clone()));
        }
    }
    show.fixtures.extend(added);
}

/// Conflits d'adresses du patch : projecteurs dont les canaux se chevauchent (texte de l'alerte,
/// vide s'il n'y en a pas).
pub fn conflicts(show: &Show) -> String {
    let mut found: Vec<String> = Vec::new();
    for (i, a) in show.fixtures.iter().enumerate() {
        for b in show.fixtures.iter().skip(i + 1) {
            let (ua, ub) = (a.universe.unwrap_or(show.dmx.universe), b.universe.unwrap_or(show.dmx.universe));
            if ua != ub {
                continue;
            }
            let (a0, a1) = (a.address as usize, a.address as usize + footprint(show, a) - 1);
            let (b0, b1) = (b.address as usize, b.address as usize + footprint(show, b) - 1);
            if a0 <= b1 && b0 <= a1 {
                found.push(format!("{} et {} (univers {ua}, canaux {} à {})", a.name, b.name, a0.max(b0), a1.min(b1)));
            }
        }
    }
    match found.len() {
        0 => String::new(),
        1 => format!("⚠ Conflit d'adresses : {}. Ces canaux reçoivent les valeurs des deux projecteurs.", found[0]),
        n => format!("⚠ {n} conflits d'adresses : {}.", found.join(" ; ")),
    }
}

/// Moniteur DMX : univers du show, valeurs reçues du moteur (10 fois par seconde au plus) et
/// occupation des canaux.
pub fn dmx_monitor(app: &AppWindow) {
    use slint::Model;
    let Some(show) = crate::show_view::current() else { return };
    let mut universes: Vec<i32> = show.fixtures.iter().map(|f| f.universe.unwrap_or(show.dmx.universe) as i32).collect();
    universes.push(show.dmx.universe as i32);
    universes.sort_unstable();
    universes.dedup();
    let current = app.get_mon_universes();
    if current.row_count() != universes.len() || (0..current.row_count()).any(|i| current.row_data(i) != universes.get(i).copied()) {
        app.set_mon_universes(ModelRc::from(Rc::new(VecModel::from(universes.clone()))));
    }
    if !universes.contains(&app.get_mon_universe()) {
        app.set_mon_universe(universes.first().copied().unwrap_or(0));
    }
    let u = app.get_mon_universe().clamp(0, u16::MAX as i32) as u16;
    let frame = crate::simulator::FRAMES.lock().ok().and_then(|f| f.iter().find(|x| x.universe == u).map(|x| x.bytes())).unwrap_or([0u8; 512]);
    let values: Vec<i32> = frame.iter().map(|v| *v as i32).collect();
    let rows = app.get_dmx_values();
    if rows.row_count() == 512 {
        for (i, v) in values.iter().enumerate() {
            if rows.row_data(i) != Some(*v) {
                rows.set_row_data(i, *v);
            }
        }
    } else {
        app.set_dmx_values(ModelRc::from(Rc::new(VecModel::from(values))));
    }
    let owners = owners(&show, u);
    let current = app.get_dmx_owners();
    if current.row_count() != 512 || (0..512).any(|i| current.row_data(i) != owners.get(i).copied()) {
        app.set_dmx_owners(ModelRc::from(Rc::new(VecModel::from(owners))));
    }
}

/// Clic sur un canal du moniteur : son projecteur est choisi, son nom affiché.
pub fn dmx_pick(app: &AppWindow, channel: usize) {
    let Some(show) = crate::show_view::current() else { return };
    let u = app.get_mon_universe().clamp(0, u16::MAX as i32) as u16;
    let owner = owners(&show, u).get(channel).copied().unwrap_or(-1);
    let text = match owner {
        -1 => format!("canal {} : libre", channel + 1),
        -2 => format!("canal {} : plusieurs projecteurs (conflit)", channel + 1),
        i => match show.fixtures.get(i as usize) {
            Some(f) => {
                ST.with(|st| st.borrow_mut().selected = f.id.clone());
                refresh(app, &show);
                format!("canal {} : {} (adresse {}, canal {} du projecteur)", channel + 1, f.name, f.address, channel + 2 - f.address as usize)
            }
            None => String::new(),
        },
    };
    app.set_dmx_hover(text.into());
}

fn type_name(show: &Show, f: &FixturePatch) -> String {
    if let Some(id) = f.fixture.strip_prefix("show:") {
        return show.fixture_types.iter().find(|t| t.id == id).map(|t| t.name.clone()).unwrap_or_else(|| id.into());
    }
    arklight_core::library().fixture(&f.fixture).map(|t| format!("{} {}", t.brand, t.name)).unwrap_or_else(|| f.fixture.clone())
}

fn has_pixels(show: &Show, f: &FixturePatch) -> bool {
    if let Some(id) = f.fixture.strip_prefix("show:") {
        return show.fixture_types.iter().any(|t| t.id == id && t.pixel_count() > 0);
    }
    arklight_core::library().fixture(&f.fixture).and_then(|t| t.mode(Some(&f.mode))).is_some_and(|m| m.compiled().slots.iter().any(|s| s.px >= 0))
}

/// Modèles de la page (patch et plan), avec les dernières couleurs reçues du moteur.
pub fn refresh(app: &AppWindow, show: &Show) {
    ST.with(|st| {
        let st = st.borrow();
        let rows: Vec<FixtureRow> = show
            .fixtures
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let v = st.views.iter().find(|v| v.id == f.id).or(st.views.get(i));
                let pos = f.position.unwrap_or([0.1 + 0.8 * ((i % 8) as f64 / 7.0), 0.2 + 0.15 * (i / 8) as f64]);
                let moving = f.fixture.starts_with("show:") && show.fixture_types.iter().any(|t| Some(t.id.as_str()) == f.fixture.strip_prefix("show:") && t.has(arklight_live_protocol::lighting::ChannelKind::Pan));
                FixtureRow {
                    id: f.id.as_str().into(),
                    name: f.name.as_str().into(),
                    info: format!("{} · univ. {} · adr. {} ({} c.)", type_name(show, f), f.universe.unwrap_or(show.dmx.universe), f.address, footprint(show, f)).into(),
                    selected: f.id == st.selected,
                    x: pos[0] as f32,
                    y: pos[1] as f32,
                    color: v.map(|v| rgb(v.color, v.level.max(0.08))).unwrap_or(Color::from_rgb_u8(40, 40, 40)),
                    level: v.map(|v| v.level as f32).unwrap_or(0.0),
                    moving,
                    pan: v.map(|v| v.pan as f32).unwrap_or(0.5),
                    tilt: v.map(|v| v.tilt as f32).unwrap_or(0.5),
                    pixels: has_pixels(show, f),
                }
            })
            .collect();
        app.set_light_fixtures(ModelRc::from(Rc::new(VecModel::from(rows))));
        let sel = show.fixtures.iter().find(|f| f.id == st.selected);
        app.set_light_has_selection(sel.is_some());
        if let Some(f) = sel {
            let area = f.canvas_area.unwrap_or([0.0, 0.0, 1.0, 1.0]);
            app.set_light_sel_info(
                format!(
                    "{} — {}\nunivers {}, adresse {} à {}\nzone du canvas {:.0} %, {:.0} %, {:.0} × {:.0} %\ncorrection R {:.2} · V {:.2} · B {:.2}",
                    f.name,
                    type_name(show, f),
                    f.universe.unwrap_or(show.dmx.universe),
                    f.address,
                    f.address as usize + footprint(show, f) - 1,
                    area[0] * 100.0,
                    area[1] * 100.0,
                    area[2] * 100.0,
                    area[3] * 100.0,
                    f.calibration[0],
                    f.calibration[1],
                    f.calibration[2]
                )
                .into(),
            );
        }
        let palette: Vec<Color> = st.palette.iter().map(|c| rgb(*c, 1.0)).collect();
        app.set_light_palette(ModelRc::from(Rc::new(VecModel::from(palette))));
    });
    app.set_light_conflicts(conflicts(show).into());
    let selected = ST.with(|st| st.borrow().selected.clone());
    let groups: Vec<crate::GroupRow> = show
        .groups
        .iter()
        .map(|g| crate::GroupRow { id: g.id.as_str().into(), name: g.name.as_str().into(), count: g.fixtures.len() as i32, on: g.fixtures.contains(&selected) })
        .collect();
    app.set_light_groups(ModelRc::from(Rc::new(VecModel::from(groups))));
    refresh_cue(app, show);
}

/// État du moteur : couleurs des projecteurs et palette.
pub fn engine_state(app: &AppWindow, fixtures: &[FixtureView], palette: &[[f64; 3]]) {
    let changed = ST.with(|st| {
        let mut st = st.borrow_mut();
        let changed = st.views != fixtures || st.palette != palette;
        if changed {
            st.views = fixtures.to_vec();
            st.palette = palette.to_vec();
        }
        changed
    });
    if changed && app.get_current_page() == "light" {
        show_view::with_current(|show| refresh(app, show));
    }
}

/// Cue choisi : celui de la timeline s'il est sélectionné, sinon la case lumière de la grille.
fn selected_cue(app: &AppWindow, show: &Show) -> Option<LightCue> {
    let (track, clip) = (app.get_selected_track().to_string(), app.get_selected_clip().to_string());
    let from_timeline = show.tracks.iter().find(|t| t.id == track).and_then(|t| t.clips.iter().find(|c| c.id == clip)).and_then(|c| match &c.content {
        ClipContent::Light(q) => Some(q.clone()),
        _ => None,
    });
    from_timeline.or_else(|| {
        let (lt, ls) = (app.get_live_sel_track().to_string(), app.get_live_sel_scene().to_string());
        show.slot_at(&lt, &ls).and_then(|s| match &s.content {
            ClipContent::Light(q) => Some(q.clone()),
            _ => None,
        })
    })
}

fn refresh_cue(app: &AppWindow, show: &Show) {
    let Some(q) = selected_cue(app, show) else {
        app.set_light_cue(CueFxView::default());
        app.set_light_harmonies(ModelRc::default());
        return;
    };
    let effect = match q.effect {
        CueEffect::Static => "static",
        CueEffect::BeatFlash => "beat_flash",
        CueEffect::Pulse { .. } => "pulse",
        CueEffect::Strobe { .. } => "strobe",
        CueEffect::Chase { .. } => "chase",
        CueEffect::Wave { .. } => "wave",
        CueEffect::Random { .. } => "random",
    };
    let color_from = match q.fx.color_from {
        ColorFrom::Fixed => "fixed".to_string(),
        ColorFrom::Rainbow { .. } => "rainbow".into(),
        ColorFrom::Video => "video".into(),
        ColorFrom::Palette { index } => format!("palette:{index}"),
    };
    let movement = match q.fx.movement {
        Movement::None => "none",
        Movement::Position { .. } => "position",
        Movement::Circle { .. } => "circle",
        Movement::Eight { .. } => "eight",
        Movement::Sweep { .. } => "sweep",
    };
    let spread = format!("{}", q.fx.spread);
    let audio = match q.fx.audio {
        AudioBand::None => "none",
        AudioBand::Level => "level",
        AudioBand::Bass => "bass",
        AudioBand::Mid => "mid",
        AudioBand::High => "high",
        AudioBand::Kick => "kick",
    };
    app.set_light_cue(CueFxView {
        exists: true,
        name: q.name.as_str().into(),
        effect: effect.into(),
        spread: spread.into(),
        color_from: color_from.into(),
        movement: movement.into(),
        audio: audio.into(),
        color: rgb(q.color, 1.0),
    });
    let h: Vec<Color> = harmonies(q.color).into_iter().map(|(_, c)| rgb(c, 1.0)).collect();
    app.set_light_harmonies(ModelRc::from(Rc::new(VecModel::from(h))));
}

/// Modifie le cue choisi (timeline ou grille) et l'envoie au moteur.
fn edit_cue(app: &AppWindow, link: &EngineLink, change: impl Fn(&mut LightCue, u32)) {
    let (track, clip) = (app.get_selected_track().to_string(), app.get_selected_clip().to_string());
    let (lt, ls) = (app.get_live_sel_track().to_string(), app.get_live_sel_scene().to_string());
    show_view::edit_pub(app, link, |show| {
        let bar = show.beats_per_bar.max(1);
        let in_timeline = show.tracks.iter_mut().find(|t| t.id == track && !t.lock).and_then(|t| t.clips.iter_mut().find(|c| c.id == clip)).and_then(|c| match &mut c.content {
            ClipContent::Light(q) => Some(q),
            _ => None,
        });
        if let Some(q) = in_timeline {
            change(q, bar);
            return;
        }
        let slot = show.live.iter_mut().find(|s| s.track == lt && s.scene == ls);
        if let Some(ClipContent::Light(q)) = slot.map(|s| &mut s.content) {
            change(q, bar);
        }
    });
}

fn next_address(show: &Show, universe: u16) -> u16 {
    show.fixtures
        .iter()
        .filter(|f| f.universe.unwrap_or(show.dmx.universe) == universe)
        .map(|f| f.address as usize + footprint(show, f))
        .max()
        .unwrap_or(1)
        .min(512) as u16
}

fn fresh_id(show: &Show, prefix: &str) -> String {
    (1..).map(|n| format!("{prefix}{n}")).find(|id| !show.fixtures.iter().any(|f| &f.id == id)).unwrap_or_else(|| prefix.into())
}

/// Édition : (quoi, argument).
/// Ajoute un projecteur de la bibliothèque d'ARKLIGHT au patch (premier mode DMX), à l'adresse
/// libre suivante (univers suivant si celui-ci est plein).
pub fn add_from_library(app: &AppWindow, link: &EngineLink, fixture: &str) {
    let Some(ty) = arklight_core::library().fixture(fixture) else { return };
    let Some(mode) = ty.dmx.modes.first() else { return };
    let mut new_id = String::new();
    show_view::edit_pub(app, link, |show| {
        let id = fresh_id(show, "fx");
        let n = show.fixtures.iter().filter(|f| f.fixture == ty.id).count() + 1;
        let universe = show.dmx.universe;
        let mut f = FixturePatch { id: id.clone(), name: format!("{} {n}", ty.name), fixture: ty.id.clone(), mode: mode.id.clone(), address: 1, ..Default::default() };
        f.address = next_address(show, universe);
        if f.address as usize + footprint(show, &f) > 513 {
            f.universe = Some(universe + 1);
            f.address = next_address(show, universe + 1);
        }
        f.position = Some([0.5, 0.5]);
        show.fixtures.push(f);
        new_id = id;
    });
    ST.with(|st| st.borrow_mut().selected = new_id);
    show_view::with_current(|show| refresh(app, show));
}

pub fn edit(app: &AppWindow, link: &EngineLink, what: &str, arg: &str) {
    let selected = ST.with(|st| st.borrow().selected.clone());
    let with_selected = |change: &dyn Fn(&mut FixturePatch, &mut Vec<FixtureDef>)| {
        show_view::edit_pub(app, link, |show| {
            let types = &mut show.fixture_types;
            if let Some(f) = show.fixtures.iter_mut().find(|f| f.id == selected) {
                change(f, types);
            }
        });
    };
    match what {
        "select" => {
            ST.with(|st| st.borrow_mut().selected = arg.into());
            show_view::with_current(|show| refresh(app, show));
        }
        "add" => {
            let mut new_id = String::new();
            show_view::edit_pub(app, link, |show| {
                let (prefix, name, fixture, mode) = match arg {
                    "lyre" => {
                        if !show.fixture_types.iter().any(|t| t.id == "spot") {
                            show.fixture_types.push(FixtureDef::moving_head("spot", "Lyre spot RVBW"));
                        }
                        ("lyre", "Lyre", "show:spot", "")
                    }
                    "matrice" => {
                        if !show.fixture_types.iter().any(|t| t.id == "matrice") {
                            show.fixture_types.push(FixtureDef::matrix("matrice", "Matrice LED 8×4", 8, 4));
                        }
                        ("mat", "Matrice", "show:matrice", "")
                    }
                    "tube" => ("tube", "Tube", "astera.titan", "42"),
                    _ => ("par", "PAR", "astera.ax9", "4"),
                };
                let id = fresh_id(show, prefix);
                let n = show.fixtures.iter().filter(|f| f.id.starts_with(prefix)).count() + 1;
                let universe = show.dmx.universe;
                let mut f = FixturePatch { id: id.clone(), name: format!("{name} {n}"), fixture: fixture.into(), mode: mode.into(), address: 1, ..Default::default() };
                f.address = next_address(show, universe);
                if f.address as usize + footprint(show, &f) > 513 {
                    // univers plein : le suivant
                    f.universe = Some(universe + 1);
                    f.address = next_address(show, universe + 1);
                }
                f.position = Some([0.5, 0.5]);
                show.fixtures.push(f);
                new_id = id;
            });
            ST.with(|st| st.borrow_mut().selected = new_id);
            show_view::with_current(|show| refresh(app, show));
        }
        "delete" => show_view::edit_pub(app, link, |show| {
            show.fixtures.retain(|f| f.id != selected);
            for g in &mut show.groups {
                g.fixtures.retain(|f| *f != selected);
            }
        }),
        "group_toggle" => {
            let group = arg.to_string();
            show_view::edit_pub(app, link, |show| {
                if let Some(g) = show.groups.iter_mut().find(|g| g.id == group) {
                    if let Some(i) = g.fixtures.iter().position(|f| *f == selected) {
                        g.fixtures.remove(i);
                    } else if !selected.is_empty() {
                        g.fixtures.push(selected.clone());
                    }
                }
            });
        }
        "group_new" => crate::ask_name(app, "new_group", &selected, &"Nom du groupe".into(), "Face"),
        "series" if !selected.is_empty() => crate::ask_name(app, "series", &selected, &"Patch en série : nombre de copies, puis écart entre les adresses".into(), "4 0"),
        "address" => {
            let d: i32 = arg.parse().unwrap_or(0);
            with_selected(&|f, _| f.address = (f.address as i32 + d).clamp(1, 512) as u16);
        }
        "universe" => {
            let d: i32 = arg.parse().unwrap_or(0);
            with_selected(&|f, _| f.universe = Some((f.universe.unwrap_or(0) as i32 + d).clamp(0, 32767) as u16));
        }
        "area" => {
            let a = match arg {
                "left" => [0.0, 0.0, 0.5, 1.0],
                "right" => [0.5, 0.0, 0.5, 1.0],
                "top" => [0.0, 0.0, 1.0, 0.5],
                "bottom" => [0.0, 0.5, 1.0, 0.5],
                "center" => [0.25, 0.25, 0.5, 0.5],
                _ => [0.0, 0.0, 1.0, 1.0],
            };
            with_selected(&|f, _| f.canvas_area = Some(a));
        }
        "cal" => {
            if arg == "reset" {
                with_selected(&|f, _| f.calibration = [1.0; 3]);
            } else if let Some((c, d)) = arg.split_once(':') {
                let (c, d): (usize, f64) = (c.parse().unwrap_or(0).min(2), d.parse().unwrap_or(0.0));
                with_selected(&|f, _| f.calibration[c] = (f.calibration[c] + d).clamp(0.0, 2.0));
            }
        }
        // ── cue choisi ──
        "effect" => edit_cue(app, link, |q, bar| {
            q.effect = match arg {
                "beat_flash" => CueEffect::BeatFlash,
                "pulse" => CueEffect::Pulse { every: bar as f64 },
                "strobe" => CueEffect::Strobe { per_beat: 4.0 },
                "chase" => CueEffect::Chase { per_beat: 2.0 },
                "wave" => CueEffect::Wave { beats: 4.0 },
                "random" => CueEffect::Random { per_beat: 2.0 },
                _ => CueEffect::Static,
            };
        }),
        "spread" => {
            let v: f64 = arg.parse().unwrap_or(0.0);
            edit_cue(app, link, |q, _| q.fx.spread = v);
        }
        "color_from" => edit_cue(app, link, |q, _| {
            q.fx.color_from = match arg {
                "rainbow" => ColorFrom::Rainbow { beats: 8.0 },
                "video" => ColorFrom::Video,
                p if p.starts_with("palette:") => ColorFrom::Palette { index: p[8..].parse().unwrap_or(0) },
                _ => ColorFrom::Fixed,
            };
        }),
        "color" => {
            // « #r,v,b » (harmonies)
            let parts: Vec<f64> = arg.trim_start_matches('#').split(',').filter_map(|v| v.trim().parse::<f64>().ok()).collect();
            if parts.len() == 3 {
                edit_cue(app, link, |q, _| {
                    q.color = [parts[0] / 255.0, parts[1] / 255.0, parts[2] / 255.0];
                    q.fx.color_from = ColorFrom::Fixed;
                });
            }
        }
        "movement" => edit_cue(app, link, |q, bar| {
            let beats = 2.0 * bar as f64;
            q.fx.movement = match arg {
                "circle" => Movement::Circle { center: [0.5, 0.4], size: 0.2, beats },
                "eight" => Movement::Eight { center: [0.5, 0.4], size: 0.25, beats },
                "sweep" => Movement::Sweep { center: [0.5, 0.35], size: 0.3, beats },
                _ => Movement::None,
            };
        }),
        "audio" => edit_cue(app, link, |q, _| {
            q.fx.audio = match arg {
                "level" => AudioBand::Level,
                "bass" => AudioBand::Bass,
                "mid" => AudioBand::Mid,
                "high" => AudioBand::High,
                "kick" => AudioBand::Kick,
                _ => AudioBand::None,
            };
        }),
        _ => {}
    }
}

/// Plan : appui sur un projecteur (le plus proche), glissé, relâché.
pub fn plan_press(app: &AppWindow, x: f32, y: f32) {
    // un glissé = une étape d'historique (Annuler)
    show_view::remember_for_undo();
    let mut hit = None;
    show_view::with_current(|show| {
        hit = show
            .fixtures
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let p = f.position.unwrap_or([0.1 + 0.8 * ((i % 8) as f64 / 7.0), 0.2 + 0.15 * (i / 8) as f64]);
                (f.id.clone(), (p[0] - x as f64).hypot((p[1] - y as f64) * 9.0 / 16.0))
            })
            .filter(|(_, d)| *d < 0.04)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id);
    });
    if let Some(id) = hit {
        ST.with(|st| {
            let mut st = st.borrow_mut();
            st.selected = id;
            st.dragging = true;
        });
        show_view::with_current(|show| refresh(app, show));
    }
}

pub fn plan_move(app: &AppWindow, link: &EngineLink, x: f32, y: f32) {
    let (dragging, selected) = ST.with(|st| {
        let st = st.borrow();
        (st.dragging, st.selected.clone())
    });
    if !dragging {
        return;
    }
    let (x, y) = ((x as f64).clamp(0.0, 1.0), (y as f64).clamp(0.0, 1.0));
    // la position ne sert qu'au plan : changement local, envoyé au relâché
    if let Some(show) = show_view::edit_local(app, |show| {
        if let Some(f) = show.fixtures.iter_mut().find(|f| f.id == selected) {
            f.position = Some([x, y]);
        }
    }) {
        refresh(app, &show);
    }
    let _ = link;
}

pub fn plan_release(link: &EngineLink) {
    let was = ST.with(|st| std::mem::replace(&mut st.borrow_mut().dragging, false));
    if was {
        if let Some(show) = show_view::current() {
            link.send(arklight_live_protocol::Command::SetShow { show: Box::new(show) });
        }
    }
}

/// Un glissé est en cours sur le plan.
pub fn dragging() -> bool {
    ST.with(|st| st.borrow().dragging)
}


#[cfg(test)]
mod tests {
    use super::*;

    /// Patch en série : copies à la suite avec l'écart demandé, sans conflit, dans les groupes.
    #[test]
    fn series_patch_with_offset_and_gap() {
        let mut show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        let model = show.fixtures.iter().find(|f| f.id == "lyre1").cloned().expect("lyre1");
        show.groups.push(arklight_live_protocol::show::FixtureGroup { id: "g".into(), name: "Lyres".into(), fixtures: vec!["lyre1".into()] });
        show.fixtures.retain(|f| !f.id.starts_with("lyre") || f.id == "lyre1");
        let n = show.fixtures.len();
        patch_series(&mut show, "lyre1", "3 2");
        assert_eq!(show.fixtures.len(), n + 3);
        let w = footprint(&show, &model);
        let added: Vec<u16> = show.fixtures[n..].iter().map(|f| f.address).collect();
        assert_eq!(added, vec![model.address + (w + 2) as u16, model.address + 2 * (w + 2) as u16, model.address + 3 * (w + 2) as u16]);
        assert_eq!(show.groups[0].fixtures.len(), 4, "les copies rejoignent le groupe");
        assert_eq!(conflicts(&show), "");
        // patch déjà occupé : les copies se posent à côté, numérotées à la suite
        let mut full: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        let n = full.fixtures.len();
        patch_series(&mut full, "lyre1", "2 0");
        assert_eq!(conflicts(&full), "", "aucun conflit");
        let names: Vec<&str> = full.fixtures[n..].iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["Lyre 5", "Lyre 6"]);
    }

    /// Conflits : deux projecteurs sur les mêmes canaux du même univers, signalés et marqués.
    #[test]
    fn address_conflicts_are_found() {
        let mut show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        assert_eq!(conflicts(&show), "", "démo sans conflit");
        let first = show.fixtures[0].clone();
        let mut twin = first.clone();
        twin.id = "jumeau".into();
        twin.name = "Jumeau".into();
        show.fixtures.push(twin);
        let text = conflicts(&show);
        assert!(text.contains(&first.name) && text.contains("Jumeau"), "{text}");
        let u = first.universe.unwrap_or(show.dmx.universe);
        assert_eq!(owners(&show, u)[first.address as usize - 1], -2);
    }
}
