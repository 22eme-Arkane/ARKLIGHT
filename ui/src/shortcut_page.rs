//! Page « Raccourcis clavier » (Édition › Raccourcis clavier…) : chaque action, ses touches,
//! « Modifier » (la prochaine combinaison pressée la remplace), « Retirer », « Par défaut ».
//! Au-dessus, le clavier AZERTY dessiné d'ARKLIGHT : touches prises en couleur avec leur action,
//! Ctrl / Alt / Maj pour voir celles prises avec ce modificateur, clic sur une touche : ses actions.

use crate::settings::Settings;
use crate::lang::tr;
use crate::shortcuts::{ACTIONS, Shortcuts, cap_label, display, keyboard, visual_combo};
use crate::{AppWindow, KbKey, ShortcutRow};
use slint::{ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

/// Clavier dessiné : modificateurs choisis (Ctrl, Alt, Maj) et combinaison choisie (filtre).
#[derive(Default)]
struct Kb {
    mods: [bool; 3],
    picked: Option<String>,
}

thread_local! {
    static KB: RefCell<Kb> = RefCell::new(Kb::default());
}

pub fn shortcuts(settings: &Settings) -> Shortcuts {
    Shortcuts { overrides: settings.shortcuts.clone() }
}

pub fn refresh(app: &AppWindow, settings: &Settings) {
    let s = shortcuts(settings);
    let ([ctrl, alt, shift], picked) = KB.with(|k| {
        let k = k.borrow();
        (k.mods, k.picked.clone())
    });
    let mut keys = Vec::new();
    for (row, caps) in keyboard().into_iter().enumerate() {
        let mut x = 0.0f32;
        for c in caps {
            if !c.gap {
                let token = c.token.unwrap_or("");
                let is_mod = token.starts_with("mod:");
                let mod_on = match token {
                    "mod:ctrl" => ctrl,
                    "mod:alt" => alt,
                    "mod:shift" => shift,
                    _ => false,
                };
                let combo = c.token.and_then(|t| visual_combo(t, ctrl, alt, shift));
                let actions: Vec<&str> = combo.as_deref().map_or_else(Vec::new, |k| ACTIONS.iter().filter(|a| s.keys(a.id).iter().any(|x| x == k)).map(|a| a.label).collect());
                let label = cap_label(c.cap);
                let tip = if c.token.is_none() {
                    tr("Touche non attribuable", "Key not assignable").to_owned()
                } else if is_mod {
                    if crate::lang::english() { format!("{label}: click to see the keys taken with {label}") } else { format!("{label} : clic pour voir les touches prises avec {label}") }
                } else if let Some(k) = &combo {
                    format!("{} : {}", display(k), if actions.is_empty() { tr("libre", "free").to_owned() } else { actions.join(", ") })
                } else {
                    tr("Avec Maj, cette touche donne un autre caractère", "With Shift, this key gives another character").to_owned()
                };
                keys.push(KbKey {
                    row: row as i32,
                    x,
                    w: c.w,
                    cap: label.into(),
                    sub: c.sub.into(),
                    bound: !actions.is_empty(),
                    action: actions.first().map(|a| a.trim_end_matches('…')).unwrap_or_default().into(),
                    dead: c.token.is_none(),
                    is_mod,
                    mod_on,
                    picked: combo.is_some() && combo == picked,
                    token: (if is_mod { token.to_owned() } else { combo.clone().unwrap_or_default() }).into(),
                    tip: tip.into(),
                });
            }
            x += c.w;
        }
    }
    app.set_kb_keys(ModelRc::from(Rc::new(VecModel::from(keys))));
    app.set_kb_picked(picked.as_deref().map(display).unwrap_or_default().into());
    let rows: Vec<ShortcutRow> = ACTIONS
        .iter()
        .filter(|a| picked.as_ref().is_none_or(|k| s.keys(a.id).iter().any(|x| x == k)))
        .map(|a| ShortcutRow {
            id: a.id.into(),
            group: a.group.into(),
            label: a.label.into(),
            keys: s.keys(a.id).iter().map(|k| display(k)).collect::<Vec<_>>().join("   ·   ").into(),
            custom: settings.shortcuts.contains_key(a.id),
        })
        .collect();
    app.set_shortcut_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
}

/// Retirer, rétablir une action ou tout rétablir.
pub fn edit(app: &AppWindow, settings: &mut Settings, what: &str, id: &str) {
    let mut s = shortcuts(settings);
    match what {
        "clear" => s.clear(id),
        "reset" => s.reset(id),
        "reset_all" => s.overrides.clear(),
        // clavier dessiné : modificateur (« mod:ctrl ») ou combinaison choisie (filtre) ; "" : aucun
        "kb" => KB.with(|k| {
            let mut k = k.borrow_mut();
            match id {
                "mod:ctrl" => k.mods[0] = !k.mods[0],
                "mod:alt" => k.mods[1] = !k.mods[1],
                "mod:shift" => k.mods[2] = !k.mods[2],
                "" => k.picked = None,
                combo => k.picked = if k.picked.as_deref() == Some(combo) { None } else { Some(combo.to_owned()) },
            }
        }),
        _ => {}
    }
    settings.shortcuts = s.overrides;
    settings.save();
    refresh(app, settings);
}

/// Combinaison pressée pendant « Modifier » : donnée à l'action.
pub fn captured(app: &AppWindow, settings: &mut Settings, id: &str, chord: &str) {
    let mut s = shortcuts(settings);
    s.assign(id, chord);
    settings.shortcuts = s.overrides;
    settings.save();
    refresh(app, settings);
}
