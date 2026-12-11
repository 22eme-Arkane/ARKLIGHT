//! Outils de l'assistant IA sur le show d'ArkLight : lire le show, poser et modifier des cues,
//! régler le tempo, poser des marqueurs, créer des scènes et des cases Live, patcher, grouper,
//! passer par la ligne de commande lumière. Chaque outil qui modifie le show est une étape
//! d'annulation (`show_view::edit_pub`) envoyée au moteur, comme une modification à la main.
//!
//! Les mesures sont comptées à partir de 1 (mesure 1 = temps 0), comme sur la règle de la timeline.

use crate::engine_link::EngineLink;
use crate::show_view;
use crate::AppWindow;
use arklight_live_protocol::show::{ClipContent, CueEffect, FixtureGroup, LightCue, LiveSlot, Marker, Scene, Show, TrackKind};
use serde_json::{Value, json};
use std::sync::OnceLock;

/// Définitions des outils ({ name, description, parameters }), pour le modèle.
pub fn defs() -> &'static [Value] {
    static DEFS: OnceLock<Vec<Value>> = OnceLock::new();
    DEFS.get_or_init(|| {
        let cue_props = json!({
            "color": { "type": "string", "description": "couleur : nom (rouge, bleu, ambre, blanc…) ou #rrggbb" },
            "intensity": { "type": "number", "description": "intensité en %, 0 à 100" },
            "effect": { "type": "string", "enum": ["static", "flash", "pulse", "strobe", "chase", "wave", "random", "timer"], "description": "effet : fixe, flash sur chaque temps, pulsation par mesure, stroboscope, chenillard, vague, aléatoire, minuterie (brouillard)" },
            "targets": { "type": "array", "items": { "type": "string" }, "description": "projecteurs visés : numéros du patch (« 3 »), noms de projecteurs ou de groupes ; vide : tous" },
            "name": { "type": "string" }
        });
        let with = |extra: Value| {
            let mut p = cue_props.as_object().cloned().unwrap_or_default();
            if let Value::Object(e) = extra {
                p.extend(e);
            }
            Value::Object(p)
        };
        vec![
            json!({ "name": "show_summary", "description": "Lit le show : tempo, pistes, cues lumière (piste, id, mesure, durée, couleur, effet), patch (numéro, nom, modèle, univers, adresse), groupes, scènes, marqueurs. À appeler avant de modifier.", "parameters": { "type": "object", "properties": {} } }),
            json!({ "name": "add_cue", "description": "Pose un cue lumière dans la timeline.", "parameters": { "type": "object", "properties": with(json!({
                "track": { "type": "string", "description": "piste lumière (« L1 ») ; absente : la première" },
                "bar": { "type": "number", "description": "mesure de départ (1 = début)" },
                "bars": { "type": "number", "description": "durée en mesures" }
            })), "required": ["bar", "bars", "color"] } }),
            json!({ "name": "edit_cue", "description": "Modifie un cue lumière de la timeline (seuls les champs donnés changent).", "parameters": { "type": "object", "properties": with(json!({
                "track": { "type": "string" },
                "id": { "type": "string" },
                "bar": { "type": "number" },
                "bars": { "type": "number" }
            })), "required": ["track", "id"] } }),
            json!({ "name": "delete_clip", "description": "Supprime un clip ou un cue de la timeline.", "parameters": { "type": "object", "properties": { "track": { "type": "string" }, "id": { "type": "string" } }, "required": ["track", "id"] } }),
            json!({ "name": "set_tempo", "description": "Règle le tempo du show (BPM).", "parameters": { "type": "object", "properties": { "bpm": { "type": "number" } }, "required": ["bpm"] } }),
            json!({ "name": "add_marker", "description": "Pose un marqueur (couplet, refrain, drop…) au début d'une mesure.", "parameters": { "type": "object", "properties": { "bar": { "type": "number" }, "name": { "type": "string" } }, "required": ["bar", "name"] } }),
            json!({ "name": "add_scene", "description": "Ajoute une scène (ligne) à la grille Live.", "parameters": { "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"] } }),
            json!({ "name": "set_live_cue", "description": "Met un cue lumière dans une case de la grille Live (scène × piste), à la place de ce qu'il y avait.", "parameters": { "type": "object", "properties": with(json!({
                "scene": { "type": "string", "description": "nom ou id de la scène" },
                "track": { "type": "string", "description": "piste lumière (« L1 »)" }
            })), "required": ["scene", "track", "color"] } }),
            json!({ "name": "patch_fixtures", "description": "Ajoute des projecteurs au patch, aux adresses libres suivantes.", "parameters": { "type": "object", "properties": {
                "kind": { "type": "string", "enum": ["par", "lyre", "matrice", "tube", "brouillard"], "description": "PAR Astera AX9, lyre spot RVBW, matrice LED 8×4, tube Astera Titan, machine à brouillard" },
                "count": { "type": "integer", "description": "nombre (1 à 32)" }
            }, "required": ["kind", "count"] } }),
            json!({ "name": "make_group", "description": "Crée un groupe de projecteurs (visé ensuite par son nom).", "parameters": { "type": "object", "properties": { "name": { "type": "string" }, "targets": { "type": "array", "items": { "type": "string" } } }, "required": ["name", "targets"] } }),
            json!({ "name": "light_command", "description": "Ligne de commande lumière (programmeur, par-dessus le show, comme une console) : « 1 thru 4 @ 50 », « Face @ 80 rouge », « tous @ 0 », « effacer », « enregistrer ».", "parameters": { "type": "object", "properties": { "command": { "type": "string" } }, "required": ["command"] } }),
        ]
        .into_iter()
        // outils de la scène du simulateur, ceux d'ARKLIGHT (projecteurs placés en 3D, grip, décor,
        // ambiance, plan dessiné, séquences et plans)
        .chain(arklight_ai::tool_defs().iter().filter(|d| d.get("name").and_then(Value::as_str).is_some_and(is_stage_tool)).cloned())
        .collect()
    })
}

