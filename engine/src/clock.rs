//! Horloge maître : convertit le temps écoulé en position musicale.
//!
//! Une seule horloge dans tout le moteur. Les autres sources de tempo
//! (tap tempo, MIDI clock, Ableton Link) viendront régler son BPM et sa phase.

use std::time::{Duration, Instant};

/// Nombre de temps par mesure (4/4 par défaut).
pub const BEATS_PER_BAR: u32 = 4;
/// Nombre de pas par temps (4 = double croche, soit 16 pas par mesure).
pub const STEPS_PER_BEAT: u32 = 4;

/// Position musicale, numérotée à partir de 1 comme dans un séquenceur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub bar: u32,
    pub beat: u32,
    pub step: u32,
}

pub struct Clock {
    bpm: f64,
    /// Instant de référence et nombre de temps déjà écoulés à cet instant.
    anchor: Option<Instant>,
    beats_at_anchor: f64,
}

impl Clock {
    pub fn new(bpm: f64) -> Self {
        Self { bpm: sanitize_bpm(bpm), anchor: None, beats_at_anchor: 0.0 }
    }

    pub fn start(&mut self) {
        if self.anchor.is_none() {
            self.anchor = Some(Instant::now());
        }
    }

    pub fn stop(&mut self) {
        self.beats_at_anchor = self.beats();
        self.anchor = None;
    }

    pub fn is_running(&self) -> bool {
        self.anchor.is_some()
    }

    /// Place la tête de lecture (en temps), sans changer lecture / pause.
    pub fn seek(&mut self, beats: f64) {
        self.beats_at_anchor = if beats.is_finite() { beats.max(0.0) } else { 0.0 };
        if self.anchor.is_some() {
            self.anchor = Some(Instant::now());
        }
    }

    /// Arrêt et retour au début.
    pub fn reset(&mut self) {
        self.anchor = None;
        self.beats_at_anchor = 0.0;
    }

    pub fn bpm(&self) -> f64 {
        self.bpm
    }

    /// Change le tempo sans saut de position.
    pub fn set_bpm(&mut self, bpm: f64) {
        self.beats_at_anchor = self.beats();
        if self.anchor.is_some() {
            self.anchor = Some(Instant::now());
        }
        self.bpm = sanitize_bpm(bpm);
    }

    /// Nombre total de temps écoulés (fractionnaire).
    pub fn beats(&self) -> f64 {
        match self.anchor {
            Some(t0) => self.beats_at_anchor + t0.elapsed().as_secs_f64() * self.bpm / 60.0,
            None => self.beats_at_anchor,
        }
    }
}

/// Position musicale d'un nombre de temps écoulés.
pub fn position_of(beats: f64) -> Position {
    let beats = if beats.is_finite() { beats } else { 0.0 };
    let total_steps = (beats * STEPS_PER_BEAT as f64).floor().max(0.0) as u64;
    let steps_per_bar = (BEATS_PER_BAR * STEPS_PER_BEAT) as u64;
    Position {
        bar: (total_steps / steps_per_bar) as u32 + 1,
        beat: ((total_steps % steps_per_bar) / STEPS_PER_BEAT as u64) as u32 + 1,
        step: (total_steps % STEPS_PER_BEAT as u64) as u32 + 1,
    }
}

/// Tap tempo : moyenne des intervalles entre les derniers appuis.
pub struct TapTempo {
    taps: [Option<Instant>; 8],
    count: usize,
}

/// Au-delà de ce silence, on recommence une nouvelle série d'appuis.
const TAP_RESET: Duration = Duration::from_secs(2);

impl Default for TapTempo {
    fn default() -> Self {
        Self { taps: [None; 8], count: 0 }
    }
}

impl TapTempo {
    /// Enregistre un appui ; renvoie le tempo dès le deuxième appui.
    pub fn tap(&mut self, now: Instant) -> Option<f64> {
        let last = if self.count > 0 { self.taps[(self.count - 1) % self.taps.len()] } else { None };
        if last.is_none_or(|t| now.saturating_duration_since(t) > TAP_RESET) {
            self.count = 0;
        }
        self.taps[self.count % self.taps.len()] = Some(now);
        self.count += 1;
        let n = self.count.min(self.taps.len());
        if n < 2 {
            return None;
        }
        let first = self.taps[(self.count - n) % self.taps.len()]?;
        let span = now.saturating_duration_since(first).as_secs_f64();
        if span <= 0.0 {
            return None;
        }
        Some(sanitize_bpm(60.0 * (n - 1) as f64 / span))
    }
}

/// Garde le BPM dans une plage jouable : une valeur absurde ne doit jamais
/// faire planter ni figer le moteur.
fn sanitize_bpm(bpm: f64) -> f64 {
    if bpm.is_finite() { bpm.clamp(20.0, 300.0) } else { 120.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_at_one() {
        let c = Clock::new(120.0);
        assert_eq!(position_of(c.beats()), Position { bar: 1, beat: 1, step: 1 });
    }

    #[test]
    fn rejects_bad_bpm() {
        assert_eq!(Clock::new(f64::NAN).bpm(), 120.0);
        assert_eq!(Clock::new(5000.0).bpm(), 300.0);
    }

    #[test]
    fn position_counts_bars() {
        // 4 temps × 4 pas : le temps 5,5 est la mesure 2, temps 2, pas 3
        assert_eq!(position_of(5.5), Position { bar: 2, beat: 2, step: 3 });
        assert_eq!(position_of(f64::NAN), Position { bar: 1, beat: 1, step: 1 });
    }

    #[test]
    fn tap_tempo_averages() {
        let mut t = TapTempo::default();
        let t0 = Instant::now();
        assert_eq!(t.tap(t0), None);
        let bpm = t.tap(t0 + Duration::from_millis(500)).unwrap_or(0.0);
        assert!((bpm - 120.0).abs() < 0.01);
        let bpm = t.tap(t0 + Duration::from_millis(1000)).unwrap_or(0.0);
        assert!((bpm - 120.0).abs() < 0.01);
        // long silence : nouvelle série
        assert_eq!(t.tap(t0 + Duration::from_secs(10)), None);
    }

    #[test]
    fn reset_goes_to_start() {
        let mut c = Clock::new(120.0);
        c.start();
        c.reset();
        assert!(!c.is_running());
        assert_eq!(c.beats(), 0.0);
    }

    #[test]
    fn bpm_change_keeps_position() {
        let mut c = Clock::new(120.0);
        let before = c.beats();
        c.set_bpm(90.0);
        assert_eq!(c.beats(), before);
    }
}
