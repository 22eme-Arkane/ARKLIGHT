//! État partagé entre les fils d'exécution du moteur (horloge, DMX, vidéo, commandes).
//!
//! Les verrous sont tenus le moins longtemps possible (une copie, une écriture). Un verrou
//! « empoisonné » (un fil a planté en le tenant) est repris tel quel : le show continue.

use crate::clock::{Clock, TapTempo};
use crate::live::{LiveRuntime, LiveSnapshot};
use crate::show::PreparedShow;
use arklight_live_protocol::{AudioState, ClockSource, DmxState, EngineState, LinkState, LiveState, MidiState, NetworkState, RemoteState, VideoState};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

/// Verrouille sans jamais paniquer.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Transport : horloge maître et réglages globaux du show.
pub struct Transport {
    pub clock: Clock,
    pub tap: TapTempo,
    pub blackout: bool,
    /// d'où vient le tempo : horloge interne, MIDI clock reçue, session Ableton Link
    pub source: ClockSource,
}

/// Instantané du transport, lu par les fils temps réel.
#[derive(Debug, Clone, Copy)]
pub struct TransportSnapshot {
    pub playing: bool,
    pub bpm: f64,
    pub beats: f64,
    pub blackout: bool,
}

/// Réglage du programmeur pour un projecteur (ligne de commande lumière).
#[derive(Debug, Clone, PartialEq)]
pub struct ProgEntry {
    pub id: String,
    pub level: Option<f64>,
    pub color: Option<[f64; 3]>,
    pub position: Option<[f64; 2]>,
}

/// Console canal par canal (simulateur) : valeurs de chaque canal du mode d'un projecteur.
#[derive(Debug, Clone, PartialEq)]
pub struct ConsoleEntry {
    pub id: String,
    pub values: Vec<u16>,
}

/// Pas de macro en attente : l'heure où il part, la commande et sa valeur.
#[derive(Debug, Clone, PartialEq)]
pub struct MacroPending {
    pub due: Instant,
    pub control: arklight_live_protocol::show::ControlAction,
    pub value: f64,
}

