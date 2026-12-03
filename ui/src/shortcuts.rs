//! Raccourcis clavier : chaque action du menu a ses touches, réglables (Édition › Raccourcis
//! clavier) et rangées dans les réglages. Par défaut, ceux de FilmCraft (..\artcraft-main,
//! éditeur vidéo : Espace / K, J / L, S pour scinder, Retour arrière / Suppr, Ctrl+Z…), complétés
//! par ceux de Final Cut Pro qui ne les contredisent pas (Maj+Z ajuster, Ctrl + / Ctrl − du pavé
//! numérique pour le zoom, M marqueur) et par les pages façon DaVinci Resolve (Maj+1…9).
//!
//! Les touches sont lues sur les événements de la fenêtre (winit), avant l'interface : une saisie
//! de texte en cours (`Keys.typing`) les laisse passer. Lettres : caractère de la touche (AZERTY
//! respecté : Ctrl+Z est la touche Z) ; chiffres : position (Maj+1 = la touche « & 1 ») ; pavé
//! numérique distingué (`num+`, `num-`).

use slint::winit_030::winit;
use std::collections::BTreeMap;
use winit::event::KeyEvent;
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};

/// Une action et ses touches par défaut. `label` en français (traduit dans l'interface).
pub struct ActionDef {
    pub id: &'static str,
    pub group: &'static str,
    pub label: &'static str,
    pub defaults: &'static [&'static str],
    /// la touche maintenue répète l'action (déplacements, zoom)
    pub repeat: bool,
}

