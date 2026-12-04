//! Liaison avec d'autres logiciels (V5, cahier des charges « Ouverture ») :
//!
//! - **sortie OSC** vers les destinations du show (`network.osc_out`) : chaque temps
//!   (`/arklight/beat` n), chaque mesure (`/arklight/bar` n), le tempo (`/arklight/bpm` f, à chaque
//!   changement et toutes les secondes), les scènes lancées (`/arklight/scene/N`) — un deuxième
//!   ARKLIGHT ou le logiciel d'un autre peut ainsi suivre ou se déclencher en même temps ;
//! - **entrée Art-Net** : les univers du show `network.artnet_in` envoyés par un autre logiciel
//!   sont reçus et fusionnés à la sortie (HTP, voir la boucle DMX) ; nos propres trames sont
//!   ignorées.

use crate::shared::{Shared, lock};
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

/// Message OSC : adresse et un argument (entier ou flottant).
pub enum OscValue {
    Int(i32),
    Float(f32),
    None,
}

pub fn encode_osc(address: &str, value: OscValue, out: &mut Vec<u8>) {
    out.clear();
    let pad = |out: &mut Vec<u8>| {
        out.push(0);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    };
    out.extend_from_slice(address.as_bytes());
    pad(out);
    match value {
        OscValue::Int(v) => {
            out.extend_from_slice(b",i");
            pad(out);
            out.extend_from_slice(&v.to_be_bytes());
        }
        OscValue::Float(v) => {
            out.extend_from_slice(b",f");
            pad(out);
            out.extend_from_slice(&v.to_be_bytes());
        }
        OscValue::None => {
            out.push(b',');
            pad(out);
        }
    }
}