pub struct Shared {
    /// pas de macro en attente (fil « macros »)
    pub macro_queue: Mutex<Vec<MacroPending>>,
    /// programmeur : projecteurs réglés à la main, par-dessus le show
    pub programmer: Mutex<Vec<ProgEntry>>,
    /// console canal par canal : projecteurs pilotés canal par canal, par-dessus le programmeur
    pub console: Mutex<Vec<ConsoleEntry>>,
    pub started: Instant,
    pub transport: Mutex<Transport>,
    pub dmx: Mutex<DmxState>,
    pub video: Mutex<VideoState>,
    pub midi: Mutex<MidiState>,
    pub link: Mutex<LinkState>,
    pub remote: Mutex<RemoteState>,
    /// grille live : ce que suit chaque piste, masters, enregistrement
    pub live: Mutex<LiveRuntime>,
    /// show en cours : les boucles temps réel en prennent une copie (Arc) à chaque tour
    show: Mutex<Arc<PreparedShow>>,
    quit: AtomicBool,
    /// mire de calage du mapping
    pub test_pattern: AtomicBool,
    /// fenêtres de sortie vidéo voulues (`set_video_output`, option `--output off`)
    pub video_output: AtomicBool,
    /// mire de contrôle dans le canvas à la place des clips (essais du pixel mapping)
    pub test_card: AtomicBool,
    /// couleurs de la vidéo (image réduite du canvas, palette) pour la lumière
    video_colors: Mutex<Arc<crate::video::colors::VideoColors>>,
    /// entrée audio : état, demande (active, entrée), niveaux (bits f64 : général, basses, médiums, aigus)
    pub audio: Mutex<AudioState>,
    pub audio_control: Mutex<(bool, Option<u32>)>,
    audio_levels: [AtomicU64; 6],
    /// liaison avec d'autres logiciels
    pub network: Mutex<NetworkState>,
    pub autopilot: Mutex<arklight_live_protocol::AutopilotState>,
    /// moniteurs de l'interface : clients connectés, dernières images (sortie, aperçu)
    pub monitor_watchers: std::sync::atomic::AtomicUsize,
    pub monitor_frames: Mutex<[crate::monitors::MonitorFrame; 3]>,
    /// média en aperçu (moniteur « Aperçu ») : ouvert par le fil des commandes
    pub preview: Mutex<Option<Arc<crate::video::Clip>>>,
    /// lecture propre de l'aperçu (sinon calé sur la timeline)
    pub preview_clock: Mutex<PreviewClock>,
    /// scène, case ou pattern joué dans l'aperçu (identifiants), et sa forme prête pour le rendu
    preview_live_ids: Mutex<PreviewIds>,
    preview_live: Mutex<Option<PreviewLive>>,
    /// filtre anti-bruit et anti-foule de l'analyse audio
    pub audio_filter: std::sync::atomic::AtomicBool,
    /// messages OSC à envoyer (scènes lancées…)
    pub osc_events: Mutex<Vec<String>>,
    /// univers reçus d'un autre logiciel (Art-Net ou sACN) : (univers, données, heure)
    artnet_in: Mutex<Vec<(u16, [u8; 512], std::time::Instant)>>,
    /// dernières trames DMX envoyées (simulateur 3D de l'interface)
    dmx_frames: Mutex<Vec<(u16, [u8; 512])>>,
    /// clients qui suivent les notes et CC (`watch_midi`) ; derniers reçus, numérotés
    pub midi_watchers: std::sync::atomic::AtomicUsize,
    midi_in: Mutex<(u64, std::collections::VecDeque<(u64, arklight_live_protocol::MidiIn)>)>,
    /// port d'envoi de notre Art-Net (nos trames reçues en retour sont ignorées)
    artnet_out_port: AtomicU16,
}

