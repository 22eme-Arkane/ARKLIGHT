//! Protocole entre l'interface (`arklight-live`) et le moteur (`arklight-live-engine`).
//!
//! Socket TCP locale (127.0.0.1, port [`PORT`]), un message JSON par ligne (UTF-8, `\n`).
//! L'interface envoie des [`Command`], le moteur répond par des [`Message`]. Détails et
//! exemples : `docs/PROTOCOLE.md`.
//!
//! Toute commande qui agit sur le show passe par une [`Action`] : la souris, le clavier, et plus
//! tard le MIDI, l'OSC ou la tablette produisent les mêmes actions.

pub mod show;

use serde::{Deserialize, Serialize};
pub use show::Show;

/// Version du protocole : changée à chaque modification incompatible.
pub const PROTOCOL_VERSION: u32 = 2;
/// Port TCP du moteur (sur 127.0.0.1 seulement).
pub const PORT: u16 = 47810;
/// Taille maximale d'une ligne : au-delà, la ligne est ignorée (protège le moteur).
pub const MAX_LINE: usize = 64 * 1024;

/// Ce qu'on peut faire au show. Même liste pour tous les contrôleurs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// lecture depuis la position actuelle
    Play,
    /// arrêt sur place (la lumière reste figée)
    Pause,
    /// lecture ↔ pause
    TogglePlay,
    /// arrêt et retour au début (001.1.1)
    Stop,
    /// tempo (20 à 300 BPM ; les valeurs hors plage sont ramenées dans la plage)
    SetBpm { bpm: f64 },
    /// ajoute `delta` au tempo
    NudgeBpm { delta: f64 },
    /// tap tempo : un appui par temps
    Tap,
    /// noir général lumière (la vidéo continue)
    SetBlackout { on: bool },
    /// place la tête de lecture (en temps depuis le début), sans changer lecture / pause
    Seek { beat: f64 },
    /// source du tempo : horloge interne (avec tap) ou MIDI clock reçue
    SetClockSource { source: ClockSource },
}

/// D'où vient le tempo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockSource {
    #[default]
    Internal,
    MidiClock,
}

/// Message de l'interface vers le moteur.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// premier message d'un client
    Hello { client: String, version: String, protocol: u32 },
    /// une action sur le show
    Action { action: Action },
    /// demande un état complet tout de suite (sinon envoyé ~30 fois par seconde)
    GetState,
    /// nouveau show à jouer : le moteur le prépare à côté puis bascule (réponse `show_loaded`)
    SetShow { show: Box<Show> },
    /// demande le show en cours (réponse `show`)
    GetShow,
    /// MIDI learn : le prochain bouton touché déclenchera cette action (`None` : annuler) ;
    /// la correspondance est ajoutée au show (nouvelle version du show)
    MidiLearn { action: Option<show::ControlAction> },
    /// oublie la correspondance MIDI de cette action
    MidiForget { action: show::ControlAction },
    /// arrête le moteur (refusé pendant la lecture, sauf `force`)
    Quit {
        #[serde(default)]
        force: bool,
    },
}

/// Message du moteur vers l'interface.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "msg", rename_all = "snake_case")]
pub enum Message {
    Hello { engine: String, version: String, protocol: u32 },
    State(EngineState),
    /// le show en cours (réponse à `get_show`)
    Show { show: Box<Show> },
    /// résultat de `set_show` : `errors` vide si le show joue
    ShowLoaded { ok: bool, errors: Vec<String> },
    /// commande refusée ou illisible ; le moteur continue
    Error { message: String },
}

/// État du moteur, envoyé en continu à chaque client.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EngineState {
    pub playing: bool,
    pub bpm: f64,
    /// temps écoulés depuis le début (fractionnaire)
    pub beats: f64,
    /// position musicale, à partir de 1
    pub bar: u32,
    pub beat: u32,
    pub step: u32,
    pub blackout: bool,
    /// nom du show en cours et compteur de versions (change à chaque show chargé)
    pub show_name: String,
    pub show_rev: u64,
    /// secondes depuis le démarrage du moteur
    pub uptime: f64,
    pub dmx: DmxState,
    pub video: VideoState,
    #[serde(default)]
    pub clock_source: ClockSource,
    #[serde(default)]
    pub midi: MidiState,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MidiState {
    /// entrées MIDI ouvertes
    pub devices: Vec<String>,
    /// MIDI clock reçue en ce moment, et son tempo
    pub clock_present: bool,
    pub clock_bpm: f64,
    /// MIDI learn en attente d'un bouton
    #[serde(default)]
    pub learning: Option<show::ControlAction>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DmxState {
    /// destination Art-Net (« 255.255.255.255:6454 »…)
    pub target: String,
    pub universe: u16,
    /// projecteur patché (« Astera AX9 PowerPAR · mode DIM RGB · adr. 1 »)
    pub fixture: String,
    /// trames envoyées par seconde (mesure)
    pub rate: f64,
    pub packets: u64,
    pub send_errors: u64,
    /// trames parties en retard de plus d'une période
    pub late_ticks: u64,
    /// plus grand retard d'une trame, en millisecondes
    pub max_late_ms: f64,
    /// valeur du gradateur du PAR (0..1), pour l'affichage
    pub level: f64,
    pub last_error: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VideoState {
    /// sortie active (fenêtre ouverte et carte graphique prête)
    pub running: bool,
    /// écran et taille de sortie (« Écran 2 · 1920×1080 »)
    pub output: String,
    /// carte graphique
    pub gpu: String,
    /// clip chargé (nom de fichier) et son format (« Hap1 1920×1080 · 30 i/s · 240 images »)
    pub clip: String,
    pub clip_info: String,
    /// images affichées par seconde (mesure)
    pub fps: f64,
    pub frames: u64,
    /// images pas prêtes à temps (dernière image conservée)
    pub late_frames: u64,
    /// couches vidéo visibles en ce moment (0 : aucun clip à cet endroit de la timeline)
    #[serde(default)]
    pub layers: u32,
    /// sortie réduite ou masquée : plus rien n'est affiché (et nombre de fois où c'est arrivé)
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub hidden_count: u64,
    pub last_error: String,
}

/// Encode un message sur une ligne (sans le `\n`).
pub fn encode<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|e| format!("{{\"msg\":\"error\",\"message\":\"encodage : {e}\"}}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_format() {
        let c = Command::Action { action: Action::SetBpm { bpm: 128.0 } };
        let s = encode(&c);
        assert_eq!(s, r#"{"cmd":"action","action":{"type":"set_bpm","bpm":128.0}}"#);
        assert_eq!(serde_json::from_str::<Command>(&s).ok(), Some(c));
        assert_eq!(serde_json::from_str::<Command>(r#"{"cmd":"quit"}"#).ok(), Some(Command::Quit { force: false }));
        let seek = encode(&Command::Action { action: Action::Seek { beat: 16.0 } });
        assert_eq!(seek, r#"{"cmd":"action","action":{"type":"seek","beat":16.0}}"#);
        let set = Command::SetShow { show: Box::new(Show::demo(None, 120.0)) };
        assert_eq!(serde_json::from_str::<Command>(&encode(&set)).ok(), Some(set));
    }

    #[test]
    fn state_roundtrip() {
        let m = Message::State(EngineState { playing: true, bpm: 124.0, bar: 3, beat: 2, step: 1, ..Default::default() });
        let s = encode(&m);
        assert_eq!(serde_json::from_str::<Message>(&s).ok(), Some(m));
    }
}
