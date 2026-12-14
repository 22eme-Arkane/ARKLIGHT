//! Le show : fichier projet (JSON lisible et versionnable), partagé par l'interface et le moteur.
//!
//! Positions et durées en **temps** (beats, fractionnaires), à partir de 0 : la timeline suit le
//! tempo. Mesure 1 = temps 0 à 4 (en 4/4).

use serde::{Deserialize, Serialize};

/// Version du format de fichier.
pub const SHOW_FORMAT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Show {
    #[serde(default = "format_version")]
    pub format: u32,
    pub name: String,
    pub bpm: f64,
    #[serde(default = "four")]
    pub beats_per_bar: u32,
    /// pistes, de haut en bas comme dans la timeline (V4… V1, L1, L2, A1)
    pub tracks: Vec<Track>,
    /// projecteurs patchés
    #[serde(default)]
    pub fixtures: Vec<FixturePatch>,
    /// groupes de projecteurs (« Face », « Contre »…), visés par les cues comme Blackout
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<FixtureGroup>,
    /// palettes (favoris) : couleurs enregistrées, reprises par les cues
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub palettes: Vec<Palette>,
    /// palettes de position des lyres (favoris « Public », « Batteur »…), reprises par les cues
    /// et la ligne de commande
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub positions: Vec<PositionPalette>,
    /// scène du simulateur : un projet ARKLIGHT (placement 3D et réglages physiques des
    /// projecteurs de la bibliothèque, objets, grip, ambiance, plan 2D), voir `ui/src/stage.rs` ;
    /// absente : construite depuis le patch
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<serde_json::Value>,
    /// objets de scène des shows d'avant la scène ARKLIGHT (repris dans `stage` à la première
    /// modification)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stage_objects: Vec<StageObject>,
    /// macros : suites de commandes déclenchées d'un bouton (Console, MIDI, OSC)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macros: Vec<Macro>,
    /// image de fond du plan de feu (plan de la salle), comme dans ARKLIGHT
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlay: Option<Underlay>,
    /// projecteurs définis dans le show (lyres, matrices…), patchés comme `show:<id>`
    #[serde(default)]
    pub fixture_types: Vec<crate::lighting::FixtureDef>,
    /// marqueurs de structure (intro, couplet, refrain, drop, break)
    #[serde(default)]
    pub markers: Vec<Marker>,
    /// patterns du séquenceur : une ligne de pas par piste (`Pattern::lanes`). Les anciens
    /// patterns à lignes de couleur (`Pattern::rows`) restent joués là où ils sont posés (blocs de
    /// la timeline, cases du Live)
    #[serde(default)]
    pub patterns: Vec<Pattern>,
    /// pattern du séquenceur qui joue à l'ouverture du show (aucun : séquenceur arrêté)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequencer: Option<String>,
    /// boutons MIDI appris (MIDI learn) → actions du moteur
    #[serde(default)]
    pub midi_map: Vec<MidiMapping>,
    /// médias du show (page Médias), chemins de fichiers
    #[serde(default)]
    pub media: Vec<String>,
    #[serde(default)]
    pub dmx: DmxOutput,
    /// lignes de la grille live, de haut en bas
    #[serde(default)]
    pub scenes: Vec<Scene>,
    /// cases de la grille live (une colonne par piste, une ligne par scène)
    #[serde(default)]
    pub live: Vec<LiveSlot>,
    /// quantification des lancements de la grille live
    #[serde(default)]
    pub quantize: Quantize,
    /// mapping de projection : canvas, sorties, surfaces, masques
    #[serde(default)]
    pub mapping: crate::mapping::Mapping,
    /// liaison avec d'autres logiciels : sortie OSC, entrée Art-Net
    #[serde(default)]
    pub network: Network,
}

/// Liaison avec d'autres logiciels (le logiciel lumière d'un autre, un deuxième ARKLIGHT…).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Network {
    /// destinations OSC (« 192.168.1.30:8000 ») : temps, mesures, tempo, scènes lancées
    #[serde(default)]
    pub osc_out: Vec<String>,
    /// univers Art-Net reçus d'un autre logiciel, fusionnés à la sortie (HTP)
    #[serde(default)]
    pub artnet_in: Vec<u16>,
    /// univers sACN (E1.31) reçus d'une console, fusionnés à la sortie (HTP) comme l'Art-Net
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sacn_in: Vec<u16>,
}

/// Une ligne de la grille live : la lancer lance toutes ses cases d'un coup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub id: String,
    pub name: String,
    /// pattern du séquenceur lancé avec la scène : son identifiant, « » pour arrêter le
    /// séquenceur ; absent : la scène ne change pas le séquenceur
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
}

/// Une case de la grille live : un clip vidéo, un cue ou un pattern, prêt à lancer sur sa piste.
/// Une fois lancée, la case joue jusqu'au prochain lancement ou arrêt de sa piste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveSlot {
    pub id: String,
    /// piste (colonne)
    pub track: String,
    /// scène (ligne)
    pub scene: String,
    /// même contenu que les blocs de la timeline (vidéo, cue ou pattern)
    pub content: ClipContent,
}

/// Quand partent les lancements de la grille live.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quantize {
    /// tout de suite
    None,
    /// au prochain temps
    Beat,
    /// à la prochaine mesure
    #[default]
    Bar,
    /// toutes les 4 mesures
    FourBars,
}

impl Quantize {
    pub const ALL: [Quantize; 4] = [Quantize::None, Quantize::Beat, Quantize::Bar, Quantize::FourBars];

    /// Pas de la quantification, en temps (0 : aucune).
    pub fn beats(self, beats_per_bar: u32) -> f64 {
        let bar = beats_per_bar.max(1) as f64;
        match self {
            Quantize::None => 0.0,
            Quantize::Beat => 1.0,
            Quantize::Bar => bar,
            Quantize::FourBars => 4.0 * bar,
        }
    }

    /// Instant du prochain lancement depuis `now` (en temps) : `now` s'il tombe pile sur la
    /// grille de quantification, sinon la prochaine division.
    pub fn next_launch(self, now: f64, beats_per_bar: u32) -> f64 {
        let q = self.beats(beats_per_bar);
        if q <= 0.0 || !now.is_finite() {
            return now;
        }
        let k = (now / q).floor();
        if now - k * q < 1e-6 { k * q } else { (k + 1.0) * q }
    }

    pub fn key(self) -> &'static str {
        match self {
            Quantize::None => "none",
            Quantize::Beat => "beat",
            Quantize::Bar => "bar",
            Quantize::FourBars => "four_bars",
        }
    }

    pub fn from_key(key: &str) -> Option<Quantize> {
        Quantize::ALL.into_iter().find(|q| q.key() == key)
    }
}

fn format_version() -> u32 {
    SHOW_FORMAT
}
fn four() -> u32 {
    4
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    Video,
    Light,
    Audio,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// identifiant stable (« V1 », « L2 »…)
    pub id: String,
    pub kind: TrackKind,
    pub name: String,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub lock: bool,
    /// deck du crossfader (pistes vidéo) : A, B ou aucun
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deck: Option<Deck>,
    #[serde(default)]
    pub clips: Vec<Clip>,
}

/// Côté du crossfader vidéo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Deck {
    A,
    B,
}

/// Un bloc posé sur une piste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: String,
    /// début, en temps
    pub start: f64,
    /// durée, en temps
    pub length: f64,
    pub content: ClipContent,
    /// keyframes (courbes des paramètres animés, temps depuis le début du clip)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub anim: Vec<crate::anim::Channel>,
}

/// Facteur de fondu (0..1) à l'instant `beat` d'un bloc [start, end[ avec ses fondus.
pub fn fade_factor(beat: f64, start: f64, end: f64, fade_in: f64, fade_out: f64) -> f64 {
    let mut f = 1.0;
    if fade_in.is_finite() && fade_in > 0.0 {
        f = f64::min(f, (beat - start) / fade_in);
    }
    if fade_out.is_finite() && fade_out > 0.0 {
        f = f64::min(f, (end - beat) / fade_out);
    }
    if f.is_finite() { f.clamp(0.0, 1.0) } else { 1.0 }
}

impl Clip {
    pub fn end(&self) -> f64 {
        self.start + self.length
    }

    /// Fondus du clip (vidéo ou cue), en temps.
    pub fn fades(&self) -> (f64, f64) {
        match &self.content {
            ClipContent::Video(v) => (v.fade_in, v.fade_out),
            ClipContent::Light(q) => (q.fade_in, q.fade_out),
            _ => (0.0, 0.0),
        }
    }

