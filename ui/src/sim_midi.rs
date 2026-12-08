//! Contrôleur MIDI d'ARKLIGHT sur la page Simulateur (lot S9, `arklight-midi`) : préréglages des
//! consoles connues, canal, apprentissage, assistants (faders, groupes, projecteurs), fonctions de
//! la console (faders, flash, intensité, couleur), sélection, plans, ambiance, commandes.
//!
//! Les entrées MIDI de Windows ne s'ouvrent qu'une fois : c'est le moteur qui les tient. Il relaie
//! les notes et CC (`watch_midi`, message `midi`) tant que la page Simulateur est affichée ; les
//! correspondances apprises dans le show (MIDI learn de la Console, `show.midi_map`) restent
//! jouées par le moteur sur toutes les pages. Réglages rangés sur le poste, comme dans ARKLIGHT.

use crate::engine_link::EngineLink;
use crate::lang::{t, tr};
use crate::{AppWindow, SimMidi, SimMidiRow};
use arklight_core::document::Edit;
use arklight_live_protocol::{Action, MidiIn};
use arklight_midi::controller::PresetRef;
use arklight_midi::message::TARGET_KINDS;
use arklight_midi::{Action as MidiAction, ColorChange as MidiColor, DeviceInfo, EnvChange, MIDI_PRESETS, Midi, MidiContext, WizardKind, plan_ids};
use serde_json::{Value, json};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::sync::atomic::AtomicBool;

/// Notes et CC demandés au moteur (page Simulateur affichée).
pub static WATCH: AtomicBool = AtomicBool::new(false);

/// Fonctions dont le paramètre est un numéro (1..32).
const INDEX_KINDS: [&str; 6] = ["fader", "fixtureIndex", "groupIndex", "planIndex", "fixtureLatch", "groupLatch"];

struct State {
    midi: Midi,
    /// appareils vus par le moteur (noms)
    devices: Vec<String>,
    /// ambiance en attente (un geste de fader : une seule modification du show)
    env: serde_json::Map<String, Value>,
    env_due: bool,
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
    static LINK: RefCell<Option<(EngineLink, crate::commands::Ctx)>> = const { RefCell::new(None) };
}

fn path() -> Option<std::path::PathBuf> {
    crate::settings::dir().map(|d| d.join("midi-simulateur.json"))
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    ST.with_borrow_mut(|s| {
        let st = s.get_or_insert_with(|| {
            let v = path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
            State { midi: Midi::from_settings(&v), devices: Vec::new(), env: serde_json::Map::new(), env_due: false }
        });
        f(st)
    })
}

fn save() {
    let v = with(|s| s.midi.settings());
    if let Some(p) = path() {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, serde_json::to_string_pretty(&v).unwrap_or_default());
    }
}

/// Branche le module (lien moteur et commandes pour les messages reçus du fil du moteur).
pub fn init(app: &AppWindow, ctx: &crate::commands::Ctx) {
    LINK.with_borrow_mut(|l| *l = Some((ctx.link.clone(), ctx.clone())));
    let kinds: Vec<SharedString> = (0..TARGET_KINDS.len()).map(|i| kind_label(i).into()).collect();
    app.global::<SimMidi>().set_kinds(ModelRc::new(VecModel::from(kinds)));
    refresh(app);
}

/// « Console — Fader de la console ».
fn kind_label(i: usize) -> String {
    let k = &TARGET_KINDS[i];
    format!("{} — {}", t(k.group), t(k.label))
}

/// Projecteurs dans l'ordre univers / adresse (celui d'ARKLIGHT).
fn fixture_order(project: &arklight_core::Project) -> Vec<String> {
    let mut list: Vec<&arklight_core::Fixture> = project.fixtures.iter().collect();
    list.sort_by_key(|f| (f.settings.universe.unwrap_or(1), f.settings.dmx_address.unwrap_or(0)));
    list.into_iter().map(|f| f.id.clone()).collect()
}

/// Contexte du contrôleur : scène, sélection, plans, faders de la console.
fn context_parts(app: &AppWindow) -> (arklight_core::Project, Vec<String>, Vec<String>, Vec<String>, usize) {
    use slint::Model;
    let project = crate::simulator::project();
    let order = fixture_order(&project);
    let plans = plan_ids(&project);
    let selection: Vec<String> = crate::simulator::selection().into_iter().filter(|id| project.fixtures.iter().any(|f| &f.id == id)).collect();
    let faders = app.global::<crate::SimConsole>().get_faders().row_count();
    (project, order, plans, selection, faders)
}

