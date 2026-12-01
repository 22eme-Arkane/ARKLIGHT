//! Médias optimisés en tâche de fond : chaque vidéo importée qui n'est pas en HAP est convertie
//! en Hap Q (« nom_HAP.mov » à côté de l'original), une à la fois, pendant qu'elle se lit
//! déjà directement (FFmpeg). Une fois le fichier écrit, le show est renvoyé au moteur, qui
//! rouvre le média en HAP : « Utiliser le média optimisé si disponible », comme dans Resolve.
//!
//! FFmpeg ne fait que décoder ; la compression HAP est faite par ArkLight
//! (`arklight_live_media::hap`) : n'importe quel FFmpeg convient, y compris celui fourni.

use crate::engine_link::EngineLink;
use crate::{AppWindow, show_view};
use arklight_live_protocol::Command;
use slint::ComponentHandle;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static QUEUE: Mutex<VecDeque<PathBuf>> = Mutex::new(VecDeque::new());
static RUNNING: AtomicBool = AtomicBool::new(false);

fn queue() -> std::sync::MutexGuard<'static, VecDeque<PathBuf>> {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner())
}

/// À optimiser : une vidéo (pas une image) qui n'est pas en HAP et n'a pas de média optimisé.
pub fn needs_optimizing(path: &Path) -> bool {
    if arklight_live_media::ffmpeg::is_image(path) || !path.is_file() {
        return false;
    }
    if arklight_live_media::optimized_path(path).is_none_or(|p| p.is_file()) {
        return false;
    }
    arklight_live_media::probe(path).is_ok_and(|i| !i.hap && i.frames > 1)
}

/// Médias importés (ou show ouvert) : ceux qui ne sont pas en HAP sont mis en file pour être
/// optimisés. Seul le tri rapide se fait ici ; la lecture de l'en-tête attend le fil de fond.
pub fn imported(app: &AppWindow, link: &EngineLink, paths: &[String]) {
    let mut added = 0;
    {
        let mut q = queue();
        for p in paths.iter().map(PathBuf::from) {
            let maybe = !arklight_live_media::ffmpeg::is_image(&p) && arklight_live_media::optimized_path(&p).is_some_and(|o| !o.is_file());
            if maybe && !q.contains(&p) {
                q.push_back(p);
                added += 1;
            }
        }
    }
    if added > 0 {
        start(app, link);
    }
}

/// « Générer un média optimisé » (page Médias) : ce média passe en tête de la file.
pub fn request(app: &AppWindow, link: &EngineLink, path: &str) {
    let p = PathBuf::from(path);
    if arklight_live_media::probe(&p).is_ok_and(|i| i.hap) {
        app.set_engine_error(format!("{} est déjà en HAP", show_view::file_name(path)).into());
        return;
    }
    {
        let mut q = queue();
        q.retain(|x| *x != p);
        q.push_front(p);
    }
    start(app, link);
}

/// Lance le fil de conversion s'il ne tourne pas.
fn start(app: &AppWindow, link: &EngineLink) {
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    let weak = app.as_weak();
    let link = link.clone();
    let spawned = std::thread::Builder::new().name("médias optimisés".into()).spawn(move || {
        loop {
            // (le verrou de la file est rendu tout de suite : l'avancement la consulte)
            let next = queue().pop_front();
            let Some(src) = next else { break };
            let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let Some(out) = arklight_live_media::optimized_path(&src) else { continue };
            if out.is_file() || !needs_optimizing(&src) {
                continue;
            }
            let Some(exe) = arklight_live_media::ffmpeg::find() else {
                let _ = weak.upgrade_in_event_loop(|app| {
                    app.set_engine_error("médias optimisés : FFmpeg introuvable (« Installer FFmpeg », page Médias)".into());
                    app.set_ffmpeg(false);
                });
                queue().clear();
                break;
            };
            let mut shown = -1i32;
            let result = arklight_live_media::ffmpeg::convert_to_hapq(&exe, &src, &out, |p| {
                let pct = (p * 100.0) as i32;
                if pct != shown {
                    shown = pct;
                    let waiting = queue().len();
                    let text = if waiting > 0 { format!("{name} — {pct} % (+{waiting})") } else { format!("{name} — {pct} %") };
                    let _ = weak.upgrade_in_event_loop(move |app| app.set_optimizing(text.into()));
                }
                true
            });
            let link = link.clone();
            let _ = weak.upgrade_in_event_loop(move |app| {
                app.set_optimizing("".into());
                match result {
                    Ok(()) => {
                        // le moteur rouvre ce média en HAP ; la page Médias relit ses infos
                        show_view::forget_probe(&src);
                        if let Some(show) = show_view::current() {
                            link.send(Command::SetShow { show: Box::new(show.clone()) });
                            show_view::refresh_media(&app, &show);
                        }
                    }
                    Err(e) => app.set_engine_error(format!("média optimisé de {name} : {e}").into()),
                }
            });
        }
        RUNNING.store(false, Ordering::Release);
        // un média ajouté pendant la fin du dernier tour
        if !queue().is_empty() {
            let _ = weak.upgrade_in_event_loop(move |app| start(&app, &link));
        }
    });
    if spawned.is_err() {
        RUNNING.store(false, Ordering::Release);
    }
}
