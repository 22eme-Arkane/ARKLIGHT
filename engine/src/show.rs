//! Show préparé : la timeline prête à jouer, sans aucun chargement pendant le jeu.
//!
//! `prepare` ouvre les clips et construit le patch (dans le fil qui reçoit le show, jamais dans
//! les boucles temps réel), puis le moteur bascule d'un coup sur le nouveau show. Les boucles de
//! rendu et DMX ne font que lire ce qui est prêt.

use crate::dmx::Patch;
use crate::live::{LiveSnapshot, TrackMode, launch_fade};
use crate::video::Clip;
use crate::video::colors::VideoColors;
use arklight_live_protocol::lighting::{AudioBand, ColorFrom, hue_rgb};
use arklight_live_protocol::show::{ClipContent, ColorMode, CueEffect, CueTone, LightCue, Pattern, Show, StepMode, TrackKind, fade_factor};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct PreparedShow {
    pub rev: u64,
    pub show: Show,
    /// dossier du fichier show (chemins de médias relatifs), s'il est connu
    pub base: Option<PathBuf>,
    /// couches vidéo, de la plus basse (V1) à la plus haute (au plus `MAX_LAYERS`)
    video: Vec<VideoLayer>,
    /// cues des pistes lumière jouées
    cues: Vec<PlacedCue>,
    /// blocs de patterns des pistes lumière jouées
    patterns: Vec<PlacedPattern>,
    /// pistes lumière jouées (rang dans `show.tracks`)
    light_tracks: Vec<usize>,
    /// cases de la grille live, dans l'ordre de `show.live`
    slots: Vec<PreparedSlot>,
    beats_per_bar: u32,
    pub patches: Vec<Patch>,
    /// premier pixel de chaque projecteur dans le tableau des pixels
    pixel_offsets: Vec<usize>,
    pixel_total: usize,
    pub dmx_target: String,
    pub universe: u16,
    /// clips ouverts (partagés d'un show au suivant quand le média ne change pas)
    pub clips: Vec<Arc<Clip>>,
    /// mapping de projection prêt à dessiner (maillages, masques)
    pub mapping: Arc<crate::video::mapping::PreparedMapping>,
    /// séquenceur : pour chaque pattern de `show.patterns` (même rang), ses lignes allumées
    /// (rang de la piste, rang de la ligne dans `Pattern::lanes`)
    seq_lanes: Vec<Vec<(usize, usize)>>,
    /// lignes d'effet allumées de chaque pattern : (rang de la piste, rang de la ligne, code de l'effet)
    seq_fx: Vec<Vec<(usize, usize, f32)>>,
}

struct VideoLayer {
    /// rang de la piste dans `show.tracks`
    track: usize,
    /// piste jouée (ni muette, ni coupée par un solo)
    audible: bool,
    /// deck du crossfader
    deck: Option<arklight_live_protocol::show::Deck>,
    clips: Vec<PlacedVideo>,
    patterns: Vec<PlacedVideoPattern>,
}

/// Une case de la grille live, prête à jouer.
enum PreparedSlot {
    /// média illisible, piste muette… : la case ne joue rien
    Nothing,
    Video { offset: f64, opacity: f64, fade_in: f64, clip: Arc<Clip>, effects: Effects, place: Placement, rate: f64 },
    Cue { cue: LightCue, targets: Vec<usize> },
    Pattern { pattern: Pattern, targets: Vec<Vec<usize>> },
}


/// Effets vidéo d'un clip pour le rendu : (numéro du genre, réglage) × 4, numéro 0 : aucun.
pub type Effects = [[f32; 2]; 4];

/// Place d'un clip dans le canvas pour le rendu : décalage (fraction du canvas), échelle,
/// rotation (radians, sens des aiguilles d'une montre), cadrage et mode de fusion (rangs de
/// `Fit::ALL` et `Blend::ALL`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub sx: f32,
    pub sy: f32,
    pub rot: f32,
    pub fit: u8,
    pub blend: u8,
}

impl Default for Placement {
    fn default() -> Self {
        Self { x: 0.0, y: 0.0, sx: 1.0, sy: 1.0, rot: 0.0, fit: 0, blend: 0 }
    }
}

/// Place d'un clip vidéo (valeurs bornées : un fichier abîmé ne fait pas disparaître l'image).
pub fn placement_of(v: &arklight_live_protocol::show::VideoClip) -> Placement {
    let t = v.transform;
    let f = |x: f64, lo: f64, hi: f64, d: f64| if x.is_finite() { x.clamp(lo, hi) as f32 } else { d as f32 };
    Placement {
        x: f(t.x, -4.0, 4.0, 0.0),
        y: f(t.y, -4.0, 4.0, 0.0),
        sx: f(t.scale_x, -16.0, 16.0, 1.0),
        sy: f(t.scale_y, -16.0, 16.0, 1.0),
        rot: f(t.rotate, -3600.0, 3600.0, 0.0).to_radians(),
        fit: arklight_live_protocol::show::Fit::ALL.iter().position(|x| *x == v.fit).unwrap_or(0) as u8,
        blend: v.blend.index() as u8,
    }
}

/// Effets d'un clip, numérotés comme dans le shader (rang dans `VIDEO_EFFECTS`, à partir de 1).
fn effects_of(list: &[arklight_live_protocol::show::VideoEffect]) -> Effects {
    let mut out = [[0.0; 2]; 4];
    for (slot, e) in out.iter_mut().zip(list.iter().filter_map(|e| {
        arklight_live_protocol::show::VIDEO_EFFECTS.iter().position(|x| x.0 == e.kind).map(|i| [(i + 1) as f32, e.amount.clamp(0.0, 1.0) as f32])
    })) {
        *slot = e;
    }
    out
}

/// Ce qu'anime une courbe de keyframes, résolu au chargement du show.
#[derive(Debug, Clone, Copy, PartialEq)]
enum AnimTarget {
    Opacity,
    X,
    Y,
    ScaleX,
    ScaleY,
    Rotate,
    /// réglage de l'effet rendu dans cet emplacement (0..4)
    Effect(usize),
    Intensity,
    Red,
    Green,
    Blue,
}

/// Courbes d'un clip, prêtes à lire (clés rangées par temps) : rien n'est alloué au rendu.
type PreparedAnim = Vec<(AnimTarget, Vec<arklight_live_protocol::anim::Key>)>;

/// Courbes d'un clip, paramètres reconnus seulement. Les effets inconnus n'ont pas
/// d'emplacement de rendu (voir `effects_of`) : leurs courbes sont ignorées.
fn prepare_anim(c: &arklight_live_protocol::show::Clip) -> PreparedAnim {
    let known: Vec<usize> = match &c.content {
        ClipContent::Video(v) => v.effects.iter().enumerate().filter(|(_, e)| arklight_live_protocol::show::VIDEO_EFFECTS.iter().any(|x| x.0 == e.kind)).map(|(i, _)| i).take(4).collect(),
        _ => Vec::new(),
    };
    let mut out = PreparedAnim::new();
    for ch in c.anim.iter().filter(|ch| !ch.keys.is_empty()) {
        let target = match ch.param.as_str() {
            "opacity" => AnimTarget::Opacity,
            "tx" => AnimTarget::X,
            "ty" => AnimTarget::Y,
            "scale_x" => AnimTarget::ScaleX,
            "scale_y" => AnimTarget::ScaleY,
            "rotate" => AnimTarget::Rotate,
            "intensity" => AnimTarget::Intensity,
            "red" => AnimTarget::Red,
            "green" => AnimTarget::Green,
            "blue" => AnimTarget::Blue,
            p => match p.strip_prefix("effect_amount_").and_then(|n| n.parse::<usize>().ok()).and_then(|n| known.iter().position(|k| *k == n)) {
                Some(slot) => AnimTarget::Effect(slot),
                None => continue,
            },
        };
        let mut keys = ch.keys.clone();
        keys.retain(|k| k.t.is_finite() && k.v.is_finite());
        keys.sort_by(|a, b| a.t.total_cmp(&b.t));
        if !keys.is_empty() {
            out.push((target, keys));
        }
    }
    out
}

/// Opacité, effets et place d'un clip vidéo à `t` temps de son début, keyframes comprises.
fn animate_video(anim: &PreparedAnim, t: f64, opacity: f64, mut effects: Effects, mut place: Placement) -> (f64, Effects, Placement) {
    use arklight_live_protocol::anim::value_of;
    let mut opacity = opacity;
    let f = |v: f64, lo: f64, hi: f64| v.clamp(lo, hi) as f32;
    for (target, keys) in anim {
        match *target {
            AnimTarget::Opacity => opacity = value_of(keys, t, opacity).clamp(0.0, 1.0),
            AnimTarget::X => place.x = f(value_of(keys, t, place.x as f64), -4.0, 4.0),
            AnimTarget::Y => place.y = f(value_of(keys, t, place.y as f64), -4.0, 4.0),
            AnimTarget::ScaleX => place.sx = f(value_of(keys, t, place.sx as f64), -16.0, 16.0),
            AnimTarget::ScaleY => place.sy = f(value_of(keys, t, place.sy as f64), -16.0, 16.0),
            AnimTarget::Rotate => place.rot = f(value_of(keys, t, (place.rot as f64).to_degrees()), -3600.0, 3600.0).to_radians(),
            AnimTarget::Effect(slot) => {
                if let Some(e) = effects.get_mut(slot) {
                    e[1] = f(value_of(keys, t, e[1] as f64), 0.0, 1.0);
                }
            }
            _ => {}
        }
    }
    (opacity, effects, place)
}