impl Shared {
    pub fn new(bpm: f64) -> Self {
        Self {
            started: Instant::now(),
            programmer: Mutex::new(Vec::new()),
            console: Mutex::new(Vec::new()),
            macro_queue: Mutex::new(Vec::new()),
            transport: Mutex::new(Transport { clock: Clock::new(bpm), tap: TapTempo::default(), blackout: false, source: ClockSource::Internal }),
            dmx: Mutex::new(DmxState::default()),
            video: Mutex::new(VideoState::default()),
            midi: Mutex::new(MidiState::default()),
            link: Mutex::new(LinkState::default()),
            remote: Mutex::new(RemoteState::default()),
            live: Mutex::new(LiveRuntime::default()),
            show: Mutex::new(Arc::new(PreparedShow::empty())),
            quit: AtomicBool::new(false),
            test_pattern: AtomicBool::new(false),
            video_output: AtomicBool::new(true),
            test_card: AtomicBool::new(false),
            video_colors: Mutex::new(Arc::new(crate::video::colors::VideoColors::default())),
            audio: Mutex::new(AudioState::default()),
            audio_control: Mutex::new((false, None)),
            audio_levels: [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)],
            network: Mutex::new(NetworkState::default()),
            autopilot: Mutex::new(Default::default()),
            monitor_watchers: std::sync::atomic::AtomicUsize::new(0),
            monitor_frames: Mutex::new(Default::default()),
            preview: Mutex::new(None),
            preview_clock: Mutex::new(PreviewClock::default()),
            preview_live_ids: Mutex::new(PreviewIds::default()),
            preview_live: Mutex::new(None),
            audio_filter: std::sync::atomic::AtomicBool::new(true),
            osc_events: Mutex::new(Vec::new()),
            artnet_in: Mutex::new(Vec::new()),
            dmx_frames: Mutex::new(Vec::new()),
            midi_watchers: std::sync::atomic::AtomicUsize::new(0),
            midi_in: Mutex::new((0, std::collections::VecDeque::new())),
            artnet_out_port: AtomicU16::new(0),
        }
    }

    pub fn transport(&self) -> TransportSnapshot {
        let t = lock(&self.transport);
        TransportSnapshot { playing: t.clock.is_running(), bpm: t.clock.bpm(), beats: t.clock.beats(), blackout: t.blackout }
    }

    /// État live (copie, sans allocation).
    #[cfg(test)]
    pub fn live(&self) -> LiveSnapshot {
        lock(&self.live).snap
    }

    /// Show en cours et état live, lus ensemble pour les boucles temps réel : `install` bascule
    /// les deux sous le verrou de l'état live, ils correspondent donc toujours au même show
    /// (sinon une image ou une trame DMX pourrait montrer la timeline au lieu de la grille).
    /// Nouvel aperçu (commande `preview_live`) : il repart du début.
    pub fn set_preview_live(&self, scene: Option<String>, slot: Option<String>, pattern: Option<String>) {
        *lock(&self.preview_live_ids) = PreviewIds { scene, slot, pattern };
        self.resolve_preview(true);
    }

    /// Range l'aperçu sous une forme prête pour le rendu (rangs du show en cours) ; `restart` :
    /// il repart de maintenant, sinon il garde son départ (show modifié pendant l'aperçu).
    fn resolve_preview(&self, restart: bool) {
        use crate::live::{MAX_TRACKS, TrackMode};
        use arklight_live_protocol::show::TrackKind;
        let ids = lock(&self.preview_live_ids).clone();
        if ids.scene.is_none() && ids.slot.is_none() && ids.pattern.is_none() {
            *lock(&self.preview_live) = None;
            return;
        }
        let show = self.prepared();
        let (start, since) = match *lock(&self.preview_live) {
            Some(p) if !restart => (p.start, p.since),
            _ => (self.transport().beats, Instant::now()),
        };
        let mut tracks = [None; MAX_TRACKS];
        let scene = ids.scene.as_deref().and_then(|id| show.show.scenes.iter().find(|s| s.id == id));
        let slot = ids.slot.as_deref().and_then(|id| show.show.live.iter().position(|s| s.id == id));
        for (i, t) in show.show.tracks.iter().enumerate().take(MAX_TRACKS) {
            if t.kind == TrackKind::Audio {
                continue;
            }
            let rank = if let Some(scene) = scene {
                show.show.live.iter().position(|s| s.scene == scene.id && s.track == t.id)
            } else if let Some(j) = slot {
                // une case seule : sa piste la joue, les autres se taisent
                (show.show.live[j].track == t.id).then_some(j)
            } else {
                // un pattern seul : les pistes jouent ce qu'elles jouent
                continue;
            };
            tracks[i] = Some(match rank.and_then(|j| u16::try_from(j).ok()) {
                Some(slot) => TrackMode::Slot { slot, start },
                None => TrackMode::Stopped,
            });
        }
        // pattern demandé, sinon celui que lance la scène
        let pattern = ids.pattern.clone().or_else(|| scene.and_then(|s| s.pattern.clone()));
        let seq = pattern.map(|id| {
            if id.is_empty() {
                None
            } else {
                show.show.patterns.iter().position(|p| p.id == id && p.is_sequencer()).and_then(|i| u16::try_from(i).ok())
            }
        });
        *lock(&self.preview_live) = Some(PreviewLive { rev: show.rev, tracks, seq, start, since });
    }

    /// Aperçu à rendre maintenant : son temps et l'état live qu'il joue (`None` : pas d'aperçu,
    /// ou pas encore rangé pour ce show).
    pub fn preview_live_now(&self, show: &PreparedShow, live: &LiveSnapshot) -> Option<(f64, LiveSnapshot)> {
        let p = (*lock(&self.preview_live))?;
        if p.rev != show.rev || live.rev != show.rev {
            return None;
        }
        let t = self.transport();
        let beats = if t.playing { t.beats } else { p.start + p.since.elapsed().as_secs_f64() * t.bpm / 60.0 };
        Some((beats, p.snapshot(live)))
    }

    pub fn show_and_live(&self) -> (Arc<PreparedShow>, LiveSnapshot) {
        let live = lock(&self.live);
        let show = lock(&self.show).clone();
        (show, live.snap)
    }

    pub fn set_audio_levels(&self, l: crate::audio::Levels) {
        for (slot, v) in self.audio_levels.iter().zip([l.level, l.bass, l.mid, l.high, l.kick, if l.crowd { 1.0 } else { 0.0 }]) {
            slot.store(v.to_bits(), Ordering::Relaxed);
        }
    }

    /// Niveaux de l'entrée audio (sans verrou).
    pub fn audio_levels(&self) -> crate::audio::Levels {
        let v = |i: usize| f64::from_bits(self.audio_levels[i].load(Ordering::Relaxed));
        crate::audio::Levels { level: v(0), bass: v(1), mid: v(2), high: v(3), kick: v(4), crowd: v(5) > 0.5 }
    }

    pub fn store_artnet_in(&self, universe: u16, data: [u8; 512]) {
        let mut v = lock(&self.artnet_in);
        let now = std::time::Instant::now();
        match v.iter_mut().find(|(u, _, _)| *u == universe) {
            Some(e) => {
                e.1 = data;
                e.2 = now;
            }
            None => v.push((universe, data, now)),
        }
    }

    /// Garde une copie des trames envoyées (sans attendre : si un client lit en ce moment,
    /// cette image est sautée). Pas d'allocation tant que le nombre d'univers ne change pas.
    /// Note ou CC reçu, gardé pour les clients qui suivent le MIDI (les 256 derniers).
    pub fn push_midi(&self, device: &str, data: &[u8]) {
        if self.midi_watchers.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            return;
        }
        let mut m = lock(&self.midi_in);
        m.0 += 1;
        let seq = m.0;
        m.1.push_back((seq, arklight_live_protocol::MidiIn { device: device.to_owned(), data: data.to_vec() }));
        while m.1.len() > 256 {
            m.1.pop_front();
        }
    }

    /// Notes et CC reçus après le n° `after` ; renvoie aussi le dernier n°.
    pub fn midi_since(&self, after: u64) -> (Vec<arklight_live_protocol::MidiIn>, u64) {
        let m = lock(&self.midi_in);
        (m.1.iter().filter(|(s, _)| *s > after).map(|(_, x)| x.clone()).collect(), m.0)
    }

    pub fn store_dmx_frames(&self, universes: &[(u16, [u8; 512])]) {
        let Ok(mut v) = self.dmx_frames.try_lock() else { return };
        if v.len() != universes.len() {
            v.clear();
            v.extend_from_slice(universes);
        } else {
            v.copy_from_slice(universes);
        }
    }

    /// Trames DMX envoyées, pour le protocole (univers, octets en hexadécimal).
    pub fn dmx_frames(&self) -> Vec<arklight_live_protocol::DmxFrame> {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        lock(&self.dmx_frames)
            .iter()
            .map(|(u, data)| {
                let mut s = String::with_capacity(1024);
                for b in data {
                    s.push(HEX[(b >> 4) as usize] as char);
                    s.push(HEX[(b & 15) as usize] as char);
                }
                arklight_live_protocol::DmxFrame { universe: *u, data: s }
            })
            .collect()
    }

    /// Fusionne (HTP) les univers reçus depuis moins de 2 s dans `universes`.
    pub fn merge_artnet_in(&self, universes: &mut [(u16, [u8; 512])]) {
        let v = lock(&self.artnet_in);
        for (u, data, at) in v.iter() {
            if at.elapsed() > std::time::Duration::from_secs(2) {
                continue;
            }
            if let Some((_, out)) = universes.iter_mut().find(|(x, _)| x == u) {
                for (o, i) in out.iter_mut().zip(data.iter()) {
                    *o = (*o).max(*i);
                }
            }
        }
    }

    pub fn artnet_out_port(&self) -> u16 {
        self.artnet_out_port.load(Ordering::Relaxed)
    }

    pub fn set_artnet_out_port(&self, port: u16) {
        self.artnet_out_port.store(port, Ordering::Relaxed);
    }

    /// Couleurs de la vidéo (copie du pointeur).
    pub fn video_colors(&self) -> Arc<crate::video::colors::VideoColors> {
        lock(&self.video_colors).clone()
    }

    pub fn set_video_colors(&self, colors: crate::video::colors::VideoColors) {
        *lock(&self.video_colors) = Arc::new(colors);
    }

    /// Show en cours (copie du pointeur : le verrou n'est tenu qu'un instant).
    pub fn prepared(&self) -> Arc<PreparedShow> {
        lock(&self.show).clone()
    }

    /// Bascule sur un show préparé. Le tempo du show s'applique seulement à l'arrêt : en
    /// lecture, on garde le tempo du moment (tap, recalage).
    pub fn install(&self, prepared: PreparedShow) {
        let bpm = prepared.show.bpm;
        let rev = prepared.rev;
        let new = Arc::new(prepared);
        // l'état live suit le nouveau show (rangs des pistes et des cases)
        {
            let mut live = lock(&self.live);
            let old = lock(&self.show).clone();
            live.remap(&old.show, &new.show, rev);
            *lock(&self.show) = new;
        }
        // l'aperçu en cours suit le nouveau show (rangs des pistes et des cases)
        self.resolve_preview(false);
        let mut t = lock(&self.transport);
        if !t.clock.is_running() {
            t.clock.set_bpm(bpm);
        }
    }

    /// Modifie le show en cours : copie, modification, préparation (hors boucles temps réel),
    /// bascule. Erreurs : l'ancien show continue.
    pub fn edit_show(&self, change: impl FnOnce(&mut arklight_live_protocol::Show)) -> Result<(), Vec<String>> {
        let previous = self.prepared();
        let mut show = previous.show.clone();
        change(&mut show);
        let (prepared, _warnings) = crate::show::prepare(show, previous.rev + 1, previous.base.as_deref(), Some(&previous))?;
        self.install(prepared);
        Ok(())
    }

    /// Numéro du prochain show.
    pub fn next_rev(&self) -> u64 {
        lock(&self.show).rev + 1
    }

    pub fn request_quit(&self) {
        self.quit.store(true, Ordering::SeqCst);
    }

    pub fn quitting(&self) -> bool {
        self.quit.load(Ordering::SeqCst)
    }

    /// État complet pour les clients.
    pub fn state(&self) -> EngineState {
        let t = self.transport();
        let pos = crate::clock::position_of(t.beats);
        let show = self.prepared();
        let source = lock(&self.transport).source;
        let live = {
            let mut l = lock(&self.live);
            l.commit(t.beats);
            LiveState {
                quantize: show.show.quantize,
                masters: l.snap.masters,
                tracks: l.view(&show.show),
                recording: l.recording.is_some(),
                record_start: l.recording.as_ref().map(|r| r.start).unwrap_or(0.0),
                sequencer: l.snap.seq.current.and_then(|i| show.show.patterns.get(usize::from(i))).map(|p| p.id.clone()),
                sequencer_next: l.snap.seq.next.map(|(p, _)| p.and_then(|i| show.show.patterns.get(usize::from(i))).map(|p| p.id.clone()).unwrap_or_default()),
            }
        };
        EngineState {
            live,
            link: lock(&self.link).clone(),
            remote: lock(&self.remote).clone(),
            palette: self.video_colors().palette.to_vec(),
            audio: lock(&self.audio).clone(),
            network: lock(&self.network).clone(),
            autopilot: lock(&self.autopilot).clone(),
            clock_source: source,
            midi: lock(&self.midi).clone(),
            playing: t.playing,
            bpm: t.bpm,
            beats: t.beats,
            bar: pos.bar,
            beat: pos.beat,
            step: pos.step,
            blackout: t.blackout,
            show_name: show.show.name.clone(),
            show_rev: show.rev,
            uptime: self.started.elapsed().as_secs_f64(),
            dmx: lock(&self.dmx).clone(),
            video: lock(&self.video).clone(),
        }
    }
}

