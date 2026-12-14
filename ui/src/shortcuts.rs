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
    a("keyframe.toggle", "Édition", "Poser / retirer une keyframe (opacité, intensité)", &["alt+k"]),
    a("keyframe.prev", "Édition", "Keyframe précédente", &["alt+left"]),
    a("keyframe.next", "Édition", "Keyframe suivante", &["alt+right"]),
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
    a("play.resync", "Lecture", "Recaler sur le temps", &["shift+t"]),
    a("play.blackout", "Lecture", "Noir général", &["b"]),
    a("marker.add", "Lecture", "Ajouter un marqueur", &["m"]),
    r("view.zoom_in", "Affichage", "Zoom avant", &["ctrl+num+", "ctrl+=", "ctrl++"]),
    r("view.zoom_out", "Affichage", "Zoom arrière", &["ctrl+num-", "ctrl+-"]),
    a("view.zoom_fit", "Affichage", "Ajuster le zoom au show", &["shift+z"]),
    a("view.follow", "Affichage", "Suivre la lecture (activer / couper)", &["ctrl+shift+f"]),
    a("view.media", "Affichage", "Panneau Médias", &["ctrl+1"]),
    a("view.effects", "Affichage", "Panneau Effets", &["ctrl+shift+1"]),
    a("view.inspector", "Affichage", "Panneau Réglages", &["ctrl+2"]),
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

// ------------------------------------------------------------------ clavier AZERTY dessiné
// Repris d'ARKLIGHT (`arklight-desktop/src/shortcuts.rs`), avec nos noms de touches (« ctrl+z »,
// « num+ ») et le pavé numérique à droite (Ctrl + / Ctrl − du pavé : zoom).

/// Touche du clavier dessiné : nom de la touche dans nos combinaisons (None : non attribuable ;
/// « mod:ctrl »… : modificateur), inscription, inscription du haut, largeur (en touches), vide.
pub struct Cap {
    pub token: Option<&'static str>,
    pub cap: &'static str,
    pub sub: &'static str,
    pub w: f32,
    pub gap: bool,
}

const fn k(token: &'static str, cap: &'static str, w: f32, sub: &'static str) -> Cap {
    Cap { token: Some(token), cap, sub, w, gap: false }
}

const fn dead(cap: &'static str, w: f32, sub: &'static str) -> Cap {
    Cap { token: None, cap, sub, w, gap: false }
}

const fn gap(w: f32) -> Cap {
    Cap { token: None, cap: "", sub: "", w, gap: true }
}

/// Largeur du clavier dessiné, en touches (bloc principal, flèches, pavé numérique) ; la page
/// la divise par 23.
#[cfg(test)]
pub const KEYBOARD_WIDTH: f32 = 23.0;

