//! Assistant IA (panneau « Assistant », pages Timeline et Live) : comprend une demande en langage
//! naturel et programme le show avec ses outils (`ai_tools`), comme l'assistant d'ARKLIGHT
//! (`arklight-ai`, même boucle : le modèle répond, appelle des outils, lit leurs résultats, jusqu'à
//! sa réponse finale).
//!
//! - Fournisseurs d'`arklight-ai` : AIODOS et Ollama (sur le PC, gratuits) d'abord ; les clés API
//!   déjà rangées dans ARKLIGHT (`%APPDATA%\ARKLIGHT-Rust\ai-keys.json`) sont lues, jamais
//!   écrites, et servent seulement si l'utilisateur choisit ce fournisseur (décision du 02/12/2026).
//! - AIODOS : accès demandé au nom d'ArkLight (code à 6 chiffres à confirmer dans AIODOS), rangé
//!   dans les réglages d'ArkLight.
//! - La conversation tourne sur un fil de travail (réseau) ; chaque outil s'exécute sur le fil de
//!   l'interface (une étape d'annulation par outil), le fil de travail attend son résultat.
//! - Jamais en show : rien ne part tant qu'on n'a pas envoyé une demande.

use crate::engine_link::EngineLink;
use crate::{AiLine, AppWindow};
use arklight_ai::{AiSettings, Aiodos, AiodosOptions, Backend, Cancel, ChatOptions, KeyStore, Message, PROVIDERS};
use serde_json::Value;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

/// Tours de conversation au plus pour une demande.
const MAX_ROUNDS: usize = 16;
/// Échanges gardés dans la conversation.
const MAX_MESSAGES: usize = 60;
/// Longueur d'un résultat d'outil relu par le modèle.
const MAX_RESULT: usize = 6000;
/// Photo envoyée au modèle, et image de fond du plan (plus grand côté, pixels), comme ARKLIGHT.
const PHOTO_MAX: u32 = 1600;
const UNDERLAY_MAX: u32 = 4096;

/// Photo d'un plan de feu dessiné, jointe à la prochaine demande.
struct Photo {
    name: String,
    data_url: String,
    aspect: f64,
    full: crate::picture::Picture,
}

struct Ai {
    settings: AiSettings,
    /// clés API d'ARKLIGHT (lecture seule)
    keys: Arc<KeyStore>,
    aiodos: Arc<Aiodos>,
    messages: Arc<Mutex<Vec<Message>>>,
    stop: Cancel,
    busy: bool,
    /// conversation affichée : (rôle, texte) ; rôles : user, assistant, tool, note, error
    log: Vec<(String, String)>,
    status: String,
    aiodos_code: String,
    /// état de l'accès à AIODOS : « ready » (connecté), « connecting » (demande en cours),
    /// sinon à connecter (vide : pas encore lu)
    aiodos_state: String,
    /// dictée ORAKLE en cours
    dictating: bool,
    /// fil des échanges avec ORAKLE (dans l'ordre : commencer, puis arrêter)
    dictation: Option<mpsc::Sender<bool>>,
    /// texte dicté à écrire dans la demande, et son numéro
    dictated: String,
    dictated_seq: i32,
    /// photo jointe (plan dessiné), proportions de celle de la demande en cours (outils de la scène)
    photo: Option<Photo>,
    image_aspect: Option<f64>,
    /// image de fond posée avec la photo : à caler sur le dessin reconstruit (place_from_drawing)
    underlay: Option<String>,
}

thread_local! {
    static AI: RefCell<Option<Ai>> = const { RefCell::new(None) };
    /// interface et lien moteur, pour les outils exécutés sur le fil de l'interface
    static UI: RefCell<Option<(slint::Weak<AppWindow>, EngineLink)>> = const { RefCell::new(None) };
}

/// Coffre des clés d'ARKLIGHT (lu seulement).
fn arklight_keys() -> PathBuf {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("ARKLIGHT-Rust").join("ai-keys.json")).unwrap_or_else(|| PathBuf::from("ai-keys.json"))
}

