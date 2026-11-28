//! Sortie DMX : Art-Net sur un univers, ~44 trames par seconde, dans son propre fil.
//!
//! V0 : un PAR (pris dans la bibliothèque de projecteurs d'ARKLIGHT) flashe sur chaque temps.
//! Tout est préparé avant la boucle : elle ne fait que calculer quelques octets et les envoyer.
//! En pause, la lumière reste figée sur son dernier état ; une erreur réseau n'arrête rien
//! (la trame suivante repart normalement).

use crate::shared::{Shared, lock};
use arklight_core::engine::console::{default_faders, encode_slot};
use arklight_core::engine::dmx::{Func, Slot};
use arklight_core::library::{DmxMode, FixtureType};
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Cadence DMX standard.
pub const RATE_HZ: f64 = 44.0;

#[derive(Debug, Clone)]
pub struct DmxConfig {
    /// adresse IP de destination (diffusion par défaut)
    pub target: String,
    /// port-address Art-Net (0..32767)
    pub universe: u16,
    pub fixture: String,
    pub mode: String,
    /// adresse DMX du projecteur (1..512)
    pub address: u16,
}

impl Default for DmxConfig {
    fn default() -> Self {
        Self { target: "255.255.255.255".into(), universe: 0, fixture: "astera.ax9".into(), mode: "4".into(), address: 1 }
    }
}

/// Un projecteur patché : canaux préparés une fois pour toutes.
pub struct Patch {
    pub label: String,
    /// premier octet dans l'univers (adresse - 1)
    start: usize,
    slots: &'static [Slot],
    /// valeurs « plein feu » de chaque canal
    base: Vec<u16>,
    /// canaux de gradateur ; sans gradateur, les émetteurs (rouge, vert…) servent d'intensité
    dimmers: Vec<usize>,
    emitters: Vec<usize>,
}

impl Patch {
    /// Prépare le patch ; message d'erreur lisible si le projecteur ou le mode n'existe pas.
    pub fn new(cfg: &DmxConfig) -> Result<Patch, String> {
        let lib = arklight_core::library();
        let ty: &'static FixtureType = lib.fixture(&cfg.fixture).ok_or_else(|| format!("projecteur « {} » absent de la bibliothèque", cfg.fixture))?;
        let mode: &'static DmxMode = ty.mode(Some(&cfg.mode)).ok_or_else(|| format!("mode « {} » absent pour {}", cfg.mode, ty.id))?;
        let slots = mode.compiled().slots.as_slice();
        let footprint = mode.footprint();
        let address = cfg.address.max(1) as usize;
        if address - 1 + footprint > 512 {
            return Err(format!("adresse {address} trop haute : le projecteur occupe {footprint} canaux"));
        }
        let dimmers: Vec<usize> = slots.iter().enumerate().filter(|(_, s)| s.func() == Func::Dimmer).map(|(i, _)| i).collect();
        let emitters: Vec<usize> = slots.iter().enumerate().filter(|(_, s)| s.func().is_emitter()).map(|(i, _)| i).collect();
        let mode_name = if mode.name.is_empty() { mode.id.clone() } else { mode.name.clone() };
        Ok(Patch {
            label: format!("{} {} · {} · adr. {}", ty.brand, ty.name, mode_name, address).trim().to_string(),
            start: address - 1,
            slots,
            base: default_faders(mode),
            dimmers,
            emitters,
        })
    }

    /// Écrit le projecteur dans l'univers à l'intensité `level` (0..1), en blanc.
    #[cfg(test)]
    pub fn write(&self, level: f64, universe: &mut [u8; 512]) {
        self.write_look(level, [1.0, 1.0, 1.0], universe);
    }

