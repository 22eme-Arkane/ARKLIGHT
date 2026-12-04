//! ARKLIGHT LIVE — moteur.
//!
//! Joue le show, même sans interface : horloge maître, sortie DMX (Art-Net), sortie vidéo (HAP,
//! wgpu), commandes reçues par socket locale (docs/PROTOCOLE.md).
//!
//! Fils d'exécution : commandes (un par client), DMX (~44 Hz), lecteur de clip, et le rendu
//! vidéo sur le fil principal. Un fil qui plante est relancé ; les autres continuent.

mod actions;
mod audio;
mod autopilot;
mod monitors;
mod clock;
mod control;
mod dmx;
mod link;
mod live;
mod macros;
mod midi_clock;
mod network;
mod osc;
mod priority;
mod shared;
mod show;
mod video;
mod web;

use arklight_live_protocol::PORT;
use arklight_live_protocol::show::{FixturePatch, Show};
use shared::{Shared, lock};
use std::net::TcpListener;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use video::output::Screen;

const HELP: &str = "\
ArkLight — moteur

Utilisation : arklight-live-engine [options]

  --show FICHIER        show à jouer (.json, voir protocol/src/show.rs)
  --clip FICHIER        sans show : clip HAP (.mov) joué en boucle sur la piste V1, calé sur le tempo
  --clip-bpm N          tempo d'origine du clip (120 par défaut) : fixe la longueur de la boucle
  --output auto|window|N|off  sortie vidéo : 2e écran en plein écran (auto), fenêtre, écran N,
                        ou aucune fenêtre (off : rendu pour les moniteurs, rouverte par set_video_output)
  --no-video            pas de sortie vidéo
  --bpm N               tempo de départ (124 par défaut)
  --midi-clock          le tempo suit la MIDI clock reçue (table de mixage, logiciel DJ)
  --link                le tempo et la phase suivent la session Ableton Link du réseau
  --link-ip IP          interface réseau de Link (par défaut : celle du réseau local)
  --audio               écoute l'entrée audio (niveaux, tempo) dès le démarrage
  --audio-device N      entrée audio n° N (par défaut : celle de Windows)
  --artnet-in-ip IP     interface des entrées Art-Net et sACN (univers du show `network.artnet_in`, `network.sacn_in`)
  --port N              port des commandes (47810 par défaut ; deux moteurs sur un ordinateur)
  --web ADRESSE:PORT    interface tablette (0.0.0.0:47811 par défaut : tout le réseau local)
  --no-web              pas d'interface tablette
  --osc ADRESSE:PORT    écoute OSC (0.0.0.0:8000 par défaut)
  --no-osc              pas d'OSC
  --play                démarre la lecture tout de suite
  --artnet IP           destination Art-Net (255.255.255.255 par défaut)
  --universe N          univers Art-Net (0 par défaut)
  --fixture ID          projecteur de la bibliothèque ARKLIGHT (astera.ax9 par défaut)
  --mode ID             mode DMX du projecteur (4 = DIM RGB par défaut)
  --address N           adresse DMX (1 par défaut)
  --list-fixtures       liste les projecteurs de la bibliothèque et leurs modes
  --duration SECONDES   s'arrête au bout de ce temps et affiche le bilan (test d'endurance)
  --make-test-clip FICHIER  fabrique un clip HAP de test (640×360, 8 temps à 120 BPM)
  --test-card           mire de contrôle dans le canvas à la place des clips (pixel mapping)
  --mapping-test DOSSIER    contrôle du mapping du show (--show) sans vidéoprojecteur : la mire
                        de contrôle passe par chaque sortie, rendue dans DOSSIER/<sortie>.png
";

struct Config {
    show: Option<PathBuf>,
    clip: Option<PathBuf>,
    /// options réseau données explicitement (elles remplacent celles du show)
    artnet_given: bool,
    universe_given: bool,
    clip_bpm: f64,
    screen: Option<Screen>,
    /// `--output off` : pas de fenêtre de sortie au démarrage
    output_off: bool,
    bpm: f64,
    play: bool,
    midi_clock: bool,
    link: bool,
    dmx: dmx::DmxConfig,
    duration: Option<f64>,
    test_card: bool,
    audio: bool,
    audio_device: Option<u32>,
    artnet_in_ip: std::net::IpAddr,
    port: u16,
    web: Option<std::net::SocketAddr>,
    osc: Option<std::net::SocketAddr>,
}

enum Mode {
    Run(Config),
    Exit,
}

