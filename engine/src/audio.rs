//! Entrée audio (V5) : niveaux par bande (basses, médiums, aigus) pour la réactivité de la
//! lumière, et détection du tempo et des temps pour que l'horloge maître suive la musique
//! (source « audio »), sans tempo transmis par le DJ.
//!
//! L'analyse ([`Analyzer`]) ne dépend de rien : on lui donne des échantillons, elle rend les
//! niveaux et, deux fois par seconde, le tempo et l'instant du dernier temps. Elle est testée sur
//! des signaux synthétiques (grosse caisse, charleston, bruit). La captation passe par l'API
//! waveIn de Windows (`winmm`), dans son propre fil ; elle ne démarre que si on l'active
//! (`set_audio_input`).

use crate::shared::{Shared, lock};
use arklight_live_protocol::ClockSource;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const SAMPLE_RATE: u32 = 44_100;
/// Pas d'analyse : 512 échantillons (11,6 ms).
const HOP: usize = 512;
/// Mémoire de l'enveloppe d'attaques pour le tempo (≈ 6 s).
const HISTORY: usize = 520;
const MIN_BPM: f64 = 70.0;
const MAX_BPM: f64 = 180.0;

/// Résultat de l'analyse.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Levels {
    pub level: f64,
    pub bass: f64,
    pub mid: f64,
    pub high: f64,
    /// frappes (grosse caisse, attaques) : 1 à chaque frappe détectée, puis décroît (~0,15 s)
    pub kick: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tempo {
    pub bpm: f64,
    pub confidence: f64,
    /// dernier temps : nombre de pas d'analyse depuis le début du flux (fractionnaire)
    pub last_beat_hop: f64,
}

/// Analyse d'un flux audio mono.
pub struct Analyzer {
    sr: f64,
    lp_bass: f64,
    lp_mid: f64,
    a_bass: f64,
    a_mid: f64,
    acc: [f64; 4],
    n: usize,
    /// crêtes (gain automatique), par bande
    peaks: [f64; 4],
    pub levels: Levels,
    prev_onset_energy: f64,
    /// frappes : énergie des basses au pas précédent, moyenne de sa montée, pas de la dernière
    prev_bass_energy: f64,
    bass_flux_mean: f64,
    last_kick: u64,
    /// enveloppe d'attaques (un point par pas)
    onsets: VecDeque<f64>,
    /// pas d'analyse depuis le début
    pub hops: u64,
    recent_bpm: VecDeque<f64>,
    pub tempo: Option<Tempo>,
}

impl Analyzer {
    pub fn new(sample_rate: u32) -> Analyzer {
        let sr = sample_rate.max(8000) as f64;
        let coef = |fc: f64| 1.0 - (-std::f64::consts::TAU * fc / sr).exp();
        Analyzer {
            sr,
            lp_bass: 0.0,
            lp_mid: 0.0,
            a_bass: coef(150.0),
            a_mid: coef(2000.0),
            acc: [0.0; 4],
            n: 0,
            peaks: [1e-6; 4],
            levels: Levels::default(),
            prev_onset_energy: 0.0,
            prev_bass_energy: 0.0,
            bass_flux_mean: 0.0,
            last_kick: 0,
            onsets: VecDeque::with_capacity(HISTORY + 1),
            hops: 0,
            recent_bpm: VecDeque::with_capacity(8),
            tempo: None,
        }
    }

    /// Durée d'un pas d'analyse, en secondes.
    pub fn hop_seconds(&self) -> f64 {
        HOP as f64 / self.sr
    }

    /// Ajoute des échantillons (-1..1). Renvoie vrai quand un nouveau tempo a été estimé.
    pub fn feed(&mut self, samples: &[f32]) -> bool {
        let mut estimated = false;
        for &s in samples {
            let x = if s.is_finite() { s as f64 } else { 0.0 };
            self.lp_bass += self.a_bass * (x - self.lp_bass);
            self.lp_mid += self.a_mid * (x - self.lp_mid);
            let (bass, mid, high) = (self.lp_bass, self.lp_mid - self.lp_bass, x - self.lp_mid);
            self.acc[0] += x * x;
            self.acc[1] += bass * bass;
            self.acc[2] += mid * mid;
            self.acc[3] += high * high;
            self.n += 1;
            if self.n == HOP {
                estimated |= self.hop();
            }
        }
        estimated
    }

