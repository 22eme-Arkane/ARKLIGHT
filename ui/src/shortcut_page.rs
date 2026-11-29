//! Page « Raccourcis clavier » (Édition › Raccourcis clavier…) : chaque action, ses touches,
//! « Modifier » (la prochaine combinaison pressée la remplace), « Retirer », « Par défaut ».

use crate::settings::Settings;
use crate::shortcuts::{ACTIONS, Shortcuts, display};
use crate::{AppWindow, ShortcutRow};
use slint::{ModelRc, VecModel};
use std::rc::Rc;

pub fn shortcuts(settings: &Settings) -> Shortcuts {
    Shortcuts { overrides: settings.shortcuts.clone() }
}

pub fn refresh(app: &AppWindow, settings: &Settings) {
    let s = shortcuts(settings);
    let rows: Vec<ShortcutRow> = ACTIONS
        .iter()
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