/// Rangées du clavier : bloc principal, flèches et pavé numérique à droite.
pub fn keyboard() -> Vec<Vec<Cap>> {
    const LETTERS: [(&str, &str); 26] = [
        ("a", "A"), ("z", "Z"), ("e", "E"), ("r", "R"), ("t", "T"), ("y", "Y"), ("u", "U"), ("i", "I"), ("o", "O"), ("p", "P"),
        ("q", "Q"), ("s", "S"), ("d", "D"), ("f", "F"), ("g", "G"), ("h", "H"), ("j", "J"), ("k", "K"), ("l", "L"), ("m", "M"),
        ("w", "W"), ("x", "X"), ("c", "C"), ("v", "V"), ("b", "B"), ("n", "N"),
    ];
    let letters = |from: usize, to: usize| -> Vec<Cap> { LETTERS[from..to].iter().map(|(t, c)| k(t, c, 1.0, "")).collect() };
    let mut main: Vec<Vec<Cap>> = vec![
        {
            let mut r = vec![k("escape", "Échap", 1.0, ""), gap(1.0)];
            let fs = [("f1", "F1"), ("f2", "F2"), ("f3", "F3"), ("f4", "F4"), ("f5", "F5"), ("f6", "F6"), ("f7", "F7"), ("f8", "F8"), ("f9", "F9"), ("f10", "F10"), ("f11", "F11"), ("f12", "F12")];
            for (i, (t, c)) in fs.into_iter().enumerate() {
                if i == 4 || i == 8 {
                    r.push(gap(0.5));
                }
                r.push(k(t, c, 1.0, ""));
            }
            r
        },
        {
            let mut r = vec![k("²", "²", 1.0, "")];
            for (d, s) in [("1", "&"), ("2", "é"), ("3", "\""), ("4", "'"), ("5", "("), ("6", "-"), ("7", "è"), ("8", "_"), ("9", "ç"), ("0", "à")] {
                r.push(k(d, d, 1.0, s));
            }
            r.extend([k(")", ")", 1.0, "°"), k("=", "=", 1.0, "+"), k("backspace", "Retour", 2.0, "")]);
            r
        },
        {
            let mut r = vec![k("tab", "Tab", 1.5, "")];
            r.extend(letters(0, 10));
            r.extend([dead("^", 1.0, "¨"), k("$", "$", 1.0, "£"), k("enter", "Entrée", 1.5, "")]);
            r
        },
        {
            let mut r = vec![dead("Verr. Maj", 1.75, "")];
            r.extend(letters(10, 20));
            r.extend([k("ù", "ù", 1.0, "%"), k("*", "*", 1.0, "µ"), k("enter", "Entrée", 1.25, "")]);
            r
        },
        {
            let mut r = vec![k("mod:shift", "Maj", 1.25, ""), k("<", "<", 1.0, ">")];
            r.extend(letters(20, 26));
            r.extend([k(",", ",", 1.0, "?"), k(";", ";", 1.0, "."), k(":", ":", 1.0, "/"), k("!", "!", 1.0, "§"), k("mod:shift", "Maj", 2.75, "")]);
            r
        },
        vec![k("mod:ctrl", "Ctrl", 1.5, ""), dead("Win", 1.25, ""), k("mod:alt", "Alt", 1.25, ""), k("space", "Espace", 6.5, ""), dead("Alt Gr", 1.25, ""), dead("Menu", 1.25, ""), k("mod:ctrl", "Ctrl", 2.0, "")],
    ];
    let nav: Vec<Vec<Cap>> = vec![
        vec![gap(3.0)],
        vec![k("insert", "Inser", 1.0, ""), k("home", "Début", 1.0, ""), k("pageup", "Pg ↑", 1.0, "")],
        vec![k("delete", "Suppr", 1.0, ""), k("end", "Fin", 1.0, ""), k("pagedown", "Pg ↓", 1.0, "")],
        vec![gap(3.0)],
        vec![gap(1.0), k("up", "↑", 1.0, ""), gap(1.0)],
        vec![k("left", "←", 1.0, ""), k("down", "↓", 1.0, ""), k("right", "→", 1.0, "")],
    ];
    // pavé numérique : ses chiffres donnent les mêmes combinaisons que ceux du clavier (non attribuables ici)
    let pad: Vec<Vec<Cap>> = vec![
        vec![gap(4.0)],
        vec![dead("Verr. Num", 1.0, ""), k("num/", "/", 1.0, ""), k("num*", "*", 1.0, ""), k("num-", "−", 1.0, "")],
        vec![dead("7", 1.0, ""), dead("8", 1.0, ""), dead("9", 1.0, ""), k("num+", "+", 1.0, "")],
        vec![dead("4", 1.0, ""), dead("5", 1.0, ""), dead("6", 1.0, ""), gap(1.0)],
        vec![dead("1", 1.0, ""), dead("2", 1.0, ""), dead("3", 1.0, ""), k("enter", "Entrée", 1.0, "")],
        vec![dead("0", 2.0, ""), dead(".", 1.0, ""), gap(1.0)],
    ];
    for ((row, n), p) in main.iter_mut().zip(nav).zip(pad) {
        let used: f32 = row.iter().map(|c| c.w).sum();
        row.push(gap(15.0 - used + 0.5));
        row.extend(n);
        row.push(gap(0.5));
        row.extend(p);
    }
    main
}

/// Inscription d'une touche dans la langue de l'interface (le clavier reste AZERTY).
pub fn cap_label(cap: &'static str) -> &'static str {
    let en = match cap {
        "Échap" => "Esc",
        "Entrée" => "Enter",
        "Espace" => "Space",
        "Maj" => "Shift",
        "Inser" => "Ins",
        "Début" => "Home",
        "Suppr" => "Del",
        "Fin" => "End",
        "Retour" => "Backspace",
        "Verr. Maj" => "Caps Lock",
        "Verr. Num" => "Num Lock",
        _ => cap,
    };
    crate::lang::tr(cap, en)
}

/// Combinaison montrée par une touche selon les modificateurs choisis ; None : modificateur,
/// touche non attribuable, ou symbole (Maj en donne un autre caractère, `chord` l'ignore).
pub fn visual_combo(token: &str, ctrl: bool, alt: bool, shift: bool) -> Option<String> {
    if token.starts_with("mod:") {
        return None;
    }
    let symbol = !token.chars().all(char::is_alphanumeric) || token.starts_with("num") && token.len() > 3;
    if shift && symbol {
        return None;
    }
    let mut s = String::new();
    if ctrl {
        s.push_str("ctrl+");
    }
    if alt {
        s.push_str("alt+");
    }
    if shift {
        s.push_str("shift+");
    }
    s.push_str(token);
    Some(s)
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
    fn drawn_keyboard() {
        let rows = keyboard();
        assert_eq!(rows.len(), 6);
        for r in &rows {
            let w: f32 = r.iter().map(|c| c.w).sum();
            assert!(w <= KEYBOARD_WIDTH + 0.01, "rangée trop large : {w}");
        }
        let s = Shortcuts { overrides: BTreeMap::new() };
        // chaque touche par défaut d'une action se trouve sur le clavier dessiné
        let tokens: Vec<&str> = rows.iter().flatten().filter_map(|c| c.token).collect();
        for a in ACTIONS {
            for k in s.keys(a.id) {
                let mut key = k.as_str();
                for p in ["ctrl+", "alt+", "shift+"] {
                    key = key.strip_prefix(p).unwrap_or(key);
                }
                // « + » et « - » : touches d'un clavier QWERTY (sur AZERTY : Maj+= et la touche 6)
                if key != "+" && key != "-" {
                    assert!(tokens.contains(&key), "{k} absente du clavier");
                }
            }
        }
        assert_eq!(visual_combo("z", true, false, true).as_deref(), Some("ctrl+shift+z"));
        assert_eq!(visual_combo("num+", true, false, false).as_deref(), Some("ctrl+num+"));
        assert_eq!(visual_combo(",", false, false, true), None);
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