    pub fn contains(&self, beat: f64) -> bool {
        beat >= self.start && beat < self.end()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClipContent {
    Video(VideoClip),
    Light(LightCue),
    Audio(AudioRef),
    /// bloc de pattern (piste lumière) : le pattern se répète sur toute la durée du bloc
    Pattern(PatternRef),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatternRef {
    /// identifiant du pattern dans `Show::patterns`
    pub pattern: String,
}

/// Ce qu'un bouton ou un fader de contrôleur commande (toujours une action du moteur).
///
/// Enregistré dans le show : `"tap"` pour une commande simple, `{"launch_scene":{"scene":"s1"}}`
/// pour une commande qui vise un élément (les shows d'avant restent lisibles).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlAction {
    // ── boutons ──
    TogglePlay,
    Stop,
    Tap,
    /// recaler sur le temps (voir `Action::Resync`)
    Resync,
    Blackout,
    BpmUp,
    BpmDown,
    NextMarker,
    PrevMarker,
    /// flash et strobe généraux, tant que le bouton est tenu
    Flash,
    Strobe,
    /// arrête toutes les pistes
    StopAll,
    /// rend toutes les pistes à la timeline
    AllToTimeline,
    /// enregistrement du live vers la timeline (marche / arrêt)
    Record,
    LaunchScene { scene: String },
    LaunchSlot { slot: String },
    StopTrack { track: String },
    /// rend une piste à la timeline
    TrackTimeline { track: String },
    /// lance une macro
    RunMacro { id: String },
    // ── faders (CC 0..127) ──
    MasterVideo,
    MasterLight,
    Crossfade,
    /// niveau d'une piste : opacité (vidéo) ou intensité (lumière)
    TrackLevel { track: String },
    /// tempo de 60 à 187 BPM
    Bpm,
}

impl ControlAction {
    /// Commandes qu'un pas de macro peut contenir : les boutons (pas les boutons tenus, qui
    /// resteraient enfoncés, ni une macro, qui pourrait se relancer elle-même) et les faders.
    pub fn in_macro(&self) -> bool {
        !self.is_held() && !matches!(self, ControlAction::RunMacro { .. })
    }

    /// Commandes générales (sans élément visé), dans l'ordre de la page Réglages.
    pub const ALL: [ControlAction; 17] = [
        ControlAction::TogglePlay,
        ControlAction::Stop,
        ControlAction::Tap,
        ControlAction::Resync,
        ControlAction::Blackout,
        ControlAction::BpmUp,
        ControlAction::BpmDown,
        ControlAction::NextMarker,
        ControlAction::PrevMarker,
        ControlAction::Flash,
        ControlAction::Strobe,
        ControlAction::StopAll,
        ControlAction::AllToTimeline,
        ControlAction::Record,
        ControlAction::MasterVideo,
        ControlAction::MasterLight,
        ControlAction::Crossfade,
    ];

    /// Identifiant texte (« tap », « launch_scene:s1 », « track_level:V2 »…).
    pub fn key(&self) -> String {
        let simple = |s: &str| s.to_string();
        match self {
            ControlAction::TogglePlay => simple("toggle_play"),
            ControlAction::Stop => simple("stop"),
            ControlAction::Tap => simple("tap"),
            ControlAction::Resync => simple("resync"),
            ControlAction::Blackout => simple("blackout"),
            ControlAction::BpmUp => simple("bpm_up"),
            ControlAction::BpmDown => simple("bpm_down"),
            ControlAction::NextMarker => simple("next_marker"),
            ControlAction::PrevMarker => simple("prev_marker"),
            ControlAction::Flash => simple("flash"),
            ControlAction::Strobe => simple("strobe"),
            ControlAction::StopAll => simple("stop_all"),
            ControlAction::AllToTimeline => simple("all_to_timeline"),
            ControlAction::Record => simple("record"),
            ControlAction::MasterVideo => simple("master_video"),
            ControlAction::MasterLight => simple("master_light"),
            ControlAction::Crossfade => simple("crossfade"),
            ControlAction::Bpm => simple("bpm"),
            ControlAction::LaunchScene { scene } => format!("launch_scene:{scene}"),
            ControlAction::LaunchSlot { slot } => format!("launch_slot:{slot}"),
            ControlAction::StopTrack { track } => format!("stop_track:{track}"),
            ControlAction::TrackTimeline { track } => format!("track_timeline:{track}"),
            ControlAction::TrackLevel { track } => format!("track_level:{track}"),
            ControlAction::RunMacro { id } => format!("macro:{id}"),
        }
    }

    pub fn from_key(key: &str) -> Option<ControlAction> {
        if let Some((kind, id)) = key.split_once(':') {
            let id = id.to_string();
            return match kind {
                _ if id.is_empty() => None,
                "launch_scene" => Some(ControlAction::LaunchScene { scene: id }),
                "launch_slot" => Some(ControlAction::LaunchSlot { slot: id }),
                "stop_track" => Some(ControlAction::StopTrack { track: id }),
                "track_timeline" => Some(ControlAction::TrackTimeline { track: id }),
                "track_level" => Some(ControlAction::TrackLevel { track: id }),
                "macro" => Some(ControlAction::RunMacro { id }),
                _ => None,
            };
        }
        if key == "bpm" {
            return Some(ControlAction::Bpm);
        }
        ControlAction::ALL.into_iter().find(|a| a.key() == key)
    }

    /// Commande continue (fader, potard) plutôt qu'un bouton.
    pub fn is_fader(&self) -> bool {
        matches!(self, ControlAction::MasterVideo | ControlAction::MasterLight | ControlAction::Crossfade | ControlAction::TrackLevel { .. } | ControlAction::Bpm)
    }

    /// Bouton qui agit tant qu'il est tenu (relâché : l'effet cesse).
    pub fn is_held(&self) -> bool {
        matches!(self, ControlAction::Flash | ControlAction::Strobe)
    }

    /// Nom lisible, avec le nom de l'élément visé pris dans le show.
    pub fn label(&self, show: &Show) -> String {
        let track = |id: &str| show.tracks.iter().find(|t| t.id == id).map(|t| format!("{id} {}", t.name)).unwrap_or_else(|| id.to_string());
        match self {
            ControlAction::TogglePlay => "Lecture / pause".into(),
            ControlAction::Stop => "Stop".into(),
            ControlAction::Tap => "Tap tempo".into(),
            ControlAction::Resync => "Recaler sur le temps".into(),
            ControlAction::Blackout => "Noir général".into(),
            ControlAction::BpmUp => "Tempo +1".into(),
            ControlAction::BpmDown => "Tempo −1".into(),
            ControlAction::NextMarker => "Marqueur suivant".into(),
            ControlAction::PrevMarker => "Marqueur précédent".into(),
            ControlAction::Flash => "Flash (tenu)".into(),
            ControlAction::Strobe => "Strobe (tenu)".into(),
            ControlAction::StopAll => "Arrêter toutes les pistes".into(),
            ControlAction::AllToTimeline => "Tout revenir à la timeline".into(),
            ControlAction::Record => "Enregistrer le live".into(),
            ControlAction::MasterVideo => "Master vidéo (fader)".into(),
            ControlAction::MasterLight => "Master lumière (fader)".into(),
            ControlAction::Crossfade => "Crossfader A / B".into(),
            ControlAction::Bpm => "Tempo (fader)".into(),
            ControlAction::LaunchScene { scene } => format!("Scène « {} »", show.scenes.iter().find(|s| &s.id == scene).map(|s| s.name.as_str()).unwrap_or(scene)),
            ControlAction::LaunchSlot { slot } => match show.live.iter().find(|s| &s.id == slot) {
                Some(s) => format!("Case {} · {}", s.track, show.scenes.iter().find(|c| c.id == s.scene).map(|c| c.name.as_str()).unwrap_or(&s.scene)),
                None => format!("Case {slot}"),
            },
            ControlAction::StopTrack { track: t } => format!("Arrêter {}", track(t)),
            ControlAction::TrackTimeline { track: t } => format!("{} → timeline", track(t)),
            ControlAction::TrackLevel { track: t } => format!("Niveau {}", track(t)),
            ControlAction::RunMacro { id } => format!("Macro « {} »", show.macros.iter().find(|m| &m.id == id).map(|m| m.name.as_str()).unwrap_or(id)),
        }
    }
}

/// Un bouton MIDI : note ou contrôleur (CC), canal 1..16.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MidiSource {
    Note { channel: u8, note: u8 },
    Cc { channel: u8, cc: u8 },
}

impl MidiSource {
    /// Bouton pressé dans ce message (note jouée, ou CC qui passe au-dessus de la moitié).
    pub fn pressed(data: &[u8]) -> Option<MidiSource> {
        match MidiSource::read(data)? {
            (s, v) if v >= 0.5 => Some(s),
            _ => None,
        }
    }

    /// Note ou CC de ce message et sa valeur 0..1 (note jouée : 1, relâchée : 0 ; CC : v / 127).
    pub fn read(data: &[u8]) -> Option<(MidiSource, f64)> {
        let (&status, rest) = data.split_first()?;
        let channel = (status & 0x0f) + 1;
        match (status & 0xf0, rest) {
            (0x90, [note, vel, ..]) => Some((MidiSource::Note { channel, note: *note & 0x7f }, if *vel > 0 { 1.0 } else { 0.0 })),
            (0x80, [note, ..]) => Some((MidiSource::Note { channel, note: *note & 0x7f }, 0.0)),
            (0xb0, [cc, value, ..]) => Some((MidiSource::Cc { channel, cc: *cc & 0x7f }, (*value & 0x7f) as f64 / 127.0)),
            _ => None,
        }
    }

    /// Ce qu'un apprentissage retient : une note jouée ou n'importe quel mouvement de CC (un
    /// fader qu'on bouge), pas une note relâchée.
    pub fn learned(data: &[u8]) -> Option<MidiSource> {
        match MidiSource::read(data)? {
            (s @ MidiSource::Note { .. }, v) if v > 0.0 => Some(s),
            (s @ MidiSource::Cc { .. }, _) => Some(s),
            _ => None,
        }
    }

    pub fn label(self) -> String {
        match self {
            MidiSource::Note { channel, note } => format!("note {note} · canal {channel}"),
            MidiSource::Cc { channel, cc } => format!("CC {cc} · canal {channel}"),
        }
    }

    /// Libellé court sous un fader ou un bouton (« CC 7 », « N 36 », canal si ce n'est pas 1).
    pub fn short(self) -> String {
        match self {
            MidiSource::Note { channel: 1, note } => format!("N{note}"),
            MidiSource::Note { channel, note } => format!("N{note}/{channel}"),
            MidiSource::Cc { channel: 1, cc } => format!("CC{cc}"),
            MidiSource::Cc { channel, cc } => format!("CC{cc}/{channel}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MidiMapping {
    pub source: MidiSource,
    pub action: ControlAction,
}

/// Longueurs proposées, comme dans le cahier des charges.
pub const PATTERN_STEPS: [u32; 4] = [8, 16, 32, 64];
pub const PATTERN_BARS: [u32; 3] = [1, 2, 4];

/// Pattern du séquenceur : 16, 32 ou 64 pas sur 1, 2 ou 4 mesures, en plusieurs lignes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pattern {
    pub id: String,
    pub name: String,
    pub steps: u32,
    pub bars: u32,
    /// ancien pattern à lignes de couleur (blocs de la timeline, cases du Live)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<PatternRow>,
    /// séquenceur : une ligne par piste (10/12/2026)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lanes: Vec<Lane>,
    /// ancien rythme propre d'un clip (du 02 au 10/12/2026) : retiré à l'ouverture
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

/// Ligne du séquenceur : une piste et ses pas. Pas allumé : la piste à 100 % (opacité de la
/// vidéo, intensité de la lumière) ; éteint : à 0 %. Ligne coupée : la piste joue normalement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    /// identifiant de la piste (« V1 », « L2 »)
    pub track: String,
    /// ligne d'effet (retour du 13/12) : sur ses pas allumés, cet effet vidéo (`VIDEO_EFFECTS`)
    /// s'ajoute au clip de la piste ; `None` : la ligne de la piste (opacité, intensité)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<String>,
    #[serde(default = "yes")]
    pub on: bool,
    /// valeur de chaque pas (0 = éteint) ; autant de valeurs que de pas
    pub steps: Vec<f64>,
}

/// Une ligne du pattern : une cible lumière et ses pas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatternRow {
    pub name: String,
    /// projecteurs visés (identifiants du patch) ; vide : tous
    #[serde(default)]
    pub fixtures: Vec<String>,
    #[serde(default = "white")]
    pub color: [f64; 3],
    #[serde(default)]
    pub mode: StepMode,
    /// valeur de chaque pas : 0 = éteint, sinon vélocité (0..1) ; autant de valeurs que de pas
    pub steps: Vec<f64>,
    /// ligne vidéo : ce média s'allume sur les pas (pattern posé sur une piste vidéo)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepMode {
    /// déclencher : flash qui décroît pendant le pas
    #[default]
    Trigger,
    /// maintenir : plein pendant tout le pas
    Gate,
}

impl Pattern {
    /// Pattern vide de `steps` pas sur `bars` mesures, avec une ligne « Flash » blanche.
    pub fn new(id: &str, name: &str, steps: u32, bars: u32) -> Pattern {
        Pattern { id: id.into(), name: name.into(), steps, bars, rows: vec![PatternRow::new("Flash", steps as usize)], lanes: Vec::new(), owner: None }
    }

