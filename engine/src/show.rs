//! Show préparé : la timeline prête à jouer, sans aucun chargement pendant le jeu.
//!
//! `prepare` ouvre les clips et construit le patch (dans le fil qui reçoit le show, jamais dans
//! les boucles temps réel), puis le moteur bascule d'un coup sur le nouveau show. Les boucles de
//! rendu et DMX ne font que lire ce qui est prêt.

use crate::dmx::Patch;
use crate::live::{LiveSnapshot, TrackMode, launch_fade};
use crate::video::Clip;
use arklight_live_protocol::show::{ClipContent, CueEffect, LightCue, Pattern, Show, StepMode, TrackKind, fade_factor};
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
    pub dmx_target: String,
    pub universe: u16,
    /// clips ouverts (partagés d'un show au suivant quand le média ne change pas)
    pub clips: Vec<Arc<Clip>>,
    /// mapping de projection prêt à dessiner (maillages, masques)
    pub mapping: Arc<crate::video::mapping::PreparedMapping>,
}

struct VideoLayer {
    /// rang de la piste dans `show.tracks`
    track: usize,
    /// piste jouée (ni muette, ni coupée par un solo)
    audible: bool,
    clips: Vec<PlacedVideo>,
}

/// Une case de la grille live, prête à jouer.
enum PreparedSlot {
    /// média illisible, piste muette… : la case ne joue rien
    Nothing,
    Video { offset: f64, opacity: f64, fade_in: f64, clip: Arc<Clip> },
    Cue { cue: LightCue, targets: Vec<usize> },
    Pattern { pattern: Pattern, targets: Vec<Vec<usize>> },
}

struct PlacedVideo {
    start: f64,
    end: f64,
    offset: f64,
    opacity: f64,
    fade_in: f64,
    fade_out: f64,
    clip: Arc<Clip>,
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
    track: usize,
    start: f64,
    end: f64,
    cue: LightCue,
    /// projecteurs visés (indices dans `patches`)
    targets: Vec<usize>,
}

/// Nombre de couches vidéo composées (les 4 pistes vidéo de la V1).
pub const MAX_LAYERS: usize = 4;

/// Une couche visible : emplacement (0 = la plus basse), clip, position dans le clip, opacité.
pub struct LayerFrame {
    pub slot: usize,
    pub clip: Arc<Clip>,
    pub local: f64,
    pub opacity: f64,
}

/// Ce que vaut un projecteur à un instant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FixtureLook {
    pub level: f64,
    pub color: [f64; 3],
}