/// Outil de la scène du simulateur (repris d'ARKLIGHT). « release_control » n'en est pas : la
/// console du simulateur se relâche depuis son panneau, et le DMX vient du moteur.
fn is_stage_tool(name: &str) -> bool {
    name != "release_control" && arklight_ai::tools::tool_names().contains(&name)
}

/// Outil de la scène : le `Document` d'ARKLIGHT sur la scène du show ; rangé dans le show (une étape
/// d'annulation) seulement s'il a changé quelque chose.
fn run_stage_tool(app: &AppWindow, link: &EngineLink, name: &str, args: &Value) -> Value {
    let aspect = crate::assistant::image_aspect();
    let result = crate::stage::edit_if(app, link, |doc| {
        let before = doc.revision;
        let mut runner = arklight_ai::ToolRunner::new(aspect);
        let out = runner.run(doc, &mut arklight_ai::NoHooks, name, args);
        let changed = runner.take_changed().any() || doc.revision != before;
        (out, changed)
    })
    .unwrap_or_else(|| json!({ "error": "aucun show ouvert" }));
    if name == "place_from_drawing" && !arklight_ai::tools::is_error(&result) {
        crate::assistant::align_underlay(app, link, args);
    }
    crate::sim_panels::refresh(app);
    result
}

/// Consignes du modèle, avec un résumé du show.
pub fn system_prompt(show: &Show, lang: &str, stage: bool) -> String {
    let answer = if lang == "en" { "Answer in English." } else { "Réponds en français." };
    // scène du simulateur : consignes et catalogue d'ARKLIGHT (longs : seulement quand on y travaille)
    let stage_part = if stage {
        let doc = arklight_core::document::Document::new(crate::stage::project_of(show), None);
        format!(
            "

SIMULATEUR 3D — la page Simulateur d'ArkLight est ARKLIGHT : ses outils (get_scene, search_catalog, add_fixtures, update_fixtures, readdress, add_objects, update_objects, remove_items, create_group, set_environment, place_from_drawing, manage_plans) agissent sur la scène et ses plans de feu. Les projecteurs de la scène sont ceux du patch du show (mêmes ids) ; un projecteur ajouté dans la scène entre au patch. Consignes d'ARKLIGHT :

{}",
            arklight_ai::system_prompt(&doc, lang)
        )
    } else {
        "

La page Simulateur a aussi ses outils (scène 3D, grip, décor, plans de feu : get_scene, add_fixtures, add_objects, place_from_drawing, manage_plans…) ; get_scene la décrit.".to_string()
    };
    let base = format!(
        "Tu es l'assistant d'ArkLight, logiciel de live vidéo et lumière sur une timeline musicale. \
         Tu programmes le show avec tes outils : lis-le d'abord (show_summary), puis agis, une étape à la fois. \
         Les mesures commencent à 1 ; une mesure fait {bpb} temps ; le tempo est {bpm} BPM. \
         Pistes lumière : {tracks}. Projecteurs patchés : {fixtures}. Groupes : {groups}. \
         N'invente pas d'identifiants : prends-les dans show_summary. Ne touche pas aux pistes vidéo. \
         Quand c'est fait, résume en une ou deux phrases ce que tu as changé. {answer}",
        bpb = show.beats_per_bar.max(1),
        bpm = show.bpm,
        tracks = show.tracks.iter().filter(|t| t.kind == TrackKind::Light).map(|t| t.id.as_str()).collect::<Vec<_>>().join(", "),
        fixtures = show.fixtures.len(),
        groups = if show.groups.is_empty() { "aucun".to_string() } else { show.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>().join(", ") },
    );
    format!("{base}{stage_part}")
}

