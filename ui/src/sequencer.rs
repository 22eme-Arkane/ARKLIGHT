//! Page Séquenceur (refaite le 11/12/2026, décision de Matthieu du 10/12) : une ligne par piste
//! du Live, pas allumé = piste à 100 %, éteint = 0 %, interrupteur par ligne, plusieurs patterns
//! (A, B, C…) dont une scène peut lancer le sien. Le moteur joue le pattern choisi
//! (`Action::SetSequencer`, `Show::sequencer`) ; cette page affiche un pattern (celui qui joue,
//! sauf si on en choisit un autre à modifier).

use crate::engine_link::EngineLink;
use crate::show_view::{current, edit};
use crate::{AppWindow, SeqLane};
use arklight_live_protocol::show::{PATTERN_BARS, PATTERN_STEPS, Pattern, Show, TrackKind};
use arklight_live_protocol::{Action, Command};
use slint::{ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    /// pattern affiché (identifiant), et dernier pattern joué vu du moteur
    static EDITED: RefCell<Option<String>> = const { RefCell::new(None) };
    static PLAYING: RefCell<(Option<String>, Option<String>)> = const { RefCell::new((None, None)) };
}

/// Patterns du séquenceur du show (pas les anciens patterns à lignes de couleur).
fn patterns(show: &Show) -> impl Iterator<Item = &Pattern> {
    show.patterns.iter().filter(|p| p.is_sequencer())
}

/// Pistes dans l'ordre du Live : vidéo (celle du dessus en haut), puis lumière.
fn tracks(show: &Show) -> Vec<&arklight_live_protocol::show::Track> {
    let mut t: Vec<_> = show.tracks.iter().filter(|t| t.kind == TrackKind::Video).collect();
    t.extend(show.tracks.iter().filter(|t| t.kind == TrackKind::Light));
    t
}

/// Pattern affiché : celui choisi s'il existe encore, sinon celui qui joue, celui du show, le premier.
fn edited_id(show: &Show) -> Option<String> {
    let known = |id: &str| patterns(show).any(|p| p.id == id);
    EDITED
        .with(|e| e.borrow().clone())
        .filter(|id| known(id))
        .or_else(|| PLAYING.with(|p| p.borrow().0.clone()).filter(|id| known(id)))
        .or_else(|| show.sequencer.clone().filter(|id| known(id)))
        .or_else(|| patterns(show).next().map(|p| p.id.clone()))
}