/// Intensité et couleur (RVB, si elle est animée) d'une cue à `t` temps de son début.
fn animate_cue(anim: &PreparedAnim, t: f64, cue: &LightCue) -> (f64, Option<[f64; 3]>) {
    use arklight_live_protocol::anim::value_of;
    let mut level = cue.intensity;
    let mut color: Option<[f64; 3]> = None;
    for (target, keys) in anim {
        let i = match *target {
            AnimTarget::Intensity => {
                level = value_of(keys, t, level);
                continue;
            }
            AnimTarget::Red => 0,
            AnimTarget::Green => 1,
            AnimTarget::Blue => 2,
            _ => continue,
        };
        let c = color.get_or_insert(cue.color);
        c[i] = value_of(keys, t, c[i]).clamp(0.0, 1.0);
    }
    (if level.is_finite() { level.clamp(0.0, 1.0) } else { 0.0 }, color)
}

struct PlacedVideo {
    /// keyframes (vide : réglages fixes)
    anim: PreparedAnim,
    effects: Effects,
    place: Placement,
    /// vitesse de lecture (négative à l'envers)
    rate: f64,
    start: f64,
    end: f64,
    offset: f64,
    opacity: f64,
    fade_in: f64,
    fade_out: f64,
    clip: Arc<Clip>,
}

/// Pattern posé sur une piste vidéo : ses lignes vidéo s'allument sur leurs pas.
struct PlacedVideoPattern {
    start: f64,
    end: f64,
    /// longueur du pattern (en temps) et nombre de pas
    length: f64,
    steps: u32,
    /// (clip, valeurs des pas, maintenu)
    rows: Vec<(Arc<Clip>, Vec<f64>, bool)>,
}

struct PlacedPattern {
    track: usize,
    start: f64,
    end: f64,
    pattern: Pattern,
    /// projecteurs visés par chaque ligne (indices dans `patches`)
    targets: Vec<Vec<usize>>,
}

struct PlacedCue {
    /// keyframes (vide : réglages fixes)
    anim: PreparedAnim,
    track: usize,
    start: f64,
    end: f64,
    cue: LightCue,
    /// projecteurs visés (indices dans `patches`)
    targets: Vec<usize>,
}

/// Nombre de couches vidéo composées (une par piste vidéo ; 4 jusqu'au 10/12/2026 : une 5e piste
/// n'était pas montrée).
pub const MAX_LAYERS: usize = arklight_live_protocol::MAX_VIDEO_TRACKS;

/// Une couche visible : emplacement (0 = la plus basse), clip, position dans le clip, opacité.
pub struct LayerFrame {
    pub slot: usize,
    pub clip: Arc<Clip>,
    pub local: f64,
    pub opacity: f64,
    pub effects: Effects,
    pub place: Placement,
}

/// Ce que vaut un projecteur à un instant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FixtureLook {
    pub level: f64,
    pub color: [f64; 3],
    /// position des lyres (0..1 sur leur course), valable si `moving`
    pub pan: f64,
    pub tilt: f64,
    pub moving: bool,
    /// pixels déjà colorés un par un (pixel mapping) ; sinon ils prennent `color`
    pub mapped: bool,
    /// couleur en blanc (Kelvin) ou en teinte / saturation (cue) ; `color` en est l'équivalent RVB
    pub tone: Option<CueTone>,
    /// canaux propres imposés par une cue (rang dans le mode, valeur 0..1), les `raw_n` premiers
    pub raw: [(u16, f32); arklight_live_protocol::show::MAX_RAW_CHANNELS],
    pub raw_n: u8,
}

impl FixtureLook {
    pub const OFF: FixtureLook = FixtureLook { level: 0.0, color: [1.0, 1.0, 1.0], pan: 0.5, tilt: 0.5, moving: false, mapped: false, tone: None, raw: [(0, 0.0); arklight_live_protocol::show::MAX_RAW_CHANNELS], raw_n: 0 };

    /// Impose un canal propre (la dernière cue l'emporte sur ce canal).
    pub fn set_raw(&mut self, channel: u16, value: f64) {
        let v = if value.is_finite() { value.clamp(0.0, 1.0) as f32 } else { 0.0 };
        let n = (self.raw_n as usize).min(self.raw.len());
        if let Some(slot) = self.raw[..n].iter_mut().find(|r| r.0 == channel) {
            slot.1 = v;
        } else if n < self.raw.len() {
            self.raw[n] = (channel, v);
            self.raw_n = (n + 1) as u8;
        }
    }
}

/// Résoudre un chemin de média : absolu, ou relatif au dossier du show.
fn resolve(media: &str, base: Option<&Path>) -> PathBuf {
    let p = PathBuf::from(media);
    match base {
        Some(b) if p.is_relative() => b.join(p),
        _ => p,
    }
}

