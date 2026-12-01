//! Vue Live : ce que suit chaque piste (timeline, une case de la grille, ou rien), lancements
//! quantifiés, masters, enregistrement vers la timeline.
//!
//! L'état est un petit bloc copiable ([`LiveSnapshot`]) : les boucles temps réel en prennent
//! une copie sans allocation. Un lancement en attente porte l'instant (en temps musical) où il
//! part : à l'évaluation, la piste bascule pile à cet instant, pour la vidéo comme pour le DMX,
//! sans fil supplémentaire. Les cases sont désignées par leur rang dans `Show::live` et les
//! pistes par leur rang dans `Show::tracks` ; à chaque nouveau show, les rangs sont recalculés
//! d'après les identifiants (voir [`LiveRuntime::remap`]).

use arklight_live_protocol::show::{Clip, ClipContent, Show, TrackKind, fade_factor};
use arklight_live_protocol::{LiveTrack, Masters, TrackPlay};

/// Juste avant une bascule appliquée (en temps), on voit encore ce qui jouait : au-delà (retour
/// en arrière dans la timeline, par exemple), la piste joue ce qu'elle joue maintenant.
const PREV_WINDOW: f64 = 0.5;

/// Pistes suivies par la grille (les suivantes restent sur la timeline).
pub const MAX_TRACKS: usize = 16;

/// Ce que suit une piste.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum TrackMode {
    #[default]
    Timeline,
    /// une case de la grille (rang dans `Show::live`), lancée au temps `start`
    Slot { slot: u16, start: f64 },
    /// rien
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TrackLive {
    pub mode: TrackMode,
    /// bascule en attente : nouveau mode et instant (en temps)
    pub next: Option<(TrackMode, f64)>,
    /// dernière bascule appliquée : mode d'avant et instant. La sortie vidéo et le lecteur
    /// regardent parfois un instant juste avant la bascule (quelques ms) : ils doivent y
    /// trouver ce qui jouait alors, même si la bascule vient d'être appliquée.
    pub prev: Option<(TrackMode, f64)>,
}

impl TrackLive {
    /// Mode à l'instant `beat` (la bascule en attente compte dès son instant ; avant la dernière
    /// bascule appliquée, c'est le mode d'avant).
    pub fn at(&self, beat: f64) -> TrackMode {
        match (self.next, self.prev) {
            (Some((mode, at)), _) if beat >= at => mode,
            (_, Some((before, at))) if beat < at && beat >= at - PREV_WINDOW => before,
            _ => self.mode,
        }
    }
}

/// Copie de l'état live, lue par les boucles temps réel.
#[derive(Debug, Clone, Copy)]
pub struct LiveSnapshot {
    /// version du show à laquelle se rapportent les rangs
    pub rev: u64,
    pub tracks: [TrackLive; MAX_TRACKS],
    pub masters: Masters,
}

impl Default for LiveSnapshot {
    fn default() -> Self {
        Self { rev: 0, tracks: [TrackLive::default(); MAX_TRACKS], masters: Masters::default() }
    }
}

impl LiveSnapshot {
    /// Mode de la piste `track` à l'instant `beat` pour le show `rev` (timeline si l'état ne
    /// correspond pas à ce show, le temps d'une bascule).
    pub fn mode(&self, rev: u64, track: usize, beat: f64) -> TrackMode {
        if rev != self.rev {
            return TrackMode::Timeline;
        }
        self.tracks.get(track).map(|t| t.at(beat)).unwrap_or_default()
    }
}

/// Enregistrement en cours.
#[derive(Debug, Clone)]
pub struct Recording {
    pub start: f64,
    /// mode de chaque piste au début de l'enregistrement
    pub initial: [TrackMode; MAX_TRACKS],
    /// bascules : (piste, nouveau mode, instant)
    pub events: Vec<(usize, TrackMode, f64)>,
}

#[derive(Debug, Default)]
pub struct LiveRuntime {
    pub snap: LiveSnapshot,
    pub recording: Option<Recording>,
}

impl LiveRuntime {
    /// Applique les bascules dont l'instant est passé (et les note si on enregistre).
    pub fn commit(&mut self, now: f64) {
        for (i, t) in self.snap.tracks.iter_mut().enumerate() {
            if let Some((mode, at)) = t.next {
                if now >= at {
                    t.prev = Some((t.mode, at));
                    t.mode = mode;
                    t.next = None;
                    if let Some(r) = &mut self.recording {
                        r.events.push((i, mode, at.max(r.start)));
                    }
                }
            }
        }
    }

