//! Ableton Link : tempo et phase partagés sur le réseau local (Ableton Live, Rekordbox, Traktor,
//! Serato…), sans maître.
//!
//! **Implémentation native du protocole réseau** de Link, écrite pour ARKLIGHT LIVE : la
//! bibliothèque officielle d'Ableton est sous GPLv2 (ou licence commerciale), ce qui imposerait
//! la GPL à tout le logiciel. Protocole (tel que publié par la bibliothèque) :
//!
//! - **découverte** : chaque participant annonce son état toutes les 250 ms en multicast
//!   (224.76.78.75:20808) ; en-tête `_asdp_v\x01`, type (1 vivant, 2 réponse, 3 départ), durée
//!   de vie (5 s), groupe, identifiant ; puis des entrées `clé, taille, valeur` : `tmln`
//!   (tempo en µs par temps, origine en micro-temps, origine en temps « fantôme »), `sess`
//!   (session), `mep4` (adresse de mesure) ;
//! - **mesure** : ping / pong (`_link_v\x01`, entrées `__ht`, `__gt`, `_pgt`) vers l'adresse de
//!   mesure d'un participant ; la médiane des écarts donne le décalage entre notre horloge et le
//!   temps « fantôme » de sa session ;
//! - **sessions** : la session la plus ancienne (temps fantôme le plus grand) l'emporte ; la ligne
//!   de temps la plus récente (origine des temps la plus grande) l'emporte dans une session ; la
//!   grille des mesures part du temps 0 de la session (quantum de 4 temps).
//!
//! Le cœur ([`Node`]) ne fait aucune entrée-sortie : il est testé en mémoire avec deux
//! participants aux horloges différentes. [`run`] le relie au réseau et à l'horloge maître
//! quand la source du tempo est « Link ».
//!
//! **Limite** : pas encore essayé avec un vrai logiciel Link (aucun sur l'ordinateur de
//! développement) ; à valider avec Ableton Live ou Rekordbox avant un show.

use crate::shared::{Shared, lock};
use arklight_live_protocol::ClockSource;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

pub const MULTICAST: Ipv4Addr = Ipv4Addr::new(224, 76, 78, 75);
pub const PORT: u16 = 20808;
const DISCOVERY: [u8; 8] = *b"_asdp_v\x01";
const MEASURE: [u8; 8] = *b"_link_v\x01";
const ALIVE: u8 = 1;
const RESPONSE: u8 = 2;
const BYEBYE: u8 = 3;
const PING: u8 = 1;
const PONG: u8 = 2;
/// durée de vie annoncée (secondes) et période d'annonce
const TTL: u8 = 5;
const ALIVE_PERIOD: i64 = 250_000;
/// mesure : nombre d'écarts, délai avant de renvoyer un ping, essais
const SAMPLES: usize = 100;
const PING_TIMEOUT: i64 = 50_000;
const MAX_TIMEOUTS: u32 = 5;
/// sessions dont les temps fantômes diffèrent de moins de 0,5 s : départagées par identifiant
const SESSION_EPS: i64 = 500_000;
/// nouvelle mesure de la session suivie (dérive des horloges), et d'une session écartée
const REMEASURE: i64 = 30_000_000;
/// mesure ratée (participant occupé, paquets perdus) : nouvel essai bientôt, pas dans 30 s
const RETRY_FAILED: i64 = 2_000_000;
/// quantum : la phase est alignée sur la mesure (4 temps)
pub const QUANTUM: f64 = 4.0;

/// Journal détaillé de Link (variable d'environnement `ARKLIGHT_LINK_TRACE`), pour les essais.
fn trace(msg: impl FnOnce() -> String) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("ARKLIGHT_LINK_TRACE").is_some()) {
        println!("[link] {}", msg());
    }
}

fn sid(s: &[u8; 8]) -> String {
    String::from_utf8_lossy(s).into_owned()
}

fn key(k: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*k)
}

/// Ligne de temps d'une session : temps = origine + (temps fantôme − origine des temps) / tempo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeline {
    pub micros_per_beat: i64,
    /// origine, en micro-temps
    pub beat_origin: i64,
    /// origine, en temps fantôme (µs)
    pub time_origin: i64,
}

impl Timeline {
    pub fn new(bpm: f64, beats: f64, ghost: i64) -> Timeline {
        Timeline { micros_per_beat: micros_per_beat(bpm), beat_origin: (beats * 1e6).round() as i64, time_origin: ghost }
    }

    pub fn bpm(&self) -> f64 {
        60e6 / self.micros_per_beat.max(1) as f64
    }

