//! Exécution des actions. Tous les contrôleurs (interface, clavier, et plus tard MIDI, OSC,
//! tablette) passent par ici : aucun n'agit directement sur le moteur.

use crate::live::TrackMode;
use crate::shared::{Shared, lock};
use arklight_live_protocol::show::{ControlAction, TrackKind};
use arklight_live_protocol::{Action, ClockSource, Master};
use std::time::Instant;

/// Ce que fait un contrôleur sur une commande apprise : un fader prend la valeur (0..1) ; un
/// bouton agit quand il est pressé (`Some(true)`), et un bouton tenu (flash, strobe) cesse
/// quand il est relâché (`Some(false)`).
pub fn control(shared: &Shared, action: &ControlAction, value: f64, edge: Option<bool>) {
    let v = if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
    if action.is_fader() {
        let a = match action {
            ControlAction::MasterVideo => Action::SetMaster { master: Master::Video, value: v },
            ControlAction::MasterLight => Action::SetMaster { master: Master::Light, value: v },
            ControlAction::Crossfade => Action::SetMaster { master: Master::Crossfade, value: v },
            ControlAction::TrackLevel { track } => Action::SetTrackLevel { track: track.clone(), value: v },
            // 0..127 → 60..187 BPM, au BPM entier
            _ => Action::SetBpm { bpm: 60.0 + (v * 127.0).round() },
        };
        apply(shared, &a);
        return;
    }
    let Some(pressed) = edge else { return };
    if action.is_held() {
        apply(shared, &if *action == ControlAction::Flash { Action::SetFlash { on: pressed } } else { Action::SetStrobe { on: pressed } });
        return;
    }
    if !pressed {
        return;
    }
    let t = shared.transport();
    let markers: Vec<f64> = shared.prepared().show.markers.iter().map(|m| m.beat).collect();
    let a = match action {
        ControlAction::TogglePlay => Action::TogglePlay,
        ControlAction::Stop => Action::Stop,
        ControlAction::Tap => Action::Tap,
        ControlAction::Resync => Action::Resync,
        ControlAction::Blackout => Action::SetBlackout { on: !t.blackout },
        ControlAction::BpmUp => Action::NudgeBpm { delta: 1.0 },
        ControlAction::BpmDown => Action::NudgeBpm { delta: -1.0 },
        ControlAction::NextMarker => match markers.iter().copied().filter(|b| *b > t.beats + 1e-6).reduce(f64::min) {
            Some(beat) => Action::Seek { beat },
            None => return,
        },
        // marqueur précédent : celui d'avant si on vient de passer le marqueur (moins d'un temps)
        ControlAction::PrevMarker => match markers.iter().copied().filter(|b| *b < t.beats - 1.0).reduce(f64::max) {
            Some(beat) => Action::Seek { beat },
            None => Action::Seek { beat: 0.0 },
        },
        ControlAction::StopAll => Action::StopAll,
        ControlAction::AllToTimeline => Action::ReturnToTimeline { track: None },
        ControlAction::Record => Action::SetRecord { on: !lock(&shared.live).recording.is_some() },
        ControlAction::LaunchScene { scene } => Action::LaunchScene { scene: scene.clone() },
        ControlAction::LaunchSlot { slot } => Action::LaunchSlot { slot: slot.clone() },
        ControlAction::StopTrack { track } => Action::StopTrack { track: track.clone() },
        ControlAction::TrackTimeline { track } => Action::ReturnToTimeline { track: Some(track.clone()) },
        ControlAction::RunMacro { id } => Action::RunMacro { id: id.clone() },
        // faders et boutons tenus : traités plus haut
        _ => return,
    };
    apply(shared, &a);
}

pub fn apply(shared: &Shared, action: &Action) {
    apply_with(shared, action, true);
}

