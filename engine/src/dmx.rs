//! Sortie DMX : Art-Net sur un ou plusieurs univers, ~44 trames par seconde, dans son propre fil.
//!
//! Projecteurs de la bibliothèque d'ARKLIGHT (y compris les tubes et panneaux à pixels) ou
//! définis dans le show (lyres, matrices). Tout est préparé avant la boucle : elle ne fait que
//! calculer quelques octets par projecteur et les envoyer. En pause, la lumière reste figée sur
//! son dernier état ; une erreur réseau n'arrête rien (la trame suivante repart normalement).

use crate::show::FixtureLook;
use crate::shared::{Shared, lock};
use arklight_core::engine::console::{default_faders, encode_slot};
use arklight_core::engine::dmx::{Func, Slot};
use arklight_core::library::{DmxMode, FixtureType};
use arklight_live_protocol::lighting::{ChannelKind, FixtureDef};
use arklight_live_protocol::show::{FixturePatch, Show};
use arklight_live_protocol::FixtureView;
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
    pub id: String,
    pub label: String,
    pub universe: u16,
    /// premier octet dans l'univers (adresse - 1)
    start: usize,
    kind: Kind,
    /// pixels (0 : projecteur d'une seule couleur), disposés en `cols` × `rows`
    pub pixels: usize,
    pub cols: u32,
    pub rows: u32,
    /// zone du canvas lue par le pixel mapping
    pub area: [f64; 4],
    /// position sur le plan (0..1)
    pub position: [f64; 2],
    /// correction de couleur (gains R, V, B)
    calibration: [f64; 3],
    /// lyre (canaux pan / tilt)
    pub moving: bool,
}

enum Kind {
    Library {
        /// mode du projecteur (calcul du DMX par ARKLIGHT en blanc ou en teinte / saturation)
        mode: &'static DmxMode,
        slots: &'static [Slot],
        /// valeurs « plein feu » de chaque canal
        base: Vec<u16>,
        /// canaux de gradateur ; sans gradateur, les émetteurs portent aussi l'intensité
        dimmers: Vec<usize>,
        emitters: Vec<usize>,
    },
    Custom(FixtureDef),
}

/// Canaux propres imposés par une cue (zoom, effet…) : écrits par-dessus le reste.
fn raw_channels(look: &FixtureLook, slots: &[arklight_core::engine::dmx::Slot], put: &mut impl FnMut(usize, u16, u8)) {
    for &(channel, value) in look.raw.iter().take(look.raw_n as usize) {
        if let Some(slot) = slots.get(channel as usize) {
            let max = if slot.bytes() == 2 { 65535.0 } else { 255.0 };
            put(slot.offset, (value as f64 * max).round() as u16, slot.bytes());
        }
    }
}

impl Patch {
    /// Projecteur seul (mode `--fixture` du moteur, essais).
    pub fn new(cfg: &DmxConfig) -> Result<Patch, String> {
        let f = FixturePatch { id: "par1".into(), name: "PAR".into(), fixture: cfg.fixture.clone(), mode: cfg.mode.clone(), address: cfg.address, ..Default::default() };
        Patch::from_show(&f, &Show::empty(""), cfg.universe)
    }