/// Redessine la page.
pub fn refresh(app: &AppWindow, show: &Show) {
    let list: Vec<&Pattern> = patterns(show).collect();
    let edited = edited_id(show);
    let names: Vec<SharedString> = list.iter().map(|p| SharedString::from(p.name.as_str())).collect();
    let ids: Vec<SharedString> = list.iter().map(|p| SharedString::from(p.id.as_str())).collect();
    let index = edited.as_ref().and_then(|id| list.iter().position(|p| &p.id == id));
    app.set_seq_names(ModelRc::from(Rc::new(VecModel::from(names))));
    app.set_seq_ids(ModelRc::from(Rc::new(VecModel::from(ids))));
    app.set_seq_edited(index.map_or(-1, |i| i as i32));
    // bibliothèque de patterns : tout prêts, puis ceux enregistrés
    let lib = crate::pattern_lib::all();
    app.set_seq_lib_names(ModelRc::from(Rc::new(VecModel::from(lib.iter().map(|(n, ..)| SharedString::from(n.as_str())).collect::<Vec<_>>()))));
    app.set_seq_lib_user(ModelRc::from(Rc::new(VecModel::from(lib.iter().map(|(.., user)| *user).collect::<Vec<_>>()))));
    live_dashboard(app, show);
    // scènes du Live et celles qui lancent le pattern affiché
    let scene_names: Vec<SharedString> = show.scenes.iter().map(|s| SharedString::from(s.name.as_str())).collect();
    let scene_ids: Vec<SharedString> = show.scenes.iter().map(|s| SharedString::from(s.id.as_str())).collect();
    let links: Vec<bool> = show.scenes.iter().map(|s| edited.is_some() && s.pattern == edited).collect();
    app.set_seq_scene_names(ModelRc::from(Rc::new(VecModel::from(scene_names))));
    app.set_seq_scene_ids(ModelRc::from(Rc::new(VecModel::from(scene_ids))));
    app.set_seq_scene_links(ModelRc::from(Rc::new(VecModel::from(links))));
    let Some(p) = index.map(|i| list[i]) else {
        app.set_seq_lanes(ModelRc::default());
        return;
    };
    app.set_seq_steps(p.steps as i32);
    app.set_seq_bars(p.bars as i32);
    let mut lanes: Vec<SeqLane> = Vec::new();
    for t in tracks(show) {
        let lane = p.lanes.iter().find(|l| l.track == t.id && l.effect.is_none());
        // piste sans ligne : elle joue normalement, ses pas sont montrés allumés
        let steps: Vec<f32> = (0..p.steps as usize).map(|i| lane.map_or(1.0, |l| l.steps.get(i).copied().unwrap_or(0.0)) as f32).collect();
        lanes.push(SeqLane {
            key: t.id.as_str().into(),
            track: t.id.as_str().into(),
            name: t.name.as_str().into(),
            kind: if t.kind == TrackKind::Video { "video" } else { "light" }.into(),
            on: lane.is_none_or(|l| l.on),
            used: steps.iter().any(|v| *v > 0.0),
            steps: ModelRc::from(Rc::new(VecModel::from(steps))),
        });
        // lignes d'effet de la piste, juste en dessous
        for l in p.lanes.iter().filter(|l| l.track == t.id) {
            let Some(fx) = &l.effect else { continue };
            let steps: Vec<f32> = (0..p.steps as usize).map(|i| l.steps.get(i).copied().unwrap_or(0.0) as f32).collect();
            lanes.push(SeqLane {
                key: format!("{}|{fx}", t.id).into(),
                track: t.id.as_str().into(),
                name: crate::inspector::effect_text(fx).0.into(),
                kind: "fx".into(),
                on: l.on,
                used: steps.iter().any(|v| *v > 0.0),
                steps: ModelRc::from(Rc::new(VecModel::from(steps))),
            });
        }
        // effets posés sur les clips ou les cases de la piste, sans ligne encore (retour du 14/12 :
        // un effet mis dans le Live se retrouve dans le séquenceur) : pas allumés, l'effet joue ;
        // éteindre un pas crée la ligne et coupe l'effet sur ce pas
        if t.kind == TrackKind::Video {
            for fx in show.track_effects(&t.id) {
                if p.lanes.iter().any(|l| l.track == t.id && l.effect.as_deref() == Some(fx.as_str())) {
                    continue;
                }
                let steps = vec![1.0f32; p.steps as usize];
                lanes.push(SeqLane {
                    key: format!("{}|{fx}", t.id).into(),
                    track: t.id.as_str().into(),
                    name: crate::inspector::effect_text(&fx).0.into(),
                    kind: "fx".into(),
                    on: true,
                    used: true,
                    steps: ModelRc::from(Rc::new(VecModel::from(steps))),
                });
            }
        }
    }
    // lignes mises à jour sur place : un glisser sur les pas continue d'une modification à l'autre
    crate::show_view::set_rows_in_place(&app.get_seq_lanes(), lanes, |m| app.set_seq_lanes(m), |a, b| a.key == b.key);
}

/// État du moteur : pattern qui joue et bascule en attente. Quand le pattern qui joue change
/// (scène lancée), la page l'affiche.
pub fn engine_state(app: &AppWindow, playing: Option<String>, pending: Option<String>) {
    let changed = PLAYING.with(|p| {
        let mut p = p.borrow_mut();
        let changed = p.0 != playing;
        *p = (playing.clone(), pending.clone());
        changed
    });
    app.set_seq_playing(playing.clone().unwrap_or_default().into());
    if let Some(show) = current().filter(|_| changed) {
        live_dashboard(app, &show);
    }
    app.set_seq_pending(pending.map(|p| if p.is_empty() { "-".to_string() } else { p }).unwrap_or_default().into());
    if changed {
        if playing.is_some() {
            EDITED.with(|e| *e.borrow_mut() = playing);
        }
        if let Some(show) = current() {
            refresh(app, &show);
        }
    }
}

/// Fait jouer un pattern (aucun : arrêt), tout de suite ; il reste choisi à l'ouverture du show.
pub fn play(app: &AppWindow, link: &EngineLink, id: Option<String>) {
    link.send(Command::Action { action: Action::SetSequencer { pattern: id.clone(), quantized: false } });
    if let Some(id) = &id {
        EDITED.with(|e| *e.borrow_mut() = Some(id.clone()));
    }
    edit(app, link, |show| show.sequencer = id);
}

