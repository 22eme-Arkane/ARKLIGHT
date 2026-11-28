//! État partagé entre les fils d'exécution du moteur (horloge, DMX, vidéo, commandes).
//!
//! Les verrous sont tenus le moins longtemps possible (une copie, une écriture). Un verrou
//! « empoisonné » (un fil a planté en le tenant) est repris tel quel : le show continue.

use crate::clock::{Clock, TapTempo};
use crate::show::PreparedShow;
use arklight_live_protocol::{ClockSource, DmxState, EngineState, MidiState, VideoState};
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
    /// le tempo suit la MIDI clock reçue
    pub midi_clock: bool,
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
    /// show en cours : les boucles temps réel en prennent une copie (Arc) à chaque tour
    show: Mutex<Arc<PreparedShow>>,
    quit: AtomicBool,
}

impl Shared {
    pub fn new(bpm: f64) -> Self {
        Self {
            started: Instant::now(),
            transport: Mutex::new(Transport { clock: Clock::new(bpm), tap: TapTempo::default(), blackout: false, midi_clock: false }),
            dmx: Mutex::new(DmxState::default()),
            video: Mutex::new(VideoState::default()),
            midi: Mutex::new(MidiState::default()),
            show: Mutex::new(Arc::new(PreparedShow::empty())),
            quit: AtomicBool::new(false),
        }
    }

    pub fn transport(&self) -> TransportSnapshot {
        let t = lock(&self.transport);
        TransportSnapshot { playing: t.clock.is_running(), bpm: t.clock.bpm(), beats: t.clock.beats(), blackout: t.blackout }
    }

    /// Show en cours (copie du pointeur : le verrou n'est tenu qu'un instant).
    pub fn prepared(&self) -> Arc<PreparedShow> {
        lock(&self.show).clone()
    }

    /// Bascule sur un show préparé. Le tempo du show s'applique seulement à l'arrêt : en
    /// lecture, on garde le tempo du moment (tap, recalage).
    pub fn install(&self, prepared: PreparedShow) {
        let bpm = prepared.show.bpm;
        *lock(&self.show) = Arc::new(prepared);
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
        let midi_clock = lock(&self.transport).midi_clock;
        EngineState {
            clock_source: if midi_clock { ClockSource::MidiClock } else { ClockSource::Internal },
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