    /// Pattern du séquenceur, sans ligne (une ligne par piste est créée au premier pas allumé).
    pub fn sequencer(id: &str, name: &str, steps: u32, bars: u32) -> Pattern {
        Pattern { id: id.into(), name: name.into(), steps, bars, rows: Vec::new(), lanes: Vec::new(), owner: None }
    }

    /// Pattern du séquenceur (une ligne par piste), pas un ancien pattern à lignes de couleur.
    pub fn is_sequencer(&self) -> bool {
        self.rows.is_empty() && self.owner.is_none()
    }

    /// Ligne de la piste `track`, créée si elle n'existe pas avec tous ses pas allumés : la piste
    /// joue comme avant, on éteint ensuite les pas voulus (retour du 12/12 : un seul pas allumé
    /// coupait la vidéo le reste du temps).
    pub fn lane_mut(&mut self, track: &str) -> &mut Lane {
        let i = match self.lanes.iter().position(|l| l.track == track && l.effect.is_none()) {
            Some(i) => i,
            None => {
                self.lanes.push(Lane { track: track.into(), effect: None, on: true, steps: vec![1.0; self.steps as usize] });
                self.lanes.len() - 1
            }
        };
        &mut self.lanes[i]
    }

    /// Ligne d'effet `effect` de la piste `track`, créée si besoin avec tous ses pas éteints (on
    /// allume ensuite les pas où l'effet doit apparaître).
    /// `fill` : valeur des pas d'une ligne créée (0 : effet ajouté sur les pas qu'on allume ; 1 :
    /// effet déjà posé sur les clips de la piste, qu'on coupe sur les pas qu'on éteint).
    pub fn fx_lane_mut(&mut self, track: &str, effect: &str, fill: f64) -> &mut Lane {
        let i = match self.lanes.iter().position(|l| l.track == track && l.effect.as_deref() == Some(effect)) {
            Some(i) => i,
            None => {
                self.lanes.push(Lane { track: track.into(), effect: Some(effect.into()), on: true, steps: vec![fill; self.steps as usize] });
                self.lanes.len() - 1
            }
        };
        &mut self.lanes[i]
    }

    /// Valeur de la ligne `lane` au temps `beat` (temps absolu : le pattern tourne depuis le début
    /// du morceau) : 1 sur un pas allumé, 0 sinon ; `None` si la ligne est coupée.
    pub fn lane_gain(&self, lane: &Lane, beat: f64, beats_per_bar: u32) -> Option<f64> {
        if !lane.on {
            return None;
        }
        let (index, _) = self.step_at(beat, beats_per_bar);
        let v = lane.steps.get(index).copied().unwrap_or(0.0);
        Some(if v.is_finite() && v > 0.0 { v.min(1.0) } else { 0.0 })
    }

    /// Durée d'un tour du pattern, en temps.
    pub fn length_beats(&self, beats_per_bar: u32) -> f64 {
        (self.bars.max(1) * beats_per_bar.max(1)) as f64
    }

    /// Pas joué à `local` temps du début du bloc : (numéro du pas, avancée dans le pas 0..1).
    pub fn step_at(&self, local: f64, beats_per_bar: u32) -> (usize, f64) {
        let len = self.length_beats(beats_per_bar);
        let steps = self.steps.max(1) as f64;
        let pos = if local.is_finite() { local.rem_euclid(len) } else { 0.0 } / len * steps;
        let index = (pos.floor() as usize).min(self.steps.max(1) as usize - 1);
        (index, pos.fract())
    }

    /// Change le nombre de pas : les pas existants sont étirés ou resserrés (le motif garde sa place).
    pub fn set_steps(&mut self, steps: u32) {
        let old = self.steps.max(1) as usize;
        let stretch = |steps_of: &mut Vec<f64>| {
            let mut next = vec![0.0; steps as usize];
            for (i, v) in steps_of.iter().enumerate().take(old) {
                let j = i * steps as usize / old;
                if let Some(slot) = next.get_mut(j) {
                    *slot = f64::max(*slot, *v);
                }
            }
            *steps_of = next;
        };
        for row in &mut self.rows {
            stretch(&mut row.steps);
        }
        for lane in &mut self.lanes {
            stretch(&mut lane.steps);
        }
        self.steps = steps;
    }
}

impl PatternRow {
    pub fn new(name: &str, steps: usize) -> PatternRow {
        PatternRow { name: name.into(), fixtures: Vec::new(), color: white(), mode: StepMode::Trigger, steps: vec![0.0; steps], media: None }
    }
}

/// Clip vidéo : un média HAP, calé sur le tempo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoClip {
    /// chemin du fichier (absolu, ou relatif au dossier du show)
    pub media: String,
    /// tempo d'origine du média : fixe la longueur de sa boucle (voir le moteur)
    #[serde(default = "default_clip_bpm")]
    pub media_bpm: f64,
    /// décalage dans le média, en temps
    #[serde(default)]
    pub offset: f64,
    #[serde(default = "one")]
    pub opacity: f64,
    /// fondus d'entrée et de sortie, en temps (0 : coupe franche)
    #[serde(default)]
    pub fade_in: f64,
    #[serde(default)]
    pub fade_out: f64,
    /// titrage : le clip montre ce texte au lieu d'un média (`media` vide)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Title>,
    /// effets vidéo appliqués au clip, dans l'ordre (4 au plus sont rendus)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<VideoEffect>,
    /// transformation dans le canvas (position, échelle, rotation), comme dans FilmCraft
    #[serde(default, skip_serializing_if = "Transform::is_identity")]
    pub transform: Transform,
    /// cadrage de l'image dans le canvas
    #[serde(default, skip_serializing_if = "Fit::is_default")]
    pub fit: Fit,
    /// mode de fusion avec les couches du dessous
    #[serde(default, skip_serializing_if = "Blend::is_default")]
    pub blend: Blend,
    /// vitesse de lecture (1 : celle du média calée sur le tempo ; 0,25 à 4)
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub speed: f64,
    /// lecture à l'envers
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reverse: bool,
}

impl Default for VideoClip {
    fn default() -> Self {
        Self {
            media: String::new(),
            media_bpm: 120.0,
            offset: 0.0,
            opacity: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            title: None,
            effects: Vec::new(),
            transform: Transform::default(),
            fit: Fit::Fit,
            blend: Blend::Normal,
            speed: 1.0,
            reverse: false,
        }
    }
}

impl VideoClip {
    /// Vitesse effective (négative à l'envers), bornée à 0,25..4.
    pub fn rate(&self) -> f64 {
        let v = if self.speed.is_finite() { self.speed.abs().clamp(0.25, 4.0) } else { 1.0 };
        if self.reverse { -v } else { v }
    }
}

fn is_one(v: &f64) -> bool {
    *v == 1.0
}

/// Position, échelle et rotation d'un clip dans le canvas. `x`, `y` : décalage en fraction de
/// la largeur / hauteur du canvas (0 : centré, 0,5 : d'une demi-largeur vers la droite / le bas).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default = "one")]
    pub scale_x: f64,
    #[serde(default = "one")]
    pub scale_y: f64,
    /// rotation en degrés (sens des aiguilles d'une montre)
    #[serde(default)]
    pub rotate: f64,
}

impl Default for Transform {
    fn default() -> Self {
        Self { x: 0.0, y: 0.0, scale_x: 1.0, scale_y: 1.0, rotate: 0.0 }
    }
}

impl Transform {
    pub fn is_identity(&self) -> bool {
        *self == Transform::default()
    }
}

/// Cadrage d'une image dont les proportions diffèrent de celles du canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// image entière, bandes noires (comme avant)
    #[default]
    Fit,
    /// canvas rempli, image rognée
    Fill,
    /// image étirée aux proportions du canvas
    Stretch,
}

impl Fit {
    pub const ALL: [Fit; 3] = [Fit::Fit, Fit::Fill, Fit::Stretch];

    pub fn is_default(&self) -> bool {
        *self == Fit::Fit
    }

    pub fn key(self) -> &'static str {
        match self {
            Fit::Fit => "fit",
            Fit::Fill => "fill",
            Fit::Stretch => "stretch",
        }
    }

    pub fn from_key(k: &str) -> Option<Fit> {
        Fit::ALL.into_iter().find(|f| f.key() == k)
    }
}

/// Mode de fusion d'une couche vidéo avec celles du dessous (ceux que la carte graphique fait
/// sans relire le canvas).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    #[default]
    Normal,
    Add,
    Screen,
    Multiply,
    Lighten,
    Darken,
}

impl Blend {
    pub const ALL: [Blend; 6] = [Blend::Normal, Blend::Add, Blend::Screen, Blend::Multiply, Blend::Lighten, Blend::Darken];

    pub fn is_default(&self) -> bool {
        *self == Blend::Normal
    }

    pub fn key(self) -> &'static str {
        match self {
            Blend::Normal => "normal",
            Blend::Add => "add",
            Blend::Screen => "screen",
            Blend::Multiply => "multiply",
            Blend::Lighten => "lighten",
            Blend::Darken => "darken",
        }
    }

    pub fn from_key(k: &str) -> Option<Blend> {
        Blend::ALL.into_iter().find(|b| b.key() == k)
    }

    /// Rang (pipeline du moteur, valeur du shader).
    pub fn index(self) -> usize {
        Blend::ALL.iter().position(|b| *b == self).unwrap_or(0)
    }
}