/// Appareils MIDI vus par le moteur (état du moteur).
pub fn engine_devices(app: &AppWindow, names: &[String]) {
    let changed = with(|s| {
        if s.devices == names {
            return false;
        }
        s.devices = names.to_vec();
        s.midi.set_inputs(names.iter().map(|n| DeviceInfo { id: n.clone(), name: n.clone(), manufacturer: String::new() }).collect());
        true
    });
    if changed {
        refresh(app);
    }
}

/// Notes et CC relayés par le moteur.
pub fn received(app: &AppWindow, messages: Vec<MidiIn>) {
    if app.get_current_page() != "simulator" {
        return;
    }
    let (project, order, plans, selection, fader_count) = context_parts(app);
    let ctx = MidiContext { fixture_order: Some(&order), selection: &selection, selected_id: selection.first().map(String::as_str), plans: &plans, fader_count, ..MidiContext::new(&project) };
    let actions: Vec<MidiAction> = with(|s| messages.iter().flat_map(|m| s.midi.receive(&m.data, &m.device, &ctx)).collect());
    apply(app, actions);
    refresh(app);
}

/// Applique ce que demande le contrôleur.
fn apply(app: &AppWindow, list: Vec<MidiAction>) {
    let Some((link, ctx)) = LINK.with_borrow(|l| l.clone()) else { return };
    let mut commands = Vec::new();
    for a in list {
        match a {
            MidiAction::Select { mut ids, primary } => {
                if let Some(p) = primary
                    && let Some(i) = ids.iter().position(|x| *x == p)
                {
                    let id = ids.remove(i);
                    ids.insert(0, id);
                }
                crate::simulator::select(app, ids);
                crate::sim_panels::refresh(app);
            }
            MidiAction::Blackout(on) => link.action(Action::SetBlackout { on }),
            MidiAction::Fader { index, value } => crate::sim_console::fader_unit(app, &link, index.max(1) as usize - 1, value),
            MidiAction::FaderMarks { .. } => {}
            MidiAction::NextFamily => crate::sim_console::next_family(app),
            MidiAction::Flash { fixtures, on } => crate::sim_console::flash(app, &link, &fixtures, on),
            MidiAction::Intensity { fixtures, value } => crate::sim_console::set_intensity(app, &link, &fixtures, value),
            MidiAction::Color { fixtures, change } => {
                let mut c = arklight_core::engine::console::ColorChange::default();
                match change {
                    MidiColor::Cct(v) => c.cct = Some(v),
                    MidiColor::Tint(v) => c.tint = Some(v),
                    MidiColor::Hue(v) => c.hue = Some(v),
                    MidiColor::Sat(v) => c.sat = Some(v),
                }
                crate::sim_console::set_color(app, &link, &fixtures, c);
            }
            MidiAction::OpenPlan(id) => crate::sim_plans::act(app, &link, "open", &id, ""),
            MidiAction::Env(env) => {
                let (k, v) = match env {
                    EnvChange::Haze(v) => ("haze", v),
                    EnvChange::Exposure(v) => ("exposure", v),
                    EnvChange::Ambient(v) => ("ambient", v),
                };
                env_later(app, &link, k, v);
            }
            MidiAction::Command(id) => commands.push(id),
            MidiAction::SettingsChanged => save(),
        }
    }
    for c in commands {
        crate::commands::run(app, &ctx, &c);
    }
}

/// Ambiance : la vue suit tout de suite, le show est modifié une fois le geste fini.
fn env_later(app: &AppWindow, link: &EngineLink, key: &str, v: f64) {
    let v = (v * 1000.0).round() / 1000.0;
    let v_view = app.global::<crate::SimView>();
    match key {
        "haze" => v_view.set_haze(v as f32),
        "exposure" => v_view.set_exposure_ev(v.max(1e-6).log2() as f32),
        _ => v_view.set_ambient(v as f32),
    }
    let first = with(|s| {
        s.env.insert(key.to_owned(), json!(v));
        !std::mem::replace(&mut s.env_due, true)
    });
    if first {
        let weak = app.as_weak();
        let link = link.clone();
        slint::Timer::single_shot(std::time::Duration::from_millis(150), move || {
            let Some(app) = weak.upgrade() else { return };
            let m = with(|s| {
                s.env_due = false;
                std::mem::take(&mut s.env)
            });
            if !m.is_empty() {
                crate::stage::edit(&app, &link, |doc| doc.apply(Edit::Environment(m)));
                crate::sim_panels::refresh(&app);
            }
        });
    }
}