fn hex(c: [f64; 3]) -> String {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

fn effect_name(e: &CueEffect) -> &'static str {
    match e {
        CueEffect::Static => "static",
        CueEffect::BeatFlash => "flash",
        CueEffect::Pulse { .. } => "pulse",
        CueEffect::Strobe { .. } => "strobe",
        CueEffect::Chase { .. } => "chase",
        CueEffect::Wave { .. } => "wave",
        CueEffect::Random { .. } => "random",
        CueEffect::Timer { .. } => "timer",
    }
}

fn effect_of(name: &str, bar: f64) -> Option<CueEffect> {
    Some(match name {
        "static" => CueEffect::Static,
        "flash" => CueEffect::BeatFlash,
        "pulse" => CueEffect::Pulse { every: bar },
        "strobe" => CueEffect::Strobe { per_beat: 4.0 },
        "chase" => CueEffect::Chase { per_beat: 2.0 },
        "wave" => CueEffect::Wave { beats: bar },
        "random" => CueEffect::Random { per_beat: 2.0 },
        "timer" => CueEffect::Timer { on: 2.0 * bar, every: 16.0 * bar },
        _ => return None,
    })
}

/// Résumé du show pour le modèle.
pub fn summary(show: &Show) -> Value {
    let bar = show.beats_per_bar.max(1) as f64;
    let cues: Vec<Value> = show
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Light)
        .flat_map(|t| {
            t.clips.iter().filter_map(move |c| match &c.content {
                ClipContent::Light(q) => Some(json!({
                    "track": t.id, "id": c.id, "bar": c.start / bar + 1.0, "bars": c.length / bar,
                    "name": q.name, "color": hex(q.color), "intensity": (q.intensity * 100.0).round(),
                    "effect": effect_name(&q.effect),
                    "targets": if q.fixtures.is_empty() && q.groups.is_empty() { json!("tous") } else { json!(q.fixtures.iter().chain(q.groups.iter()).collect::<Vec<_>>()) },
                })),
                _ => None,
            })
        })
        .take(200)
        .collect();
    json!({
        "name": show.name,
        "bpm": show.bpm,
        "beats_per_bar": show.beats_per_bar,
        "tracks": show.tracks.iter().map(|t| json!({ "id": t.id, "name": t.name, "kind": format!("{:?}", t.kind).to_lowercase(), "clips": t.clips.len() })).collect::<Vec<_>>(),
        "light_cues": cues,
        "fixtures": show.fixtures.iter().enumerate().map(|(i, f)| json!({ "n": i + 1, "id": f.id, "name": f.name, "model": f.fixture, "universe": f.universe.unwrap_or(show.dmx.universe), "address": f.address })).collect::<Vec<_>>(),
        "groups": show.groups.iter().map(|g| json!({ "id": g.id, "name": g.name, "fixtures": g.fixtures })).collect::<Vec<_>>(),
        "scenes": show.scenes.iter().map(|s| json!({ "id": s.id, "name": s.name })).collect::<Vec<_>>(),
        "markers": show.markers.iter().map(|m| json!({ "bar": m.beat / bar + 1.0, "name": m.name })).collect::<Vec<_>>(),
    })
}