/// Prépare un show. Erreurs bloquantes : `Err` (l'ancien show continue). Problèmes non
/// bloquants (clip illisible…) : dans la liste renvoyée avec le show.
pub fn prepare(show: Show, rev: u64, base: Option<&Path>, previous: Option<&PreparedShow>) -> Result<(PreparedShow, Vec<String>), Vec<String>> {
    let errors = show.validate();
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut warnings = Vec::new();

    // patch
    let mut patches = Vec::new();
    let mut patch_index: HashMap<String, usize> = HashMap::new();
    for f in &show.fixtures {
        match Patch::from_show(f, &show, show.dmx.universe) {
            Ok(p) => {
                patch_index.insert(f.id.clone(), patches.len());
                patches.push(p);
            }
            Err(e) => warnings.push(format!("projecteur « {} » : {e}", f.name)),
        }
    }

    // clips : un seul Clip par média (et tempo d'origine), repris du show précédent si possible
    let mut opened: HashMap<(PathBuf, u64), Arc<Clip>> = HashMap::new();
    if let Some(prev) = previous {
        for c in &prev.clips {
            // un média lu par FFmpeg dont le média optimisé vient d'être écrit est rouvert en HAP
            if !c.optimized_now() {
                opened.insert((c.source.clone(), c.media_bpm.to_bits()), c.clone());
            }
        }
    }
    let mut used: Vec<Arc<Clip>> = Vec::new();
    // un média illisible n'est signalé (et n'est tenté) qu'une fois
    let mut failed: Vec<PathBuf> = Vec::new();
    let mut video = Vec::new();
    let mut cues = Vec::new();
    let mut patterns = Vec::new();
    let targets_of = |fixtures: &[String]| -> Vec<usize> {
        if fixtures.is_empty() { (0..patches.len()).collect() } else { fixtures.iter().filter_map(|id| patch_index.get(id).copied()).collect() }
    };
    // cue : ses projecteurs et ceux de ses groupes (aucun : tous)
    let cue_targets = |cue: &LightCue| -> Vec<usize> {
        match cue.target_ids(&show) {
            None => (0..patches.len()).collect(),
            Some(ids) => ids.iter().filter_map(|id| patch_index.get(id).copied()).collect(),
        }
    };
    // ouvre un média (une seule fois par média et tempo d'origine)
    let canvas = show.mapping.canvas;
    let mut open = |v: &arklight_live_protocol::show::VideoClip, track: &str, warnings: &mut Vec<String>| -> Option<Arc<Clip>> {
        let (media, media_bpm) = (v.media.as_str(), v.media_bpm);
        // titre : clé faite du texte et de son style (redessiné seulement s'il change)
        let path = match &v.title {
            Some(t) => PathBuf::from(format!("titre:{}:{}x{}", serde_json::to_string(t).unwrap_or_default(), canvas[0], canvas[1])),
            None => resolve(media, base),
        };
        let key = (path.clone(), media_bpm.to_bits());
        let clip = match opened.get(&key) {
            Some(clip) => Some(clip.clone()),
            None if failed.contains(&path) => None,
            None => match match &v.title {
                Some(t) => Clip::title(&path, t, canvas),
                None => Clip::open(&path, media_bpm, canvas),
            } {
                Ok(clip) => {
                    let clip = Arc::new(clip);
                    opened.insert(key, clip.clone());
                    Some(clip)
                }
                Err(e) => {
                    warnings.push(format!("{track} : {} illisible ({e})", path.display()));
                    failed.push(path.clone());
                    None
                }
            },
        }?;
        if !used.iter().any(|u| Arc::ptr_eq(u, &clip)) {
            used.push(clip.clone());
        }
        Some(clip)
    };
    let mut light_tracks = Vec::new();
    for (ti, track) in show.tracks.iter().enumerate() {
        let audible = show.track_audible(track);
        match track.kind {
            TrackKind::Video => {
                let mut clips = Vec::new();
                let mut vpatterns = Vec::new();
                if audible {
                    for c in &track.clips {
                        match &c.content {
                            ClipContent::Video(v) => {
                                if let Some(clip) = open(v, &track.id, &mut warnings) {
                                    clips.push(PlacedVideo { anim: prepare_anim(c), effects: effects_of(&v.effects), place: placement_of(v), rate: v.rate(), start: c.start, end: c.end(), offset: v.offset, opacity: v.opacity, fade_in: v.fade_in, fade_out: v.fade_out, clip });
                                }
                            }
                            // pattern à lignes vidéo : chaque ligne allume son média sur ses pas
                            ClipContent::Pattern(r) => {
                                let Some(p) = show.patterns.iter().find(|p| p.id == r.pattern) else { continue };
                                let mut rows = Vec::new();
                                for row in &p.rows {
                                    let Some(media) = &row.media else { continue };
                                    let v = arklight_live_protocol::show::VideoClip { media: media.clone(), media_bpm: 120.0, offset: 0.0, opacity: 1.0, fade_in: 0.0, fade_out: 0.0, title: None, effects: Vec::new(), ..Default::default() };
                                    if let Some(clip) = open(&v, &track.id, &mut warnings) {
                                        rows.push((clip, row.steps.clone(), row.mode == arklight_live_protocol::show::StepMode::Gate));
                                    }
                                }
                                if !rows.is_empty() {
                                    let length = p.length_beats(show.beats_per_bar.max(1)).max(0.25);
                                    vpatterns.push(PlacedVideoPattern { start: c.start, end: c.end(), length, steps: p.steps.max(1), rows });
                                }
                            }
                            _ => {}
                        }
                    }
                }
                video.push(VideoLayer { track: ti, audible, deck: track.deck, clips, patterns: vpatterns });
            }
            TrackKind::Light if audible => {
                light_tracks.push(ti);
                for c in &track.clips {
                    match &c.content {
                        ClipContent::Light(cue) => cues.push(PlacedCue { anim: prepare_anim(c), track: ti, start: c.start, end: c.end(), cue: cue.clone(), targets: cue_targets(cue) }),
                        ClipContent::Pattern(r) => {
                            if let Some(p) = show.patterns.iter().find(|p| p.id == r.pattern) {
                                let targets = p.rows.iter().map(|row| targets_of(&row.fixtures)).collect();
                                patterns.push(PlacedPattern { track: ti, start: c.start, end: c.end(), pattern: p.clone(), targets });
                            }
                        }
                        _ => {}
                    }
                }
            }
            TrackKind::Light | TrackKind::Audio => {}
        }
    }
    // couches de la plus basse à la plus haute (les pistes vidéo sont rangées de V4 à V1)
    video.reverse();
    video.truncate(MAX_LAYERS);

    // cases de la grille live
    let mut slots = Vec::with_capacity(show.live.len());
    for s in &show.live {
        let audible = show.track(&s.track).is_some_and(|t| show.track_audible(t));
        let slot = match &s.content {
            _ if !audible => PreparedSlot::Nothing,
            ClipContent::Video(v) => match open(v, &s.track, &mut warnings) {
                Some(clip) => PreparedSlot::Video { offset: v.offset, opacity: v.opacity, fade_in: v.fade_in, clip, effects: effects_of(&v.effects), place: placement_of(v), rate: v.rate() },
                None => PreparedSlot::Nothing,
            },
            ClipContent::Light(cue) => PreparedSlot::Cue { cue: cue.clone(), targets: cue_targets(cue) },
            ClipContent::Pattern(r) => match show.patterns.iter().find(|p| p.id == r.pattern) {
                Some(p) => PreparedSlot::Pattern { pattern: p.clone(), targets: p.rows.iter().map(|row| targets_of(&row.fixtures)).collect() },
                None => PreparedSlot::Nothing,
            },
            ClipContent::Audio(_) => PreparedSlot::Nothing,
        };
        slots.push(slot);
    }
    // LTP : le cue qui commence le plus tard l'emporte pour la couleur
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));

    let mut pixel_offsets = Vec::with_capacity(patches.len());
    let mut pixel_total = 0;
    for p in &patches {
        pixel_offsets.push(pixel_total);
        pixel_total += p.pixels;
    }
    // séquenceur : lignes allumées de chaque pattern, par rang de piste (préparé ici, pas pendant
    // le rendu)
    let seq_lanes = show
        .patterns
        .iter()
        .map(|p| {
            p.lanes
                .iter()
                .enumerate()
                .filter(|(_, l)| l.on && l.effect.is_none())
                .filter_map(|(li, l)| show.tracks.iter().position(|t| t.id == l.track).map(|ti| (ti, li)))
                .collect()
        })
        .collect();
    let seq_fx = show
        .patterns
        .iter()
        .map(|p| {
            p.lanes
                .iter()
                .enumerate()
                .filter(|(_, l)| l.on)
                .filter_map(|(li, l)| {
                    let code = arklight_live_protocol::show::VIDEO_EFFECTS.iter().position(|x| Some(x.0) == l.effect.as_deref())? + 1;
                    show.tracks.iter().position(|t| t.id == l.track).map(|ti| (ti, li, code as f32))
                })
                .collect()
        })
        .collect();
    let prepared = PreparedShow {
        seq_lanes,
        seq_fx,
        rev,
        pixel_offsets,
        pixel_total,
        base: base.map(Path::to_path_buf),
        patterns,
        light_tracks,
        slots,
        mapping: Arc::new(crate::video::mapping::PreparedMapping::new(&show.mapping)),
        beats_per_bar: show.beats_per_bar.max(1),
        dmx_target: show.dmx.target.clone(),
        universe: show.dmx.universe,
        show,
        video,
        cues,
        patches,
        clips: used,
    };
    Ok((prepared, warnings))
}

impl PreparedShow {
    /// Show vide (au démarrage, avant tout show).
    pub fn empty() -> PreparedShow {
        let show = Show::empty("");
        PreparedShow {
            rev: 0,
            base: None,
            dmx_target: show.dmx.target.clone(),
            universe: show.dmx.universe,
            beats_per_bar: show.beats_per_bar.max(1),
            show,
            video: Vec::new(),
            cues: Vec::new(),
            patterns: Vec::new(),
            light_tracks: Vec::new(),
            slots: Vec::new(),
            mapping: Arc::new(crate::video::mapping::PreparedMapping::new(&arklight_live_protocol::mapping::Mapping::default())),
            patches: Vec::new(),
            pixel_offsets: Vec::new(),
            pixel_total: 0,
            clips: Vec::new(),
            seq_lanes: Vec::new(),
            seq_fx: Vec::new(),
        }
    }

    /// Effets des lignes d'effet du séquenceur pour la piste `track` à l'instant `beat`, ajoutés
    /// dans les places libres de `fx` (4 effets au plus par couche).
    pub fn seq_effects(&self, track: usize, beat: f64, live: &LiveSnapshot, mut fx: Effects) -> Effects {
        if live.rev != self.rev {
            return fx;
        }
        let Some(i) = live.seq.at(beat).map(usize::from) else { return fx };
        let (Some(p), Some(list)) = (self.show.patterns.get(i), self.seq_fx.get(i)) else { return fx };
        for (t, l, code) in list {
            if *t != track {
                continue;
            }
            let Some(lane) = p.lanes.get(*l) else { continue };
            // ligne coupée : le clip garde ses effets, rien n'est ajouté
            let Some(gain) = p.lane_gain(lane, beat, self.beats_per_bar) else { continue };
            // effet déjà posé sur le clip (lien Live ↔ séquenceur, retour du 14/12) : la ligne
            // le coupe sur les pas éteints ; sinon elle l'ajoute sur les pas allumés
            if let Some(own) = fx.iter_mut().find(|s| s[0] == *code) {
                if gain <= 0.0 {
                    *own = [0.0, 0.0];
                } else {
                    own[1] *= gain as f32;
                }
            } else if gain > 0.0
                && let Some(free) = fx.iter_mut().find(|s| s[0] == 0.0)
            {
                *free = [*code, gain as f32];
            }
        }
        fx
    }

    /// Gain du séquenceur pour la piste `track` (rang) à l'instant `beat` : 1 ou 0 selon le pas
    /// du pattern qui joue ; 1 sans pattern, sans ligne pour cette piste ou ligne coupée.
    pub fn seq_gain(&self, track: usize, beat: f64, live: &LiveSnapshot) -> f64 {
        if live.rev != self.rev {
            return 1.0;
        }
        let Some(i) = live.seq.at(beat).map(usize::from) else { return 1.0 };
        let (Some(p), Some(lanes)) = (self.show.patterns.get(i), self.seq_lanes.get(i)) else { return 1.0 };
        lanes
            .iter()
            .find(|(t, _)| *t == track)
            .and_then(|(_, l)| p.lanes.get(*l))
            .and_then(|l| p.lane_gain(l, beat, self.beats_per_bar))
            .unwrap_or(1.0)
    }