/// Identifiant libre et nom suivant (« A », « B »…).
fn next_pattern(show: &Show) -> (String, String) {
    let n = (1..).find(|n| !show.patterns.iter().any(|p| p.id == format!("q{n}"))).unwrap_or(1);
    let letter = (b'A'..=b'Z').map(|c| (c as char).to_string()).find(|l| !show.patterns.iter().any(|p| &p.name == l)).unwrap_or_else(|| format!("Pattern {n}"));
    (format!("q{n}"), letter)
}

thread_local! {
    /// valeur posée par un glisser sur les pas (1 allumé, 0 éteint)
    static PAINT: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) };
}

/// Ligne visée par une commande : « V1 » (ligne de la piste) ou « V1|glitch_slices » (ligne
/// d'effet de la piste), créée si besoin. Une ligne d'effet déjà posé sur les clips de la piste
/// naît avec ses pas allumés (l'effet joue), sinon éteints. `show` : le show avant la
/// modification (le show en cours est emprunté pendant celle-ci).
fn lane_for<'a>(p: &'a mut Pattern, key: &str, show: &Show) -> &'a mut arklight_live_protocol::show::Lane {
    match key.split_once('|') {
        Some((track, fx)) => {
            let linked = show.track_effects(track).iter().any(|e| e == fx);
            p.fx_lane_mut(track, fx, if linked { 1.0 } else { 0.0 })
        }
        None => p.lane_mut(key),
    }
}

fn edit_pattern(app: &AppWindow, link: &EngineLink, id: &str, change: impl FnOnce(&mut Pattern)) {
    edit(app, link, |show| {
        if let Some(p) = show.patterns.iter_mut().find(|p| p.id == id && p.is_sequencer()) {
            change(p);
        }
    });
}