/// Un effet vidéo d'un clip : son genre et son réglage principal (0..1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoEffect {
    /// « invert », « grayscale », « sepia », « hue », « posterize », « pixelate », « mirror_h »,
    /// « mirror_v », « kaleido », « rgb_shift », « vignette », « strobe », « blur », « zoom »
    pub kind: String,
    #[serde(default = "half")]
    pub amount: f64,
}

fn half() -> f64 {
    0.5
}

/// Les effets vidéo connus : (genre, nom affiché, famille, description).
pub const VIDEO_EFFECTS: &[(&str, &str, &str, &str)] = &[
    ("invert", "Négatif", "Couleur", "Inverse les couleurs"),
    ("grayscale", "Noir et blanc", "Couleur", "Désature l'image"),
    ("sepia", "Sépia", "Couleur", "Teinte ancienne"),
    ("hue", "Rotation de teinte", "Couleur", "Fait tourner les couleurs"),
    ("posterize", "Postérisation", "Couleur", "Réduit le nombre de teintes"),
    ("vignette", "Vignette", "Couleur", "Assombrit les bords"),
    ("pixelate", "Pixelisation", "Image", "Gros pixels"),
    ("blur", "Flou", "Image", "Adoucit l'image"),
    ("zoom", "Zoom", "Image", "Agrandit le centre"),
    ("mirror_h", "Miroir horizontal", "Image", "Symétrie gauche / droite"),
    ("mirror_v", "Miroir vertical", "Image", "Symétrie haut / bas"),
    ("kaleido", "Kaléidoscope", "Image", "Reflets en étoile"),
    ("rgb_shift", "Décalage RVB", "Image", "Sépare les couleurs"),
    ("strobe", "Stroboscope", "Rythme", "Clignote sur le tempo"),
    // Glitch (retour du 13/12) : ils changent à chaque double croche, calés sur le tempo
    ("glitch_slices", "Tranches", "Glitch", "Bandes horizontales décalées"),
    ("glitch_stretch", "Étirement", "Glitch", "Lignes étirées vers la droite"),
    ("glitch_drip", "Coulure", "Glitch", "Colonnes qui coulent vers le bas"),
    ("glitch_blocks", "Blocs", "Glitch", "Blocs déplacés, couleurs permutées"),
    ("glitch_chroma", "Aberration", "Glitch", "Rouge et bleu séparés depuis le centre"),
    ("glitch_vhs", "VHS", "Glitch", "Lignes, grain et bande qui saute"),
    ("glitch_wave", "Onde liquide", "Glitch", "Ondulation horizontale"),
    ("glitch_shatter", "Éclats", "Glitch", "L'image part en morceaux"),
    ("glitch_noise", "Neige numérique", "Glitch", "Grain et trous noirs"),
    ("glitch_bits", "Couleurs cassées", "Glitch", "Teintes réduites et décalées"),
    ("glitch_ghost", "Écho", "Glitch", "Double image rouge et cyan"),
    ("glitch_jitter", "Saccade", "Glitch", "L'image saute et roule"),
    ("glitch_streak", "Traînées", "Glitch", "Traînées lumineuses horizontales"),
];

/// Texte d'un clip de titrage, dessiné dans le canvas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Title {
    pub text: String,
    /// hauteur des lettres, en part de la hauteur du canvas
    #[serde(default = "title_size")]
    pub size: f64,
    #[serde(default = "white")]
    pub color: [f64; 3],
    /// centre du texte dans le canvas (0..1)
    #[serde(default = "title_center")]
    pub position: [f64; 2],
    /// police : fichier de `C:\Windows\Fonts` (« impact.ttf ») ou chemin ; vide : Segoe UI gras
    #[serde(default)]
    pub font: String,
}

fn title_size() -> f64 {
    0.12
}
fn title_center() -> [f64; 2] {
    [0.5, 0.5]
}

impl Default for Title {
    fn default() -> Self {
        Title { text: String::new(), size: title_size(), color: white(), position: title_center(), font: String::new() }
    }
}

fn default_clip_bpm() -> f64 {
    120.0
}
fn one() -> f64 {
    1.0
}

/// Cue lumière : état ou animation des projecteurs visés.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightCue {
    pub name: String,
    /// projecteurs visés (identifiants du patch) ; vide : tous
    #[serde(default)]
    pub fixtures: Vec<String>,
    /// couleur RVB 0..1
    #[serde(default = "white")]
    pub color: [f64; 3],
    /// intensité 0..1
    #[serde(default = "one")]
    pub intensity: f64,
    #[serde(default)]
    pub effect: CueEffect,
    /// fondus d'entrée et de sortie, en temps (0 : coupe franche)
    #[serde(default)]
    pub fade_in: f64,
    #[serde(default)]
    pub fade_out: f64,
    /// réglages avancés : décalage entre projecteurs, couleur de la vidéo, mouvement des lyres
    #[serde(default)]
    pub fx: crate::lighting::CueFx,
    /// façon de régler la couleur, comme dans ARKLIGHT : RVB (`color`), blanc (Kelvin et
    /// vert / magenta) ou teinte / saturation
    #[serde(default)]
    pub tone: CueTone,
    /// réglages propres du projecteur (zoom, effet, ventilateur…) : canaux de son mode DMX imposés
    /// tant que la cue joue, par-dessus la couleur calculée (8 au plus)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channels: Vec<RawChannel>,
    /// groupes visés (en plus de `fixtures`)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
}

impl LightCue {
    /// Projecteurs visés : ceux de la cue et ceux de ses groupes, sans doublon ; `None` : tous.
    pub fn target_ids(&self, show: &Show) -> Option<Vec<String>> {
        if self.fixtures.is_empty() && self.groups.is_empty() {
            return None;
        }
        let mut ids = self.fixtures.clone();
        for g in self.groups.iter().filter_map(|g| show.groups.iter().find(|x| &x.id == g)) {
            for f in &g.fixtures {
                if !ids.contains(f) {
                    ids.push(f.clone());
                }
            }
        }
        Some(ids)
    }
}

/// Image de fond du plan de feu : posée au sol, centrée en (x, z) mètres, `width` mètres de large.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Underlay {
    /// fichier de l'image (PNG, JPEG, WebP)
    pub path: String,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub z: f64,
    pub width: f64,
    /// degrés
    #[serde(default)]
    pub rotation: f64,
    #[serde(default = "underlay_opacity")]
    pub opacity: f64,
    /// aussi au sol de la vue 3D du simulateur
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub floor3d: bool,
}

fn underlay_opacity() -> f64 {
    0.6
}

/// Groupe de projecteurs, visé par les cues.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FixtureGroup {
    pub id: String,
    pub name: String,
    /// projecteurs du groupe (identifiants du patch)
    #[serde(default)]
    pub fixtures: Vec<String>,
}

/// Palette (favori) : une couleur enregistrée, appliquée d'un clic à une cue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Palette {
    pub id: String,
    pub name: String,
    pub color: [f64; 3],
    #[serde(default)]
    pub tone: CueTone,
}

/// Objet de scène : un modèle de la bibliothèque d'objets d'ARKLIGHT (« riser », « mic-stand »…)
/// posé au sol, en mètres (x : jardin → cour, z : vers le public), tourné autour de la verticale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageObject {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub name: String,
    /// [x, y, z] en mètres (y : hauteur du pied)
    pub position: [f64; 3],
    /// degrés, autour de la verticale
    #[serde(default)]
    pub rotation: f64,
}

/// Macro : une suite de commandes (celles du MIDI learn), chacune après une attente en temps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Macro {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub steps: Vec<MacroStep>,
}

/// Nombre de pas d'une macro, au plus.
pub const MAX_MACRO_STEPS: usize = 32;

/// Un pas de macro : la commande, sa valeur (faders, 0..1) et l'attente avant elle, en temps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MacroStep {
    pub control: ControlAction,
    #[serde(default)]
    pub value: f64,
    #[serde(default)]
    pub wait: f64,
}

/// Palette de position : pan et tilt (0..1 sur la course des lyres) enregistrés sous un nom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PositionPalette {
    pub id: String,
    pub name: String,
    pub pan: f64,
    pub tilt: f64,
}

/// Un canal du mode DMX d'un projecteur de la bibliothèque, imposé par une cue.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RawChannel {
    /// rang du canal dans le mode (0 : le premier)
    pub channel: u16,
    /// valeur 0..1 (0..255, ou 0..65535 pour un canal 16 bits)
    pub value: f64,
}

/// Canaux imposés par une cue au plus.
pub const MAX_RAW_CHANNELS: usize = 8;

/// Façon de régler la couleur d'une cue (inspecteur d'ARKLIGHT : CCT, HSI, RVB).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    /// couleur RVB (`LightCue::color`)
    #[default]
    Rgb,
    /// blanc : température (Kelvin) et vert / magenta
    White,
    /// teinte et saturation, mélangées au blanc de `kelvin`
    Hsi,
}

/// Couleur d'une cue en blanc ou en teinte / saturation (le RVB reste dans `LightCue::color`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CueTone {
    #[serde(default)]
    pub mode: ColorMode,
    /// température de couleur, en Kelvin
    #[serde(default = "default_kelvin")]
    pub kelvin: f64,
    /// vert (−1) … magenta (+1)
    #[serde(default)]
    pub tint: f64,
    /// teinte en degrés (0..360) et saturation (0..1)
    #[serde(default)]
    pub hue: f64,
    #[serde(default = "one")]
    pub sat: f64,
}

impl Default for CueTone {
    fn default() -> Self {
        CueTone { mode: ColorMode::Rgb, kelvin: default_kelvin(), tint: 0.0, hue: 0.0, sat: 1.0 }
    }
}

fn default_kelvin() -> f64 {
    5600.0
}

fn yes() -> bool {
    true
}

