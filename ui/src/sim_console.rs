//! Console du simulateur (portage de `console_panel.rs` d'ARKLIGHT) : les projecteurs choisis du
//! même modèle et du même mode, canal par canal, en partant de ce qu'ils envoient déjà (trames du
//! moteur) ; « Relâcher » les rend au show. Les valeurs vont au moteur (`set_console`), qui les
//! écrit par-dessus le show et le programmeur : la vraie sortie DMX et le simulateur les suivent.

use crate::lang::tr;
use crate::{AppWindow, ConsoleFader, SimConsole};
use crate::engine_link::EngineLink;
use arklight_core::engine::console::{ColorChange, Look, adjust_color, console_options, look_to_values, mode_pixels};
use arklight_core::engine::dmx::{Func, MapKind, Slot};
use arklight_core::engine::js_round;
use arklight_core::library::{DmxMode, FixtureType};
use arklight_live_protocol::Action;
use arklight_live_protocol::lighting::{ChannelKind, FixtureDef};
use arklight_live_protocol::show::{FixturePatch, Show};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Default)]
struct Console {
    /// famille affichée parmi celles de la sélection
    family: usize,
    /// valeurs envoyées au moteur, par projecteur (miroir de ce que le moteur applique)
    held: HashMap<String, Vec<u16>>,
    /// sélection vue au dernier affichage (une nouvelle sélection repart de la première famille)
    last: Vec<String>,
    /// pilotage par le MIDI : ce qui est retenu entre deux messages d'un même geste
    mem: Memory,
}

/// Ce que la console retient entre deux messages MIDI d'un même geste (comme dans ARKLIGHT).
#[derive(Default)]
struct Memory {
    /// proportions des couleurs (profils sans gradateur ramenés à 0)
    colors: HashMap<String, Vec<f64>>,
    /// réglage de couleur du dernier geste (valeurs → réglage)
    looks: HashMap<String, (Vec<u16>, Look)>,
    /// valeurs d'avant le flash (None : le projecteur n'était pas piloté)
    flashes: HashMap<String, Option<Vec<u16>>>,
}

thread_local! {
    static CON: RefCell<Console> = RefCell::new(Console::default());
}

/// Ce que la console sait des canaux d'un modèle.
#[derive(Clone)]
enum Kind {
    /// bibliothèque d'ARKLIGHT : canaux du mode (16 bits pour les canaux fins)
    Library(&'static FixtureType, &'static DmxMode),
    /// défini dans le show : un octet par canal
    Custom(FixtureDef),
}

/// Projecteurs pilotés ensemble : même modèle, même mode.
#[derive(Clone)]
struct Family {
    kind: Kind,
    /// projecteurs du patch, dans l'ordre de la sélection
    fixtures: Vec<FixturePatch>,
}

impl Family {
    fn ids(&self) -> Vec<String> {
        self.fixtures.iter().map(|f| f.id.clone()).collect()
    }

    fn name(&self) -> String {
        match &self.kind {
            Kind::Library(ty, _) => ty.name.clone(),
            Kind::Custom(def) => def.name.clone(),
        }
    }

    fn footprint(&self) -> usize {
        match &self.kind {
            Kind::Library(_, mode) => mode.footprint(),
            Kind::Custom(def) => def.footprint(),
        }
    }

    /// Nombre de valeurs de la console (un canal fin de la bibliothèque compte pour une).
    fn len(&self) -> usize {
        match &self.kind {
            Kind::Library(_, mode) => mode.compiled().slots.len(),
            Kind::Custom(def) => def.footprint(),
        }
    }
}

fn kind_of(show: &Show, f: &FixturePatch) -> Option<(String, Kind)> {
    if let Some(id) = f.fixture.strip_prefix("show:") {
        let def = show.fixture_types.iter().find(|t| t.id == id)?.clone();
        return Some((f.fixture.clone(), Kind::Custom(def)));
    }
    let ty = arklight_core::library().fixture(&f.fixture)?;
    let mode = ty.mode(Some(&f.mode))?;
    Some((format!("{}|{}", f.fixture, mode.id), Kind::Library(ty, mode)))
}

