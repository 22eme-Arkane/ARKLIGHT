//! Entrée MIDI : l'horloge maître suit la MIDI clock d'une table de mixage ou d'un logiciel DJ.
//!
//! La MIDI clock envoie 24 impulsions par temps (0xF8), plus Start (0xFA), Continue (0xFB),
//! Stop (0xFC) et la position (Song Position Pointer, 0xF2). Le tempo est estimé sur les
//! dernières impulsions (régression linéaire : l'irrégularité d'arrivée des messages se
//! moyenne), et l'horloge maître est recalée à chaque temps. Si la MIDI clock s'arrête,
//! l'horloge continue au dernier tempo : rien ne s'arrête en show.
//!
//! Les entrées MIDI viennent d'ARKLIGHT (`arklight-midi`, WinMM). Les messages arrivent sur le
//! fil de WinMM, qui réveille ce fil ; l'heure d'arrivée est notée aussitôt.

use crate::shared::{Shared, lock};
use arklight_live_protocol::show::{MidiMapping, MidiSource};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

const TICKS_PER_BEAT: u64 = 24;
/// Impulsions prises en compte pour le tempo (2 temps).
const WINDOW: usize = 48;
/// Sans impulsion depuis ce délai, la MIDI clock est considérée perdue.
const LOST_AFTER: Duration = Duration::from_millis(600);

/// Suivi de la MIDI clock (sans entrée réelle : testable).
#[derive(Default)]
pub struct ClockFollower {
    /// impulsions depuis Start (ou depuis la position reçue)
    ticks: u64,
    times: VecDeque<Instant>,
    pub bpm: Option<f64>,
    pub last_tick: Option<Instant>,
}

/// Ce que l'horloge maître doit faire après un message.
#[derive(Debug, Clone, PartialEq)]
pub enum Follow {
    Nothing,
    /// nouveau temps : se placer à `beat` au tempo `bpm`
    Beat { beat: f64, bpm: f64 },
    /// lecture depuis `beat`
    Start { beat: f64 },
    Continue,
    Stop,
}

impl ClockFollower {
    pub fn message(&mut self, data: &[u8], at: Instant) -> Follow {
        match data.first() {
            Some(0xf8) => self.tick(at),
            Some(0xfa) => {
                self.ticks = 0;
                self.times.clear();
                Follow::Start { beat: 0.0 }
            }
            Some(0xfb) => Follow::Continue,
            Some(0xfc) => Follow::Stop,
            Some(0xf2) if data.len() >= 3 => {
                // position en doubles croches (6 impulsions chacune)
                let sixteenths = (data[1] as u64 & 0x7f) | ((data[2] as u64 & 0x7f) << 7);
                self.ticks = sixteenths * 6;
                self.times.clear();
                Follow::Nothing
            }
            _ => Follow::Nothing,
        }
    }

    fn tick(&mut self, at: Instant) -> Follow {
        self.ticks += 1;
        self.last_tick = Some(at);
        self.times.push_back(at);
        while self.times.len() > WINDOW {
            self.times.pop_front();
        }
        if let Some(bpm) = estimate(&self.times) {
            self.bpm = Some(bpm);
        }
        match (self.ticks % TICKS_PER_BEAT, self.bpm) {
            (0, Some(bpm)) => Follow::Beat { beat: (self.ticks / TICKS_PER_BEAT) as f64, bpm },
            _ => Follow::Nothing,
        }
    }

    pub fn lost(&self, now: Instant) -> bool {
        self.last_tick.is_none_or(|t| now.duration_since(t) > LOST_AFTER)
    }
}