    /// Écrit le projecteur dans l'univers : intensité `level` et couleur RVB `color` (0..1).
    /// Gradateur présent : il porte l'intensité, les émetteurs la couleur. Sinon les émetteurs
    /// portent les deux. Le blanc suit la part blanche de la couleur ; les autres émetteurs
    /// (ambre, UV…) restent à leur valeur de départ, dosée de la même façon.
    pub fn write_look(&self, level: f64, color: [f64; 3], universe: &mut [u8; 512]) {
        let clean = |v: f64| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        let level = clean(level);
        let [r, g, b] = color.map(clean);
        let white = r.min(g).min(b);
        let scale = if self.dimmers.is_empty() { level } else { 1.0 };
        for (i, slot) in self.slots.iter().enumerate() {
            let base = self.base.get(i).copied().unwrap_or(0);
            let v = if self.dimmers.contains(&i) {
                encode_slot(slot, level)
            } else if self.emitters.contains(&i) {
                match slot.func() {
                    Func::Red => encode_slot(slot, r * scale),
                    Func::Green => encode_slot(slot, g * scale),
                    Func::Blue => encode_slot(slot, b * scale),
                    _ => (base as f64 * white * scale).round() as u16,
                }
            } else {
                base
            };
            let at = self.start + slot.offset;
            if slot.bytes() == 2 {
                if at + 1 < 512 {
                    universe[at] = (v >> 8) as u8;
                    universe[at + 1] = (v & 0xff) as u8;
                }
            } else if at < 512 {
                universe[at] = v.min(255) as u8;
            }
        }
    }
}

/// Flash sur le temps : plein feu au début de chaque temps, puis décroissance rapide.
pub fn beat_flash(beats: f64) -> f64 {
    let phase = beats.rem_euclid(1.0);
    (-phase * 6.0).exp()
}

/// Boucle DMX : joue les cues du show en cours ; rend la main quand le moteur s'arrête.
pub fn run(shared: &Arc<Shared>) {
    crate::priority::raise_thread(crate::priority::Level::Highest);
    let period = Duration::from_secs_f64(1.0 / RATE_HZ);
    let mut socket: Option<UdpSocket> = None;
    let mut target: Option<SocketAddr> = None;
    let mut universe_id: u16 = 0;
    let mut universe = [0u8; 512];
    let mut looks = Vec::new();
    let mut sequence: u8 = 0;
    let mut last_beat: Option<i64> = None;
    let mut rev_seen = u64::MAX;
    let mut next = Instant::now();
    let mut rate_window = (Instant::now(), 0u32);
    let mut last_socket_try: Option<Instant> = None;

    while !shared.quitting() {
        // attente de la prochaine trame (horloge à échéances fixes : pas de dérive)
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        }
        let now = Instant::now();
        let late = now.saturating_duration_since(next);
        next += period;
        let mut late_tick = false;
        if late > period {
            // le fil a été bloqué : on repart d'ici plutôt que d'envoyer une rafale
            next = now + period;
            late_tick = true;
        }

        let show = shared.prepared();
        if show.rev != rev_seen {
            // nouveau show : destination et étiquette (préparées à côté, ici on ne fait que lire)
            rev_seen = show.rev;
            universe_id = show.universe;
            let mut st = lock(&shared.dmx);
            match format!("{}:{}", show.dmx_target, arklight_net::artnet::PORT).parse::<SocketAddr>() {
                Ok(a) => {
                    target = Some(a);
                    st.target = a.to_string();
                }
                Err(e) => {
                    target = None;
                    st.last_error = format!("adresse Art-Net « {} » invalide : {e}", show.dmx_target);
                }
            }
            st.universe = universe_id;
            st.fixture = match show.patches.len() {
                0 => String::new(),
                1 => show.patches[0].label.clone(),
                n => format!("{n} projecteurs"),
            };
        }

        // ouverture (ou réouverture) de la socket, au plus une tentative par seconde
        if socket.is_none() && last_socket_try.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(1)) {
            last_socket_try = Some(now);
            match open_socket() {
                Ok(s) => socket = Some(s),
                Err(e) => lock(&shared.dmx).last_error = format!("socket Art-Net : {e}"),
            }
        }

        let t = shared.transport();
        let mut level = 0.0;
        if !t.playing && t.beats == 0.0 {
            // arrêt complet : noir
            universe.fill(0);
            last_beat = None;
        } else {
            // En lecture, la première trame d'un nouveau temps est calculée au début exact du
            // temps : un flash n'est jamais manqué. En pause, la position ne bouge pas : la
            // lumière reste figée.
            let mut beat = t.beats;
            if t.playing {
                let b = t.beats.floor() as i64;
                if last_beat != Some(b) {
                    beat = b as f64;
                }
                last_beat = Some(b);
            }
            let live = shared.live();
            show.light_at(beat, &live, &mut looks);
            universe.fill(0);
            for (patch, look) in show.patches.iter().zip(&looks) {
                let l = if t.blackout { 0.0 } else { look.level };
                level = f64::max(level, l);
                patch.write_look(l, look.color, &mut universe);
            }
        }

        sequence = if sequence == 255 { 1 } else { sequence + 1 };
        let packet = arklight_net::artnet::build_dmx(universe_id, sequence, &universe);
        let sent = match (&socket, target) {
            (Some(s), Some(to)) => s.send_to(&packet, to).map(|_| ()).map_err(|e| e.to_string()),
            (None, _) => Err("socket fermée".into()),
            (_, None) => Err("pas de destination Art-Net".into()),
        };

        rate_window.1 += 1;
        let mut st = lock(&shared.dmx);
        st.level = level;
        match sent {
            Ok(()) => st.packets += 1,
            Err(e) => {
                st.send_errors += 1;
                st.last_error = e;
            }
        }
        if late_tick {
            st.late_ticks += 1;
        }
        let late_ms = late.as_secs_f64() * 1000.0;
        if late_ms > st.max_late_ms {
            st.max_late_ms = late_ms;
        }
        let elapsed = now.duration_since(rate_window.0).as_secs_f64();
        if elapsed >= 1.0 {
            st.rate = rate_window.1 as f64 / elapsed;
            rate_window = (now, 0);
        }
    }
}