/// Fenêtre MIDI : préréglages, appareils, correspondances.
pub fn refresh(app: &AppWindow) {
    let g = app.global::<SimMidi>();
    let project = crate::simulator::project();
    with(|s| {
        let midi = &s.midi;
        let mut presets = vec![SharedString::from(tr("Aucun préréglage (correspondances apprises)", "No preset (learned mappings)"))];
        presets.extend(MIDI_PRESETS.iter().map(|p| SharedString::from(t(&arklight_midi::presets::preset_label(p)))));
        presets.extend(midi.user_presets().iter().map(|p| SharedString::from(format!("{} — {}", tr("Enregistré", "Saved"), p.name))));
        let index = midi.preset().and_then(|a| MIDI_PRESETS.iter().position(|p| p.id == a.id).map(|i| i + 1).or_else(|| midi.user_presets().iter().position(|p| p.id == a.id).map(|i| i + 1 + MIDI_PRESETS.len())));
        g.set_presets(ModelRc::new(VecModel::from(presets)));
        let active = midi.active_preset();
        g.set_builtin(matches!(active, Some(PresetRef::Builtin(_))));
        g.set_user(matches!(active, Some(PresetRef::User(_))));
        g.set_channel(midi.preset().map_or(1, |p| p.channel));
        g.set_preset_index(index.unwrap_or(0) as i32);
        g.set_devices(
            if !arklight_midi::input::SUPPORTED {
                tr("MIDI non disponible sur ce système", "MIDI not available on this system").into()
            } else if s.devices.is_empty() {
                tr("Aucun contrôleur MIDI branché", "No MIDI controller connected").into()
            } else {
                format!("{} {}", tr("Contrôleurs :", "Controllers:"), s.devices.join(", ")).into()
            },
        );
        g.set_on(!s.devices.is_empty());
        g.set_last(t(&midi.last_text()).into());
        g.set_status(t(&midi.learning_status()).into());
        g.set_page(t(&midi.page_info()).into());
        let summary = match midi.active_preset() {
            Some(PresetRef::Builtin(p)) => p.summary.iter().map(|l| t(l)).collect::<Vec<_>>().join(" · "),
            _ => match &midi.suggest {
                Some(id) => arklight_midi::preset_by_id(id).map(|p| format!("{} {}", tr("Contrôleur reconnu : choisis le préréglage", "Controller recognised: pick the preset"), t(&arklight_midi::presets::preset_label(p)))).unwrap_or_default(),
                None => String::new(),
            },
        };
        g.set_summary(summary.into());
        g.set_learning(midi.learning().is_some());
        let learning_id = match midi.learning() {
            Some(arklight_midi::Learning::Relearn(id)) => Some(id.clone()),
            _ => None,
        };
        let groups: Vec<String> = project.groups.iter().map(|g| g.name.clone()).collect();
        let fixtures: Vec<String> = project.fixtures.iter().map(|f| f.name.clone()).collect();
        let commands: Vec<String> = crate::shortcuts::ACTIONS.iter().map(|a| t(a.label)).collect();
        let rows: Vec<SimMidiRow> = midi
            .all()
            .iter()
            .map(|m| {
                let kind = m.target.kind.as_str();
                let kind_index = TARGET_KINDS.iter().position(|k| k.id == kind).unwrap_or(0);
                let (params, param_index): (Vec<String>, usize) = if INDEX_KINDS.contains(&kind) {
                    ((1..=32).map(|i| i.to_string()).collect(), m.target.index_or_1() as usize - 1)
                } else if matches!(kind, "group" | "groupLevel") {
                    (groups.clone(), groups.iter().position(|g| Some(g) == m.target.name.as_ref()).unwrap_or(0))
                } else if matches!(kind, "fixture" | "fixtureLevel") {
                    (fixtures.clone(), fixtures.iter().position(|f| Some(f) == m.target.name.as_ref()).unwrap_or(0))
                } else if kind == "command" {
                    (commands.clone(), crate::shortcuts::ACTIONS.iter().position(|a| Some(a.id) == m.target.id.as_deref()).unwrap_or(0))
                } else {
                    (Vec::new(), 0)
                };
                SimMidiRow {
                    id: m.id.as_str().into(),
                    source: m.source.map(|s| arklight_midi::message::describe_source_with(&s, t)).unwrap_or_else(|| tr("(à apprendre)", "(to learn)").to_owned()).into(),
                    kind_index: kind_index as i32,
                    params: ModelRc::new(VecModel::from(params.into_iter().map(SharedString::from).collect::<Vec<_>>())),
                    param_index: param_index as i32,
                    note: arklight_midi::controller::param_note(kind).map(t).unwrap_or_default().into(),
                    learning: learning_id.as_deref() == Some(m.id.as_str()),
                    preset: m.preset,
                }
            })
            .collect();
        g.set_rows(ModelRc::new(VecModel::from(rows)));
    });
}

