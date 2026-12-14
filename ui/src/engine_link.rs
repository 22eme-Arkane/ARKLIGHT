//! Liaison avec le moteur : socket TCP locale, un message JSON par ligne (docs/PROTOCOLE.md).
//!
//! Un fil dédié se connecte, se reconnecte si le moteur disparaît, lance le moteur s'il ne
//! répond pas, et recopie son état dans la fenêtre. L'interface ne bloque jamais sur le moteur.

use crate::AppWindow;
use slint::Model;
use arklight_live_protocol::{Action, Command, EngineState, MAX_LINE, Message, PORT, PROTOCOL_VERSION, encode};
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

/// Commande à envoyer dès la prochaine connexion au moteur (show ouvert au lancement).
static PENDING: std::sync::Mutex<Option<Command>> = std::sync::Mutex::new(None);

/// Envoie `cmd` au moteur dès qu'il est connecté (au lancement, il ne l'est pas encore).
pub fn send_when_connected(cmd: Command) {
    if let Ok(mut p) = PENDING.lock() {
        *p = Some(cmd);
    }
}

/// Envoi de commandes au moteur (perdues si le moteur n'est pas connecté).
#[derive(Clone)]
pub struct EngineLink {
    tx: Sender<Command>,
}

impl EngineLink {
    pub fn action(&self, action: Action) {
        self.send(Command::Action { action });
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }
}

/// État de la liaison, affiché dans la barre d'état.
#[derive(Clone, Copy, PartialEq)]
enum Link {
    Connected,
    Starting,
    Offline,
}

pub fn start(app: slint::Weak<AppWindow>) -> EngineLink {
    let (tx, rx) = channel();
    let spawned = std::thread::Builder::new().name("liaison moteur".into()).spawn(move || run(app, rx));
    if let Err(e) = spawned {
        eprintln!("liaison moteur impossible : {e}");
    }
    EngineLink { tx }
}

