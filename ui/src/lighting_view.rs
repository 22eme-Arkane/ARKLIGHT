//! Page Lumière : patch, plan de scène en direct, réglages avancés du cue choisi.

use crate::engine_link::EngineLink;
use crate::show_view;
use crate::{AppWindow, CueFxView, FixtureRow, PositionChip, ProfileChannelRow, ProfileInfo, ProfileRow};
use arklight_live_protocol::lighting::{AudioBand, Channel, ChannelKind, ColorFrom, FixtureDef, Movement, harmonies};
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

/// Ligne de commande lumière, comme sur une console (Blackout) : choisir des projecteurs, régler
/// leur niveau et leur couleur par-dessus le show (programmeur), l'effacer ou l'enregistrer en cue.
#[derive(Debug, Clone, PartialEq)]
pub enum LightCommand {
    Set { fixtures: Vec<String>, level: Option<f64>, color: Option<[f64; 3]>, position: Option<[f64; 2]> },
    Clear,
    Record,
}

/// Couleurs nommées de la ligne de commande.
const NAMED_COLORS: [(&str, [f64; 3]); 14] = [
    ("rouge", [1.0, 0.0, 0.0]),
    ("red", [1.0, 0.0, 0.0]),
    ("vert", [0.0, 1.0, 0.0]),
    ("green", [0.0, 1.0, 0.0]),
    ("bleu", [0.0, 0.0, 1.0]),
    ("blue", [0.0, 0.0, 1.0]),
    ("blanc", [1.0, 1.0, 1.0]),
    ("white", [1.0, 1.0, 1.0]),
    ("ambre", [1.0, 0.55, 0.1]),
    ("orange", [1.0, 0.4, 0.0]),
    ("jaune", [1.0, 0.85, 0.0]),
    ("cyan", [0.0, 1.0, 1.0]),
    ("magenta", [1.0, 0.0, 1.0]),
    ("violet", [0.5, 0.0, 1.0]),
];

/// Couleur nommée (« rouge », « blue »…) ou « #rrggbb ».
pub fn parse_color(text: &str) -> Option<[f64; 3]> {
    let t = text.trim().to_lowercase();
    if let Some(c) = NAMED_COLORS.iter().find(|c| c.0 == t) {
        return Some(c.1);
    }
    let hex = t.strip_prefix('#').filter(|h| h.len() == 6)?;
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some([((v >> 16) & 255) as f64 / 255.0, ((v >> 8) & 255) as f64 / 255.0, (v & 255) as f64 / 255.0])
}

