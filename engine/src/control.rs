//! Serveur de commandes : socket TCP locale, un message JSON par ligne (docs/PROTOCOLE.md).
//!
//! Un fil par client. Un client lent, muet ou qui plante ne gêne ni les autres ni le show.

use crate::actions;
use crate::shared::{Shared, lock};
use arklight_live_protocol::{Command, MAX_LINE, Message, PROTOCOL_VERSION, encode};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Intervalle d'envoi de l'état (~30 par seconde).
const STATE_PERIOD: Duration = Duration::from_millis(33);

pub fn serve(listener: TcpListener, shared: Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.quitting() {
            return;
        }
        match stream {
            Ok(stream) => {
                let shared = shared.clone();
                let spawned = std::thread::Builder::new().name("client".into()).spawn(move || {
                    let peer = stream.peer_addr().map(|a| a.to_string()).unwrap_or_default();
                    println!("[commandes] client connecté {peer}");
                    let result = client(stream, &shared);
                    println!("[commandes] client parti {peer} ({})", result.err().map(|e| e.to_string()).unwrap_or_else(|| "fin".into()));
                });
                if let Err(e) = spawned {
                    eprintln!("[commandes] fil client impossible : {e}");
                }
            }
            Err(e) => {
                eprintln!("[commandes] connexion refusée : {e}");
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

fn send(stream: &mut TcpStream, msg: &Message) -> std::io::Result<()> {
    let mut line = encode(msg);
    line.push('\n');
    stream.write_all(line.as_bytes())
}

fn client(mut stream: TcpStream, shared: &Shared) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_millis(10)))?;
    // un client qui ne lit plus ne doit pas bloquer son fil indéfiniment
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    send(&mut stream, &Message::Hello { engine: "arklight-live-engine".into(), version: env!("CARGO_PKG_VERSION").into(), protocol: PROTOCOL_VERSION })?;

    let mut pending: Vec<u8> = Vec::with_capacity(4096);
    let mut discarding = false;
    let mut buf = [0u8; 4096];
    let mut next_state = Instant::now();
    let mut watch_dmx = false;
    // notes et CC suivis (`watch_midi`) : dernier n° envoyé ; rendu au départ du client
    let mut watch_midi = MidiWatch { shared, after: None };
    loop {
        if shared.quitting() {
            return Ok(());
        }
        match stream.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => {
                for &b in &buf[..n] {
                    if b == b'\n' {
                        if !discarding {
                            let line = String::from_utf8_lossy(&pending).into_owned();
                            handle_line(line.trim(), &mut stream, shared, &mut watch_dmx, &mut watch_midi)?;
                        }
                        pending.clear();
                        discarding = false;
                    } else if !discarding {
                        pending.push(b);
                        if pending.len() > MAX_LINE {
                            pending.clear();
                            discarding = true;
                            send(&mut stream, &Message::Error { message: "ligne trop longue, ignorée".into() })?;
                        }
                    }
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            // Windows : « opération avec chevauchement en cours » (997) au lieu d'un délai dépassé
            Err(e) if e.raw_os_error() == Some(997) => {}
            Err(e) => return Err(e),
        }
        // notes et CC dès qu'ils arrivent (le fil lit toutes les 10 ms)
        if let Some(after) = watch_midi.after {
            let (messages, last) = shared.midi_since(after);
            watch_midi.after = Some(last);
            if !messages.is_empty() {
                send(&mut stream, &Message::Midi { messages })?;
            }
        }
        let now = Instant::now();
        if now >= next_state {
            send(&mut stream, &Message::State(shared.state()))?;
            if watch_dmx {
                send(&mut stream, &Message::Dmx { universes: shared.dmx_frames() })?;
            }
            next_state = now + STATE_PERIOD;
        }
    }
}

/// Suivi des notes et CC par un client : le compte des clients qui suivent est rendu à son départ.
struct MidiWatch<'a> {
    shared: &'a Shared,
    /// None : ne suit pas ; sinon dernier n° envoyé
    after: Option<u64>,
}