    fn hop(&mut self) -> bool {
        let e = self.acc.map(|v| v / HOP as f64);
        self.acc = [0.0; 4];
        self.n = 0;
        self.hops += 1;
        // gain automatique : la crête redescend doucement (≈ 10 s)
        let mut norm = [0.0; 4];
        for k in 0..4 {
            self.peaks[k] = (self.peaks[k] * 0.9989).max(e[k]).max(1e-9);
            norm[k] = (e[k] / self.peaks[k]).sqrt().clamp(0.0, 1.0);
        }
        // attaques : montée de l'énergie (basses surtout, médiums un peu), en échelle logarithmique
        let energy = (1.0 + 1000.0 * (e[1] + 0.3 * e[2]) / self.peaks[1].max(1e-9)).ln();
        let flux = (energy - self.prev_onset_energy).max(0.0);
        // frappe : montée des seules basses (les charlestons n'en ont pas), nettement au-dessus de
        // sa moyenne récente, avec assez de basses ; au plus une frappe par 0,1 s
        let bass_energy = (1.0 + 1000.0 * e[1] / self.peaks[1].max(1e-9)).ln();
        let bass_flux = (bass_energy - self.prev_bass_energy).max(0.0);
        self.prev_bass_energy = bass_energy;
        self.bass_flux_mean += (bass_flux - self.bass_flux_mean) * 0.02;
        let decay = (-self.hop_seconds() / 0.15).exp();
        let since_kick = self.hops.saturating_sub(self.last_kick) as f64 * self.hop_seconds();
        let hit = bass_flux > 3.0 * self.bass_flux_mean + 0.3 && norm[1] > 0.25 && since_kick > 0.1;
        if hit {
            self.last_kick = self.hops;
        }
        let kick = if hit { 1.0 } else { self.levels.kick * decay };
        self.levels = Levels { level: norm[0], bass: norm[1], mid: norm[2], high: norm[3], kick };
        self.prev_onset_energy = energy;
        self.onsets.push_back(flux);
        while self.onsets.len() > HISTORY {
            self.onsets.pop_front();
        }
        // tempo deux fois par seconde, une fois 3 s d'écoute
        let every = (0.5 / self.hop_seconds()).round() as u64;
        if self.onsets.len() >= HISTORY / 2 && self.hops % every.max(1) == 0 {
            self.estimate();
            return true;
        }
        false
    }