/// Familles de la sélection, dans son ordre.
fn families(show: &Show, selection: &[String]) -> Vec<Family> {
    let mut out: Vec<(String, Family)> = Vec::new();
    for f in selection.iter().filter_map(|id| show.fixtures.iter().find(|f| &f.id == id)) {
        let Some((key, kind)) = kind_of(show, f) else { continue };
        match out.iter_mut().find(|e| e.0 == key) {
            Some(e) => e.1.fixtures.push(f.clone()),
            None => out.push((key, Family { kind, fixtures: vec![f.clone()] })),
        }
    }
    out.into_iter().map(|e| e.1).collect()
}

/// Ce que le projecteur envoie en ce moment (trames du moteur), canal par canal.
fn sent_values(show: &Show, fam: &Family, f: &FixturePatch) -> Vec<u16> {
    let universe = f.universe.unwrap_or(show.dmx.universe);
    let frame = crate::simulator::dmx_frame(universe).unwrap_or([0u8; 512]);
    let start = f.address.max(1) as usize - 1;
    let byte = |i: usize| frame.get(start + i).copied().unwrap_or(0) as u16;
    match &fam.kind {
        Kind::Library(_, mode) => mode.compiled().slots.iter().map(|s| if s.bytes() == 2 { byte(s.offset) << 8 | byte(s.offset + 1) } else { byte(s.offset) }).collect(),
        Kind::Custom(def) => (0..def.footprint()).map(byte).collect(),
    }
}

/// Valeurs actuelles d'un projecteur : celles de la console s'il est piloté, sinon ce qu'il envoie.
fn current(show: &Show, fam: &Family, f: &FixturePatch) -> Vec<u16> {
    let held = CON.with_borrow(|c| c.held.get(&f.id).cloned());
    match held {
        Some(v) if v.len() == fam.len() => v,
        _ => sent_values(show, fam, f),
    }
}

/// Libellé court d'une fonction (« Rouge », « Kelvin »), comme dans ARKLIGHT.
fn function_label(f: Func) -> &'static str {
    match f {
        Func::Dimmer => "Dimmer",
        Func::Red | Func::FxR => tr("Rouge", "Red"),
        Func::Green | Func::FxG => tr("Vert", "Green"),
        Func::Blue | Func::FxB => tr("Bleu", "Blue"),
        Func::White => tr("Blanc", "White"),
        Func::Amber => tr("Ambre", "Amber"),
        Func::Mint => tr("Menthe", "Mint"),
        Func::Lime => "Lime",
        Func::Cyan => "Cyan",
        Func::Uv => "UV",
        Func::Ww => tr("Blanc chaud", "Warm white"),
        Func::Cw => tr("Blanc froid", "Cool white"),
        Func::Magenta => "Magenta",
        Func::Yellow => tr("Jaune", "Yellow"),
        Func::Indigo => "Indigo",
        Func::Cct => "Kelvin",
        Func::Tint => tr("Teinte ±V", "Tint ±G"),
        Func::Crossfade => tr("Fondu couleur", "Colour fade"),
        Func::Hue => tr("Teinte", "Hue"),
        Func::Sat => tr("Satur.", "Sat."),
        Func::Strobe => "Strobe",
        Func::X => "x",
        Func::Y => "y",
        Func::Index => tr("Gélatine", "Gel"),
        Func::CctIndex => tr("Kelvin index", "Kelvin index"),
        Func::Fan => tr("Ventilation", "Fan"),
        Func::FxProgram => tr("Programme", "Program"),
        Func::FxSpeed => tr("Vitesse", "Speed"),
        Func::FxFade => tr("Fondu", "Fade"),
        Func::FxDirection => tr("Sens", "Direction"),
        Func::FxSize => tr("Taille", "Size"),
        Func::FxOffset => tr("Décalage", "Offset"),
        Func::FxRestart => tr("Relance", "Restart"),
        Func::FxIndex => tr("Couleur", "Colour"),
        Func::None | Func::Other => "—",
    }
}

/// Libellé court d'un canal, avec le numéro de couleur d'effet et le pixel (« Rouge P3 »).
fn short_label(s: &Slot) -> String {
    let known = !matches!(s.func(), Func::None | Func::Other);
    let mut base = if known { function_label(s.func()).to_owned() } else { s.def.label.clone().map(|l| crate::lang::t(&l)).unwrap_or_else(|| "—".into()) };
    if known && s.def.slot > 0 {
        base = format!("{base} {}", s.def.slot);
    }
    if s.px >= 0 { format!("{base} P{}", s.px + 1) } else { base }
}