impl MidiWatch<'_> {
    fn set(&mut self, on: bool) {
        use std::sync::atomic::Ordering;
        match (on, self.after.is_some()) {
            (true, false) => {
                self.shared.midi_watchers.fetch_add(1, Ordering::Relaxed);
                self.after = Some(self.shared.midi_since(u64::MAX).1);
            }
            (false, true) => {
                self.shared.midi_watchers.fetch_sub(1, Ordering::Relaxed);
                self.after = None;
            }
            _ => {}
        }
    }
}

impl Drop for MidiWatch<'_> {
    fn drop(&mut self) {
        self.set(false);
    }
}

fn handle_line(line: &str, stream: &mut TcpStream, shared: &Shared, watch_dmx: &mut bool, watch_midi: &mut MidiWatch) -> std::io::Result<()> {
    if line.is_empty() {
        return Ok(());
    }
    let cmd = match serde_json::from_str::<Command>(line) {
        Ok(c) => c,
        Err(e) => return send(stream, &Message::Error { message: format!("commande illisible : {e}") }),
    };
    match cmd {
        Command::Hello { client, version, protocol } => {
            println!("[commandes] {client} {version} (protocole {protocol})");
            if protocol != PROTOCOL_VERSION {
                send(stream, &Message::Error { message: format!("protocole {protocol} ; le moteur parle le protocole {PROTOCOL_VERSION}") })?;
            }
        }
        Command::Action { action } => actions::apply(shared, &action),
        Command::GetState => send(stream, &Message::State(shared.state()))?,
        Command::MidiLearn { action } => {
            if let Some(a) = &action {
                println!("[midi] apprentissage : touche un bouton ou bouge un fader pour « {} »", a.key());
            }
            lock(&shared.midi).learning = action;
        }
        Command::MidiForget { action } => {
            if let Err(e) = shared.edit_show(|show| show.midi_map.retain(|m| m.action != action)) {
                send(stream, &Message::Error { message: e.join(" ; ") })?;
            }
        }
        Command::GetShow => send(stream, &Message::Show { show: Box::new(shared.prepared().show.clone()) })?,
        Command::SetShow { show } => {
            // préparation dans ce fil (celui du client), jamais dans les boucles temps réel
            let previous = shared.prepared();
            match crate::show::prepare(*show, shared.next_rev(), None, Some(&previous)) {
                Ok((prepared, warnings)) => {
                    println!("[show] « {} » chargé (version {})", prepared.show.name, prepared.rev);
                    for w in &warnings {
                        println!("[show] {w}");
                    }
                    crate::describe_video(shared, &prepared);
                    shared.install(prepared);
                    send(stream, &Message::ShowLoaded { ok: true, errors: warnings })?;
                }
                Err(errors) => send(stream, &Message::ShowLoaded { ok: false, errors })?,
            }
        }
        Command::WatchDmx { on } => *watch_dmx = on,
        Command::WatchMidi { on } => watch_midi.set(on),
        Command::SetPreview { media } => {
            // ouvert ici (lecture de l'en-tête), jamais dans le rendu
            let clip = media.and_then(|m| match crate::video::Clip::open(std::path::Path::new(&m), 120.0, crate::video::DEFAULT_CANVAS) {
                Ok(c) => Some(Arc::new(c)),
                Err(e) => {
                    println!("[aperçu] {m} : {e}");
                    None
                }
            });
            *lock(&shared.preview) = clip;
            // nouveau média : calé sur la timeline jusqu'à une demande de lecture propre
            lock(&shared.preview_clock).set(None);
        }
        Command::PreviewPlay { playing } => lock(&shared.preview_clock).set(playing),
        Command::PreviewLive { scene, slot, pattern } => shared.set_preview_live(scene, slot, pattern),
        Command::Quit { force } => {
            if shared.transport().playing && !force {
                send(stream, &Message::Error { message: "lecture en cours : arrêt du moteur refusé".into() })?;
            } else {
                println!("[commandes] arrêt du moteur demandé");
                shared.request_quit();
            }
        }
    }
    Ok(())
}
