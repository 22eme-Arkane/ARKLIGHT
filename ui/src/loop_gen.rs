//! « Générer une loop » : une courte vidéo générée par l'IA vidéo de PANDORA (Seedance 2.0 par
//! fal.ai), téléchargée dans le dossier du show, ajoutée aux médias puis convertie en Hap Q comme
//! toute vidéo. **Génération payante** (environ 0,30 $ par seconde) : le coût est affiché avant
//! l'envoi, et rien ne part sans un clic sur « Générer (payant) » (décision du 02/12/2026).
//!
//! Même fournisseur et même clé que PANDORA : la clé fal.ai est lue dans la configuration de
//! PANDORA (`%LOCALAPPDATA%\PANDORA\data\config.json`, champ `api_key`), jamais écrite, ou dans la
//! variable `FAL_KEY`. PANDORA étant sous GPL v3, son code n'est pas repris : seul l'API publique de
//! fal.ai est appelée (file d'attente : envoi, état, résultat).

use crate::engine_link::EngineLink;
use crate::AppWindow;
use arklight_ai::http::{Cancel, Request};
use slint::ComponentHandle;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Modèle de PANDORA pour le texte → vidéo.
const ENDPOINT: &str = "bytedance/seedance-2.0/text-to-video";
/// Prix affiché (Seedance 2.0, 720p), en dollars par seconde.
const PRICE_PER_SECOND: f64 = 0.30;
/// Attente maximale d'une génération.
const MAX_WAIT: Duration = Duration::from_secs(15 * 60);