/// Lit une commande : « 1 thru 4 @ 50 », « 1+3 @ plein rouge », « Face @ 80 », « tous @ 0 »,
/// « 2 > 5 bleu », « Lyres public », « effacer », « enregistrer ». Les numéros sont ceux du patch
/// (1 : le premier) ; un mot est un groupe, un projecteur ou une palette de position (son nom).
pub fn parse_command(text: &str, show: &Show) -> Result<LightCommand, String> {
    let lower = text.trim().to_lowercase();
    match lower.as_str() {
        "" => return Err("commande vide".into()),
        "effacer" | "clear" | "clr" => return Ok(LightCommand::Clear),
        "enregistrer" | "record" | "rec" => return Ok(LightCommand::Record),
        _ => {}
    }
    // séparateurs collés : « 1>4@50 » → « 1 > 4 @ 50 »
    let spaced = lower.replace('@', " @ ").replace('>', " > ").replace('+', " + ").replace(" à ", " @ ");
    let tokens: Vec<&str> = spaced.split_whitespace().collect();
    let mut fixtures: Vec<String> = Vec::new();
    let mut level = None;
    let mut color = None;
    let mut position = None;
    let mut i = 0;
    let add = |id: &String, list: &mut Vec<String>| {
        if !list.contains(id) {
            list.push(id.clone());
        }
    };
    while i < tokens.len() {
        let tok = tokens[i];
        if tok == "@" {
            let v = tokens.get(i + 1).ok_or("niveau manquant après @")?;
            level = Some(match *v {
                "plein" | "full" | "ff" => 1.0,
                "zéro" | "zero" | "off" => 0.0,
                n => n.trim_end_matches('%').replace(',', ".").parse::<f64>().map_err(|_| format!("niveau « {n} » illisible"))?.clamp(0.0, 100.0) / 100.0,
            });
            i += 2;
            continue;
        }
        if tok == "+" {
            i += 1;
            continue;
        }
        if let Some(c) = NAMED_COLORS.iter().find(|c| c.0 == tok) {
            color = Some(c.1);
            i += 1;
            continue;
        }
        if let Some(hex) = tok.strip_prefix('#').filter(|h| h.len() == 6)
            && let Ok(v) = u32::from_str_radix(hex, 16)
        {
            color = Some([((v >> 16) & 255) as f64 / 255.0, ((v >> 8) & 255) as f64 / 255.0, (v & 255) as f64 / 255.0]);
            i += 1;
            continue;
        }
        if matches!(tok, "tous" | "all" | "tout") {
            for f in &show.fixtures {
                add(&f.id, &mut fixtures);
            }
            i += 1;
            continue;
        }
        if let Ok(a) = tok.parse::<usize>() {
            // plage « a thru b » / « a > b »
            let b = match tokens.get(i + 1) {
                Some(&"thru") | Some(&">") | Some(&"à") | Some(&"a") => {
                    let b = tokens.get(i + 2).and_then(|b| b.parse::<usize>().ok()).ok_or("fin de plage manquante")?;
                    i += 3;
                    b
                }
                _ => {
                    i += 1;
                    a
                }
            };
            let (lo, hi) = (a.min(b), a.max(b));
            for n in lo..=hi {
                let f = show.fixtures.get(n.wrapping_sub(1)).ok_or(format!("pas de projecteur n° {n} (le patch en a {})", show.fixtures.len()))?;
                add(&f.id, &mut fixtures);
            }
            continue;
        }
        // un ou plusieurs mots : groupe ou projecteur, par son nom (le plus long qui existe, pour
        // « Lyre 1 » comme pour « Face »)
        let end = (i + 1..=tokens.len()).rev().find(|&j| {
            let name = tokens[i..j].join(" ");
            show.groups.iter().any(|g| g.name.to_lowercase() == name)
                || show.fixtures.iter().any(|f| f.name.to_lowercase() == name)
                || show.positions.iter().any(|p| p.name.to_lowercase() == name)
        });
        let Some(j) = end else {
            return Err(format!("« {tok} » : ni un groupe, ni un projecteur, ni une couleur, ni une position"));
        };
        let name = tokens[i..j].join(" ");
        if let Some(g) = show.groups.iter().find(|g| g.name.to_lowercase() == name) {
            for id in &g.fixtures {
                add(id, &mut fixtures);
            }
        } else if let Some(f) = show.fixtures.iter().find(|f| f.name.to_lowercase() == name) {
            add(&f.id, &mut fixtures);
        } else if let Some(p) = show.positions.iter().find(|p| p.name.to_lowercase() == name) {
            position = Some([p.pan, p.tilt]);
        }
        i = j;
    }
    if fixtures.is_empty() {
        return Err("aucun projecteur choisi (ex. « 1 thru 4 @ 50 »)".into());
    }
    if level.is_none() && color.is_none() && position.is_none() {
        level = Some(1.0);
    }
    Ok(LightCommand::Set { fixtures, level, color, position })
}

type ProgRow = (String, Option<f64>, Option<[f64; 3]>, Option<[f64; 2]>);

thread_local! {
    /// ce que contient le programmeur (pour « enregistrer ») : projecteur → (niveau, couleur, position)
    static PROGRAMMER: RefCell<Vec<ProgRow>> = const { RefCell::new(Vec::new()) };
}