/// Action venue d'un logiciel lié (OSC) : appliquée sans être réannoncée en OSC (sinon deux
/// logiciels liés se renverraient la même scène sans fin).
pub fn apply_remote(shared: &Shared, action: &Action) {
    // tempo reçu d'un autre logiciel : ignoré quand l'horloge suit déjà une source (Link avec
    // des participants, MIDI clock, audio) — sinon un tempo périodique déjà dépassé écraserait
    // le changement que la source vient d'apporter
    if matches!(action, Action::SetBpm { .. } | Action::NudgeBpm { .. }) {
        let source = lock(&shared.transport).source;
        let link_peers = lock(&shared.link).peers;
        if link_peers > 0 || !matches!(source, ClockSource::Internal) {
            return;
        }
    }
    apply_with(shared, action, false);
}

fn apply_with(shared: &Shared, action: &Action, echo: bool) {
    if live_action(shared, action, echo) {
        return;
    }
    // horloge sur l'audio : l'entrée audio est ouverte si elle ne l'était pas
    if let Action::SetClockSource { source: ClockSource::Audio } = action {
        let mut a = lock(&shared.audio_control);
        if !a.0 {
            a.0 = true;
        }
    }
    // mesure du show, lue avant de prendre le transport (même ordre de verrous qu'ailleurs)
    let per_bar = if matches!(action, Action::Resync) { f64::from(shared.prepared().show.beats_per_bar.max(1)) } else { 4.0 };
    let mut t = lock(&shared.transport);
    match action {
        Action::Play => t.clock.start(),
        Action::Pause => {
            if t.clock.is_running() {
                t.clock.stop();
            }
        }
        Action::TogglePlay => {
            if t.clock.is_running() {
                t.clock.stop();
            } else {
                t.clock.start();
            }
        }
        Action::Stop => t.clock.reset(),
        Action::SetBpm { bpm } => t.clock.set_bpm(*bpm),
        Action::NudgeBpm { delta } => {
            let bpm = t.clock.bpm() + if delta.is_finite() { *delta } else { 0.0 };
            t.clock.set_bpm(bpm);
        }
        Action::Tap => {
            if let Some(bpm) = t.tap.tap(Instant::now()) {
                t.clock.set_bpm(bpm);
            }
        }
        Action::SetBlackout { on } => t.blackout = *on,
        Action::Seek { beat } => t.clock.seek(*beat),
        Action::Resync => {
            // l'instant présent devient le début de la mesure la plus proche
            let beats = t.clock.beats();
            if beats.is_finite() {
                t.clock.seek(((beats / per_bar).round() * per_bar).max(0.0));
            }
        }
        Action::SetClockSource { source } => t.source = *source,
        // traitées par `live_action`
        _ => {}
    }
}