const fn a(id: &'static str, group: &'static str, label: &'static str, defaults: &'static [&'static str]) -> ActionDef {
    ActionDef { id, group, label, defaults, repeat: false }
}
const fn r(id: &'static str, group: &'static str, label: &'static str, defaults: &'static [&'static str]) -> ActionDef {
    ActionDef { id, group, label, defaults, repeat: true }
}

pub const ACTIONS: &[ActionDef] = &[
    a("file.new", "Fichier", "Nouveau projet", &["ctrl+n"]),
    a("file.open", "Fichier", "Ouvrir un projet…", &["ctrl+o"]),
    a("file.save", "Fichier", "Enregistrer", &["ctrl+s"]),
    a("file.save_as", "Fichier", "Enregistrer sous…", &["ctrl+shift+s"]),
    a("file.import", "Fichier", "Importer des médias…", &["ctrl+i"]),
    a("file.quit", "Fichier", "Quitter", &["ctrl+q"]),
    a("edit.undo", "Édition", "Annuler", &["ctrl+z"]),
    a("edit.redo", "Édition", "Rétablir", &["ctrl+shift+z", "ctrl+y"]),
    a("edit.cut", "Édition", "Couper", &["ctrl+x"]),
    a("edit.copy", "Édition", "Copier", &["ctrl+c"]),
    a("edit.paste", "Édition", "Coller à la tête de lecture", &["ctrl+v"]),
    a("edit.duplicate", "Édition", "Dupliquer", &["ctrl+d"]),
    a("edit.delete", "Édition", "Supprimer", &["backspace", "delete"]),
    a("edit.split", "Édition", "Scinder à la tête de lecture", &["s", "ctrl+b"]),
    a("edit.split_left", "Édition", "Scinder et retirer la partie gauche", &["q"]),
    a("edit.split_right", "Édition", "Scinder et retirer la partie droite", &["w"]),
    a("edit.deselect", "Édition", "Tout désélectionner", &["escape"]),
    a("edit.shortcuts", "Édition", "Raccourcis clavier…", &["ctrl+alt+k"]),
    a("play.toggle", "Lecture", "Lecture / pause", &["space", "k"]),
    a("play.stop", "Lecture", "Stop (retour au début)", &["shift+space"]),
    r("play.back", "Lecture", "Reculer d'une mesure", &["j"]),
    r("play.forward", "Lecture", "Avancer d'une mesure", &["l"]),
    r("play.step_back", "Lecture", "Reculer d'un temps", &["left"]),
    r("play.step_forward", "Lecture", "Avancer d'un temps", &["right"]),
    r("play.jump_back", "Lecture", "Reculer de 4 mesures", &["shift+left"]),
    r("play.jump_forward", "Lecture", "Avancer de 4 mesures", &["shift+right"]),
    a("play.start", "Lecture", "Aller au début", &["home", "enter"]),
    a("play.end", "Lecture", "Aller à la fin", &["end"]),
    a("play.prev_marker", "Lecture", "Marqueur précédent", &["up"]),
    a("play.next_marker", "Lecture", "Marqueur suivant", &["down"]),
    a("play.tap", "Lecture", "Tap tempo", &["t"]),
    a("play.blackout", "Lecture", "Noir général", &["b"]),
    a("marker.add", "Lecture", "Ajouter un marqueur", &["m"]),
    r("view.zoom_in", "Affichage", "Zoom avant", &["ctrl+num+", "ctrl+=", "ctrl++"]),
    r("view.zoom_out", "Affichage", "Zoom arrière", &["ctrl+num-", "ctrl+-"]),
    a("view.zoom_fit", "Affichage", "Ajuster le zoom au show", &["shift+z"]),
    a("view.follow", "Affichage", "Suivre la lecture (activer / couper)", &["ctrl+shift+f"]),
    a("view.media", "Affichage", "Panneau Médias", &["ctrl+1"]),
    a("view.effects", "Affichage", "Panneau Effets", &["ctrl+shift+1"]),
    a("view.inspector", "Affichage", "Inspecteur", &["ctrl+2"]),
    a("view.monitors", "Affichage", "Moniteurs (aperçu, sortie)", &["ctrl+3"]),
    a("view.video_output", "Affichage", "Sortie vidéo", &["ctrl+4"]),
    a("view.masters", "Affichage", "Masters", &["ctrl+5"]),
    a("view.console", "Affichage", "Console (faders, MIDI)", &["ctrl+6"]),
    a("view.assistant", "Affichage", "Assistant IA", &["ctrl+7"]),
    a("view.fullscreen", "Affichage", "Plein écran (simulateur)", &["f11"]),
    a("view.camera", "Affichage", "Voir par la caméra (simulateur)", &["c"]),
    a("setlist.prev", "Setlist", "Morceau précédent", &["ctrl+alt+left"]),
    a("setlist.next", "Setlist", "Morceau suivant", &["ctrl+alt+right"]),
    a("setlist.new", "Setlist", "Nouveau morceau (même plateau)", &[]),
    a("page.projects", "Pages", "Projets", &["shift+1"]),
    a("page.media", "Pages", "Médias", &["shift+2"]),
    a("page.timeline", "Pages", "Timeline", &["shift+3"]),
    a("page.live", "Pages", "Live", &["shift+4"]),
    a("page.sequencer", "Pages", "Séquenceur", &["shift+5"]),
    a("page.light", "Pages", "Lumière", &["shift+6"]),
    a("page.mapping", "Pages", "Mapping", &["shift+7"]),
    a("page.simulator", "Pages", "Simulateur", &["shift+8"]),
    a("page.outputs", "Pages", "Sorties et liaisons (Réglages)", &["shift+9"]),
    a("page.settings", "Pages", "Réglages", &["ctrl+,"]),
];

pub fn def(id: &str) -> Option<&'static ActionDef> {
    ACTIONS.iter().find(|a| a.id == id)
}

/// Touches de chaque action : celles par défaut, remplacées par celles des réglages.
pub struct Shortcuts {
    pub overrides: BTreeMap<String, Vec<String>>,
}

impl Shortcuts {
    pub fn keys(&self, id: &str) -> Vec<String> {
        match self.overrides.get(id) {
            Some(k) => k.clone(),
            None => def(id).map(|d| d.defaults.iter().map(|s| s.to_string()).collect()).unwrap_or_default(),
        }
    }

    /// Action liée à cette combinaison.
    pub fn action_for(&self, chord: &str) -> Option<&'static ActionDef> {
        ACTIONS.iter().find(|a| self.keys(a.id).iter().any(|k| k == chord))
    }

    /// Donne `chord` à `id` (seule touche de l'action) ; la retire de l'action qui l'avait.
    pub fn assign(&mut self, id: &str, chord: &str) {
        for other in ACTIONS {
            if other.id != id {
                let keys = self.keys(other.id);
                if keys.iter().any(|k| k == chord) {
                    self.overrides.insert(other.id.to_string(), keys.into_iter().filter(|k| k != chord).collect());
                }
            }
        }
        self.overrides.insert(id.to_string(), vec![chord.to_string()]);
    }

    pub fn clear(&mut self, id: &str) {
        self.overrides.insert(id.to_string(), Vec::new());
    }

    pub fn reset(&mut self, id: &str) {
        self.overrides.remove(id);
    }
}