fn run(app: slint::Weak<AppWindow>, rx: Receiver<Command>) {
    let addr = SocketAddr::from(([127, 0, 0, 1], port()));
    let mut launched_at: Option<Instant> = None;
    loop {
        match TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
            Ok(stream) => {
                launched_at = None;
                let reason = session(stream, &app, &rx);
                eprintln!("moteur déconnecté : {reason}");
                set_link(&app, Link::Offline, String::new());
            }
            Err(_) => {
                // pas de moteur : on le lance (une fois toutes les 10 s au plus)
                if launched_at.is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
                    launched_at = Some(Instant::now());
                    match launch_engine() {
                        Ok(()) => set_link(&app, Link::Starting, String::new()),
                        Err(e) => set_link(&app, Link::Offline, e),
                    }
                }
            }
        }
        // les commandes passées hors connexion sont abandonnées (pas de rafale à la reconnexion)
        while rx.try_recv().is_ok() {}
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Port du moteur : 47810, ou `ARKLIGHT_LIVE_PORT` (essais à côté d'une version en service,
/// sans jamais toucher à son moteur).
pub fn port() -> u16 {
    std::env::var("ARKLIGHT_LIVE_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(PORT)
}

/// Lance `arklight-live-engine` placé à côté de l'interface, sans fenêtre de console.
fn launch_engine() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let name = if cfg!(windows) { "arklight-live-engine.exe" } else { "arklight-live-engine" };
    let engine = exe.with_file_name(name);
    if !engine.exists() {
        return Err(format!("moteur introuvable : {}", engine.display()));
    }
    let mut cmd = std::process::Command::new(&engine);
    if !crate::settings::Settings::load().video_output {
        // sortie vidéo coupée (Affichage → Sortie vidéo) : pas de fenêtre qui s'ouvre puis se ferme
        cmd.args(["--output", "off"]);
    }
    if port() != PORT {
        // essais : moteur à part, sans tablette ni OSC (ports déjà pris par la version en service)
        cmd.args(["--port", &port().to_string(), "--no-web", "--no-osc"]);
    }
    // sans fenêtre de console : son journal va dans moteur.log, dans le dossier des réglages
    // (réécrit à chaque lancement)
    if let Some(log) = crate::settings::dir().and_then(|d| std::fs::create_dir_all(&d).ok().map(|_| d.join("moteur.log"))) {
        if let Ok(file) = std::fs::File::create(&log) {
            if let Ok(err) = file.try_clone() {
                cmd.stdout(file).stderr(err);
            }
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("lancement du moteur : {e}"))
}

fn session(mut stream: TcpStream, app: &slint::Weak<AppWindow>, rx: &Receiver<Command>) -> String {
    if let Err(e) = stream.set_read_timeout(Some(Duration::from_millis(15))).and_then(|_| stream.set_nodelay(true)) {
        return e.to_string();
    }
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    let hello = Command::Hello { client: "arklight-live".into(), version: env!("CARGO_PKG_VERSION").into(), protocol: PROTOCOL_VERSION };
    // nouveau moteur (ou relancé) : l'aperçu des moniteurs est à redemander
    crate::monitors::forget_preview();
    // show ouvert au lancement : envoyé avant de demander le show en cours
    let pending = PENDING.lock().ok().and_then(|mut p| p.take());
    // sortie vidéo selon le réglage (Affichage → Sortie vidéo), même si le moteur tournait déjà
    let video_output = Command::Action { action: Action::SetVideoOutput { on: crate::settings::Settings::load().video_output } };
    let sent = send(&mut stream, &hello).and_then(|_| send(&mut stream, &video_output)).and_then(|_| match &pending {
        Some(cmd) => send(&mut stream, cmd),
        None => Ok(()),
    });
    if let Err(e) = sent.and_then(|_| send(&mut stream, &Command::GetShow)) {
        return e.to_string();
    }
    let mut show_rev: Option<u64> = None;
    // trames DMX demandées pour le simulateur 3D (page affichée)
    let mut watching = false;
    // notes et CC demandés pour le contrôleur MIDI du simulateur
    let mut watching_midi = false;
    set_link(app, Link::Connected, String::new());

    let mut pending: Vec<u8> = Vec::with_capacity(8192);
    let mut buf = [0u8; 8192];
    let mut latest: Option<EngineState> = None;
    let mut last_push = Instant::now();
    let mut warning = String::new();
    loop {
        // commandes de l'interface
        loop {
            match rx.try_recv() {
                Ok(cmd) => {
                    if let Err(e) = send(&mut stream, &cmd) {
                        return e.to_string();
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return "interface fermée".into(),
            }
        }
        let want = crate::simulator::WATCH.load(std::sync::atomic::Ordering::Relaxed);
        if want != watching {
            watching = want;
            if let Err(e) = send(&mut stream, &Command::WatchDmx { on: want }) {
                return e.to_string();
            }
        }
        let want = crate::sim_midi::WATCH.load(std::sync::atomic::Ordering::Relaxed);
        if want != watching_midi {
            watching_midi = want;
            if let Err(e) = send(&mut stream, &Command::WatchMidi { on: want }) {
                return e.to_string();
            }
        }
        // messages du moteur
        match stream.read(&mut buf) {
            Ok(0) => return "le moteur a fermé la connexion".into(),
            Ok(n) => {
                for &b in &buf[..n] {
                    if b != b'\n' {
                        if pending.len() < MAX_LINE {
                            pending.push(b);
                        }
                        continue;
                    }
                    match serde_json::from_slice::<Message>(&pending) {
                        Ok(Message::State(s)) => {
                            // nouveau show dans le moteur (chargé par nous ou par un autre client)
                            if show_rev != Some(s.show_rev) {
                                show_rev = Some(s.show_rev);
                                if let Err(e) = send(&mut stream, &Command::GetShow) {
                                    return e.to_string();
                                }
                            }
                            latest = Some(s);
                        }
                        Ok(Message::Show { show }) => {
                            let _ = app.upgrade_in_event_loop(move |app| crate::show_view::received(&app, *show));
                        }
                        Ok(Message::ShowLoaded { ok, errors }) => {
                            if !ok || !errors.is_empty() {
                                warning = format!("{}{}", if ok { "" } else { "show refusé : " }, errors.join(" ; "));
                            } else {
                                warning.clear();
                            }
                        }
                        Ok(Message::Hello { protocol, .. }) if protocol != PROTOCOL_VERSION => {
                            warning = format!("moteur en protocole {protocol}, interface en protocole {PROTOCOL_VERSION} : mettre à jour");
                        }
                        Ok(Message::Hello { .. }) => {}
                        Ok(Message::Error { message }) => warning = message,
                        Ok(Message::Midi { messages }) => {
                            let _ = app.upgrade_in_event_loop(move |app| crate::sim_midi::received(&app, messages));
                        }
                        Ok(Message::Dmx { universes }) => {
                            if let Ok(mut f) = crate::simulator::FRAMES.lock() {
                                *f = universes;
                            }
                        }
                        Err(_) => {}
                    }
                    pending.clear();
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            // Windows rend parfois « opération avec chevauchement en cours » (997) au lieu d'un
            // simple délai dépassé : la connexion est intacte
            Err(e) if e.raw_os_error() == Some(997) => {}
            Err(e) => return e.to_string(),
        }
        // recopie dans la fenêtre, 30 fois par seconde au plus
        if last_push.elapsed() >= Duration::from_millis(33) {
            if let Some(state) = latest.take() {
                last_push = Instant::now();
                let warning = warning.clone();
                let _ = app.upgrade_in_event_loop(move |app| show_state(&app, &state, &warning));
            }
        }
    }
}

fn send(stream: &mut TcpStream, cmd: &Command) -> std::io::Result<()> {
    let mut line = encode(cmd);
    line.push('\n');
    stream.write_all(line.as_bytes())
}

fn set_link(app: &slint::Weak<AppWindow>, link: Link, error: String) {
    let _ = app.upgrade_in_event_loop(move |app| {
        app.set_engine_connected(link == Link::Connected);
        app.set_engine_starting(link == Link::Starting);
        app.set_engine_error(error.into());
        if link != Link::Connected {
            app.set_playing(false);
        }
    });
}

fn show_state(app: &AppWindow, s: &EngineState, warning: &str) {
    app.set_playing(s.playing);
    if !app.get_bpm_editing() {
        app.set_bpm(format!("{:.2}", s.bpm).into());
    }
    app.set_position(format!("{:03}.{}.{}", s.bar, s.beat, s.step).into());
    if app.get_playhead() != s.beats as f32 {
        app.set_playhead(s.beats as f32);
        // keyframes : l'inspecteur et les losanges du clip choisi suivent la tête de lecture
        crate::keyframes::follow(app);
        // « Garder le live (N) » : une case qui joue encore depuis la dernière coupure revient
        crate::show_view::refresh_takes(app);
    }
    app.set_blackout(s.blackout);
    app.set_midi_clock(s.clock_source == arklight_live_protocol::ClockSource::MidiClock);
    app.set_link_clock(s.clock_source == arklight_live_protocol::ClockSource::Link);
    app.set_link_peers(s.link.peers as i32);
    crate::sim_midi::engine_devices(app, &s.midi.devices);
    app.set_audio_clock(s.clock_source == arklight_live_protocol::ClockSource::Audio);
    app.set_tc_clock(s.clock_source == arklight_live_protocol::ClockSource::Timecode);
    app.set_tc_text(s.midi.timecode.as_str().into());
    app.set_live_autopilot(s.autopilot.enabled);
    app.set_live_phrase_bars(s.autopilot.phrase_bars as i32);
    app.set_live_autopilot_scene(s.autopilot.scene.clone().into());
    app.set_audio_on(s.audio.enabled);
    let devices: Vec<slint::SharedString> = s.audio.devices.iter().map(|d| d.as_str().into()).collect();
    if app.get_audio_devices().row_count() != devices.len() || devices.iter().enumerate().any(|(i, d)| app.get_audio_devices().row_data(i).as_ref() != Some(d)) {
        app.set_audio_devices(slint::ModelRc::from(std::rc::Rc::new(slint::VecModel::from(devices))));
    }
    app.set_audio_device(s.audio.device.clone().into());
    app.set_audio_level(s.audio.level as f32);
    app.set_audio_bass(s.audio.bass as f32);
    app.set_audio_mid(s.audio.mid as f32);
    app.set_audio_high(s.audio.high as f32);
    app.set_audio_bpm(if s.audio.bpm > 0.0 { format!("{:.1}", s.audio.bpm).into() } else { "".into() });
    // assurance de la détection, en % (l'horloge AUDIO suit au-dessus de 12 %)
    app.set_audio_sure((s.audio.confidence * 100.0).round() as i32);
    app.set_audio_error(s.audio.last_error.clone().into());
    app.set_audio_signal_db(s.audio.signal_db as f32);
    if s.audio.enabled {
        app.set_audio_filter(s.audio.filter);
    }
    app.set_audio_crowd(s.audio.crowd);
    // page Sorties
    app.set_video_late(s.video.late_frames.to_string().into());
    app.set_dmx_universes(s.dmx.universes.iter().map(|u| u.to_string()).collect::<Vec<_>>().join(", ").into());
    app.set_dmx_late(s.dmx.late_ticks.to_string().into());
    app.set_dmx_errors(s.dmx.send_errors.to_string().into());
    app.set_net_osc_sent(s.network.osc_sent.to_string().into());
    app.set_net_artnet_received(s.network.artnet_received.to_string().into());
    app.set_net_sacn_received(s.network.sacn_received.to_string().into());
    app.set_net_error(s.network.last_error.clone().into());
    crate::simulator::engine_state(&s.dmx.fixtures);
    app.set_map_test_pattern(s.video.test_pattern);
    crate::lighting_view::engine_state(app, &s.dmx.fixtures, &s.palette);
    app.set_remote_urls(s.remote.web_urls.join("  ·  ").into());
    app.set_remote_clients(s.remote.web_clients as i32);
    app.set_remote_osc(s.remote.osc.clone().into());
    app.set_remote_error(s.remote.last_error.clone().into());
    crate::show_view::live_state(app, &s.live);
    app.set_midi_clock_present(s.midi.clock_present);
    app.set_midi_devices(s.midi.devices.join(", ").into());
    let learning = s.midi.learning.as_ref().map(|a| a.key()).unwrap_or_default();
    slint::ComponentHandle::global::<crate::MidiLearn>(app).set_learning(learning.as_str().into());
    app.set_midi_learning(learning.into());
    app.set_dmx_target(s.dmx.target.clone().into());
    app.set_dmx_universe(s.dmx.universe as i32);
    app.set_dmx_rate(format!("{:.0}", s.dmx.rate).into());
    app.set_dmx_fixture(s.dmx.fixture.clone().into());
    app.set_dmx_level(s.dmx.level as f32);
    app.set_video_running(s.video.running);
    app.set_video_output_on(!s.video.output_off);
    app.set_video_output(s.video.output.clone().into());
    app.set_video_fps(format!("{:.0}", s.video.fps).into());
    // lecture de la vidéo principale (retour du 14/12)
    let v = &s.video;
    // à l'arrêt, rien à mesurer : la ligne du clip disparaît
    let measured = s.playing && v.clip_native_fps > 0.0;
    app.set_video_clip_fps(if measured { format!("{:.0}/{:.0}", v.clip_fps, v.clip_native_fps * v.clip_rate) } else { String::new() }.into());
    app.set_video_clip_rate(if measured { format!("×{:.2}", v.clip_rate) } else { String::new() }.into());
    app.set_video_clip_jumps(v.clip_jumps as i32);
    app.set_video_clip(s.video.clip.clone().into());
    let error = [warning, &s.video.last_error, &s.dmx.last_error].into_iter().find(|e| !e.is_empty()).unwrap_or("");
    app.set_engine_error(error.into());
}
