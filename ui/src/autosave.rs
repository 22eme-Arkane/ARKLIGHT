//! Copie de secours du show (retour du 14/12 : « un système de sauvegarde automatique »).
//!
//! Toutes les minutes, si le show a changé depuis le dernier enregistrement, il est copié dans
//! `secours.json` du dossier des réglages, avec le chemin de son fichier. Le fichier du show
//! n'est jamais écrit sans qu'on le demande (« Quitter sans enregistrer » garde son sens) : la
//! copie sert après un plantage, une coupure de courant ou une fermeture forcée. Au lancement
//! suivant, elle est proposée ; un enregistrement ou une sortie normale l'efface.

use crate::show_view;
use arklight_live_protocol::show::Show;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

/// Intervalle entre deux copies.
pub const EVERY: Duration = Duration::from_secs(60);

#[derive(Serialize, Deserialize)]
struct Copy {
    /// fichier du show (absent : show jamais enregistré)
    #[serde(default)]
    path: Option<PathBuf>,
    /// moment de la copie (secondes depuis 1970)
    #[serde(default)]
    when: u64,
    show: Show,
}

fn file() -> Option<PathBuf> {
    crate::settings::dir().map(|d| d.join("secours.json"))
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Appelé toutes les minutes : copie le show modifié, efface la copie d'un show enregistré.
pub fn tick() {
    let Some(file) = file() else { return };
    if !show_view::is_dirty() {
        if file.exists() {
            let _ = std::fs::remove_file(&file);
        }
        return;
    }
    let Some(show) = show_view::current() else { return };
    let copy = Copy { path: show_view::current_path(), when: now(), show };
    // texte préparé ici (rapide), écrit à côté (le disque ne fait pas attendre l'interface)
    let Ok(json) = serde_json::to_string(&copy) else { return };
    std::thread::spawn(move || {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = file.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
    });
}

/// Sortie normale (enregistré ou « Quitter sans enregistrer ») : la copie ne sert plus.
pub fn discard() {
    if let Some(file) = file() {
        let _ = std::fs::remove_file(file);
    }
}

/// Copie laissée par une session qui ne s'est pas fermée normalement : son show, son fichier,
/// et depuis combien de minutes.
pub fn leftover() -> Option<(Show, Option<PathBuf>, u64)> {
    let text = std::fs::read_to_string(file()?).ok()?;
    let copy: Copy = serde_json::from_str(&text).ok()?;
    Some((copy.show, copy.path, now().saturating_sub(copy.when) / 60))
}

thread_local! {
    /// copie proposée au lancement, gardée en mémoire jusqu'à la réponse (l'enregistrement de
    /// chaque minute peut effacer le fichier entre-temps)
    static PENDING: std::cell::RefCell<Option<(Show, Option<PathBuf>)>> = const { std::cell::RefCell::new(None) };
}

/// Au lancement : propose de reprendre la copie de secours, s'il y en a une, par une fenêtre
/// d'ArkLight (une boîte de Windows restait invisible derrière la fenêtre et bloquait tout, essai
/// du 14/12). La réponse arrive par `answer`.
pub fn offer(app: &crate::AppWindow) {
    let Some((show, path, minutes)) = leftover() else { return };
    let name = path.as_ref().and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| show.name.clone());
    app.set_restore_name(name.into());
    app.set_restore_minutes(i32::try_from(minutes).unwrap_or(i32::MAX));
    PENDING.with(|p| *p.borrow_mut() = Some((show, path)));
    app.set_restore_open(true);
}

/// Réponse à la fenêtre de secours : reprendre la copie (page Timeline), ou l'effacer.
pub fn answer(app: &crate::AppWindow, restore: bool) {
    app.set_restore_open(false);
    let pending = PENDING.with(|p| p.borrow_mut().take());
    match pending {
        Some((show, path)) if restore => {
            show_view::restore(app, show, path);
            app.set_current_page("timeline".into());
        }
        _ => discard(),
    }
}