/// Fil de la sortie OSC.
pub fn osc_out(shared: &Shared) {
    let mut socket: Option<UdpSocket> = None;
    let mut targets: Vec<SocketAddr> = Vec::new();
    let mut rev = u64::MAX;
    let mut last_beat: Option<i64> = None;
    let mut last_bpm = 0.0;
    let mut bpm_at = Instant::now();
    let mut buf = Vec::with_capacity(64);
    while !shared.quitting() {
        std::thread::sleep(Duration::from_millis(2));
        let show = shared.prepared();
        if show.rev != rev {
            rev = show.rev;
            targets = show.show.network.osc_out.iter().filter_map(|t| t.parse().ok()).collect();
            lock(&shared.network).osc_out = targets.iter().map(|t| t.to_string()).collect();
        }
        let events: Vec<String> = std::mem::take(&mut *lock(&shared.osc_events));
        if targets.is_empty() {
            continue;
        }
        if socket.is_none() {
            match UdpSocket::bind("0.0.0.0:0") {
                Ok(s) => socket = Some(s),
                Err(e) => {
                    lock(&shared.network).last_error = format!("sortie OSC : {e}");
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
            }
        }
        let Some(s) = &socket else { continue };
        let mut sent = 0u64;
        let mut send = |buf: &[u8]| {
            for t in &targets {
                if s.send_to(buf, t).is_ok() {
                    sent += 1;
                }
            }
        };
        let t = shared.transport();
        let bar_len = show.show.beats_per_bar.max(1) as i64;
        if t.playing {
            let b = t.beats.floor() as i64;
            if last_beat != Some(b) {
                last_beat = Some(b);
                encode_osc("/arklight/beat", OscValue::Int(b as i32), &mut buf);
                send(&buf);
                if b.rem_euclid(bar_len) == 0 {
                    encode_osc("/arklight/bar", OscValue::Int((b / bar_len) as i32 + 1), &mut buf);
                    send(&buf);
                }
            }
        } else {
            last_beat = None;
        }
        if (t.bpm - last_bpm).abs() > 0.005 || bpm_at.elapsed() > Duration::from_secs(1) {
            last_bpm = t.bpm;
            bpm_at = Instant::now();
            encode_osc("/arklight/bpm", OscValue::Float(t.bpm as f32), &mut buf);
            send(&buf);
        }
        for e in events {
            encode_osc(&e, OscValue::None, &mut buf);
            send(&buf);
        }
        if sent > 0 {
            lock(&shared.network).osc_sent += sent;
        }
    }
}

/// Fil de l'entrée Art-Net : écoute `ip`:6454 quand le show attend des univers.
pub fn artnet_in(shared: &Shared, ip: std::net::IpAddr) {
    let mut socket: Option<UdpSocket> = None;
    let mut buf = [0u8; 1024];
    let mut retry = Instant::now();
    while !shared.quitting() {
        let wanted: Vec<u16> = shared.prepared().show.network.artnet_in.clone();
        if wanted.is_empty() {
            if socket.take().is_some() {
                lock(&shared.network).artnet_in.clear();
            }
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        if socket.is_none() {
            if Instant::now() < retry {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            match bind_shared(ip) {
                Ok(s) => {
                    println!("[art-net] entrée {ip}:{} : univers {:?}", arklight_net::artnet::PORT, wanted);
                    socket = Some(s);
                }
                Err(e) => {
                    lock(&shared.network).last_error = format!("entrée Art-Net {ip} : {e}");
                    retry = Instant::now() + Duration::from_secs(3);
                    continue;
                }
            }
        }
        lock(&shared.network).artnet_in = wanted.clone();
        let Some(s) = &socket else { continue };
        let Ok((n, from)) = s.recv_from(&mut buf) else { continue };
        // nos propres trames (même port d'envoi) : ignorées
        if from.port() == shared.artnet_out_port() {
            continue;
        }
        let d = &buf[..n];
        if n < 18 || &d[..8] != b"Art-Net\0" || d[8..10] != [0x00, 0x50] {
            continue;
        }
        let universe = d[14] as u16 | ((d[15] as u16) << 8);
        if !wanted.contains(&universe) {
            continue;
        }
        let len = ((d[16] as usize) << 8 | d[17] as usize).min(512).min(n - 18);
        let mut data = [0u8; 512];
        data[..len].copy_from_slice(&d[18..18 + len]);
        shared.store_artnet_in(universe, data);
        lock(&shared.network).artnet_received += 1;
    }
}

/// Fil de l'entrée sACN (E1.31) : rejoint les groupes multicast des univers du show
/// `network.sacn_in` sur l'interface `ip`, et fusionne leurs données comme l'Art-Net reçu.
pub fn sacn_in(shared: &Shared, ip: std::net::IpAddr) {
    use arklight_net::sacn;
    let iface = match ip {
        std::net::IpAddr::V4(v4) => v4,
        std::net::IpAddr::V6(_) => std::net::Ipv4Addr::UNSPECIFIED,
    };
    let mut socket: Option<UdpSocket> = None;
    let mut joined: Vec<u16> = Vec::new();
    let mut buf = [0u8; 1144];
    let mut retry = Instant::now();
    while !shared.quitting() {
        let wanted: Vec<u16> = shared.prepared().show.network.sacn_in.iter().copied().filter(|u| (1..=63999).contains(u)).collect();
        if wanted.is_empty() {
            if socket.take().is_some() {
                joined.clear();
                lock(&shared.network).sacn_in.clear();
            }
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        if socket.is_none() {
            if Instant::now() < retry {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            match bind_port(ip, sacn::PORT) {
                Ok(s) => {
                    println!("[sacn] entrée {ip}:{} : univers {:?}", sacn::PORT, wanted);
                    socket = Some(s);
                }
                Err(e) => {
                    lock(&shared.network).last_error = format!("entrée sACN {ip} : {e}");
                    retry = Instant::now() + Duration::from_secs(3);
                    continue;
                }
            }
        }
        let Some(s) = &socket else { continue };
        // groupes multicast : ceux des univers voulus, et plus les autres
        for u in &wanted {
            if !joined.contains(u) && s.join_multicast_v4(&sacn::multicast_group(*u), &iface).is_ok() {
                joined.push(*u);
            }
        }
        joined.retain(|u| {
            let keep = wanted.contains(u);
            if !keep {
                let _ = s.leave_multicast_v4(&sacn::multicast_group(*u), &iface);
            }
            keep
        });
        lock(&shared.network).sacn_in = wanted.clone();
        let Ok((n, _)) = s.recv_from(&mut buf) else { continue };
        if let Some(sacn::Packet::Dmx { universe, data, .. }) = sacn::parse(&buf[..n])
            && wanted.contains(&universe)
        {
            let mut frame = [0u8; 512];
            frame[..data.len()].copy_from_slice(data);
            shared.store_artnet_in(universe, frame);
            lock(&shared.network).sacn_received += 1;
        }
    }
}

/// Socket Art-Net partagée avec les autres logiciels de l'ordinateur (SO_REUSEADDR).
fn bind_shared(ip: std::net::IpAddr) -> std::io::Result<UdpSocket> {
    bind_port(ip, arklight_net::artnet::PORT)
}

/// Socket UDP partagée (SO_REUSEADDR) sur `ip`:`port`, lecture limitée à 200 ms.
fn bind_port(ip: std::net::IpAddr, port: u16) -> std::io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    s.bind(&SocketAddr::new(ip, port).into())?;
    s.set_read_timeout(Some(Duration::from_millis(200)))?;
    Ok(s.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Entrée sACN sur une vraie socket (boucle locale) : la trame reçue est fusionnée à la sortie.
    #[test]
    #[ignore]
    fn sacn_input_merges_into_the_output() {
        let shared = std::sync::Arc::new(Shared::new(120.0));
        shared.edit_show(|s| s.network.sacn_in = vec![7]).expect("show");
        let s2 = shared.clone();
        let t = std::thread::spawn(move || sacn_in(&s2, std::net::Ipv4Addr::LOCALHOST.into()));
        std::thread::sleep(Duration::from_millis(500));
        let sock = UdpSocket::bind("127.0.0.1:0").expect("socket");
        let mut data = [0u8; 512];
        data[9] = 201;
        let pkt = arklight_net::sacn::build(7, 100, 1, "essai", [3; 16], &data);
        let mut out = vec![(7u16, [0u8; 512])];
        for _ in 0..20 {
            let _ = sock.send_to(&pkt, ("127.0.0.1", arklight_net::sacn::PORT));
            std::thread::sleep(Duration::from_millis(100));
            shared.merge_artnet_in(&mut out);
            if out[0].1[9] == 201 {
                break;
            }
        }
        shared.request_quit();
        let _ = t.join();
        assert_eq!(out[0].1[9], 201, "trame sACN fusionnée");
        assert!(lock(&shared.network).sacn_received > 0);
    }

    #[test]
    fn osc_encoding_round_trips() {
        let mut buf = Vec::new();
        encode_osc("/arklight/beat", OscValue::Int(42), &mut buf);
        let m = crate::osc::parse_packet(&buf);
        assert_eq!(m[0].address, "/arklight/beat");
        assert_eq!(m[0].args, vec![crate::osc::OscArg::Int(42)]);
        encode_osc("/arklight/scene/2", OscValue::None, &mut buf);
        assert_eq!(buf.len() % 4, 0);
        assert!(crate::osc::parse_packet(&buf)[0].args.is_empty());
        encode_osc("/arklight/bpm", OscValue::Float(124.5), &mut buf);
        assert_eq!(crate::osc::parse_packet(&buf)[0].args, vec![crate::osc::OscArg::Float(124.5)]);
    }
}