/// Tempo par régression linéaire des heures d'arrivée (au moins 12 impulsions).
fn estimate(times: &VecDeque<Instant>) -> Option<f64> {
    let n = times.len();
    if n < 12 {
        return None;
    }
    let t0 = times[0];
    let xs: Vec<f64> = (0..n).map(|i| i as f64).collect();
    let ys: Vec<f64> = times.iter().map(|t| t.duration_since(t0).as_secs_f64()).collect();
    let mx = xs.iter().sum::<f64>() / n as f64;
    let my = ys.iter().sum::<f64>() / n as f64;
    let sxy: f64 = xs.iter().zip(&ys).map(|(x, y)| (x - mx) * (y - my)).sum();
    let sxx: f64 = xs.iter().map(|x| (x - mx) * (x - mx)).sum();
    let seconds_per_tick = sxy / sxx;
    if !(seconds_per_tick.is_finite() && seconds_per_tick > 0.0) {
        return None;
    }
    let bpm = 60.0 / (seconds_per_tick * TICKS_PER_BEAT as f64);
    (20.0..=300.0).contains(&bpm).then_some((bpm * 100.0).round() / 100.0)
}

/// MIDI timecode (MTC) en quarts d'image (messages F1) : huit morceaux donnent heures, minutes,
/// secondes, images et cadence ; la position est connue à chaque série complète (toutes les deux
/// images). Rien reçu depuis `MTC_LOST` : la régie son est arrêtée.
#[derive(Debug, Default)]
pub struct MtcFollower {
    pieces: [u8; 8],
    seen: u8,
    last: Option<Instant>,
    /// dernière position reçue (secondes) et cadence
    pub position: Option<f64>,
    pub fps: f64,
}

const MTC_LOST: Duration = Duration::from_millis(300);

impl MtcFollower {
    /// Un message : position en secondes quand une série de huit quarts d'image est complète.
    pub fn message(&mut self, data: &[u8], now: Instant) -> Option<f64> {
        let [0xf1, d, ..] = data else { return None };
        let (piece, value) = ((d >> 4) & 0x07, d & 0x0f);
        self.pieces[piece as usize] = value;
        self.seen |= 1 << piece;
        self.last = Some(now);
        if piece != 7 || self.seen != 0xff {
            return None;
        }
        self.seen = 0;
        let p = self.pieces;
        let frames = (p[0] | (p[1] << 4)) as f64;
        let secs = (p[2] | (p[3] << 4)) as f64;
        let mins = (p[4] | (p[5] << 4)) as f64;
        let hours = (p[6] | ((p[7] & 0x01) << 4)) as f64;
        self.fps = match (p[7] >> 1) & 0x03 {
            0 => 24.0,
            1 => 25.0,
            2 => 29.97,
            _ => 30.0,
        };
        // la série a pris deux images à arriver : la position est en avance d'autant
        let t = hours * 3600.0 + mins * 60.0 + secs + (frames + 2.0) / self.fps;
        self.position = Some(t);
        Some(t)
    }

    pub fn lost(&self, now: Instant) -> bool {
        self.last.is_none_or(|l| now.duration_since(l) > MTC_LOST)
    }

