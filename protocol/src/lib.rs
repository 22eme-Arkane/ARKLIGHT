//! Protocole entre l'interface (`arklight-live`) et le moteur (`arklight-live-engine`).
//!
//! Socket TCP locale (127.0.0.1, port [`PORT`]), un message JSON par ligne (UTF-8, `\n`).
//! L'interface envoie des [`Command`], le moteur répond par des [`Message`]. Détails et
//! exemples : `docs/PROTOCOLE.md`.
//!
//! Toute commande qui agit sur le show passe par une [`Action`] : la souris, le clavier, et plus
//! tard le MIDI, l'OSC ou la tablette produisent les mêmes actions.

pub mod anim;
pub mod lighting;
pub mod mapping;
pub mod show;

use serde::{Deserialize, Serialize};
pub use show::Show;

/// Version du protocole : changée à chaque modification incompatible.
pub const PROTOCOL_VERSION: u32 = 3;
/// Port TCP du moteur (sur 127.0.0.1 seulement).
pub const PORT: u16 = 47810;

/// Pistes vidéo composées par le moteur (couches) : autant que de pistes suivies par le Live.
pub const MAX_VIDEO_TRACKS: usize = 16;
/// Taille maximale d'une ligne : au-delà, la ligne est ignorée (protège le moteur).
pub const MAX_LINE: usize = 8 * 1024 * 1024;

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
    /// recale sur le temps : l'instant présent devient le début de la mesure la plus proche (le
    /// premier pas du séquenceur et les lancements quantifiés retombent sur la musique, retour du
    /// 13/12 : après un changement de morceau, le premier pas n'était plus sur le premier temps)
    Resync,
    /// noir général lumière (la vidéo continue)
    SetBlackout { on: bool },
    /// place la tête de lecture (en temps depuis le début), sans changer lecture / pause
    Seek { beat: f64 },
    /// source du tempo : horloge interne (avec tap), MIDI clock reçue ou session Ableton Link
    SetClockSource { source: ClockSource },

    // ── grille live (tous les lancements sont quantifiés, voir `Show::quantize`) ──
    /// lance une case de la grille sur sa piste (démarre la lecture si besoin)
    LaunchSlot { slot: String },
    /// lance toutes les cases d'une scène ; les pistes sans case dans la scène s'arrêtent
    LaunchScene { scene: String },
    /// arrête la piste (elle ne joue plus rien, ni grille ni timeline)
    StopTrack { track: String },
    /// arrête toutes les pistes
    StopAll,
    /// séquenceur : joue ce pattern (identifiant ; aucun : arrêté), tout de suite ou à la
    /// prochaine division de la quantification
    SetSequencer {
        pattern: Option<String>,
        #[serde(default)]
        quantized: bool,
    },
    /// rend la piste (ou toutes les pistes) à la timeline
    ReturnToTimeline {
        #[serde(default)]
        track: Option<String>,
    },
    /// quantification des lancements (enregistrée dans le show)
    SetQuantize { quantize: show::Quantize },

    // ── masters ──
    /// master vidéo (opacité générale) ou lumière (intensité générale), 0..1
    SetMaster { master: Master, value: f64 },
    /// programmeur (ligne de commande lumière, comme sur une console) : ces projecteurs prennent
    /// ce niveau et / ou cette couleur par-dessus le show, jusqu'à `clear_programmer`
    SetProgrammer {
        fixtures: Vec<String>,
        #[serde(default)]
        level: Option<f64>,
        #[serde(default)]
        color: Option<[f64; 3]>,
        /// position des lyres [pan, tilt] 0..1
        #[serde(default)]
        position: Option<[f64; 2]>,
    },
    /// rend tous les projecteurs au show (programmeur et console)
    ClearProgrammer,
    /// console canal par canal (simulateur, comme dans ARKLIGHT) : ces projecteurs, tous du même
    /// modèle et du même mode, reçoivent ces valeurs, une par canal de leur mode (16 bits pour les
    /// canaux fins), par-dessus le show et le programmeur, jusqu'à `release_console`
    SetConsole { fixtures: Vec<String>, values: Vec<u16> },
    /// rend ces projecteurs au show (vide : tous)
    ReleaseConsole {
        #[serde(default)]
        fixtures: Vec<String>,
    },
    /// lance une macro du show (ses pas, chacun après son attente)
    RunMacro { id: String },
    /// abandonne les pas de macro encore en attente
    StopMacros,
    /// niveau d'une piste (console) : opacité d'une piste vidéo, intensité d'une piste lumière,
    /// 0..1 (1 par défaut ; pas enregistré dans le show, comme les masters)
    SetTrackLevel { track: String, value: f64 },
    /// strobe général, tant qu'il est maintenu
    SetStrobe { on: bool },
    /// flash général (plein feu blanc), tant qu'il est maintenu
    SetFlash { on: bool },

    /// enregistre la performance live dans la timeline (à l'arrêt de l'enregistrement)
    SetRecord { on: bool },
    /// mire de calage du mapping sur toutes les sorties (grille, bords, couleur par surface)
    SetTestPattern { on: bool },
    /// entrée audio (analyse : niveaux, basses / médiums / aigus, tempo) ; `device` : numéro
    /// de l'entrée (absent : entrée par défaut)
    SetAudioInput {
        on: bool,
        #[serde(default)]
        device: Option<u32>,
    },
    /// filtre anti-bruit et anti-foule de l'entrée audio (activé au démarrage)
    SetAudioFilter { on: bool },
    /// fenêtres de sortie vidéo ouvertes ou fermées ; fermées, le rendu continue hors écran
    /// (moniteurs de l'interface, pixel mapping)
    SetVideoOutput { on: bool },
    /// pilote automatique : enchaîne les scènes toutes les `phrase_bars` mesures (absent : inchangé)
    SetAutopilot {
        on: bool,
        #[serde(default)]
        phrase_bars: Option<u32>,
    },
}