/// Exécute une commande de la ligne de commande lumière ; texte de retour pour l'utilisateur.
pub fn run_command(app: &AppWindow, link: &EngineLink, text: &str) {
    let Some(show) = show_view::current() else { return };
    let result = match parse_command(text, &show) {
        Err(e) => format!("⚠ {e}"),
        Ok(LightCommand::Clear) => {
            link.action(arklight_live_protocol::Action::ClearProgrammer);
            crate::sim_console::forget_all();
            PROGRAMMER.with(|p| p.borrow_mut().clear());
            "Programmeur effacé : les projecteurs suivent le show.".into()
        }
        Ok(LightCommand::Record) => record_programmer(app, link, &show),
        Ok(LightCommand::Set { fixtures, level, color, position }) => {
            PROGRAMMER.with(|p| {
                let mut p = p.borrow_mut();
                for id in &fixtures {
                    match p.iter_mut().find(|e| &e.0 == id) {
                        Some(e) => {
                            e.1 = level.or(e.1);
                            e.2 = color.or(e.2);
                            e.3 = position.or(e.3);
                        }
                        None => p.push((id.clone(), level, color, position)),
                    }
                }
            });
            let n = fixtures.len();
            link.action(arklight_live_protocol::Action::SetProgrammer { fixtures, level, color, position });
            format!("{n} projecteur(s) réglé(s) par-dessus le show — « effacer » pour les rendre, « enregistrer » pour en faire une cue.")
        }
    };
    app.set_light_command_result(result.into());
}

/// « enregistrer » : le programmeur devient une cue à la tête de lecture (première piste
/// lumière, une mesure), puis il est effacé.
fn record_programmer(app: &AppWindow, link: &EngineLink, show: &Show) -> String {
    let prog = PROGRAMMER.with(|p| p.borrow().clone());
    if prog.is_empty() {
        return "⚠ programmeur vide : rien à enregistrer".into();
    }
    let Some(track) = show.tracks.iter().find(|t| t.kind == arklight_live_protocol::show::TrackKind::Light).map(|t| t.id.clone()) else {
        return "⚠ pas de piste lumière".into();
    };
    let level = prog.iter().filter_map(|e| e.1).fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v)))).unwrap_or(1.0);
    let color = prog.iter().find_map(|e| e.2).unwrap_or([1.0, 1.0, 1.0]);
    let movement = prog.iter().find_map(|e| e.3).map_or(Movement::None, |[pan, tilt]| Movement::Position { pan, tilt });
    let fixtures: Vec<String> = prog.iter().map(|e| e.0.clone()).collect();
    let at = (app.get_playhead() as f64).max(0.0).floor();
    let bar = show.beats_per_bar.max(1) as f64;
    show_view::edit_pub(app, link, |show| {
        let id = show.fresh_id("c");
        let fx = arklight_live_protocol::lighting::CueFx { movement, ..Default::default() };
        let cue = LightCue { name: String::new(), fixtures, color, intensity: level, effect: CueEffect::Static, fade_in: 0.0, fade_out: 0.0, fx, tone: Default::default(), channels: Vec::new(), groups: Vec::new() };
        if let Some(t) = show.track_mut(&track) {
            t.clips.push(arklight_live_protocol::show::Clip { anim: Vec::new(), id, start: at, length: bar, content: ClipContent::Light(cue) });
            t.clips.sort_by(|a, b| a.start.total_cmp(&b.start));
        }
    });
    link.action(arklight_live_protocol::Action::ClearProgrammer);
    crate::sim_console::forget_all();
    PROGRAMMER.with(|p| p.borrow_mut().clear());
    format!("Cue enregistrée sur {track} au temps {} ({} projecteur(s)).", at + 1.0, prog.len())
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

/// Canaux occupés par un projecteur du patch (liste Scène du simulateur).
pub(crate) fn footprint_of(show: &Show, f: &FixturePatch) -> usize {
    footprint(show, f)
}