/// Ce que joue l'aperçu, par identifiants (commande `preview_live`).
#[derive(Debug, Clone, Default)]
struct PreviewIds {
    scene: Option<String>,
    slot: Option<String>,
    pattern: Option<String>,
}

/// Aperçu rangé pour le rendu : mode imposé à chaque piste (`None` : elle joue comme sur la
/// sortie), pattern imposé au séquenceur, départ (temps et instant).
#[derive(Debug, Clone, Copy)]
pub struct PreviewLive {
    pub rev: u64,
    pub tracks: [Option<crate::live::TrackMode>; crate::live::MAX_TRACKS],
    pub seq: Option<Option<u16>>,
    pub start: f64,
    pub since: Instant,
}

impl PreviewLive {
    /// État live de la sortie, avec ce que l'aperçu impose (sans bascule en attente).
    pub fn snapshot(&self, live: &LiveSnapshot) -> LiveSnapshot {
        let mut s = *live;
        for (t, mode) in s.tracks.iter_mut().zip(self.tracks) {
            if let Some(mode) = mode {
                *t = crate::live::TrackLive { mode, next: None, prev: None, level: t.level };
            }
        }
        if let Some(current) = self.seq {
            s.seq = crate::live::SeqLive { current, next: None, prev: None };
        }
        s
    }
}