/// Nom du préréglage actif (fichier exporté, préréglage enregistré).
fn preset_name(midi: &Midi) -> String {
    match midi.active_preset() {
        Some(PresetRef::Builtin(p)) => t(&arklight_midi::presets::preset_label(p)),
        Some(PresetRef::User(p)) => p.name.clone(),
        None => String::new(),
    }
}

/// Boutons de la fenêtre MIDI.
pub fn act(app: &AppWindow, what: &str, arg: &str) {
    let g = app.global::<SimMidi>();
    let say = |m: &str| app.set_engine_error(m.into());
    match what {
        "show" => g.set_open(true),
        "close" => {
            g.set_open(false);
            with(|s| s.midi.stop_learning());
        }
        "channel" => with(|s| {
            let id = s.midi.preset().map(|p| p.id.clone());
            s.midi.set_preset(id.as_deref(), arg.parse().ok());
        }),
        "preset" => with(|s| {
            let i: usize = arg.parse().unwrap_or(0);
            let n = MIDI_PRESETS.len();
            let id = match i {
                0 => None,
                i if i <= n => Some(MIDI_PRESETS[i - 1].id.to_owned()),
                i => s.midi.user_presets().get(i - 1 - n).map(|p| p.id.clone()),
            };
            s.midi.set_preset(id.as_deref(), None);
        }),
        "save-preset" => {
            let (empty, name) = with(|s| (s.midi.all().is_empty(), preset_name(&s.midi)));
            if empty {
                say(tr("Rien à enregistrer : choisis un préréglage ou apprends des commandes", "Nothing to save: pick a preset or learn controls"));
                return;
            }
            crate::ask_name(app, "sim_midi_preset", "", &tr("Enregistrer comme préréglage", "Save as preset").into(), &name);
            return;
        }
        "delete-preset" => with(|s| {
            if let Some(PresetRef::User(p)) = s.midi.active_preset() {
                let id = p.id.clone();
                s.midi.delete_user_preset(&id);
            }
        }),
        "export" => {
            let (empty, name, json) = with(|s| {
                let name = preset_name(&s.midi);
                let name = if name.is_empty() { tr("Mon contrôleur MIDI", "My MIDI controller").to_owned() } else { name };
                (s.midi.all().is_empty(), name.clone(), s.midi.export_preset(&name))
            });
            if empty {
                say(tr("Rien à exporter : choisis un préréglage ou apprends des commandes", "Nothing to export: pick a preset or learn controls"));
                return;
            }
            let file = format!("{}.arkmidi.json", name.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "-"));
            let Some(p) = rfd::FileDialog::new().set_title("ArkLight").add_filter("ARKLIGHT MIDI", &["json"]).set_file_name(file).save_file() else { return };
            match std::fs::write(&p, serde_json::to_string_pretty(&json).unwrap_or_default()) {
                Ok(()) => say(&format!("{} {}", tr("Enregistré :", "Saved:"), p.display())),
                Err(e) => say(&format!("{} {e}", tr("Échec de l'enregistrement :", "Could not save:"))),
            }
            return;
        }
        "import" => {
            let Some(p) = rfd::FileDialog::new().set_title("ArkLight").add_filter("ARKLIGHT MIDI", &["json"]).pick_file() else { return };
            let json = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
            let r = with(|s| match json {
                Some(j) => s.midi.import_preset(&j),
                None => Err("Fichier illisible".into()),
            });
            match r {
                Ok(name) => say(&format!("{} {name}", tr("Préréglage importé :", "Preset imported:"))),
                Err(e) => say(&t(&e)),
            }
        }
        "learn" => with(|s| s.midi.learn_new()),
        "stop" => with(|s| s.midi.stop_learning()),
        "relearn" => with(|s| s.midi.relearn(arg)),
        "remove" => with(|s| s.midi.remove(arg)),
        "clear" => with(|s| s.midi.clear()),
        "wizard" => {
            let kind = match arg {
                "groups" => WizardKind::Groups,
                "fixtures" => WizardKind::Fixtures,
                _ => WizardKind::Faders,
            };
            let (project, order, plans, selection, fader_count) = context_parts(app);
            let ctx = MidiContext { fixture_order: Some(&order), selection: &selection, selected_id: selection.first().map(String::as_str), plans: &plans, fader_count, ..MidiContext::new(&project) };
            if !with(|s| s.midi.toggle_wizard(kind, &ctx)) {
                say(match kind {
                    WizardKind::Groups => tr("Crée d'abord des groupes (liste Scène › Grouper).", "Create groups first (Scene list › Group)."),
                    _ => tr("Rien à apprendre : ajoute des projecteurs.", "Nothing to learn: add fixtures."),
                });
            }
        }
        _ => {}
    }
    save();
    refresh(app);
}

