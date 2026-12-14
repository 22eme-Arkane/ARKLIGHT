//! Moniteurs (façon Resolume) : « Aperçu » (le média choisi, sans toucher à la sortie), « Sortie »
//! (ce que voit le public) et « Simulateur 3D », au choix pour chaque moniteur, comme le sélecteur
//! de visionneuse de DaVinci Resolve. Les images arrivent du moteur sur un port local à part
//! (port des commandes + 3), seulement pendant qu'un moniteur est affiché.
//!
//! La dernière image de la sortie sert aussi de vignette aux projets (à l'enregistrement).

use crate::AppWindow;
use arklight_live_protocol::Command;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Vrai quand un moniteur est affiché : le fil des images reste connecté au moteur.
pub static WATCH: AtomicBool = AtomicBool::new(false);

/// Dernière image de la sortie (RVBA, largeur, hauteur), pour les vignettes.
pub(crate) static PROGRAM: Mutex<Option<(Arc<Vec<u8>>, u32, u32)>> = Mutex::new(None);
/// numéro de la dernière image du programme reçue (écran du simulateur)
pub(crate) static PROGRAM_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Média en aperçu demandé au moteur (évite de le renvoyer à chaque fois) ; `None` : à redemander.
static PREVIEW: Mutex<Option<Option<String>>> = Mutex::new(None);