    /// Programme une bascule de la piste `track` à l'instant `at`.
    pub fn schedule(&mut self, now: f64, track: usize, mode: TrackMode, at: f64) {
        self.commit(now);
        if let Some(t) = self.snap.tracks.get_mut(track) {
            t.next = Some((mode, at));
        }
        self.commit(now);
    }

    pub fn start_recording(&mut self, now: f64) {
        self.commit(now);
        let mut initial = [TrackMode::Timeline; MAX_TRACKS];
        for (i, t) in self.snap.tracks.iter().enumerate() {
            initial[i] = t.mode;
        }
        self.recording = Some(Recording { start: now, initial, events: Vec::with_capacity(1024) });
    }

    /// Recalcule les rangs (pistes, cases) quand le show change ; ce qui a disparu repasse sur
    /// la timeline.
    pub fn remap(&mut self, old: &Show, new: &Show, rev: u64) {
        let track_of = |i: usize| old.tracks.get(i).and_then(|t| new.tracks.iter().position(|n| n.id == t.id));
        let mode_of = |m: TrackMode| match m {
            TrackMode::Slot { slot, start } => {
                let id = old.live.get(slot as usize).map(|s| s.id.as_str());
                match id.and_then(|id| new.live.iter().position(|s| s.id == id)) {
                    Some(n) if n <= u16::MAX as usize => TrackMode::Slot { slot: n as u16, start },
                    _ => TrackMode::Timeline,
                }
            }
            other => other,
        };
        if self.snap.rev != rev {
            let mut tracks = [TrackLive::default(); MAX_TRACKS];
            for (i, t) in self.snap.tracks.iter().enumerate() {
                if let Some(n) = track_of(i).filter(|n| *n < MAX_TRACKS) {
                    tracks[n] = TrackLive { mode: mode_of(t.mode), next: t.next.map(|(m, at)| (mode_of(m), at)), prev: t.prev.map(|(m, at)| (mode_of(m), at)) };
                }
            }
            self.snap.tracks = tracks;
            if let Some(r) = &mut self.recording {
                let mut initial = [TrackMode::Timeline; MAX_TRACKS];
                for (i, m) in r.initial.iter().enumerate() {
                    if let Some(n) = track_of(i).filter(|n| *n < MAX_TRACKS) {
                        initial[n] = mode_of(*m);
                    }
                }
                r.initial = initial;
                r.events = r.events.iter().filter_map(|&(i, m, at)| track_of(i).filter(|n| *n < MAX_TRACKS).map(|n| (n, mode_of(m), at))).collect();
            }
        }
        self.snap.rev = rev;
    }

    /// État pour les clients.
    pub fn view(&self, show: &Show) -> Vec<LiveTrack> {
        let play = |m: TrackMode| match m {
            TrackMode::Timeline => TrackPlay::Timeline,
            TrackMode::Stopped => TrackPlay::Stopped,
            TrackMode::Slot { slot, .. } => match show.live.get(slot as usize) {
                Some(s) => TrackPlay::Slot { slot: s.id.clone() },
                None => TrackPlay::Timeline,
            },
        };
        show.tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind != TrackKind::Audio)
            .map(|(i, t)| {
                let tl = if self.snap.rev == 0 { TrackLive::default() } else { self.snap.tracks.get(i).copied().unwrap_or_default() };
                let since = match tl.mode {
                    TrackMode::Slot { start, .. } => start,
                    _ => 0.0,
                };
                LiveTrack { track: t.id.clone(), playing: play(tl.mode), since, next: tl.next.map(|(m, _)| play(m)), next_at: tl.next.map(|(_, at)| at).unwrap_or(0.0) }
            })
            .collect()
    }
}

