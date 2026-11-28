//! Mise à jour automatique (mécanique commune `arkane-common`, reprise d'ARKLIGHT).
//!
//! Vérification discrète au démarrage ; téléchargement et installation seulement à la demande,
//! et jamais pendant la lecture : en show, on ne touche à rien. Les textes affichés sont dans
//! `app.slint` (traduits) : ici on ne transmet qu'un état et un détail.

use crate::AppWindow;
use arkane_common::update::{self, Cancel, Source, Status};
use std::sync::Mutex;
use std::time::Duration;

/// Dépôt des versions publiées. À confirmer : avec la fusion, ce sera sans doute le dépôt
/// d'ARKLIGHT lui-même quand le programme prendra ce nom.
const SOURCE: Source = Source { repo: "22eme-Arkane/ARKLIGHT-LIVE", app: "ARKLIGHT-LIVE" };
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// États affichés (même numérotation que `update-state` dans app.slint ; 0 : rien à dire).
#[derive(Clone, Copy)]
enum State {
    Checking = 1,
    UpToDate = 2,
    NoneYet = 3,
    Failed = 4,
    Available = 5,
    Downloading = 6,
    RefusedPlaying = 7,
    NoInstaller = 8,
}

/// Dernière version trouvée et son installeur.
static FOUND: Mutex<Option<(String, String)>> = Mutex::new(None);

fn found() -> Option<(String, String)> {
    FOUND.lock().ok().and_then(|f| f.clone())
}

fn show(app: &slint::Weak<AppWindow>, state: State, detail: String) {
    let version = found().map(|f| f.0).unwrap_or_default();
    let _ = app.upgrade_in_event_loop(move |app| {
        app.set_update_state(state as i32);
        app.set_update_detail(detail.into());
        app.set_update_version(version.into());
    });
}

/// Vérifie en arrière-plan (au démarrage avec un délai, ou sur demande).
pub fn check(app: slint::Weak<AppWindow>, delay: Duration) {
    let _ = std::thread::Builder::new().name("mise à jour".into()).spawn(move || {
        std::thread::sleep(delay);
        show(&app, State::Checking, String::new());
        let (state, detail) = match update::check(SOURCE, VERSION) {
            Status::Available { version, installer, .. } => {
                if let Ok(mut f) = FOUND.lock() {
                    *f = Some((version, installer));
                }
                (State::Available, String::new())
            }
            Status::UpToDate => (State::UpToDate, String::new()),
            Status::NoneYet => (State::NoneYet, String::new()),
            Status::Failed(e) => (State::Failed, e),
        };
        show(&app, state, detail);
    });
}

/// Télécharge et lance l'installeur ; refusé pendant la lecture.
pub fn install(app: slint::Weak<AppWindow>, playing: bool) {
    if playing {
        return show(&app, State::RefusedPlaying, String::new());
    }
    let Some((version, url)) = found() else { return };
    if url.is_empty() {
        return show(&app, State::NoInstaller, String::new());
    }
    let _ = std::thread::Builder::new().name("téléchargement".into()).spawn(move || {
        let dest = std::env::temp_dir().join("ARKLIGHT LIVE").join(format!("ARKLIGHT-LIVE-{version}-setup.exe"));
        let cancel = Cancel::new();
        let mut last = 0u64;
        show(&app, State::Downloading, "0 %".into());
        let result = update::download(SOURCE, &url, &dest, &cancel, |done, total| {
            if done.saturating_sub(last) >= 512 * 1024 {
                last = done;
                let detail = match total {
                    Some(t) if t > 0 => format!("{} %", done * 100 / t),
                    _ => format!("{} Mo", done / 1_048_576),
                };
                show(&app, State::Downloading, detail);
            }
        });
        match result.and_then(|path| update::run_installer(&path)) {
            // l'installeur prend la suite ; le moteur continue jusqu'à ce qu'il soit relancé
            Ok(()) => {
                let _ = app.upgrade_in_event_loop(|_| {
                    let _ = slint::quit_event_loop();
                });
            }
            Err(e) => show(&app, State::Failed, e),
        }
    });
}