/// Projecteurs et groupes visés : numéros du patch, noms de projecteurs, noms de groupes.
pub fn targets(show: &Show, list: &[String]) -> Result<(Vec<String>, Vec<String>), String> {
    let (mut fixtures, mut groups) = (Vec::new(), Vec::new());
    for t in list {
        let t = t.trim();
        if t.is_empty() || matches!(t.to_lowercase().as_str(), "tous" | "all") {
            continue;
        }
        if let Ok(n) = t.parse::<usize>() {
            let f = show.fixtures.get(n.wrapping_sub(1)).ok_or(format!("pas de projecteur n° {n}"))?;
            fixtures.push(f.id.clone());
        } else if let Some(g) = show.groups.iter().find(|g| g.name.eq_ignore_ascii_case(t) || g.id == t) {
            groups.push(g.id.clone());
        } else if let Some(f) = show.fixtures.iter().find(|f| f.name.eq_ignore_ascii_case(t) || f.id == t) {
            fixtures.push(f.id.clone());
        } else {
            return Err(format!("« {t} » : ni un numéro du patch, ni un projecteur, ni un groupe"));
        }
    }
    fixtures.dedup();
    groups.dedup();
    Ok((fixtures, groups))
}

fn num(args: &Value, key: &str) -> Option<f64> {
    args.get(key).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))).filter(|v| v.is_finite())
}

fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn list(args: &Value, key: &str) -> Vec<String> {
    match args.get(key) {
        Some(Value::Array(a)) => a.iter().map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).collect(),
        Some(Value::String(s)) => s.split(',').map(|x| x.trim().to_string()).collect(),
        _ => Vec::new(),
    }
}

/// Réglages d'un cue donnés au modèle (couleur, intensité, effet, cibles, nom).
fn apply_cue_args(q: &mut LightCue, args: &Value, show: &Show) -> Result<(), String> {
    let bar = show.beats_per_bar.max(1) as f64;
    if let Some(c) = text(args, "color") {
        q.color = crate::lighting_view::parse_color(c).ok_or(format!("couleur « {c} » inconnue"))?;
        q.tone = Default::default();
    }
    if let Some(i) = num(args, "intensity") {
        q.intensity = (i / 100.0).clamp(0.0, 1.0);
    }
    if let Some(e) = text(args, "effect") {
        q.effect = effect_of(e, bar).ok_or(format!("effet « {e} » inconnu"))?;
    }
    if args.get("targets").is_some() {
        let (f, g) = targets(show, &list(args, "targets"))?;
        q.fixtures = f;
        q.groups = g;
    }
    if let Some(n) = text(args, "name") {
        q.name = n.chars().take(60).collect();
    }
    Ok(())
}

fn light_track(show: &Show, wanted: Option<&str>) -> Result<String, String> {
    match wanted {
        Some(t) => show.tracks.iter().find(|x| x.id.eq_ignore_ascii_case(t) && x.kind == TrackKind::Light).map(|x| x.id.clone()).ok_or(format!("pas de piste lumière « {t} »")),
        None => show.tracks.iter().find(|x| x.kind == TrackKind::Light).map(|x| x.id.clone()).ok_or("pas de piste lumière".to_string()),
    }
}