fn parse_args() -> Result<Mode, String> {
    let mut cfg = Config { show: None, clip: None, artnet_given: false, universe_given: false, clip_bpm: 120.0, midi_clock: false, link: false, screen: Some(Screen::Auto), output_off: false, bpm: 124.0, play: false, dmx: dmx::DmxConfig::default(), duration: None, test_card: false, audio: false, audio_device: None, artnet_in_ip: std::net::Ipv4Addr::UNSPECIFIED.into(), port: PORT, web: Some(([0, 0, 0, 0], web::DEFAULT_PORT).into()), osc: Some(([0, 0, 0, 0], osc::DEFAULT_PORT).into()) };
    let mut args = std::env::args().skip(1);
    let num = |name: &str, v: Option<String>| -> Result<f64, String> {
        v.as_deref().and_then(|s| s.parse::<f64>().ok()).filter(|n| n.is_finite()).ok_or_else(|| format!("{name} attend un nombre"))
    };
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(Mode::Exit);
            }
            "--show" => cfg.show = Some(args.next().ok_or("--show attend un fichier")?.into()),
            "--clip" => cfg.clip = Some(args.next().ok_or("--clip attend un fichier")?.into()),
            "--clip-bpm" => cfg.clip_bpm = num("--clip-bpm", args.next())?.clamp(20.0, 300.0),
            "--output" => {
                let v = args.next().ok_or("--output attend auto, window, off ou un numéro d'écran")?;
                cfg.output_off = v == "off";
                cfg.screen = Some(match v.as_str() {
                    "off" => Screen::Auto,
                    "auto" => Screen::Auto,
                    "window" | "fenetre" | "fenêtre" => Screen::Window,
                    n => Screen::Index(n.parse::<usize>().map_err(|_| format!("--output : « {n} » inconnu"))?.max(1)),
                });
            }
            "--no-video" => cfg.screen = None,
            "--bpm" => cfg.bpm = num("--bpm", args.next())?,
            "--play" => cfg.play = true,
            "--midi-clock" => cfg.midi_clock = true,
            "--link" => cfg.link = true,
            "--link-ip" => {
                let ip: std::net::Ipv4Addr = args.next().ok_or("--link-ip attend une adresse IP")?.parse().map_err(|_| "--link-ip : adresse IPv4 attendue")?;
                let _ = link::LINK_IP.set(ip);
            }
            "--audio" => cfg.audio = true,
            "--audio-device" => {
                cfg.audio = true;
                cfg.audio_device = Some(num("--audio-device", args.next())? as u32);
            }
            "--artnet-in-ip" => cfg.artnet_in_ip = args.next().ok_or("--artnet-in-ip attend une adresse IP")?.parse().map_err(|_| "--artnet-in-ip : adresse IP attendue")?,
            "--port" => cfg.port = num("--port", args.next())?.clamp(1.0, 65535.0) as u16,
            "--web" => cfg.web = Some(args.next().ok_or("--web attend ADRESSE:PORT")?.parse().map_err(|_| "--web attend ADRESSE:PORT (0.0.0.0:47811)")?),
            "--no-web" => cfg.web = None,
            "--test-card" => cfg.test_card = true,
            "--osc" => cfg.osc = Some(args.next().ok_or("--osc attend ADRESSE:PORT")?.parse().map_err(|_| "--osc attend ADRESSE:PORT (0.0.0.0:8000)")?),
            "--no-osc" => cfg.osc = None,
            "--artnet" => {
                cfg.dmx.target = args.next().ok_or("--artnet attend une adresse IP")?;
                cfg.artnet_given = true;
            }
            "--universe" => {
                cfg.dmx.universe = num("--universe", args.next())?.clamp(0.0, 32767.0) as u16;
                cfg.universe_given = true;
            }
            "--fixture" => cfg.dmx.fixture = args.next().ok_or("--fixture attend un identifiant")?,
            "--mode" => cfg.dmx.mode = args.next().ok_or("--mode attend un identifiant")?,
            "--address" => cfg.dmx.address = num("--address", args.next())?.clamp(1.0, 512.0) as u16,
            "--duration" => cfg.duration = Some(num("--duration", args.next())?.max(1.0)),
            "--list-fixtures" => {
                for ty in &arklight_core::library().fixtures {
                    let modes: Vec<String> = ty.dmx.modes.iter().map(|m| format!("{} ({}, {} c.)", m.id, m.name, m.footprint())).collect();
                    println!("{:<28} {} {}\n    modes : {}", ty.id, ty.brand, ty.name, modes.join(" · "));
                }
                return Ok(Mode::Exit);
            }
            "--mapping-test" => {
                let dir = PathBuf::from(args.next().ok_or("--mapping-test attend un dossier")?);
                let show = match &cfg.show {
                    Some(path) => {
                        let text = std::fs::read_to_string(path).map_err(|e| format!("{} : {e}", path.display()))?;
                        serde_json::from_str::<Show>(&text).map_err(|e| format!("show illisible : {e}"))?
                    }
                    None => return Err("--mapping-test : donner le show avec --show avant".into()),
                };
                let errors = show.mapping.validate();
                if !errors.is_empty() {
                    return Err(errors.join(" ; "));
                }
                let mapping = video::mapping::PreparedMapping::new(&show.mapping);
                let files = video::output::render_test(&mapping, &dir, 960, 540)?;
                for f in files {
                    println!("{}", f.display());
                }
                return Ok(Mode::Exit);
            }
            "--make-test-clip" => {
                let path = PathBuf::from(args.next().ok_or("--make-test-clip attend un fichier")?);
                let clip = video::testclip::TestClip::default();
                clip.write(&path).map_err(|e| format!("écriture de {} : {e}", path.display()))?;
                println!("Clip de test écrit : {} ({} images, {} temps à {} BPM)", path.display(), clip.frame_count(), clip.beats, clip.bpm);
                return Ok(Mode::Exit);
            }
            other => return Err(format!("option inconnue : {other} (voir --help)")),
        }
    }
    Ok(Mode::Run(cfg))
}