/// Écrit l'enregistrement dans la timeline du show : chaque passage d'une piste sur une case
/// devient un bloc, chaque arrêt efface la plage ; les passages sur la timeline la laissent telle
/// quelle. Renvoie le nombre de blocs posés.
pub fn write_recording(show: &mut Show, rec: &Recording, end: f64) -> usize {
    let mut placed = 0;
    for track in 0..MAX_TRACKS.min(show.tracks.len()) {
        // segments de la piste : (mode, début, fin)
        let mut segments = Vec::new();
        let mut mode = rec.initial[track];
        let mut from = rec.start;
        for &(_, m, at) in rec.events.iter().filter(|e| e.0 == track) {
            let at = at.clamp(rec.start, end);
            if at > from {
                segments.push((mode, from, at));
            }
            mode = m;
            from = at;
        }
        if end > from {
            segments.push((mode, from, end));
        }
        for (mode, a, b) in segments {
            match mode {
                TrackMode::Timeline => {}
                TrackMode::Stopped => clear_range(show, track, a, b),
                TrackMode::Slot { slot, start } => {
                    let Some(content) = show.live.get(slot as usize).map(|s| s.content.clone()) else { continue };
                    clear_range(show, track, a, b);
                    let id = show.fresh_id("r");
                    let content = match content {
                        // la vidéo reprend là où elle en était au début du bloc
                        ClipContent::Video(mut v) => {
                            v.offset += (a - start).max(0.0);
                            if a > start {
                                v.fade_in = 0.0;
                            }
                            v.fade_out = 0.0;
                            ClipContent::Video(v)
                        }
                        ClipContent::Light(mut q) => {
                            if a > start {
                                q.fade_in = 0.0;
                            }
                            q.fade_out = 0.0;
                            ClipContent::Light(q)
                        }
                        other => other,
                    };
                    if let Some(t) = show.tracks.get_mut(track) {
                        t.clips.push(Clip { id, start: a, length: b - a, content });
                        t.clips.sort_by(|x, y| x.start.total_cmp(&y.start));
                        placed += 1;
                    }
                }
            }
        }
    }
    placed
}

/// Efface la plage [a, b[ d'une piste : les blocs sont retirés, raccourcis ou coupés en deux.
pub fn clear_range(show: &mut Show, track: usize, a: f64, b: f64) {
    let mut extra = Vec::new();
    let Some(t) = show.tracks.get(track) else { return };
    let mut clips = t.clips.clone();
    clips.retain_mut(|c| {
        let (s, e) = (c.start, c.end());
        if e <= a || s >= b {
            return true;
        }
        if s >= a && e <= b {
            return false;
        }
        if s < a && e > b {
            // coupé en deux : la fin devient un nouveau bloc
            let mut tail = c.clone();
            shift_start(&mut tail, b);
            extra.push(tail);
            c.length = a - s;
            return true;
        }
        if s < a {
            c.length = a - s;
        } else {
            shift_start(c, b);
        }
        true
    });
    for mut tail in extra {
        tail.id = show.fresh_id("r");
        // fresh_id ne voit pas encore les autres moitiés : on les distingue
        while clips.iter().any(|c| c.id == tail.id) {
            tail.id.push('b');
        }
        clips.push(tail);
    }
    clips.sort_by(|x, y| x.start.total_cmp(&y.start));
    if let Some(t) = show.tracks.get_mut(track) {
        t.clips = clips;
    }
}

/// Avance le début d'un bloc à `to` sans déplacer son contenu dans le temps.
fn shift_start(c: &mut Clip, to: f64) {
    let delta = to - c.start;
    if delta <= 0.0 {
        return;
    }
    c.start = to;
    c.length -= delta;
    match &mut c.content {
        ClipContent::Video(v) => {
            v.offset += delta;
            v.fade_in = 0.0;
        }
        ClipContent::Light(q) => q.fade_in = 0.0,
        _ => {}
    }
}