/// Problèmes de patch de chaque projecteur (liste Scène du simulateur) : chevauchements, canal
/// 512 dépassé.
pub(crate) fn fixture_conflicts(show: &Show) -> std::collections::HashMap<String, Vec<String>> {
    let en = crate::lang::english();
    let mut out: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for (i, a) in show.fixtures.iter().enumerate() {
        let ua = a.universe.unwrap_or(show.dmx.universe);
        let a1 = a.address as usize + footprint(show, a).max(1) - 1;
        if a1 > 512 {
            out.entry(a.id.clone()).or_default().push(if en { format!("goes past channel 512 (ends at {a1})") } else { format!("dépasse le canal 512 (fin à {a1})") });
        }
        for b in show.fixtures.iter().skip(i + 1) {
            if b.universe.unwrap_or(show.dmx.universe) != ua {
                continue;
            }
            let b1 = b.address as usize + footprint(show, b).max(1) - 1;
            if (a.address as usize) <= b1 && (b.address as usize) <= a1 {
                let say = |o: &str| if en { format!("overlaps “{o}”") } else { format!("chevauche « {o} »") };
                out.entry(a.id.clone()).or_default().push(say(&b.name));
                out.entry(b.id.clone()).or_default().push(say(&a.name));
            }
        }
    }
    out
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
    refresh_profiles(app, show);
    let sel = selected_fixture();
    app.set_light_face_title(crate::onboard::title(show, &sel).into());
    app.set_light_has_face(crate::onboard::has_panel(show, &sel));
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
    let positions: Vec<PositionChip> = show.positions.iter().map(|p| PositionChip { id: p.id.as_str().into(), name: p.name.as_str().into(), pan: p.pan as f32, tilt: p.tilt as f32 }).collect();
    app.set_light_positions(ModelRc::from(Rc::new(VecModel::from(positions))));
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
        CueEffect::Timer { .. } => "timer",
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
    let (pan, tilt) = match q.fx.movement {
        Movement::Position { pan, tilt } => (pan, tilt),
        Movement::Circle { center, .. } | Movement::Eight { center, .. } | Movement::Sweep { center, .. } => (center[0], center[1]),
        Movement::None => (0.5, 0.5),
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
        pan: pan as f32,
        tilt: tilt as f32,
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

/// Projecteur choisi sur la page Lumière.
pub fn selected_fixture() -> String {
    ST.with(|st| st.borrow().selected.clone())
}

/// Nom français d'un type de canal.
fn kind_label(kind: ChannelKind) -> &'static str {
    match kind {
        ChannelKind::Dimmer => "Gradateur",
        ChannelKind::Red => "Rouge",
        ChannelKind::Green => "Vert",
        ChannelKind::Blue => "Bleu",
        ChannelKind::White => "Blanc",
        ChannelKind::Amber => "Ambre",
        ChannelKind::Uv => "UV",
        ChannelKind::Pan => "Pan",
        ChannelKind::PanFine => "Pan fin",
        ChannelKind::Tilt => "Tilt",
        ChannelKind::TiltFine => "Tilt fin",
        ChannelKind::Strobe => "Strobe",
        ChannelKind::Zoom => "Zoom",
        ChannelKind::Focus => "Focus",
        ChannelKind::ColorWheel => "Roue de couleurs",
        ChannelKind::Gobo => "Gobo",
        ChannelKind::Speed => "Vitesse",
        ChannelKind::Fixed => "Valeur fixe",
        ChannelKind::Haze => "Brouillard (débit)",
        ChannelKind::Fan => "Ventilateur",
    }
}

/// Éditeur de profils : liste des profils du show, canaux et réglages de celui choisi.
fn refresh_profiles(app: &AppWindow, show: &Show) {
    let mut sel = app.get_light_profile_sel().to_string();
    if !show.fixture_types.iter().any(|t| t.id == sel) {
        sel = show.fixture_types.first().map(|t| t.id.clone()).unwrap_or_default();
        app.set_light_profile_sel(sel.as_str().into());
    }
    let used = |id: &str| show.fixtures.iter().filter(|f| f.fixture.strip_prefix("show:") == Some(id)).count();
    let rows: Vec<ProfileRow> = show
        .fixture_types
        .iter()
        .map(|t| ProfileRow { id: t.id.as_str().into(), name: t.name.as_str().into(), info: format!("{} canaux · {} patché(s)", t.footprint(), used(&t.id)).into(), selected: t.id == sel })
        .collect();
    app.set_light_profiles(ModelRc::from(Rc::new(VecModel::from(rows))));
    let Some(t) = show.fixture_types.iter().find(|t| t.id == sel) else {
        app.set_light_profile_info(ProfileInfo::default());
        app.set_light_profile_channels(ModelRc::default());
        return;
    };
    let mut channels: Vec<ProfileChannelRow> = t
        .channels
        .iter()
        .enumerate()
        .map(|(i, c)| ProfileChannelRow { key: format!("c:{i}").into(), label: format!("{} · {}", i + 1, kind_label(c.kind)).into(), value: c.value as i32 })
        .collect();
    channels.extend(t.pixel_channels.iter().enumerate().map(|(i, c)| ProfileChannelRow { key: format!("p:{i}").into(), label: format!("pixel +{} · {}", i + 1, kind_label(c.kind)).into(), value: c.value as i32 }));
    app.set_light_profile_channels(ModelRc::from(Rc::new(VecModel::from(channels))));
    app.set_light_profile_info(ProfileInfo {
        exists: true,
        name: t.name.as_str().into(),
        cols: t.cols as i32,
        rows: t.rows as i32,
        pan: t.pan_degrees.round() as i32,
        tilt: t.tilt_degrees.round() as i32,
        footprint: t.footprint() as i32,
        used: used(&t.id) as i32,
    });
}

/// Nombre de canaux d'un profil, au plus (un univers).
const MAX_PROFILE_CHANNELS: usize = 512;

/// Modifie un profil du show (`id`) : canaux, pixels, course ; « c:3 » / « p:1 » désignent un
/// canal du projecteur entier ou d'un pixel.
pub fn edit_profile(def: &mut FixtureDef, what: &str, arg: &str) {
    let channel = |key: &str| -> Option<(bool, usize)> {
        let (list, i) = key.split_once(':')?;
        Some((list == "p", i.parse().ok()?))
    };
    match what {
        "add" | "add_pixel" => {
            let Some(kind) = ChannelKind::from_key(arg) else { return };
            let list = if what == "add" { &mut def.channels } else { &mut def.pixel_channels };
            list.push(Channel { kind, value: 0 });
        }
        "remove" | "up" => {
            let Some((pixel, i)) = channel(arg) else { return };
            let list = if pixel { &mut def.pixel_channels } else { &mut def.channels };
            if i < list.len() {
                if what == "remove" {
                    list.remove(i);
                } else if i > 0 {
                    list.swap(i, i - 1);
                }
            }
        }
        // valeur saisie (« c:3:255 »)
        "set" => {
            let mut it = arg.rsplitn(2, ':');
            let (Some(v), Some(key)) = (it.next(), it.next()) else { return };
            let (Some((pixel, i)), Ok(v)) = (channel(key), v.trim().parse::<i64>()) else { return };
            let list = if pixel { &mut def.pixel_channels } else { &mut def.channels };
            if let Some(c) = list.get_mut(i) {
                c.value = v.clamp(0, 255) as u8;
            }
        }
        "value" => {
            let mut it = arg.rsplitn(2, ':');
            let (Some(d), Some(key)) = (it.next(), it.next()) else { return };
            let (Some((pixel, i)), Ok(d)) = (channel(key), d.parse::<i32>()) else { return };
            let list = if pixel { &mut def.pixel_channels } else { &mut def.channels };
            if let Some(c) = list.get_mut(i) {
                c.value = (c.value as i32 + d).clamp(0, 255) as u8;
            }
        }
        "cols" | "rows" => {
            let d: i64 = arg.parse().unwrap_or(0);
            let v = if what == "cols" { &mut def.cols } else { &mut def.rows };
            *v = (*v as i64 + d).clamp(1, 170) as u32;
        }
        // courses usuelles, en boucle
        "pan" => def.pan_degrees = match def.pan_degrees.round() as i32 { 360 => 540.0, 540 => 630.0, _ => 360.0 },
        "tilt" => def.tilt_degrees = match def.tilt_degrees.round() as i32 { 180 => 270.0, 270 => 300.0, _ => 180.0 },
        _ => {}
    }
    // un profil tient dans un univers
    while def.footprint() > MAX_PROFILE_CHANNELS && def.rows > 1 {
        def.rows -= 1;
    }
    while def.footprint() > MAX_PROFILE_CHANNELS && def.cols > 1 {
        def.cols -= 1;
    }
    def.channels.truncate(MAX_PROFILE_CHANNELS);
}

/// Éditeur de profils : (quoi, argument).
pub fn profile(app: &AppWindow, link: &EngineLink, what: &str, arg: &str) {
    let sel = app.get_light_profile_sel().to_string();
    match what {
        "select" => {
            app.set_light_profile_sel(arg.into());
            show_view::with_current(|show| refresh_profiles(app, show));
        }
        "new" => crate::ask_name(app, "new_profile", "", &"Nom du profil".into(), "Projecteur"),
        "rename" => {
            let name = show_view::current().and_then(|s| s.fixture_types.iter().find(|t| t.id == arg).map(|t| t.name.clone())).unwrap_or_default();
            crate::ask_name(app, "profile", arg, &"Nom du profil".into(), &name);
        }
        "duplicate" => {
            let mut new_id = String::new();
            show_view::edit_pub(app, link, |show| {
                let Some(mut t) = show.fixture_types.iter().find(|t| t.id == arg).cloned() else { return };
                new_id = fresh_profile_id(show);
                t.id = new_id.clone();
                t.name = format!("{} (copie)", t.name);
                show.fixture_types.push(t);
            });
            if !new_id.is_empty() {
                app.set_light_profile_sel(new_id.into());
                show_view::with_current(|show| refresh_profiles(app, show));
            }
        }
        "delete" => {
            let used = show_view::current().is_some_and(|s| s.fixtures.iter().any(|f| f.fixture.strip_prefix("show:") == Some(arg)));
            if used {
                app.set_light_command_result("⚠ ce profil est patché : retire d'abord ses projecteurs".into());
                return;
            }
            show_view::edit_pub(app, link, |show| show.fixture_types.retain(|t| t.id != arg));
        }
        "patch" => {
            let id = if arg.is_empty() { sel } else { arg.to_string() };
            let mut new_id = String::new();
            show_view::edit_pub(app, link, |show| {
                let Some(t) = show.fixture_types.iter().find(|t| t.id == id) else { return };
                let base = t.name.clone();
                let n = show.fixtures.iter().filter(|f| f.fixture == format!("show:{id}")).count() + 1;
                let fid = fresh_id(show, &id);
                let universe = show.dmx.universe;
                let mut f = FixturePatch { id: fid.clone(), name: format!("{base} {n}"), fixture: format!("show:{id}"), address: 1, ..Default::default() };
                f.address = next_address(show, universe);
                if f.address as usize + footprint(show, &f) > 513 {
                    f.universe = Some(universe + 1);
                    f.address = next_address(show, universe + 1);
                }
                f.position = Some([0.5, 0.5]);
                show.fixtures.push(f);
                new_id = fid;
            });
            if !new_id.is_empty() {
                ST.with(|st| st.borrow_mut().selected = new_id);
                show_view::with_current(|show| refresh(app, show));
            }
        }
        _ => show_view::edit_pub(app, link, |show| {
            if let Some(t) = show.fixture_types.iter_mut().find(|t| t.id == sel) {
                edit_profile(t, what, arg);
            }
        }),
    }
}

/// Identifiant libre pour un nouveau profil.
pub fn fresh_profile_id(show: &Show) -> String {
    (1..).map(|n| format!("profil{n}")).find(|id| !show.fixture_types.iter().any(|t| &t.id == id)).unwrap_or_else(|| "profil".into())
}

pub(crate) fn next_address(show: &Show, universe: u16) -> u16 {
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
/// Ajoute au patch un projecteur de la bibliothèque d'ARKLIGHT (adresse libre suivante) ; rend
/// son identifiant dans le show.
pub fn add_from_library(app: &AppWindow, link: &EngineLink, fixture: &str) -> Option<String> {
    let ty = arklight_core::library().fixture(fixture)?;
    let mode = ty.dmx.modes.first()?;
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
    ST.with(|st| st.borrow_mut().selected = new_id.clone());
    show_view::with_current(|show| refresh(app, show));
    (!new_id.is_empty()).then_some(new_id)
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
                    "brouillard" => {
                        if !show.fixture_types.iter().any(|t| t.id == "hazer") {
                            show.fixture_types.push(FixtureDef::hazer("hazer", "Machine à brouillard"));
                        }
                        ("haze", "Brouillard", "show:hazer", "")
                    }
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
            crate::onboard::forget(&selected);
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
                "timer" => CueEffect::Timer { on: 2.0 * bar as f64, every: 16.0 * bar as f64 },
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
            // le point choisi (position ou centre) est gardé d'un mouvement à l'autre
            let at = |d: [f64; 2]| match q.fx.movement {
                Movement::Position { pan, tilt } => [pan, tilt],
                Movement::Circle { center, .. } | Movement::Eight { center, .. } | Movement::Sweep { center, .. } => center,
                Movement::None => d,
            };
            q.fx.movement = match arg {
                "position" => {
                    let [pan, tilt] = at([0.5, 0.5]);
                    Movement::Position { pan, tilt }
                }
                "circle" => Movement::Circle { center: at([0.5, 0.4]), size: 0.2, beats },
                "eight" => Movement::Eight { center: at([0.5, 0.4]), size: 0.25, beats },
                "sweep" => Movement::Sweep { center: at([0.5, 0.35]), size: 0.3, beats },
                _ => Movement::None,
            };
        }),
        // pavé pan / tilt (« x,y ») ou palette de position : position fixe, ou centre du mouvement
        "pos" | "pos_apply" => {
            let point = if what == "pos" {
                let v: Vec<f64> = arg.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).filter(|x| x.is_finite()).collect();
                (v.len() == 2).then(|| [v[0].clamp(0.0, 1.0), v[1].clamp(0.0, 1.0)])
            } else {
                show_view::current().and_then(|s| s.positions.iter().find(|p| p.id == arg).map(|p| [p.pan, p.tilt]))
            };
            if let Some([pan, tilt]) = point {
                edit_cue(app, link, |q, _| match &mut q.fx.movement {
                    Movement::Circle { center, .. } | Movement::Eight { center, .. } | Movement::Sweep { center, .. } => *center = [pan, tilt],
                    m => *m = Movement::Position { pan, tilt },
                });
            }
        }
        "pos_save" => crate::ask_name(app, "new_position", arg, &"Nom de la position (ex. Public)".into(), "Position"),
        "pos_delete" => show_view::edit_pub(app, link, |show| show.positions.retain(|p| p.id != arg)),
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

    /// Ligne de commande lumière : plages, groupes, noms, niveaux, couleurs, erreurs claires.
    #[test]
    fn light_command_line() {
        let mut show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        show.groups.push(arklight_live_protocol::show::FixtureGroup { id: "g".into(), name: "Face".into(), fixtures: vec![show.fixtures[0].id.clone()] });
        let ids = |r: std::ops::RangeInclusive<usize>| r.map(|i| show.fixtures[i - 1].id.clone()).collect::<Vec<_>>();
        assert_eq!(parse_command("1 thru 3 @ 50", &show), Ok(LightCommand::Set { fixtures: ids(1..=3), level: Some(0.5), color: None, position: None }));
        assert_eq!(parse_command("2>4@plein rouge", &show), Ok(LightCommand::Set { fixtures: ids(2..=4), level: Some(1.0), color: Some([1.0, 0.0, 0.0]), position: None }));
        assert_eq!(parse_command("1+5 bleu", &show), Ok(LightCommand::Set { fixtures: vec![show.fixtures[0].id.clone(), show.fixtures[4].id.clone()], level: None, color: Some([0.0, 0.0, 1.0]), position: None }));
        assert_eq!(parse_command("Face @ 80", &show), Ok(LightCommand::Set { fixtures: vec![show.fixtures[0].id.clone()], level: Some(0.8), color: None, position: None }));
        let name = show.fixtures[1].name.clone();
        assert_eq!(parse_command(&format!("{name} #ff8000"), &show), Ok(LightCommand::Set { fixtures: vec![show.fixtures[1].id.clone()], level: None, color: Some([1.0, 128.0 / 255.0, 0.0]), position: None }));
        show.positions.push(arklight_live_protocol::show::PositionPalette { id: "p".into(), name: "Public".into(), pan: 0.5, tilt: 0.8 });
        assert_eq!(parse_command("Face public", &show), Ok(LightCommand::Set { fixtures: vec![show.fixtures[0].id.clone()], level: None, color: None, position: Some([0.5, 0.8]) }));
        assert_eq!(parse_command("effacer", &show), Ok(LightCommand::Clear));
        assert_eq!(parse_command("Enregistrer", &show), Ok(LightCommand::Record));
        assert!(parse_command("99 @ 50", &show).unwrap_err().contains("n° 99"));
        assert!(parse_command("Arrière @ 50", &show).unwrap_err().contains("arrière"));
        assert!(parse_command("1 @", &show).is_err());
    }

    /// Éditeur de profils : ajouter, monter, régler, retirer des canaux ; pixels bornés à un univers.
    #[test]
    fn profile_editing() {
        let mut d = FixtureDef { id: "p".into(), name: "P".into(), channels: vec![Channel { kind: ChannelKind::Dimmer, value: 0 }], pixel_channels: Vec::new(), cols: 1, rows: 1, pan_degrees: 540.0, tilt_degrees: 270.0 };
        edit_profile(&mut d, "add", "red");
        edit_profile(&mut d, "add", "fixed");
        edit_profile(&mut d, "up", "c:2");
        assert_eq!(d.channels.iter().map(|c| c.kind).collect::<Vec<_>>(), vec![ChannelKind::Dimmer, ChannelKind::Fixed, ChannelKind::Red]);
        edit_profile(&mut d, "value", "c:1:10");
        edit_profile(&mut d, "value", "c:1:-1");
        assert_eq!(d.channels[1].value, 9);
        edit_profile(&mut d, "value", "c:1:-100");
        assert_eq!(d.channels[1].value, 0, "borné à 0");
        edit_profile(&mut d, "set", "c:1:300");
        assert_eq!(d.channels[1].value, 255, "saisie bornée à 255");
        edit_profile(&mut d, "set", "c:1:abc");
        assert_eq!(d.channels[1].value, 255, "saisie illisible ignorée");
        edit_profile(&mut d, "remove", "c:0");
        assert_eq!(d.channels.len(), 2);
        edit_profile(&mut d, "add", "inconnu");
        assert_eq!(d.channels.len(), 2);
        for k in ["red", "green", "blue"] {
            edit_profile(&mut d, "add_pixel", k);
        }
        for _ in 0..300 {
            edit_profile(&mut d, "cols", "1");
        }
        assert!(d.footprint() <= 512, "{}", d.footprint());
        edit_profile(&mut d, "pan", "");
        assert_eq!(d.pan_degrees, 630.0);
        edit_profile(&mut d, "tilt", "");
        assert_eq!(d.tilt_degrees, 300.0);
    }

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