/// Valeur lisible d'un canal de la bibliothèque (%, K, °, Hz), ou DMX brut (`bytes`).
fn fader_text(s: &Slot, raw: u16, bytes: bool) -> String {
    if bytes {
        return js_round(if s.bytes() == 2 { raw as f64 / 257.0 } else { raw as f64 }).to_string();
    }
    let max = s.max() as f64;
    let n = raw as f64 / max;
    let def = &s.def;
    if let Some(kind) = def.map {
        // valeur réelle des canaux Astera (stroboscope en Hz, Kelvin, teinte) plutôt que la valeur brute
        let v8 = js_round(if s.bytes() == 2 { raw as f64 / 257.0 } else { raw as f64 });
        return match (kind, kind.apply(v8)) {
            (MapKind::AsteraStrobe, Some(hz)) if hz > 0.0 => format!("{hz:.1} Hz"),
            (MapKind::AsteraStrobe, Some(hz)) if hz < 0.0 => tr("effet", "effect").into(),
            (MapKind::AsteraStrobe, _) => tr("fixe", "steady").into(),
            (MapKind::AsteraCct | MapKind::AsteraCctInd, Some(k)) => format!("{} K", js_round(k / 10.0) * 10.0),
            (MapKind::AsteraCct | MapKind::AsteraCctInd, None) => "—".into(),
            (MapKind::AsteraGm, Some(t)) => format!("{:+.0}", t * 100.0),
            _ => format!("{v8}"),
        };
    }
    let neutral = def.neutral.is_some_and(|nt| n <= nt + 0.5 / 255.0);
    match s.func() {
        Func::Cct => {
            if neutral {
                return "—".into();
            }
            let r = def.range.unwrap_or([2000.0, 10000.0]);
            format!("{} K", js_round((r[0] + n * (r[1] - r[0])) / 10.0) * 10.0)
        }
        Func::Hue => format!("{}°", js_round(n * 360.0)),
        Func::Tint => {
            if neutral {
                "0".into()
            } else {
                format!("{}", js_round((n * 2.0 - 1.0) * 100.0))
            }
        }
        Func::None => raw.to_string(),
        _ => format!("{} %", js_round(n * 100.0)),
    }
}

/// Libellé d'un canal d'un projecteur défini dans le show.
fn custom_label(k: ChannelKind) -> &'static str {
    match k {
        ChannelKind::Dimmer => "Dimmer",
        ChannelKind::Red => tr("Rouge", "Red"),
        ChannelKind::Green => tr("Vert", "Green"),
        ChannelKind::Blue => tr("Bleu", "Blue"),
        ChannelKind::White => tr("Blanc", "White"),
        ChannelKind::Amber => tr("Ambre", "Amber"),
        ChannelKind::Uv => "UV",
        ChannelKind::Pan => "Pan",
        ChannelKind::PanFine => "Pan fin",
        ChannelKind::Tilt => "Tilt",
        ChannelKind::TiltFine => "Tilt fin",
        ChannelKind::Strobe => "Strobe",
        ChannelKind::Zoom => "Zoom",
        ChannelKind::Focus => "Focus",
        ChannelKind::ColorWheel => tr("Roue couleur", "Colour wheel"),
        ChannelKind::Gobo => "Gobo",
        ChannelKind::Speed => tr("Vitesse", "Speed"),
        ChannelKind::Fixed => tr("Fixe", "Fixed"),
        ChannelKind::Haze => tr("Brouillard", "Haze"),
        ChannelKind::Fan => tr("Ventilation", "Fan"),
    }
}