/// Une commande de la page : (quoi, piste ou valeur, pas).
pub fn act(app: &AppWindow, link: &EngineLink, what: &str, a: &str, b: &str) {
    let Some(show) = current() else { return };
    let edited = edited_id(&show).unwrap_or_default();
    match what {
        "select" => {
            EDITED.with(|e| *e.borrow_mut() = Some(a.to_string()));
            // le séquenceur joue : le pattern choisi joue aussitôt (comme une boîte à rythmes)
            if PLAYING.with(|p| p.borrow().0.is_some()) {
                play(app, link, Some(a.to_string()));
            } else {
                refresh(app, &show);
            }
        }
        "add" | "duplicate" => {
            let (id, name) = next_pattern(&show);
            let mut p = match show.patterns.iter().find(|p| p.id == a && what == "duplicate") {
                Some(src) => Pattern { name: format!("{} (copie)", src.name), ..src.clone() },
                None => Pattern::sequencer(&id, &name, 16, 1),
            };
            p.id = id.clone();
            EDITED.with(|e| *e.borrow_mut() = Some(id.clone()));
            // séquenceur arrêté : le nouveau pattern joue aussitôt (retour du 11/12 : « le
            // séquenceur ne se lance pas ») ; le moteur le prend au changement de `Show::sequencer`
            let start = PLAYING.with(|p| p.borrow().0.is_none());
            edit(app, link, |show| {
                show.patterns.push(p);
                if start {
                    show.sequencer = Some(id);
                }
            });
        }
        // bibliothèque (retour du 14/12) : ajouter au show un pattern tout prêt ou enregistré
        "lib_add" => {
            let Some((name, lib, _)) = a.parse::<usize>().ok().and_then(|i| crate::pattern_lib::all().into_iter().nth(i)) else { return };
            let (id, _) = next_pattern(&show);
            let name = name.trim_start_matches("★ ").to_string();
            // nom déjà pris : « Quatre temps 2 »
            let name = (1..).map(|k| if k == 1 { name.clone() } else { format!("{name} {k}") }).find(|n| !show.patterns.iter().any(|p| &p.name == n)).unwrap_or(name);
            let p = lib.to_pattern(&id, &name, &show);
            EDITED.with(|e| *e.borrow_mut() = Some(id.clone()));
            let start = PLAYING.with(|p| p.borrow().0.is_none());
            edit(app, link, |show| {
                show.patterns.push(p);
                if start {
                    show.sequencer = Some(id);
                }
            });
            if !start {
                play(app, link, EDITED.with(|e| e.borrow().clone()));
            }
        }
        "lib_save" => {
            let Some(p) = show.patterns.iter().find(|p| p.id == a) else { return };
            match crate::pattern_lib::save(crate::pattern_lib::LibPattern::from_pattern(p, &show)) {
                // il apparaît aussitôt dans la liste, marqué ★
                Ok(()) => refresh(app, &show),
                Err(e) => app.set_engine_error(format!("{} {e}", crate::lang::tr("Bibliothèque de patterns :", "Pattern library:")).into()),
            }
        }
        "lib_remove" => {
            let Some((_, lib, true)) = a.parse::<usize>().ok().and_then(|i| crate::pattern_lib::all().into_iter().nth(i)) else { return };
            if let Err(e) = crate::pattern_lib::remove(&lib.name) {
                app.set_engine_error(format!("{} {e}", crate::lang::tr("Bibliothèque de patterns :", "Pattern library:")).into());
            }
            refresh(app, &show);
        }
        // aperçu : le pattern joue dans le moniteur Aperçu, pas sur la sortie
        "preview" => crate::monitors::live_preview(app, link, "pattern", a),
        "rename" => {
            let name = show.patterns.iter().find(|p| p.id == a).map(|p| p.name.clone()).unwrap_or_default();
            crate::ask_name(app, "pattern", a, &SharedString::from(crate::lang::tr("Renommer le pattern", "Rename the pattern")), &name);
        }
        "delete" => {
            let a = a.to_string();
            EDITED.with(|e| *e.borrow_mut() = None);
            if PLAYING.with(|p| p.borrow().0.as_deref() == Some(a.as_str())) {
                link.send(Command::Action { action: Action::SetSequencer { pattern: None, quantized: false } });
            }
            // les scènes et le show qui lançaient ce pattern sont nettoyés par `drop_old_rhythms`
            edit(app, link, |show| show.patterns.retain(|p| p.id != a));
        }
        "steps" => {
            if let Some(n) = a.parse::<u32>().ok().filter(|n| PATTERN_STEPS.contains(n)) {
                edit_pattern(app, link, &edited, |p| p.set_steps(n));
            }
        }
        "bars" => {
            if let Some(n) = a.parse::<u32>().ok().filter(|n| PATTERN_BARS.contains(n)) {
                edit_pattern(app, link, &edited, |p| p.bars = n);
            }
        }
        "toggle" => {
            let Ok(step) = b.parse::<usize>() else { return };
            edit_pattern(app, link, &edited, |p| {
                if let Some(v) = lane_for(p, a, &show).steps.get_mut(step) {
                    *v = if *v > 0.0 { 0.0 } else { 1.0 };
                }
            });
        }
        // pas allumés ou éteints d'un glisser (retour du 13/12) : le premier pas bascule, les
        // suivants prennent sa nouvelle valeur
        "paint_start" | "paint" => {
            let Ok(step) = b.parse::<usize>() else { return };
            let target = if what == "paint_start" {
                let now = current().and_then(|s| s.patterns.iter().find(|p| p.id == edited).map(|p| {
                    let mut p = p.clone();
                    lane_for(&mut p, a, &show).steps.get(step).copied().unwrap_or(0.0)
                }));
                let t = if now.unwrap_or(0.0) > 0.0 { 0.0 } else { 1.0 };
                PAINT.with(|v| v.set(t));
                t
            } else {
                PAINT.with(|v| v.get())
            };
            edit_pattern(app, link, &edited, |p| {
                if let Some(v) = lane_for(p, a, &show).steps.get_mut(step) {
                    *v = target;
                }
            });
        }
        // lignes d'effet d'une piste vidéo
        "add_fx" => edit_pattern(app, link, &edited, |p| {
            lane_for(p, &format!("{a}|{b}"), &show);
        }),
        "remove_fx" => edit_pattern(app, link, &edited, |p| {
            if let Some((t, fx)) = a.split_once('|') {
                p.lanes.retain(|l| !(l.track == t && l.effect.as_deref() == Some(fx)));
            }
        }),
        "lane_on" => edit_pattern(app, link, &edited, |p| {
            let lane = lane_for(p, a, &show);
            lane.on = !lane.on;
        }),
        "fill" | "clear" | "half" => edit_pattern(app, link, &edited, |p| {
            for (i, v) in lane_for(p, a, &show).steps.iter_mut().enumerate() {
                *v = match what {
                    "fill" => 1.0,
                    "half" => f64::from(u8::from(i % 2 == 0)),
                    _ => 0.0,
                };
            }
        }),
        "scene_link" => {
            // la scène lance ce pattern, ou ne touche plus au séquenceur
            let scene = a.to_string();
            edit(app, link, |show| {
                if let Some(s) = show.scenes.iter_mut().find(|s| s.id == scene) {
                    s.pattern = if s.pattern.as_deref() == Some(edited.as_str()) { None } else { Some(edited.clone()) };
                }
            });
        }
        "play" => play(app, link, Some(a.to_string()).filter(|s| !s.is_empty()).or(Some(edited))),
        "stop" => play(app, link, None),
        // recaler sur le temps : le premier pas retombe sur le premier temps de la musique
        "resync" => link.action(arklight_live_protocol::Action::Resync),
        _ => {}
    }
}