    pub fn beats_at(&self, ghost: i64) -> f64 {
        self.beat_origin as f64 / 1e6 + (ghost - self.time_origin) as f64 / self.micros_per_beat.max(1) as f64
    }

    /// Même ligne de temps continuée à un autre tempo depuis `ghost` (la phase ne saute pas).
    pub fn with_tempo(&self, bpm: f64, ghost: i64) -> Timeline {
        Timeline::new(bpm, self.beats_at(ghost), ghost)
    }
}

fn micros_per_beat(bpm: f64) -> i64 {
    let bpm = if bpm.is_finite() { bpm.clamp(20.0, 999.0) } else { 120.0 };
    (60e6 / bpm).round() as i64
}

/// Valeur de `x` la plus proche qui a la même phase que `target` (modulo `quantum`).
pub fn closest_phase_match(x: f64, target: f64, quantum: f64) -> f64 {
    let d = (target - x).rem_euclid(quantum);
    if d > quantum / 2.0 { x + d - quantum } else { x + d }
}

/// État annoncé par un participant.
#[derive(Debug, Clone, PartialEq)]
pub struct PeerState {
    pub kind: u8,
    pub ttl: u8,
    pub node: [u8; 8],
    pub session: Option<[u8; 8]>,
    pub timeline: Option<Timeline>,
    pub endpoint: Option<SocketAddrV4>,
}

fn entry(out: &mut Vec<u8>, k: &[u8; 4], value: &[u8]) {
    out.extend_from_slice(&key(k).to_be_bytes());
    out.extend_from_slice(&(value.len() as u32).to_be_bytes());
    out.extend_from_slice(value);
}

fn timeline_bytes(t: &Timeline) -> Vec<u8> {
    let mut v = Vec::with_capacity(24);
    v.extend_from_slice(&t.micros_per_beat.to_be_bytes());
    v.extend_from_slice(&t.beat_origin.to_be_bytes());
    v.extend_from_slice(&t.time_origin.to_be_bytes());
    v
}

/// Message de découverte (vivant, réponse, départ).
pub fn encode_discovery(kind: u8, node: [u8; 8], state: Option<(&[u8; 8], &Timeline, SocketAddrV4)>) -> Vec<u8> {
    let mut out = Vec::with_capacity(96);
    out.extend_from_slice(&DISCOVERY);
    out.push(kind);
    out.push(if kind == BYEBYE { 0 } else { TTL });
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&node);
    if let Some((session, timeline, endpoint)) = state {
        entry(&mut out, b"tmln", &timeline_bytes(timeline));
        entry(&mut out, b"sess", session);
        let mut ep = endpoint.ip().octets().to_vec();
        ep.extend_from_slice(&endpoint.port().to_be_bytes());
        entry(&mut out, b"mep4", &ep);
    }
    out
}

/// Entrées `clé, taille, valeur` ; une entrée tronquée arrête la lecture.
fn entries(mut data: &[u8]) -> Vec<(u32, &[u8])> {
    let mut out = Vec::new();
    while data.len() >= 8 {
        let k = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
        let size = u32::from_be_bytes([data[4], data[5], data[6], data[7]]) as usize;
        let Some(value) = data.get(8..8usize.saturating_add(size)) else { break };
        out.push((k, value));
        data = &data[8 + size..];
    }
    out
}

