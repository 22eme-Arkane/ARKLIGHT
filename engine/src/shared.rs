//! État partagé entre les fils d'exécution du moteur (horloge, DMX, vidéo, commandes).
//!
//! Les verrous sont tenus le moins longtemps possible (une copie, une écriture). Un verrou
//! « empoisonné » (un fil a planté en le tenant) est repris tel quel : le show continue.

use crate::clock::{Clock, TapTempo};
use crate::live::{LiveRuntime, LiveSnapshot};
use crate::show::PreparedShow;
use arklight_live_protocol::{ClockSource, DmxState, EngineState, LinkState, LiveState, MidiState, RemoteState, VideoState};
use std::sync::atomic::{AtomicBool, Ordering};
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

pub struct Shared {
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
    /// mire de contrôle dans le canvas à la place des clips (essais du pixel mapping)
    pub test_card: AtomicBool,
    /// couleurs de la vidéo (image réduite du canvas, palette) pour la lumière
    video_colors: Mutex<Arc<crate::video::colors::VideoColors>>,
}

impl Shared {
    pub fn new(bpm: f64) -> Self {
        Self {
            started: Instant::now(),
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
            test_card: AtomicBool::new(false),
            video_colors: Mutex::new(Arc::new(crate::video::colors::VideoColors::default())),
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
    pub fn show_and_live(&self) -> (Arc<PreparedShow>, LiveSnapshot) {
        let live = lock(&self.live);
        let show = lock(&self.show).clone();
        (show, live.snap)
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
            }
        };
        EngineState {
            live,
            link: lock(&self.link).clone(),
            remote: lock(&self.remote).clone(),
            palette: self.video_colors().palette.to_vec(),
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
