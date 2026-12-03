//! Fenêtre « Nouveautés » : ce qui change à chaque version (`ui/notes/nouveautes_fr.md` et
//! `whats_new_en.md`, lus par `arkane_common::news`). Ouverte au lancement tant que « Ne plus
//! afficher jusqu'à la prochaine version » n'est pas cochée pour cette version ; Fichier ›
//! Nouveautés de la version la rouvre. À CHAQUE version : écrire l'entrée FR et EN.

use crate::{AppWindow, NewsEntry, NewsLine};
use arkane_common::news::{date_text, lines, parse};
use slint::{ModelRc, VecModel};

const FR: &str = include_str!("../notes/nouveautes_fr.md");
const EN: &str = include_str!("../notes/whats_new_en.md");

/// Les nouveautés dans la langue de l'interface.
pub fn entries(english: bool) -> ModelRc<NewsEntry> {
    let list: Vec<NewsEntry> = parse(if english { EN } else { FR })
        .into_iter()
        .map(|(v, d, body)| NewsEntry {
            version: v.into(),
            date: date_text(&d, english).into(),
            lines: ModelRc::new(VecModel::from(lines(&body).into_iter().map(|(kind, text)| NewsLine { kind: kind.into(), text: text.into() }).collect::<Vec<_>>())),
        })
        .collect();
    ModelRc::new(VecModel::from(list))
}

/// Ouvre la fenêtre.
pub fn open(app: &AppWindow) {
    app.set_news_entries(entries(app.get_language() == "en"));
    app.set_news_hide(false);
    app.set_news_open(true);
}

/// Au lancement : ouverte si cette version n'a pas encore été écartée.
pub fn at_start(app: &AppWindow, seen: &str) {
    if seen != env!("CARGO_PKG_VERSION") {
        open(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La version en cours est en tête des nouveautés, en français et en anglais.
    #[test]
    fn current_version_on_top() {
        for text in [FR, EN] {
            let v = parse(text);
            assert_eq!(v.first().map(|e| e.0.as_str()), Some(env!("CARGO_PKG_VERSION")), "la version en cours en tête des nouveautés");
            let l = lines(&v[0].2);
            assert_eq!(l[0].0, "lead");
            assert!(l.iter().filter(|x| x.0 == "li").count() >= 5);
            assert!(l.iter().all(|x| !x.1.contains("**")));
        }
        assert_eq!(parse(FR).len(), parse(EN).len(), "mêmes versions en français et en anglais");
    }
}