    /// Prépare le patch d'un projecteur du show ; message lisible si le projecteur ou le mode
    /// n'existe pas, ou s'il dépasse de l'univers.
    pub fn from_show(f: &FixturePatch, show: &Show, default_universe: u16) -> Result<Patch, String> {
        let address = f.address.max(1) as usize;
        let universe = f.universe.unwrap_or(default_universe);
        let area = f.canvas_area.filter(|a| a.iter().all(|v| v.is_finite()) && a[2] > 0.0 && a[3] > 0.0).unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let position = f.position.unwrap_or([0.5, 0.5]);
        let calibration = f.calibration.map(|g| if g.is_finite() { g.clamp(0.0, 2.0) } else { 1.0 });
        let common = |label: String, kind: Kind, pixels: usize, cols: u32, rows: u32, moving: bool| Patch {
            id: f.id.clone(),
            label,
            universe,
            start: address - 1,
            kind,
            pixels,
            cols,
            rows,
            area,
            position,
            calibration,
            moving,
        };
        if let Some(id) = f.fixture.strip_prefix("show:") {
            let def = show.fixture_types.iter().find(|t| t.id == id).ok_or_else(|| format!("type « {id} » absent du show"))?.clone();
            let footprint = def.footprint();
            if address - 1 + footprint > 512 {
                return Err(format!("adresse {address} trop haute : le projecteur occupe {footprint} canaux"));
            }
            let (pixels, cols, rows) = (def.pixel_count(), def.cols.max(1), def.rows.max(1));
            let moving = def.has(ChannelKind::Pan) || def.has(ChannelKind::Tilt);
            let label = format!("{} · {} · univ. {universe} adr. {address}", f.name, def.name);
            return Ok(common(label, Kind::Custom(def), pixels, cols, rows, moving));
        }
        let lib = arklight_core::library();
        let ty: &'static FixtureType = lib.fixture(&f.fixture).ok_or_else(|| format!("projecteur « {} » absent de la bibliothèque", f.fixture))?;
        let mode: &'static DmxMode = ty.mode(Some(&f.mode)).ok_or_else(|| format!("mode « {} » absent pour {}", f.mode, ty.id))?;
        let slots = mode.compiled().slots.as_slice();
        let footprint = mode.footprint();
        if address - 1 + footprint > 512 {
            return Err(format!("adresse {address} trop haute : le projecteur occupe {footprint} canaux"));
        }
        let dimmers: Vec<usize> = slots.iter().enumerate().filter(|(_, s)| s.func() == Func::Dimmer).map(|(i, _)| i).collect();
        let emitters: Vec<usize> = slots.iter().enumerate().filter(|(_, s)| s.func().is_emitter()).map(|(i, _)| i).collect();
        // pixels : canaux attachés à un pixel précis
        let pixels = slots.iter().filter(|s| s.px >= 0).map(|s| s.px as usize + 1).max().unwrap_or(0);
        let mode_name = if mode.name.is_empty() { mode.id.clone() } else { mode.name.clone() };
        let label = format!("{} {} · {} · univ. {universe} adr. {}", ty.brand, ty.name, mode_name, address).trim().to_string();
        Ok(common(label, Kind::Library { mode, slots, base: default_faders(mode), dimmers, emitters }, pixels, pixels.max(1) as u32, 1, false))
    }

    /// Console canal par canal : une valeur par canal du mode (16 bits pour les canaux fins des
    /// projecteurs de la bibliothèque ; un octet par canal pour ceux définis dans le show).
    /// Les canaux sans valeur gardent ce qui est déjà écrit.
    pub fn write_channels(&self, values: &[u16], universe: &mut [u8; 512]) {
        match &self.kind {
            Kind::Library { slots, .. } => {
                for (slot, v) in slots.iter().zip(values) {
                    let at = self.start + slot.offset;
                    if slot.bytes() == 2 {
                        if at + 1 < 512 {
                            universe[at] = (v >> 8) as u8;
                            universe[at + 1] = (v & 0xff) as u8;
                        }
                    } else if at < 512 {
                        universe[at] = (*v).min(255) as u8;
                    }
                }
            }
            Kind::Custom(def) => {
                for (i, v) in values.iter().take(def.footprint()).enumerate() {
                    if let Some(b) = universe.get_mut(self.start + i) {
                        *b = (*v).min(255) as u8;
                    }
                }
            }
        }
    }

    /// Écrit le projecteur seul, en blanc (essais).
    #[cfg(test)]
    pub fn write(&self, level: f64, universe: &mut [u8; 512]) {
        self.write_look(&FixtureLook { level, ..FixtureLook::OFF }, &[], universe);
    }