fn white() -> [f64; 3] {
    [1.0, 1.0, 1.0]
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CueEffect {
    /// état fixe
    #[default]
    Static,
    /// flash sur chaque temps, décroissance rapide
    BeatFlash,
    /// flash toutes les `every` temps (1 = chaque temps, 4 = chaque mesure)
    Pulse { every: f64 },
    /// stroboscope : `per_beat` éclairs par temps
    Strobe { per_beat: f64 },
    /// chenillard : un projecteur après l'autre, `per_beat` pas par temps
    Chase { per_beat: f64 },
    /// vague : intensité qui monte et descend en `beats` temps
    Wave { beats: f64 },
    /// aléatoire : chaque projecteur s'allume au hasard, `per_beat` tirages par temps
    Random { per_beat: f64 },
    /// minuterie (machine à brouillard) : allumé `on` temps toutes les `every` temps, calé sur
    /// le début du cue
    Timer { on: f64, every: f64 },
}

/// Audio de référence (forme d'onde) : affichage seulement en V1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioRef {
    pub media: String,
}

/// Un projecteur patché (modèle de la bibliothèque d'ARKLIGHT).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FixturePatch {
    pub id: String,
    pub name: String,
    /// identifiant dans la bibliothèque (« astera.ax9 »)
    pub fixture: String,
    pub mode: String,
    /// adresse DMX (1..512)
    pub address: u16,
    /// univers Art-Net (absent : celui du show)
    #[serde(default)]
    pub universe: Option<u16>,
    /// position sur le plan de scène (0..1, vu de face) : plan, effets
    #[serde(default)]
    pub position: Option<[f64; 2]>,
    /// profondeur sur la scène, en mètres (vers le public : positif) ; absente : sur le pont, au
    /// lointain (−1 m). Réglée en déplaçant le projecteur dans le simulateur.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    /// zone du canvas lue par le pixel mapping (x, y, largeur, hauteur) ; absente : tout le canvas
    #[serde(default)]
    pub canvas_area: Option<[f64; 4]>,
    /// correction de couleur du projecteur (gains rouge, vert, bleu)
    #[serde(default = "unit_gains")]
    pub calibration: [f64; 3],
    /// réglages du menu du projecteur réglés sur sa face avant simulée (luminosité de l'écran,
    /// courbe…), hors univers, adresse et mode
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub onboard: serde_json::Map<String, serde_json::Value>,
}

fn unit_gains() -> [f64; 3] {
    [1.0, 1.0, 1.0]
}

impl Default for FixturePatch {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            fixture: String::new(),
            mode: String::new(),
            address: 1,
            universe: None,
            position: None,
            depth: None,
            canvas_area: None,
            calibration: unit_gains(),
            onboard: serde_json::Map::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub beat: f64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DmxOutput {
    /// destination Art-Net
    pub target: String,
    pub universe: u16,
}

impl Default for DmxOutput {
    fn default() -> Self {
        Self { target: "255.255.255.255".into(), universe: 0 }
    }
}

/// Durée d'un clip « sans fin » (show de démonstration, mode `--clip`) : un milliard de temps,
/// plus de 6 ans à 300 BPM. (Avec 4096 temps, le test d'endurance V0 s'est retrouvé sans vidéo
/// ni flash au bout de 33 minutes.)
pub const LONG: f64 = 1.0e9;

impl Show {
    /// Show vide : les pistes de la V1 (4 vidéo, 2 lumière, 1 audio) et un PAR.
    pub fn empty(name: &str) -> Show {
        let track = |id: &str, kind, name: &str| Track { id: id.into(), kind, name: name.into(), mute: false, solo: false, lock: false, deck: None, clips: Vec::new() };
        Show {
            format: SHOW_FORMAT,
            name: name.into(),
            bpm: 124.0,
            beats_per_bar: 4,
            tracks: vec![
                track("V4", TrackKind::Video, "Vidéo 4"),
                track("V3", TrackKind::Video, "Vidéo 3"),
                track("V2", TrackKind::Video, "Vidéo 2"),
                track("V1", TrackKind::Video, "Vidéo 1"),
                track("L1", TrackKind::Light, "Lumière 1"),
                track("L2", TrackKind::Light, "Lumière 2"),
                track("A1", TrackKind::Audio, "Audio de référence"),
            ],
            fixtures: vec![FixturePatch { id: "par1".into(), name: "PAR face".into(), fixture: "astera.ax9".into(), mode: "4".into(), address: 1, ..Default::default() }],
            groups: Vec::new(),
            palettes: Vec::new(),
            positions: Vec::new(),
            macros: Vec::new(),
            stage_objects: Vec::new(),
            stage: None,
            underlay: None,
            fixture_types: Vec::new(),
            markers: Vec::new(),
            patterns: Vec::new(),
            sequencer: None,
            midi_map: Vec::new(),
            media: Vec::new(),
            dmx: DmxOutput::default(),
            scenes: Vec::new(),
            live: Vec::new(),
            quantize: Quantize::default(),
            mapping: crate::mapping::Mapping::default(),
            network: Network::default(),
        }
    }

    pub fn track(&self, id: &str) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    /// Effets posés sur les clips d'une piste (timeline et cases du Live), sans doublon, dans
    /// l'ordre où on les trouve : le séquenceur les montre sous la piste (retour du 14/12).
    pub fn track_effects(&self, track: &str) -> Vec<String> {
        let timeline = self.track(track).into_iter().flat_map(|t| t.clips.iter().map(|c| &c.content));
        let live = self.live.iter().filter(|s| s.track == track).map(|s| &s.content);
        let mut out: Vec<String> = Vec::new();
        for content in timeline.chain(live) {
            if let ClipContent::Video(v) = content {
                for e in &v.effects {
                    if !out.contains(&e.kind) {
                        out.push(e.kind.clone());
                    }
                }
            }
        }
        out
    }

    /// Identifiant libre de la forme `<prefix><n>` (clips, cases, scènes, patterns).
    /// Efface la plage [a, b[ d'une piste : les blocs sont retirés, raccourcis ou coupés en deux.
    pub fn clear_range(&mut self, track: usize, a: f64, b: f64) {
            let show = self;
        let mut extra = Vec::new();
        let Some(t) = show.tracks.get(track) else { return };
        let mut clips = t.clips.clone();
        clips.retain_mut(|c| {
            let (s, e) = (c.start, c.end());
            if e <= a || s >= b {
                return true;
            }
            if s >= a && e <= b {
                return false;
            }
            if s < a && e > b {
                // coupé en deux : la fin devient un nouveau bloc
                let mut tail = c.clone();
                shift_start(&mut tail, b);
                extra.push(tail);
                c.length = a - s;
                return true;
            }
            if s < a {
                c.length = a - s;
            } else {
                shift_start(c, b);
            }
            true
        });
        for mut tail in extra {
            tail.id = show.fresh_id("r");
            // fresh_id ne voit pas encore les autres moitiés : on les distingue
            while clips.iter().any(|c| c.id == tail.id) {
                tail.id.push('b');
            }
            clips.push(tail);
        }
        clips.sort_by(|x, y| x.start.total_cmp(&y.start));
        if let Some(t) = show.tracks.get_mut(track) {
            t.clips = clips;
        }
    }

    /// Pose sur la piste `track` le contenu de la case n° `slot` (lancée au temps `slot_start`),
    /// de `a` à `b`, en écrasant la plage : la vidéo reprend là où elle en était au début du
    /// bloc (enregistrement live, « Garder » de la timeline). Faux si la case n'existe pas.
    pub fn place_live_block(&mut self, track: usize, slot: usize, slot_start: f64, a: f64, b: f64) -> bool {
        let Some(content) = self.live.get(slot).map(|s| s.content.clone()) else { return false };
        if b <= a || track >= self.tracks.len() {
            return false;
        }
        self.clear_range(track, a, b);
        let id = self.fresh_id("r");
        let content = match content {
            ClipContent::Video(mut v) => {
                v.offset += (a - slot_start).max(0.0);
                if a > slot_start {
                    v.fade_in = 0.0;
                }
                v.fade_out = 0.0;
                ClipContent::Video(v)
            }
            ClipContent::Light(mut q) => {
                if a > slot_start {
                    q.fade_in = 0.0;
                }
                q.fade_out = 0.0;
                ClipContent::Light(q)
            }
            other => other,
        };
        let t = &mut self.tracks[track];
        t.clips.push(Clip { anim: Vec::new(), id, start: a, length: b - a, content });
        t.clips.sort_by(|x, y| x.start.total_cmp(&y.start));
        true
    }

    /// Retire les anciens rythmes propres des clips (du 02 au 10/12/2026, remplacés par le
    /// séquenceur à une ligne par piste) ; une scène ou le show qui lançait un pattern disparu
    /// ne lance plus rien. Vrai si le show a changé.
    pub fn drop_old_rhythms(&mut self) -> bool {
        let before = self.patterns.len();
        self.patterns.retain(|p| p.owner.is_none());
        let known = |id: &str| id.is_empty() || self.patterns.iter().any(|p| p.id == id);
        let mut changed = before != self.patterns.len();
        if self.sequencer.as_deref().is_some_and(|id| !known(id)) {
            self.sequencer = None;
            changed = true;
        }
        let stale: Vec<usize> = self.scenes.iter().enumerate().filter(|(_, sc)| sc.pattern.as_deref().is_some_and(|id| !known(id))).map(|(i, _)| i).collect();
        for i in stale {
            self.scenes[i].pattern = None;
            changed = true;
        }
        changed
    }

    /// Plateau d'un autre morceau de la setlist repris ici : patch, profils, groupes, palettes,
    /// positions, objets de scène, macros, fond de plan, MIDI, sortie DMX, mapping et réseau. Le
    /// contenu du morceau (timeline, Live, patterns, marqueurs, médias, tempo) ne change pas.
    pub fn copy_rig_from(&mut self, src: &Show) {
        self.fixtures = src.fixtures.clone();
        self.fixture_types = src.fixture_types.clone();
        self.groups = src.groups.clone();
        self.palettes = src.palettes.clone();
        self.positions = src.positions.clone();
        self.stage_objects = src.stage_objects.clone();
        self.stage = src.stage.clone();
        self.macros = src.macros.clone();
        self.underlay = src.underlay.clone();
        self.midi_map = src.midi_map.clone();
        self.dmx = src.dmx.clone();
        self.mapping = src.mapping.clone();
        self.network = src.network.clone();
    }

    /// Nouveau morceau de la setlist : même plateau et mêmes pistes (vides), sans timeline, sans
    /// grille Live, sans patterns ni marqueurs ni médias.
    pub fn new_song(&self, name: &str) -> Show {
        let mut song = self.clone();
        song.name = name.to_string();
        for t in &mut song.tracks {
            t.clips.clear();
        }
        song.live.clear();
        song.scenes.clear();
        song.patterns.clear();
        song.markers.clear();
        song.media.clear();
        song.sequencer = None;
        song.add_starters();
        song
    }