/// Horloge de l'aperçu : calé sur la timeline (par défaut), ou lecture propre (lecture / pause),
/// à la vitesse d'origine du média.
#[derive(Debug, Clone, Copy, Default)]
pub struct PreviewClock {
    /// lecture propre : `Some(true)` en lecture, `Some(false)` en pause ; `None` : la timeline
    pub own: Option<bool>,
    /// secondes déjà jouées (en pause : la position)
    pub held: f64,
    pub since: Option<std::time::Instant>,
}

impl PreviewClock {
    /// Position (en temps du clip) où lire l'aperçu, d'après les temps de la timeline `beats`.
    pub fn beats(&self, timeline_beats: f64, clip_bpm: f64) -> f64 {
        match self.own {
            None => timeline_beats,
            Some(_) => self.seconds() * clip_bpm / 60.0,
        }
    }

    pub fn seconds(&self) -> f64 {
        self.held + if self.own == Some(true) { self.since.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0) } else { 0.0 }
    }

    /// Lecture, pause, ou retour au calage sur la timeline.
    pub fn set(&mut self, playing: Option<bool>) {
        let pos = self.seconds();
        match playing {
            None => *self = PreviewClock::default(),
            Some(p) => {
                self.held = if self.own.is_some() { pos } else { 0.0 };
                self.own = Some(p);
                self.since = p.then(std::time::Instant::now);
            }
        }
    }
}