/// Choix du séquenceur pour une scène du Live : liste (« Ne change pas le séquenceur »,
/// « Arrête le séquenceur », puis les patterns) et rang du choix de la scène.
pub fn scene_choices(show: &Show, scene: &str) -> (Vec<SharedString>, Vec<SharedString>, i32) {
    let mut labels = vec![SharedString::from(crate::lang::tr("Ne change pas le séquenceur", "Leaves the sequencer as is")), SharedString::from(crate::lang::tr("Arrête le séquenceur", "Stops the sequencer"))];
    let mut values = vec![SharedString::from("-"), SharedString::from("")];
    for p in patterns(show) {
        labels.push(SharedString::from(format!("{} {}", crate::lang::tr("Lance le pattern", "Plays pattern"), p.name)));
        values.push(SharedString::from(p.id.as_str()));
    }
    let chosen = match show.scenes.iter().find(|s| s.id == scene).and_then(|s| s.pattern.clone()) {
        None => 0,
        Some(id) => values.iter().position(|v| v.as_str() == id).map_or(0, |i| i as i32),
    };
    (labels, values, chosen)
}

/// Pattern lancé par une scène : « - » (aucun changement), « » (arrêt) ou un identifiant.
pub fn set_scene_pattern(app: &AppWindow, link: &EngineLink, scene: &str, value: &str) {
    let value = (value != "-").then(|| value.to_string());
    edit(app, link, |show| {
        if let Some(s) = show.scenes.iter_mut().find(|s| s.id == scene) {
            s.pattern = value;
        }
    });
}

/// Tableau de bord du Live : choix du séquenceur et pattern qui joue.
fn live_dashboard(app: &AppWindow, show: &Show) {
    let (labels, values) = live_choices(show);
    let playing = PLAYING.with(|p| p.borrow().0.clone()).unwrap_or_default();
    app.set_live_seq_index(values.iter().position(|v| v.as_str() == playing).map_or(0, |i| i as i32));
    app.set_live_seq_labels(ModelRc::from(Rc::new(VecModel::from(labels))));
    app.set_live_seq_values(ModelRc::from(Rc::new(VecModel::from(values))));
}

/// Choix du séquenceur pour le tableau de bord du Live : « Arrêté », puis les patterns.
fn live_choices(show: &Show) -> (Vec<SharedString>, Vec<SharedString>) {
    let mut labels = vec![SharedString::from(crate::lang::tr("Arrêté", "Stopped"))];
    let mut values = vec![SharedString::new()];
    for p in patterns(show) {
        labels.push(SharedString::from(p.name.as_str()));
        values.push(SharedString::from(p.id.as_str()));
    }
    (labels, values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_live_order() {
        let mut show = Show::empty("t");
        let (id, name) = next_pattern(&show);
        assert_eq!((id.as_str(), name.as_str()), ("q1", "A"));
        show.patterns.push(Pattern::sequencer("q1", "A", 16, 1));
        assert_eq!(next_pattern(&show).1, "B");
        // pistes : vidéo d'abord (dans l'ordre du show), puis lumière ; pas d'audio
        let order: Vec<&str> = tracks(&show).iter().map(|t| t.id.as_str()).collect();
        assert_eq!(order, vec!["V4", "V3", "V2", "V1", "L1", "L2"]);
        // choix d'une scène : aucun changement par défaut
        show.scenes.push(arklight_live_protocol::show::Scene { id: "s1".into(), name: "S".into(), pattern: None });
        let (labels, values, chosen) = scene_choices(&show, "s1");
        assert_eq!((labels.len(), chosen), (3, 0));
        assert_eq!(values[2].as_str(), "q1");
        show.scenes[0].pattern = Some(String::new());
        assert_eq!(scene_choices(&show, "s1").2, 1, "arrêter le séquenceur");
    }
}
