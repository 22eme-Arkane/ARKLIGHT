//! Page Projets, sur le modèle de celle de PANDORA (ui/page_projects.py) : « Nouveau projet » et
//! « Ouvrir un projet… » en haut, recherche, projets récents en grandes vignettes centrées
//! (3 × 2 par page), clic droit : ouvrir, renommer, dupliquer, afficher dans l'explorateur,
//! retirer de la liste.
//!
//! Un projet est un dossier `Documents\ARKLIGHT LIVE\<Nom>\` qui contient le show `<Nom>.json`
//! et sa vignette `<Nom>.png` (image de la sortie, écrite à chaque enregistrement). Un show
//! ouvert ailleurs compte aussi comme projet. La liste des récents est dans les réglages.

use crate::commands::Ctx;
use crate::{AppWindow, ProjectCard, show_view};
use slint::{Image, ModelRc, VecModel};
use std::path::{Path, PathBuf};
use std::rc::Rc;

const RECENT_LIMIT: usize = 50;

/// Dossier des projets : Documents\ARKLIGHT LIVE (Documents de OneDrive s'il est redirigé).
pub fn projects_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let docs = [home.join("Documents"), home.join("OneDrive").join("Documents")].into_iter().find(|d| d.is_dir()).unwrap_or_else(|| home.join("Documents"));
    docs.join("ARKLIGHT LIVE")
}

/// Vignette d'un show : même nom, en .png.
pub fn thumbnail_path(show: &Path) -> PathBuf {
    show.with_extension("png")
}

pub fn add_recent(ctx: &Ctx, path: &Path) {
    let p = path.to_string_lossy().into_owned();
    let mut s = ctx.settings.borrow_mut();
    s.recent.retain(|r| r != &p);
    s.recent.insert(0, p);
    s.recent.truncate(RECENT_LIMIT);
    s.save();
}

/// Après un enregistrement : en tête des récents, vignette prise sur la sortie.
pub fn saved(app: &AppWindow, ctx: &Ctx, path: &Path) {
    add_recent(ctx, path);
    crate::monitors::save_thumbnail(&thumbnail_path(path));
    if app.get_current_page() == "projects" {
        refresh(app, ctx);
    }
}

fn date_of(path: &Path) -> String {
    let Ok(modified) = std::fs::metadata(path).and_then(|m| m.modified()) else { return String::new() };
    let secs = modified.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    // date civile (UTC) sans bibliothèque : jours depuis 1970 → année, mois, jour
    let days = secs.div_euclid(86_400);
    let (y, m, d) = civil(days);
    format!("{d:02}/{m:02}/{y}")
}

/// Jour, mois, année d'un nombre de jours depuis le 1er janvier 1970 (algorithme de H. Hinnant).
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Remplit la page avec les projets récents (filtrés par la recherche).
pub fn refresh(app: &AppWindow, ctx: &Ctx) {
    let query = app.get_projects_query().to_lowercase();
    let current = show_view::current_path();
    let (recent, missing): (Vec<String>, usize) = {
        let mut s = ctx.settings.borrow_mut();
        let before = s.recent.len();
        s.recent.retain(|p| Path::new(p).exists());
        let missing = before - s.recent.len();
        if missing > 0 {
            s.save();
        }
        (s.recent.clone(), missing)
    };
    let cards: Vec<ProjectCard> = recent
        .iter()
        .map(PathBuf::from)
        .filter(|p| query.is_empty() || p.file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&query)))
        .map(|p| {
            let thumb = thumbnail_path(&p);
            let image = if thumb.exists() { Image::load_from_path(&thumb).ok() } else { None };
            ProjectCard {
                name: p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default().into(),
                path: p.to_string_lossy().into_owned().into(),
                date: date_of(&p).into(),
                has_thumb: image.is_some(),
                thumb: image.unwrap_or_default(),
                current: current.as_deref() == Some(p.as_path()),
            }
        })
        .collect();
    app.set_projects_missing(missing as i32);
    app.set_project_cards(ModelRc::from(Rc::new(VecModel::from(cards))));
}

/// Ouvre un projet de la liste.
pub fn open(app: &AppWindow, ctx: &Ctx, path: &Path) {
    if !crate::commands::confirm_discard(app, ctx) {
        return;
    }
    match show_view::open_path(app, &ctx.link, path) {
        Ok(()) => {
            add_recent(ctx, path);
            app.set_current_page("timeline".into());
        }
        Err(e) => app.set_engine_error(e.into()),
    }
}

/// Nom de dossier sûr (Windows) tiré du nom du projet.
fn safe_name(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
    let s = s.trim_matches(['.', ' ']).to_string();
    if s.is_empty() { "Sans titre".into() } else { s }
}

/// Dossier libre pour `name` dans le dossier des projets (« Nom », « Nom 2 »…).
fn free_folder(base: &Path, name: &str) -> PathBuf {
    let mut n = 1;
    loop {
        let folder = if n == 1 { base.join(name) } else { base.join(format!("{name} {n}")) };
        if !folder.exists() {
            return folder;
        }
        n += 1;
    }
}