    /// Clip vidéo le plus haut à cet instant et position dans ce clip.
    #[cfg(test)]
    pub fn video_at(&self, beat: f64) -> Option<(&Arc<Clip>, f64)> {
        self.video.iter().rev().find_map(|layer| layer.clips.iter().find(|p| beat >= p.start && beat < p.end).map(|p| (&p.clip, beat - p.start + p.offset)))
    }

    /// Couches vidéo visibles à cet instant, de la plus basse à la plus haute (au plus
    /// `MAX_LAYERS`), selon ce que suit chaque piste (timeline, grille live) et le master vidéo.
    /// `out` est réutilisé d'un appel à l'autre.
    pub fn layers_at(&self, beat: f64, live: &LiveSnapshot, out: &mut Vec<LayerFrame>) {
        out.clear();
        let master = if live.masters.video.is_finite() { live.masters.video.clamp(0.0, 1.0) } else { 1.0 };
        let clamp = |o: f64| if o.is_finite() { o.clamp(0.0, 1.0) } else { 1.0 };
        for (slot, layer) in self.video.iter().enumerate() {
            if !layer.audible {
                continue;
            }
            let frame = match live.mode(self.rev, layer.track, beat) {
                TrackMode::Timeline => layer
                    .clips
                    .iter()
                    .find(|p| beat >= p.start && beat < p.end)
                    .map(|p| {
                        let (opacity, effects, place) = if p.anim.is_empty() { (p.opacity, p.effects, p.place) } else { animate_video(&p.anim, beat - p.start, p.opacity, p.effects, p.place) };
                        let opacity = clamp(opacity) * fade_factor(beat, p.start, p.end, p.fade_in, p.fade_out);
                        (p.clip.clone(), (beat - p.start) * p.rate + p.offset, opacity, effects, place)
                    })
                    .or_else(|| layer.patterns.iter().find(|p| beat >= p.start && beat < p.end).and_then(|p| video_pattern_frame(p, beat)).map(|(c, l, o)| (c, l, o, [[0.0; 2]; 4], Placement::default()))),
                TrackMode::Slot { slot: s, start } => match self.slots.get(s as usize) {
                    Some(PreparedSlot::Video { offset, opacity, fade_in, clip, effects, place, rate }) => Some((
                        clip.clone(),
                        (beat - start).max(0.0) * rate + offset,
                        clamp(*opacity) * launch_fade(beat, start, *fade_in),
                        *effects,
                        *place,
                    )),
                    _ => None,
                },
                TrackMode::Stopped => None,
            };
            if let Some((clip, local, opacity, effects, place)) = frame {
                let effects = self.seq_effects(layer.track, beat, live, effects);
                let opacity = opacity * master * live.masters.deck_gain(layer.deck) * live.level(layer.track) * self.seq_gain(layer.track, beat, live);
                if opacity > 0.0 {
                    out.push(LayerFrame { slot, clip, local, opacity, effects, place });
                }
            }
        }
    }

    /// Instants où le contenu vidéo change dans ]`from`, `to`] : début et fin des clips de la
    /// timeline, bascules de la grille (à venir et juste passées). Juste avant une bascule, la
    /// dernière image peut ne durer qu'une fraction de milliseconde : le lecteur la prépare
    /// exprès, sa prévision par pas de 1/60 s pouvant passer par-dessus (essai V2).
    pub fn video_edges(&self, from: f64, to: f64, live: &LiveSnapshot, out: &mut Vec<f64>) {
        out.clear();
        let mut add = |e: f64| {
            if e > from && e <= to && !out.contains(&e) {
                out.push(e);
            }
        };
        for layer in self.video.iter().filter(|l| l.audible) {
            for p in &layer.clips {
                add(p.start);
                add(p.end);
            }
            // bords des pas des patterns vidéo (une image peut ne durer qu'un pas)
            for p in &layer.patterns {
                let step = p.length / p.steps as f64;
                if step > 0.0 && to > p.start && from < p.end {
                    let first = ((from.max(p.start) - p.start) / step).floor() as i64;
                    let last = ((to.min(p.end) - p.start) / step).ceil() as i64;
                    for k in first..=last.min(first + 64) {
                        add(p.start + k as f64 * step);
                    }
                }
            }
            if live.rev == self.rev {
                if let Some(t) = live.tracks.get(layer.track) {
                    for (_, at) in t.next.iter().chain(t.prev.iter()) {
                        add(*at);
                    }
                }
            }
        }
    }

    /// Premières images des cases vidéo de la grille (clip, position) : préparées à l'avance pour
    /// qu'un lancement immédiat (quantification « aucune ») ne montre jamais une image en retard.
    pub fn slot_first_frames(&self, out: &mut Vec<(Arc<Clip>, f64)>) {
        out.clear();
        for s in &self.slots {
            if let PreparedSlot::Video { offset, clip, .. } = s {
                out.push((clip.clone(), *offset));
            }
        }
    }

    /// Valeur de chaque projecteur à cet instant (HTP pour l'intensité, LTP pour la couleur et
    /// la position des lyres), selon ce que suit chaque piste (timeline, grille live), puis les
    /// masters lumière, strobe et flash ; `pixels` : la couleur de chaque pixel des projecteurs
    /// à pixels (voir `pixels_of`). `video` : couleurs de la vidéo (pixel mapping, palette). Le
    /// noir général est appliqué par la boucle DMX. Aucune allocation une fois les tableaux à
    /// leur taille.
    pub fn light_at(&self, beat: f64, live: &LiveSnapshot, video: &VideoColors, audio: &crate::audio::Levels, out: &mut Vec<FixtureLook>, pixels: &mut Vec<[f64; 3]>) {
        out.clear();
        out.resize(self.patches.len(), FixtureLook::OFF);
        pixels.clear();
        pixels.resize(self.pixel_total, [1.0, 1.0, 1.0]);
        let ctx = LightCtx { patches: &self.patches, offsets: &self.pixel_offsets, video, audio };
        let on_timeline = |track: usize| live.mode(self.rev, track, beat) == TrackMode::Timeline;
        for p in &self.cues {
            if beat < p.start || beat >= p.end || !on_timeline(p.track) {
                continue;
            }
            let fade = fade_factor(beat, p.start, p.end, p.cue.fade_in, p.cue.fade_out) * live.level(p.track) * self.seq_gain(p.track, beat, live);
            let (level, color) = if p.anim.is_empty() { (p.cue.intensity, None) } else { animate_cue(&p.anim, beat - p.start, &p.cue) };
            apply_cue(&p.cue, level, color, &p.targets, beat, p.start, fade, &ctx, out, pixels);
        }
        for p in &self.patterns {
            if beat < p.start || beat >= p.end || !on_timeline(p.track) {
                continue;
            }
            apply_pattern(&p.pattern, &p.targets, beat - p.start, self.beats_per_bar, live.level(p.track) * self.seq_gain(p.track, beat, live), out);
        }
        // pistes lancées depuis la grille : par-dessus la timeline (LTP)
        for &track in &self.light_tracks {
            let TrackMode::Slot { slot, start } = live.mode(self.rev, track, beat) else { continue };
            match self.slots.get(slot as usize) {
                Some(PreparedSlot::Cue { cue, targets }) => {
                    let gain = launch_fade(beat, start, cue.fade_in) * live.level(track) * self.seq_gain(track, beat, live);
                    apply_cue(cue, cue.intensity, None, targets, beat, start, gain, &ctx, out, pixels)
                }
                Some(PreparedSlot::Pattern { pattern, targets }) => apply_pattern(pattern, targets, (beat - start).max(0.0), self.beats_per_bar, live.level(track) * self.seq_gain(track, beat, live), out),
                _ => {}
            }
        }
        // masters : intensité générale, puis strobe et flash (plein blanc, hors master)
        let m = live.masters;
        let master = if m.light.is_finite() { m.light.clamp(0.0, 1.0) } else { 1.0 };
        let strobe = if m.strobe { envelope(CueEffect::Strobe { per_beat: 4.0 }, beat, 0.0) } else { 0.0 };
        for look in out.iter_mut() {
            look.level *= master;
            if m.flash || m.strobe {
                look.level = if m.flash { 1.0 } else { strobe };
                look.color = [1.0, 1.0, 1.0];
                look.tone = None;
                look.mapped = false;
            }
        }
        // pixels non colorés un par un : la couleur du projecteur
        for (i, look) in out.iter().enumerate() {
            if !look.mapped {
                let (o, n) = (self.pixel_offsets.get(i).copied().unwrap_or(0), self.patches.get(i).map(|p| p.pixels).unwrap_or(0));
                if let Some(px) = pixels.get_mut(o..o + n) {
                    px.fill(look.color);
                }
            }
        }
    }

    /// Pixels du projecteur `i` dans le tableau rempli par `light_at`.
    pub fn pixels_of<'a>(&self, i: usize, pixels: &'a [[f64; 3]]) -> &'a [[f64; 3]] {
        let (o, n) = (self.pixel_offsets.get(i).copied().unwrap_or(0), self.patches.get(i).map(|p| p.pixels).unwrap_or(0));
        pixels.get(o..o + n).unwrap_or(&[])
    }
}

