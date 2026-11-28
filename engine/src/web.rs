//! Interface tablette : page web servie par le moteur et WebSocket (RFC 6455), sans
//! installation sur la tablette. La page envoie les mêmes commandes JSON que l'interface
//! (`docs/PROTOCOLE.md`), limitées aux actions : une tablette ne peut ni charger un show ni
//! arrêter le moteur. Le moteur lui envoie l'état ~15 fois par seconde, et le show à chaque
//! nouvelle version.
//!
//! Un fil par tablette ; une tablette qui se déconnecte, se fige ou envoie n'importe quoi ne gêne
//! ni les autres ni le show.

use crate::actions;
use crate::shared::{Shared, lock};
use arklight_live_protocol::{Command, Message, encode};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Port de l'interface tablette.
pub const DEFAULT_PORT: u16 = 47811;
/// Tablettes connectées en même temps, au plus.
const MAX_CLIENTS: usize = 16;
/// Intervalle d'envoi de l'état (~15 par seconde : assez pour l'affichage, léger en Wi-Fi).
const STATE_PERIOD: Duration = Duration::from_millis(66);
/// Taille maximale d'un message reçu.
const MAX_MESSAGE: usize = 1 << 20;

const PAGE: &str = include_str!("../web/tablette.html");

static CLIENTS: AtomicUsize = AtomicUsize::new(0);

pub fn serve(listener: TcpListener, shared: Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.quitting() {
            return;
        }
        let Ok(stream) = stream else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        if CLIENTS.load(Ordering::SeqCst) >= MAX_CLIENTS {
            let _ = respond(&stream, "503 Service Unavailable", "text/plain; charset=utf-8", "trop de tablettes connectées".as_bytes());
            continue;
        }
        let shared = shared.clone();
        CLIENTS.fetch_add(1, Ordering::SeqCst);
        let spawned = std::thread::Builder::new().name("tablette".into()).spawn(move || {
            let _ = client(stream, &shared);
            CLIENTS.fetch_sub(1, Ordering::SeqCst);
        });
        if spawned.is_err() {
            CLIENTS.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Une requête HTTP lue : chemin et en-têtes utiles.
#[derive(Debug, Default, PartialEq)]
struct Request {
    method: String,
    path: String,
    websocket: bool,
    key: String,
}

fn parse_request(head: &str) -> Option<Request> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split_whitespace();
    let mut req = Request { method: first.next()?.to_string(), path: first.next()?.to_string(), ..Default::default() };
    for line in lines {
        let Some((name, value)) = line.split_once(':') else { continue };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "upgrade" => req.websocket = value.eq_ignore_ascii_case("websocket"),
            "sec-websocket-key" => req.key = value.to_string(),
            _ => {}
        }
    }
    Some(req)
}

fn read_head(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut head = Vec::with_capacity(1024);
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > 8192 || stream.read(&mut byte)? == 0 {
            return Err(std::io::Error::new(ErrorKind::InvalidData, "requête trop longue ou coupée"));
        }
        head.push(byte[0]);
    }
    Ok(String::from_utf8_lossy(&head).into_owned())
}

fn respond(mut stream: &TcpStream, status: &str, content_type: &str, body: &[u8]) -> std::io::Result<()> {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)
}

fn client(mut stream: TcpStream, shared: &Shared) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let head = read_head(&mut stream)?;
    let Some(req) = parse_request(&head) else { return respond(&stream, "400 Bad Request", "text/plain", b"") };
    match (req.method.as_str(), req.path.as_str(), req.websocket) {
        ("GET", "/ws", true) if !req.key.is_empty() => {
            let answer = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                accept_key(&req.key)
            );
            stream.write_all(answer.as_bytes())?;
            let peer = stream.peer_addr().map(|a| a.to_string()).unwrap_or_default();
            println!("[tablette] connectée {peer}");
            lock(&shared.remote).web_clients += 1;
            let result = websocket(&mut stream, shared);
            let mut r = lock(&shared.remote);
            r.web_clients = r.web_clients.saturating_sub(1);
            drop(r);
            println!("[tablette] partie {peer} ({})", result.as_ref().err().map(|e| e.to_string()).unwrap_or_else(|| "fin".into()));
            result
        }
        ("GET", "/" | "/index.html", _) => respond(&stream, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes()),
        _ => respond(&stream, "404 Not Found", "text/plain; charset=utf-8", "introuvable".as_bytes()),
    }
}

fn websocket(stream: &mut TcpStream, shared: &Shared) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_millis(15)))?;
    let mut pending: Vec<u8> = Vec::with_capacity(4096);
    let mut message: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    let mut next_state = Instant::now();
    let mut rev_seen = None;
    loop {
        if shared.quitting() {
            let _ = write_frame(stream, 0x8, &[]);
            return Ok(());
        }
        match stream.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => pending.extend_from_slice(&buf[..n]),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(e) => return Err(e),
        }
        while let Some(frame) = next_frame(&mut pending)? {
            match frame.opcode {
                // texte (ou suite d'un message fragmenté)
                0x0 | 0x1 => {
                    message.extend_from_slice(&frame.payload);
                    if message.len() > MAX_MESSAGE {
                        return Err(std::io::Error::new(ErrorKind::InvalidData, "message trop long"));
                    }
                    if frame.fin {
                        let text = String::from_utf8_lossy(&message).into_owned();
                        message.clear();
                        handle(stream, shared, &text)?;
                    }
                }
                0x8 => {
                    let _ = write_frame(stream, 0x8, &[]);
                    return Ok(());
                }
                0x9 => write_frame(stream, 0xA, &frame.payload)?,
                _ => {}
            }
        }
        let now = Instant::now();
        if now >= next_state {
            next_state = now + STATE_PERIOD;
            let rev = shared.prepared().rev;
            if rev_seen != Some(rev) {
                rev_seen = Some(rev);
                send(stream, &Message::Show { show: Box::new(shared.prepared().show.clone()) })?;
            }
            send(stream, &Message::State(shared.state()))?;
        }
    }
}