    /// Écrit le projecteur dans son univers : intensité, couleur (et couleur de chaque pixel,
    /// `pixels` : une couleur par pixel, ou vide), pan et tilt des lyres.
    pub fn write_look(&self, look: &FixtureLook, pixels: &[[f64; 3]], universe: &mut [u8; 512]) {
        let clean = |v: f64| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        let cal = |c: [f64; 3]| [clean(c[0] * self.calibration[0]), clean(c[1] * self.calibration[1]), clean(c[2] * self.calibration[2])];
        let level = clean(look.level);
        let color = cal(look.color);
        let pixel = |px: i32| if px >= 0 { pixels.get(px as usize).map(|c| cal(*c)).unwrap_or(color) } else { color };
        let mut put = |offset: usize, value: u16, bytes: u8| {
            let at = self.start + offset;
            if bytes == 2 {
                if at + 1 < 512 {
                    universe[at] = (value >> 8) as u8;
                    universe[at + 1] = (value & 0xff) as u8;
                }
            } else if at < 512 {
                universe[at] = value.min(255) as u8;
            }
        };
        match &self.kind {
            // blanc (Kelvin, vert / magenta) ou teinte / saturation : le DMX est calculé par
            // ARKLIGHT, canal par canal (température, tint, teinte, mélange, émetteurs…)
            Kind::Library { mode, slots, .. } if look.tone.is_some() && !look.mapped => {
                let Some(t) = look.tone else { return };
                let mut l = arklight_core::engine::console::Look { level: Some(level), cct: Some(t.kelvin.clamp(1000.0, 20000.0)), tint: Some(t.tint.clamp(-1.0, 1.0)), ..Default::default() };
                if t.mode == arklight_live_protocol::show::ColorMode::Hsi {
                    l.hue = Some(t.hue.rem_euclid(360.0));
                    l.sat = Some(t.sat.clamp(0.0, 1.0));
                }
                let values = arklight_core::engine::console::look_to_values(mode, &[l], Default::default());
                for (slot, v) in slots.iter().zip(values) {
                    put(slot.offset, v, slot.bytes());
                }
                raw_channels(look, slots, &mut put);
            }
            Kind::Library { slots, base, dimmers, emitters, .. } => {
                let scale = if dimmers.is_empty() { level } else { 1.0 };
                for (i, slot) in slots.iter().enumerate() {
                    let b = base.get(i).copied().unwrap_or(0);
                    let [r, g, bl] = pixel(slot.px);
                    let white = r.min(g).min(bl);
                    let v = if dimmers.contains(&i) {
                        encode_slot(slot, level)
                    } else if emitters.contains(&i) {
                        match slot.func() {
                            Func::Red => encode_slot(slot, r * scale),
                            Func::Green => encode_slot(slot, g * scale),
                            Func::Blue => encode_slot(slot, bl * scale),
                            _ => (b as f64 * white * scale).round() as u16,
                        }
                    } else {
                        b
                    };
                    put(slot.offset, v, slot.bytes());
                }
                raw_channels(look, slots, &mut put);
            }
            Kind::Custom(def) => {
                let has_dimmer = def.has(ChannelKind::Dimmer);
                let scale = if has_dimmer { 1.0 } else { level };
                let (pan, tilt) = (clean(look.pan), clean(look.tilt));
                let byte = |v: f64| (clean(v) * 255.0).round() as u16;
                let coarse = |v: f64| ((clean(v) * 65535.0).round() as u32 >> 8) as u16;
                let fine = |v: f64| ((clean(v) * 65535.0).round() as u32 & 0xff) as u16;
                let value = |kind: ChannelKind, rest: u8, c: [f64; 3]| match kind {
                    ChannelKind::Dimmer => byte(level),
                    ChannelKind::Red => byte(c[0] * scale),
                    ChannelKind::Green => byte(c[1] * scale),
                    ChannelKind::Blue => byte(c[2] * scale),
                    ChannelKind::White => byte(c[0].min(c[1]).min(c[2]) * scale),
                    ChannelKind::Pan if look.moving => coarse(pan),
                    ChannelKind::PanFine if look.moving => fine(pan),
                    ChannelKind::Tilt if look.moving => coarse(tilt),
                    ChannelKind::TiltFine if look.moving => fine(tilt),
                    ChannelKind::Haze => byte(level),
                    // ventilateur : tourne tant que la machine produit (à sa valeur, pleine si 0)
                    ChannelKind::Fan if level > 0.0 => if rest > 0 { rest as u16 } else { 255 },
                    ChannelKind::Fan => 0,
                    _ => rest as u16,
                };
                for (i, ch) in def.channels.iter().enumerate() {
                    put(i, value(ch.kind, ch.value, color), 1);
                }
                let per = def.pixel_channels.len();
                for p in 0..self.pixels {
                    let c = pixel(p as i32);
                    for (k, ch) in def.pixel_channels.iter().enumerate() {
                        put(def.channels.len() + p * per + k, value(ch.kind, ch.value, c), 1);
                    }
                }
            }
        }
    }
}