fn new_cue() -> LightCue {
    LightCue { name: String::new(), fixtures: Vec::new(), color: [1.0; 3], intensity: 1.0, effect: CueEffect::Static, fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: Default::default(), channels: Vec::new(), groups: Vec::new() }
}

/// Exécute un outil (fil de l'interface) ; résultat JSON pour le modèle (« summary » ou « error »).
pub fn run(app: &AppWindow, link: &EngineLink, name: &str, args: &Value) -> Value {
    if is_stage_tool(name) {
        return run_stage_tool(app, link, name, args);
    }
    match run_inner(app, link, name, args) {
        Ok(v) => v,
        Err(e) => json!({ "error": e }),
    }
}

fn run_inner(app: &AppWindow, link: &EngineLink, name: &str, args: &Value) -> Result<Value, String> {
    let show = show_view::current().ok_or("aucun show ouvert")?;
    let bar = show.beats_per_bar.max(1) as f64;
    match name {
        "show_summary" => Ok(summary(&show)),
        "add_cue" => {
            let track = light_track(&show, text(args, "track"))?;
            let start = (num(args, "bar").ok_or("mesure manquante")? - 1.0).max(0.0) * bar;
            let length = num(args, "bars").unwrap_or(1.0).clamp(0.25, 1024.0) * bar;
            let mut q = new_cue();
            apply_cue_args(&mut q, args, &show)?;
            let mut id = String::new();
            show_view::edit_pub(app, link, |s| {
                id = s.fresh_id("c");
                if let Some(t) = s.track_mut(&track) {
                    t.clips.push(arklight_live_protocol::show::Clip { anim: Vec::new(), id: id.clone(), start, length, content: ClipContent::Light(q) });
                    t.clips.sort_by(|a, b| a.start.total_cmp(&b.start));
                }
            });
            Ok(json!({ "summary": format!("cue {id} posé sur {track}, mesure {}", start / bar + 1.0), "id": id, "track": track }))
        }
        "edit_cue" => {
            let track = light_track(&show, text(args, "track"))?;
            let id = text(args, "id").ok_or("id manquant")?.to_string();
            let clip = show.track(&track).and_then(|t| t.clips.iter().find(|c| c.id == id)).ok_or(format!("pas de clip « {id} » sur {track}"))?;
            let ClipContent::Light(old) = &clip.content else { return Err(format!("« {id} » n'est pas un cue lumière")) };
            let mut q = old.clone();
            apply_cue_args(&mut q, args, &show)?;
            let start = num(args, "bar").map(|b| (b - 1.0).max(0.0) * bar);
            let length = num(args, "bars").map(|b| b.clamp(0.25, 1024.0) * bar);
            show_view::edit_pub(app, link, |s| {
                if let Some(c) = s.track_mut(&track).and_then(|t| t.clips.iter_mut().find(|c| c.id == id)) {
                    c.content = ClipContent::Light(q);
                    if let Some(st) = start {
                        c.start = st;
                    }
                    if let Some(l) = length {
                        c.length = l;
                    }
                }
            });
            Ok(json!({ "summary": format!("cue {id} modifié") }))
        }
        "delete_clip" => {
            let track = text(args, "track").ok_or("piste manquante")?.to_string();
            let id = text(args, "id").ok_or("id manquant")?.to_string();
            if !show.track(&track).is_some_and(|t| t.clips.iter().any(|c| c.id == id)) {
                return Err(format!("pas de clip « {id} » sur {track}"));
            }
            show_view::edit_pub(app, link, |s| {
                if let Some(t) = s.track_mut(&track) {
                    t.clips.retain(|c| c.id != id);
                }
            });
            Ok(json!({ "summary": format!("clip {id} supprimé de {track}") }))
        }
        "set_tempo" => {
            let bpm = num(args, "bpm").ok_or("tempo manquant")?.clamp(20.0, 300.0);
            show_view::edit_pub(app, link, |s| s.bpm = bpm);
            link.action(arklight_live_protocol::Action::SetBpm { bpm });
            Ok(json!({ "summary": format!("tempo {bpm} BPM") }))
        }
        "add_marker" => {
            let beat = (num(args, "bar").ok_or("mesure manquante")? - 1.0).max(0.0) * bar;
            let name = text(args, "name").unwrap_or("Marqueur").chars().take(40).collect::<String>();
            show_view::edit_pub(app, link, |s| {
                s.markers.push(Marker { beat, name: name.clone() });
                s.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            });
            Ok(json!({ "summary": format!("marqueur « {name} » mesure {}", beat / bar + 1.0) }))
        }
        "add_scene" => {
            let name = text(args, "name").unwrap_or("Scène").chars().take(40).collect::<String>();
            let mut id = String::new();
            show_view::edit_pub(app, link, |s| {
                id = s.fresh_id("s");
                s.scenes.push(Scene { id: id.clone(), name: name.clone(), pattern: None });
            });
            Ok(json!({ "summary": format!("scène « {name} » ajoutée"), "id": id }))
        }
        "set_live_cue" => {
            let wanted = text(args, "scene").ok_or("scène manquante")?;
            let scene = show.scenes.iter().find(|s| s.id == wanted || s.name.eq_ignore_ascii_case(wanted)).map(|s| s.id.clone()).ok_or(format!("pas de scène « {wanted} »"))?;
            let track = light_track(&show, text(args, "track"))?;
            let mut q = new_cue();
            apply_cue_args(&mut q, args, &show)?;
            show_view::edit_pub(app, link, |s| {
                s.live.retain(|x| !(x.track == track && x.scene == scene));
                let id = s.fresh_id("g");
                s.live.push(LiveSlot { id, track: track.clone(), scene: scene.clone(), content: ClipContent::Light(q) });
            });
            Ok(json!({ "summary": format!("case {track} × {wanted} : cue posé") }))
        }
        "patch_fixtures" => {
            let kind = text(args, "kind").ok_or("modèle manquant")?;
            if !matches!(kind, "par" | "lyre" | "matrice" | "tube" | "brouillard") {
                return Err(format!("modèle « {kind} » inconnu"));
            }
            let count = num(args, "count").unwrap_or(1.0).clamp(1.0, 32.0) as usize;
            let before = show.fixtures.len();
            for _ in 0..count {
                crate::lighting_view::edit(app, link, "add", kind);
            }
            let after = show_view::current().map(|s| s.fixtures.len()).unwrap_or(before);
            Ok(json!({ "summary": format!("{} projecteur(s) « {kind} » patché(s)", after - before) }))
        }
        "make_group" => {
            let name = text(args, "name").ok_or("nom manquant")?.chars().take(40).collect::<String>();
            let (fixtures, groups) = targets(&show, &list(args, "targets"))?;
            let mut all = fixtures;
            for g in groups {
                if let Some(gr) = show.groups.iter().find(|x| x.id == g) {
                    all.extend(gr.fixtures.iter().cloned());
                }
            }
            all.dedup();
            let n = all.len();
            show_view::edit_pub(app, link, |s| {
                let id = s.fresh_id("grp");
                s.groups.push(FixtureGroup { id, name: name.clone(), fixtures: all });
            });
            Ok(json!({ "summary": format!("groupe « {name} » ({n} projecteur(s))") }))
        }
        "light_command" => {
            let cmd = text(args, "command").ok_or("commande manquante")?;
            crate::lighting_view::run_command(app, link, cmd);
            let result = app.get_light_command_result().to_string();
            if result.starts_with('⚠') { Err(result.trim_start_matches('⚠').trim().to_string()) } else { Ok(json!({ "summary": result })) }
        }
        other => Err(format!("outil « {other} » inconnu")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_defs_are_well_formed() {
        for d in defs() {
            assert!(d["name"].is_string() && d["description"].is_string() && d["parameters"]["type"] == "object", "{d}");
        }
        // 11 outils du show + 12 de la scène d'ARKLIGHT (sans release_control)
        assert_eq!(defs().len(), 11 + arklight_ai::tools::tool_names().len() - 1);
    }

    #[test]
    fn targets_and_summary() {
        let mut show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        show.groups.push(FixtureGroup { id: "g1".into(), name: "Face".into(), fixtures: vec![show.fixtures[0].id.clone()] });
        let name = show.fixtures[2].name.clone();
        let (f, g) = targets(&show, &["1".into(), name, "face".into(), "tous".into()]).expect("cibles");
        assert_eq!(f, vec![show.fixtures[0].id.clone(), show.fixtures[2].id.clone()]);
        assert_eq!(g, vec!["g1".to_string()]);
        assert!(targets(&show, &["99".into()]).is_err());
        assert!(targets(&show, &["Arrière".into()]).is_err());
        let s = summary(&show);
        assert_eq!(s["fixtures"].as_array().map(Vec::len), Some(show.fixtures.len()));
        assert!(s["light_cues"].as_array().is_some_and(|c| !c.is_empty()));
        assert!(system_prompt(&show, "fr", false).contains("Réponds en français"));
    }

    /// Outils de la scène d'ARKLIGHT proposés au modèle (sans « release_control »), et leurs
    /// consignes sur la page Simulateur ; un outil de la scène agit sur le `Document` du show.
    #[test]
    fn stage_tools_of_arklight() {
        let names: Vec<&str> = defs().iter().filter_map(|d| d.get("name").and_then(Value::as_str)).collect();
        for n in ["show_summary", "get_scene", "add_fixtures", "place_from_drawing", "manage_plans"] {
            assert!(names.contains(&n), "{n}");
        }
        assert!(!names.contains(&"release_control"));
        let mut seen = std::collections::HashSet::new();
        assert!(names.iter().all(|n| seen.insert(*n)), "noms en double");
        let show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        assert!(system_prompt(&show, "fr", true).contains("place_from_drawing"));
        assert!(system_prompt(&show, "fr", false).len() < system_prompt(&show, "fr", true).len());
        // ajouter des projecteurs par l'outil d'ARKLIGHT : ils entrent au patch
        let mut doc = arklight_core::document::Document::new(crate::stage::project_of(&show), None);
        let mut runner = arklight_ai::ToolRunner::new(None);
        let r = runner.run(&mut doc, &mut arklight_ai::NoHooks, "add_fixtures", &json!({ "type": "arri.skypanel-s60c", "count": 2, "position": [1.0, 2.5, 3.0] }));
        assert!(!arklight_ai::tools::is_error(&r), "{r}");
        assert!(runner.take_changed().any());
        let mut after = show.clone();
        crate::stage::apply_to_show(&mut after, &doc.project);
        assert_eq!(after.fixtures.len(), show.fixtures.len() + 2);
    }

    #[test]
    fn cue_arguments() {
        let show: Show = serde_json::from_str(include_str!("../../shows/demo-lumiere.json")).expect("show");
        let mut q = new_cue();
        apply_cue_args(&mut q, &json!({ "color": "rouge", "intensity": 50, "effect": "strobe", "targets": ["1", "2"] }), &show).expect("ok");
        assert_eq!((q.color, q.intensity, q.fixtures.len()), ([1.0, 0.0, 0.0], 0.5, 2));
        assert!(matches!(q.effect, CueEffect::Strobe { .. }));
        assert!(apply_cue_args(&mut q, &json!({ "color": "chartreuse fluo" }), &show).is_err());
        apply_cue_args(&mut q, &json!({ "color": "#00ff80" }), &show).expect("hex");
        assert!((q.color[2] - 128.0 / 255.0).abs() < 1e-9);
    }
}