/// Faders de la famille, avec les valeurs du premier projecteur.
fn faders(show: &Show, fam: &Family, bytes: bool) -> Vec<ConsoleFader> {
    let Some(first) = fam.fixtures.first() else { return Vec::new() };
    let values = current(show, fam, first);
    let single = fam.fixtures.len() == 1;
    let start = first.address.max(1) as usize;
    let channel = |offset: usize| if single { (start + offset).to_string() } else { format!("c{}", offset + 1) };
    match &fam.kind {
        Kind::Library(_, mode) => mode
            .compiled()
            .slots
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let v = values.get(i).copied().unwrap_or(0);
                ConsoleFader { label: short_label(s).into(), channel: channel(s.offset).into(), value: v as f32, max: s.max() as f32, text: fader_text(s, v, bytes).into() }
            })
            .collect(),
        Kind::Custom(def) => {
            let n = def.pixel_count();
            let mut labels: Vec<String> = def.channels.iter().map(|c| custom_label(c.kind).to_owned()).collect();
            for p in 0..n {
                labels.extend(def.pixel_channels.iter().map(|c| format!("{} P{}", custom_label(c.kind), p + 1)));
            }
            labels
                .into_iter()
                .enumerate()
                .map(|(i, label)| {
                    let v = values.get(i).copied().unwrap_or(0);
                    let text = if bytes { v.to_string() } else { format!("{} %", js_round(v as f64 / 255.0 * 100.0)) };
                    ConsoleFader { label: label.into(), channel: channel(i).into(), value: v as f32, max: 255.0, text: text.into() }
                })
                .collect()
        }
    }
}

fn strings(v: Vec<String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(v.into_iter().map(SharedString::from).collect::<Vec<_>>()))
}

/// Remplit le panneau d'après la sélection du simulateur.
pub fn refresh(app: &AppWindow) {
    let g = app.global::<SimConsole>();
    let Some(show) = crate::show_view::current() else { return };
    // projecteurs disparus du patch : oubliés
    CON.with_borrow_mut(|c| c.held.retain(|id, _| show.fixtures.iter().any(|f| &f.id == id)));
    g.set_held_count(CON.with_borrow(|c| c.held.len()) as i32);
    if !g.get_open() {
        return;
    }
    let selection = crate::simulator::selection();
    let changed = CON.with_borrow_mut(|c| {
        let changed = c.last != selection;
        if changed {
            c.last = selection.clone();
            c.family = 0;
        }
        changed
    });
    if changed {
        g.set_page(0);
    }
    let fams = families(&show, &selection);
    let index = CON.with_borrow(|c| c.family).min(fams.len().saturating_sub(1));
    let Some(fam) = fams.get(index) else {
        g.set_title(tr("Console", "Console").into());
        g.set_sub("".into());
        g.set_place("".into());
        g.set_note("".into());
        g.set_warn("".into());
        g.set_chips(strings(Vec::new()));
        g.set_faders(ModelRc::new(VecModel::from(Vec::<ConsoleFader>::new())));
        g.set_held(false);
        g.set_can_rainbow(false);
        return;
    };
    let n = fam.fixtures.len();
    let first = &fam.fixtures[0];
    let title = if n == 1 { first.name.clone() } else { format!("{n} {}", tr("projecteurs", "fixtures")) };
    let mode = match &fam.kind {
        Kind::Library(_, m) => format!(" · {}", if m.name.is_empty() { &m.id } else { &m.name }),
        Kind::Custom(_) => String::new(),
    };
    g.set_title(format!("{} — {title}", tr("Console", "Console")).into());
    g.set_sub(format!("{n} × {}{mode}", fam.name()).into());
    g.set_place(if n == 1 {
        let a = first.address.max(1) as usize;
        format!("U{} · {:03}–{:03}", first.universe.unwrap_or(show.dmx.universe), a, a + fam.footprint().max(1) - 1)
    } else {
        String::new()
    }
    .into());
    let held = CON.with_borrow(|c| fam.fixtures.iter().filter(|f| c.held.contains_key(&f.id)).count());
    g.set_held(held > 0);
    g.set_note(
        if held == 0 {
            tr("Pas encore piloté : la console part de ce que le projecteur envoie. Bouge un fader pour en prendre la main.", "Not driven yet: the console starts from what the fixture sends. Move a fader to take control.").to_owned()
        } else if held < n {
            format!("{} {held} / {n}.", tr("Pilotés par la console :", "Driven by the console:"))
        } else {
            tr("Piloté par la console, par-dessus le show (le noir général l'emporte).", "Driven by the console, over the show (blackout still wins).").to_owned()
        }
        .into(),
    );
    let conflicts = crate::lighting_view::fixture_conflicts(&show);
    let warn = fam.fixtures.iter().find(|f| conflicts.contains_key(&f.id)).map(|f| format!("⚠ {} : {}", f.name, tr("adresses en conflit", "address conflict"))).unwrap_or_default();
    g.set_warn(warn.into());
    g.set_chips(strings(if fams.len() > 1 { fams.iter().map(|f| format!("{} ×{}", f.name(), f.fixtures.len())).collect() } else { Vec::new() }));
    g.set_chip(index as i32);
    g.set_can_rainbow(matches!(&fam.kind, Kind::Library(ty, mode) if mode_pixels(mode, ty.pixels) > 1));
    // mis à jour sur place : un fader qu'on glisse n'est pas recréé à chaque valeur (retour du
    // 11/12 : « je ne peux pas les bouger avec un clic appuyé »)
    let rows = faders(&show, fam, g.get_bytes());
    crate::show_view::set_rows_in_place(&g.get_faders(), rows, |m| g.set_faders(m), |a, b| a.label == b.label && a.channel == b.channel);
}

