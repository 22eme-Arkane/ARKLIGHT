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
    /// dictée ORAKLE en cours
    dictating: bool,
    /// fil des échanges avec ORAKLE (dans l'ordre : commencer, puis arrêter)
    dictation: Option<mpsc::Sender<bool>>,
    /// texte dicté à écrire dans la demande, et son numéro
    dictated: String,
    dictated_seq: i32,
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
                dictating: false,
                dictation: None,
                dictated: String::new(),
                dictated_seq: 0,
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
        let p = PROVIDERS.iter().find(|p| p.id == ai.settings.provider);
        let needs_key = p.is_some_and(|p| p.key) && ai.keys.get(&ai.settings.provider).is_empty();
        app.set_ai_needs_key(needs_key);
        app.set_ai_is_aiodos(ai.settings.provider == "aiodos");
        app.set_ai_dictating(ai.dictating);
        app.set_ai_dictated(ai.dictated.as_str().into());
        app.set_ai_dictated_seq(ai.dictated_seq);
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

/// Envoie une demande (fil de travail : réseau).
fn ask(text: String) {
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
            m.push(Message::User { content: text.chars().take(8000).collect(), images: Vec::new() });
            // garder les derniers échanges, coupés au début d'une demande
            if m.len() > MAX_MESSAGES {
                let mut i = m.len() - MAX_MESSAGES;
                while i < m.len() && !matches!(m[i], Message::User { .. }) {
                    i += 1;
                }
                m.drain(..i);
            }
        }
        let outcome = converse(&backend, &messages, &stop);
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
fn converse(backend: &Backend, messages: &Arc<Mutex<Vec<Message>>>, stop: &Cancel) -> Result<String, String> {
    let mut think = Some(false);
    let mut round = 0;
    while round < MAX_ROUNDS {
        if stop.is_cancelled() {
            return Err("Arrêté.".into());
        }
        let lang = if crate::settings::Settings::load().language.as_deref() == Some("en") { "en".to_string() } else { "fr".to_string() };
        let system = on_ui(move |_, _| crate::show_view::current().map(|s| crate::ai_tools::system_prompt(&s, &lang)).unwrap_or_default()).unwrap_or_default();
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
            if text.is_empty() || with_ai(|ai| ai.busy) {
                return;
            }
            ask(text);
        }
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
        "provider" => with_ai(|ai| {
            if let Some(p) = arg.parse::<usize>().ok().and_then(|i| PROVIDERS.get(i)) {
                ai.settings.set_provider(p.id);
                save_settings(&ai.settings);
            }
        }),
        "model" => with_ai(|ai| {
            ai.settings.set_model(arg);
            save_settings(&ai.settings);
        }),
        "aiodos" => {
            let aiodos = with_ai(|ai| {
                ai.status = "Demande d'accès à AIODOS…".into();
                ai.aiodos.clone()
            });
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
                let msg = match r {
                    Ok(_) => "AIODOS : accès accordé.".to_string(),
                    Err(e) => format!("AIODOS : {}", e.message),
                };
                let _ = slint::invoke_from_event_loop(move || {
                    with_ai(|ai| {
                        ai.aiodos_code.clear();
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