fn own_dir() -> Option<PathBuf> {
    crate::settings::dir()
}

fn load_settings() -> AiSettings {
    own_dir().and_then(|d| std::fs::read_to_string(d.join("assistant.json")).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save_settings(s: &AiSettings) {
    if let Some(d) = own_dir() {
        let _ = std::fs::create_dir_all(&d);
        if let Ok(t) = serde_json::to_string_pretty(s) {
            let _ = std::fs::write(d.join("assistant.json"), t);
        }
    }
}

fn with_ai<R>(f: impl FnOnce(&mut Ai) -> R) -> R {
    AI.with(|a| {
        let mut a = a.borrow_mut();
        let ai = a.get_or_insert_with(|| {
            let keys = Arc::new(KeyStore::open(arklight_keys()));
            // l'accès AIODOS d'ArkLight est rangé chez ArkLight, pas dans le coffre d'ARKLIGHT
            let own = Arc::new(KeyStore::open(own_dir().unwrap_or_default().join("ai-keys.json")));
            let opts = AiodosOptions { app: "ArkLight".into(), app_id: "arkane.arklight-live".into(), ..AiodosOptions::arklight(env!("CARGO_PKG_VERSION")) };
            Ai {
                settings: load_settings(),
                keys,
                aiodos: Arc::new(Aiodos::new(opts, own)),
                messages: Arc::new(Mutex::new(Vec::new())),
                stop: Cancel::new(),
                busy: false,
                log: Vec::new(),
                status: String::new(),
                aiodos_code: String::new(),
                aiodos_state: String::new(),
                dictating: false,
                dictation: None,
                dictated: String::new(),
                dictated_seq: 0,
                photo: None,
                image_aspect: None,
                underlay: None,
            }
        });
        f(ai)
    })
}

/// À l'ouverture de l'interface.
pub fn init(app: &AppWindow, link: &EngineLink) {
    UI.with(|u| *u.borrow_mut() = Some((app.as_weak(), link.clone())));
    let labels: Vec<SharedString> = PROVIDERS.iter().map(|p| SharedString::from(p.label)).collect();
    app.set_ai_providers(ModelRc::new(VecModel::from(labels)));
    show(app);
    check_aiodos();
}

/// Lit l'état de l'accès à AIODOS dans un fil à part (AIODOS peut tarder à répondre) et met à
/// jour le bouton « Connecter AIODOS ».
fn check_aiodos() {
    let Some(aiodos) = with_ai(|ai| (ai.settings.provider == "aiodos" && ai.aiodos_state != "connecting").then(|| ai.aiodos.clone())) else { return };
    std::thread::spawn(move || {
        let state = aiodos.status().state;
        let _ = slint::invoke_from_event_loop(move || {
            with_ai(|ai| {
                if ai.aiodos_state != "connecting" {
                    ai.aiodos_state = if state == "pending" { "connecting".into() } else { state };
                }
            });
            redraw();
        });
    });
}

/// Redessine le panneau depuis un fil de travail.
fn redraw() {
    UI.with(|u| {
        if let Some(a) = u.borrow().as_ref().and_then(|(w, _)| w.upgrade()) {
            show(&a);
        }
    });
}

/// Affiche la conversation et l'état.
pub fn show(app: &AppWindow) {
    with_ai(|ai| {
        let lines: Vec<AiLine> = ai.log.iter().map(|(role, text)| AiLine { role: role.as_str().into(), text: text.as_str().into() }).collect();
        app.set_ai_lines(ModelRc::new(VecModel::from(lines)));
        app.set_ai_busy(ai.busy);
        app.set_ai_status(ai.status.as_str().into());
        app.set_ai_provider(PROVIDERS.iter().position(|p| p.id == ai.settings.provider).unwrap_or(0) as i32);
        app.set_ai_model(ai.settings.model.as_str().into());
        app.set_ai_code(ai.aiodos_code.as_str().into());
        app.set_ai_aiodos_state(ai.aiodos_state.as_str().into());
        let p = PROVIDERS.iter().find(|p| p.id == ai.settings.provider);
        let needs_key = p.is_some_and(|p| p.key) && ai.keys.get(&ai.settings.provider).is_empty();
        app.set_ai_needs_key(needs_key);
        app.set_ai_is_aiodos(ai.settings.provider == "aiodos");
        app.set_ai_dictating(ai.dictating);
        app.set_ai_dictated(ai.dictated.as_str().into());
        app.set_ai_dictated_seq(ai.dictated_seq);
        app.set_ai_photo(ai.photo.as_ref().map(|p| p.name.as_str()).unwrap_or("").into());
    });
}

/// Exécute `f` sur le fil de l'interface et attend son résultat (fil de travail).
fn on_ui<R: Send + 'static>(f: impl FnOnce(&AppWindow, &EngineLink) -> R + Send + 'static) -> Option<R> {
    let (tx, rx) = mpsc::channel();
    slint::invoke_from_event_loop(move || {
        let r = UI.with(|u| u.borrow().as_ref().and_then(|(w, l)| w.upgrade().map(|a| f(&a, l))));
        if let Some(r) = r {
            let _ = tx.send(r);
        }
    })
    .ok()?;
    rx.recv_timeout(Duration::from_secs(30)).ok()
}

/// Ajoute une ligne à la conversation affichée (depuis le fil de travail).
fn post(role: &'static str, text: String) {
    let _ = slint::invoke_from_event_loop(move || {
        with_ai(|ai| ai.log.push((role.to_string(), text)));
        UI.with(|u| {
            if let Some(a) = u.borrow().as_ref().and_then(|(w, _)| w.upgrade()) {
                show(&a);
            }
        });
    });
}

fn set_status(text: String, busy: Option<bool>) {
    let _ = slint::invoke_from_event_loop(move || {
        with_ai(|ai| {
            ai.status = text;
            if let Some(b) = busy {
                ai.busy = b;
            }
        });
        UI.with(|u| {
            if let Some(a) = u.borrow().as_ref().and_then(|(w, _)| w.upgrade()) {
                show(&a);
            }
        });
    });
}

/// Résultat d'outil pour le modèle (JSON coupé s'il est trop long).
fn for_model(result: &Value) -> String {
    let json = result.to_string();
    if json.chars().count() > MAX_RESULT { format!("{}…", json.chars().take(MAX_RESULT).collect::<String>()) } else { json }
}

/// Résumé d'un résultat d'outil pour la conversation affichée.
fn tool_line(name: &str, result: &Value) -> (bool, String) {
    match (result.get("error").and_then(Value::as_str), result.get("summary").and_then(Value::as_str)) {
        (Some(e), _) => (false, format!("{name} : {e}")),
        (None, Some(s)) => (true, s.to_string()),
        _ => (true, format!("{name} : lu")),
    }
}

/// Proportions (largeur / hauteur) de la photo de la demande en cours, pour `place_from_drawing`.
pub fn image_aspect() -> Option<f64> {
    with_ai(|ai| ai.image_aspect)
}

/// Le dessin a été reconstruit : l'image de fond posée avec la photo est calée dessus (même largeur
/// réelle, même origine : le premier personnage dessiné, sinon le centre de l'image).
pub fn align_underlay(app: &AppWindow, link: &EngineLink, args: &Value) {
    let Some(path) = with_ai(|ai| ai.underlay.take()) else { return };
    let aspect = image_aspect().filter(|a| a.is_finite() && *a > 0.0).unwrap_or(4.0 / 3.0);
    let w = args.get("width_m").and_then(Value::as_f64).unwrap_or(10.0).clamp(2.0, 80.0);
    let person = args.get("items").and_then(Value::as_array).and_then(|l| l.iter().find(|it| it.get("kind").and_then(Value::as_str) == Some("person")));
    let at = |k: &str| person.and_then(|p| p.get(k)).and_then(Value::as_f64).unwrap_or(0.5).clamp(-0.25, 1.25);
    let (ox, oy) = (at("x"), at("y"));
    crate::show_view::edit_pub(app, link, |show| {
        if let Some(u) = show.underlay.as_mut().filter(|u| u.path == path) {
            u.width = w;
            u.x = (0.5 - ox) * w;
            u.z = (0.5 - oy) * w / aspect;
            u.rotation = 0.0;
        }
    });
}

/// Pose la photo en image de fond du plan (fichier à côté du show, « Plans dessinés »).
fn photo_underlay(app: &AppWindow, link: &EngineLink, photo: &Photo) -> Result<String, String> {
    let dir = crate::show_view::current_path().and_then(|p| p.parent().map(|d| d.join("Plans dessinés"))).unwrap_or_else(|| std::env::temp_dir().join("ArkLight").join("Plans dessinés"));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stem = std::path::Path::new(&photo.name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "plan".into());
    let mut file = dir.join(format!("{stem}.{}", photo.full.ext()));
    let mut n = 2;
    while file.exists() {
        file = dir.join(format!("{stem} {n}.{}", photo.full.ext()));
        n += 1;
    }
    std::fs::write(&file, &photo.full.bytes).map_err(|e| e.to_string())?;
    let path = file.to_string_lossy().into_owned();
    let p = path.clone();
    crate::show_view::edit_pub(app, link, move |show| {
        show.underlay = Some(arklight_live_protocol::show::Underlay { path: p, x: 0.0, z: 0.0, width: 10.0, rotation: 0.0, opacity: 0.6, floor3d: false });
    });
    Ok(path)
}

/// Envoie une demande (fil de travail : réseau).
fn ask(app: &AppWindow, text: String) {
    let photo = with_ai(|ai| ai.photo.take());
    let mut text = text;
    let mut images = Vec::new();
    if let Some(photo) = &photo {
        if text.trim().is_empty() {
            text = crate::lang::tr(
                "Voici la photo d’un plan de feu dessiné à la main : reconstruis-le dans le plan ouvert du simulateur (projecteurs, grip, décor, personnages, caméra).",
                "Here is a photo of a hand-drawn lighting plot: rebuild it in the open shot of the simulator (fixtures, grip, set, people, camera).",
            )
            .to_owned();
        }
        images.push(photo.data_url.clone());
        let link = UI.with(|u| u.borrow().as_ref().map(|(_, l)| l.clone()));
        let underlay = link.and_then(|l| match photo_underlay(app, &l, photo) {
            Ok(p) => Some(p),
            Err(e) => {
                with_ai(|ai| ai.log.push(("error".into(), format!("image de fond : {e}"))));
                None
            }
        });
        with_ai(|ai| {
            ai.log.push(("note".into(), format!("{} {}", crate::lang::tr("Photo jointe :", "Photo attached:"), photo.name)));
            ai.image_aspect = Some(photo.aspect);
            ai.underlay = underlay;
        });
    }
    let has_photo = photo.is_some();
    let (settings, keys, aiodos, messages, stop) = with_ai(|ai| {
        ai.busy = true;
        ai.status = "Réflexion…".into();
        ai.log.push(("user".into(), text.clone()));
        ai.stop.reset();
        (ai.settings.clone(), ai.keys.clone(), ai.aiodos.clone(), ai.messages.clone(), ai.stop.clone())
    });
    std::thread::spawn(move || {
        let mut settings = settings;
        // modèle laissé vide : celui que conseille AIODOS, sinon le premier du fournisseur
        if settings.model.trim().is_empty() {
            let picked = if settings.provider == "aiodos" {
                aiodos.pick_model().map_err(|e| e.message)
            } else {
                Backend::new(settings.clone(), keys.clone(), Some(aiodos.clone())).list_models(None).map_err(|e| e.message).and_then(|l| l.first().map(|m| m.id.clone()).ok_or_else(|| "aucun modèle chez ce fournisseur".to_string()))
            };
            match picked {
                Ok(m) => settings.model = m,
                Err(e) => {
                    post("error", e);
                    set_status(String::new(), Some(false));
                    return;
                }
            }
        }
        let backend = Backend::new(settings, keys, Some(aiodos));
        {
            let mut m = messages.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            m.push(Message::User { content: text.chars().take(8000).collect(), images });
            // garder les derniers échanges, coupés au début d'une demande
            if m.len() > MAX_MESSAGES {
                let mut i = m.len() - MAX_MESSAGES;
                while i < m.len() && !matches!(m[i], Message::User { .. }) {
                    i += 1;
                }
                m.drain(..i);
            }
        }
        let outcome = converse(&backend, &messages, &stop, has_photo);
        let _ = slint::invoke_from_event_loop(|| {
            with_ai(|ai| {
                ai.image_aspect = None;
                ai.underlay = None;
            })
        });
        match outcome {
            Ok(reply) => {
                post("assistant", reply);
                set_status(String::new(), Some(false));
            }
            Err(e) => {
                // la demande sans réponse est retirée, pour ne pas embrouiller la suite
                let mut m = messages.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                while m.last().is_some_and(|x| !matches!(x, Message::User { .. })) {
                    m.pop();
                }
                m.pop();
                drop(m);
                post("error", e);
                set_status(String::new(), Some(false));
            }
        }
    });
}

/// La boucle : le modèle répond ou appelle des outils, jusqu'à sa réponse finale.
fn converse(backend: &Backend, messages: &Arc<Mutex<Vec<Message>>>, stop: &Cancel, photo: bool) -> Result<String, String> {
    let mut think = Some(false);
    let mut round = 0;
    while round < MAX_ROUNDS {
        if stop.is_cancelled() {
            return Err("Arrêté.".into());
        }
        let lang = if crate::settings::Settings::load().language.as_deref() == Some("en") { "en".to_string() } else { "fr".to_string() };
        // scène du simulateur détaillée (consignes et catalogue d'ARKLIGHT) sur la page Simulateur
        // ou avec une photo de plan dessiné
        let system = on_ui(move |app, _| {
            let stage = photo || app.get_current_page() == "simulator";
            crate::show_view::current().map(|s| crate::ai_tools::system_prompt(&s, &lang, stage)).unwrap_or_default()
        })
        .unwrap_or_default();
        let snapshot = messages.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let res = {
            let mut on_loading = || set_status("Chargement du modèle…".into(), None);
            let mut o = ChatOptions { system: &system, messages: &snapshot, tools: crate::ai_tools::defs(), think, cancel: Some(stop), on_loading: &mut on_loading };
            backend.chat(&mut o)
        };
        let res = match res {
            Ok(r) => r,
            // modèle sans mode « réflexion » : on réessaie sans le préciser
            Err(e) if think == Some(false) && e.message.to_lowercase().contains("think") => {
                think = None;
                continue;
            }
            Err(e) => return Err(e.message),
        };
        messages.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(Message::Assistant { content: res.text.clone(), tool_calls: res.tool_calls.clone() });
        if res.tool_calls.is_empty() {
            let text = res.text.trim();
            let by = res.by.map(|b| format!(" — {}", b.model)).unwrap_or_default();
            return Ok(if text.is_empty() { "…".into() } else { format!("{text}{by}") });
        }
        if !res.text.trim().is_empty() {
            post("note", res.text.trim().to_string());
        }
        for call in res.tool_calls {
            if stop.is_cancelled() {
                return Err("Arrêté.".into());
            }
            set_status(format!("Outil : {}…", call.name), None);
            let (name, args) = (call.name.clone(), call.args.clone());
            let result = on_ui(move |app, link| crate::ai_tools::run(app, link, &name, &args)).unwrap_or_else(|| serde_json::json!({ "error": "interface indisponible" }));
            let (_ok, line) = tool_line(&call.name, &result);
            post("tool", line);
            messages.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(Message::Tool { tool_call_id: call.id.clone(), name: call.name.clone(), content: for_model(&result) });
        }
        round += 1;
    }
    Ok("J'ai enchaîné beaucoup d'étapes sans terminer : dis-moi si je continue.".into())
}

/// Nom donné à ORAKLE.
const APP_NAME: &str = "ArkLight";

/// Dictée ORAKLE : `true` commence, `false` arrête et rend le texte (fil à part, dans l'ordre).
fn dictation(start: bool) {
    let tx = with_ai(|ai| {
        ai.dictation
            .get_or_insert_with(|| {
                let (tx, rx) = mpsc::channel::<bool>();
                std::thread::spawn(move || {
                    for start in rx {
                        if start {
                            if let Err(e) = arkane_common::orakle::start(APP_NAME) {
                                let _ = slint::invoke_from_event_loop(move || {
                                    with_ai(|ai| ai.dictating = false);
                                    post("error", e);
                                    set_status(String::new(), None);
                                });
                            }
                        } else {
                            let r = arkane_common::orakle::stop(APP_NAME);
                            let _ = slint::invoke_from_event_loop(move || {
                                match r {
                                    Ok(text) if !text.is_empty() => with_ai(|ai| {
                                        ai.dictated = text;
                                        ai.dictated_seq += 1;
                                        ai.status.clear();
                                    }),
                                    Ok(_) => with_ai(|ai| ai.status = "ORAKLE n'a rien entendu.".into()),
                                    Err(e) => {
                                        with_ai(|ai| ai.status.clear());
                                        post("error", e);
                                    }
                                }
                                UI.with(|u| {
                                    if let Some(a) = u.borrow().as_ref().and_then(|(w, _)| w.upgrade()) {
                                        show(&a);
                                    }
                                });
                            });
                        }
                    }
                });
                tx
            })
            .clone()
    });
    let _ = tx.send(start);
}

/// Gestes du panneau : « send » (texte), « stop », « new » (nouvelle conversation),
/// « dictate » (ORAKLE : commencer / terminer),
/// « provider » (rang), « model » (nom), « aiodos » (demander l'accès).
pub fn action(app: &AppWindow, what: &str, arg: &str) {
    match what {
        "send" => {
            let text = arg.trim().to_string();
            if (text.is_empty() && with_ai(|ai| ai.photo.is_none())) || with_ai(|ai| ai.busy) {
                return;
            }
            ask(app, text);
        }
        "photo" => {
            let Some(path) = crate::picture::pick() else { return };
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            with_ai(|ai| ai.status = crate::lang::tr("Lecture de la photo…", "Reading the photo…").into());
            // une grande photo HEIC prend quelques secondes : sur un fil de travail
            std::thread::spawn(move || {
                let r = crate::picture::load(&path, UNDERLAY_MAX).and_then(|full| Ok((crate::picture::shrink(&full, PHOTO_MAX)?, full)));
                let _ = slint::invoke_from_event_loop(move || {
                    with_ai(|ai| {
                        ai.status.clear();
                        match r {
                            Ok((small, full)) => {
                                let aspect = small.width as f64 / small.height.max(1) as f64;
                                ai.photo = Some(Photo { name, data_url: arklight_plot::data_url(small.mime, &small.bytes), aspect, full });
                                ai.status = crate::lang::tr("Photo prête : « Envoyer » pour que l’assistant la lise", "Photo ready: “Send” to have the assistant read it").into();
                            }
                            Err(e) => ai.log.push(("error".into(), format!("{name} : {e}"))),
                        }
                    });
                    UI.with(|u| {
                        if let Some(a) = u.borrow().as_ref().and_then(|(w, _)| w.upgrade()) {
                            show(&a);
                        }
                    });
                });
            });
        }
        "unphoto" => with_ai(|ai| {
            ai.photo = None;
            ai.status.clear();
        }),
        "stop" => with_ai(|ai| ai.stop.cancel()),
        "dictate" => {
            let start = with_ai(|ai| {
                ai.dictating = !ai.dictating;
                ai.status = if ai.dictating { "ORAKLE écoute… parle, puis « Terminer ».".into() } else { "Transcription par ORAKLE…".into() };
                ai.dictating
            });
            dictation(start);
        }
        "new" => with_ai(|ai| {
            if !ai.busy {
                ai.log.clear();
                ai.messages.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
            }
        }),
        "provider" => {
            with_ai(|ai| {
                if let Some(p) = arg.parse::<usize>().ok().and_then(|i| PROVIDERS.get(i)) {
                    ai.settings.set_provider(p.id);
                    save_settings(&ai.settings);
                }
            });
            check_aiodos();
        }
        "aiodos_disconnect" => {
            let aiodos = with_ai(|ai| {
                ai.aiodos_state = "connecting".into();
                ai.status = "Retrait de l'accès à AIODOS…".into();
                ai.aiodos.clone()
            });
            std::thread::spawn(move || {
                let msg = match aiodos.disconnect() {
                    Ok(_) => "AIODOS : accès retiré.".to_string(),
                    Err(e) => format!("AIODOS : {}", e.message),
                };
                let _ = slint::invoke_from_event_loop(move || {
                    with_ai(|ai| {
                        ai.aiodos_state.clear();
                        ai.status = msg;
                    });
                    redraw();
                    check_aiodos();
                });
            });
        }
        "model" => with_ai(|ai| {
            ai.settings.set_model(arg);
            save_settings(&ai.settings);
        }),
        "aiodos" => {
            // une seule demande à la fois (le bouton est grisé pendant qu'elle attend)
            let Some(aiodos) = with_ai(|ai| {
                (ai.aiodos_state != "connecting" && ai.aiodos_state != "ready").then(|| {
                    ai.aiodos_state = "connecting".into();
                    ai.status = "Demande d'accès à AIODOS…".into();
                    ai.aiodos.clone()
                })
            }) else {
                return;
            };
            std::thread::spawn(move || {
                let r = aiodos.connect(&mut |code| {
                    let code = code.to_string();
                    let _ = slint::invoke_from_event_loop(move || {
                        with_ai(|ai| {
                            ai.aiodos_code = code.clone();
                            ai.status = format!("Confirme le code {code} dans AIODOS");
                        });
                        UI.with(|u| {
                            if let Some(a) = u.borrow().as_ref().and_then(|(w, _)| w.upgrade()) {
                                show(&a);
                            }
                        });
                    });
                });
                let ok = r.is_ok();
                let msg = match r {
                    Ok(_) => "AIODOS : accès accordé.".to_string(),
                    Err(e) => format!("AIODOS : {}", e.message),
                };
                let _ = slint::invoke_from_event_loop(move || {
                    with_ai(|ai| {
                        ai.aiodos_code.clear();
                        ai.aiodos_state = if ok { "ready".into() } else { String::new() };
                        ai.status = msg;
                    });
                    UI.with(|u| {
                        if let Some(a) = u.borrow().as_ref().and_then(|(w, _)| w.upgrade()) {
                            show(&a);
                        }
                    });
                });
            });
        }
        _ => {}
    }
    show(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_lines_and_results() {
        assert_eq!(tool_line("add_cue", &serde_json::json!({ "summary": "cue c3 posé" })), (true, "cue c3 posé".to_string()));
        assert_eq!(tool_line("add_cue", &serde_json::json!({ "error": "couleur inconnue" })), (false, "add_cue : couleur inconnue".to_string()));
        let long = for_model(&serde_json::json!({ "a": "é".repeat(10000) }));
        assert!(long.ends_with('…') && long.chars().count() == MAX_RESULT + 1);
    }

    /// Le coffre de clés d'ARKLIGHT est cherché à sa place, sans y écrire.
    #[test]
    fn arklight_key_store_path() {
        let p = arklight_keys();
        assert!(p.ends_with("ARKLIGHT-Rust\\ai-keys.json") || p.ends_with("ARKLIGHT-Rust/ai-keys.json") || p.ends_with("ai-keys.json"));
    }
}