/// Combinaison d'une touche pressée (« ctrl+shift+z », « num+ », « space »), `None` pour une
/// touche de modification seule.
pub fn chord(event: &KeyEvent, mods: ModifiersState) -> Option<String> {
    use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
    let mut name: Option<String> = None;
    let mut symbol = false;
    if let PhysicalKey::Code(code) = event.physical_key {
        name = match code {
            KeyCode::NumpadAdd => Some("num+".into()),
            KeyCode::NumpadSubtract => Some("num-".into()),
            KeyCode::NumpadMultiply => Some("num*".into()),
            KeyCode::NumpadDivide => Some("num/".into()),
            KeyCode::NumpadEnter => Some("enter".into()),
            KeyCode::Digit0 => Some("0".into()),
            KeyCode::Digit1 => Some("1".into()),
            KeyCode::Digit2 => Some("2".into()),
            KeyCode::Digit3 => Some("3".into()),
            KeyCode::Digit4 => Some("4".into()),
            KeyCode::Digit5 => Some("5".into()),
            KeyCode::Digit6 => Some("6".into()),
            KeyCode::Digit7 => Some("7".into()),
            KeyCode::Digit8 => Some("8".into()),
            KeyCode::Digit9 => Some("9".into()),
            _ => None,
        };
    }
    if name.is_none() {
        name = match event.key_without_modifiers() {
            Key::Named(n) => Some(
                match n {
                    NamedKey::Space => "space",
                    NamedKey::Enter => "enter",
                    NamedKey::Escape => "escape",
                    NamedKey::Backspace => "backspace",
                    NamedKey::Delete => "delete",
                    NamedKey::Tab => "tab",
                    NamedKey::ArrowLeft => "left",
                    NamedKey::ArrowRight => "right",
                    NamedKey::ArrowUp => "up",
                    NamedKey::ArrowDown => "down",
                    NamedKey::Home => "home",
                    NamedKey::End => "end",
                    NamedKey::PageUp => "pageup",
                    NamedKey::PageDown => "pagedown",
                    NamedKey::Insert => "insert",
                    NamedKey::F1 => "f1",
                    NamedKey::F2 => "f2",
                    NamedKey::F3 => "f3",
                    NamedKey::F4 => "f4",
                    NamedKey::F5 => "f5",
                    NamedKey::F6 => "f6",
                    NamedKey::F7 => "f7",
                    NamedKey::F8 => "f8",
                    NamedKey::F9 => "f9",
                    NamedKey::F10 => "f10",
                    NamedKey::F11 => "f11",
                    NamedKey::F12 => "f12",
                    _ => return None,
                }
                .to_string(),
            ),
            Key::Character(c) => {
                let c = c.to_lowercase();
                symbol = !c.chars().all(|ch| ch.is_alphanumeric());
                Some(c)
            }
            _ => None,
        };
    }
    let name = name?;
    let mut out = String::new();
    if mods.control_key() {
        out.push_str("ctrl+");
    }
    if mods.alt_key() {
        out.push_str("alt+");
    }
    // Maj fait partie des symboles (« + » est Maj+= sur un clavier AZERTY) : ignorée pour eux
    if mods.shift_key() && !symbol {
        out.push_str("shift+");
    }
    out.push_str(&name);
    Some(out)
}

/// Combinaison affichée (« Ctrl+Maj+Z », « Ctrl+Pavé + »).
pub fn display(chord: &str) -> String {
    let mut rest = chord;
    let mut parts: Vec<String> = Vec::new();
    for (prefix, label) in [("ctrl+", "Ctrl"), ("alt+", "Alt"), ("shift+", "Maj")] {
        if let Some(r) = rest.strip_prefix(prefix) {
            parts.push(label.to_string());
            rest = r;
        }
    }
    let key = match rest {
        "space" => "Espace".to_string(),
        "enter" => "Entrée".to_string(),
        "escape" => "Échap".to_string(),
        "backspace" => "Retour arrière".to_string(),
        "delete" => "Suppr".to_string(),
        "tab" => "Tab".to_string(),
        "left" => "←".to_string(),
        "right" => "→".to_string(),
        "up" => "↑".to_string(),
        "down" => "↓".to_string(),
        "home" => "Début".to_string(),
        "end" => "Fin".to_string(),
        "pageup" => "Page préc.".to_string(),
        "pagedown" => "Page suiv.".to_string(),
        k if k.starts_with("num") && k.len() > 3 => format!("Pavé {}", &k[3..]),
        k => k.to_uppercase(),
    };
    parts.push(key);
    parts.join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_have_no_conflicts() {
        let s = Shortcuts { overrides: BTreeMap::new() };
        let mut seen = std::collections::HashMap::new();
        for a in ACTIONS {
            for k in s.keys(a.id) {
                assert!(seen.insert(k.clone(), a.id).is_none(), "{k} pris deux fois");
            }
        }
        assert_eq!(s.action_for("ctrl+num+").map(|a| a.id), Some("view.zoom_in"));
        assert_eq!(s.action_for("backspace").map(|a| a.id), Some("edit.delete"));
        assert_eq!(display("ctrl+num+"), "Ctrl+Pavé +");
        assert_eq!(display("ctrl+shift+z"), "Ctrl+Maj+Z");
    }

    #[test]
    fn assigning_moves_the_key() {
        let mut s = Shortcuts { overrides: BTreeMap::new() };
        s.assign("play.tap", "k");
        assert_eq!(s.action_for("k").map(|a| a.id), Some("play.tap"));
        assert_eq!(s.keys("play.toggle"), vec!["space".to_string()]);
        s.reset("play.tap");
        assert_eq!(s.keys("play.tap"), vec!["t".to_string()]);
    }
}
