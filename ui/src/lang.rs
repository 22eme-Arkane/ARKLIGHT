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