fn i64_at(v: &[u8], at: usize) -> Option<i64> {
    let b = v.get(at..at + 8)?;
    Some(i64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}

pub fn decode_discovery(data: &[u8]) -> Option<PeerState> {
    if data.len() < 20 || data[..8] != DISCOVERY {
        return None;
    }
    let group = u16::from_be_bytes([data[10], data[11]]);
    if group != 0 {
        return None;
    }
    let mut node = [0u8; 8];
    node.copy_from_slice(&data[12..20]);
    let mut st = PeerState { kind: data[8], ttl: data[9], node, session: None, timeline: None, endpoint: None };
    for (k, v) in entries(&data[20..]) {
        if k == key(b"tmln") {
            if let (Some(mpb), Some(bo), Some(to)) = (i64_at(v, 0), i64_at(v, 8), i64_at(v, 16)) {
                if mpb > 0 {
                    st.timeline = Some(Timeline { micros_per_beat: mpb, beat_origin: bo, time_origin: to });
                }
            }
        } else if k == key(b"sess") && v.len() >= 8 {
            let mut s = [0u8; 8];
            s.copy_from_slice(&v[..8]);
            st.session = Some(s);
        } else if k == key(b"mep4") && v.len() >= 6 {
            st.endpoint = Some(SocketAddrV4::new(Ipv4Addr::new(v[0], v[1], v[2], v[3]), u16::from_be_bytes([v[4], v[5]])));
        }
    }
    Some(st)
}

/// Ce que le cœur demande d'envoyer.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    /// au groupe multicast
    Multicast(Vec<u8>),
    /// à une adresse précise
    To(SocketAddr, Vec<u8>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Session {
    pub id: [u8; 8],
    pub timeline: Timeline,
    /// temps fantôme = notre horloge (µs) + `intercept`
    pub intercept: i64,
}

#[derive(Debug, Clone)]
struct Peer {
    node: [u8; 8],
    session: [u8; 8],
    timeline: Timeline,
    endpoint: Option<SocketAddrV4>,
    expires: i64,
}

#[derive(Debug, Clone)]
struct Measurement {
    session: [u8; 8],
    endpoint: SocketAddrV4,
    samples: Vec<f64>,
    prev_ghost: i64,
    sent_at: i64,
    timeouts: u32,
}

/// Participant Link (sans réseau : on lui passe l'heure et les paquets reçus).
#[derive(Debug)]
pub struct Node {
    pub id: [u8; 8],
    pub session: Session,
    endpoint: SocketAddrV4,
    peers: Vec<Peer>,
    measuring: Option<Measurement>,
    /// sessions mesurées et écartées, et quand les remesurer
    rejected: Vec<([u8; 8], i64)>,
    next_alive: i64,
    next_remeasure: i64,
    /// une mesure de notre session a réussi (ou nous sommes seuls à l'avoir fondée)
    pub synced: bool,
}

impl Node {
    /// Nouveau participant : sa propre session, temps fantôme 0 maintenant, la ligne de temps
    /// part de `beats` (la phase de l'horloge maître est gardée).
    pub fn new(id: [u8; 8], now: i64, bpm: f64, beats: f64, endpoint: SocketAddrV4) -> Node {
        let session = Session { id, timeline: Timeline::new(bpm, beats, 0), intercept: -now };
        Node { id, session, endpoint, peers: Vec::new(), measuring: None, rejected: Vec::new(), next_alive: now, next_remeasure: now + REMEASURE, synced: true }
    }

    pub fn ghost(&self, now: i64) -> i64 {
        now + self.session.intercept
    }

    pub fn bpm(&self) -> f64 {
        self.session.timeline.bpm()
    }

    /// Temps de la session à notre heure `now`.
    pub fn beats_at(&self, now: i64) -> f64 {
        self.session.timeline.beats_at(self.ghost(now))
    }

    /// Autres participants de notre session.
    pub fn peer_count(&self) -> usize {
        self.peers.iter().filter(|p| p.session == self.session.id).count()
    }

    pub fn alive(&self) -> Vec<u8> {
        encode_discovery(ALIVE, self.id, Some((&self.session.id, &self.session.timeline, self.endpoint)))
    }

    pub fn byebye(&self) -> Vec<u8> {
        encode_discovery(BYEBYE, self.id, None)
    }

    /// Changement de tempo proposé à la session (tap, saisie) : la ligne de temps continue au
    /// nouveau tempo depuis maintenant et devient la plus récente.
    pub fn set_tempo(&mut self, bpm: f64, now: i64) -> Vec<Out> {
        let ghost = self.ghost(now);
        self.session.timeline = self.session.timeline.with_tempo(bpm, ghost);
        self.next_alive = now + ALIVE_PERIOD;
        vec![Out::Multicast(self.alive())]
    }

    /// Message de découverte reçu de `from`.
    pub fn on_discovery(&mut self, data: &[u8], from: SocketAddr, now: i64) -> Vec<Out> {
        let mut out = Vec::new();
        let Some(st) = decode_discovery(data) else { return out };
        if st.node == self.id {
            return out;
        }
        match st.kind {
            BYEBYE => self.peers.retain(|p| p.node != st.node),
            ALIVE | RESPONSE => {
                if st.kind == ALIVE {
                    out.push(Out::To(from, encode_discovery(RESPONSE, self.id, Some((&self.session.id, &self.session.timeline, self.endpoint)))));
                }
                let (Some(session), Some(timeline)) = (st.session, st.timeline) else { return out };
                let expires = now + st.ttl.max(1) as i64 * 1_000_000;
                match self.peers.iter_mut().find(|p| p.node == st.node) {
                    Some(p) => {
                        p.session = session;
                        p.timeline = timeline;
                        p.endpoint = st.endpoint;
                        p.expires = expires;
                    }
                    None => {
                        trace(|| format!("nouveau participant {} (session {}) depuis {from}", sid(&st.node), sid(&session)));
                        self.peers.push(Peer { node: st.node, session, timeline, endpoint: st.endpoint, expires })
                    }
                }
                if session == self.session.id {
                    // la ligne de temps la plus récente l'emporte
                    if timeline.beat_origin > self.session.timeline.beat_origin {
                        self.session.timeline = timeline;
                    }
                } else {
                    out.extend(self.consider(session, st.endpoint, now));
                }
            }
            _ => {}
        }
        out
    }

    /// Une autre session est en vue : la mesurer (une à la fois), sauf si écartée récemment.
    fn consider(&mut self, session: [u8; 8], endpoint: Option<SocketAddrV4>, now: i64) -> Vec<Out> {
        let recent = self.rejected.iter().any(|(s, until)| *s == session && now < *until);
        match endpoint {
            Some(ep) if self.measuring.is_none() && !recent => self.measure(session, ep, now),
            _ => Vec::new(),
        }
    }

    fn measure(&mut self, session: [u8; 8], endpoint: SocketAddrV4, now: i64) -> Vec<Out> {
        trace(|| format!("mesure de la session {} ({endpoint})", sid(&session)));
        self.measuring = Some(Measurement { session, endpoint, samples: Vec::with_capacity(SAMPLES * 2 + 2), prev_ghost: 0, sent_at: now, timeouts: 0 });
        vec![Out::To(SocketAddr::V4(endpoint), ping(now, 0))]
    }

    /// Message de mesure reçu de `from` (ping à qui on répond, ou pong de notre mesure).
    pub fn on_measure(&mut self, data: &[u8], from: SocketAddr, now: i64) -> Vec<Out> {
        if data.len() < 9 || data[..8] != MEASURE {
            return Vec::new();
        }
        let payload = &data[9..];
        match data[8] {
            PING if payload.len() <= 256 => {
                // pong : notre session, notre temps fantôme, puis le contenu du ping tel quel
                let mut out = Vec::with_capacity(64 + payload.len());
                out.extend_from_slice(&MEASURE);
                out.push(PONG);
                entry(&mut out, b"sess", &self.session.id);
                entry(&mut out, b"__gt", &self.ghost(now).to_be_bytes());
                out.extend_from_slice(payload);
                vec![Out::To(from, out)]
            }
            PONG => self.on_pong(payload, now),
            _ => Vec::new(),
        }
    }

    fn on_pong(&mut self, payload: &[u8], now: i64) -> Vec<Out> {
        let Some(m) = self.measuring.as_mut() else { return Vec::new() };
        let (mut session, mut gt, mut pgt, mut ht) = (None, 0i64, 0i64, 0i64);
        for (k, v) in entries(payload) {
            if k == key(b"sess") && v.len() >= 8 {
                let mut s = [0u8; 8];
                s.copy_from_slice(&v[..8]);
                session = Some(s);
            } else if k == key(b"__gt") {
                gt = i64_at(v, 0).unwrap_or(0);
            } else if k == key(b"_pgt") {
                pgt = i64_at(v, 0).unwrap_or(0);
            } else if k == key(b"__ht") {
                ht = i64_at(v, 0).unwrap_or(0);
            }
        }
        if session != Some(m.session) {
            return Vec::new();
        }
        if gt != 0 && ht != 0 {
            m.samples.push(gt as f64 - (ht as f64 + now as f64) * 0.5);
            if pgt != 0 {
                m.samples.push((gt as f64 + pgt as f64) * 0.5 - ht as f64);
            }
        }
        m.prev_ghost = gt;
        m.timeouts = 0;
        if m.samples.len() > SAMPLES {
            let mut s = std::mem::take(&mut m.samples);
            s.sort_by(f64::total_cmp);
            let intercept = s[s.len() / 2].round() as i64;
            let session = m.session;
            self.measuring = None;
            return self.measured(session, intercept, now);
        }
        m.sent_at = now;
        let next = ping(now, gt);
        vec![Out::To(SocketAddr::V4(m.endpoint), next)]
    }

    /// Mesure réussie : rejoindre cette session si elle est plus ancienne que la nôtre.
    fn measured(&mut self, session: [u8; 8], intercept: i64, now: i64) -> Vec<Out> {
        if session == self.session.id {
            // nouvelle mesure de notre session : on corrige la dérive
            self.session.intercept = intercept;
            self.synced = true;
            return Vec::new();
        }
        let ours = self.ghost(now);
        let theirs = now + intercept;
        let diff = theirs - ours;
        trace(|| format!("session {} mesurée : écart {:.3} s", sid(&session), diff as f64 / 1e6));
        if diff > SESSION_EPS || (diff.abs() < SESSION_EPS && session < self.session.id) {
            let timeline = self.peers.iter().filter(|p| p.session == session).map(|p| p.timeline).max_by_key(|t| t.beat_origin);
            if let Some(timeline) = timeline {
                trace(|| format!("session {} rejointe", sid(&session)));
                self.session = Session { id: session, timeline, intercept };
                self.synced = true;
                self.rejected.clear();
                self.next_alive = now;
                self.next_remeasure = now + REMEASURE;
                return vec![Out::Multicast(self.alive())];
            }
        }
        self.rejected.push((session, now + REMEASURE));
        Vec::new()
    }

    /// À appeler souvent : annonces, délais de mesure, participants disparus, nouvelles mesures.
    pub fn poll(&mut self, now: i64) -> Vec<Out> {
        let mut out = Vec::new();
        if now >= self.next_alive {
            self.next_alive = now + ALIVE_PERIOD;
            out.push(Out::Multicast(self.alive()));
        }
        self.peers.retain(|p| now < p.expires);
        self.rejected.retain(|(_, until)| now < *until);
        let mut failed = false;
        if let Some(m) = self.measuring.as_mut() {
            if now - m.sent_at > PING_TIMEOUT {
                m.timeouts += 1;
                trace(|| format!("ping sans réponse après {} ms ({}e fois)", (now - m.sent_at) / 1000, m.timeouts));
                if m.timeouts > MAX_TIMEOUTS {
                    failed = true;
                } else {
                    m.sent_at = now;
                    out.push(Out::To(SocketAddr::V4(m.endpoint), ping(now, m.prev_ghost)));
                }
            }
        }
        if failed {
            if let Some(m) = self.measuring.take() {
                trace(|| format!("mesure de {} abandonnée ({} écarts reçus), nouvel essai dans 2 s", sid(&m.session), m.samples.len()));
                self.rejected.push((m.session, now + RETRY_FAILED));
            }
        }
        if self.measuring.is_none() {
            // une session en vue pas encore mesurée, ou la nôtre à remesurer
            let other = self.peers.iter().find(|p| p.session != self.session.id && p.endpoint.is_some() && !self.rejected.iter().any(|(s, _)| *s == p.session)).map(|p| (p.session, p.endpoint));
            if let Some((session, Some(ep))) = other {
                out.extend(self.measure(session, ep, now));
            } else if now >= self.next_remeasure {
                self.next_remeasure = now + REMEASURE;
                let own = self.peers.iter().find(|p| p.session == self.session.id && p.endpoint.is_some()).and_then(|p| p.endpoint);
                if let (Some(ep), true) = (own, self.session.id != self.id) {
                    out.extend(self.measure(self.session.id, ep, now));
                }
            }
        }
        out
    }
}

fn ping(now: i64, prev_ghost: i64) -> Vec<u8> {
    let mut out = Vec::with_capacity(40);
    out.extend_from_slice(&MEASURE);
    out.push(PING);
    entry(&mut out, b"__ht", &now.to_be_bytes());
    if prev_ghost != 0 {
        entry(&mut out, b"_pgt", &prev_ghost.to_be_bytes());
    }
    out
}

/// Identifiant aléatoire (sans dépendance : graine aléatoire de la table de hachage de Rust).
fn random_id() -> [u8; 8] {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(Instant::now().elapsed().as_nanos() ^ std::process::id() as u128);
    // lettres et chiffres, comme les identifiants de la bibliothèque d'Ableton
    let v = h.finish().to_le_bytes();
    v.map(|b| b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"[(b % 62) as usize])
}

/// Sockets Link : réception multicast (port partagé avec les autres logiciels Link de
/// l'ordinateur) et socket d'envoi / de mesure.
/// `ip` : interface utilisée ; la réception multicast écoute toutes les interfaces, sauf sur la
/// boucle locale (essais : pas d'alerte du pare-feu).
fn open_sockets(ip: Ipv4Addr) -> std::io::Result<(UdpSocket, UdpSocket)> {
    use socket2::{Domain, Protocol, Socket, Type};
    let multicast = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    multicast.set_reuse_address(true)?;
    let listen = if ip.is_loopback() { ip } else { Ipv4Addr::UNSPECIFIED };
    multicast.bind(&SocketAddr::from((listen, PORT)).into())?;
    multicast.join_multicast_v4(&MULTICAST, &ip)?;
    multicast.set_read_timeout(Some(Duration::from_millis(2)))?;
    let unicast = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    unicast.bind(&SocketAddr::from((ip, 0)).into())?;
    unicast.set_multicast_if_v4(&ip)?;
    unicast.set_multicast_loop_v4(true)?;
    unicast.set_multicast_ttl_v4(1)?;
    unicast.set_read_timeout(Some(Duration::from_millis(2)))?;
    Ok((multicast.into(), unicast.into()))
}

/// Interface réseau imposée pour Link (option `--link-ip`, essais sur la boucle locale).
pub static LINK_IP: std::sync::OnceLock<Ipv4Addr> = std::sync::OnceLock::new();

/// Fil Link : actif seulement quand la source du tempo est « Link ».
pub fn run(shared: &Shared) {
    let epoch = Instant::now();
    let host = || epoch.elapsed().as_micros() as i64;
    let mut active: Option<(Node, UdpSocket, UdpSocket)> = None;
    let mut applied_bpm = 0.0;
    let mut buf = [0u8; 1500];
    let mut next_retry = Instant::now();
    while !shared.quitting() {
        let wanted = lock(&shared.transport).source == ClockSource::Link;
        if !wanted {
            if let Some((node, _, unicast)) = active.take() {
                let _ = unicast.send_to(&node.byebye(), (MULTICAST, PORT));
                println!("[link] arrêté");
                *lock(&shared.link) = Default::default();
            }
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        if active.is_none() {
            if Instant::now() < next_retry {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            let ip = match (LINK_IP.get(), crate::web::lan_address()) {
                (Some(ip), _) => *ip,
                (None, Some(std::net::IpAddr::V4(ip))) => ip,
                _ => Ipv4Addr::LOCALHOST,
            };
            match open_sockets(ip) {
                Ok((multicast, unicast)) => {
                    let port = unicast.local_addr().map(|a| a.port()).unwrap_or(0);
                    let t = shared.transport();
                    let node = Node::new(random_id(), host(), t.bpm, t.beats, SocketAddrV4::new(ip, port));
                    applied_bpm = t.bpm;
                    println!("[link] actif sur {ip} (session {})", String::from_utf8_lossy(&node.id));
                    let mut st = lock(&shared.link);
                    st.enabled = true;
                    st.last_error.clear();
                    drop(st);
                    active = Some((node, multicast, unicast));
                }
                Err(e) => {
                    eprintln!("[link] réseau indisponible : {e} (nouvel essai dans 5 s)");
                    lock(&shared.link).last_error = format!("réseau Link : {e}");
                    next_retry = Instant::now() + Duration::from_secs(5);
                    continue;
                }
            }
        }
        let Some((node, multicast, unicast)) = active.as_mut() else { continue };
        let mut out = Vec::new();
        // paquets reçus (les sockets attendent au plus 2 ms chacune)
        for socket in [&*multicast, &*unicast] {
            while let Ok((n, from)) = socket.recv_from(&mut buf) {
                let data = &buf[..n];
                if data.starts_with(&DISCOVERY) {
                    out.extend(node.on_discovery(data, from, host()));
                } else if data.starts_with(&MEASURE) {
                    out.extend(node.on_measure(data, from, host()));
                }
            }
        }
        // tempo changé ici (tap, saisie) : proposé à la session
        let local_bpm = lock(&shared.transport).clock.bpm();
        if (local_bpm - applied_bpm).abs() > 1e-6 {
            out.extend(node.set_tempo(local_bpm, host()));
        }
        out.extend(node.poll(host()));
        for o in out {
            let _ = match o {
                Out::Multicast(data) => unicast.send_to(&data, (MULTICAST, PORT)),
                Out::To(to, data) => unicast.send_to(&data, to),
            };
        }
        // horloge maître : tempo de la session, phase alignée sur la mesure
        let now = host();
        let (bpm, session_beats) = (node.bpm(), node.beats_at(now));
        {
            let mut t = lock(&shared.transport);
            if (t.clock.bpm() - bpm).abs() > 1e-6 {
                t.clock.set_bpm(bpm);
            }
            applied_bpm = t.clock.bpm();
            if t.clock.is_running() {
                let ours = t.clock.beats();
                let target = closest_phase_match(ours, session_beats, QUANTUM);
                // au-delà de ~2 ms d'écart, on recale
                if (target - ours).abs() > 0.004 {
                    t.clock.seek(target.max(0.0));
                }
            }
        }
        let mut st = lock(&shared.link);
        st.peers = node.peer_count() as u32;
        st.bpm = bpm;
        st.synced = node.synced;
    }
    if let Some((node, _, unicast)) = active {
        let _ = unicast.send_to(&node.byebye(), (MULTICAST, PORT));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_roundtrip() {
        let tl = Timeline::new(124.0, 37.5, 1_000_000);
        let ep = SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 20), 54321);
        let msg = encode_discovery(ALIVE, *b"abcdefgh", Some((b"sessionX", &tl, ep)));
        assert_eq!(&msg[..8], b"_asdp_v\x01");
        assert_eq!(&msg[8..12], &[1, 5, 0, 0], "vivant, 5 s, groupe 0");
        assert_eq!(&msg[20..28], &[b't', b'm', b'l', b'n', 0, 0, 0, 24]);
        let st = decode_discovery(&msg).unwrap();
        assert_eq!(st.node, *b"abcdefgh");
        assert_eq!(st.session, Some(*b"sessionX"));
        assert_eq!(st.timeline, Some(tl));
        assert_eq!(st.endpoint, Some(ep));
        assert_eq!(tl.micros_per_beat, 483_871);
        assert!((tl.bpm() - 124.0).abs() < 1e-3);
        // tronqué ou étranger : ignoré sans planter
        for cut in 0..msg.len() {
            let _ = decode_discovery(&msg[..cut]);
        }
        assert!(decode_discovery(b"_asdp_v\x02aaaaaaaaaaaaaaaaaaaa").is_none());
    }

    #[test]
    fn phase_and_tempo_changes() {
        assert_eq!(closest_phase_match(10.0, 1.0, 4.0), 9.0);
        assert_eq!(closest_phase_match(10.0, 3.5, 4.0), 11.5);
        let tl = Timeline::new(120.0, 0.0, 0);
        assert!((tl.beats_at(2_000_000) - 4.0).abs() < 1e-9);
        let faster = tl.with_tempo(140.0, 2_000_000);
        assert!((faster.beats_at(2_000_000) - 4.0).abs() < 1e-6, "pas de saut au changement");
        assert!(faster.beat_origin > tl.beat_origin, "la nouvelle ligne de temps est la plus récente");
    }

    /// Deux participants sur de vraies sockets (boucle locale) : port multicast partagé, annonces,
    /// mesure, session commune. `cargo test -p arklight-live-engine -- --ignored link`
    #[test]
    #[ignore]
    fn real_sockets_on_loopback() {
        let ip = Ipv4Addr::LOCALHOST;
        let (ma, ua) = open_sockets(ip).expect("sockets A");
        let (mb, ub) = open_sockets(ip).expect("sockets B (port partagé)");
        let epoch = Instant::now();
        let host = || epoch.elapsed().as_micros() as i64;
        let ep = |u: &UdpSocket| match u.local_addr() {
            Ok(SocketAddr::V4(a)) => a,
            _ => panic!(),
        };
        let mut a = Node::new(*b"AAAAAAAA", host() - 50_000_000, 128.0, 0.0, ep(&ua));
        let mut b = Node::new(*b"BBBBBBBB", host(), 90.0, 0.0, ep(&ub));
        let mut buf = [0u8; 1500];
        let end = Instant::now() + Duration::from_secs(4);
        while Instant::now() < end && b.session.id != a.session.id {
            for (node, m, u) in [(&mut a, &ma, &ua), (&mut b, &mb, &ub)] {
                let mut out = node.poll(host());
                for s in [m, u] {
                    while let Ok((n, from)) = s.recv_from(&mut buf) {
                        let d = &buf[..n];
                        out.extend(if d.starts_with(&DISCOVERY) { node.on_discovery(d, from, host()) } else { node.on_measure(d, from, host()) });
                    }
                }
                for o in out {
                    let _ = match o {
                        Out::Multicast(d) => u.send_to(&d, (MULTICAST, PORT)),
                        Out::To(to, d) => u.send_to(&d, to),
                    };
                }
            }
        }
        assert_eq!(b.session.id, a.session.id, "B a rejoint A par le réseau");
        assert!((b.bpm() - 128.0).abs() < 1e-3);
        assert!((a.beats_at(host()) - b.beats_at(host())).abs() < 0.01);
    }

    /// Deux participants en mémoire, horloges sans rapport, 1 ms de trajet : le second rejoint
    /// la session du premier (plus ancienne) et prend son tempo et sa phase.
    #[test]
    fn second_peer_joins_older_session() {
        let ep_a = SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 1), 40001);
        let ep_b = SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 2), 40002);
        // horloges : A a démarré il y a 100 s, B il y a 3 s, sur des bases différentes
        let host_a = |t: i64| t + 100_000_000;
        let host_b = |t: i64| t + 3_000_000 + 777_777;
        let mut a = Node::new(*b"AAAAAAAA", host_a(-60_000_000), 128.0, 0.0, ep_a);
        let mut b = Node::new(*b"BBBBBBBB", host_b(0), 95.0, 2.25, ep_b);
        assert_ne!(a.session.id, b.session.id);
        // file des paquets : (arrivée, vers A ?, données, expéditeur)
        let mut queue: Vec<(i64, bool, Vec<u8>, SocketAddr)> = Vec::new();
        let send = |queue: &mut Vec<(i64, bool, Vec<u8>, SocketAddr)>, t: i64, from_a: bool, outs: Vec<Out>| {
            let from = SocketAddr::V4(if from_a { ep_a } else { ep_b });
            for o in outs {
                let data = match o {
                    Out::Multicast(d) | Out::To(_, d) => d,
                };
                queue.push((t + 1_000, !from_a, data, from));
            }
        };
        for t in (0..3_000_000i64).step_by(500) {
            let due: Vec<_> = queue.iter().filter(|q| q.0 <= t).cloned().collect();
            queue.retain(|q| q.0 > t);
            for (_, to_a, data, from) in due {
                let (node, now) = if to_a { (&mut a, host_a(t)) } else { (&mut b, host_b(t)) };
                let outs = if data.starts_with(&DISCOVERY) { node.on_discovery(&data, from, now) } else { node.on_measure(&data, from, now) };
                send(&mut queue, t, to_a, outs);
            }
            let outs = a.poll(host_a(t));
            send(&mut queue, t, true, outs);
            let outs = b.poll(host_b(t));
            send(&mut queue, t, false, outs);
        }
        assert_eq!(b.session.id, a.session.id, "B a rejoint la session de A");
        assert_eq!(a.session.id, *b"AAAAAAAA");
        let t = 3_000_000;
        assert!((b.bpm() - 128.0).abs() < 1e-3);
        let (ba, bb) = (a.beats_at(host_a(t)), b.beats_at(host_b(t)));
        assert!((ba - bb).abs() < 0.001, "même temps de session : {ba} / {bb}");
        assert_eq!((a.peer_count(), b.peer_count()), (1, 1));
        // B change de tempo : A le suit, sans saut de phase
        let outs = b.set_tempo(140.0, host_b(t));
        for o in outs {
            let (Out::Multicast(d) | Out::To(_, d)) = o;
            a.on_discovery(&d, SocketAddr::V4(ep_b), host_a(t + 1_000));
        }
        assert!((a.bpm() - 140.0).abs() < 1e-3);
        assert!((a.beats_at(host_a(t + 1_000)) - b.beats_at(host_b(t + 1_000))).abs() < 0.001);
    }

    /// A est occupé (démarrage, minuteur Windows grossier) et ne répond pas aux pings pendant
    /// la première mesure de B : la mesure échoue. B doit réessayer vite et rejoindre A, pas
    /// écarter sa session pendant 30 s.
    #[test]
    fn failed_measurement_is_retried_soon() {
        let ep_a = SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 1), 40001);
        let ep_b = SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 2), 40002);
        let mut a = Node::new(*b"AAAAAAAA", 0, 124.0, 0.0, ep_a);
        let mut b = Node::new(*b"BBBBBBBB", 3_000_000, 100.0, 0.0, ep_b);
        let busy_until = 4_000_000;
        let mut queue: Vec<(i64, bool, Vec<u8>, SocketAddr)> = Vec::new();
        let send = |queue: &mut Vec<(i64, bool, Vec<u8>, SocketAddr)>, t: i64, from_a: bool, outs: Vec<Out>| {
            let from = SocketAddr::V4(if from_a { ep_a } else { ep_b });
            for o in outs {
                let (Out::Multicast(d) | Out::To(_, d)) = o;
                queue.push((t + 1_000, !from_a, d, from));
            }
        };
        // B arrive 3 s après A ; 8 s ensuite pour se rejoindre (comme la validation V5)
        for t in (3_000_000..11_000_000i64).step_by(500) {
            let due: Vec<_> = queue.iter().filter(|q| q.0 <= t).cloned().collect();
            queue.retain(|q| q.0 > t);
            for (_, to_a, data, from) in due {
                if to_a && t < busy_until && data.starts_with(&MEASURE) {
                    continue; // ping perdu : A ne répond pas encore
                }
                let node = if to_a { &mut a } else { &mut b };
                let outs = if data.starts_with(&DISCOVERY) { node.on_discovery(&data, from, t) } else { node.on_measure(&data, from, t) };
                send(&mut queue, t, to_a, outs);
            }
            let outs = a.poll(t);
            send(&mut queue, t, true, outs);
            let outs = b.poll(t);
            send(&mut queue, t, false, outs);
        }
        assert_eq!(b.session.id, *b"AAAAAAAA", "B a rejoint la session de A après une mesure ratée");
        assert_eq!((a.peer_count(), b.peer_count()), (1, 1));
        assert!((b.bpm() - 124.0).abs() < 1e-3);
    }
}