    /// Renumérote les pistes de chaque famille sans trou (retour du 12/12 : après suppression de
    /// V1 et V2, il restait V3 et V4) : vidéo de bas en haut (V1 tout en bas, comme dans Resolve),
    /// lumière et audio de haut en bas. Les noms par défaut (« Vidéo 3 ») suivent ; les cases du
    /// Live, les lignes du séquenceur, le MIDI et les macros visent la nouvelle piste.
    pub fn renumber_tracks(&mut self) {
        let mut map: Vec<(String, String)> = Vec::new();
        for (kind, prefix) in [(TrackKind::Video, "V"), (TrackKind::Light, "L"), (TrackKind::Audio, "A")] {
            let mut ids: Vec<String> = self.tracks.iter().filter(|t| t.kind == kind).map(|t| t.id.clone()).collect();
            if kind == TrackKind::Video {
                ids.reverse();
            }
            for (i, old) in ids.into_iter().enumerate() {
                let new = format!("{prefix}{}", i + 1);
                if old != new {
                    map.push((old, new));
                }
            }
        }
        if map.is_empty() {
            return;
        }
        let to = |id: &str| map.iter().find(|(o, _)| o == id).map(|(_, n)| n.clone());
        for t in &mut self.tracks {
            if let Some(new) = to(&t.id) {
                let label = match t.kind {
                    TrackKind::Video => "Vidéo",
                    TrackKind::Light => "Lumière",
                    TrackKind::Audio => "Audio",
                };
                if t.name == format!("{label} {}", &t.id[1..]) {
                    t.name = format!("{label} {}", &new[1..]);
                }
                t.id = new;
            }
        }
        for s in &mut self.live {
            if let Some(new) = to(&s.track) {
                s.track = new;
            }
        }
        for p in &mut self.patterns {
            for l in &mut p.lanes {
                if let Some(new) = to(&l.track) {
                    l.track = new;
                }
            }
        }
        let retarget = |a: &mut ControlAction| {
            if let ControlAction::StopTrack { track } | ControlAction::TrackTimeline { track } | ControlAction::TrackLevel { track } = a
                && let Some(new) = to(track)
            {
                *track = new;
            }
        };
        for m in &mut self.midi_map {
            retarget(&mut m.action);
        }
        for m in &mut self.macros {
            for s in &mut m.steps {
                retarget(&mut s.control);
            }
        }
    }

    /// Projet ou morceau neuf : six scènes vides dans la grille Live (on peut y glisser un média
    /// tout de suite, retours du 12 et du 13/12) et un pattern « A » au séquenceur, qui joue.
    pub fn add_starters(&mut self) {
        if self.scenes.is_empty() {
            for n in 1..=6 {
                let id = self.fresh_id("s");
                self.scenes.push(Scene { id, name: format!("Scène {n}"), pattern: None });
            }
        }
        if !self.patterns.iter().any(|p| p.is_sequencer()) {
            let id = self.fresh_id("q");
            self.patterns.push(Pattern::sequencer(&id, "A", 16, 1));
            if self.sequencer.is_none() {
                self.sequencer = Some(id);
            }
        }
    }

    pub fn fresh_id(&self, prefix: &str) -> String {
        let used = |id: &str| {
            self.tracks.iter().flat_map(|t| &t.clips).any(|c| c.id == id)
                || self.live.iter().any(|s| s.id == id)
                || self.scenes.iter().any(|s| s.id == id)
                || self.patterns.iter().any(|p| p.id == id)
                || self.groups.iter().any(|g| g.id == id)
                || self.palettes.iter().any(|p| p.id == id)
                || self.positions.iter().any(|p| p.id == id)
                || self.macros.iter().any(|m| m.id == id)
                || self.stage_objects.iter().any(|o| o.id == id)
        };
        (1..).map(|n| format!("{prefix}{n}")).find(|id| !used(id)).unwrap_or_else(|| prefix.to_string())
    }

    /// Case de la grille à cette piste et cette scène.
    pub fn slot_at(&self, track: &str, scene: &str) -> Option<&LiveSlot> {
        self.live.iter().find(|s| s.track == track && s.scene == scene)
    }

    /// Show de démonstration : un clip sur V1 et un flash sur chaque temps sur L1, sans fin.
    pub fn demo(media: Option<&str>, media_bpm: f64) -> Show {
        let mut show = Show::empty("Démo");
        if let Some(media) = media {
            if let Some(v1) = show.track_mut("V1") {
                v1.clips.push(Clip { anim: Vec::new(),
                    id: "c1".into(),
                    start: 0.0,
                    length: LONG,
                    content: ClipContent::Video(VideoClip { media: media.into(), media_bpm, offset: 0.0, opacity: 1.0, fade_in: 0.0, fade_out: 0.0, title: None, effects: Vec::new(), ..Default::default() }),
                });
            }
        }
        if let Some(l1) = show.track_mut("L1") {
            l1.clips.push(Clip { anim: Vec::new(),
                id: "q1".into(),
                start: 0.0,
                length: LONG,
                content: ClipContent::Light(LightCue { name: "Flash".into(), fixtures: Vec::new(), color: white(), intensity: 1.0, effect: CueEffect::BeatFlash, fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: Default::default(), channels: Vec::new(), groups: Vec::new() }),
            });
        }
        show
    }

    /// Rend absolus les chemins de médias relatifs au dossier `base` du fichier show : le show
    /// circule ensuite entre le moteur et l'interface sans perdre ses médias.
    pub fn absolutize_media(&mut self, base: &std::path::Path) {
        let fix = |m: &mut String| {
            if std::path::Path::new(m.as_str()).is_relative() {
                *m = base.join(&*m).to_string_lossy().into_owned();
            }
        };
        self.media.iter_mut().for_each(fix);
        for s in &mut self.live {
            if let ClipContent::Video(v) = &mut s.content {
                fix(&mut v.media);
            }
        }
        for t in &mut self.tracks {
            for c in &mut t.clips {
                match &mut c.content {
                    ClipContent::Video(v) => fix(&mut v.media),
                    ClipContent::Audio(a) => fix(&mut a.media),
                    _ => {}
                }
            }
        }
    }

