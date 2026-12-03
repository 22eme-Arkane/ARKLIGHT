//! Setlist : un projet contient plusieurs morceaux, un show par morceau (`<Nom>.json` dans le
//! dossier du projet), dans l'ordre de `setlist.json`. Les morceaux partagent le plateau (patch,
//! profils, groupes, palettes, mapping, sorties, objets, MIDI, macros : `Show::copy_rig_from`) ;
//! chacun a sa timeline, sa grille Live, ses patterns et ses médias. En live, « Morceau suivant »
//! enregistre le morceau quitté puis envoie le suivant au moteur (bascule préparée à côté, comme
//! toute ouverture de show).

use crate::engine_link::EngineLink;
use crate::show_view;
use crate::AppWindow;
use serde::{Deserialize, Serialize};
use slint::{ModelRc, SharedString, VecModel};
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Setlist {
    /// fichiers des morceaux, relatifs au dossier du projet
    #[serde(default)]
    pub songs: Vec<String>,
}

const FILE: &str = "setlist.json";

impl Setlist {
    /// Setlist du dossier ; absente : le seul show ouvert (`current`).
    pub fn load(dir: &Path, current: Option<&str>) -> Setlist {
        let mut s: Setlist = std::fs::read_to_string(dir.join(FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        // morceaux disparus du dossier : retirés ; show ouvert absent de la liste : ajouté
        s.songs.retain(|f| dir.join(f).is_file());
        if let Some(c) = current
            && !s.songs.iter().any(|f| f == c)
        {
            s.songs.push(c.to_string());
        }
        s
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = dir.join("setlist.json.tmp");
        std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, dir.join(FILE))).map_err(|e| e.to_string())
    }

    pub fn index_of(&self, file: &str) -> Option<usize> {
        self.songs.iter().position(|f| f == file)
    }

    /// Monte le morceau `i` d'un rang.
    pub fn move_up(&mut self, i: usize) {
        if i > 0 && i < self.songs.len() {
            self.songs.swap(i, i - 1);
        }
    }
}

/// Dossier et fichier du show ouvert.
fn here() -> Option<(PathBuf, String)> {
    let p = show_view::current_path()?;
    Some((p.parent()?.to_path_buf(), p.file_name()?.to_string_lossy().into_owned()))
}

/// Nom de fichier sûr (Windows) pour un morceau.
pub fn file_for(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
    let s = s.trim_matches(['.', ' ']).to_string();
    format!("{}.json", if s.is_empty() { "Morceau" } else { &s })
}

/// Nom court pour la barre du haut (14 caractères au plus, « … » au-delà) ; la liste des
/// morceaux garde les noms entiers.
pub fn short_name(name: &str) -> String {
    if name.chars().count() <= 14 { name.to_string() } else { format!("{}…", name.chars().take(13).collect::<String>().trim_end()) }
}

/// Barre du haut : « 2 / 5 · Titre » et la liste des morceaux.
pub fn refresh(app: &AppWindow) {
    let Some((dir, file)) = here() else {
        app.set_setlist_label("".into());
        app.set_setlist_songs(ModelRc::default());
        return;
    };
    let s = Setlist::load(&dir, Some(&file));
    let i = s.index_of(&file).unwrap_or(0);
    let name = short_name(file.trim_end_matches(".json"));
    app.set_setlist_label(if s.songs.len() > 1 { format!("{} / {} · {name}", i + 1, s.songs.len()) } else { name }.into());
    let names: Vec<SharedString> = s.songs.iter().map(|f| SharedString::from(f.trim_end_matches(".json"))).collect();
    app.set_setlist_songs(ModelRc::new(VecModel::from(names)));
    app.set_setlist_index(i as i32);
}

/// Enregistre le morceau quitté puis ouvre `file` (dans le dossier du projet).
fn go_to(app: &AppWindow, link: &EngineLink, dir: &Path, file: &str) -> Result<(), String> {
    if show_view::current_path().is_some() {
        show_view::save(false)?;
    }
    show_view::open_path(app, link, &dir.join(file))?;
    refresh(app);
    Ok(())
}