/// Nom donné au préréglage enregistré.
pub fn save_preset(app: &AppWindow, name: &str) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    with(|s| s.midi.save_user_preset(name));
    save();
    refresh(app);
}

/// Fonction d'une correspondance choisie dans la liste.
pub fn set_kind(app: &AppWindow, id: &str, i: i32) {
    let Some(kind) = TARGET_KINDS.get(i.max(0) as usize).map(|k| k.id) else { return };
    let (project, _, _, selection, _) = context_parts(app);
    let ctx = MidiContext { selection: &selection, selected_id: selection.first().map(String::as_str), ..MidiContext::new(&project) };
    with(|s| {
        let previous = s.midi.all().iter().find(|m| m.id == id).map(|m| m.target.clone()).unwrap_or_default();
        let target = Midi::target_for_kind(kind, &previous, &ctx);
        s.midi.update(id, |m| m.target = target);
    });
    save();
    refresh(app);
}

/// Paramètre d'une correspondance (n°, groupe, projecteur ou commande).
pub fn set_param(app: &AppWindow, id: &str, i: i32) {
    let i = i.max(0) as usize;
    let project = crate::simulator::project();
    let groups: Vec<String> = project.groups.iter().map(|g| g.name.clone()).collect();
    let fixtures: Vec<String> = project.fixtures.iter().map(|f| f.name.clone()).collect();
    with(|s| {
        s.midi.update(id, |m| {
            let kind = m.target.kind.clone();
            if INDEX_KINDS.contains(&kind.as_str()) {
                m.target.index = Some(i as u32 + 1);
            } else if matches!(kind.as_str(), "group" | "groupLevel") {
                m.target.name = groups.get(i).cloned();
            } else if matches!(kind.as_str(), "fixture" | "fixtureLevel") {
                m.target.name = fixtures.get(i).cloned();
            } else if kind == "command" {
                m.target.id = crate::shortcuts::ACTIONS.get(i).map(|a| a.id.to_owned());
            }
        });
    });
    save();
    refresh(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un préréglage intégré : un fader du contrôleur devient le fader 1 de la console, une
    /// touche d'un assistant choisit un projecteur.
    #[test]
    fn controller_of_arklight() {
        let mut midi = Midi::new();
        let preset = MIDI_PRESETS.first().expect("préréglages");
        midi.set_preset(Some(preset.id), None);
        assert!(!midi.all().is_empty());
        let project: arklight_core::Project = serde_json::from_value(json!({
            "name": "t",
            "fixtures": [
                { "id": "f1", "type": "astera.ax9", "name": "A" },
                { "id": "f2", "type": "astera.ax9", "name": "B" }
            ],
            "groups": [], "objects": []
        }))
        .expect("projet");
        let order = fixture_order(&project);
        let sel = vec!["f1".to_string()];
        let ctx = MidiContext { fixture_order: Some(&order), selection: &sel, selected_id: Some("f1"), plans: &[], fader_count: 8, ..MidiContext::new(&project) };
        // assistant « touches → projecteurs » : deux notes apprises, puis la seconde choisit B
        midi.set_preset(None, None);
        assert!(midi.toggle_wizard(WizardKind::Fixtures, &ctx));
        midi.receive(&[0x90, 60, 100], "t", &ctx);
        midi.receive(&[0x80, 60, 0], "t", &ctx);
        midi.receive(&[0x90, 61, 100], "t", &ctx);
        midi.receive(&[0x80, 61, 0], "t", &ctx);
        let actions = midi.receive(&[0x90, 61, 100], "t", &ctx);
        assert!(actions.iter().any(|a| matches!(a, MidiAction::Select { ids, .. } if ids == &vec!["f2".to_string()])), "{actions:?}");
    }
}