/// Ce que le calcul de la lumière lit à côté des cues.
struct LightCtx<'a> {
    patches: &'a [Patch],
    offsets: &'a [usize],
    video: &'a VideoColors,
    audio: &'a crate::audio::Levels,
}

/// Un cue sur ses projecteurs : intensité HTP ; couleur et position des lyres LTP. L'effet est
/// décalé d'un projecteur à l'autre selon `fx.spread` (vagues, chenillards).
#[allow(clippy::too_many_arguments)]
/// Image d'un pattern vidéo à `beat` : la dernière ligne allumée sur ce pas gagne ; en mode
/// « déclencher », un éclat qui décroît pendant le pas, en mode « maintenir », plein.
fn video_pattern_frame(p: &PlacedVideoPattern, beat: f64) -> Option<(Arc<Clip>, f64, f64)> {
    let pos = (beat - p.start).rem_euclid(p.length);
    let step_len = p.length / p.steps as f64;
    let step = ((pos / step_len).floor() as usize).min(p.steps as usize - 1);
    let within = (pos - step as f64 * step_len) / step_len;
    p.rows.iter().rev().find_map(|(clip, steps, gate)| {
        let v = steps.get(step).copied().unwrap_or(0.0);
        if v <= 0.0 {
            return None;
        }
        let opacity = if *gate { v } else { v * (1.0 - within).powi(2) };
        (opacity > 0.01).then(|| (clip.clone(), beat - p.start, opacity.clamp(0.0, 1.0)))
    })
}

/// Couleur RVB d'une cue : la sienne, ou celle du blanc / de la teinte réglés (simulateur,
/// projecteurs définis dans le show, pixels).
pub fn tone_rgb(cue: &LightCue) -> [f64; 3] {
    use arklight_core::color::{cct_to_rgb, hs_to_rgb};
    let t = cue.tone;
    let rgb = match t.mode {
        ColorMode::Rgb => return cue.color,
        ColorMode::White => cct_to_rgb(t.kelvin.clamp(1000.0, 20000.0), t.tint.clamp(-1.0, 1.0)),
        ColorMode::Hsi => hs_to_rgb(t.hue, t.sat.clamp(0.0, 1.0), cct_to_rgb(t.kelvin.clamp(1000.0, 20000.0), 0.0)),
    };
    let m = rgb.iter().cloned().fold(1e-9, f64::max);
    rgb.map(|c| (c / m).clamp(0.0, 1.0))
}

/// `intensity` et `color` : celles de la cue à cet instant (keyframes comprises ; `None` :
/// la couleur réglée de la cue).
#[allow(clippy::too_many_arguments)]
fn apply_cue(cue: &LightCue, intensity: f64, color: Option<[f64; 3]>, targets: &[usize], beat: f64, start: f64, fade: f64, ctx: &LightCtx, out: &mut [FixtureLook], pixels: &mut [[f64; 3]]) {
    let n = targets.len().max(1);
    let spread = if cue.fx.spread.is_finite() { cue.fx.spread.clamp(-4.0, 4.0) } else { 0.0 };
    for (k, &i) in targets.iter().enumerate() {
        let phase = spread * k as f64 / n as f64;
        let env = envelope_at(cue.effect, beat, start, phase, k, n);
        let react = match cue.fx.audio {
            AudioBand::None => 1.0,
            AudioBand::Level => ctx.audio.level,
            AudioBand::Bass => ctx.audio.bass,
            AudioBand::Mid => ctx.audio.mid,
            AudioBand::High => ctx.audio.high,
            AudioBand::Kick => ctx.audio.kick,
        };
        let react = if react.is_finite() { react.clamp(0.0, 1.0) } else { 0.0 };
        let level = (intensity.clamp(0.0, 1.0) * env * fade * react).clamp(0.0, 1.0);
        let Some(look) = out.get_mut(i) else { continue };
        look.level = look.level.max(level);
        look.mapped = false;
        match cue.fx.color_from {
            ColorFrom::Fixed => match color {
                // couleur animée par des keyframes : en RVB
                Some(c) => {
                    look.tone = None;
                    look.color = c;
                }
                None => {
                    look.tone = (cue.tone.mode != ColorMode::Rgb).then_some(cue.tone);
                    look.color = tone_rgb(cue);
                }
            },
            ColorFrom::Rainbow { beats } => {
                let b = if beats.is_finite() && beats > 0.0 { beats } else { 4.0 };
                look.color = hue_rgb((beat - start) / b + phase);
                look.tone = None;
            }
            ColorFrom::Palette { index } => {
                look.color = ctx.video.palette[(index as usize).min(4)];
                look.tone = None;
            }
            ColorFrom::Video => {
                let Some(patch) = ctx.patches.get(i) else { continue };
                look.color = ctx.video.average(patch.area);
                look.tone = None;
                if patch.pixels > 0 {
                    let o = ctx.offsets.get(i).copied().unwrap_or(0);
                    let (cols, rows) = (patch.cols.max(1) as usize, patch.rows.max(1) as usize);
                    let [ax, ay, aw, ah] = patch.area;
                    for p in 0..patch.pixels {
                        let (c, r) = (p % cols, (p / cols).min(rows - 1));
                        let cell = [ax + aw * c as f64 / cols as f64, ay + ah * r as f64 / rows as f64, aw / cols as f64, ah / rows as f64];
                        if let Some(px) = pixels.get_mut(o + p) {
                            *px = ctx.video.average(cell);
                        }
                    }
                    look.mapped = true;
                }
            }
        }
        if let Some(pt) = cue.fx.movement.at(beat, phase) {
            look.pan = pt[0];
            look.tilt = pt[1];
            look.moving = true;
        }
        for c in cue.channels.iter().take(arklight_live_protocol::show::MAX_RAW_CHANNELS) {
            look.set_raw(c.channel, c.value);
        }
    }
}

/// Un pattern à `local` temps de son début : chaque pas actif allume sa ligne (HTP), la couleur
/// du pas l'emporte (LTP).
fn apply_pattern(pattern: &Pattern, targets: &[Vec<usize>], local: f64, beats_per_bar: u32, gain: f64, out: &mut [FixtureLook]) {
    let (index, phase) = pattern.step_at(local, beats_per_bar);
    for (row, targets) in pattern.rows.iter().zip(targets) {
        let v = row.steps.get(index).copied().unwrap_or(0.0);
        if !(v.is_finite() && v > 0.0) {
            continue;
        }
        let env = match row.mode {
            StepMode::Gate => 1.0,
            StepMode::Trigger => (-phase * 4.0).exp(),
        };
        let level = (v.min(1.0) * env * gain).clamp(0.0, 1.0);
        for &i in targets {
            if let Some(look) = out.get_mut(i) {
                look.level = look.level.max(level);
                look.color = row.color;
                look.tone = None;
            }
        }
    }
}

/// Enveloppe d'intensité d'un effet (0..1).
pub fn envelope(effect: CueEffect, beat: f64, start: f64) -> f64 {
    envelope_at(effect, beat, start, 0.0, 0, 1)
}