/// Clé fal.ai : `FAL_KEY`, sinon celle de PANDORA.
pub fn fal_key() -> Option<String> {
    if let Ok(k) = std::env::var("FAL_KEY")
        && !k.trim().is_empty()
    {
        return Some(k.trim().to_string());
    }
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("PANDORA").join("data").join("config.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    v["api_key"].as_str().map(str::trim).filter(|k| !k.is_empty()).map(str::to_string)
}

/// Durées proposées (secondes) et formats.
pub const DURATIONS: [u32; 4] = [4, 5, 8, 10];
pub const ASPECTS: [&str; 3] = ["16:9", "9:16", "1:1"];

/// Coût estimé d'une génération (« ≈ 1,50 $ »).
pub fn estimate(seconds: u32) -> String {
    format!("≈ {:.2} $", PRICE_PER_SECOND * seconds as f64).replace('.', ",")
}

/// Corps de la demande : une boucle visuelle pour le live, sans son.
pub fn request_body(prompt: &str, seconds: u32, aspect: &str) -> Value {
    let seconds = if DURATIONS.contains(&seconds) { seconds } else { 5 };
    let aspect = if ASPECTS.contains(&aspect) { aspect } else { "16:9" };
    json!({
        "prompt": format!("{}. Seamless loop: the last frame matches the first frame, continuous motion, no cuts, no text.", prompt.trim()),
        "resolution": "720p",
        "duration": seconds.to_string(),
        "aspect_ratio": aspect,
        "generate_audio": false,
    })
}

/// Nom de fichier tiré de la demande (« neon-tunnel-pulsing.mp4 »).
pub fn file_name(prompt: &str) -> String {
    let words: Vec<String> = prompt
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(5)
        .map(|w| w.to_lowercase())
        .collect();
    let base = if words.is_empty() { "loop".to_string() } else { words.join("-") };
    format!("{base}.mp4")
}

fn free_path(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let stem = name.trim_end_matches(".mp4");
    (2..).map(|n| dir.join(format!("{stem}-{n}.mp4"))).find(|p| !p.exists()).unwrap_or(p)
}

/// Génère et télécharge la vidéo (bloquant : fil de travail). `progress` reçoit l'état.
pub fn generate(key: &str, body: &Value, out: &Path, cancel: &Cancel, progress: &mut dyn FnMut(String)) -> Result<PathBuf, String> {
    let auth = format!("Key {key}");
    let submit = Request::post_json(&format!("https://queue.fal.run/{ENDPOINT}"), body).header("Authorization", &auth).timeout(Duration::from_secs(60)).send(Some(cancel)).map_err(|e| e.to_string())?;
    let status = submit.status;
    let (text, v) = submit.text_and_json().map_err(|e| e.to_string())?;
    if !(200..300).contains(&status) {
        return Err(format!("fal.ai a refusé la demande ({status}) : {}", text.chars().take(300).collect::<String>()));
    }
    let status_url = v["status_url"].as_str().ok_or("réponse de fal.ai sans suivi")?.to_string();
    let response_url = v["response_url"].as_str().ok_or("réponse de fal.ai sans résultat")?.to_string();
    let start = Instant::now();
    loop {
        cancel.sleep(Duration::from_secs(3)).map_err(|_| "Arrêté.".to_string())?;
        if start.elapsed() > MAX_WAIT {
            return Err("fal.ai n'a pas fini en 15 minutes".into());
        }
        let r = Request::get(&status_url).header("Authorization", &auth).timeout(Duration::from_secs(30)).send(Some(cancel)).map_err(|e| e.to_string())?;
        let (_, s) = r.text_and_json().map_err(|e| e.to_string())?;
        match s["status"].as_str().unwrap_or("") {
            "COMPLETED" => break,
            "IN_QUEUE" => progress(format!("En file d'attente chez fal.ai… ({} s)", start.elapsed().as_secs())),
            other => progress(format!("Génération en cours… ({} s{})", start.elapsed().as_secs(), if other.is_empty() || other == "IN_PROGRESS" { String::new() } else { format!(", {other}") })),
        }
    }
    let r = Request::get(&response_url).header("Authorization", &auth).timeout(Duration::from_secs(60)).send(Some(cancel)).map_err(|e| e.to_string())?;
    let (text, res) = r.text_and_json().map_err(|e| e.to_string())?;
    let url = res["video"]["url"].as_str().ok_or_else(|| format!("résultat sans vidéo : {}", text.chars().take(300).collect::<String>()))?.to_string();
    progress("Téléchargement de la vidéo…".into());
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let prompt = body["prompt"].as_str().unwrap_or("loop").split(". Seamless").next().unwrap_or("loop");
    let path = free_path(out, &file_name(prompt));
    let resp = Request::get(&url).follow_redirects().timeout(Duration::from_secs(120)).send(Some(cancel)).map_err(|e| e.to_string())?;
    let mut f = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    resp.copy_to(&mut f, |_| {}).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Dossier des loops : à côté du show (« Loops IA »), sinon dans les projets.
fn out_dir() -> PathBuf {
    crate::show_view::current_path().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(crate::projects::projects_dir).join("Loops IA")
}

thread_local! {
    static CANCEL: std::cell::RefCell<Option<Cancel>> = const { std::cell::RefCell::new(None) };
}

/// Ouvre la fenêtre (coût, clé trouvée ou non).
pub fn open(app: &AppWindow) {
    app.set_loop_has_key(fal_key().is_some());
    app.set_loop_status("".into());
    app.set_loop_open(true);
}

/// Coût affiché pour la durée choisie.
pub fn estimate_for(app: &AppWindow, seconds: i32) {
    app.set_loop_estimate(estimate(seconds.max(1) as u32).into());
}

/// « Générer (payant) » : lancé sur un fil de travail ; la vidéo rejoint les médias du show.
pub fn start(app: &AppWindow, link: &EngineLink, prompt: &str, seconds: i32, aspect: &str) {
    let Some(key) = fal_key() else {
        app.set_loop_status("Aucune clé fal.ai : règle-la dans PANDORA (Paramètres), ou dans la variable FAL_KEY.".into());
        return;
    };
    if prompt.trim().is_empty() {
        app.set_loop_status("Décris la loop à générer.".into());
        return;
    }
    let body = request_body(prompt, seconds.max(1) as u32, aspect);
    let out = out_dir();
    let cancel = Cancel::new();
    CANCEL.with(|c| *c.borrow_mut() = Some(cancel.clone()));
    app.set_loop_busy(true);
    app.set_loop_status("Envoi de la demande à fal.ai…".into());
    let weak = app.as_weak();
    let link = link.clone();
    std::thread::spawn(move || {
        let w = weak.clone();
        let mut progress = move |text: String| {
            let w = w.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(a) = w.upgrade() {
                    a.set_loop_status(text.into());
                }
            });
        };
        let r = generate(&key, &body, &out, &cancel, &mut progress);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(a) = weak.upgrade() else { return };
            a.set_loop_busy(false);
            match r {
                Ok(path) => {
                    let p = path.to_string_lossy().into_owned();
                    crate::media_view::add_file(&a, &link, &p);
                    a.set_loop_status(format!("Loop ajoutée aux médias : {}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).into());
                }
                Err(e) => a.set_loop_status(format!("⚠ {e}").into()),
            }
        });
    });
}

/// Arrête l'attente (la génération déjà partie chez fal.ai reste due).
pub fn cancel() {
    CANCEL.with(|c| {
        if let Some(c) = c.borrow().as_ref() {
            c.cancel();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_and_names() {
        let b = request_body("Tunnel néon qui pulse", 8, "9:16");
        assert_eq!(b["duration"], "8");
        assert_eq!(b["aspect_ratio"], "9:16");
        assert_eq!(b["generate_audio"], false);
        assert!(b["prompt"].as_str().is_some_and(|p| p.starts_with("Tunnel néon qui pulse. Seamless loop")));
        let b = request_body("x", 7, "4:3");
        assert_eq!((b["duration"].as_str(), b["aspect_ratio"].as_str()), (Some("5"), Some("16:9")), "valeurs hors liste ramenées");
        assert_eq!(file_name("Tunnel néon qui pulse, vite !"), "tunnel-néon-qui-pulse-vite.mp4");
        assert_eq!(file_name("!!!"), "loop.mp4");
        assert_eq!(estimate(5), "≈ 1,50 $");
    }
}