/// Commande reçue d'une tablette : actions seulement.
fn handle(stream: &mut TcpStream, shared: &Shared, text: &str) -> std::io::Result<()> {
    match serde_json::from_str::<Command>(text) {
        Ok(Command::Action { action }) => actions::apply(shared, &action),
        Ok(Command::GetShow) => send(stream, &Message::Show { show: Box::new(shared.prepared().show.clone()) })?,
        Ok(Command::GetState) => send(stream, &Message::State(shared.state()))?,
        Ok(Command::Hello { .. }) => {}
        Ok(_) => send(stream, &Message::Error { message: "commande réservée à l'interface".into() })?,
        Err(e) => send(stream, &Message::Error { message: format!("commande illisible : {e}") })?,
    }
    Ok(())
}

fn send(stream: &mut TcpStream, msg: &Message) -> std::io::Result<()> {
    write_frame(stream, 0x1, encode(msg).as_bytes())
}

struct Frame {
    fin: bool,
    opcode: u8,
    payload: Vec<u8>,
}

/// Extrait la prochaine trame complète de `pending` (les trames des navigateurs sont masquées).
fn next_frame(pending: &mut Vec<u8>) -> std::io::Result<Option<Frame>> {
    if pending.len() < 2 {
        return Ok(None);
    }
    let fin = pending[0] & 0x80 != 0;
    let opcode = pending[0] & 0x0f;
    let masked = pending[1] & 0x80 != 0;
    let (len, mut at) = match pending[1] & 0x7f {
        126 if pending.len() >= 4 => (u16::from_be_bytes([pending[2], pending[3]]) as u64, 4),
        127 if pending.len() >= 10 => {
            let mut b = [0u8; 8];
            b.copy_from_slice(&pending[2..10]);
            (u64::from_be_bytes(b), 10)
        }
        126 | 127 => return Ok(None),
        n => (n as u64, 2),
    };
    if len > MAX_MESSAGE as u64 {
        return Err(std::io::Error::new(ErrorKind::InvalidData, "trame trop longue"));
    }
    let mask = if masked {
        if pending.len() < at + 4 {
            return Ok(None);
        }
        let m = [pending[at], pending[at + 1], pending[at + 2], pending[at + 3]];
        at += 4;
        Some(m)
    } else {
        None
    };
    let end = at + len as usize;
    if pending.len() < end {
        return Ok(None);
    }
    let mut payload = pending[at..end].to_vec();
    if let Some(m) = mask {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= m[i % 4];
        }
    }
    pending.drain(..end);
    Ok(Some(Frame { fin, opcode, payload }))
}

fn write_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut frame = Vec::with_capacity(payload.len() + 10);
    frame.push(0x80 | opcode);
    match payload.len() {
        n if n < 126 => frame.push(n as u8),
        n if n <= u16::MAX as usize => {
            frame.push(126);
            frame.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            frame.push(127);
            frame.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    frame.extend_from_slice(payload);
    stream.write_all(&frame)
}

/// Clé de réponse de la poignée de main WebSocket.
fn accept_key(key: &str) -> String {
    let mut data = key.trim().as_bytes().to_vec();
    data.extend_from_slice(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    base64(&sha1(&data))
}

/// SHA-1 (seulement pour la poignée de main WebSocket, imposé par la RFC 6455).
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 20];
    for (i, x) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}

fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Adresse de l'ordinateur sur le réseau local (pour l'adresse à taper sur la tablette).
/// Aucun paquet n'est envoyé : « connecter » une socket UDP choisit seulement l'interface.
pub fn lan_address() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handshake_key_from_rfc() {
        // exemple de la RFC 6455, section 1.3
        assert_eq!(accept_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b"a"), "YQ==");
    }

    #[test]
    fn request_parsing() {
        let r = parse_request("GET /ws HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nSec-WebSocket-Key: abc==\r\n\r\n").unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str(), r.websocket, r.key.as_str()), ("GET", "/ws", true, "abc=="));
        assert!(parse_request("").is_none());
    }

    #[test]
    fn masked_frames_and_fragments() {
        // « Hello » masqué (exemple de la RFC 6455, section 5.7), puis un début de trame
        let mut pending = vec![0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58, 0x01];
        let f = next_frame(&mut pending).unwrap().unwrap();
        assert_eq!((f.fin, f.opcode, f.payload.as_slice()), (true, 1, b"Hello".as_slice()));
        assert_eq!(pending, vec![0x01], "le reste attend la suite");
        assert!(next_frame(&mut pending).unwrap().is_none());
        // trame annonçant une longueur démesurée : refusée
        let mut huge = vec![0x81, 0xff, 0, 0, 0, 1, 0, 0, 0, 0, 1, 2, 3, 4];
        assert!(next_frame(&mut huge).is_err());
    }
}
