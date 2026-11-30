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
    /// stockage : entrées choisies (chemins) et entrée d'ancrage pour Maj+clic
    static SELECTION: RefCell<(Vec<String>, Option<usize>)> = const { RefCell::new((Vec::new(), None)) };
}

fn entry(name: &str, path: &Path, folder: bool) -> StorageEntry {
    StorageEntry { name: name.into(), path: path.to_string_lossy().into_owned().into(), folder, selected: false }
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
    SELECTION.with(|s| *s.borrow_mut() = (Vec::new(), None));
    app.set_media_selection_count(0);
}

/// Nouvelle sélection après un clic sur l'entrée `index` (seules les vidéos se choisissent) :
/// clic seul = elle seule, Ctrl = ajoutée ou retirée, Maj = plage depuis l'ancre.
pub fn select_index(entries: &[(String, bool)], current: &[String], anchor: Option<usize>, index: usize, ctrl: bool, shift: bool) -> (Vec<String>, Option<usize>) {
    let Some((path, folder)) = entries.get(index) else { return (current.to_vec(), anchor) };
    if *folder {
        return (Vec::new(), None);
    }
    if shift && let Some(a) = anchor.filter(|a| *a < entries.len()) {
        let (lo, hi) = (a.min(index), a.max(index));
        let mut out: Vec<String> = if ctrl { current.to_vec() } else { Vec::new() };
        for (p, f) in &entries[lo..=hi] {
            if !f && !out.contains(p) {
                out.push(p.clone());
            }
        }
        return (out, anchor);
    }
    if ctrl {
        let mut out = current.to_vec();
        match out.iter().position(|p| p == path) {
            Some(i) => {
                out.remove(i);
            }
            None => out.push(path.clone()),
        }
        return (out, Some(index));
    }
    (vec![path.clone()], Some(index))
}

/// Clic sur une entrée du stockage.
pub fn entry_click(app: &AppWindow, index: usize, ctrl: bool, shift: bool) {
    use slint::Model;
    let model = app.get_media_entries();
    let entries: Vec<(String, bool)> = model.iter().map(|e| (e.path.to_string(), e.folder)).collect();
    let chosen = SELECTION.with(|s| {
        let mut s = s.borrow_mut();
        let (sel, anchor) = select_index(&entries, &s.0, s.1, index, ctrl, shift);
        *s = (sel.clone(), anchor);
        sel
    });
    for i in 0..model.row_count() {
        if let Some(mut e) = model.row_data(i) {
            let on = chosen.iter().any(|p| p.as_str() == e.path.as_str());
            if e.selected != on {
                e.selected = on;
                model.set_row_data(i, e);
            }
        }
    }
    app.set_media_selection_count(chosen.len() as i32);
}

/// Données glissées depuis le stockage : toute la sélection si l'entrée en fait partie.
pub fn entry_drag_data(path: &str) -> slint::DataTransfer {
    let selection = SELECTION.with(|s| s.borrow().0.clone());
    if selection.len() > 1 && selection.iter().any(|p| p == path) {
        let mut data = slint::DataTransfer::default();
        data.set_file_paths(selection.iter());
        data
    } else {
        crate::inspector::drag_data(path)
    }
}

/// « Ajouter la sélection au show ».
pub fn add_selection(app: &AppWindow, link: &EngineLink) {
    let selection = SELECTION.with(|s| s.borrow().0.clone());
    for p in &selection {
        add_file(app, link, p);
    }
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

/// Ajoute une vidéo au show (chutier) ; plusieurs chemins, un par ligne, sont acceptés.
pub fn add_file(app: &AppWindow, link: &EngineLink, path: &str) {
    if path.contains('\n') {
        for p in path.lines().filter(|p| !p.trim().is_empty()) {
            add_file(app, link, p);
        }
        return;
    }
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

#[cfg(test)]
mod tests {
    use super::select_index;

    fn entries() -> Vec<(String, bool)> {
        vec![("dossier".into(), true), ("a.mp4".into(), false), ("b.mov".into(), false), ("c.mov".into(), false), ("d.mov".into(), false)]
    }

    #[test]
    fn click_ctrl_and_shift_select_like_filmcraft() {
        let e = entries();
        // clic : celle-là seule
        let (sel, anchor) = select_index(&e, &[], None, 1, false, false);
        assert_eq!(sel, vec!["a.mp4"]);
        // Ctrl+clic : ajoutée, puis retirée
        let (sel, anchor) = select_index(&e, &sel, anchor, 3, true, false);
        assert_eq!(sel, vec!["a.mp4", "c.mov"]);
        let (sel2, _) = select_index(&e, &sel, anchor, 1, true, false);
        assert_eq!(sel2, vec!["c.mov"]);
        // Maj+clic : plage depuis l'ancre (c.mov) jusqu'à d.mov ; le dossier n'est jamais pris
        let (sel, _) = select_index(&e, &sel, anchor, 4, false, true);
        assert_eq!(sel, vec!["c.mov", "d.mov"]);
        let (sel, _) = select_index(&e, &[], Some(4), 1, false, true);
        assert_eq!(sel, vec!["a.mp4", "b.mov", "c.mov", "d.mov"]);
        // clic sur un dossier : plus rien
        assert!(select_index(&e, &sel, Some(1), 0, false, false).0.is_empty());
    }
}