#[cfg(test)]
mod preview_live_tests {
    use super::Shared;
    use crate::live::TrackMode;
    use arklight_live_protocol::show::{ClipContent, CueEffect, LightCue, LiveSlot, Show};

    /// Retour du 14/12 : une scène jouée dans l'aperçu ne change rien à la sortie.
    #[test]
    fn preview_plays_a_scene_without_touching_the_output() {
        let mut show = Show::empty("t");
        show.add_starters();
        let (v1, l1) = (show.tracks[3].id.clone(), show.tracks.iter().find(|t| t.kind == arklight_live_protocol::show::TrackKind::Light).map(|t| t.id.clone()).unwrap());
        let scene = show.scenes[1].id.clone();
        show.live.push(LiveSlot { id: "c1".into(), track: l1.clone(), scene: scene.clone(), content: ClipContent::Light(LightCue { name: "q".into(), fixtures: vec![], color: [1.0; 3], intensity: 1.0, effect: CueEffect::Static, fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: Default::default(), channels: Vec::new(), groups: Vec::new() }) });
        let shared = Shared::new(120.0);
        let (prepared, _) = crate::show::prepare(show, 1, None, None).unwrap();
        shared.install(prepared);
        let (show, live) = shared.show_and_live();
        assert!(shared.preview_live_now(&show, &live).is_none(), "pas d'aperçu au départ");
        shared.set_preview_live(Some(scene), None, None);
        let (_, snap) = shared.preview_live_now(&show, &live).expect("aperçu");
        let rank = |id: &str| show.show.tracks.iter().position(|t| t.id == id).unwrap();
        assert!(matches!(snap.tracks[rank(&l1)].mode, TrackMode::Slot { slot: 0, .. }), "la piste qui a une case dans la scène la joue");
        assert_eq!(snap.tracks[rank(&v1)].mode, TrackMode::Stopped, "les autres se taisent, comme au lancement de la scène");
        let (_, out) = shared.show_and_live();
        assert_eq!(out.tracks[rank(&l1)].mode, TrackMode::Timeline, "la sortie n'a pas bougé");
        // une case seule
        shared.set_preview_live(None, Some("c1".into()), None);
        let (_, snap) = shared.preview_live_now(&show, &live).unwrap();
        assert!(matches!(snap.tracks[rank(&l1)].mode, TrackMode::Slot { .. }));
        // le show change pendant l'aperçu : il suit
        shared.edit_show(|s| s.name = "u".into()).unwrap();
        let (show, live) = shared.show_and_live();
        assert!(shared.preview_live_now(&show, &live).is_some(), "aperçu gardé après une modification du show");
        shared.set_preview_live(None, None, None);
        assert!(shared.preview_live_now(&show, &live).is_none(), "fin de l'aperçu");
    }
}

