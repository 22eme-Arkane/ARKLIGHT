//! OSC en entrée (UDP) : TouchOSC, Open Stage Control, ou le logiciel d'un autre (cahier des
//! charges, « déclenchements croisés »). Chaque message devient une action du moteur ;
//! un message inconnu est ignoré.
//!
//! Adresses (un bouton envoie 1 à l'appui et 0 au relâché : seul l'appui déclenche, sauf pour
//! strobe et flash qui suivent le bouton) :
//!
//! | Adresse | Argument | Action |
//! |---|---|---|
//! | `/arklight/play`, `/pause`, `/toggle_play`, `/stop`, `/tap` | | transport |
//! | `/arklight/bpm` | tempo | tempo |
//! | `/arklight/nudge` | delta | tempo ± delta |
//! | `/arklight/blackout` | 1 / 0 (rien : bascule) | noir général |
//! | `/arklight/scene/N` | | lance la scène N (1 = la première) |
//! | `/arklight/slot/PISTE/N` | | lance la case de la piste PISTE dans la scène N |
//! | `/arklight/stop_track/PISTE`, `/arklight/stop_all` | | arrêts |
//! | `/arklight/timeline`, `/arklight/timeline/PISTE` | | retour à la timeline |
//! | `/arklight/quantize/none|beat|bar|four_bars` | | quantification |
//! | `/arklight/master/video`, `/arklight/master/light` | 0..1 | masters |
//! | `/arklight/level/PISTE` | 0..1 | niveau d'une piste (console) |
//! | `/arklight/strobe`, `/arklight/flash` | 1 / 0 | maintenus |
//! | `/arklight/record` | 1 / 0 | enregistrement vers la timeline |
//! | `/arklight/macro/N` | | lance la macro N (1 = la première) |

use crate::actions;
use crate::shared::{Shared, lock};
use arklight_live_protocol::show::{Quantize, Show};
use arklight_live_protocol::{Action, Master};
use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

/// Port OSC (celui de TouchOSC par défaut).
pub const DEFAULT_PORT: u16 = 8000;

#[derive(Debug, Clone, PartialEq)]
pub enum OscArg {
    Int(i32),
    Float(f32),
    Str(String),
    Bool(bool),
}