    pub fn track_mut(&mut self, id: &str) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| t.id == id)
    }

    /// Une piste joue-t-elle ? (muet et solo, comme dans Resolve : si une piste de la même
    /// famille est en solo, seules les pistes en solo jouent)
    pub fn track_audible(&self, track: &Track) -> bool {
        if track.mute {
            return false;
        }
        let any_solo = self.tracks.iter().any(|t| t.kind == track.kind && t.solo);
        !any_solo || track.solo
    }

    /// Fin du dernier clip (hors clips « sans fin »), en temps.
    pub fn length(&self) -> f64 {
        self.tracks.iter().flat_map(|t| &t.clips).map(|c| if c.length >= LONG { c.start } else { c.end() }).fold(0.0, f64::max)
    }

    /// Problèmes qui empêchent de jouer ce show (vide : tout va bien).
    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();
        if self.format > SHOW_FORMAT {
            errors.push(format!("show au format {} : ce logiciel lit le format {SHOW_FORMAT}", self.format));
        }
        if !self.bpm.is_finite() || !(20.0..=300.0).contains(&self.bpm) {
            errors.push(format!("tempo {} hors plage (20 à 300)", self.bpm));
        }
        let fits = |kind: TrackKind, content: &ClipContent| {
            matches!(
                (kind, content),
                // un pattern se pose aussi sur une piste vidéo : ses lignes vidéo s'y allument
                (TrackKind::Video, ClipContent::Video(_) | ClipContent::Pattern(_))
                    | (TrackKind::Light, ClipContent::Light(_) | ClipContent::Pattern(_))
                    | (TrackKind::Audio, ClipContent::Audio(_))
            )
        };
        let unknown_pattern = |content: &ClipContent| match content {
            ClipContent::Pattern(r) => (!self.patterns.iter().any(|p| p.id == r.pattern)).then(|| r.pattern.clone()),
            _ => None,
        };
        for t in &self.tracks {
            for c in &t.clips {
                if !c.start.is_finite() || !c.length.is_finite() || c.length <= 0.0 || c.start < 0.0 {
                    errors.push(format!("{} : clip « {} » mal placé", t.id, c.id));
                }
                if !fits(t.kind, &c.content) {
                    errors.push(format!("{} : le clip « {} » n'a pas sa place sur cette piste", t.id, c.id));
                }
                if let Some(p) = unknown_pattern(&c.content) {
                    errors.push(format!("{} : le bloc « {} » vise un pattern inconnu ({p})", t.id, c.id));
                }
            }
        }
        for s in &self.live {
            match self.track(&s.track) {
                None => errors.push(format!("grille live : la case « {} » vise une piste inconnue ({})", s.id, s.track)),
                Some(t) if !fits(t.kind, &s.content) => errors.push(format!("grille live : la case « {} » n'a pas sa place sur la piste {}", s.id, t.id)),
                Some(_) => {}
            }
            if !self.scenes.iter().any(|sc| sc.id == s.scene) {
                errors.push(format!("grille live : la case « {} » vise une scène inconnue ({})", s.id, s.scene));
            }
            if self.live.iter().filter(|o| o.track == s.track && o.scene == s.scene).count() > 1 {
                errors.push(format!("grille live : deux cases à la même place ({}, {})", s.track, s.scene));
            }
            if let Some(p) = unknown_pattern(&s.content) {
                errors.push(format!("grille live : la case « {} » vise un pattern inconnu ({p})", s.id));
            }
        }
        for p in &self.patterns {
            if !PATTERN_STEPS.contains(&p.steps) || !PATTERN_BARS.contains(&p.bars) {
                errors.push(format!("pattern « {} » : {} pas sur {} mesure(s) (16, 32 ou 64 pas sur 1, 2 ou 4 mesures)", p.name, p.steps, p.bars));
            }
            if p.rows.iter().any(|r| r.steps.len() != p.steps as usize) {
                errors.push(format!("pattern « {} » : une ligne n'a pas {} pas", p.name, p.steps));
            }
        }
        errors.extend(self.mapping.validate());
        for t in &self.network.osc_out {
            if t.parse::<std::net::SocketAddr>().is_err() {
                errors.push(format!("sortie OSC « {t} » : adresse:port attendu (192.168.1.30:8000)"));
            }
        }
        for f in &self.fixtures {
            if let Some(id) = f.fixture.strip_prefix("show:") {
                match self.fixture_types.iter().find(|t| t.id == id) {
                    None => errors.push(format!("projecteur « {} » : type « {id} » absent du show", f.name)),
                    Some(t) if f.address as usize + t.footprint() > 513 => {
                        errors.push(format!("projecteur « {} » : adresse {} trop haute ({} canaux)", f.name, f.address, t.footprint()))
                    }
                    Some(_) => {}
                }
            }
            if f.address == 0 || f.address > 512 {
                errors.push(format!("projecteur « {} » : adresse {} invalide", f.id, f.address));
            }
        }
        errors
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Setlist : un nouveau morceau garde le plateau et les pistes, pas le contenu ; le plateau se
    /// recopie d'un morceau à l'autre sans toucher au contenu.
    #[test]
    fn songs_share_the_rig() {
        let mut a = Show::demo(None, 120.0);
        a.groups.push(FixtureGroup { id: "g".into(), name: "Face".into(), fixtures: Vec::new() });
        a.markers.push(Marker { beat: 8.0, name: "Refrain".into() });
        let b = a.new_song("Morceau 2");
        assert_eq!(b.name, "Morceau 2");
        assert_eq!((b.fixtures.len(), b.groups.len(), b.tracks.len()), (a.fixtures.len(), 1, a.tracks.len()));
        assert!(b.tracks.iter().all(|t| t.clips.is_empty()) && b.markers.is_empty() && b.live.is_empty());
        let mut c = b.clone();
        c.markers.push(Marker { beat: 4.0, name: "Drop".into() });
        a.groups.push(FixtureGroup { id: "g2".into(), name: "Contre".into(), fixtures: Vec::new() });
        c.copy_rig_from(&a);
        assert_eq!(c.groups.len(), 2);
        assert_eq!(c.markers.len(), 1, "le contenu du morceau reste");
    }

    /// Identifiants neufs : jamais celui d'un groupe, d'une palette ou d'une position existante.
    #[test]
    fn fresh_ids_skip_groups_and_palettes() {
        let mut show = Show::empty("t");
        show.palettes.push(Palette { id: "pal1".into(), name: "A".into(), color: [1.0; 3], tone: Default::default() });
        show.positions.push(PositionPalette { id: "pos1".into(), name: "Public".into(), pan: 0.5, tilt: 0.8 });
        show.groups.push(FixtureGroup { id: "grp1".into(), name: "Face".into(), fixtures: Vec::new() });
        assert_eq!(show.fresh_id("pal"), "pal2");
        assert_eq!(show.fresh_id("pos"), "pos2");
        assert_eq!(show.fresh_id("grp"), "grp2");
        let back: Show = serde_json::from_str(&serde_json::to_string(&show).expect("json")).expect("relu");
        assert_eq!(back.positions, show.positions);
    }

    #[test]
    fn demo_lasts_for_ever() {
        let show = Show::demo(Some("m.mov"), 120.0);
        // 8 heures à 300 BPM : la démo joue toujours
        let beat = 8.0 * 3600.0 * 300.0 / 60.0;
        assert!(show.tracks.iter().flat_map(|t| &t.clips).all(|c| c.contains(beat)));
    }

    #[test]
    fn demo_roundtrip_and_valid() {
        let show = Show::demo(Some("media/test.mov"), 120.0);
        assert!(show.validate().is_empty());
        let json = serde_json::to_string_pretty(&show).unwrap();
        let back: Show = serde_json::from_str(&json).unwrap();
        assert_eq!(back, show);
        assert!(json.contains("\"type\": \"beat_flash\""));
    }

    #[test]
    fn solo_and_mute() {
        let mut show = Show::empty("t");
        show.tracks[0].solo = true; // V4 en solo
        assert!(show.track_audible(&show.tracks[0]));
        assert!(!show.track_audible(&show.tracks[1]), "V3 coupée par le solo de V4");
        assert!(show.track_audible(&show.tracks[4]), "les pistes lumière ne sont pas touchées");
        show.tracks[4].mute = true;
        assert!(!show.track_audible(&show.tracks[4]));
    }

    #[test]
    fn validation_catches_errors() {
        let mut show = Show::empty("t");
        show.bpm = 0.0;
        show.tracks[4].clips.push(Clip { anim: Vec::new(),
            id: "x".into(),
            start: 0.0,
            length: 4.0,
            content: ClipContent::Video(VideoClip { media: "a.mov".into(), media_bpm: 120.0, offset: 0.0, opacity: 1.0, fade_in: 0.0, fade_out: 0.0, title: None, effects: Vec::new(), ..Default::default() }),
        });
        let e = show.validate();
        assert_eq!(e.len(), 2, "{e:?}");
    }

    #[test]
    fn pattern_steps_and_resize() {
        let mut p = Pattern::new("p1", "P", 16, 1);
        // 16 pas sur une mesure de 4 temps : un pas par double croche
        assert_eq!(p.step_at(0.0, 4), (0, 0.0));
        assert_eq!(p.step_at(1.125, 4), (4, 0.5));
        assert_eq!(p.step_at(4.0, 4), (0, 0.0), "boucle");
        p.rows[0].steps[4] = 1.0;
        p.rows[0].steps[12] = 0.5;
        p.set_steps(32);
        assert_eq!(p.rows[0].steps.len(), 32);
        assert_eq!(p.rows[0].steps[8], 1.0);
        assert_eq!(p.rows[0].steps[24], 0.5);
        p.set_steps(16);
        assert_eq!(p.rows[0].steps[4], 1.0);
        let mut show = Show::empty("t");
        show.patterns.push(p);
        show.tracks[4].clips.push(Clip { anim: Vec::new(), id: "b".into(), start: 0.0, length: 16.0, content: ClipContent::Pattern(PatternRef { pattern: "p1".into() }) });
        assert!(show.validate().is_empty());
        show.tracks[4].clips[0].content = ClipContent::Pattern(PatternRef { pattern: "zz".into() });
        assert_eq!(show.validate().len(), 1);
    }

    #[test]
    fn fades() {
        assert_eq!(fade_factor(5.0, 0.0, 16.0, 0.0, 0.0), 1.0);
        assert_eq!(fade_factor(1.0, 0.0, 16.0, 4.0, 0.0), 0.25);
        assert_eq!(fade_factor(14.0, 0.0, 16.0, 0.0, 4.0), 0.5);
        assert_eq!(fade_factor(-1.0, 0.0, 16.0, 4.0, 4.0), 0.0);
        assert_eq!(fade_factor(8.0, 0.0, 16.0, f64::NAN, 4.0), 1.0);
    }

    #[test]
    fn midi_buttons() {
        assert_eq!(MidiSource::pressed(&[0x91, 36, 100]), Some(MidiSource::Note { channel: 2, note: 36 }));
        assert_eq!(MidiSource::pressed(&[0x90, 36, 0]), None, "note relâchée");
        assert_eq!(MidiSource::pressed(&[0x80, 36, 64]), None);
        assert_eq!(MidiSource::pressed(&[0xb0, 7, 127]), Some(MidiSource::Cc { channel: 1, cc: 7 }));
        assert_eq!(MidiSource::pressed(&[0xb0, 7, 10]), None);
        assert_eq!(MidiSource::pressed(&[0xf8]), None);
        assert_eq!(ControlAction::from_key("bpm_up"), Some(ControlAction::BpmUp));
        let m = MidiMapping { source: MidiSource::Note { channel: 1, note: 60 }, action: ControlAction::Tap };
        let json = serde_json::to_string(&m).unwrap();
        assert_eq!(json, r#"{"source":{"type":"note","channel":1,"note":60},"action":"tap"}"#);
    }

    /// Tout s'apprend : commandes qui visent un élément et faders ; les shows d'avant se relisent.
    /// Réglages de clip de FilmCraft : absents des anciens fichiers, écrits seulement s'ils changent.
    #[test]
    fn clip_transform_blend_and_speed() {
        let old: VideoClip = serde_json::from_str(r#"{"media":"a.mov"}"#).unwrap();
        assert!(old.transform.is_identity() && old.fit == Fit::Fit && old.blend == Blend::Normal && old.speed == 1.0 && !old.reverse);
        let json = serde_json::to_string(&old).unwrap();
        assert!(!json.contains("transform") && !json.contains("blend") && !json.contains("speed"), "{json}");
        let mut v = old.clone();
        v.transform.scale_x = 2.0;
        v.blend = Blend::Screen;
        v.fit = Fit::Fill;
        v.speed = 0.5;
        v.reverse = true;
        let back: VideoClip = serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap();
        assert_eq!(back, v);
        assert_eq!(back.rate(), -0.5);
        v.speed = 40.0;
        assert_eq!(v.rate(), -4.0);
        assert_eq!(Blend::from_key("multiply"), Some(Blend::Multiply));
        assert_eq!(Blend::Darken.index(), 5);
        assert_eq!(Fit::from_key("stretch"), Some(Fit::Stretch));
    }

    /// Un pattern par clip : créé avec lui, dupliqué pour une copie, retiré avec lui ; il règle
    /// l'opacité ou l'intensité (tous les pas allumés : aucun effet).
    /// Groupes : une cue vise ses projecteurs et ceux de ses groupes ; rien : tous.
    #[test]
    fn cue_targets_its_groups() {
        let mut show = Show::empty("t");
        show.groups.push(FixtureGroup { id: "g1".into(), name: "Face".into(), fixtures: vec!["a".into(), "b".into()] });
        let mut q: LightCue = serde_json::from_str(r#"{"name":"q","color":[1,1,1],"intensity":1,"effect":{"type":"static"}}"#).unwrap();
        assert_eq!(q.target_ids(&show), None, "tous");
        q.groups.push("g1".into());
        q.fixtures.push("b".into());
        q.fixtures.push("c".into());
        assert_eq!(q.target_ids(&show), Some(vec!["b".into(), "c".into(), "a".into()]));
        let json = serde_json::to_string(&show).unwrap();
        assert!(json.contains("\"groups\""));
    }

    #[test]
    fn tracks_renumbered_after_delete() {
        let mut show = Show::empty("t");
        show.add_starters();
        show.tracks.retain(|t| t.id != "V1" && t.id != "V2");
        let s = show.scenes[0].id.clone();
        show.live.push(LiveSlot { id: "g1".into(), track: "V3".into(), scene: s, content: ClipContent::Video(VideoClip::default()) });
        show.patterns[0].lane_mut("V4").steps[0] = 0.0;
        show.midi_map.push(MidiMapping { source: MidiSource::Cc { channel: 1, cc: 7 }, action: ControlAction::TrackLevel { track: "V4".into() } });
        show.renumber_tracks();
        let videos: Vec<(&str, &str)> = show.tracks.iter().filter(|t| t.kind == TrackKind::Video).map(|t| (t.id.as_str(), t.name.as_str())).collect();
        assert_eq!(videos, vec![("V2", "Vidéo 2"), ("V1", "Vidéo 1")], "V4 en haut devient V2, V3 devient V1");
        assert_eq!(show.live[0].track, "V1");
        assert_eq!(show.patterns[0].lanes[0].track, "V2");
        assert_eq!(show.midi_map[0].action, ControlAction::TrackLevel { track: "V2".into() });
    }

    #[test]
    fn starters_scene_and_pattern() {
        let mut show = Show::empty("t");
        show.add_starters();
        assert_eq!(show.scenes.len(), 6, "six scènes vides");
        assert_eq!(show.patterns.len(), 1);
        assert_eq!(show.sequencer.as_deref(), Some(show.patterns[0].id.as_str()));
        show.add_starters();
        assert_eq!((show.scenes.len(), show.patterns.len()), (6, 1), "rien en double");
    }

    #[test]
    fn sequencer_effect_lanes() {
        let mut p = Pattern::sequencer("p", "A", 16, 1);
        p.lane_mut("V1").steps[3] = 0.0;
        p.fx_lane_mut("V1", "glitch_slices", 0.0).steps[2] = 1.0;
        assert_eq!(p.lanes.len(), 2, "la ligne de la piste et sa ligne d'effet");
        assert_eq!(p.lane_mut("V1").steps[3], 0.0, "lane_mut garde la ligne de la piste, pas celle de l'effet");
        let fx = p.fx_lane_mut("V1", "glitch_slices", 0.0).clone();
        assert_eq!(fx.steps.iter().filter(|v| **v > 0.0).count(), 1, "ligne d'effet : pas éteints au départ");
        assert!(p.fx_lane_mut("V1", "glitch_vhs", 1.0).steps.iter().all(|v| *v == 1.0), "effet déjà sur le clip : pas allumés");
        assert_eq!(p.lane_gain(&fx, 2.0 / 4.0 + 0.01, 4), Some(1.0), "pas 3 allumé");
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains("\"effect\":\"glitch_slices\""));
    }

    #[test]
    fn sequencer_lanes() {
        let mut p = Pattern::sequencer("a", "A", 16, 1);
        assert!(p.is_sequencer() && p.lanes.is_empty());
        assert!(p.lane_mut("V1").steps.iter().all(|v| *v == 1.0), "ligne neuve : tous les pas allumés");
        p.lane_mut("V1").steps = vec![0.0; 16];
        p.lane_mut("V1").steps[0] = 1.0;
        p.lane_mut("V1").steps[4] = 1.0;
        assert_eq!(p.lanes.len(), 1, "une ligne par piste");
        let lane = p.lanes[0].clone();
        assert_eq!(p.lane_gain(&lane, 0.1, 4), Some(1.0), "pas 1 allumé");
        assert_eq!(p.lane_gain(&lane, 0.3, 4), Some(0.0), "pas 2 éteint");
        assert_eq!(p.lane_gain(&lane, 4.1, 4), Some(1.0), "le pattern tourne : mesure suivante, pas 1");
        assert_eq!(p.lane_gain(&Lane { on: false, ..lane }, 0.3, 4), None, "ligne coupée : la piste joue normalement");
        p.set_steps(32);
        assert_eq!(p.lanes[0].steps.len(), 32);
        assert_eq!(p.lanes[0].steps[8], 1.0, "le pas 5 sur 16 devient le pas 9 sur 32");
        // anciens rythmes propres des clips : retirés, et ce qui les lançait aussi
        let mut show = Show::empty("t");
        let mut old = Pattern::new("r1", "♪ V1 · a.mov", 16, 1);
        old.owner = Some("V1 · a.mov".into());
        show.patterns.push(old);
        show.patterns.push(p);
        show.sequencer = Some("r1".into());
        show.scenes.push(Scene { id: "s1".into(), name: "S".into(), pattern: Some("r1".into()) });
        show.scenes.push(Scene { id: "s2".into(), name: "S2".into(), pattern: Some(String::new()) });
        assert!(show.drop_old_rhythms());
        assert_eq!(show.patterns.len(), 1);
        assert_eq!(show.sequencer, None);
        assert_eq!(show.scenes[0].pattern, None);
        assert_eq!(show.scenes[1].pattern, Some(String::new()), "« arrêter le séquenceur » reste");
        assert!(!show.drop_old_rhythms());
        // un ancien show avec « rhythm » dans ses clips s'ouvre toujours
        let json = r#"{"media":"a.mov","media_bpm":120,"offset":0,"opacity":1,"fade_in":0,"fade_out":0,"rhythm":"r1"}"#;
        assert!(serde_json::from_str::<VideoClip>(json).is_ok());
    }

    #[test]
    fn midi_learn_of_everything() {
        for a in ControlAction::ALL.iter().cloned().chain([
            ControlAction::Bpm,
            ControlAction::LaunchScene { scene: "s2".into() },
            ControlAction::LaunchSlot { slot: "k1".into() },
            ControlAction::StopTrack { track: "V1".into() },
            ControlAction::TrackTimeline { track: "L1".into() },
            ControlAction::TrackLevel { track: "V3".into() },
        ]) {
            assert_eq!(ControlAction::from_key(&a.key()), Some(a.clone()), "{}", a.key());
            let json = serde_json::to_string(&a).unwrap();
            assert_eq!(serde_json::from_str::<ControlAction>(&json).unwrap(), a);
        }
        assert_eq!(serde_json::to_string(&ControlAction::TrackLevel { track: "V3".into() }).unwrap(), r#"{"track_level":{"track":"V3"}}"#);
        assert_eq!(ControlAction::from_key("launch_scene:"), None);
        assert!(ControlAction::TrackLevel { track: "V1".into() }.is_fader() && !ControlAction::Tap.is_fader());
        assert!(ControlAction::Flash.is_held());
        // faders : CC et sa valeur ; notes relâchées ; apprentissage
        assert_eq!(MidiSource::read(&[0xb1, 7, 127]), Some((MidiSource::Cc { channel: 2, cc: 7 }, 1.0)));
        assert_eq!(MidiSource::read(&[0x80, 36, 0]), Some((MidiSource::Note { channel: 1, note: 36 }, 0.0)));
        assert_eq!(MidiSource::learned(&[0xb0, 7, 3]), Some(MidiSource::Cc { channel: 1, cc: 7 }), "un fader bougé, même en bas");
        assert_eq!(MidiSource::learned(&[0x90, 36, 0]), None);
        assert_eq!(MidiSource::Cc { channel: 1, cc: 7 }.short(), "CC7");
        let show = Show::demo(None, 120.0);
        assert!(ControlAction::TrackLevel { track: "V1".into() }.label(&show).starts_with("Niveau V1"));
    }

    #[test]
    fn quantized_launch() {
        assert_eq!(Quantize::Bar.next_launch(5.3, 4), 8.0);
        assert_eq!(Quantize::Bar.next_launch(8.0, 4), 8.0, "pile sur la mesure : tout de suite");
        assert_eq!(Quantize::Beat.next_launch(5.3, 4), 6.0);
        assert_eq!(Quantize::FourBars.next_launch(17.0, 4), 32.0);
        assert_eq!(Quantize::None.next_launch(5.3, 4), 5.3);
        assert_eq!(Quantize::Bar.next_launch(1.0, 3), 3.0, "mesure à 3 temps");
        assert_eq!(Quantize::from_key("four_bars"), Some(Quantize::FourBars));
    }

    #[test]
    fn live_grid_validation() {
        let mut show = Show::empty("t");
        show.scenes.push(Scene { id: "s1".into(), name: "Intro".into(), pattern: None });
        let cue = ClipContent::Light(LightCue { name: "q".into(), fixtures: vec![], color: white(), intensity: 1.0, effect: CueEffect::Static, fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: Default::default(), channels: Vec::new(), groups: Vec::new() });
        show.live.push(LiveSlot { id: "g1".into(), track: "L1".into(), scene: "s1".into(), content: cue.clone() });
        assert!(show.validate().is_empty(), "{:?}", show.validate());
        assert_eq!(show.fresh_id("g"), "g2");
        // cue sur une piste vidéo, scène inconnue
        show.live.push(LiveSlot { id: "g2".into(), track: "V1".into(), scene: "zz".into(), content: cue });
        assert_eq!(show.validate().len(), 2, "{:?}", show.validate());
        let json = serde_json::to_string(&show).unwrap();
        assert!(json.contains(r#""quantize":"bar""#));
        let old: Show = serde_json::from_str(r#"{"name":"v1","bpm":120,"tracks":[]}"#).unwrap();
        assert!(old.live.is_empty() && old.quantize == Quantize::Bar, "les shows de la V1 s'ouvrent toujours");
    }

    #[test]
    fn minimal_file_loads() {
        let json = r#"{"name":"m","bpm":128,"tracks":[{"id":"L1","kind":"light","name":"L","clips":[
            {"id":"q","start":0,"length":8,"content":{"type":"light","name":"rouge","color":[1,0,0]}}]}]}"#;
        let show: Show = serde_json::from_str(json).unwrap();
        assert_eq!(show.beats_per_bar, 4);
        assert!(matches!(&show.tracks[0].clips[0].content, ClipContent::Light(c) if c.intensity == 1.0 && c.effect == CueEffect::Static));
        assert_eq!(show.length(), 8.0);
    }
}

/// Avance le début d'un bloc à `to` sans déplacer son contenu dans le temps.
fn shift_start(c: &mut Clip, to: f64) {
    let delta = to - c.start;
    if delta <= 0.0 {
        return;
    }
    c.start = to;
    c.length -= delta;
    match &mut c.content {
        ClipContent::Video(v) => {
            v.offset += delta;
            v.fade_in = 0.0;
        }
        ClipContent::Light(q) => q.fade_in = 0.0,
        _ => {}
    }
}