/// Flash sur le temps : plein feu au début de chaque temps, puis décroissance rapide.
pub fn beat_flash(beats: f64) -> f64 {
    let phase = beats.rem_euclid(1.0);
    (-phase * 6.0).exp()
}

/// Boucle DMX : joue la lumière du show en cours ; rend la main quand le moteur s'arrête.
pub fn run(shared: &Arc<Shared>) {
    crate::priority::raise_thread(crate::priority::Level::Highest);
    let period = Duration::from_secs_f64(1.0 / RATE_HZ);
    let mut socket: Option<UdpSocket> = None;
    let mut target: Option<SocketAddr> = None;
    // univers envoyés (préparés à chaque nouveau show) : (numéro, données)
    let mut universes: Vec<(u16, [u8; 512])> = vec![(0, [0u8; 512])];
    let mut sequence: u8 = 0;
    let mut rev_seen = u64::MAX;
    let mut looks: Vec<FixtureLook> = Vec::with_capacity(64);
    let mut pixels: Vec<[f64; 3]> = Vec::with_capacity(1024);
    let mut last_beat: Option<i64> = None;
    let mut last_socket_try: Option<Instant> = None;
    let mut rate_window = (Instant::now(), 0u32);
    let mut next = Instant::now();
    let mut packet = Vec::with_capacity(530);
    while !shared.quitting() {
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

        let (show, live) = shared.show_and_live();
        if show.rev != rev_seen {
            // nouveau show : destination, univers, étiquette (préparés à côté, ici on lit)
            rev_seen = show.rev;
            let mut used: Vec<u16> = show.patches.iter().map(|p| p.universe).collect();
            used.push(show.universe);
            used.extend(show.show.network.artnet_in.iter().copied());
            used.extend(show.show.network.sacn_in.iter().copied());
            used.sort_unstable();
            used.dedup();
            universes = used.into_iter().map(|u| (u, [0u8; 512])).collect();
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
            st.universe = show.universe;
            st.universes = universes.iter().map(|(u, _)| *u).collect();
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
                Ok(s) => {
                    shared.set_artnet_out_port(s.local_addr().map(|a| a.port()).unwrap_or(0));
                    socket = Some(s);
                }
                Err(e) => lock(&shared.dmx).last_error = format!("socket Art-Net : {e}"),
            }
        }

        let t = shared.transport();
        let mut level = 0.0;
        for (_, data) in &mut universes {
            data.fill(0);
        }
        if !t.playing && t.beats == 0.0 {
            // arrêt complet : noir (état des projecteurs remis à zéro, sans réallouer)
            last_beat = None;
            looks.clear();
            looks.resize(show.patches.len(), FixtureLook::OFF);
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
            let video = shared.video_colors();
            let audio = shared.audio_levels();
            show.light_at(beat, &live, &video, &audio, &mut looks, &mut pixels);
            for (i, (patch, look)) in show.patches.iter().zip(&looks).enumerate() {
                let mut l = *look;
                if t.blackout {
                    l.level = 0.0;
                }
                level = f64::max(level, l.level);
                let px = show.pixels_of(i, &pixels);
                if let Some((_, data)) = universes.iter_mut().find(|(u, _)| *u == patch.universe) {
                    patch.write_look(&l, px, data);
                }
            }
        }

        // programmeur (ligne de commande lumière) : par-dessus le show, même à l'arrêt, comme
        // sur une console ; le noir général l'emporte
        if let Ok(prog) = shared.programmer.try_lock()
            && !prog.is_empty()
        {
            let stopped = !t.playing && t.beats == 0.0;
            for (i, patch) in show.patches.iter().enumerate() {
                let Some(e) = prog.iter().find(|e| e.id == patch.id) else { continue };
                let mut l = if stopped { FixtureLook::OFF } else { looks.get(i).copied().unwrap_or(FixtureLook::OFF) };
                if let Some(v) = e.level {
                    l.level = v;
                }
                if let Some(c) = e.color {
                    l.color = c;
                    l.tone = None;
                    l.mapped = false;
                }
                if let Some([pan, tilt]) = e.position {
                    l.pan = pan;
                    l.tilt = tilt;
                    l.moving = true;
                }
                if t.blackout {
                    l.level = 0.0;
                }
                level = f64::max(level, l.level);
                let px: &[[f64; 3]] = if stopped || e.color.is_some() { &[] } else { show.pixels_of(i, &pixels) };
                if let Some((_, data)) = universes.iter_mut().find(|(u, _)| *u == patch.universe) {
                    patch.write_look(&l, px, data);
                }
                // le plan et le simulateur montrent aussi le programmeur
                if let Some(x) = looks.get_mut(i) {
                    *x = l;
                }
            }
        }
        // console canal par canal (simulateur) : par-dessus le show et le programmeur ; le noir
        // général l'emporte
        if !t.blackout
            && let Ok(console) = shared.console.try_lock()
            && !console.is_empty()
        {
            for patch in show.patches.iter() {
                let Some(e) = console.iter().find(|e| e.id == patch.id) else { continue };
                if let Some((_, data)) = universes.iter_mut().find(|(u, _)| *u == patch.universe) {
                    patch.write_channels(&e.values, data);
                }
            }
        }
        // univers d'un autre logiciel (entrée Art-Net ou sACN) : fusion HTP
        shared.merge_artnet_in(&mut universes);
        shared.store_dmx_frames(&universes);
        let mut errors = 0u64;
        let mut last_error = None;
        for (u, data) in &universes {
            sequence = if sequence == 255 { 1 } else { sequence + 1 };
            packet.clear();
            packet.extend_from_slice(&arklight_net::artnet::build_dmx(*u, sequence, data));
            let sent = match (&socket, target) {
                (Some(s), Some(to)) => s.send_to(&packet, to).map(|_| ()).map_err(|e| e.to_string()),
                (None, _) => Err("socket fermée".into()),
                (_, None) => Err("pas de destination Art-Net".into()),
            };
            if let Err(e) = sent {
                errors += 1;
                last_error = Some(e);
            }
        }

        rate_window.1 += 1;
        let mut st = lock(&shared.dmx);
        st.level = level;
        if errors == 0 {
            st.packets += 1;
        } else {
            st.send_errors += errors;
            if let Some(e) = last_error {
                st.last_error = e;
            }
        }
        // état de chaque projecteur pour le plan de la page Lumière (sans réallouer)
        st.fixtures.truncate(show.patches.len());
        for (i, (patch, look)) in show.patches.iter().zip(&looks).enumerate() {
            let v = FixtureView {
                id: String::new(),
                level: if t.blackout { 0.0 } else { look.level },
                color: look.color,
                pan: look.pan,
                tilt: look.tilt,
            };
            match st.fixtures.get_mut(i) {
                Some(f) => {
                    if f.id != patch.id {
                        f.id.clone_from(&patch.id);
                    }
                    f.level = v.level;
                    f.color = v.color;
                    f.pan = v.pan;
                    f.tilt = v.tilt;
                }
                None => st.fixtures.push(FixtureView { id: patch.id.clone(), ..v }),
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
    use arklight_live_protocol::lighting::FixtureDef;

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

    /// Cinéma : un ARRI Skypanel en blanc à 3200 K reçoit 3200 K sur son canal de température
    /// (calculé par ARKLIGHT), et le vert / magenta sur le sien.
    /// Réglages propres d'une cue (canaux du mode) : écrits par-dessus la couleur, la dernière
    /// cue l'emporte, 8 canaux au plus.
    #[test]
    fn cue_raw_channels_override_the_mode() {
        let cfg = DmxConfig { fixture: "arri.skypanel-s60c".into(), mode: "m2".into(), address: 1, ..Default::default() };
        let patch = Patch::new(&cfg).unwrap();
        let mode = arklight_core::library().fixture("arri.skypanel-s60c").and_then(|t| t.mode(Some("m2"))).unwrap();
        let slots = &mode.compiled().slots;
        let last = slots.len() - 1;
        let mut look = FixtureLook { level: 1.0, ..FixtureLook::OFF };
        look.set_raw(last as u16, 0.5);
        look.set_raw(last as u16, 1.0);
        assert_eq!(look.raw_n, 1, "même canal : remplacé");
        let mut u = [0u8; 512];
        patch.write_look(&look, &[], &mut u);
        assert_eq!(u[slots[last].offset], 255);
        for k in 0..20 {
            look.set_raw(k, 0.1);
        }
        assert_eq!(look.raw_n as usize, arklight_live_protocol::show::MAX_RAW_CHANNELS);
    }

    #[test]
    fn console_writes_every_channel_of_the_mode() {
        let cfg = DmxConfig { fixture: "arri.skypanel-s60c".into(), mode: "m2".into(), address: 10, ..Default::default() };
        let patch = Patch::new(&cfg).unwrap();
        let mode = arklight_core::library().fixture("arri.skypanel-s60c").and_then(|t| t.mode(Some("m2"))).unwrap();
        let slots = &mode.compiled().slots;
        let values: Vec<u16> = slots.iter().map(|s| if s.bytes() == 2 { 0x1234 } else { 77 }).collect();
        let mut u = [0u8; 512];
        patch.write_channels(&values, &mut u);
        for s in slots {
            let at = 9 + s.offset;
            if s.bytes() == 2 {
                assert_eq!((u[at], u[at + 1]), (0x12, 0x34));
            } else {
                assert_eq!(u[at], 77);
            }
        }
        // valeurs trop courtes : le reste n'est pas touché
        let mut u = [5u8; 512];
        patch.write_channels(&[], &mut u);
        assert!(u.iter().all(|b| *b == 5));
    }

    #[test]
    fn white_cue_drives_the_cct_channel() {
        use arklight_core::engine::dmx::Func;
        use arklight_live_protocol::show::{ColorMode, CueTone};
        let cfg = DmxConfig { fixture: "arri.skypanel-s60c".into(), mode: "m2".into(), address: 1, ..Default::default() };
        let patch = Patch::new(&cfg).unwrap();
        let mode = arklight_core::library().fixture("arri.skypanel-s60c").and_then(|t| t.mode(Some("m2"))).unwrap();
        let slots = &mode.compiled().slots;
        let cct = slots.iter().find(|s| s.func() == Func::Cct).expect("canal CCT");
        let tint = slots.iter().find(|s| s.func() == Func::Tint).expect("canal vert / magenta");
        let tone = CueTone { mode: ColorMode::White, kelvin: 3200.0, tint: 0.5, ..CueTone::default() };
        let mut u = [0u8; 512];
        patch.write_look(&FixtureLook { level: 1.0, tone: Some(tone), ..FixtureLook::OFF }, &[], &mut u);
        let expected = encode_slot(cct, 3200.0);
        assert_eq!(u[cct.offset] as u16, expected.min(255), "3200 K sur le canal CCT");
        assert_eq!(u[tint.offset] as u16, encode_slot(tint, 0.5).min(255), "magenta sur le canal Tint");
        // en teinte / saturation : même DMX que celui d'ARKLIGHT
        let tone = CueTone { mode: ColorMode::Hsi, hue: 120.0, sat: 1.0, ..CueTone::default() };
        let mut u2 = [0u8; 512];
        let hsi = arklight_core::library().fixture("arri.skypanel-s60c").and_then(|t| t.mode(Some("m5"))).unwrap();
        let patch = Patch::new(&DmxConfig { fixture: "arri.skypanel-s60c".into(), mode: "m5".into(), address: 1, ..Default::default() }).unwrap();
        patch.write_look(&FixtureLook { level: 0.8, tone: Some(tone), ..FixtureLook::OFF }, &[], &mut u2);
        let look = arklight_core::engine::console::Look { level: Some(0.8), cct: Some(5600.0), tint: Some(0.0), hue: Some(120.0), sat: Some(1.0), rgb: None };
        let values = arklight_core::engine::console::look_to_values(hsi, &[look], Default::default());
        for (slot, v) in hsi.compiled().slots.iter().zip(&values) {
            if slot.bytes() == 1 {
                assert_eq!(u2[slot.offset] as u16, (*v).min(255), "canal {:?}", slot.func());
            }
        }
    }

    #[test]
    fn color_goes_to_emitters() {
        let patch = Patch::new(&DmxConfig::default()).unwrap();
        let mut u = [0u8; 512];
        patch.write_look(&FixtureLook { level: 0.5, color: [1.0, 0.0, 0.25], ..FixtureLook::OFF }, &[], &mut u);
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

    #[test]
    fn library_pixel_tube() {
        // Astera Titan en mode 16 pixels RVB : 3 canaux par pixel
        let lib = arklight_core::library();
        let ty = lib.fixture("astera.titan").unwrap();
        let mode = ty.dmx.modes.iter().find(|m| m.pixels.as_ref().and_then(|v| v.as_f64()) == Some(16.0) && m.footprint() == 48).map(|m| m.id.clone());
        let Some(mode) = mode else { return };
        let f = FixturePatch { id: "t".into(), name: "Tube".into(), fixture: "astera.titan".into(), mode, address: 1, ..Default::default() };
        let p = Patch::from_show(&f, &Show::empty(""), 0).unwrap();
        assert_eq!(p.pixels, 16);
        let mut px = vec![[0.0; 3]; 16];
        px[0] = [1.0, 0.0, 0.0];
        px[15] = [0.0, 0.0, 1.0];
        let mut u = [0u8; 512];
        p.write_look(&FixtureLook { level: 1.0, ..FixtureLook::OFF }, &px, &mut u);
        assert_eq!(&u[0..3], &[255, 0, 0]);
        assert_eq!(&u[45..48], &[0, 0, 255]);
    }

    #[test]
    fn custom_matrix_and_moving_head() {
        let mut show = Show::empty("t");
        show.fixture_types.push(FixtureDef::matrix("m", "Matrice", 4, 2));
        show.fixture_types.push(FixtureDef::moving_head("l", "Lyre"));
        let m = FixturePatch { id: "m1".into(), name: "M".into(), fixture: "show:m".into(), address: 1, universe: Some(2), calibration: [1.0, 0.5, 1.0], ..Default::default() };
        let p = Patch::from_show(&m, &show, 0).unwrap();
        assert_eq!((p.pixels, p.universe), (8, 2));
        let mut px = vec![[0.0; 3]; 8];
        px[7] = [0.0, 1.0, 1.0];
        let mut u = [0u8; 512];
        p.write_look(&FixtureLook { level: 1.0, ..FixtureLook::OFF }, &px, &mut u);
        assert_eq!(u[0], 255, "gradateur");
        assert_eq!(&u[1 + 7 * 3..1 + 8 * 3], &[0, 128, 255], "dernier pixel, vert corrigé à 50 %");
        let l = FixturePatch { id: "l1".into(), name: "L".into(), fixture: "show:l".into(), address: 100, ..Default::default() };
        let p = Patch::from_show(&l, &show, 0).unwrap();
        assert!(p.moving);
        let mut u = [0u8; 512];
        p.write_look(&FixtureLook { level: 1.0, color: [1.0, 0.0, 0.0], pan: 0.5, tilt: 0.25, moving: true, mapped: false, tone: None, ..FixtureLook::OFF }, &[], &mut u);
        assert_eq!(&u[99..103], &[128, 0, 64, 0], "pan 0,5 et tilt 0,25 en 16 bits");
        assert_eq!(u[104], 255, "gradateur");
        assert_eq!(&u[106..110], &[255, 0, 0, 0], "rouge, pas de blanc");
        let far = FixturePatch { address: 505, ..l };
        assert!(Patch::from_show(&far, &show, 0).is_err());
    }

    /// Machine à brouillard : le débit suit l'intensité, le ventilateur tourne tant qu'elle
    /// produit (à sa valeur, pleine si 0), tout à zéro sinon.
    #[test]
    fn hazer_channels() {
        let mut show = Show::empty("t");
        show.fixture_types.push(FixtureDef::hazer("h", "Brouillard"));
        let h = FixturePatch { id: "h1".into(), name: "B".into(), fixture: "show:h".into(), address: 10, ..Default::default() };
        let p = Patch::from_show(&h, &show, 0).unwrap();
        let mut u = [0u8; 512];
        p.write_look(&FixtureLook { level: 0.5, ..FixtureLook::OFF }, &[], &mut u);
        assert_eq!(&u[9..11], &[128, 255]);
        p.write_look(&FixtureLook::OFF, &[], &mut u);
        assert_eq!(&u[9..11], &[0, 0]);
        show.fixture_types[0].channels[1].value = 100;
        let p = Patch::from_show(&h, &show, 0).unwrap();
        p.write_look(&FixtureLook { level: 1.0, ..FixtureLook::OFF }, &[], &mut u);
        assert_eq!(&u[9..11], &[255, 100], "ventilateur à sa valeur");
    }
}