fn open_socket() -> std::io::Result<UdpSocket> {
    let s = UdpSocket::bind("0.0.0.0:0")?;
    s.set_broadcast(true)?;
    s.set_nonblocking(true)?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flash_envelope() {
        assert!((beat_flash(3.0) - 1.0).abs() < 1e-9);
        assert!(beat_flash(3.5) < 0.06);
        assert!(beat_flash(-0.25) > 0.0);
    }

    #[test]
    fn default_par_patch() {
        let patch = Patch::new(&DmxConfig::default()).unwrap();
        let mut u = [0u8; 512];
        patch.write(1.0, &mut u);
        assert_eq!(&u[..4], &[255, 255, 255, 255], "DIM RGB plein feu");
        patch.write(0.0, &mut u);
        assert_eq!(u[0], 0, "gradateur à zéro");
        assert_eq!(u[1], 255, "couleur conservée");
    }

    #[test]
    fn color_goes_to_emitters() {
        let patch = Patch::new(&DmxConfig::default()).unwrap();
        let mut u = [0u8; 512];
        patch.write_look(0.5, [1.0, 0.0, 0.25], &mut u);
        assert_eq!(&u[..4], &[128, 255, 0, 64]);
    }

    #[test]
    fn rgb_only_mode_scales_emitters() {
        let cfg = DmxConfig { mode: "1".into(), address: 10, ..Default::default() };
        let patch = Patch::new(&cfg).unwrap();
        let mut u = [0u8; 512];
        patch.write(0.5, &mut u);
        assert_eq!(&u[9..12], &[128, 128, 128]);
        assert_eq!(u[8], 0);
    }

    #[test]
    fn bad_patch_is_an_error() {
        assert!(Patch::new(&DmxConfig { fixture: "inexistant".into(), ..Default::default() }).is_err());
        assert!(Patch::new(&DmxConfig { address: 511, ..Default::default() }).is_err());
    }
}