    fn estimate(&mut self) {
        let x: Vec<f64> = self.onsets.iter().copied().collect();
        let n = x.len();
        let mean = x.iter().sum::<f64>() / n as f64;
        let x: Vec<f64> = x.iter().map(|v| v - mean).collect();
        let ac = |lag: usize| -> f64 {
            if lag == 0 || lag >= n {
                return 0.0;
            }
            (0..n - lag).map(|i| x[i] * x[i + lag]).sum::<f64>() / (n - lag) as f64
        };
        let ac0 = ac_zero(&x).max(1e-12);
        let hop_s = self.hop_seconds();
        let lag_of = |bpm: f64| 60.0 / bpm / hop_s;
        let (lo, hi) = (lag_of(MAX_BPM).floor() as usize, lag_of(MIN_BPM).ceil() as usize);
        let mut best = (0usize, f64::MIN);
        for lag in lo.max(2)..=hi.min(n / 2) {
            // le temps et ses multiples ; préférence douce pour les tempos de danse (≈ 120)
            let bpm = 60.0 / (lag as f64 * hop_s);
            let prior = (-0.5 * ((bpm / 120.0).log2() / 0.6).powi(2)).exp();
            let score = (ac(lag) + 0.5 * ac(2 * lag) + 0.25 * ac(4 * lag)) * (0.6 + 0.4 * prior);
            if score > best.1 {
                best = (lag, score);
            }
        }
        if best.0 == 0 {
            return;
        }
        // pic affiné (parabole sur les voisins)
        let (l, c, r) = (ac(best.0 - 1), ac(best.0), ac(best.0 + 1));
        let d = l - 2.0 * c + r;
        let shift = if d.abs() > 1e-12 { (0.5 * (l - r) / d).clamp(-0.5, 0.5) } else { 0.0 };
        let period = best.0 as f64 + shift;
        let bpm = 60.0 / (period * hop_s);
        let confidence = (c / ac0).clamp(0.0, 1.0);
        self.recent_bpm.push_back(bpm);
        while self.recent_bpm.len() > 5 {
            self.recent_bpm.pop_front();
        }
        let mut sorted: Vec<f64> = self.recent_bpm.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);
        let bpm = sorted[sorted.len() / 2];
        let period = 60.0 / bpm / hop_s;
        // phase : décalage qui aligne le mieux les attaques sur la grille des temps
        let mut best_phase = (0.0, f64::MIN);
        let steps = (period * 4.0).ceil() as usize;
        for k in 0..steps {
            let phi = k as f64 * period / steps as f64;
            let mut s = 0.0;
            let mut t = (n - 1) as f64 - phi;
            while t >= 0.0 {
                let i = t.floor() as usize;
                let f = t - i as f64;
                s += x[i] * (1.0 - f) + x.get(i + 1).copied().unwrap_or(0.0) * f;
                t -= period;
            }
            if s > best_phase.1 {
                best_phase = (phi, s);
            }
        }
        let last_beat_hop = self.hops as f64 - best_phase.0;
        self.tempo = Some(Tempo { bpm, confidence, last_beat_hop });
    }
}

fn ac_zero(x: &[f64]) -> f64 {
    x.iter().map(|v| v * v).sum::<f64>() / x.len().max(1) as f64
}