/// Commandes : « prev », « next », « go:<rang> », « new » (demande le nom), « up », « remove »,
/// « rig_all » (copie le plateau dans tous les morceaux).
pub fn action(app: &AppWindow, link: &EngineLink, what: &str) {
    let Some((dir, file)) = here() else {
        app.set_engine_error("Enregistre d'abord le show : la setlist range ses morceaux dans le dossier du projet.".into());
        return;
    };
    let mut s = Setlist::load(&dir, Some(&file));
    let i = s.index_of(&file).unwrap_or(0);
    let result: Result<(), String> = match what {
        "prev" | "next" => {
            let j = if what == "next" { i + 1 } else { i.wrapping_sub(1) };
            match s.songs.get(j).cloned() {
                Some(f) => go_to(app, link, &dir, &f),
                None => Ok(()),
            }
        }
        w if w.starts_with("go:") => match w[3..].parse::<usize>().ok().and_then(|j| s.songs.get(j).cloned()) {
            Some(f) if f != file => go_to(app, link, &dir, &f),
            _ => Ok(()),
        },
        "new" => {
            crate::ask_name(app, "new_song", "", &"Nom du nouveau morceau".into(), "Morceau");
            Ok(())
        }
        "up" => {
            s.move_up(i);
            s.save(&dir)
        }
        "remove" => {
            // retiré de la setlist seulement : le fichier reste dans le dossier
            if s.songs.len() > 1 {
                s.songs.retain(|f| *f != file);
                s.save(&dir)
            } else {
                Ok(())
            }
        }
        "rig_all" => rig_all(&dir, &file, &s),
        _ => Ok(()),
    };
    if let Err(e) = result {
        app.set_engine_error(e.into());
    }
    refresh(app);
}

/// Copie le plateau du morceau ouvert dans tous les autres (fichiers réécrits).
fn rig_all(dir: &Path, file: &str, s: &Setlist) -> Result<(), String> {
    let Some(rig) = show_view::current() else { return Ok(()) };
    for f in s.songs.iter().filter(|f| *f != file) {
        let path = dir.join(f);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{f} : {e}"))?;
        let mut song: arklight_live_protocol::Show = serde_json::from_str(&text).map_err(|e| format!("{f} : {e}"))?;
        song.copy_rig_from(&rig);
        let json = serde_json::to_string_pretty(&song).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| format!("{f} : {e}"))?;
    }
    Ok(())
}

/// Nouveau morceau nommé `name` : même plateau que le morceau ouvert, ajouté après lui et ouvert.
pub fn new_song(app: &AppWindow, link: &EngineLink, name: &str) {
    let Some((dir, file)) = here() else { return };
    let Some(current) = show_view::current() else { return };
    let mut s = Setlist::load(&dir, Some(&file));
    let mut target = file_for(name);
    let mut n = 2;
    while dir.join(&target).exists() {
        target = file_for(&format!("{name} {n}"));
        n += 1;
    }
    let song = current.new_song(name);
    let result = serde_json::to_string_pretty(&song)
        .map_err(|e| e.to_string())
        .and_then(|json| std::fs::write(dir.join(&target), json).map_err(|e| e.to_string()))
        .and_then(|_| {
            let at = s.index_of(&file).map_or(s.songs.len(), |i| i + 1);
            s.songs.insert(at, target.clone());
            s.save(&dir)
        })
        .and_then(|_| go_to(app, link, &dir, &target));
    if let Err(e) = result {
        app.set_engine_error(e.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setlist_file_and_order() {
        let dir = std::env::temp_dir().join(format!("arklight-setlist-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dossier");
        for f in ["Intro.json", "Drop.json"] {
            std::fs::write(dir.join(f), "{}").expect("fichier");
        }
        // pas de setlist : le show ouvert seul
        assert_eq!(Setlist::load(&dir, Some("Intro.json")).songs, vec!["Intro.json"]);
        let mut s = Setlist { songs: vec!["Intro.json".into(), "Drop.json".into(), "Disparu.json".into()] };
        s.save(&dir).expect("écrit");
        let mut back = Setlist::load(&dir, Some("Drop.json"));
        assert_eq!(back.songs, vec!["Intro.json", "Drop.json"], "morceau disparu retiré");
        back.move_up(1);
        assert_eq!(back.songs, vec!["Drop.json", "Intro.json"]);
        back.move_up(0);
        assert_eq!(back.songs[0], "Drop.json");
        assert_eq!(file_for("Final: rappel?"), "Final_ rappel_.json");
        assert_eq!(file_for("  "), "Morceau.json");
        assert_eq!(short_name("Intro"), "Intro");
        assert_eq!(short_name("Le très long morceau final"), "Le très long…");
        s.songs.clear();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