/// Lance le fil des images (une fois, au démarrage).
pub fn start(app: &AppWindow, port: u16) {
    let weak = app.as_weak();
    let _ = std::thread::Builder::new().name("moniteurs".into()).spawn(move || {
        let addr = SocketAddr::from(([127, 0, 0, 1], port.wrapping_add(3)));
        loop {
            if !WATCH.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            if let Ok(stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
                let _ = receive(stream, &weak);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

fn receive(mut stream: TcpStream, weak: &slint::Weak<AppWindow>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut header = [0u8; 24];
    loop {
        // plus de moniteur affiché : on se déconnecte (le moteur ne relit plus rien)
        if !WATCH.load(Ordering::Relaxed) {
            return Ok(());
        }
        stream.read_exact(&mut header)?;
        if &header[..4] != b"ALMF" {
            return Ok(());
        }
        let u = |i: usize| u32::from_le_bytes([header[i], header[i + 1], header[i + 2], header[i + 3]]);
        let (source, w, h) = (u(4), u(8), u(12));
        if w == 0 || h == 0 || w > 4096 || h > 4096 {
            return Ok(());
        }
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        stream.read_exact(&mut rgba)?;
        let rgba = Arc::new(rgba);
        if source == 0
            && let Ok(mut p) = PROGRAM.lock()
        {
            *p = Some((rgba.clone(), w, h));
            PROGRAM_SEQ.fetch_add(1, Ordering::Relaxed);
        }
        let _ = weak.upgrade_in_event_loop(move |app| {
            let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&rgba, w, h);
            let image = Image::from_rgba8(buffer);
            match source {
                0 => app.set_monitor_program(image),
                2 => app.set_monitor_output(image),
                _ => {
                    app.set_monitor_preview(image);
                    app.set_monitor_has_preview(true);
                }
            }
        });
    }
}

/// Média à montrer en aperçu, d'après la page et la sélection : clip choisi sur la timeline, case
/// de la grille live, média du chutier ou de la page Médias. Envoyé au moteur s'il change.
pub fn sync_preview(app: &AppWindow, link: &crate::engine_link::EngineLink) {
    let wanted = wanted_preview(app);
    let changed = match PREVIEW.lock() {
        Ok(mut p) if p.as_ref() != Some(&wanted) => {
            *p = Some(wanted.clone());
            true
        }
        _ => false,
    };
    if changed {
        // plus de média choisi (et pas de scène en aperçu) : l'image d'avant s'efface
        if wanted.is_none() && app.get_live_preview().is_empty() {
            app.set_monitor_has_preview(false);
            app.set_monitor_preview(Image::default());
        }
        let own = wanted.is_some() && app.get_current_page() == "media";
        link.send(Command::SetPreview { media: wanted });
        // page Médias : la visionneuse a sa propre lecture, en pause sur la première image
        app.set_media_preview_playing(false);
        if own {
            link.send(Command::PreviewPlay { playing: Some(false) });
        }
    }
}

/// Lecture / pause de la visionneuse de la page Médias (sans toucher à la sortie).
pub fn preview_play(app: &AppWindow, link: &crate::engine_link::EngineLink, playing: bool) {
    app.set_media_preview_playing(playing);
    link.send(Command::PreviewPlay { playing: Some(playing) });
}

/// Oublie l'aperçu envoyé (nouvelle connexion au moteur : il faut le redemander).
pub fn forget_preview() {
    if let Ok(mut p) = PREVIEW.lock() {
        *p = None;
    }
    LIVE_PREVIEW.with(|p| *p.borrow_mut() = None);
}

thread_local! {
    /// scène, case ou pattern joué dans l'aperçu : (« scene » / « slot » / « pattern », identifiant)
    static LIVE_PREVIEW: std::cell::RefCell<Option<(String, String)>> = const { std::cell::RefCell::new(None) };
}

/// Aperçu live (retour du 14/12 : « lire en prévisualisation avant de sortir sur la projection »).
/// `kind` : « scene », « slot » ou « pattern » (avec son identifiant) joue dans le moniteur
/// Aperçu ; « send » le lance pour de vrai (sortie) et finit l'aperçu ; « stop » le finit.
pub fn live_preview(app: &AppWindow, link: &crate::engine_link::EngineLink, kind: &str, id: &str) {
    use arklight_live_protocol::Action;
    match kind {
        "scene" | "slot" | "pattern" if !id.is_empty() => {
            let (scene, slot, pattern) = match kind {
                "scene" => (Some(id.to_string()), None, None),
                "slot" => (None, Some(id.to_string()), None),
                _ => (None, None, Some(id.to_string())),
            };
            link.send(Command::PreviewLive { scene, slot, pattern });
            LIVE_PREVIEW.with(|p| *p.borrow_mut() = Some((kind.to_string(), id.to_string())));
            app.set_live_preview(preview_label(kind, id).into());
            // le moniteur Aperçu s'ouvre pour le montrer
            app.set_monitors_open(true);
            if app.get_monitor_left() != "preview" && app.get_monitor_right() != "preview" {
                app.set_monitor_left("preview".into());
            }
        }
        "send" => {
            let Some((kind, id)) = LIVE_PREVIEW.with(|p| p.borrow().clone()) else { return };
            let action = match kind.as_str() {
                "scene" => Action::LaunchScene { scene: id },
                "slot" => Action::LaunchSlot { slot: id },
                _ => Action::SetSequencer { pattern: Some(id), quantized: true },
            };
            link.send(Command::Action { action });
            live_preview(app, link, "stop", "");
        }
        _ => {
            link.send(Command::PreviewLive { scene: None, slot: None, pattern: None });
            LIVE_PREVIEW.with(|p| *p.borrow_mut() = None);
            app.set_live_preview("".into());
            // l'image de l'aperçu s'efface ; le média choisi (s'il y en a un) est redemandé
            app.set_monitor_has_preview(false);
            app.set_monitor_preview(Image::default());
            if let Ok(mut p) = PREVIEW.lock() {
                *p = None;
            }
        }
    }
}

/// Nom montré au-dessus de l'aperçu : « Scène Drop », « Case V1 · Intro », « Pattern A ».
fn preview_label(kind: &str, id: &str) -> String {
    let Some(show) = crate::show_view::current() else { return id.to_string() };
    let scene_name = |sid: &str| show.scenes.iter().find(|s| s.id == sid).map(|s| s.name.clone()).unwrap_or_else(|| sid.to_string());
    match kind {
        "scene" => format!("{} {}", crate::lang::tr("Scène", "Scene"), scene_name(id)),
        "slot" => match show.live.iter().find(|s| s.id == id) {
            Some(s) => format!("{} {} · {}", crate::lang::tr("Case", "Slot"), s.track, scene_name(&s.scene)),
            None => id.to_string(),
        },
        _ => format!("{} {}", crate::lang::tr("Pattern", "Pattern"), show.patterns.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_else(|| id.to_string())),
    }
}

fn wanted_preview(app: &AppWindow) -> Option<String> {
    use arklight_live_protocol::show::ClipContent;
    let show = crate::show_view::current()?;
    let media_of = |c: &ClipContent| match c {
        ClipContent::Video(v) if v.title.is_none() && !v.media.is_empty() => Some(v.media.clone()),
        _ => None,
    };
    match app.get_current_page().as_str() {
        "timeline" => {
            let clip = show.track(&app.get_selected_track()).and_then(|t| t.clips.iter().find(|c| c.id == app.get_selected_clip().as_str()));
            clip.and_then(|c| media_of(&c.content)).or_else(|| usize::try_from(app.get_bin_selected()).ok().and_then(|i| show.media.get(i).cloned()))
        }
        "live" => {
            let sel = app.get_live_selected();
            let slot = show.live.iter().find(|s| s.id == sel.slot.as_str());
            slot.and_then(|s| media_of(&s.content)).or_else(|| usize::try_from(app.get_bin_selected()).ok().and_then(|i| show.media.get(i).cloned()))
        }
        "media" => usize::try_from(app.get_selected_media()).ok().and_then(|i| show.media.get(i).cloned()),
        _ => None,
    }
}

/// Écrit la vignette d'un projet (image de la sortie, en PNG), s'il y en a une.
pub fn save_thumbnail(path: &Path) {
    let Some((rgba, w, h)) = PROGRAM.lock().ok().and_then(|p| p.clone()) else { return };
    let Ok(file) = std::fs::File::create(path) else { return };
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    if let Ok(mut writer) = enc.write_header() {
        let _ = writer.write_image_data(&rgba);
    }
}