/// Masters réglables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Master {
    Video,
    Light,
    /// crossfader vidéo : 0 = deck A seul, 0,5 = les deux, 1 = deck B seul
    Crossfade,
}

/// D'où vient le tempo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockSource {
    #[default]
    Internal,
    MidiClock,
    Link,
    /// tempo et temps détectés sur l'entrée audio
    Audio,
    /// MIDI timecode (MTC) reçu : la timeline suit la position de la régie son (au tempo du show)
    Timecode,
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
    /// trames DMX envoyées (simulateur 3D) : message `dmx` ~30 fois par seconde tant que `on`
    WatchDmx { on: bool },
    /// notes et CC reçus des contrôleurs MIDI (contrôleur d'ARKLIGHT du simulateur) : message
    /// `midi` dès qu'il en arrive, tant que `on` (les entrées MIDI sont ouvertes par le moteur)
    WatchMidi { on: bool },
    /// média montré par le moniteur « Aperçu » (chemin ; absent : aucun), sans toucher à la sortie
    SetPreview {
        #[serde(default)]
        media: Option<String>,
    },
    /// lecture propre du média en aperçu (visionneuse de la page Médias, comme le visualiseur de
    /// source de Resolve) : `true` lecture, `false` pause, absent : calé sur la timeline
    PreviewPlay {
        #[serde(default)]
        playing: Option<bool>,
    },
    /// joue dans le moniteur « Aperçu » une scène, une case ou un pattern du séquenceur (par leur
    /// identifiant), composés comme sur la sortie mais **sans toucher à la sortie** (retour du
    /// 14/12) ; à l'arrêt du transport, l'aperçu avance à son propre rythme. Tout absent : fin.
    PreviewLive {
        #[serde(default)]
        scene: Option<String>,
        #[serde(default)]
        slot: Option<String>,
        #[serde(default)]
        pattern: Option<String>,
    },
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
    /// trames DMX envoyées (après `watch_dmx`)
    Dmx { universes: Vec<DmxFrame> },
    /// notes et CC reçus (après `watch_midi`), dans l'ordre d'arrivée
    Midi { messages: Vec<MidiIn> },
}

/// Un message MIDI reçu : appareil et octets (statut, numéro, valeur).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MidiIn {
    pub device: String,
    pub data: Vec<u8>,
}

/// Une trame DMX : univers et 512 octets en hexadécimal (1024 caractères).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DmxFrame {
    pub universe: u16,
    pub data: String,
}