/// Famille affichée.
fn family(show: &Show) -> Option<Family> {
    let fams = families(show, &crate::simulator::selection());
    let index = CON.with_borrow(|c| c.family).min(fams.len().saturating_sub(1));
    fams.into_iter().nth(index)
}

/// Envoie au moteur les valeurs de ces projecteurs (un message par jeu de valeurs identique).
fn send(link: &EngineLink, items: Vec<(String, Vec<u16>)>) {
    let mut groups: Vec<(Vec<u16>, Vec<String>)> = Vec::new();
    for (id, values) in items {
        CON.with_borrow_mut(|c| c.held.insert(id.clone(), values.clone()));
        match groups.iter_mut().find(|g| g.0 == values) {
            Some(g) => g.1.push(id),
            None => groups.push((values, vec![id])),
        }
    }
    for (values, fixtures) in groups {
        link.action(Action::SetConsole { fixtures, values });
    }
}

/// Un fader bougé : la même valeur pour tous les projecteurs de la famille.
pub fn fader(app: &AppWindow, link: &EngineLink, index: usize, value: f32) {
    let Some(show) = crate::show_view::current() else { return };
    let Some(fam) = family(&show) else { return };
    let items = fam
        .fixtures
        .iter()
        .map(|f| {
            let mut values = current(&show, &fam, f);
            if let Some(v) = values.get_mut(index) {
                *v = value.round().clamp(0.0, 65535.0) as u16;
            }
            (f.id.clone(), values)
        })
        .collect();
    send(link, items);
    refresh(app);
}

/// Boutons du panneau : « take », « release », « release-all », « rainbow », « chip », « bytes », « close ».
pub fn act(app: &AppWindow, link: &EngineLink, what: &str, arg: &str) {
    let g = app.global::<SimConsole>();
    let show = crate::show_view::current();
    match what {
        "take" => {
            if let (Some(show), true) = (show.as_ref(), g.get_open()) {
                if let Some(fam) = family(show) {
                    let items = fam.fixtures.iter().map(|f| (f.id.clone(), current(show, &fam, f))).collect();
                    send(link, items);
                }
            }
        }
        "release" => {
            if let Some(fam) = show.as_ref().and_then(family) {
                release(link, &fam.ids());
            }
        }
        "release-all" => release_all(link),
        "rainbow" => {
            if let Some(show) = show.as_ref()
                && let Some(fam) = family(show)
                && let Kind::Library(ty, mode) = fam.kind
            {
                let n = mode_pixels(mode, ty.pixels).max(1);
                let looks: Vec<Look> = (0..n).map(|p| Look { level: Some(1.0), hue: Some(360.0 * p as f64 / n as f64), sat: Some(1.0), ..Look::default() }).collect();
                let values = look_to_values(mode, &looks, Default::default());
                send(link, fam.ids().into_iter().map(|id| (id, values.clone())).collect());
            }
        }
        "chip" => {
            CON.with_borrow_mut(|c| c.family = arg.parse().unwrap_or(0));
            g.set_page(0);
        }
        "bytes" => g.set_bytes(!g.get_bytes()),
        "close" => g.set_open(false),
        _ => {}
    }
    refresh(app);
}

// ------------------------------------------------------------------ pilotage par le MIDI
// (portage de `console_panel.rs` d'ARKLIGHT : fader, intensité, couleur, flash)

