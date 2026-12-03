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
    /// tailles des panneaux (points) et masters affichés : mémorisés d'une séance à l'autre
    #[serde(default = "left_width")]
    pub left_width: f32,
    #[serde(default = "insp_width")]
    pub insp_width: f32,
    #[serde(default = "monitors_height")]
    pub monitors_height: f32,
    #[serde(default = "yes")]
    pub masters: bool,
    #[serde(default = "yes")]
    pub monitors: bool,
    /// console (faders des pistes) ouverte
    #[serde(default)]
    pub console: bool,
    /// panneau de l'assistant IA ouvert
    #[serde(default)]
    pub assistant: bool,
    /// version dont la fenêtre « Nouveautés » a été écartée (« Ne plus afficher… »)
    #[serde(default)]
    pub news_seen: String,
    /// page Simulateur : panneau de gauche ouvert, choix de la bibliothèque et de la liste Scène
    #[serde(default = "yes")]
    pub sim_left: bool,
    #[serde(default)]
    pub sim_panels: crate::sim_panels::Prefs,
    /// page Simulateur : inspecteur ouvert
    #[serde(default = "yes")]
    pub sim_right: bool,
}

fn left_width() -> f32 {
    280.0
}

fn insp_width() -> f32 {
    320.0
}

fn monitors_height() -> f32 {
    280.0
}

fn yes() -> bool {
    true
}

/// Dossier des réglages (réglages, assistant IA…).
pub fn dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(dir_name()))
}

fn path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(dir_name()).join("settings.json"))
}

/// Dossier des réglages : celui de la version en service, ou un dossier à part pour une
/// interface d'essai (port de commandes changé par `ARKLIGHT_LIVE_PORT`) : les essais ne touchent
/// jamais aux réglages de l'utilisateur.
fn dir_name() -> String {
    if crate::engine_link::port() == arklight_live_protocol::PORT { APP_DIR.to_string() } else { format!("{APP_DIR} (essai)") }
}

impl Settings {
    /// Réglages enregistrés ; fichier absent ou abîmé : réglages par défaut.
    pub fn load() -> Settings {
        // fichier absent : « {} » lu comme un fichier vide, pour que les valeurs par défaut des
        // champs (panneaux ouverts…) s'appliquent, et pas celles de `Default` (tout à faux)
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_else(|| "{}".into());
        serde_json::from_str(&text).or_else(|_| serde_json::from_str("{}")).unwrap_or_default()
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

#[cfg(test)]
mod tests {
    #[test]
    fn panels_are_open_without_a_settings_file() {
        let s: super::Settings = serde_json::from_str("{}").unwrap_or_default();
        assert!(s.left_panel && s.inspector && s.video_output);
    }
}
