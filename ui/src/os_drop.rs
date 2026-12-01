//! Fichiers glissés depuis l'explorateur de Windows.
//!
//! Slint (1.18, winit) ne transmet pas ces dépôts à ses zones `DropArea`, et winit les signale
//! sans position (`DroppedFile`, un fichier à la fois). On les regroupe donc, on lit la position
//! du curseur au moment du lâcher, et on la confie au global `OsDrop` : la case Live ou la piste
//! de la timeline qui se trouve sous le curseur les prend comme un média glissé du chutier.
//! Si aucune zone ne les prend (ailleurs dans la fenêtre), ils vont dans le chutier.

use crate::engine_link::EngineLink;
use crate::{AppWindow, OsDrop};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

/// Extensions acceptées : vidéos (HAP lu directement, les autres par FFmpeg en attendant leur
/// média optimisé) et images fixes.
pub fn media_extensions() -> Vec<&'static str> {
    arklight_live_media::ffmpeg::VIDEO_EXTENSIONS.iter().chain(arklight_live_media::ffmpeg::IMAGE_EXTENSIONS).copied().collect()
}

/// Ce fichier est-il un média lisible (vidéo ou image, d'après son extension) ?
pub fn is_video(path: &std::path::Path) -> bool {
    arklight_live_media::ffmpeg::is_media(path)
}

thread_local! {
    /// fichiers lâchés ensemble (winit les envoie un par un)
    static PENDING: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// Un fichier lâché : regroupé avec ceux qui arrivent dans la foulée, puis traité.
pub fn file_dropped(app: &AppWindow, link: &EngineLink, path: PathBuf) {
    let first = PENDING.with(|p| {
        let mut p = p.borrow_mut();
        p.push(path);
        p.len() == 1
    });
    if !first {
        return;
    }
    let weak = app.as_weak();
    let link = link.clone();
    slint::Timer::single_shot(Duration::from_millis(60), move || {
        let Some(app) = weak.upgrade() else { return };
        let paths: Vec<PathBuf> = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
        deliver(&app, &link, paths);
    });
}

fn deliver(app: &AppWindow, link: &EngineLink, paths: Vec<PathBuf>) {
    let (videos, others): (Vec<PathBuf>, Vec<PathBuf>) = paths.into_iter().partition(|p| is_video(p));
    if let Some(p) = others.first() {
        app.set_engine_error(format!("{} : pas une vidéo ({} fichier(s) ignoré(s))", p.display(), others.len()).into());
    }
    if videos.is_empty() {
        return;
    }
    let page = app.get_current_page().to_string();
    let Some((x, y)) = cursor_in_window(app) else {
        crate::inspector::files_dropped(app, link, &videos);
        return;
    };
    let mut data = slint::DataTransfer::default();
    data.set_file_paths(videos.iter());
    let g = app.global::<OsDrop>();
    g.set_x(x);
    g.set_y(y);
    g.set_page(page.into());
    g.set_data(data);
    g.set_taken(false);
    g.set_seq(g.get_seq().wrapping_add(1));
    // la zone visée réagit au changement ; sinon, chutier (ou tête de lecture sur la timeline)
    let weak = app.as_weak();
    let link = link.clone();
    slint::Timer::single_shot(Duration::from_millis(120), move || {
        let Some(app) = weak.upgrade() else { return };
        if !app.global::<OsDrop>().get_taken() {
            crate::inspector::files_dropped(&app, &link, &videos);
        }
    });
}

/// Position du curseur dans la fenêtre, en points logiques (ceux de Slint).
#[cfg(windows)]
fn cursor_in_window(app: &AppWindow) -> Option<(f32, f32)> {
    use slint::winit_030::WinitWindowAccessor;
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY : GetCursorPos écrit dans le POINT fourni, qui vit pendant l'appel
    if unsafe { GetCursorPos(&mut p) } == 0 {
        return None;
    }
    let (origin, scale) = app.window().with_winit_window(|w| (w.inner_position().ok(), w.scale_factor()))?;
    let origin = origin?;
    let scale = if scale > 0.0 { scale } else { 1.0 };
    Some((((p.x - origin.x) as f64 / scale) as f32, ((p.y - origin.y) as f64 / scale) as f32))
}

#[cfg(not(windows))]
fn cursor_in_window(_app: &AppWindow) -> Option<(f32, f32)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_videos_by_extension() {
        assert!(is_video(std::path::Path::new(r"C:\rushs\plan.MP4")));
        assert!(is_video(std::path::Path::new("boucle_HAP.mov")));
        assert!(!is_video(std::path::Path::new("notes.txt")));
        assert!(is_video(std::path::Path::new("concert.mkv")) && is_video(std::path::Path::new("logo.PNG")));
        assert!(media_extensions().contains(&"webm") && media_extensions().contains(&"jpg"));
        assert!(!is_video(std::path::Path::new("sans_extension")));
    }
}