/// Fondu d'entrée d'une case lancée au temps `start` (pas de fondu de sortie : la fin n'est
/// pas connue à l'avance).
pub fn launch_fade(beat: f64, start: f64, fade_in: f64) -> f64 {
    fade_factor(beat, start, f64::INFINITY, fade_in, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use arklight_live_protocol::show::{CueEffect, LightCue, LiveSlot, Scene};

    fn cue(name: &str) -> ClipContent {
        ClipContent::Light(LightCue { name: name.into(), fixtures: vec![], color: [1.0, 0.0, 0.0], intensity: 1.0, effect: CueEffect::Static, fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: Default::default() })
    }

    fn show() -> Show {
        let mut s = Show::empty("t");
        s.scenes = vec![Scene { id: "s1".into(), name: "A".into() }, Scene { id: "s2".into(), name: "B".into() }];
        s.live = vec![
            LiveSlot { id: "g1".into(), track: "L1".into(), scene: "s1".into(), content: cue("rouge") },
            LiveSlot { id: "g2".into(), track: "L1".into(), scene: "s2".into(), content: cue("bleu") },
        ];
        s
    }

    #[test]
    fn pending_launch_switches_at_its_beat() {
        let mut live = LiveRuntime::default();
        live.snap.rev = 1;
        live.schedule(5.0, 4, TrackMode::Slot { slot: 0, start: 8.0 }, 8.0);
        assert_eq!(live.snap.mode(1, 4, 7.99), TrackMode::Timeline);
        assert_eq!(live.snap.mode(1, 4, 8.0), TrackMode::Slot { slot: 0, start: 8.0 });
        assert_eq!(live.snap.mode(2, 4, 9.0), TrackMode::Timeline, "autre version du show");
        live.commit(8.5);
        assert!(live.snap.tracks[4].next.is_none());
        assert_eq!(live.snap.tracks[4].mode, TrackMode::Slot { slot: 0, start: 8.0 });
        // juste avant la bascule (sortie vidéo un peu en retard sur l'horloge) : l'ancien mode
        assert_eq!(live.snap.mode(1, 4, 7.98), TrackMode::Timeline, "la bascule appliquée garde ce qui jouait avant");
        assert_eq!(live.snap.mode(1, 4, 2.0), TrackMode::Slot { slot: 0, start: 8.0 }, "retour en arrière : ce qui joue maintenant");
    }

    #[test]
    fn remap_follows_ids() {
        let old = show();
        let mut new = old.clone();
        new.live.swap(0, 1);
        new.tracks.swap(4, 5); // L2 avant L1
        let mut live = LiveRuntime::default();
        live.snap.rev = 1;
        live.snap.tracks[4].mode = TrackMode::Slot { slot: 0, start: 4.0 };
        live.remap(&old, &new, 2);
        assert_eq!(live.snap.tracks[5].mode, TrackMode::Slot { slot: 1, start: 4.0 });
        assert_eq!(live.snap.tracks[4].mode, TrackMode::Timeline);
        // case supprimée : retour à la timeline
        let mut gone = new.clone();
        gone.live.clear();
        live.remap(&new, &gone, 3);
        assert_eq!(live.snap.tracks[5].mode, TrackMode::Timeline);
    }

    #[test]
    fn recording_lands_in_timeline() {
        let mut s = show();
        // un cue de timeline long sur L1, qui sera coupé par l'enregistrement
        s.tracks[4].clips.push(Clip { id: "c1".into(), start: 0.0, length: 64.0, content: cue("timeline") });
        let mut live = LiveRuntime::default();
        live.snap.rev = 1;
        live.start_recording(8.0);
        live.schedule(9.0, 4, TrackMode::Slot { slot: 0, start: 12.0 }, 12.0);
        live.schedule(17.0, 4, TrackMode::Slot { slot: 1, start: 20.0 }, 20.0);
        live.schedule(25.0, 4, TrackMode::Stopped, 28.0);
        live.schedule(29.0, 4, TrackMode::Timeline, 32.0);
        live.commit(40.0);
        let rec = live.recording.take().unwrap();
        let placed = write_recording(&mut s, &rec, 40.0);
        assert_eq!(placed, 2);
        let l1: Vec<(f64, f64, String)> = s.tracks[4]
            .clips
            .iter()
            .map(|c| (c.start, c.end(), match &c.content { ClipContent::Light(q) => q.name.clone(), _ => String::new() }))
            .collect();
        assert_eq!(
            l1,
            vec![(0.0, 12.0, "timeline".into()), (12.0, 20.0, "rouge".into()), (20.0, 28.0, "bleu".into()), (32.0, 64.0, "timeline".into())],
            "le cue de timeline est coupé de 12 à 32 (28-32 : piste arrêtée)"
        );
        assert!(s.validate().is_empty());
    }

    #[test]
    fn clear_range_splits_video_and_keeps_its_place() {
        let mut s = Show::empty("t");
        let v = arklight_live_protocol::show::VideoClip { media: "a.mov".into(), media_bpm: 120.0, offset: 0.0, opacity: 1.0, fade_in: 2.0, fade_out: 0.0, title: None, effects: Vec::new() };
        s.tracks[3].clips.push(Clip { id: "c1".into(), start: 0.0, length: 32.0, content: ClipContent::Video(v) });
        clear_range(&mut s, 3, 8.0, 16.0);
        let c = &s.tracks[3].clips;
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].start, c[0].length), (0.0, 8.0));
        assert_eq!((c[1].start, c[1].length), (16.0, 16.0));
        let ClipContent::Video(tail) = &c[1].content else { panic!() };
        assert_eq!((tail.offset, tail.fade_in), (16.0, 0.0));
        assert_ne!(c[0].id, c[1].id);
    }
}