impl FixtureLook {
    pub const OFF: FixtureLook = FixtureLook { level: 0.0, color: [1.0, 1.0, 1.0] };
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
        let cfg = crate::dmx::DmxConfig { target: show.dmx.target.clone(), universe: show.dmx.universe, fixture: f.fixture.clone(), mode: f.mode.clone(), address: f.address };
        match Patch::new(&cfg) {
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
            opened.insert((c.path.clone(), c.media_bpm.to_bits()), c.clone());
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
    // ouvre un média (une seule fois par média et tempo d'origine)
    let mut open = |media: &str, media_bpm: f64, track: &str, warnings: &mut Vec<String>| -> Option<Arc<Clip>> {
        let path = resolve(media, base);
        let key = (path.clone(), media_bpm.to_bits());
        let clip = match opened.get(&key) {
            Some(clip) => Some(clip.clone()),
            None if failed.contains(&path) => None,
            None => match Clip::open(&path, media_bpm) {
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
                if audible {
                    for c in &track.clips {
                        let ClipContent::Video(v) = &c.content else { continue };
                        if let Some(clip) = open(&v.media, v.media_bpm, &track.id, &mut warnings) {
                            clips.push(PlacedVideo { start: c.start, end: c.end(), offset: v.offset, opacity: v.opacity, fade_in: v.fade_in, fade_out: v.fade_out, clip });
                        }
                    }
                }
                video.push(VideoLayer { track: ti, audible, clips });
            }
            TrackKind::Light if audible => {
                light_tracks.push(ti);
                for c in &track.clips {
                    match &c.content {
                        ClipContent::Light(cue) => cues.push(PlacedCue { track: ti, start: c.start, end: c.end(), cue: cue.clone(), targets: targets_of(&cue.fixtures) }),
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
            ClipContent::Video(v) => match open(&v.media, v.media_bpm, &s.track, &mut warnings) {
                Some(clip) => PreparedSlot::Video { offset: v.offset, opacity: v.opacity, fade_in: v.fade_in, clip },
                None => PreparedSlot::Nothing,
            },
            ClipContent::Light(cue) => PreparedSlot::Cue { cue: cue.clone(), targets: targets_of(&cue.fixtures) },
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

    let prepared = PreparedShow {
        rev,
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
            clips: Vec::new(),
        }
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
                TrackMode::Timeline => layer.clips.iter().find(|p| beat >= p.start && beat < p.end).map(|p| {
                    let opacity = clamp(p.opacity) * fade_factor(beat, p.start, p.end, p.fade_in, p.fade_out);
                    (p.clip.clone(), beat - p.start + p.offset, opacity)
                }),
                TrackMode::Slot { slot: s, start } => match self.slots.get(s as usize) {
                    Some(PreparedSlot::Video { offset, opacity, fade_in, clip }) => Some((clip.clone(), (beat - start).max(0.0) + offset, clamp(*opacity) * launch_fade(beat, start, *fade_in))),
                    _ => None,
                },
                TrackMode::Stopped => None,
            };
            if let Some((clip, local, opacity)) = frame {
                let opacity = opacity * master;
                if opacity > 0.0 {
                    out.push(LayerFrame { slot, clip, local, opacity });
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

    /// Valeur de chaque projecteur à cet instant (HTP pour l'intensité, LTP pour la couleur),
    /// selon ce que suit chaque piste (timeline, grille live), puis les masters lumière, strobe
    /// et flash. Le noir général est appliqué par la boucle DMX.
    pub fn light_at(&self, beat: f64, live: &LiveSnapshot, out: &mut Vec<FixtureLook>) {
        out.clear();
        out.resize(self.patches.len(), FixtureLook::OFF);
        let on_timeline = |track: usize| live.mode(self.rev, track, beat) == TrackMode::Timeline;
        for p in &self.cues {
            if beat < p.start || beat >= p.end || !on_timeline(p.track) {
                continue;
            }
            let fade = fade_factor(beat, p.start, p.end, p.cue.fade_in, p.cue.fade_out);
            apply_cue(&p.cue, &p.targets, beat, p.start, fade, out);
        }
        for p in &self.patterns {
            if beat < p.start || beat >= p.end || !on_timeline(p.track) {
                continue;
            }
            apply_pattern(&p.pattern, &p.targets, beat - p.start, self.beats_per_bar, out);
        }
        // pistes lancées depuis la grille : par-dessus la timeline (LTP)
        for &track in &self.light_tracks {
            let TrackMode::Slot { slot, start } = live.mode(self.rev, track, beat) else { continue };
            match self.slots.get(slot as usize) {
                Some(PreparedSlot::Cue { cue, targets }) => apply_cue(cue, targets, beat, start, launch_fade(beat, start, cue.fade_in), out),
                Some(PreparedSlot::Pattern { pattern, targets }) => apply_pattern(pattern, targets, (beat - start).max(0.0), self.beats_per_bar, out),
                _ => {}
            }
        }
        // masters : intensité générale, puis strobe et flash (plein blanc, hors master)
        let m = live.masters;
        let master = if m.light.is_finite() { m.light.clamp(0.0, 1.0) } else { 1.0 };
        let strobe = if m.strobe { envelope(CueEffect::Strobe { per_beat: 4.0 }, beat, 0.0) } else { 0.0 };
        for look in out.iter_mut() {
            look.level *= master;
            if m.flash {
                *look = FixtureLook { level: 1.0, color: [1.0, 1.0, 1.0] };
            } else if m.strobe {
                *look = FixtureLook { level: strobe, color: [1.0, 1.0, 1.0] };
            }
        }
    }
}

/// Un cue sur ses projecteurs : intensité HTP, couleur LTP.
fn apply_cue(cue: &LightCue, targets: &[usize], beat: f64, start: f64, fade: f64, out: &mut [FixtureLook]) {
    let level = (cue.intensity.clamp(0.0, 1.0) * envelope(cue.effect, beat, start) * fade).clamp(0.0, 1.0);
    for &i in targets {
        if let Some(look) = out.get_mut(i) {
            look.level = look.level.max(level);
            look.color = cue.color;
        }
    }
}

/// Un pattern à `local` temps de son début : chaque pas actif allume sa ligne (HTP), la couleur
/// du pas l'emporte (LTP).
fn apply_pattern(pattern: &Pattern, targets: &[Vec<usize>], local: f64, beats_per_bar: u32, out: &mut [FixtureLook]) {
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
        let level = (v.min(1.0) * env).clamp(0.0, 1.0);
        for &i in targets {
            if let Some(look) = out.get_mut(i) {
                look.level = look.level.max(level);
                look.color = row.color;
            }
        }
    }
}

/// Enveloppe d'intensité d'un effet (0..1).
pub fn envelope(effect: CueEffect, beat: f64, start: f64) -> f64 {
    match effect {
        CueEffect::Static => 1.0,
        CueEffect::BeatFlash => crate::dmx::beat_flash(beat),
        CueEffect::Pulse { every } => {
            let every = if every.is_finite() && every > 0.0 { every } else { 1.0 };
            let since = (beat - start).rem_euclid(every);
            (-since * 6.0).exp()
        }
        CueEffect::Strobe { per_beat } => {
            let per_beat = if per_beat.is_finite() && per_beat > 0.0 { per_beat.min(16.0) } else { 4.0 };
            if (beat * per_beat).rem_euclid(1.0) < 0.3 { 1.0 } else { 0.0 }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arklight_live_protocol::show::{Clip as ShowClip, FixturePatch};

    const NOLIVE: LiveSnapshot = LiveSnapshot {
        rev: 0,
        tracks: [crate::live::TrackLive { mode: TrackMode::Timeline, next: None, prev: None }; crate::live::MAX_TRACKS],
        masters: arklight_live_protocol::Masters { video: 1.0, light: 1.0, strobe: false, flash: false },
    };

    fn cue(start: f64, length: f64, color: [f64; 3], intensity: f64, effect: CueEffect, fixtures: &[&str]) -> ShowClip {
        ShowClip {
            id: format!("q{start}"),
            start,
            length,
            content: ClipContent::Light(LightCue { name: "q".into(), fixtures: fixtures.iter().map(|s| s.to_string()).collect(), color, intensity, effect, fade_in: 0.0, fade_out: 0.0 }),
        }
    }

    #[test]
    fn htp_and_ltp() {
        let mut show = Show::empty("t");
        show.fixtures.push(FixturePatch { id: "par2".into(), name: "PAR 2".into(), fixture: "astera.ax9".into(), mode: "4".into(), address: 10 });
        show.tracks[4].clips.push(cue(0.0, 8.0, [1.0, 0.0, 0.0], 0.5, CueEffect::Static, &[]));
        show.tracks[5].clips.push(cue(4.0, 8.0, [0.0, 0.0, 1.0], 0.3, CueEffect::Static, &["par2"]));
        let (p, warnings) = prepare(show, 1, None, None).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let mut out = Vec::new();
        p.light_at(2.0, &NOLIVE, &mut out);
        assert_eq!(out[0], FixtureLook { level: 0.5, color: [1.0, 0.0, 0.0] });
        assert_eq!(out[1], FixtureLook { level: 0.5, color: [1.0, 0.0, 0.0] });
        p.light_at(5.0, &NOLIVE, &mut out);
        // par2 : intensité la plus haute (0,5), couleur du dernier cue (bleu)
        assert_eq!(out[1], FixtureLook { level: 0.5, color: [0.0, 0.0, 1.0] });
        assert_eq!(out[0].color, [1.0, 0.0, 0.0]);
        p.light_at(10.0, &NOLIVE, &mut out);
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
        p.light_at(1.0, &NOLIVE, &mut out);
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
        // intro : bleu fixe à 60 %, entré en fondu sur 2 mesures
        p.light_at(10.0, &NOLIVE, &mut out);
        assert_eq!(out[0], FixtureLook { level: 0.6, color: [0.165, 0.302, 1.0] });
        p.light_at(4.0, &NOLIVE, &mut out);
        assert!((out[0].level - 0.3).abs() < 1e-9, "{:?}", out[0]);
        // strobe avant le drop (L2) par-dessus la montée : HTP
        p.light_at(60.05, &NOLIVE, &mut out);
        assert_eq!(out[0].level, 1.0);
        // pas de vidéo entre 32 et 64
        assert!(p.video_at(40.0).is_none());
        // drop : le pattern de L2 rougit le PAR sur le pas 1 (gate), par-dessus le flash blanc de L1
        p.light_at(64.0 + 0.1, &NOLIVE, &mut out);
        assert_eq!(out[0], FixtureLook { level: 1.0, color: [1.0, 0.165, 0.165] });
    }

    #[test]
    fn video_edges_include_pending_switches() {
        let mut show = Show::empty("t");
        show.tracks[3].clips.push(ShowClip {
            id: "v".into(),
            start: 8.0,
            length: 8.0,
            content: ClipContent::Video(arklight_live_protocol::show::VideoClip { media: "absent.mov".into(), media_bpm: 120.0, offset: 0.0, opacity: 1.0, fade_in: 0.0, fade_out: 0.0 }),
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
        show.tracks[3].clips.push(ShowClip {
            id: "v".into(),
            start: 8.0,
            length: 8.0,
            content: ClipContent::Video(arklight_live_protocol::show::VideoClip { media: path.to_string_lossy().into_owned(), media_bpm: 120.0, offset: 0.0, opacity: 1.0, fade_in: 0.0, fade_out: 0.0 }),
        });
        let (p, _) = prepare(show, 3, None, None).unwrap();
        p.video_edges(4.0, 20.0, &live, &mut out);
        out.sort_by(f64::total_cmp);
        assert_eq!(out, vec![8.0, 12.0, 16.0]);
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
        let clip = |start: f64, opacity: f64| ShowClip {
            id: format!("v{start}"),
            start,
            length: 8.0,
            content: ClipContent::Video(arklight_live_protocol::show::VideoClip { media: media.clone(), media_bpm: 120.0, offset: 0.0, opacity, fade_in: 0.0, fade_out: 0.0 }),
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
        show.tracks[4].clips.push(ShowClip { id: "b".into(), start: 4.0, length: 8.0, content: ClipContent::Pattern(PatternRef { pattern: "p1".into() }) });
        let (prep, _) = prepare(show, 1, None, None).unwrap();
        let mut out = Vec::new();
        // pas 1 (gate rouge), au début du bloc et au 2e tour
        prep.light_at(4.1, &NOLIVE, &mut out);
        assert_eq!(out[0], FixtureLook { level: 1.0, color: [1.0, 0.0, 0.0] });
        prep.light_at(8.1, &NOLIVE, &mut out);
        assert_eq!(out[0].level, 1.0);
        // pas 5 : flash blanc au début du pas
        prep.light_at(5.0, &NOLIVE, &mut out);
        assert_eq!(out[0], FixtureLook { level: 1.0, color: [1.0, 1.0, 1.0] });
        // pas 13 à mi-vélocité, en fin de pas : le flash a décru
        prep.light_at(7.0 + 0.2, &NOLIVE, &mut out);
        assert!(out[0].level > 0.0 && out[0].level < 0.5, "{:?}", out[0]);
        // pas éteint, et hors du bloc
        prep.light_at(4.6, &NOLIVE, &mut out);
        assert_eq!(out[0].level, 0.0);
        prep.light_at(12.5, &NOLIVE, &mut out);
        assert_eq!(out[0].level, 0.0);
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
        p.light_at(1.0, &NOLIVE, &mut out);
        assert_eq!(out[0].level, 0.25);
        p.light_at(6.0, &NOLIVE, &mut out);
        assert_eq!(out[0].level, 1.0);
        p.light_at(12.0, &NOLIVE, &mut out);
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