/// Actions de la grille live et des masters. `false` : pas une action live.
fn live_action(shared: &Shared, action: &Action, echo: bool) -> bool {
    match action {
        Action::LaunchSlot { slot } => {
            let show = shared.prepared();
            let Some(index) = show.show.live.iter().position(|s| &s.id == slot) else { return true };
            let Some(track) = show.show.tracks.iter().position(|t| t.id == show.show.live[index].track) else { return true };
            launch(shared, &[(track, Launch::Slot(index))]);
        }
        Action::LaunchScene { scene } => launch_scene_at(shared, scene, None, echo),
        Action::SetAutopilot { on, phrase_bars } => {
            let mut a = lock(&shared.autopilot);
            a.enabled = *on;
            if let Some(n) = phrase_bars {
                a.phrase_bars = (*n).clamp(1, 64);
            }
        }
        Action::StopTrack { track } => {
            if let Some(i) = shared.prepared().show.tracks.iter().position(|t| &t.id == track) {
                launch(shared, &[(i, Launch::Mode(TrackMode::Stopped))]);
            }
        }
        Action::StopAll => launch(shared, &all_tracks(shared, TrackMode::Stopped)),
        Action::SetSequencer { pattern, quantized } => set_sequencer(shared, pattern.as_deref(), *quantized, None),
        Action::ReturnToTimeline { track } => match track {
            Some(id) => {
                if let Some(i) = shared.prepared().show.tracks.iter().position(|t| &t.id == id) {
                    launch(shared, &[(i, Launch::Mode(TrackMode::Timeline))]);
                }
            }
            None => launch(shared, &all_tracks(shared, TrackMode::Timeline)),
        },
        Action::SetQuantize { quantize } => {
            let q = *quantize;
            if let Err(e) = shared.edit_show(|show| show.quantize = q) {
                eprintln!("[live] quantification : {}", e.join(" ; "));
            }
        }
        Action::SetMaster { master, value } => {
            let v = if value.is_finite() { value.clamp(0.0, 1.0) } else { 1.0 };
            let mut live = lock(&shared.live);
            match master {
                Master::Video => live.snap.masters.video = v,
                Master::Light => live.snap.masters.light = v,
                Master::Crossfade => live.snap.masters.crossfade = v,
            }
        }
        Action::SetProgrammer { fixtures, level, color, position } => {
            let clean = |v: f64| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
            let mut prog = lock(&shared.programmer);
            for id in fixtures.iter().take(4096) {
                let i = match prog.iter().position(|e| &e.id == id) {
                    Some(i) => i,
                    None => {
                        prog.push(crate::shared::ProgEntry { id: id.clone(), level: None, color: None, position: None });
                        prog.len() - 1
                    }
                };
                if let Some(l) = level {
                    prog[i].level = Some(clean(*l));
                }
                if let Some(c) = color {
                    prog[i].color = Some(c.map(clean));
                }
                if let Some(p) = position {
                    prog[i].position = Some(p.map(clean));
                }
            }
        }
        Action::ClearProgrammer => {
            lock(&shared.programmer).clear();
            lock(&shared.console).clear();
        }
        Action::SetConsole { fixtures, values } => {
            // au plus un mode DMX complet (512 canaux) ; préparé ici, pas dans la boucle DMX
            let values: Vec<u16> = values.iter().take(512).copied().collect();
            let mut console = lock(&shared.console);
            for id in fixtures.iter().take(4096) {
                match console.iter_mut().find(|e| &e.id == id) {
                    Some(e) => e.values.clone_from(&values),
                    None => console.push(crate::shared::ConsoleEntry { id: id.clone(), values: values.clone() }),
                }
            }
        }
        Action::ReleaseConsole { fixtures } => {
            let mut console = lock(&shared.console);
            if fixtures.is_empty() {
                console.clear();
            } else {
                console.retain(|e| !fixtures.contains(&e.id));
            }
        }
        Action::RunMacro { id } => crate::macros::schedule(shared, id, Instant::now()),
        Action::StopMacros => lock(&shared.macro_queue).clear(),
        Action::SetTrackLevel { track, value } => {
            let v = if value.is_finite() { value.clamp(0.0, 1.0) } else { 1.0 };
            if let Some(i) = shared.prepared().show.tracks.iter().position(|t| &t.id == track).filter(|i| *i < crate::live::MAX_TRACKS) {
                lock(&shared.live).snap.tracks[i].level = v;
            }
        }
        Action::SetStrobe { on } => lock(&shared.live).snap.masters.strobe = *on,
        Action::SetFlash { on } => lock(&shared.live).snap.masters.flash = *on,
        Action::SetRecord { on } => record(shared, *on),
        Action::SetTestPattern { on } => shared.test_pattern.store(*on, std::sync::atomic::Ordering::Relaxed),
        Action::SetAudioInput { on, device } => *lock(&shared.audio_control) = (*on, *device),
        Action::SetAudioFilter { on } => {
            shared.audio_filter.store(*on, std::sync::atomic::Ordering::Relaxed);
            lock(&shared.audio).filter = *on;
        }
        Action::SetVideoOutput { on } => {
            shared.video_output.store(*on, std::sync::atomic::Ordering::Relaxed);
            lock(&shared.video).output_off = !*on;
        }
        _ => return false,
    }
    true
}

enum Launch {
    /// une case (rang dans `Show::live`)
    Slot(usize),
    Mode(TrackMode),
}

fn all_tracks(shared: &Shared, mode: TrackMode) -> Vec<(usize, Launch)> {
    shared.prepared().show.tracks.iter().enumerate().filter(|(_, t)| t.kind != TrackKind::Audio).map(|(i, _)| (i, Launch::Mode(mode))).collect()
}