impl DmxFrame {
    /// Les 512 octets (canaux manquants ou illisibles : 0).
    pub fn bytes(&self) -> [u8; 512] {
        let mut out = [0u8; 512];
        let b = self.data.as_bytes();
        for (i, o) in out.iter_mut().enumerate() {
            let hex = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
            if let (Some(&h), Some(&l)) = (b.get(2 * i), b.get(2 * i + 1)) {
                *o = hex(h) << 4 | hex(l);
            }
        }
        out
    }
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
    #[serde(default)]
    pub live: LiveState,
    #[serde(default)]
    pub link: LinkState,
    #[serde(default)]
    pub remote: RemoteState,
    /// palette extraite de la vidéo (5 couleurs dominantes du canvas)
    #[serde(default)]
    pub palette: Vec<[f64; 3]>,
    #[serde(default)]
    pub audio: AudioState,
    /// liaison avec d'autres logiciels (sortie OSC, entrée Art-Net)
    #[serde(default)]
    pub network: NetworkState,
    /// pilote automatique (V6)
    #[serde(default)]
    pub autopilot: AutopilotState,
}

/// Entrée audio.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioState {
    pub enabled: bool,
    /// entrées audio de l'ordinateur
    pub devices: Vec<String>,
    /// entrée écoutée
    pub device: String,
    /// niveau général et bandes (0..1, gain automatique)
    pub level: f64,
    pub bass: f64,
    pub mid: f64,
    pub high: f64,
    /// tempo détecté (0 : pas encore) et confiance (0..1)
    pub bpm: f64,
    pub confidence: f64,
    /// niveau réel du signal reçu, en dB (avant le gain automatique ; -120 : rien)
    #[serde(default = "no_signal")]
    pub signal_db: f64,
    /// filtre anti-bruit et anti-foule actif, et foule (cris, applaudissements) écartée en ce moment
    #[serde(default)]
    pub filter: bool,
    #[serde(default)]
    pub crowd: bool,
    pub last_error: String,
}

fn no_signal() -> f64 {
    -120.0
}

/// Pilote automatique : scènes enchaînées sur les phrases musicales.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutopilotState {
    pub enabled: bool,
    /// longueur d'une phrase, en mesures
    pub phrase_bars: u32,
    /// dernière scène lancée par le pilote
    pub scene: String,
    /// début de la prochaine phrase (en temps)
    pub next_at: f64,
    pub launches: u64,
}