/// Fader n° `index` (0..) à `value` (0..1 de sa course).
pub fn fader_unit(app: &AppWindow, link: &EngineLink, index: usize, value: f64) {
    let Some(show) = crate::show_view::current() else { return };
    let Some(fam) = family(&show) else { return };
    let max = match &fam.kind {
        Kind::Library(_, mode) => match mode.compiled().slots.get(index) {
            Some(s) => s.max() as f64,
            None => return,
        },
        Kind::Custom(def) if index < def.footprint() => 255.0,
        Kind::Custom(_) => return,
    };
    fader(app, link, index, (value.clamp(0.0, 1.0) * max) as f32);
}

/// Modèle suivant de la sélection (groupe de plusieurs modèles).
pub fn next_family(app: &AppWindow) {
    let Some(show) = crate::show_view::current() else { return };
    let n = families(&show, &crate::simulator::selection()).len().max(1);
    CON.with_borrow_mut(|c| c.family = (c.family + 1) % n);
    app.global::<SimConsole>().set_page(0);
    refresh(app);
}

/// Valeurs de la console des projecteurs `ids` (bibliothèque) modifiées par `f` ; `f` renvoie
/// faux pour ne rien écrire.
fn write_values(show: &Show, ids: &[String], mut f: impl FnMut(&mut Vec<u16>, &FixturePatch, &'static DmxMode, &'static FixtureType) -> bool) -> Vec<(String, Vec<u16>)> {
    let mut items = Vec::new();
    for p in ids.iter().filter_map(|id| show.fixtures.iter().find(|f| &f.id == id)) {
        let Some((_, kind)) = kind_of(show, p) else { continue };
        let Kind::Library(ty, mode) = kind else { continue };
        let fam = Family { kind: Kind::Library(ty, mode), fixtures: vec![p.clone()] };
        let mut values = current(show, &fam, p);
        if f(&mut values, p, mode, ty) {
            items.push((p.id.clone(), values));
        }
    }
    items
}

/// Intensité (0..1) par le gradateur du profil ; sans canal Dimmer, l'intensité passe dans les
/// couleurs, dans les mêmes proportions (la teinte revient après un passage à zéro).
pub fn set_intensity(app: &AppWindow, link: &EngineLink, ids: &[String], level: f64) {
    let Some(show) = crate::show_view::current() else { return };
    let items = write_values(&show, ids, |values, f, mode, _| {
        let slots = &mode.compiled().slots;
        let max = |i: usize| slots[i].max() as f64;
        let dimmers: Vec<usize> = (0..slots.len()).filter(|i| slots[*i].func() == Func::Dimmer).collect();
        if !dimmers.is_empty() {
            for i in dimmers {
                values[i] = js_round(level * max(i)) as u16;
            }
            return true;
        }
        let emit: Vec<usize> = (0..slots.len()).filter(|i| slots[*i].func().is_emitter()).collect();
        if emit.is_empty() {
            return false;
        }
        let top = emit.iter().map(|i| values[*i] as f64 / max(*i)).fold(0.0, f64::max);
        let ratios = CON.with_borrow_mut(|c| {
            if top > 0.0 {
                let r: Vec<f64> = emit.iter().map(|i| values[*i] as f64 / max(*i) / top).collect();
                c.mem.colors.insert(f.id.clone(), r.clone());
                r
            } else {
                c.mem.colors.get(&f.id).cloned().filter(|r| r.len() == emit.len()).unwrap_or_else(|| vec![1.0; emit.len()])
            }
        });
        for (k, i) in emit.iter().enumerate() {
            values[*i] = js_round(ratios[k] * level * max(*i)) as u16;
        }
        true
    });
    send(link, items);
    refresh(app);
}

/// Couleur (Kelvin, teinte ±vert, teinte, saturation) à la même intensité ; pendant un geste, le
/// réglage de départ est retenu au lieu d'être recalculé à chaque message.
pub fn set_color(app: &AppWindow, link: &EngineLink, ids: &[String], change: ColorChange) {
    let Some(show) = crate::show_view::current() else { return };
    let project = crate::simulator::project();
    let items = write_values(&show, ids, |values, f, mode, ty| {
        let options = project.fixtures.iter().find(|x| x.id == f.id).map(|x| console_options(x, ty)).unwrap_or_default();
        let look = CON.with_borrow(|c| c.mem.looks.get(&f.id).filter(|(sig, _)| sig == values).map(|(_, l)| *l));
        let (next, look) = adjust_color(mode, values, change, ty.pixels, options, look);
        *values = next;
        CON.with_borrow_mut(|c| c.mem.looks.insert(f.id.clone(), (values.clone(), look)));
        true
    });
    send(link, items);
    refresh(app);
}

