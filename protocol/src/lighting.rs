//! Lumière avancée (V4) : projecteurs définis dans le show (lyres, barres et matrices de pixels,
//! à côté de la bibliothèque d'ARKLIGHT), générateurs d'effets répartis sur un groupe de
//! projecteurs, mouvements des lyres, couleur prise dans la vidéo (pixel mapping, palette).

use serde::{Deserialize, Serialize};

/// Fonction d'un canal DMX d'un projecteur défini dans le show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    Dimmer,
    Red,
    Green,
    Blue,
    White,
    Amber,
    Uv,
    Pan,
    PanFine,
    Tilt,
    TiltFine,
    Strobe,
    Zoom,
    Focus,
    ColorWheel,
    Gobo,
    Speed,
    /// valeur fixe (obturateur ouvert, mode…)
    Fixed,
    /// débit d'une machine à brouillard : suit l'intensité du cue
    Haze,
    /// ventilateur d'une machine à brouillard : à sa valeur (pleine si 0) tant qu'elle produit
    Fan,
}

impl ChannelKind {
    pub const ALL: [ChannelKind; 20] = [
        ChannelKind::Dimmer,
        ChannelKind::Red,
        ChannelKind::Green,
        ChannelKind::Blue,
        ChannelKind::White,
        ChannelKind::Amber,
        ChannelKind::Uv,
        ChannelKind::Pan,
        ChannelKind::PanFine,
        ChannelKind::Tilt,
        ChannelKind::TiltFine,
        ChannelKind::Strobe,
        ChannelKind::Zoom,
        ChannelKind::Focus,
        ChannelKind::ColorWheel,
        ChannelKind::Gobo,
        ChannelKind::Speed,
        ChannelKind::Fixed,
        ChannelKind::Haze,
        ChannelKind::Fan,
    ];

    pub fn key(self) -> &'static str {
        match self {
            ChannelKind::Dimmer => "dimmer",
            ChannelKind::Red => "red",
            ChannelKind::Green => "green",
            ChannelKind::Blue => "blue",
            ChannelKind::White => "white",
            ChannelKind::Amber => "amber",
            ChannelKind::Uv => "uv",
            ChannelKind::Pan => "pan",
            ChannelKind::PanFine => "pan_fine",
            ChannelKind::Tilt => "tilt",
            ChannelKind::TiltFine => "tilt_fine",
            ChannelKind::Strobe => "strobe",
            ChannelKind::Zoom => "zoom",
            ChannelKind::Focus => "focus",
            ChannelKind::ColorWheel => "color_wheel",
            ChannelKind::Gobo => "gobo",
            ChannelKind::Speed => "speed",
            ChannelKind::Fixed => "fixed",
            ChannelKind::Haze => "haze",
            ChannelKind::Fan => "fan",
        }
    }

    pub fn from_key(key: &str) -> Option<ChannelKind> {
        ChannelKind::ALL.into_iter().find(|k| k.key() == key)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    pub kind: ChannelKind,
    /// valeur au repos (et valeur des canaux fixes), 0..255
    #[serde(default)]
    pub value: u8,
}

/// Projecteur défini dans le show (patché comme `show:<id>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FixtureDef {
    pub id: String,
    pub name: String,
    /// canaux du projecteur entier, dans l'ordre
    #[serde(default)]
    pub channels: Vec<Channel>,
    /// canaux répétés pour chaque pixel (matrices, barres à pixels), après les précédents
    #[serde(default)]
    pub pixel_channels: Vec<Channel>,
    /// disposition des pixels : colonnes × lignes (pixels numérotés ligne par ligne)
    #[serde(default = "one_u32")]
    pub cols: u32,
    #[serde(default = "one_u32")]
    pub rows: u32,
    /// course du pan et du tilt, en degrés (lyres)
    #[serde(default = "pan_default")]
    pub pan_degrees: f64,
    #[serde(default = "tilt_default")]
    pub tilt_degrees: f64,
}

fn one_u32() -> u32 {
    1
}
fn pan_default() -> f64 {
    540.0
}
fn tilt_default() -> f64 {
    270.0
}

impl FixtureDef {
    pub fn pixel_count(&self) -> usize {
        if self.pixel_channels.is_empty() { 0 } else { (self.cols.max(1) * self.rows.max(1)) as usize }
    }