/// Nouveau projet : dossier, show vide enregistré, ouvert.
pub fn create(app: &AppWindow, ctx: &Ctx, name: &str) {
    if !crate::commands::confirm_discard(app, ctx) {
        return;
    }
    let name = safe_name(name);
    // dossier de destination choisi (proposé : Documents\ARKLIGHT LIVE) ; Annuler : rien n'est créé
    let Some(base) = rfd::FileDialog::new().set_title("Dossier où créer le projet").set_directory(projects_dir()).pick_folder() else { return };
    let folder = free_folder(&base, &name);
    let stem = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name);
    let path = folder.join(format!("{stem}.json"));
    let result = std::fs::create_dir_all(&folder).map_err(|e| e.to_string()).and_then(|_| show_view::create_at(app, &ctx.link, &path, &stem));
    match result {
        Ok(()) => {
            add_recent(ctx, &path);
            app.set_current_page("timeline".into());
        }
        Err(e) => app.set_engine_error(format!("nouveau projet : {e}").into()),
    }
}

/// Dossier des shows fournis (démos, exemples) : à côté du programme une fois installé, à la
/// racine du dépôt pendant le développement.
fn shows_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [dir.join("shows"), dir.join("..").join("..").join("shows"), PathBuf::from("shows")].into_iter().find(|d| d.is_dir())
}

/// Ouvre un projet d'exemple (`shows/<file>`) comme un nouveau projet : copié dans le dossier des
/// projets (l'original reste intact), ouvert sur la page Simulateur.
pub fn open_example(app: &AppWindow, ctx: &Ctx, file: &str) {
    if !crate::commands::confirm_discard(app, ctx) {
        return;
    }
    let result = (|| -> Result<PathBuf, String> {
        let source = shows_dir().map(|d| d.join(file)).filter(|p| p.is_file()).ok_or_else(|| format!("{file} introuvable"))?;
        let text = std::fs::read_to_string(&source).map_err(|e| e.to_string())?;
        let mut show: arklight_live_protocol::show::Show = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        if crate::lang::english() {
            show.name = show.name.replace("Exemple — tournage de nuit", "Sample — night shoot").replace("Exemple — clip", "Sample — music video");
        }
        let folder = free_folder(&projects_dir(), &safe_name(&show.name));
        let stem = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| show.name.clone());
        show.name = stem.clone();
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let path = folder.join(format!("{stem}.json"));
        std::fs::write(&path, serde_json::to_string_pretty(&show).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        Ok(path)
    })();
    match result.and_then(|path| show_view::open_path(app, &ctx.link, &path).map(|_| path)) {
        Ok(path) => {
            add_recent(ctx, &path);
            app.set_current_page("simulator".into());
        }
        Err(e) => app.set_engine_error(format!("exemple : {e}").into()),
    }
}

/// Actions du clic droit sur une vignette.
pub fn card_action(app: &AppWindow, ctx: &Ctx, action: &str, path: &str, arg: &str) {
    let p = PathBuf::from(path);
    match action {
        "open" => open(app, ctx, &p),
        "reveal" => {
            let _ = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
        }
        "remove" => {
            let mut s = ctx.settings.borrow_mut();
            s.recent.retain(|r| r != path);
            s.save();
        }
        "duplicate" => {
            let stem = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            // la copie va à côté du dossier du projet d'origine
            let base = p.parent().and_then(Path::parent).map(Path::to_path_buf).unwrap_or_else(projects_dir);
            let folder = free_folder(&base, &format!("{stem} (copie)"));
            let new_stem = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let target = folder.join(format!("{new_stem}.json"));
            let copied = std::fs::create_dir_all(&folder).and_then(|_| std::fs::copy(&p, &target)).map(|_| {
                let _ = std::fs::copy(thumbnail_path(&p), thumbnail_path(&target));
            });
            match copied {
                Ok(()) => add_recent(ctx, &target),
                Err(e) => app.set_engine_error(format!("dupliquer : {e}").into()),
            }
        }
        "rename" => {
            let name = safe_name(arg);
            let target = p.with_file_name(format!("{name}.json"));
            if target != p {
                if target.exists() {
                    app.set_engine_error(format!("« {name} » existe déjà").into());
                    return;
                }
                if let Err(e) = std::fs::rename(&p, &target) {
                    app.set_engine_error(format!("renommer : {e}").into());
                    return;
                }
                let _ = std::fs::rename(thumbnail_path(&p), thumbnail_path(&target));
                let mut s = ctx.settings.borrow_mut();
                for r in s.recent.iter_mut() {
                    if r == path {
                        *r = target.to_string_lossy().into_owned();
                    }
                }
                s.save();
                drop(s);
                show_view::moved(&p, &target, &name);
            }
        }
        _ => {}
    }
    refresh(app, ctx);
}

#[cfg(test)]
mod tests {
    #[test]
    fn civil_dates() {
        assert_eq!(super::civil(0), (1970, 1, 1));
        assert_eq!(super::civil(20_786), (2026, 11, 29));
        assert_eq!(super::safe_name(" Mon show: v2 "), "Mon show_ v2");
    }
}