/// Flash : plein feu tant que la touche est enfoncée, puis retour à l'état d'avant.
pub fn flash(app: &AppWindow, link: &EngineLink, ids: &[String], on: bool) {
    if on {
        CON.with_borrow_mut(|c| {
            for id in ids {
                if !c.mem.flashes.contains_key(id) {
                    let prev = c.held.get(id).cloned();
                    c.mem.flashes.insert(id.clone(), prev);
                }
            }
        });
        set_intensity(app, link, ids, 1.0);
        return;
    }
    let flashes: Vec<(String, Option<Vec<u16>>)> = CON.with_borrow_mut(|c| c.mem.flashes.drain().collect());
    let mut back = Vec::new();
    let mut free = Vec::new();
    for (id, prev) in flashes {
        match prev {
            Some(v) => back.push((id, v)),
            None => free.push(id),
        }
    }
    send(link, back);
    release(link, &free);
    refresh(app);
}

/// Ouvre la console sur la sélection (bouton « Canaux » de l'inspecteur, barre d'outils).
pub fn open(app: &AppWindow, on: bool) {
    let g = app.global::<SimConsole>();
    if on && !g.get_open() {
        CON.with_borrow_mut(|c| c.family = 0);
        g.set_page(0);
    }
    g.set_open(on);
    refresh(app);
}

/// Rend ces projecteurs au show.
pub fn release(link: &EngineLink, ids: &[String]) {
    let any = CON.with_borrow_mut(|c| ids.iter().filter(|id| c.held.remove(*id).is_some()).count());
    if any > 0 {
        link.action(Action::ReleaseConsole { fixtures: ids.to_vec() });
    }
}

/// Rend tous les projecteurs au show.
pub fn release_all(link: &EngineLink) {
    CON.with_borrow_mut(|c| c.held.clear());
    link.action(Action::ReleaseConsole { fixtures: Vec::new() });
}

/// Le programmeur a été effacé (« effacer ») : le moteur a aussi rendu la console.
pub fn forget_all() {
    CON.with_borrow_mut(|c| c.held.clear());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Familles par modèle et mode ; faders d'un projecteur de la bibliothèque et d'un projecteur
    /// du show ; valeurs lues dans les trames du moteur.
    #[test]
    fn console_reads_the_sent_dmx() {
        let show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        let ids: Vec<String> = show.fixtures.iter().map(|f| f.id.clone()).collect();
        let fams = families(&show, &ids);
        assert!(fams.len() >= 2, "plusieurs modèles dans la démo");
        let total: usize = fams.iter().map(|f| f.fixtures.len()).sum();
        assert_eq!(total, show.fixtures.iter().filter(|f| kind_of(&show, f).is_some()).count());
        let lib = fams.iter().find(|f| matches!(f.kind, Kind::Library(..))).expect("projecteur de la bibliothèque");
        let first = lib.fixtures[0].clone();
        // trame du moteur : tout à 200 dans l'univers du projecteur
        let universe = first.universe.unwrap_or(show.dmx.universe);
        let data: String = std::iter::repeat_n("c8", 512).collect();
        *crate::simulator::FRAMES.lock().expect("trames") = vec![arklight_live_protocol::DmxFrame { universe, data }];
        let one = Family { kind: lib.kind.clone(), fixtures: vec![first.clone()] };
        let f = faders(&show, &one, true);
        assert_eq!(f.len(), one.len());
        assert!(f.iter().all(|x| x.value == 200.0 || x.value == (200 * 256 + 200) as f32));
        assert_eq!(f[0].channel.as_str(), first.address.to_string());
        if let Some(custom) = fams.iter().find(|f| matches!(f.kind, Kind::Custom(_))) {
            let f = faders(&show, custom, false);
            assert_eq!(f.len(), custom.footprint());
        }
        crate::simulator::FRAMES.lock().expect("trames").clear();
    }
}
