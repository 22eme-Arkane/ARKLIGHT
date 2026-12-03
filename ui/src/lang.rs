//! Langue de l'interface pour les textes écrits côté Rust (`@tr` ne sert que dans les `.slint`).

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// Langue choisie au lancement (« en » : anglais, sinon français).
pub fn set(language: &str) {
    ENGLISH.store(language == "en", Ordering::Relaxed);
}

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Texte français ou anglais selon la langue de l'interface.
pub fn tr(fr: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { fr }
}

/// Traduction anglaise d'un texte français venu des données d'ARKLIGHT (bibliothèque, supports,
/// accessoires), avec le dictionnaire d'ARKLIGHT (`ui/data/arklight-en.json`) ; le texte
/// lui-même s'il est inconnu.
pub fn english_text(fr: &str) -> String {
    use std::sync::OnceLock;
    static DICT: OnceLock<serde_json::Map<String, serde_json::Value>> = OnceLock::new();
    let d = DICT.get_or_init(|| serde_json::from_str(include_str!("../data/arklight-en.json")).unwrap_or_default());
    d.get(fr).and_then(serde_json::Value::as_str).map_or_else(|| fr.to_owned(), str::to_owned)
}

/// Texte des données d'ARKLIGHT dans la langue de l'interface.
pub fn t(fr: &str) -> String {
    if english() { english_text(fr) } else { fr.to_owned() }
}