#[cfg(test)]
mod preview_clock_tests {
    use super::PreviewClock;

    #[test]
    fn own_playback_starts_at_zero_and_pauses() {
        let mut c = PreviewClock::default();
        assert_eq!(c.beats(12.0, 120.0), 12.0, "calé sur la timeline par défaut");
        c.set(Some(false));
        assert_eq!(c.beats(12.0, 120.0), 0.0, "lecture propre : du début");
        c.set(Some(true));
        std::thread::sleep(std::time::Duration::from_millis(60));
        c.set(Some(false));
        let paused = c.beats(0.0, 120.0);
        assert!(paused > 0.05 && paused < 0.5, "a avancé puis s'est arrêté : {paused}");
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert_eq!(c.beats(0.0, 120.0), paused, "en pause, la position ne bouge plus");
        c.set(None);
        assert_eq!(c.beats(7.0, 120.0), 7.0);
    }

    /// Notes et CC gardés seulement quand un client les suit, et rendus une seule fois.
    #[test]
    fn midi_relayed_to_watchers() {
        use std::sync::atomic::Ordering;
        let s = super::Shared::new(120.0);
        s.push_midi("a", &[0x90, 60, 100]);
        assert_eq!(s.midi_since(0).0.len(), 0, "personne ne suit : rien de gardé");
        s.midi_watchers.fetch_add(1, Ordering::Relaxed);
        let (_, start) = s.midi_since(u64::MAX);
        s.push_midi("a", &[0x90, 60, 100]);
        s.push_midi("a", &[0xB0, 7, 64]);
        let (got, last) = s.midi_since(start);
        assert_eq!(got.len(), 2);
        assert_eq!(got[1].data, vec![0xB0, 7, 64]);
        assert!(s.midi_since(last).0.is_empty());
        for _ in 0..300 {
            s.push_midi("a", &[0xB0, 7, 1]);
        }
        assert_eq!(s.midi_since(0).0.len(), 256, "les 256 derniers seulement");
    }
}