    /// « hh:mm:ss:ff » de la dernière position.
    pub fn text(&self) -> String {
        match self.position {
            Some(t) if self.fps > 0.0 => {
                let total = t.max(0.0);
                let f = ((total.fract()) * self.fps).floor() as u64;
                let s = total.floor() as u64;
                format!("{:02}:{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60, f)
            }
            _ => String::new(),
        }
    }
}

/// Fil MIDI : ouvre les entrées et, si la source d'horloge est la MIDI clock, la suit.
pub fn run(shared: &Arc<Shared>) {
    let (wake_tx, wake_rx) = sync_channel::<()>(1);
    let mut inputs = arklight_midi::MidiInputs::new();
    inputs.set_notify(move || {
        let _ = wake_tx.try_send(());
    });
    let devices = inputs.start();
    let names: Vec<String> = devices.iter().map(|d| d.name.clone()).collect();
    println!("[midi] entrées : {}", if names.is_empty() { "aucune".to_string() } else { names.join(", ") });
    lock(&shared.midi).devices = names;

    let mut follower = ClockFollower::default();
    let mut mtc = MtcFollower::default();
    // dernier état (appuyé ou non) de chaque note et CC, pour n'agir qu'au front
    let mut buttons: std::collections::HashMap<MidiSource, bool> = std::collections::HashMap::new();
    let mut last_refresh = Instant::now();
    let mut was_lost = true;
    while !shared.quitting() {
        match wake_rx.recv_timeout(Duration::from_millis(200)) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_millis(200)),
        }
        let now = Instant::now();
        let source = lock(&shared.transport).source;
        let following = source == arklight_live_protocol::ClockSource::MidiClock;
        let timecode = source == arklight_live_protocol::ClockSource::Timecode;
        for msg in inputs.poll() {
            // notes et CC : apprentissage (MIDI learn) ou commandes apprises
            if let Some((source, value)) = MidiSource::read(&msg.data) {
                let learning = lock(&shared.midi).learning.clone();
                if let Some(action) = learning {
                    if MidiSource::learned(&msg.data).is_some() {
                        lock(&shared.midi).learning = None;
                        let a = action.clone();
                        let learned = shared.edit_show(|show| {
                            show.midi_map.retain(|m| m.source != source && m.action != a);
                            show.midi_map.push(MidiMapping { source, action: a });
                        });
                        match learned {
                            Ok(()) => println!("[midi] {} → {}", source.label(), action.key()),
                            Err(e) => eprintln!("[midi] apprentissage refusé : {}", e.join(" ; ")),
                        }
                        // ce message ne déclenche rien de plus (pas d'ancien bouton appris)
                        buttons.insert(source, value >= 0.5);
                    }
                    continue;
                }
                // relayé à l'interface (contrôleur d'ARKLIGHT du simulateur)
                shared.push_midi(&msg.device, &msg.data);
                // front d'un bouton : une note jouée / relâchée, un CC qui passe la moitié
                let now_on = value >= 0.5;
                let edge = (buttons.insert(source, now_on) != Some(now_on)).then_some(now_on);
                let show = shared.prepared();
                for m in show.show.midi_map.iter().filter(|m| m.source == source) {
                    crate::actions::control(shared, &m.action, value, edge);
                }
                continue;
            }
            // MIDI timecode : la timeline suit la position de la régie (au tempo du show) ; un écart
            // de plus d'une image est rattrapé, sinon l'horloge interne continue (pas d'à-coups)
            if let Some(secs) = mtc.message(&msg.data, now) {
                if timecode {
                    let mut t = lock(&shared.transport);
                    let beat = secs * t.clock.bpm() / 60.0;
                    let frame_beats = t.clock.bpm() / 60.0 / mtc.fps.max(1.0);
                    if (t.clock.beats() - beat).abs() > frame_beats {
                        t.clock.seek(beat);
                    }
                    if !t.clock.is_running() {
                        t.clock.start();
                    }
                }
                continue;
            }
            let follow = follower.message(&msg.data, now);
            if !following {
                continue;
            }
            let mut t = lock(&shared.transport);
            match follow {
                Follow::Beat { beat, bpm } => {
                    t.clock.set_bpm(bpm);
                    t.clock.seek(beat);
                }
                Follow::Start { beat } => {
                    t.clock.seek(beat);
                    t.clock.start();
                }
                Follow::Continue => t.clock.start(),
                Follow::Stop => t.clock.stop(),
                Follow::Nothing => {}
            }
        }
        // timecode arrêté (régie en pause) : la timeline s'arrête sur place
        if timecode && mtc.lost(now) && mtc.position.is_some() {
            let mut t = lock(&shared.transport);
            if t.clock.is_running() {
                t.clock.stop();
            }
        }
        lock(&shared.midi).timecode = if mtc.lost(now) { String::new() } else { mtc.text() };
        let lost = follower.lost(now);
        if lost != was_lost {
            was_lost = lost;
            println!("[midi] MIDI clock {}", if lost { "absente (dernier tempo conservé)" } else { "reçue" });
        }
        {
            let mut st = lock(&shared.midi);
            st.clock_present = !lost;
            st.clock_bpm = follower.bpm.unwrap_or(0.0);
        }
        // branchements : WinMM ne les signale pas, on relit la liste de temps en temps
        if now.duration_since(last_refresh) > Duration::from_secs(3) {
            last_refresh = now;
            if inputs.refresh() {
                let names: Vec<String> = inputs.devices().iter().map(|d| d.name.clone()).collect();
                println!("[midi] entrées : {}", names.join(", "));
                lock(&shared.midi).devices = names;
            }
        }
    }
    inputs.stop();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MTC à 25 i/s : 01:02:03:10 en huit quarts d'image.
    #[test]
    fn midi_timecode_quarter_frames() {
        let mut m = MtcFollower::default();
        let now = Instant::now();
        let (h, mi, se, fr) = (1u8, 2u8, 3u8, 10u8);
        let rate = 1u8; // 25 i/s
        let pieces = [fr & 0x0f, fr >> 4, se & 0x0f, se >> 4, mi & 0x0f, mi >> 4, h & 0x0f, (h >> 4) | (rate << 1)];
        let mut got = None;
        for (i, v) in pieces.iter().enumerate() {
            got = m.message(&[0xf1, ((i as u8) << 4) | v], now);
        }
        let t = got.expect("position après huit morceaux");
        assert!((t - (3723.0 + 12.0 / 25.0)).abs() < 1e-9, "{t}");
        assert_eq!(m.fps, 25.0);
        assert_eq!(m.text(), "01:02:03:12");
        assert!(!m.lost(now) && m.lost(now + Duration::from_secs(1)));
        assert_eq!(m.message(&[0xf8], now), None, "pas du timecode");
    }

    fn feed(f: &mut ClockFollower, t0: Instant, bpm: f64, ticks: u64, jitter_ms: f64) -> Vec<Follow> {
        let dt = 60.0 / bpm / TICKS_PER_BEAT as f64;
        (0..ticks)
            .map(|i| {
                // irrégularité d'arrivée alternée (±jitter)
                let j = if i % 2 == 0 { jitter_ms } else { -jitter_ms } / 1000.0;
                f.message(&[0xf8], t0 + Duration::from_secs_f64((i as f64 * dt + j).max(0.0)))
            })
            .collect()
    }

    #[test]
    fn follows_tempo_and_beats() {
        let mut f = ClockFollower::default();
        let t0 = Instant::now();
        assert_eq!(f.message(&[0xfa], t0), Follow::Start { beat: 0.0 });
        let out = feed(&mut f, t0, 128.0, 96, 1.5);
        let beats: Vec<&Follow> = out.iter().filter(|x| matches!(x, Follow::Beat { .. })).collect();
        assert_eq!(beats.len(), 4, "un recalage par temps");
        match beats.last() {
            Some(Follow::Beat { beat, bpm }) => {
                assert_eq!(*beat, 4.0);
                assert!((bpm - 128.0).abs() < 0.2, "tempo estimé {bpm}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn transport_and_position() {
        let mut f = ClockFollower::default();
        let t0 = Instant::now();
        assert_eq!(f.message(&[0xfc], t0), Follow::Stop);
        assert_eq!(f.message(&[0xfb], t0), Follow::Continue);
        // position : mesure 3 = 32 doubles croches → 8 temps
        assert_eq!(f.message(&[0xf2, 32, 0], t0), Follow::Nothing);
        let out = feed(&mut f, t0, 120.0, 24, 0.0);
        assert!(out.contains(&Follow::Beat { beat: 9.0, bpm: 120.0 }), "{out:?}");
        assert!(!f.lost(t0 + Duration::from_millis(500)));
        assert!(f.lost(t0 + Duration::from_secs(5)));
    }
}