    /// Nombre de canaux occupés.
    pub fn footprint(&self) -> usize {
        self.channels.len() + self.pixel_channels.len() * self.pixel_count()
    }

    pub fn has(&self, kind: ChannelKind) -> bool {
        self.channels.iter().chain(&self.pixel_channels).any(|c| c.kind == kind)
    }

    /// Lyre type (Spot 16 bits : pan, pan fin, tilt, tilt fin, vitesse, gradateur, strobe, RVBW).
    pub fn moving_head(id: &str, name: &str) -> FixtureDef {
        let c = |kind, value| Channel { kind, value };
        FixtureDef {
            id: id.into(),
            name: name.into(),
            channels: vec![
                c(ChannelKind::Pan, 128),
                c(ChannelKind::PanFine, 0),
                c(ChannelKind::Tilt, 128),
                c(ChannelKind::TiltFine, 0),
                c(ChannelKind::Speed, 0),
                c(ChannelKind::Dimmer, 0),
                c(ChannelKind::Strobe, 0),
                c(ChannelKind::Red, 0),
                c(ChannelKind::Green, 0),
                c(ChannelKind::Blue, 0),
                c(ChannelKind::White, 0),
            ],
            pixel_channels: Vec::new(),
            cols: 1,
            rows: 1,
            pan_degrees: 540.0,
            tilt_degrees: 270.0,
        }
    }

    /// Machine à brouillard (« hazer ») : débit et ventilateur.
    pub fn hazer(id: &str, name: &str) -> FixtureDef {
        FixtureDef {
            id: id.into(),
            name: name.into(),
            channels: vec![Channel { kind: ChannelKind::Haze, value: 0 }, Channel { kind: ChannelKind::Fan, value: 0 }],
            pixel_channels: Vec::new(),
            cols: 1,
            rows: 1,
            pan_degrees: 540.0,
            tilt_degrees: 270.0,
        }
    }

    /// Matrice RVB `cols` × `rows` (3 canaux par pixel), avec un gradateur général.
    pub fn matrix(id: &str, name: &str, cols: u32, rows: u32) -> FixtureDef {
        let c = |kind| Channel { kind, value: 0 };
        FixtureDef {
            id: id.into(),
            name: name.into(),
            channels: vec![c(ChannelKind::Dimmer)],
            pixel_channels: vec![c(ChannelKind::Red), c(ChannelKind::Green), c(ChannelKind::Blue)],
            cols: cols.max(1),
            rows: rows.max(1),
            pan_degrees: 540.0,
            tilt_degrees: 270.0,
        }
    }
}

/// Réglages avancés d'un cue (tous facultatifs).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CueFx {
    /// décalage de l'effet réparti sur les projecteurs visés, en fraction de son cycle
    /// (0 : tous ensemble ; 1 : décalés sur un cycle complet — vague, chenillard…)
    #[serde(default)]
    pub spread: f64,
    /// d'où vient la couleur
    #[serde(default)]
    pub color_from: ColorFrom,
    /// mouvement des lyres
    #[serde(default)]
    pub movement: Movement,
    /// réactivité audio : l'intensité suit une bande de l'entrée audio
    #[serde(default)]
    pub audio: AudioBand,
}

/// Bande de l'entrée audio qui module l'intensité d'un cue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioBand {
    #[default]
    None,
    Level,
    Bass,
    Mid,
    High,
    /// frappes détectées (grosse caisse) : éclat à chaque frappe
    Kick,
}

/// Source de la couleur d'un cue.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ColorFrom {
    /// la couleur du cue
    #[default]
    Fixed,
    /// arc-en-ciel qui tourne en `beats` temps
    Rainbow { beats: f64 },
    /// pixel mapping : chaque pixel (ou le projecteur entier) prend la couleur de la vidéo
    /// dans sa zone du canvas
    Video,
    /// couleur n° `index` (0..4) de la palette extraite de la vidéo
    Palette { index: u8 },
}

/// Mouvement des lyres (pan et tilt de 0 à 1 sur leur course).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Movement {
    /// pas de mouvement : les lyres gardent leur position
    #[default]
    None,
    /// position fixe
    Position { pan: f64, tilt: f64 },
    /// cercle autour de `center`, un tour en `beats` temps
    Circle { center: [f64; 2], size: f64, beats: f64 },
    /// huit couché
    Eight { center: [f64; 2], size: f64, beats: f64 },
    /// balayage gauche-droite
    Sweep { center: [f64; 2], size: f64, beats: f64 },
}

