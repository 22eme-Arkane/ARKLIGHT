//! Vignettes des médias (une image de la vidéo, dans les clips de la timeline), faites par FFmpeg
//! dans un fil à part ; la timeline est redessinée quand une vignette arrive.

use crate::AppWindow;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// Hauteur des vignettes (un peu plus que la hauteur d'un clip : l'image est centrée).
const HEIGHT: u32 = 64;

thread_local! {
    /// vignette de chaque média (`None` : en cours ou impossible)
    static CACHE: RefCell<HashMap<String, Option<Image>>> = RefCell::new(HashMap::new());
    static APP: RefCell<Option<slint::Weak<AppWindow>>> = const { RefCell::new(None) };
}

/// Fenêtre à redessiner quand une vignette arrive (au démarrage).
pub fn init(app: &AppWindow) {
    APP.with(|a| *a.borrow_mut() = Some(app.as_weak()));
}

static QUEUE: Mutex<Vec<String>> = Mutex::new(Vec::new());
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Vignette d'un média ; absente, elle est demandée (la timeline sera redessinée à son arrivée).
pub fn get(media: &str) -> Option<Image> {
    if media.is_empty() {
        return None;
    }
    let known = CACHE.with(|c| c.borrow().get(media).cloned());
    match known {
        Some(image) => image,
        None => {
            CACHE.with(|c| c.borrow_mut().insert(media.to_string(), None));
            QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push(media.to_string());
            if let Some(app) = APP.with(|a| a.borrow().as_ref().and_then(|w| w.upgrade())) {
                start(&app);
            }
            None
        }
    }
}

fn start(app: &AppWindow) {
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    let weak = app.as_weak();
    let spawned = std::thread::Builder::new().name("vignettes".into()).spawn(move || {
        loop {
            let next = QUEUE.lock().unwrap_or_else(|e| e.into_inner()).pop();
            let Some(media) = next else { break };
            let buffer = make(&media);
            let _ = weak.upgrade_in_event_loop(move |app| {
                let image = buffer.map(Image::from_rgba8);
                let ok = image.is_some();
                CACHE.with(|c| c.borrow_mut().insert(media, image));
                if ok {
                    crate::show_view::refresh_tracks(&app);
                }
            });
        }
        RUNNING.store(false, Ordering::Release);
    });
    if spawned.is_err() {
        RUNNING.store(false, Ordering::Release);
    }
}

/// Une image du média (au quart de sa durée), haute de `HEIGHT` points.
fn make(media: &str) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let exe = arklight_live_media::ffmpeg::find()?;
    let path = PathBuf::from(media);
    let probe = arklight_live_media::ffmpeg::probe(&exe, &path).ok()?;
    let h = HEIGHT;
    let w = ((probe.width.max(1) as f64 / probe.height.max(1) as f64 * h as f64).round() as u32).clamp(8, 256);
    let start = if probe.still { 0 } else { probe.frames() / 4 };
    let mut pipe = arklight_live_media::ffmpeg::RgbaPipe::spawn(&exe, &path, &probe, start, w, h, true).ok()?;
    let mut data = Vec::new();
    if !pipe.read(&mut data).ok()? {
        return None;
    }
    Some(SharedPixelBuffer::clone_from_slice(&data, w, h))
}