/// Programme des bascules de pistes à la prochaine division de la quantification. À l'arrêt, la
/// bascule est immédiate, et lancer une case démarre la lecture (un arrêt ou un retour à la
/// timeline ne la démarre pas).
/// Lance une scène : à la prochaine division de la quantification, ou au temps `at` (pilote
/// automatique). `echo` : les logiciels liés (sortie OSC) lancent la même scène.
pub fn launch_scene_at(shared: &Shared, scene: &str, at: Option<f64>, echo: bool) {
    let show = shared.prepared();
    let Some(index) = show.show.scenes.iter().position(|s| s.id == scene) else { return };
    if echo {
        lock(&shared.osc_events).push(format!("/arklight/scene/{}", index + 1));
    }
    // chaque piste (hors audio) lance sa case de la scène, ou s'arrête si elle n'en a pas
    let plan: Vec<(usize, Launch)> = show
        .show
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.kind != TrackKind::Audio)
        .map(|(i, t)| match show.show.live.iter().position(|s| s.scene == scene && s.track == t.id) {
            Some(slot) => (i, Launch::Slot(slot)),
            None => (i, Launch::Mode(TrackMode::Stopped)),
        })
        .collect();
    let at = launch_at(shared, &plan, at);
    // la scène lance son pattern du séquenceur au même temps que ses cases
    if let Some(pattern) = show.show.scenes.get(index).and_then(|s| s.pattern.clone()) {
        set_sequencer(shared, Some(pattern.as_str()).filter(|p| !p.is_empty()), true, Some(at));
    }
}

/// Séquenceur : joue le pattern `pattern` (aucun : arrêt) au temps `at`, sinon à la prochaine
/// division de la quantification (`quantized`) ou tout de suite.
fn set_sequencer(shared: &Shared, pattern: Option<&str>, quantized: bool, at: Option<f64>) {
    let show = shared.prepared();
    let rank = match pattern {
        None => None,
        Some(id) => match show.show.patterns.iter().position(|p| p.id == id && p.is_sequencer()).and_then(|i| u16::try_from(i).ok()) {
            Some(i) => Some(i),
            None => return,
        },
    };
    let (now, running) = {
        let t = lock(&shared.transport);
        (t.clock.beats(), t.clock.is_running())
    };
    let at = match at {
        Some(at) if at.is_finite() && at >= now => at,
        _ if quantized && running => show.show.quantize.next_launch(now, show.show.beats_per_bar),
        _ => now,
    };
    lock(&shared.live).schedule_seq(now, rank, at);
}

fn launch(shared: &Shared, plan: &[(usize, Launch)]) {
    launch_at(shared, plan, None);
}


/// Programme les bascules ; rend l'instant choisi.
fn launch_at(shared: &Shared, plan: &[(usize, Launch)], at_beat: Option<f64>) -> f64 {
    let show = shared.prepared();
    let starts = plan.iter().any(|(_, l)| matches!(l, Launch::Slot(_)));
    let (now, at) = {
        let mut t = lock(&shared.transport);
        if !t.clock.is_running() {
            if starts {
                t.clock.start();
            }
            let now = t.clock.beats();
            (now, now)
        } else {
            let now = t.clock.beats();
            (now, at_beat.filter(|b| b.is_finite() && *b >= now).unwrap_or_else(|| show.show.quantize.next_launch(now, show.show.beats_per_bar)))
        }
    };
    let mut live = lock(&shared.live);
    for (track, what) in plan {
        let mode = match what {
            Launch::Slot(i) => match u16::try_from(*i) {
                Ok(slot) => TrackMode::Slot { slot, start: at },
                Err(_) => continue,
            },
            Launch::Mode(m) => *m,
        };
        live.schedule(now, *track, mode, at);
    }
    at
}

