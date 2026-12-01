//! Réglages de l'interface mémorisés d'une session à l'autre (langue, apparence), dans
//! `%APPDATA%\ARKLIGHT LIVE\settings.json`, comme les réglages d'ARKLIGHT.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Dossier des réglages (un seul endroit à changer lors du passage au nom « ARKLIGHT »).
pub const APP_DIR: &str = "ARKLIGHT LIVE";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// « fr » ou « en » ; absent : langue du système
    #[serde(default)]
    pub language: Option<String>,
    /// apparence Studio clair (sinon Resolve, sombre)
    #[serde(default)]
    pub light: bool,
    /// projets récents (chemins des shows), le plus récent d'abord
    #[serde(default)]
    pub recent: Vec<String>,
    /// raccourcis clavier changés (action → touches) ; les autres gardent leurs touches par défaut
    #[serde(default)]
    pub shortcuts: std::collections::BTreeMap<String, Vec<String>>,
    /// panneaux repliables : gauche (médias / effets), inspecteur
    #[serde(default = "yes")]
    pub left_panel: bool,
    #[serde(default = "yes")]
    pub inspector: bool,
    /// fenêtre de sortie vidéo du moteur (Affichage → Sortie vidéo) ; coupée, le moteur rend
    /// quand même l'image pour les moniteurs
    #[serde(default = "yes")]
    pub video_output: bool,
}

fn yes() -> bool {
    true
}

fn path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(APP_DIR).join("settings.json"))
}

impl Settings {
    /// Réglages enregistrés ; fichier absent ou abîmé : réglages par défaut.
    pub fn load() -> Settings {
        path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Enregistre (écriture dans un fichier temporaire puis remplacement : jamais de fichier à moitié écrit).
    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let Ok(json) = serde_json::to_string_pretty(self) else { return };
        let tmp = p.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}