impl Movement {
    /// Position (pan, tilt) à l'instant `beat`, décalée de `phase` (fraction de tour).
    pub fn at(&self, beat: f64, phase: f64) -> Option<[f64; 2]> {
        let turn = |beats: f64| {
            let b = if beats.is_finite() && beats > 0.0 { beats } else { 4.0 };
            std::f64::consts::TAU * (beat / b - phase)
        };
        let clamp = |p: [f64; 2]| [p[0].clamp(0.0, 1.0), p[1].clamp(0.0, 1.0)];
        match *self {
            Movement::None => None,
            Movement::Position { pan, tilt } => Some(clamp([pan, tilt])),
            Movement::Circle { center, size, beats } => {
                let t = turn(beats);
                Some(clamp([center[0] + size * t.cos(), center[1] + size * t.sin()]))
            }
            Movement::Eight { center, size, beats } => {
                let t = turn(beats);
                Some(clamp([center[0] + size * t.sin(), center[1] + size * 0.5 * (2.0 * t).sin()]))
            }
            Movement::Sweep { center, size, beats } => Some(clamp([center[0] + size * turn(beats).sin(), center[1]])),
        }
    }
}

/// Couleur d'une teinte (0..1, tour complet), saturée.
pub fn hue_rgb(h: f64) -> [f64; 3] {
    let h = if h.is_finite() { h.rem_euclid(1.0) * 6.0 } else { 0.0 };
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    match h as u32 {
        0 => [1.0, x, 0.0],
        1 => [x, 1.0, 0.0],
        2 => [0.0, 1.0, x],
        3 => [0.0, x, 1.0],
        4 => [x, 0.0, 1.0],
        _ => [1.0, 0.0, x],
    }
}

/// Harmonies de couleurs autour d'une couleur (pour proposer des cues assortis) :
/// complémentaire, triade, analogues.
pub fn harmonies(rgb: [f64; 3]) -> Vec<(&'static str, [f64; 3])> {
    let [r, g, b] = rgb.map(|v| v.clamp(0.0, 1.0));
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d < 1e-9 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    vec![
        ("complémentaire", hue_rgb(h + 0.5)),
        ("triade 1", hue_rgb(h + 1.0 / 3.0)),
        ("triade 2", hue_rgb(h + 2.0 / 3.0)),
        ("analogue 1", hue_rgb(h + 1.0 / 12.0)),
        ("analogue 2", hue_rgb(h - 1.0 / 12.0)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_defs() {
        let m = FixtureDef::matrix("m", "Matrice", 8, 4);
        assert_eq!((m.pixel_count(), m.footprint()), (32, 1 + 32 * 3));
        let l = FixtureDef::moving_head("l", "Lyre");
        assert_eq!((l.pixel_count(), l.footprint()), (0, 11));
        assert!(l.has(ChannelKind::Pan));
        let json = serde_json::to_string(&l).unwrap();
        assert!(json.contains(r#""kind":"pan_fine""#));
        assert_eq!(ChannelKind::from_key("color_wheel"), Some(ChannelKind::ColorWheel));
    }

    #[test]
    fn movements_and_colors() {
        let c = Movement::Circle { center: [0.5, 0.5], size: 0.2, beats: 4.0 };
        let p = c.at(0.0, 0.0).unwrap();
        assert!((p[0] - 0.7).abs() < 1e-9 && (p[1] - 0.5).abs() < 1e-9);
        let q = c.at(1.0, 0.0).unwrap(); // quart de tour
        assert!((q[0] - 0.5).abs() < 1e-9 && (q[1] - 0.7).abs() < 1e-9);
        assert_eq!(c.at(1.0, 0.25), c.at(0.0, 0.0), "décalage d'un quart de tour");
        assert_eq!(Movement::None.at(3.0, 0.0), None);
        assert_eq!(hue_rgb(0.0), [1.0, 0.0, 0.0]);
        assert_eq!(hue_rgb(1.0 / 3.0), [0.0, 1.0, 0.0]);
        let h = harmonies([1.0, 0.0, 0.0]);
        assert_eq!(h[0], ("complémentaire", [0.0, 1.0, 1.0]));
        let default: CueFx = serde_json::from_str("{}").unwrap();
        assert_eq!(default, CueFx::default());
    }
}