/// Fil audio : captation quand l'entrée est activée, analyse, horloge maître en source « audio ».
pub fn run(shared: &Shared) {
    let mut capture: Option<capture::WaveIn> = None;
    let mut analyzer = Analyzer::new(SAMPLE_RATE);
    // instant correspondant au pas 0 de l'analyse (pour situer les temps détectés)
    let mut origin = Instant::now();
    let mut buf: Vec<f32> = Vec::with_capacity(4096);
    let mut last_devices = Instant::now() - Duration::from_secs(60);
    while !shared.quitting() {
        if last_devices.elapsed() > Duration::from_secs(5) {
            last_devices = Instant::now();
            lock(&shared.audio).devices = capture::devices();
        }
        let (wanted, device) = {
            let a = lock(&shared.audio_control);
            (a.0, a.1)
        };
        if !wanted {
            if capture.take().is_some() {
                let mut st = lock(&shared.audio);
                st.enabled = false;
                st.device.clear();
                println!("[audio] entrée arrêtée");
            }
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        if capture.as_ref().is_none_or(|c| c.device != device) {
            capture = None;
            match capture::WaveIn::open(device, SAMPLE_RATE) {
                Ok(c) => {
                    let mut st = lock(&shared.audio);
                    st.enabled = true;
                    st.device = c.name.clone();
                    st.last_error.clear();
                    println!("[audio] entrée : {}", c.name);
                    capture = Some(c);
                    analyzer = Analyzer::new(SAMPLE_RATE);
                    origin = Instant::now();
                }
                Err(e) => {
                    let mut st = lock(&shared.audio);
                    st.enabled = false;
                    st.last_error = e.clone();
                    drop(st);
                    eprintln!("[audio] {e} (nouvel essai dans 3 s)");
                    std::thread::sleep(Duration::from_secs(3));
                    continue;
                }
            }
        }
        let Some(cap) = capture.as_mut() else { continue };
        buf.clear();
        cap.read(&mut buf, Duration::from_millis(100));
        if buf.is_empty() {
            continue;
        }
        let estimated = analyzer.feed(&buf);
        let l = analyzer.levels;
        shared.set_audio_levels(l);
        let mut st = lock(&shared.audio);
        st.level = l.level;
        st.bass = l.bass;
        st.mid = l.mid;
        st.high = l.high;
        if let Some(t) = analyzer.tempo {
            st.bpm = t.bpm;
            st.confidence = t.confidence;
        }
        drop(st);
        // horloge maître : tempo et temps de la musique
        if estimated {
            if let Some(t) = analyzer.tempo.filter(|t| t.confidence > 0.25) {
                let beat_at = origin + Duration::from_secs_f64(t.last_beat_hop * analyzer.hop_seconds());
                follow(shared, t.bpm, beat_at);
            }
        }
    }
}

/// L'horloge suit le tempo détecté et cale ses temps sur ceux de la musique.
fn follow(shared: &Shared, bpm: f64, beat_at: Instant) {
    let mut t = lock(&shared.transport);
    if t.source != ClockSource::Audio || !t.clock.is_running() {
        return;
    }
    if (t.clock.bpm() - bpm).abs() > 0.05 {
        t.clock.set_bpm(bpm);
    }
    // position de l'horloge à l'instant du temps détecté : elle doit tomber sur un entier
    let now = Instant::now();
    let since = now.saturating_duration_since(beat_at).as_secs_f64();
    let ours_at_beat = t.clock.beats() - since * t.clock.bpm() / 60.0;
    let err = ours_at_beat - ours_at_beat.round();
    if err.abs() > 0.03 {
        let target = t.clock.beats() - err;
        t.clock.seek(target.max(0.0));
    }
}

/// Captation par l'API waveIn de Windows.
mod capture {
    #[cfg(windows)]
    pub use imp::*;

    #[cfg(windows)]
    mod imp {
        use std::time::Duration;
        use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
        use windows_sys::Win32::Media::Audio::{
            CALLBACK_EVENT, HWAVEIN, WAVE_FORMAT_PCM, WAVEFORMATEX, WAVEHDR, WAVEINCAPSW, WHDR_DONE, waveInAddBuffer, waveInClose, waveInGetDevCapsW, waveInGetNumDevs, waveInOpen,
            waveInPrepareHeader, waveInReset, waveInStart, waveInUnprepareHeader,
        };
        use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

        const BUFFERS: usize = 6;
        const FRAMES: usize = 1024;

        /// Noms des entrées audio.
        pub fn devices() -> Vec<String> {
            let n = unsafe { waveInGetNumDevs() };
            (0..n)
                .filter_map(|i| {
                    let mut caps: WAVEINCAPSW = unsafe { std::mem::zeroed() };
                    let r = unsafe { waveInGetDevCapsW(i as usize, &mut caps, std::mem::size_of::<WAVEINCAPSW>() as u32) };
                    (r == 0).then(|| {
                        // structure « packée » : le nom est copié avant d'être lu
                        let name = caps.szPname;
                        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
                        String::from_utf16_lossy(&name[..len])
                    })
                })
                .collect()
        }

        pub struct WaveIn {
            handle: HWAVEIN,
            event: HANDLE,
            /// en-têtes et tampons : adresses fixes tant que l'entrée est ouverte
            headers: Box<[WAVEHDR; BUFFERS]>,
            data: Box<[[i16; FRAMES]; BUFFERS]>,
            pub device: Option<u32>,
            pub name: String,
        }

        // les adresses données à Windows restent valables : le tout ne change pas de fil
        unsafe impl Send for WaveIn {}

        impl WaveIn {
            pub fn open(device: Option<u32>, rate: u32) -> Result<WaveIn, String> {
                if unsafe { waveInGetNumDevs() } == 0 {
                    return Err("aucune entrée audio".into());
                }
                let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
                if event.is_null() {
                    return Err("événement audio impossible".into());
                }
                let format = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 1, nSamplesPerSec: rate, nAvgBytesPerSec: rate * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
                let mut handle: HWAVEIN = std::ptr::null_mut();
                let id = device.unwrap_or(u32::MAX); // WAVE_MAPPER : entrée par défaut
                let r = unsafe { waveInOpen(&mut handle, id, &format, event as usize, 0, CALLBACK_EVENT) };
                if r != 0 {
                    unsafe { CloseHandle(event) };
                    return Err(format!("entrée audio indisponible (erreur {r})"));
                }
                let name = match device {
                    Some(i) => devices().get(i as usize).cloned().unwrap_or_else(|| format!("entrée {i}")),
                    None => "entrée par défaut".into(),
                };
                let mut w = WaveIn { handle, event, headers: Box::new(unsafe { std::mem::zeroed() }), data: Box::new([[0; FRAMES]; BUFFERS]), device, name };
                for i in 0..BUFFERS {
                    let h = &mut w.headers[i];
                    h.lpData = w.data[i].as_mut_ptr() as *mut u8;
                    h.dwBufferLength = (FRAMES * 2) as u32;
                    unsafe {
                        waveInPrepareHeader(w.handle, h, std::mem::size_of::<WAVEHDR>() as u32);
                        waveInAddBuffer(w.handle, h, std::mem::size_of::<WAVEHDR>() as u32);
                    }
                }
                if unsafe { waveInStart(w.handle) } != 0 {
                    return Err("démarrage de l'entrée audio impossible".into());
                }
                Ok(w)
            }

            /// Échantillons arrivés (attend au plus `wait`), ajoutés à `out` (-1..1).
            pub fn read(&mut self, out: &mut Vec<f32>, wait: Duration) {
                unsafe { WaitForSingleObject(self.event, wait.as_millis() as u32) };
                for i in 0..BUFFERS {
                    let h = &mut self.headers[i];
                    if h.dwFlags & WHDR_DONE != 0 {
                        let n = (h.dwBytesRecorded as usize / 2).min(FRAMES);
                        out.extend(self.data[i][..n].iter().map(|&s| s as f32 / 32768.0));
                        h.dwFlags &= !WHDR_DONE;
                        h.dwBytesRecorded = 0;
                        unsafe { waveInAddBuffer(self.handle, h, std::mem::size_of::<WAVEHDR>() as u32) };
                    }
                }
            }
        }

        impl Drop for WaveIn {
            fn drop(&mut self) {
                unsafe {
                    waveInReset(self.handle);
                    for h in self.headers.iter_mut() {
                        waveInUnprepareHeader(self.handle, h, std::mem::size_of::<WAVEHDR>() as u32);
                    }
                    waveInClose(self.handle);
                    CloseHandle(self.event);
                }
            }
        }
    }

    #[cfg(not(windows))]
    pub fn devices() -> Vec<String> {
        Vec::new()
    }

    #[cfg(not(windows))]
    pub struct WaveIn {
        pub device: Option<u32>,
        pub name: String,
    }

    #[cfg(not(windows))]
    impl WaveIn {
        pub fn open(_: Option<u32>, _: u32) -> Result<WaveIn, String> {
            Err("entrée audio : Windows seulement".into())
        }
        pub fn read(&mut self, _: &mut Vec<f32>, wait: std::time::Duration) {
            std::thread::sleep(wait);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Morceau synthétique : grosse caisse sur chaque temps, charleston entre les temps,
    /// bruit de fond ; `offset` : instant du premier temps (s).
    fn track(bpm: f64, seconds: f64, offset: f64, noise: f64) -> Vec<f32> {
        let sr = SAMPLE_RATE as f64;
        let n = (seconds * sr) as usize;
        let beat = 60.0 / bpm;
        let mut seed = 12345u64;
        (0..n)
            .map(|i| {
                let t = i as f64 / sr;
                let since = (t - offset).rem_euclid(beat);
                let kick = if t >= offset { (-since * 30.0).exp() * (std::f64::consts::TAU * 55.0 * since).sin() } else { 0.0 };
                let off = (t - offset - beat / 2.0).rem_euclid(beat);
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let r = ((seed >> 33) as f64 / (1u64 << 31) as f64) - 1.0;
                let hat = (-off * 80.0).exp() * r * 0.3;
                (0.8 * kick + hat + noise * r) as f32
            })
            .collect()
    }

    fn analyze(samples: &[f32]) -> Analyzer {
        let mut a = Analyzer::new(SAMPLE_RATE);
        for chunk in samples.chunks(1024) {
            a.feed(chunk);
        }
        a
    }

    #[test]
    fn finds_tempo_of_dance_tracks() {
        for bpm in [96.0, 120.0, 124.0, 128.0, 140.0, 174.0] {
            let a = analyze(&track(bpm, 10.0, 0.137, 0.05));
            let t = a.tempo.expect("tempo");
            // le double ou la moitié ne sont pas acceptés
            assert!((t.bpm - bpm).abs() < 1.0, "{bpm} BPM : trouvé {:.2}", t.bpm);
            assert!(t.confidence > 0.2, "{bpm} : confiance {:.2}", t.confidence);
        }
    }

    #[test]
    fn detects_each_kick() {
        // 128 BPM, 8 s : une frappe par temps, détectée près de son instant
        let (bpm, offset) = (128.0, 0.1);
        let samples = track(bpm, 8.0, offset, 0.02);
        let mut a = Analyzer::new(SAMPLE_RATE);
        let hop = HOP;
        let mut hits = Vec::new();
        let mut prev = 0.0;
        for (i, chunk) in samples.chunks(hop).enumerate() {
            a.feed(chunk);
            if a.levels.kick >= 0.999 && prev < 0.999 {
                hits.push((i + 1) as f64 * hop as f64 / SAMPLE_RATE as f64);
            }
            prev = a.levels.kick;
        }
        let beat = 60.0 / bpm;
        // après 2 s d'écoute (gain automatique installé)
        let expected: Vec<f64> = (0..).map(|k| offset + k as f64 * beat).skip_while(|t| *t < 2.0).take_while(|t| *t < 7.8).collect();
        let found = expected.iter().filter(|t| hits.iter().any(|h| (h - *t).abs() < 0.05)).count();
        let false_hits = hits.iter().filter(|h| **h >= 2.0 && !expected.iter().any(|t| (*h - t).abs() < 0.05)).count();
        assert!(found as f64 >= 0.9 * expected.len() as f64, "{found}/{} frappes trouvées", expected.len());
        assert!(false_hits <= 2, "{false_hits} fausses frappes");
    }

    #[test]
    fn finds_beat_phase() {
        let (bpm, offset) = (128.0, 0.2);
        let a = analyze(&track(bpm, 10.0, offset, 0.05));
        let t = a.tempo.unwrap();
        let beat_time = t.last_beat_hop * a.hop_seconds();
        let period = 60.0 / bpm;
        let err = ((beat_time - offset) / period - ((beat_time - offset) / period).round()) * period;
        // à un demi-pas d'analyse près (+ décalage de l'attaque) : moins de 25 ms
        assert!(err.abs() < 0.025, "temps détecté décalé de {:.1} ms", err * 1000.0);
    }

    #[test]
    fn levels_follow_bands() {
        let sr = SAMPLE_RATE as f64;
        // basse seule puis aigu seul
        let low: Vec<f32> = (0..44100).map(|i| (0.5 * (std::f64::consts::TAU * 60.0 * i as f64 / sr).sin()) as f32).collect();
        let high: Vec<f32> = (0..44100).map(|i| (0.5 * (std::f64::consts::TAU * 6000.0 * i as f64 / sr).sin()) as f32).collect();
        let mut a = Analyzer::new(SAMPLE_RATE);
        a.feed(&high);
        a.feed(&low);
        let l = a.levels;
        assert!(l.bass > 0.8 && l.high < 0.2, "{l:?}");
        a.feed(&high);
        let l = a.levels;
        assert!(l.high > 0.8 && l.bass < 0.3, "{l:?}");
        // silence et valeurs abîmées : rien ne casse
        a.feed(&[f32::NAN; 2048]);
        a.feed(&[0.0; 4096]);
        assert!(a.levels.level.is_finite());
    }
}