impl Default for AutopilotState {
    fn default() -> Self {
        Self { enabled: false, phrase_bars: 8, scene: String::new(), next_at: 0.0, launches: 0 }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NetworkState {
    /// destinations de la sortie OSC et messages envoyés
    pub osc_out: Vec<String>,
    pub osc_sent: u64,
    /// univers Art-Net reçus d'un autre logiciel (fusionnés) et trames reçues
    pub artnet_in: Vec<u16>,
    pub artnet_received: u64,
    /// univers sACN reçus et trames reçues
    #[serde(default)]
    pub sacn_in: Vec<u16>,
    #[serde(default)]
    pub sacn_received: u64,
    pub last_error: String,
}

/// Commandes à distance : interface tablette (page web) et OSC.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RemoteState {
    /// adresses à taper sur la tablette (« http://192.168.1.20:47811 »), vide si désactivée
    pub web_urls: Vec<String>,
    /// tablettes connectées
    pub web_clients: u32,
    /// écoute OSC (« 0.0.0.0:8000 »), vide si désactivée
    pub osc: String,
    /// messages OSC reçus
    pub osc_messages: u64,
    pub last_error: String,
}

/// Grille live : ce que joue chaque piste, masters, enregistrement.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LiveState {
    pub quantize: show::Quantize,
    pub masters: Masters,
    /// pistes (dans l'ordre du show), sauf l'audio
    pub tracks: Vec<LiveTrack>,
    /// enregistrement vers la timeline en cours, et depuis quel temps
    pub recording: bool,
    pub record_start: f64,
    /// séquenceur : pattern qui joue (aucun : arrêté)
    #[serde(default)]
    pub sequencer: Option<String>,
    /// séquenceur : bascule en attente (« » : arrêt), ou aucune
    #[serde(default)]
    pub sequencer_next: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Masters {
    pub video: f64,
    pub light: f64,
    pub strobe: bool,
    pub flash: bool,
    /// crossfader des decks vidéo A / B
    #[serde(default = "half")]
    pub crossfade: f64,
}

fn half() -> f64 {
    0.5
}

impl Masters {
    /// Gain d'une piste selon son deck (courbe « puissance constante » simplifiée : les deux
    /// decks pleins au milieu).
    pub fn deck_gain(&self, deck: Option<show::Deck>) -> f64 {
        let x = if self.crossfade.is_finite() { self.crossfade.clamp(0.0, 1.0) } else { 0.5 };
        match deck {
            Some(show::Deck::A) => (2.0 * (1.0 - x)).min(1.0),
            Some(show::Deck::B) => (2.0 * x).min(1.0),
            None => 1.0,
        }
    }
}

impl Default for Masters {
    fn default() -> Self {
        Self { video: 1.0, light: 1.0, strobe: false, flash: false, crossfade: 0.5 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveTrack {
    pub track: String,
    pub playing: TrackPlay,
    /// temps où la case jouée est partie (0 hors de la grille)
    #[serde(default)]
    pub since: f64,
    /// lancement en attente de la quantification, et quand il partira (en temps)
    pub next: Option<TrackPlay>,
    pub next_at: f64,
    /// niveau de la piste (console) : opacité ou intensité, 0..1
    #[serde(default = "full")]
    pub level: f64,
}

fn full() -> f64 {
    1.0
}

/// Ce que suit une piste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TrackPlay {
    /// la timeline
    Timeline,
    /// une case de la grille live
    Slot { slot: String },
    /// rien (piste arrêtée)
    Stopped,
}

/// Ableton Link.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LinkState {
    /// Link actif (écoute du réseau)
    pub enabled: bool,
    /// autres participants vus sur le réseau
    pub peers: u32,
    /// tempo de la session
    pub bpm: f64,
    /// mesure du décalage d'horloge avec la session réussie
    pub synced: bool,
    pub last_error: String,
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
    /// MIDI timecode reçu en ce moment (« 01:02:03:04 »), vide sinon
    #[serde(default)]
    pub timecode: String,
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
    /// univers Art-Net envoyés
    #[serde(default)]
    pub universes: Vec<u16>,
    /// état de chaque projecteur (plan de la page Lumière), dans l'ordre du patch
    #[serde(default)]
    pub fixtures: Vec<FixtureView>,
}

/// Ce que montre un projecteur en ce moment.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FixtureView {
    pub id: String,
    pub level: f64,
    pub color: [f64; 3],
    /// pan et tilt des lyres (0..1)
    pub pan: f64,
    pub tilt: f64,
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
    /// vidéo principale (première couche visible) : images du clip montrées par seconde, vitesse
    /// par rapport au fichier (1 : vitesse d'origine) et sauts d'image dans la dernière seconde
    /// (retour du 14/12 : vérifier la lecture des vidéos)
    #[serde(default)]
    pub clip_fps: f64,
    #[serde(default)]
    pub clip_rate: f64,
    #[serde(default)]
    pub clip_native_fps: f64,
    #[serde(default)]
    pub clip_jumps: u32,
    /// couches vidéo visibles en ce moment (0 : aucun clip à cet endroit de la timeline)
    #[serde(default)]
    pub layers: u32,
    /// mire de calage affichée sur les sorties
    #[serde(default)]
    pub test_pattern: bool,
    /// sortie réduite ou masquée : plus rien n'est affiché (et nombre de fois où c'est arrivé)
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub hidden_count: u64,
    /// fenêtres de sortie coupées (`set_video_output`) : rien n'est projeté, rendu hors écran
    #[serde(default)]
    pub output_off: bool,
    pub last_error: String,
}

/// Encode un message sur une ligne (sans le `\n`).
pub fn encode<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|e| format!("{{\"msg\":\"error\",\"message\":\"encodage : {e}\"}}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn crossfader_gains() {
        use crate::show::Deck;
        let mut m = Masters::default();
        assert_eq!((m.deck_gain(Some(Deck::A)), m.deck_gain(Some(Deck::B)), m.deck_gain(None)), (1.0, 1.0, 1.0));
        m.crossfade = 0.0;
        assert_eq!((m.deck_gain(Some(Deck::A)), m.deck_gain(Some(Deck::B))), (1.0, 0.0));
        m.crossfade = 0.75;
        assert_eq!((m.deck_gain(Some(Deck::A)), m.deck_gain(Some(Deck::B))), (0.5, 1.0));
        m.crossfade = f64::NAN;
        assert_eq!(m.deck_gain(Some(Deck::B)), 1.0);
    }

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