impl OscArg {
    fn number(&self) -> Option<f64> {
        match self {
            OscArg::Int(i) => Some(*i as f64),
            OscArg::Float(f) => Some(*f as f64).filter(|v| v.is_finite()),
            OscArg::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            OscArg::Str(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OscMessage {
    pub address: String,
    pub args: Vec<OscArg>,
}

pub fn run(shared: &Shared, addr: SocketAddr) {
    let mut warned = false;
    while !shared.quitting() {
        match UdpSocket::bind(addr).and_then(|s| s.set_read_timeout(Some(Duration::from_millis(200))).map(|_| s)) {
            Ok(socket) => {
                println!("[osc] écoute sur {addr}");
                {
                    let mut r = lock(&shared.remote);
                    r.osc = addr.to_string();
                    r.last_error.clear();
                }
                listen(shared, &socket);
            }
            Err(e) => {
                if !warned {
                    eprintln!("[osc] écoute impossible sur {addr} : {e} (nouvel essai toutes les 10 s)");
                    warned = true;
                }
                lock(&shared.remote).last_error = format!("OSC {addr} : {e}");
                // port pris par un autre logiciel : on réessaie plus tard
                for _ in 0..50 {
                    if shared.quitting() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
    }
}

fn listen(shared: &Shared, socket: &UdpSocket) {
    let mut buf = vec![0u8; 65536];
    while !shared.quitting() {
        let Ok((n, _from)) = socket.recv_from(&mut buf) else { continue };
        let messages = parse_packet(&buf[..n]);
        if messages.is_empty() {
            continue;
        }
        let show = shared.prepared();
        for m in &messages {
            for a in to_actions(&show.show, m, shared.transport().blackout) {
                actions::apply_remote(shared, &a);
            }
        }
        lock(&shared.remote).osc_messages += messages.len() as u64;
    }
}

/// Lit un paquet OSC (message ou bundle, imbriqués) ; ce qui est illisible est ignoré.
pub fn parse_packet(data: &[u8]) -> Vec<OscMessage> {
    let mut out = Vec::new();
    parse_into(data, &mut out, 0);
    out
}

fn parse_into(data: &[u8], out: &mut Vec<OscMessage>, depth: usize) {
    if depth > 8 || out.len() > 256 {
        return;
    }
    if data.starts_with(b"#bundle\0") {
        // #bundle, repère de temps (8 octets), puis éléments précédés de leur taille
        let mut at = 16;
        while at + 4 <= data.len() {
            let size = u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) as usize;
            at += 4;
            let Some(element) = data.get(at..at.saturating_add(size)) else { return };
            parse_into(element, out, depth + 1);
            at += size;
        }
        return;
    }
    if let Some(m) = parse_message(data) {
        out.push(m);
    }
}

/// Chaîne OSC : terminée par un zéro, complétée à un multiple de 4 octets.
fn read_str(data: &[u8], at: &mut usize) -> Option<String> {
    let rest = data.get(*at..)?;
    let end = rest.iter().position(|&b| b == 0)?;
    let s = String::from_utf8_lossy(&rest[..end]).into_owned();
    *at += (end + 4) & !3;
    Some(s)
}

fn read_4(data: &[u8], at: &mut usize) -> Option<[u8; 4]> {
    let b = data.get(*at..*at + 4)?;
    *at += 4;
    Some([b[0], b[1], b[2], b[3]])
}

fn parse_message(data: &[u8]) -> Option<OscMessage> {
    let mut at = 0;
    let address = read_str(data, &mut at)?;
    if !address.starts_with('/') {
        return None;
    }
    let mut args = Vec::new();
    // sans type (vieux clients) : message sans argument
    let tags = if at < data.len() { read_str(data, &mut at)? } else { ",".into() };
    for tag in tags.chars().skip(1) {
        let arg = match tag {
            'i' => OscArg::Int(i32::from_be_bytes(read_4(data, &mut at)?)),
            'f' => OscArg::Float(f32::from_be_bytes(read_4(data, &mut at)?)),
            's' | 'S' => OscArg::Str(read_str(data, &mut at)?),
            'T' => OscArg::Bool(true),
            'F' => OscArg::Bool(false),
            'd' => {
                let a = read_4(data, &mut at)?;
                let b = read_4(data, &mut at)?;
                OscArg::Float(f64::from_be_bytes([a[0], a[1], a[2], a[3], b[0], b[1], b[2], b[3]]) as f32)
            }
            'h' => {
                let a = read_4(data, &mut at)?;
                let b = read_4(data, &mut at)?;
                OscArg::Int(i64::from_be_bytes([a[0], a[1], a[2], a[3], b[0], b[1], b[2], b[3]]).clamp(i32::MIN as i64, i32::MAX as i64) as i32)
            }
            // types sans donnée (nil, infini) : ignorés ; autres : on s'arrête là
            'N' | 'I' => continue,
            _ => break,
        };
        args.push(arg);
    }
    Some(OscMessage { address, args })
}

/// Actions d'un message OSC (vide : message inconnu ou bouton relâché).
pub fn to_actions(show: &Show, m: &OscMessage, blackout: bool) -> Vec<Action> {
    let value = m.args.first().and_then(OscArg::number);
    // bouton : l'appui (ou un message sans argument) déclenche, le relâché non
    let pressed = value.is_none_or(|v| v > 0.5);
    let parts: Vec<&str> = m.address.trim_start_matches('/').split('/').collect();
    let Some((&"arklight", rest)) = parts.split_first() else { return Vec::new() };
    let scene_id = |n: &str| n.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|i| show.scenes.get(i)).map(|s| s.id.clone());
    let trigger = |a: Action| if pressed { vec![a] } else { Vec::new() };
    match rest {
        ["play"] => trigger(Action::Play),
        ["pause"] => trigger(Action::Pause),
        ["toggle_play"] => trigger(Action::TogglePlay),
        ["stop"] => trigger(Action::Stop),
        ["tap"] => trigger(Action::Tap),
        ["resync"] => trigger(Action::Resync),
        ["bpm"] => value.map(|bpm| vec![Action::SetBpm { bpm }]).unwrap_or_default(),
        ["nudge"] => value.map(|delta| vec![Action::NudgeBpm { delta }]).unwrap_or_default(),
        ["blackout"] => vec![Action::SetBlackout { on: value.map_or(!blackout, |v| v > 0.5) }],
        ["scene", n] => scene_id(n).map(|scene| trigger(Action::LaunchScene { scene })).unwrap_or_default(),
        ["slot", track, n] => {
            let slot = scene_id(n).and_then(|scene| show.slot_at(track, &scene).map(|s| s.id.clone()));
            slot.map(|slot| trigger(Action::LaunchSlot { slot })).unwrap_or_default()
        }
        ["stop_track", track] => trigger(Action::StopTrack { track: track.to_string() }),
        ["stop_all"] => trigger(Action::StopAll),
        ["timeline"] => trigger(Action::ReturnToTimeline { track: None }),
        ["timeline", track] => trigger(Action::ReturnToTimeline { track: Some(track.to_string()) }),
        ["quantize", key] => Quantize::from_key(key).map(|quantize| trigger(Action::SetQuantize { quantize })).unwrap_or_default(),
        ["master", "video"] => value.map(|value| vec![Action::SetMaster { master: Master::Video, value }]).unwrap_or_default(),
        ["master", "light"] => value.map(|value| vec![Action::SetMaster { master: Master::Light, value }]).unwrap_or_default(),
        ["master", "crossfade"] | ["crossfade"] => value.map(|value| vec![Action::SetMaster { master: Master::Crossfade, value }]).unwrap_or_default(),
        ["level", track] => value.map(|value| vec![Action::SetTrackLevel { track: track.to_string(), value }]).unwrap_or_default(),
        ["strobe"] => vec![Action::SetStrobe { on: pressed }],
        ["flash"] => vec![Action::SetFlash { on: pressed }],
        ["record"] => vec![Action::SetRecord { on: pressed }],
        ["macro", n] => n.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|i| show.macros.get(i)).map(|m| trigger(Action::RunMacro { id: m.id.clone() })).unwrap_or_default(),
        ["audio_filter"] => vec![Action::SetAudioFilter { on: pressed }],
        ["video_output"] => vec![Action::SetVideoOutput { on: pressed }],
        ["autopilot"] => vec![Action::SetAutopilot { on: pressed, phrase_bars: None }],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arklight_live_protocol::show::{ClipContent, CueEffect, LightCue, LiveSlot, Scene};

    /// Message OSC encodé (comme TouchOSC).
    fn osc(address: &str, value: Option<f32>) -> Vec<u8> {
        let pad = |s: &str| {
            let mut b = s.as_bytes().to_vec();
            b.push(0);
            while b.len() % 4 != 0 {
                b.push(0);
            }
            b
        };
        let mut out = pad(address);
        match value {
            Some(v) => {
                out.extend(pad(",f"));
                out.extend(v.to_be_bytes());
            }
            None => out.extend(pad(",")),
        }
        out
    }

    fn show() -> Show {
        let mut s = Show::empty("t");
        s.scenes = vec![Scene { id: "s1".into(), name: "A".into(), pattern: None }, Scene { id: "s2".into(), name: "B".into(), pattern: None }];
        let cue = ClipContent::Light(LightCue { name: "q".into(), fixtures: vec![], color: [1.0; 3], intensity: 1.0, effect: CueEffect::Static, fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: Default::default(), channels: Vec::new(), groups: Vec::new() });
        s.live = vec![LiveSlot { id: "g1".into(), track: "L1".into(), scene: "s2".into(), content: cue }];
        s
    }

    #[test]
    fn touchosc_buttons() {
        let show = show();
        let m = &parse_packet(&osc("/arklight/scene/2", Some(1.0)))[0];
        assert_eq!(to_actions(&show, m, false), vec![Action::LaunchScene { scene: "s2".into() }]);
        let released = &parse_packet(&osc("/arklight/scene/2", Some(0.0)))[0];
        assert!(to_actions(&show, released, false).is_empty(), "le relâché ne relance pas");
        let m = &parse_packet(&osc("/arklight/slot/L1/2", None))[0];
        assert_eq!(to_actions(&show, m, false), vec![Action::LaunchSlot { slot: "g1".into() }]);
        let m = &parse_packet(&osc("/arklight/master/light", Some(0.25)))[0];
        assert_eq!(to_actions(&show, m, false), vec![Action::SetMaster { master: Master::Light, value: 0.25 }]);
        let m = &parse_packet(&osc("/arklight/flash", Some(0.0)))[0];
        assert_eq!(to_actions(&show, m, false), vec![Action::SetFlash { on: false }]);
        let m = &parse_packet(&osc("/arklight/blackout", None))[0];
        assert_eq!(to_actions(&show, m, true), vec![Action::SetBlackout { on: false }], "sans argument : bascule");
        let mut with_macro = show.clone();
        with_macro.macros.push(arklight_live_protocol::show::Macro { id: "m7".into(), name: "Final".into(), steps: Vec::new() });
        let m = &parse_packet(&osc("/arklight/macro/1", None))[0];
        assert_eq!(to_actions(&with_macro, m, false), vec![Action::RunMacro { id: "m7".into() }]);
        // inconnus : rien
        for a in ["/arklight/scene/9", "/arklight/slot/V1/2", "/autre/play", "/arklight/quantize/x", "/arklight/macro/1"] {
            assert!(to_actions(&show, &parse_packet(&osc(a, Some(1.0)))[0], false).is_empty(), "{a}");
        }
    }

    #[test]
    fn bundles_and_garbage() {
        let a = osc("/arklight/tap", None);
        let b = osc("/arklight/bpm", Some(128.0));
        let mut bundle = b"#bundle\0".to_vec();
        bundle.extend([0, 0, 0, 0, 0, 0, 0, 1]);
        for m in [&a, &b] {
            bundle.extend((m.len() as u32).to_be_bytes());
            bundle.extend(m.iter());
        }
        let msgs = parse_packet(&bundle);
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[1].args, vec![OscArg::Float(128.0)]);
        // paquets abîmés : jamais de plantage
        assert!(parse_packet(b"").is_empty());
        assert!(parse_packet(b"pas osc").is_empty());
        assert!(parse_packet(&bundle[..bundle.len() - 3]).len() <= 2);
        assert!(parse_packet(&[b'/', b'a', 0, 0, b',', b'f', 0, 0, 1]).iter().all(|m| m.args.is_empty()));
        for cut in 0..b.len() {
            let _ = parse_packet(&b[..cut]);
        }
    }
}