/// Lance un fil qui se relance s'il plante (le reste du moteur n'est pas touché).
fn spawn_resilient<F>(name: &str, shared: Arc<Shared>, body: F)
where
    F: Fn() + Send + 'static,
{
    let label = name.to_string();
    let spawned = std::thread::Builder::new().name(label.clone()).spawn(move || {
        while !shared.quitting() {
            if catch_unwind(AssertUnwindSafe(&body)).is_err() {
                eprintln!("[{label}] plantage du fil : relance dans 0,5 s");
                std::thread::sleep(Duration::from_millis(500));
            } else {
                break;
            }
        }
    });
    if let Err(e) = spawned {
        eprintln!("[{name}] fil impossible à lancer : {e}");
    }
}

fn main() {
    // plantages écrits dans %APPDATA%\ARKLIGHT LIVE\plantages.log
    arkane_common::crash::install("ARKLIGHT LIVE", "moteur");
    let cfg = match parse_args() {
        Ok(Mode::Run(cfg)) => cfg,
        Ok(Mode::Exit) => return,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    println!("ArkLight — moteur {}", env!("CARGO_PKG_VERSION"));
    priority::raise_process();

    // Un seul moteur à la fois : le port de commandes fait office de verrou.
    let listener = match TcpListener::bind(("127.0.0.1", cfg.port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Port de commandes 127.0.0.1:{} indisponible ({e}) : un moteur tourne déjà ?", cfg.port);
            std::process::exit(3);
        }
    };

    // Tout est préparé avant de jouer : bibliothèque, patch, clips.
    let (show, base) = match &cfg.show {
        Some(path) => match std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Show>(&t).map_err(|e| e.to_string())) {
            Ok(mut show) => {
                // chemins absolus : l'interface reçoit un show dont les médias se retrouvent
                let base = std::path::absolute(path.parent().unwrap_or(std::path::Path::new("."))).unwrap_or_default();
                show.absolutize_media(&base);
                (show, Some(base))
            }
            Err(e) => {
                eprintln!("Show {} illisible : {e}", path.display());
                std::process::exit(2);
            }
        },
        None => {
            let media = cfg.clip.as_ref().map(|p| p.to_string_lossy().into_owned());
            let mut show = Show::demo(media.as_deref(), cfg.clip_bpm);
            show.bpm = cfg.bpm;
            show.fixtures = vec![FixturePatch { id: "par1".into(), name: "PAR".into(), fixture: cfg.dmx.fixture.clone(), mode: cfg.dmx.mode.clone(), address: cfg.dmx.address, ..Default::default() }];
            (show, None)
        }
    };
    let mut show = show;
    if cfg.artnet_given || cfg.show.is_none() {
        show.dmx.target = cfg.dmx.target.clone();
    }
    if cfg.universe_given || cfg.show.is_none() {
        show.dmx.universe = cfg.dmx.universe;
    }
    let shared = Arc::new(Shared::new(show.bpm));
    if cfg.output_off {
        shared.video_output.store(false, std::sync::atomic::Ordering::Relaxed);
        lock(&shared.video).output_off = true;
    }
    match show::prepare(show, 1, base.as_deref(), None) {
        Ok((prepared, warnings)) => {
            for w in &warnings {
                eprintln!("[show] {w}");
            }
            if cfg.show.is_none() && prepared.patches.is_empty() {
                eprintln!("Patch DMX : projecteur « {} » mode « {} » introuvable (voir --list-fixtures)", cfg.dmx.fixture, cfg.dmx.mode);
                std::process::exit(2);
            }
            println!("[show] « {} » : {} projecteur(s) → Art-Net {} univers {}", prepared.show.name, prepared.patches.len(), prepared.dmx_target, prepared.universe);
            for p in &prepared.patches {
                println!("[dmx] {}", p.label);
            }
            describe_video(&shared, &prepared);
            shared.install(prepared);
        }
        Err(errors) => {
            eprintln!("Show refusé : {}", errors.join(" ; "));
            std::process::exit(2);
        }
    }

    {
        let shared = shared.clone();
        spawn_resilient("commandes", shared.clone(), move || {
            if let Ok(l) = listener.try_clone() {
                control::serve(l, shared.clone());
            }
        });
    }
    {
        let s = shared.clone();
        spawn_resilient("dmx", shared.clone(), move || dmx::run(&s));
    }
    {
        let s = shared.clone();
        spawn_resilient("lecteur", shared.clone(), move || video::reader(&s));
    }
    {
        let s = shared.clone();
        spawn_resilient("midi", shared.clone(), move || midi_clock::run(&s));
    }
    // interface tablette : un port occupé n'empêche pas le show de jouer
    if let Some(addr) = cfg.web {
        match TcpListener::bind(addr) {
            Ok(web_listener) => {
                let urls: Vec<String> = if addr.ip().is_unspecified() {
                    web::lan_address().into_iter().map(|ip| format!("http://{ip}:{}", addr.port())).chain([format!("http://127.0.0.1:{}", addr.port())]).collect()
                } else {
                    vec![format!("http://{addr}")]
                };
                println!("[tablette] {}", urls.join(" · "));
                lock(&shared.remote).web_urls = urls;
                let s = shared.clone();
                spawn_resilient("tablette", shared.clone(), move || {
                    if let Ok(l) = web_listener.try_clone() {
                        web::serve(l, s.clone());
                    }
                });
            }
            Err(e) => {
                eprintln!("[tablette] {addr} : {e} — pas d'interface tablette");
                lock(&shared.remote).last_error = format!("tablette {addr} : {e}");
            }
        }
    }
    if let Some(addr) = cfg.osc {
        let s = shared.clone();
        spawn_resilient("osc", shared.clone(), move || osc::run(&s, addr));
    }
    {
        let s = shared.clone();
        spawn_resilient("link", shared.clone(), move || link::run(&s));
    }
    // palette de la vidéo : couleurs dominantes du canvas réduit, deux fois par seconde
    {
        let s = shared.clone();
        spawn_resilient("palette", shared.clone(), move || {
            while !s.quitting() {
                std::thread::sleep(Duration::from_millis(500));
                let c = s.video_colors();
                if c.width > 0 {
                    let palette = c.compute_palette();
                    s.set_video_colors(video::colors::VideoColors { palette, ..(*c).clone() });
                }
            }
        });
    }
    {
        let s = shared.clone();
        spawn_resilient("audio", shared.clone(), move || audio::run(&s));
    }
    if cfg.audio {
        *lock(&shared.audio_control) = (true, cfg.audio_device);
    }
    {
        let s = shared.clone();
        spawn_resilient("osc-sortie", shared.clone(), move || network::osc_out(&s));
    }
    {
        let s = shared.clone();
        spawn_resilient("pilote", shared.clone(), move || autopilot::run(&s));
    }
    {
        let s = shared.clone();
        spawn_resilient("macros", shared.clone(), move || macros::run(&s));
    }
    // moniteurs de l'interface (images de la sortie et de l'aperçu), sur la boucle locale
    match TcpListener::bind(("127.0.0.1", cfg.port.wrapping_add(3))) {
        Ok(l) => {
            let s = shared.clone();
            spawn_resilient("moniteurs", shared.clone(), move || {
                if let Ok(l) = l.try_clone() {
                    monitors::serve(l, s.clone());
                }
            });
        }
        Err(e) => eprintln!("[moniteurs] port {} indisponible : {e}", cfg.port.wrapping_add(3)),
    }
    {
        let s = shared.clone();
        let ip = cfg.artnet_in_ip;
        spawn_resilient("artnet-entrée", shared.clone(), move || network::artnet_in(&s, ip));
    }
    {
        let s = shared.clone();
        let ip = cfg.artnet_in_ip;
        spawn_resilient("sacn-entrée", shared.clone(), move || network::sacn_in(&s, ip));
    }
    if cfg.test_card {
        shared.test_card.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if cfg.link {
        actions::apply(&shared, &arklight_live_protocol::Action::SetClockSource { source: arklight_live_protocol::ClockSource::Link });
    }
    if cfg.midi_clock {
        actions::apply(&shared, &arklight_live_protocol::Action::SetClockSource { source: arklight_live_protocol::ClockSource::MidiClock });
    }
    {
        let s = shared.clone();
        let duration = cfg.duration;
        spawn_resilient("surveillance", shared.clone(), move || watchdog(&s, duration));
    }
    if cfg.play {
        actions::apply(&shared, &arklight_live_protocol::Action::Play);
    }
    println!("Moteur prêt — commandes sur 127.0.0.1:{}", cfg.port);

    match cfg.screen {
        Some(screen) => {
            if let Err(e) = video::output::run(shared.clone(), screen) {
                eprintln!("[vidéo] {e} — le moteur continue sans sortie vidéo");
                lock(&shared.video).last_error = e;
                wait_for_quit(&shared);
            }
        }
        None => wait_for_quit(&shared),
    }
    shared.request_quit();
    report(&shared);
}

/// Clips du show, pour l'état et le journal.
pub fn describe_video(shared: &Shared, prepared: &show::PreparedShow) {
    for c in &prepared.clips {
        println!("[vidéo] {} : {}", c.path.display(), c.describe());
    }
    let mut v = lock(&shared.video);
    v.clip = match prepared.clips.len() {
        0 => String::new(),
        1 => prepared.clips[0].path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        n => format!("{n} clips"),
    };
    v.clip_info = prepared.clips.first().map(|c| c.describe()).unwrap_or_default();
}

fn wait_for_quit(shared: &Shared) {
    while !shared.quitting() {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Journal toutes les minutes ; arrêt au bout de `duration` pour un test d'endurance.
fn watchdog(shared: &Shared, duration: Option<f64>) {
    let start = Instant::now();
    let mut next_log = start + Duration::from_secs(60);
    let mut next_awake = start;
    while !shared.quitting() {
        std::thread::sleep(Duration::from_millis(200));
        let now = Instant::now();
        // pendant la lecture, ni veille de l'ordinateur ni écran éteint
        if now >= next_awake {
            next_awake = now + Duration::from_secs(10);
            if shared.transport().playing {
                priority::keep_awake();
            }
        }
        if now >= next_log {
            next_log += Duration::from_secs(60);
            let s = shared.state();
            println!(
                "[bilan {:.0} min] {:03}.{}.{} {:.1} BPM · DMX {:.1} Hz, {} trames, {} en retard (max {:.1} ms), {} erreurs · vidéo {:.1} i/s, {} images, {} pas prêtes",
                s.uptime / 60.0,
                s.bar,
                s.beat,
                s.step,
                s.bpm,
                s.dmx.rate,
                s.dmx.packets,
                s.dmx.late_ticks,
                s.dmx.max_late_ms,
                s.dmx.send_errors,
                s.video.fps,
                s.video.frames,
                s.video.late_frames
            );
        }
        if duration.is_some_and(|d| now.duration_since(start).as_secs_f64() >= d) {
            println!("Durée atteinte : arrêt du moteur");
            shared.request_quit();
        }
    }
}

fn report(shared: &Shared) {
    let s = shared.state();
    println!("── Bilan ──────────────────────────────");
    println!("Durée            {:.1} s", s.uptime);
    println!("Position         {:03}.{}.{} à {:.2} BPM", s.bar, s.beat, s.step, s.bpm);
    println!("DMX              {} trames, {:.1} Hz, {} en retard, retard max {:.2} ms, {} erreurs d'envoi", s.dmx.packets, s.dmx.rate, s.dmx.late_ticks, s.dmx.max_late_ms, s.dmx.send_errors);
    if !s.dmx.last_error.is_empty() {
        println!("                 dernière erreur : {}", s.dmx.last_error);
    }
    println!("Vidéo            {} images, {:.1} i/s, {} pas prêtes à temps", s.video.frames, s.video.fps, s.video.late_frames);
    if !s.video.last_error.is_empty() {
        println!("                 dernière erreur : {}", s.video.last_error);
    }
}