/// Début ou fin de l'enregistrement vers la timeline.
fn record(shared: &Shared, on: bool) {
    let now = {
        let mut t = lock(&shared.transport);
        if on && !t.clock.is_running() {
            t.clock.start();
        }
        t.clock.beats()
    };
    if on {
        let mut live = lock(&shared.live);
        if live.recording.is_none() {
            live.start_recording(now);
            println!("[live] enregistrement à partir du temps {now:.2}");
        }
        return;
    }
    let rec = {
        let mut live = lock(&shared.live);
        live.commit(now);
        live.recording.take()
    };
    let Some(rec) = rec else { return };
    // fin au temps suivant : le dernier temps joué est gardé en entier
    let end = now.ceil().max(rec.start);
    let mut placed = 0;
    let result = shared.edit_show(|show| placed = crate::live::write_recording(show, &rec, end));
    match result {
        Ok(()) => println!("[live] enregistrement {:.2} → {end:.2} : {placed} bloc(s) posé(s) dans la timeline", rec.start),
        Err(e) => eprintln!("[live] enregistrement perdu : {}", e.join(" ; ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arklight_live_protocol::show::{Marker, Show};

    #[test]
    fn controller_markers() {
        let s = Shared::new(120.0);
        s.edit_show(|show: &mut Show| {
            show.markers = vec![Marker { beat: 0.0, name: "A".into() }, Marker { beat: 32.0, name: "B".into() }, Marker { beat: 64.0, name: "C".into() }];
        })
        .unwrap();
        control(&s, &ControlAction::NextMarker, 1.0, Some(true));
        assert_eq!(s.transport().beats, 32.0);
        control(&s, &ControlAction::NextMarker, 1.0, Some(true));
        assert_eq!(s.transport().beats, 64.0);
        control(&s, &ControlAction::PrevMarker, 1.0, Some(true));
        assert_eq!(s.transport().beats, 32.0);
        control(&s, &ControlAction::Blackout, 1.0, Some(true));
        assert!(s.transport().blackout);
        control(&s, &ControlAction::BpmUp, 1.0, Some(true));
        assert_eq!(s.transport().bpm, 125.0);
    }

    fn live_show() -> Show {
        use arklight_live_protocol::show::{ClipContent, CueEffect, LightCue, LiveSlot, Scene};
        let cue = |name: &str, color: [f64; 3]| ClipContent::Light(LightCue { name: name.into(), fixtures: vec![], color, intensity: 1.0, effect: CueEffect::Static, fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: Default::default(), channels: Vec::new(), groups: Vec::new() });
        let mut show = Show::empty("live");
        show.scenes = vec![Scene { id: "s1".into(), name: "A".into(), pattern: None }, Scene { id: "s2".into(), name: "B".into(), pattern: None }];
        show.live = vec![
            LiveSlot { id: "g1".into(), track: "L1".into(), scene: "s1".into(), content: cue("rouge", [1.0, 0.0, 0.0]) },
            LiveSlot { id: "g2".into(), track: "L1".into(), scene: "s2".into(), content: cue("bleu", [0.0, 0.0, 1.0]) },
        ];
        show
    }

    #[test]
    fn scene_launch_is_quantized_to_the_bar() {
        let s = Shared::new(120.0);
        s.edit_show(|show| *show = live_show()).unwrap();
        apply(&s, &Action::Seek { beat: 5.0 });
        apply(&s, &Action::Play);
        apply(&s, &Action::LaunchScene { scene: "s1".into() });
        let show = s.prepared();
        let live = s.live();
        let mut out = Vec::new();
        let mut px: Vec<[f64; 3]> = Vec::new();
        show.light_at(7.9, &live, &crate::video::colors::VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 0.0, "avant la mesure : rien");
        show.light_at(8.0, &live, &crate::video::colors::VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].color, [1.0, 0.0, 0.0], "à la mesure : la scène A");
        // L2 n'a pas de case dans la scène : arrêtée ; les pistes vidéo aussi
        let state = s.state();
        let l2 = state.live.tracks.iter().find(|t| t.track == "L2").unwrap();
        assert_eq!(l2.next, Some(arklight_live_protocol::TrackPlay::Stopped));
        assert_eq!(l2.next_at, 8.0);
        assert_eq!(state.live.tracks.len(), 6, "pas de colonne pour l'audio");
    }

    /// « Recaler sur le temps » : la position saute au début de la mesure la plus proche.
    #[test]
    fn resync_snaps_to_the_nearest_bar() {
        let s = Shared::new(120.0);
        apply(&s, &Action::Seek { beat: 13.3 });
        apply(&s, &Action::Resync);
        assert!((s.transport().beats - 12.0).abs() < 0.05, "13.3 → 12 : {}", s.transport().beats);
        apply(&s, &Action::Seek { beat: 14.6 });
        apply(&s, &Action::Resync);
        assert!((s.transport().beats - 16.0).abs() < 0.05, "14.6 → 16 : {}", s.transport().beats);
    }

    /// Une scène lance son pattern du séquenceur au même temps que ses cases ; l'action
    /// `SetSequencer` l'arrête tout de suite.
    #[test]
    fn scene_launches_its_sequencer_pattern() {
        use arklight_live_protocol::show::Pattern;
        let s = Shared::new(120.0);
        s.edit_show(|show| {
            *show = live_show();
            let mut p = Pattern::sequencer("a", "A", 16, 1);
            p.lane_mut("L1").steps = vec![0.0; 16];
            p.lane_mut("L1").steps[0] = 1.0; // pas 1 seulement
            show.patterns.push(p);
            show.scenes[0].pattern = Some("a".into());
        })
        .unwrap();
        apply(&s, &Action::Seek { beat: 5.0 });
        apply(&s, &Action::Play);
        apply(&s, &Action::LaunchScene { scene: "s1".into() });
        assert_eq!(s.state().live.sequencer_next.as_deref(), Some("a"), "en attente de la mesure");
        let show = s.prepared();
        let live = s.live();
        let mut out = Vec::new();
        let mut px: Vec<[f64; 3]> = Vec::new();
        show.light_at(8.1, &live, &crate::video::colors::VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].color, [1.0, 0.0, 0.0], "pas 1 allumé : la cue de la scène");
        show.light_at(8.6, &live, &crate::video::colors::VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 0.0, "pas 3 éteint");
        apply(&s, &Action::SetSequencer { pattern: None, quantized: false });
        assert_eq!(s.state().live.sequencer, None);
    }

    /// Console et MIDI : niveau d'une piste (gardé quand le show change), faders et boutons appris.
    /// Macro : les pas sans attente partent tout de suite, les autres à leur heure (au tempo) ;
    /// une macro ne peut pas en relancer une autre ; « stop_macros » abandonne l'attente.
    #[test]
    fn macro_steps_run_in_order_at_tempo() {
        use arklight_live_protocol::show::{Macro, MacroStep};
        let s = Shared::new(120.0);
        let mut show = arklight_live_protocol::show::Show::empty("m");
        let step = |control, wait| MacroStep { control, value: 0.0, wait };
        show.macros.push(Macro {
            id: "m1".into(),
            name: "Final".into(),
            steps: vec![
                step(ControlAction::Blackout, 0.0),
                step(ControlAction::RunMacro { id: "m1".into() }, 0.0),
                step(ControlAction::Blackout, 2.0),
                MacroStep { control: ControlAction::MasterLight, value: 0.25, wait: 1.0 },
            ],
        });
        s.edit_show(|sh| *sh = show).expect("show");
        apply(&s, &Action::SetBpm { bpm: 120.0 });
        let start = Instant::now();
        crate::macros::schedule(&s, "m1", start);
        let q = lock(&s.macro_queue).clone();
        assert_eq!(q.len(), 3, "la macro dans la macro est ignorée");
        // 120 BPM : 2 temps = 1 s, puis 1 temps de plus = 1,5 s
        let at = |i: usize| q[i].due.duration_since(start).as_secs_f64();
        assert!(at(0) < 1e-6 && (at(1) - 1.0).abs() < 1e-6 && (at(2) - 1.5).abs() < 1e-6);
        crate::macros::tick(&s, start);
        assert!(s.transport().blackout, "premier pas tout de suite");
        assert_eq!(lock(&s.macro_queue).len(), 2);
        crate::macros::tick(&s, start + std::time::Duration::from_millis(1600));
        assert!(!s.transport().blackout);
        assert!(lock(&s.macro_queue).is_empty());
        crate::macros::schedule(&s, "m1", start);
        apply(&s, &Action::StopMacros);
        assert!(lock(&s.macro_queue).is_empty());
        crate::macros::schedule(&s, "inconnue", start);
        assert!(lock(&s.macro_queue).is_empty());
    }

    /// Programmeur : niveau et couleur imposés par-dessus le show, puis rendus.
    #[test]
    fn programmer_overrides_then_clears() {
        let s = Shared::new(120.0);
        apply(&s, &Action::SetProgrammer { fixtures: vec!["par1".into()], level: Some(0.5), color: None, position: None });
        apply(&s, &Action::SetProgrammer { fixtures: vec!["par1".into()], level: None, color: Some([1.0, 0.0, 0.0]), position: Some([0.25, 2.0]) });
        let prog = lock(&s.programmer).clone();
        assert_eq!(prog, vec![crate::shared::ProgEntry { id: "par1".into(), level: Some(0.5), color: Some([1.0, 0.0, 0.0]), position: Some([0.25, 1.0]) }]);
        apply(&s, &Action::ClearProgrammer);
        // console : posée, remplacée, rendue au show
        apply(&s, &Action::SetConsole { fixtures: vec!["par1".into(), "par2".into()], values: vec![255, 10, 20, 30] });
        apply(&s, &Action::SetConsole { fixtures: vec!["par1".into()], values: vec![0, 1] });
        assert_eq!(lock(&s.console).len(), 2);
        assert_eq!(lock(&s.console)[0].values, vec![0, 1]);
        apply(&s, &Action::ReleaseConsole { fixtures: vec!["par1".into()] });
        assert_eq!(lock(&s.console).len(), 1);
        apply(&s, &Action::ClearProgrammer);
        assert!(lock(&s.console).is_empty());
        assert!(lock(&s.programmer).is_empty());
    }

    #[test]
    fn track_level_and_learned_controls() {
        let s = Shared::new(120.0);
        s.edit_show(|show| *show = live_show()).unwrap();
        apply(&s, &Action::SetQuantize { quantize: arklight_live_protocol::show::Quantize::None });
        apply(&s, &Action::LaunchSlot { slot: "g2".into() });
        let track = s.prepared().show.live.iter().find(|x| x.id == "g2").map(|x| x.track.clone()).unwrap();
        let level = |s: &Shared| {
            let (mut out, mut px) = (Vec::new(), Vec::new());
            s.prepared().light_at(s.transport().beats + 0.01, &s.live(), &crate::video::colors::VideoColors::default(), &Default::default(), &mut out, &mut px);
            out[0].level
        };
        assert_eq!(level(&s), 1.0);
        apply(&s, &Action::SetTrackLevel { track: track.clone(), value: 0.5 });
        assert!((level(&s) - 0.5).abs() < 1e-9);
        s.edit_show(|show| show.name = "renommé".into()).unwrap();
        assert!((level(&s) - 0.5).abs() < 1e-9, "niveau gardé quand le show change");
        assert!(s.state().live.tracks.iter().any(|t| t.track == track && (t.level - 0.5).abs() < 1e-9), "niveau dans l'état");
        // fader appris
        control(&s, &ControlAction::TrackLevel { track: track.clone() }, 0.2, None);
        assert!((level(&s) - 0.2).abs() < 1e-9);
        control(&s, &ControlAction::Bpm, 60.0 / 127.0, None);
        assert_eq!(s.transport().bpm, 120.0);
        // bouton tenu : flash pendant l'appui seulement ; un bouton n'agit qu'au front
        control(&s, &ControlAction::Flash, 1.0, Some(true));
        assert_eq!(level(&s), 1.0);
        control(&s, &ControlAction::Flash, 0.0, Some(false));
        assert!((level(&s) - 0.2).abs() < 1e-9);
        control(&s, &ControlAction::StopTrack { track: track.clone() }, 1.0, None);
        assert!((level(&s) - 0.2).abs() < 1e-9, "pas de front : rien");
        control(&s, &ControlAction::StopTrack { track }, 1.0, Some(true));
        assert_eq!(level(&s), 0.0, "piste arrêtée");
    }

    #[test]
    fn masters_and_return_to_timeline() {
        let s = Shared::new(120.0);
        s.edit_show(|show| *show = live_show()).unwrap();
        apply(&s, &Action::SetQuantize { quantize: arklight_live_protocol::show::Quantize::None });
        apply(&s, &Action::LaunchSlot { slot: "g2".into() });
        assert!(s.transport().playing, "lancer une case démarre la lecture");
        let beat = s.transport().beats;
        let mut out = Vec::new();
        let mut px: Vec<[f64; 3]> = Vec::new();
        s.prepared().light_at(beat + 0.01, &s.live(), &crate::video::colors::VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 1.0);
        assert_eq!(out[0].color, [0.0, 0.0, 1.0]);
        apply(&s, &Action::SetMaster { master: Master::Light, value: 0.25 });
        s.prepared().light_at(beat + 0.01, &s.live(), &crate::video::colors::VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 0.25);
        apply(&s, &Action::SetFlash { on: true });
        s.prepared().light_at(beat + 0.01, &s.live(), &crate::video::colors::VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0], crate::show::FixtureLook { level: 1.0, color: [1.0, 1.0, 1.0], ..crate::show::FixtureLook::OFF }, "flash : plein blanc, hors master");
        apply(&s, &Action::SetFlash { on: false });
        apply(&s, &Action::ReturnToTimeline { track: None });
        s.prepared().light_at(beat + 0.01, &s.live(), &crate::video::colors::VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 0.0, "timeline vide");
        // une modification du show ne perd pas ce qui joue
        apply(&s, &Action::LaunchSlot { slot: "g1".into() });
        s.edit_show(|show| show.name = "renommé".into()).unwrap();
        let now = s.transport().beats + 0.01;
        s.prepared().light_at(now, &s.live(), &crate::video::colors::VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].color, [1.0, 0.0, 0.0], "la case g1 joue toujours après la modification");
    }

    #[test]
    fn stopping_does_not_start_playback() {
        let s = Shared::new(120.0);
        s.edit_show(|show| *show = live_show()).unwrap();
        apply(&s, &Action::StopAll);
        apply(&s, &Action::ReturnToTimeline { track: None });
        assert!(!s.transport().playing, "arrêter ou rendre la main ne lance pas la lecture");
        apply(&s, &Action::LaunchScene { scene: "s1".into() });
        assert!(s.transport().playing);
        let l1 = s.state().live.tracks.into_iter().find(|t| t.track == "L1").unwrap();
        assert_eq!(l1.playing, arklight_live_protocol::TrackPlay::Slot { slot: "g1".into() });
        assert!(l1.since >= 0.0);
    }

    #[test]
    fn transport_actions() {
        let s = Shared::new(120.0);
        apply(&s, &Action::TogglePlay);
        assert!(s.transport().playing);
        apply(&s, &Action::Pause);
        assert!(!s.transport().playing);
        apply(&s, &Action::NudgeBpm { delta: 4.0 });
        assert_eq!(s.transport().bpm, 124.0);
        apply(&s, &Action::NudgeBpm { delta: f64::NAN });
        assert_eq!(s.transport().bpm, 124.0);
        apply(&s, &Action::Seek { beat: 16.0 });
        assert_eq!(s.transport().beats, 16.0);
        apply(&s, &Action::Seek { beat: -3.0 });
        assert_eq!(s.transport().beats, 0.0);
        apply(&s, &Action::Play);
        apply(&s, &Action::Stop);
        let t = s.transport();
        assert!(!t.playing);
        assert_eq!(t.beats, 0.0);
    }
}
