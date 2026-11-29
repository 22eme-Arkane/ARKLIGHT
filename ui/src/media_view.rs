//! Page Médias (façon DaVinci Resolve) : stockage (dossiers de l'ordinateur), fiche du média
//! choisi, chutier ; « Générer un média optimisé » avec FFmpeg (installable par winget).

use crate::engine_link::EngineLink;
use crate::{AppWindow, StorageEntry, ffmpeg, show_view};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Extensions vidéo montrées dans le stockage (seul le HAP .mov se lit en direct ; les autres
/// passent par « Générer un média optimisé »).
const VIDEO: [&str; 7] = ["mov", "mp4", "m4v", "avi", "mkv", "webm", "mxf"];

thread_local! {
    static FOLDER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn entry(name: &str, path: &Path, folder: bool) -> StorageEntry {
    StorageEntry { name: name.into(), path: path.to_string_lossy().into_owned().into(), folder }
}

/// Raccourcis du stockage : dossier du projet, Documents, Vidéos, Bureau, Téléchargements, lecteurs.
fn places() -> Vec<StorageEntry> {
    let mut out = Vec::new();
    if let Some(dir) = show_view::current_path().and_then(|p| p.parent().map(Path::to_path_buf)) {
        out.push(entry("Dossier du projet", &dir, true));
    }
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    if let Some(home) = &home {
        for (name, sub) in [("Documents", "Documents"), ("Vidéos", "Videos"), ("Bureau", "Desktop"), ("Téléchargements", "Downloads")] {
            let p = home.join(sub);
            if p.is_dir() {
                out.push(entry(name, &p, true));
            }
        }
    }
    for letter in b'C'..=b'Z' {
        let p = PathBuf::from(format!("{}:\\", letter as char));
        if p.is_dir() {
            out.push(entry(&format!("Lecteur {}:", letter as char), &p, true));
        }
    }
    out
}

/// Ouvre un dossier du stockage (« …\.. » : le dossier parent).
pub fn browse(app: &AppWindow, path: &str) {
    let mut p = PathBuf::from(path);
    if path.ends_with("\\..") {
        p = PathBuf::from(&path[..path.len() - 4]);
        if let Some(parent) = p.parent() {
            p = parent.to_path_buf();
        }
    }
    if !p.is_dir() {
        return;
    }
    let mut folders = Vec::new();
    let mut files = Vec::new();
    if let Ok(read) = std::fs::read_dir(&p) {
        for e in read.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name.starts_with('$') {
                continue;
            }
            if path.is_dir() {
                folders.push((name, path));
            } else if path.extension().and_then(|x| x.to_str()).is_some_and(|x| VIDEO.contains(&x.to_lowercase().as_str())) {
                files.push((name, path));
            }
        }
    }
    folders.sort_by_key(|(n, _)| n.to_lowercase());
    files.sort_by_key(|(n, _)| n.to_lowercase());
    let entries: Vec<StorageEntry> = folders.iter().map(|(n, p)| entry(n, p, true)).chain(files.iter().map(|(n, p)| entry(n, p, false))).collect();
    app.set_media_folder(p.to_string_lossy().into_owned().into());
    app.set_media_entries(ModelRc::from(Rc::new(VecModel::from(entries))));
    FOLDER.with(|f| *f.borrow_mut() = Some(p));
}

/// Remplit la page : raccourcis, dossier ouvert (le projet, sinon Vidéos), état de FFmpeg.
pub fn refresh(app: &AppWindow) {
    let places = places();
    let folder = FOLDER.with(|f| f.borrow().clone()).or_else(|| places.first().map(|p| PathBuf::from(p.path.as_str())));
    app.set_media_places(ModelRc::from(Rc::new(VecModel::from(places))));
    if let Some(folder) = folder {
        browse(app, &folder.to_string_lossy());
    }
    check_ffmpeg(app);
}

/// Cherche FFmpeg (dans un fil : la vérification lance FFmpeg une fois).
pub fn check_ffmpeg(app: &AppWindow) {
    let weak = app.as_weak();
    let _ = std::thread::Builder::new().name("ffmpeg".into()).spawn(move || {
        let found = ffmpeg::find_with_hap();
        let _ = weak.upgrade_in_event_loop(move |app| match found {
            Ok(_) => {
                app.set_ffmpeg(true);
                app.set_ffmpeg_problem("".into());
            }
            Err(e) => {
                app.set_ffmpeg(false);
                app.set_ffmpeg_problem(e.into());
            }
        });
    });
}

/// Ajoute une vidéo au show (chutier).
pub fn add_file(app: &AppWindow, link: &EngineLink, path: &str) {
    let path = path.to_string();
    show_view::edit_pub(app, link, |show| {
        if !show.media.contains(&path) {
            show.media.push(path.clone());
        }
    });
    if let Some(i) = show_view::current().and_then(|s| s.media.iter().position(|m| *m == path)) {
        app.set_selected_media(i as i32);
    }
}

/// « Installer FFmpeg » : console winget, puis nouvelle recherche quand elle se ferme.
pub fn install_ffmpeg(app: &AppWindow) {
    let weak = app.as_weak();
    let result = ffmpeg::install_with_winget(move || {
        let _ = weak.upgrade_in_event_loop(|app| check_ffmpeg(&app));
    });
    if let Err(e) = result {
        app.set_engine_error(format!("installer FFmpeg : {e}").into());
    }
}

/// « Générer un média optimisé » : HAP Q à côté de l'original (« nom_HAP.mov »), ajouté au show.
pub fn optimize(app: &AppWindow, link: &EngineLink, path: &str) {
    let exe = match ffmpeg::find_with_hap() {
        Ok(exe) => exe,
        Err(e) => {
            app.set_engine_error(format!("média optimisé : {e} — « Installer FFmpeg » sur la page Médias").into());
            app.set_ffmpeg(false);
            app.set_ffmpeg_problem(e.into());
            return;
        }
    };
    let src = PathBuf::from(path);
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "media".into());
    let out = src.with_file_name(format!("{stem}_HAP.mov"));
    app.set_optimizing(src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default().into());
    let weak = app.as_weak();
    let link = link.clone();
    let _ = std::thread::Builder::new().name("média optimisé".into()).spawn(move || {
        let result = ffmpeg::optimize(&exe, &src, &out).map(|_| out.to_string_lossy().into_owned());
        let _ = weak.upgrade_in_event_loop(move |app| {
            app.set_optimizing("".into());
            match result {
                Ok(out) => add_file(&app, &link, &out),
                Err(e) => app.set_engine_error(format!("média optimisé : {e}").into()),
            }
        });
    });
}