/// Enveloppe du projecteur `k` sur `n`, décalée de `phase` (fraction du cycle de l'effet).
pub fn envelope_at(effect: CueEffect, beat: f64, start: f64, phase: f64, k: usize, n: usize) -> f64 {
    let pos = |v: f64, default: f64| if v.is_finite() && v > 0.0 { v } else { default };
    match effect {
        CueEffect::Static => 1.0,
        CueEffect::BeatFlash => crate::dmx::beat_flash(beat - phase),
        CueEffect::Pulse { every } => {
            let every = pos(every, 1.0);
            let since = (beat - start - phase * every).rem_euclid(every);
            (-since * 6.0).exp()
        }
        CueEffect::Strobe { per_beat } => {
            let per_beat = pos(per_beat, 4.0).min(16.0);
            if (beat * per_beat - phase).rem_euclid(1.0) < 0.3 { 1.0 } else { 0.0 }
        }
        CueEffect::Chase { per_beat } => {
            // un projecteur après l'autre, dans l'ordre de la liste visée
            let step = ((beat - start) * pos(per_beat, 4.0).min(32.0)).floor() as i64;
            if step.rem_euclid(n.max(1) as i64) as usize == k { 1.0 } else { 0.0 }
        }
        CueEffect::Wave { beats } => 0.5 + 0.5 * (std::f64::consts::TAU * ((beat - start) / pos(beats, 4.0) - phase)).cos(),
        CueEffect::Random { per_beat } => {
            let step = (beat * pos(per_beat, 2.0).min(32.0)).floor() as i64;
            // tirage reproductible (même temps, même projecteur : même résultat)
            let mut h = (step as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (k as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
            h ^= h >> 31;
            h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            h ^= h >> 29;
            if h & 1 == 1 { 1.0 } else { 0.0 }
        }
        CueEffect::Timer { on, every } => {
            let every = pos(every, 64.0);
            let since = (beat - start - phase * every).rem_euclid(every);
            if since < on.max(0.0) { 1.0 } else { 0.0 }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arklight_live_protocol::show::{Clip as ShowClip, FixturePatch};

    const NOLIVE: LiveSnapshot = LiveSnapshot {
        rev: 0,
        tracks: [crate::live::TrackLive { mode: TrackMode::Timeline, next: None, prev: None, level: 1.0 }; crate::live::MAX_TRACKS],
        masters: arklight_live_protocol::Masters { video: 1.0, light: 1.0, strobe: false, flash: false, crossfade: 0.5 },
        seq: crate::live::SeqLive::STOPPED,
    };

    /// Minuterie : allumée `on` temps au début de chaque période, décalable entre projecteurs.
    #[test]
    fn timer_envelope() {
        let e = CueEffect::Timer { on: 8.0, every: 64.0 };
        assert_eq!(envelope(e, 10.0, 10.0), 1.0);
        assert_eq!(envelope(e, 17.9, 10.0), 1.0);
        assert_eq!(envelope(e, 18.1, 10.0), 0.0);
        assert_eq!(envelope(e, 74.0, 10.0), 1.0, "période suivante");
        assert_eq!(envelope_at(e, 10.0, 10.0, 0.5, 1, 2), 0.0, "décalé d'une demi-période");
        assert_eq!(envelope_at(e, 42.0, 10.0, 0.5, 1, 2), 1.0);
    }

    fn cue(start: f64, length: f64, color: [f64; 3], intensity: f64, effect: CueEffect, fixtures: &[&str]) -> ShowClip {
        ShowClip { anim: Vec::new(),
            id: format!("q{start}"),
            start,
            length,
            content: ClipContent::Light(LightCue { name: "q".into(), fixtures: fixtures.iter().map(|s| s.to_string()).collect(), color, intensity, effect, fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: Default::default(), channels: Vec::new(), groups: Vec::new() }),
        }
    }

    /// Une cue en blanc à 3200 K : le projecteur garde le réglage (pour le DMX d'ARKLIGHT) et sa
    /// couleur RVB équivalente est chaude ; la cue suivante en RVB l'efface (LTP).
    #[test]
    fn white_cue_reaches_the_fixture() {
        let mut show = Show::empty("t");
        let mut warm = cue(0.0, 4.0, [1.0, 1.0, 1.0], 1.0, CueEffect::Static, &[]);
        if let ClipContent::Light(q) = &mut warm.content {
            q.tone = CueTone { mode: ColorMode::White, kelvin: 3200.0, ..CueTone::default() };
        }
        show.tracks[4].clips.push(warm);
        show.tracks[4].clips.push(cue(4.0, 4.0, [0.0, 0.0, 1.0], 1.0, CueEffect::Static, &[]));
        let (p, _) = prepare(show, 1, None, None).unwrap();
        let (mut out, mut px) = (Vec::new(), Vec::new());
        p.light_at(1.0, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        let t = out[0].tone.expect("réglage en blanc transmis");
        assert_eq!((t.mode, t.kelvin), (ColorMode::White, 3200.0));
        assert!(out[0].color[0] > out[0].color[2], "3200 K : plus de rouge que de bleu {:?}", out[0].color);
        p.light_at(5.0, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].tone, None, "cue RVB suivante : plus de réglage en blanc");
        assert_eq!(out[0].color, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn htp_and_ltp() {
        let mut show = Show::empty("t");
        show.fixtures.push(FixturePatch { id: "par2".into(), name: "PAR 2".into(), fixture: "astera.ax9".into(), mode: "4".into(), address: 10, ..Default::default() });
        show.tracks[4].clips.push(cue(0.0, 8.0, [1.0, 0.0, 0.0], 0.5, CueEffect::Static, &[]));
        show.tracks[5].clips.push(cue(4.0, 8.0, [0.0, 0.0, 1.0], 0.3, CueEffect::Static, &["par2"]));
        let (p, warnings) = prepare(show, 1, None, None).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let mut out = Vec::new();
        let mut px: Vec<[f64; 3]> = Vec::new();
        p.light_at(2.0, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0], FixtureLook { level: 0.5, color: [1.0, 0.0, 0.0], ..FixtureLook::OFF });
        assert_eq!(out[1], FixtureLook { level: 0.5, color: [1.0, 0.0, 0.0], ..FixtureLook::OFF });
        p.light_at(5.0, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        // par2 : intensité la plus haute (0,5), couleur du dernier cue (bleu)
        assert_eq!(out[1], FixtureLook { level: 0.5, color: [0.0, 0.0, 1.0], ..FixtureLook::OFF });
        assert_eq!(out[0].color, [1.0, 0.0, 0.0]);
        p.light_at(10.0, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 0.0);
        assert_eq!(out[1].level, 0.3);
    }

    #[test]
    fn muted_track_is_silent_and_bad_show_refused() {
        let mut show = Show::empty("t");
        show.tracks[4].clips.push(cue(0.0, 8.0, [1.0, 1.0, 1.0], 1.0, CueEffect::Static, &[]));
        show.tracks[4].mute = true;
        let (p, _) = prepare(show.clone(), 1, None, None).unwrap();
        let mut out = Vec::new();
        let mut px: Vec<[f64; 3]> = Vec::new();
        p.light_at(1.0, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 0.0);
        show.bpm = f64::NAN;
        assert!(prepare(show, 2, None, None).is_err());
    }

    #[test]
    fn missing_media_is_a_warning() {
        let mut show = Show::demo(Some("introuvable.mov"), 120.0);
        let again = show.tracks[3].clips[0].clone();
        show.tracks[3].clips.push(arklight_live_protocol::show::Clip { id: "c9".into(), start: 8000.0, ..again });
        let (p, warnings) = prepare(show, 1, None, None).unwrap();
        assert_eq!(warnings.len(), 1);
        assert!(p.video_at(0.0).is_none());
    }

    #[test]
    fn demo_song_file_plays() {
        let show: Show = serde_json::from_str(include_str!("../../shows/demo-morceau.json")).unwrap();
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../shows");
        let (p, _warnings) = prepare(show, 1, Some(&base), None).unwrap();
        let mut out = Vec::new();
        let mut px: Vec<[f64; 3]> = Vec::new();
        // intro : bleu fixe à 60 %, entré en fondu sur 2 mesures
        p.light_at(10.0, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0], FixtureLook { level: 0.6, color: [0.165, 0.302, 1.0], ..FixtureLook::OFF });
        p.light_at(4.0, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert!((out[0].level - 0.3).abs() < 1e-9, "{:?}", out[0]);
        // strobe avant le drop (L2) par-dessus la montée : HTP
        p.light_at(60.05, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 1.0);
        // pas de vidéo entre 32 et 64
        assert!(p.video_at(40.0).is_none());
        // drop : le pattern de L2 rougit le PAR sur le pas 1 (gate), par-dessus le flash blanc de L1
        p.light_at(64.0 + 0.1, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0], FixtureLook { level: 1.0, color: [1.0, 0.165, 0.165], ..FixtureLook::OFF });
    }

    #[test]
    fn video_edges_include_pending_switches() {
        let mut show = Show::empty("t");
        show.tracks[3].clips.push(ShowClip { anim: Vec::new(),
            id: "v".into(),
            start: 8.0,
            length: 8.0,
            content: ClipContent::Video(arklight_live_protocol::show::VideoClip { media: "absent.mov".into(), media_bpm: 120.0, offset: 0.0, opacity: 1.0, fade_in: 0.0, fade_out: 0.0, title: None, effects: Vec::new(), ..Default::default() }),
        });
        let (p, _) = prepare(show, 3, None, None).unwrap();
        let mut live = NOLIVE;
        live.rev = 3;
        live.tracks[3].next = Some((TrackMode::Stopped, 12.0));
        let mut out = Vec::new();
        p.video_edges(4.0, 20.0, &live, &mut out);
        assert_eq!(out, vec![12.0], "média illisible : seule la bascule à venir compte");
        // avec un média lisible, les bords du clip comptent aussi
        let dir = std::env::temp_dir().join(format!("arklight-live-edges-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("e.mov");
        crate::video::testclip::TestClip { width: 16, height: 8, fps: 10, bpm: 120.0, beats: 4 }.write(&path).unwrap();
        let mut show = Show::empty("t");
        show.tracks[3].clips.push(ShowClip { anim: Vec::new(),
            id: "v".into(),
            start: 8.0,
            length: 8.0,
            content: ClipContent::Video(arklight_live_protocol::show::VideoClip { media: path.to_string_lossy().into_owned(), media_bpm: 120.0, offset: 0.0, opacity: 1.0, fade_in: 0.0, fade_out: 0.0, title: None, effects: Vec::new(), ..Default::default() }),
        });
        let (p, _) = prepare(show, 3, None, None).unwrap();
        p.video_edges(4.0, 20.0, &live, &mut out);
        out.sort_by(f64::total_cmp);
        assert_eq!(out, vec![8.0, 12.0, 16.0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Réglages de FilmCraft : vitesse, lecture à l'envers, place dans le canvas, fusion.
    #[test]
    fn clip_speed_transform_and_blend() {
        let dir = std::env::temp_dir().join(format!("arklight-live-speed-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("s.mov");
        crate::video::testclip::TestClip { width: 16, height: 8, fps: 10, bpm: 120.0, beats: 4 }.write(&path).unwrap();
        let mut v = arklight_live_protocol::show::VideoClip { media: path.to_string_lossy().into_owned(), offset: 1.0, ..Default::default() };
        v.speed = 2.0;
        v.transform.x = 0.25;
        v.transform.rotate = 90.0;
        v.blend = arklight_live_protocol::show::Blend::Screen;
        v.fit = arklight_live_protocol::show::Fit::Fill;
        let mut show = Show::empty("t");
        show.tracks[0].clips.push(ShowClip { anim: Vec::new(), id: "a".into(), start: 4.0, length: 8.0, content: ClipContent::Video(v.clone()) });
        v.reverse = true;
        v.speed = 1.0;
        show.tracks[1].clips.push(ShowClip { anim: Vec::new(), id: "b".into(), start: 4.0, length: 8.0, content: ClipContent::Video(v) });
        let (p, _) = prepare(show, 1, None, None).unwrap();
        let mut out = Vec::new();
        p.layers_at(7.0, &LiveSnapshot::default(), &mut out);
        assert_eq!(out.len(), 2);
        let mut locals: Vec<f64> = out.iter().map(|l| l.local).collect();
        locals.sort_by(f64::total_cmp);
        assert_eq!(locals, vec![1.0 - 3.0, 3.0 * 2.0 + 1.0], "à l'envers ; deux fois plus vite, depuis le décalage");
        let pl = out[0].place;
        assert_eq!((pl.x, pl.blend, pl.fit), (0.25, 2, 1));
        assert!((pl.rot - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn layers_bottom_to_top() {
        let dir = std::env::temp_dir().join(format!("arklight-live-layers-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("l.mov");
        crate::video::testclip::TestClip { width: 16, height: 8, fps: 10, bpm: 120.0, beats: 4 }.write(&path).unwrap();
        let media = path.to_string_lossy().into_owned();
        let mut show = Show::empty("t");
        let clip = |start: f64, opacity: f64| ShowClip { anim: Vec::new(),
            id: format!("v{start}"),
            start,
            length: 8.0,
            content: ClipContent::Video(arklight_live_protocol::show::VideoClip { media: media.clone(), media_bpm: 120.0, offset: 0.0, opacity, fade_in: 0.0, fade_out: 0.0, title: None, effects: Vec::new(), ..Default::default() }),
        };
        show.tracks[3].clips.push(clip(0.0, 1.0)); // V1
        show.tracks[1].clips.push(clip(4.0, 0.5)); // V3
        show.tracks[0].clips.push(clip(0.0, 0.0)); // V4 transparente : ignorée
        let (p, w) = prepare(show, 1, None, None).unwrap();
        assert!(w.is_empty(), "{w:?}");
        let mut out = Vec::new();
        p.layers_at(2.0, &NOLIVE, &mut out);
        assert_eq!(out.iter().map(|l| l.slot).collect::<Vec<_>>(), vec![0]);
        p.layers_at(5.0, &NOLIVE, &mut out);
        assert_eq!(out.iter().map(|l| (l.slot, l.opacity)).collect::<Vec<_>>(), vec![(0, 1.0), (2, 0.5)]);
        assert!((out[1].local - 1.0).abs() < 1e-9);
        // une 5e piste vidéo (ajoutée au-dessus) : sa couche est composée elle aussi
        let mut show = Show::empty("t");
        show.tracks.insert(0, arklight_live_protocol::show::Track { id: "V5".into(), kind: TrackKind::Video, name: "Vidéo 5".into(), mute: false, solo: false, lock: false, deck: None, clips: vec![clip(0.0, 1.0)] });
        let (p, _) = prepare(show, 1, None, None).unwrap();
        p.layers_at(2.0, &NOLIVE, &mut out);
        assert_eq!(out.iter().map(|l| l.slot).collect::<Vec<_>>(), vec![4], "la piste V5 est la 5e couche");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pattern_block_plays_steps() {
        use arklight_live_protocol::show::{Pattern, PatternRef, PatternRow};
        let mut show = Show::empty("t");
        let mut p = Pattern::new("p1", "Strobe 5 et 13", 16, 1);
        p.rows[0].steps[4] = 1.0; // pas 5
        p.rows[0].steps[12] = 0.5; // pas 13
        let mut rouge = PatternRow::new("Rouge", 16);
        rouge.color = [1.0, 0.0, 0.0];
        rouge.mode = StepMode::Gate;
        rouge.steps[0] = 1.0;
        p.rows.push(rouge);
        show.patterns.push(p);
        show.tracks[4].clips.push(ShowClip { anim: Vec::new(), id: "b".into(), start: 4.0, length: 8.0, content: ClipContent::Pattern(PatternRef { pattern: "p1".into() }) });
        let (prep, _) = prepare(show, 1, None, None).unwrap();
        let mut out = Vec::new();
        let mut px: Vec<[f64; 3]> = Vec::new();
        // pas 1 (gate rouge), au début du bloc et au 2e tour
        prep.light_at(4.1, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0], FixtureLook { level: 1.0, color: [1.0, 0.0, 0.0], ..FixtureLook::OFF });
        prep.light_at(8.1, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 1.0);
        // pas 5 : flash blanc au début du pas
        prep.light_at(5.0, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0], FixtureLook { level: 1.0, color: [1.0, 1.0, 1.0], ..FixtureLook::OFF });
        // pas 13 à mi-vélocité, en fin de pas : le flash a décru
        prep.light_at(7.0 + 0.2, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert!(out[0].level > 0.0 && out[0].level < 0.5, "{:?}", out[0]);
        // pas éteint, et hors du bloc
        prep.light_at(4.6, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 0.0);
        prep.light_at(12.5, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 0.0);
    }

    #[test]
    fn video_pattern_strobes_the_clip() {
        use arklight_live_protocol::show::{Pattern, PatternRef, PatternRow};
        let dir = std::env::temp_dir().join(format!("arklight-live-vpat-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("s.mov");
        crate::video::testclip::TestClip { width: 16, height: 8, fps: 10, bpm: 120.0, beats: 4 }.write(&path).unwrap();
        let mut show = Show::empty("t");
        // 16 pas sur une mesure de 4 temps : un pas = un quart de temps
        let mut p = Pattern::new("p1", "Vidéo", 16, 1);
        p.rows.clear();
        let mut row = PatternRow::new("Clip", 16);
        row.media = Some(path.to_string_lossy().into_owned());
        row.steps[0] = 1.0; // pas 1, déclencher : éclat qui décroît
        row.mode = StepMode::Trigger;
        p.rows.push(row);
        let mut held = PatternRow::new("Maintenu", 16);
        held.media = Some(path.to_string_lossy().into_owned());
        held.mode = StepMode::Gate;
        held.steps[4] = 0.8; // pas 5, maintenu
        p.rows.push(held);
        show.patterns.push(p);
        show.tracks[3].clips.push(ShowClip { anim: Vec::new(), id: "b".into(), start: 0.0, length: 8.0, content: ClipContent::Pattern(PatternRef { pattern: "p1".into() }) });
        let (prep, w) = prepare(show, 1, None, None).unwrap();
        assert!(w.is_empty(), "{w:?}");
        let mut out = Vec::new();
        // début du pas 1 : plein ; fin du pas 1 : presque éteint
        prep.layers_at(0.01, &NOLIVE, &mut out);
        assert!(out.len() == 1 && out[0].opacity > 0.9, "{:?}", out.iter().map(|l| l.opacity).collect::<Vec<_>>());
        prep.layers_at(0.23, &NOLIVE, &mut out);
        assert!(out.is_empty() || out[0].opacity < 0.1);
        // pas 2 éteint
        prep.layers_at(0.3, &NOLIVE, &mut out);
        assert!(out.is_empty());
        // pas 5 maintenu, à 0,8 pendant tout le pas, et au tour suivant
        prep.layers_at(1.2, &NOLIVE, &mut out);
        assert_eq!(out.len(), 1);
        assert!((out[0].opacity - 0.8).abs() < 1e-9);
        prep.layers_at(5.2, &NOLIVE, &mut out);
        assert!((out[0].opacity - 0.8).abs() < 1e-9);
        // hors du bloc
        prep.layers_at(8.5, &NOLIVE, &mut out);
        assert!(out.is_empty());
        // les bords des pas comptent pour le lecteur
        let mut edges = Vec::new();
        prep.video_edges(0.9, 1.6, &NOLIVE, &mut edges);
        assert!(edges.iter().any(|e| (e - 1.0).abs() < 1e-9) && edges.iter().any(|e| (e - 1.25).abs() < 1e-9), "{edges:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Séquenceur : un pas éteint de la ligne de la piste éteint sa cue pendant ce pas ; ligne
    /// coupée ou séquenceur arrêté : la cue joue normalement.
    #[test]
    fn sequencer_gates_the_track() {
        use arklight_live_protocol::show::Pattern;
        let mut show = Show::empty("t");
        show.tracks[4].clips.push(cue(0.0, 16.0, [1.0, 1.0, 1.0], 1.0, CueEffect::Static, &[]));
        let track = show.tracks[4].id.clone();
        let mut pat = Pattern::sequencer("a", "A", 16, 1);
        pat.lane_mut(&track).steps = vec![1.0; 16];
        pat.lane_mut(&track).steps[1] = 0.0; // pas 2 (0,25 à 0,5 temps) éteint
        show.patterns.push(pat);
        let (p, _) = prepare(show, 1, None, None).unwrap();
        let mut live = NOLIVE;
        live.rev = 1;
        live.seq.current = Some(0);
        let mut out = Vec::new();
        let mut px: Vec<[f64; 3]> = Vec::new();
        p.light_at(0.1, &live, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 1.0);
        p.light_at(0.3, &live, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 0.0, "pas éteint");
        p.light_at(4.3, &live, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 0.0, "le motif se répète à chaque mesure");
        live.seq.current = None;
        p.light_at(0.3, &live, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 1.0, "séquenceur arrêté : la piste joue normalement");
    }

    /// Ligne d'effet du séquenceur : l'effet s'ajoute au clip de la piste sur ses pas allumés.
    #[test]
    fn sequencer_effect_lane_adds_the_effect() {
        use arklight_live_protocol::show::{Pattern, VIDEO_EFFECTS};
        let dir = std::env::temp_dir().join(format!("arklight-live-fxlane-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("f.mov");
        crate::video::testclip::TestClip { width: 16, height: 8, fps: 10, bpm: 120.0, beats: 4 }.write(&path).unwrap();
        let mut show = Show::empty("t");
        show.tracks[0].clips.push(ShowClip { anim: Vec::new(), id: "v".into(), start: 0.0, length: 16.0, content: ClipContent::Video(arklight_live_protocol::show::VideoClip { media: path.to_string_lossy().into_owned(), ..Default::default() }) });
        let track = show.tracks[0].id.clone();
        let mut pat = Pattern::sequencer("a", "A", 16, 1);
        pat.fx_lane_mut(&track, "glitch_slices", 0.0).steps[1] = 1.0; // pas 2 : de 0,25 à 0,5 temps
        show.patterns.push(pat);
        let (p, _) = prepare(show, 1, None, None).unwrap();
        let mut live = NOLIVE;
        live.rev = 1;
        live.seq.current = Some(0);
        let mut out = Vec::new();
        p.layers_at(0.1, &live, &mut out);
        assert_eq!(out[0].effects[0][0], 0.0, "pas 1 éteint : pas d'effet");
        assert_eq!(out[0].opacity, 1.0, "une ligne d'effet ne coupe pas la piste");
        p.layers_at(0.3, &live, &mut out);
        let code = (VIDEO_EFFECTS.iter().position(|e| e.0 == "glitch_slices").unwrap() + 1) as f32;
        assert_eq!(out[0].effects[0], [code, 1.0], "pas 2 allumé : l'effet joue");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sequencer_effect_lane_gates_the_clip_effect() {
        use arklight_live_protocol::show::{Pattern, VIDEO_EFFECTS, VideoEffect};
        let dir = std::env::temp_dir().join(format!("arklight-live-fxgate-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("g.mov");
        crate::video::testclip::TestClip { width: 16, height: 8, fps: 10, bpm: 120.0, beats: 4 }.write(&path).unwrap();
        let mut show = Show::empty("t");
        let effects = vec![VideoEffect { kind: "glitch_vhs".into(), amount: 0.5 }];
        show.tracks[0].clips.push(ShowClip { anim: Vec::new(), id: "v".into(), start: 0.0, length: 16.0, content: ClipContent::Video(arklight_live_protocol::show::VideoClip { media: path.to_string_lossy().into_owned(), effects, ..Default::default() }) });
        let track = show.tracks[0].id.clone();
        assert_eq!(show.track_effects(&track), vec!["glitch_vhs".to_string()]);
        let mut pat = Pattern::sequencer("a", "A", 16, 1);
        pat.fx_lane_mut(&track, "glitch_vhs", 1.0).steps[0] = 0.0; // effet du clip coupé sur le pas 1
        show.patterns.push(pat);
        let (p, _) = prepare(show, 1, None, None).unwrap();
        let mut live = NOLIVE;
        live.rev = 1;
        live.seq.current = Some(0);
        let mut out = Vec::new();
        let code = (VIDEO_EFFECTS.iter().position(|e| e.0 == "glitch_vhs").unwrap() + 1) as f32;
        p.layers_at(0.1, &live, &mut out);
        assert!(out[0].effects.iter().all(|e| e[0] != code), "pas 1 éteint : l'effet du clip est coupé");
        p.layers_at(0.3, &live, &mut out);
        assert_eq!(out[0].effects.iter().filter(|e| e[0] == code).count(), 1, "pas 2 allumé : l'effet du clip, une seule fois");
        assert!(out[0].effects.iter().any(|e| *e == [code, 0.5]), "son dosage est gardé");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keyframes_animate_video_and_light() {
        use arklight_live_protocol::anim::{set_curve, set_key, Curve};
        let dir = std::env::temp_dir().join(format!("arklight-live-keys-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("k.mov");
        crate::video::testclip::TestClip { width: 16, height: 8, fps: 10, bpm: 120.0, beats: 4 }.write(&path).unwrap();
        let mut show = Show::empty("t");
        let mut v = ShowClip { anim: Vec::new(), id: "v".into(), start: 4.0, length: 8.0, content: ClipContent::Video(arklight_live_protocol::show::VideoClip { media: path.to_string_lossy().into_owned(), effects: vec![arklight_live_protocol::show::VideoEffect { kind: "blur".into(), amount: 0.5 }], ..Default::default() }) };
        set_key(&mut v.anim, "opacity", 0.0, 0.0);
        set_key(&mut v.anim, "opacity", 4.0, 1.0);
        set_key(&mut v.anim, "rotate", 0.0, 0.0);
        set_key(&mut v.anim, "rotate", 8.0, 90.0);
        set_key(&mut v.anim, "effect_amount_0", 0.0, 1.0);
        show.tracks[3].clips.push(v);
        let mut q = cue(0.0, 8.0, [1.0, 1.0, 1.0], 1.0, CueEffect::Static, &[]);
        set_key(&mut q.anim, "intensity", 0.0, 0.0);
        set_key(&mut q.anim, "intensity", 4.0, 1.0);
        set_curve(&mut q.anim, 0.0, Curve::Hold);
        set_key(&mut q.anim, "red", 0.0, 0.2);
        show.tracks[4].clips.push(q);
        let (p, w) = prepare(show, 1, None, None).unwrap();
        assert!(w.is_empty(), "{w:?}");
        let mut out = Vec::new();
        p.layers_at(6.0, &NOLIVE, &mut out);
        assert_eq!(out.len(), 1);
        assert!((out[0].opacity - 0.5).abs() < 1e-9, "opacité à mi-chemin");
        assert!((out[0].place.rot - 22.5f32.to_radians()).abs() < 1e-4, "quart du chemin");
        assert_eq!(out[0].effects[0][1], 1.0, "réglage de l'effet animé");
        p.layers_at(11.0, &NOLIVE, &mut out);
        assert_eq!(out[0].opacity, 1.0, "après la dernière clé : sa valeur");
        let mut look = Vec::new();
        let mut px: Vec<[f64; 3]> = Vec::new();
        p.light_at(3.0, &NOLIVE, &VideoColors::default(), &Default::default(), &mut look, &mut px);
        assert_eq!(look[0].level, 0.0, "maintien jusqu'à la clé suivante");
        assert_eq!(look[0].color, [0.2, 1.0, 1.0], "rouge animé, vert et bleu de la cue");
        p.light_at(5.0, &NOLIVE, &VideoColors::default(), &Default::default(), &mut look, &mut px);
        assert_eq!(look[0].level, 1.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cue_fades() {
        let mut show = Show::empty("t");
        let mut c = cue(0.0, 16.0, [1.0, 1.0, 1.0], 1.0, CueEffect::Static, &[]);
        if let ClipContent::Light(q) = &mut c.content {
            q.fade_in = 4.0;
            q.fade_out = 8.0;
        }
        show.tracks[4].clips.push(c);
        let (p, _) = prepare(show, 1, None, None).unwrap();
        let mut out = Vec::new();
        let mut px: Vec<[f64; 3]> = Vec::new();
        p.light_at(1.0, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 0.25);
        p.light_at(6.0, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 1.0);
        p.light_at(12.0, &NOLIVE, &VideoColors::default(), &Default::default(), &mut out, &mut px);
        assert_eq!(out[0].level, 0.5);
    }

    #[test]
    fn effects() {
        assert_eq!(envelope(CueEffect::Static, 3.3, 0.0), 1.0);
        assert!((envelope(CueEffect::Pulse { every: 4.0 }, 8.0, 0.0) - 1.0).abs() < 1e-9);
        assert!(envelope(CueEffect::Pulse { every: 4.0 }, 10.0, 0.0) < 0.01);
        assert_eq!(envelope(CueEffect::Strobe { per_beat: 4.0 }, 0.05, 0.0), 1.0);
        assert_eq!(envelope(CueEffect::Strobe { per_beat: 4.0 }, 0.2, 0.0), 0.0);
    }
}
