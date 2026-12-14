//! Bibliothèque de patterns du séquenceur (retour du 14/12) : des patterns tout prêts
//! (quatre temps, contretemps, alterné, chenillard, montée…) et ceux qu'on y enregistre
//! (`patterns.json` du dossier des réglages), utilisables dans tous les shows.
//!
//! Un pattern de la bibliothèque ne connaît pas les pistes d'un show : ses lignes visent « la
//! 1re piste vidéo » (couche du bas, V1), « la 2e piste lumière »… Ajouté à un show, chaque ligne
//! va à la piste de ce rang (les lignes sans piste sont laissées de côté).

use arklight_live_protocol::show::{Lane, PATTERN_BARS, PATTERN_STEPS, Pattern, Show, TrackKind};
use serde::{Deserialize, Serialize};

/// Ligne d'un pattern de la bibliothèque : famille (`video` / `light`), rang de la piste dans
/// sa famille (0 : la première, dans l'ordre du Live), effet éventuel, pas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibLane {
    pub family: String,
    pub rank: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<String>,
    #[serde(default = "yes")]
    pub on: bool,
    pub steps: Vec<f64>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibPattern {
    pub name: String,
    pub steps: u32,
    pub bars: u32,
    pub lanes: Vec<LibLane>,
}

/// Pistes d'une famille par rang : vidéo depuis la couche du bas (V1, le fond le plus souvent ;
/// le show range les pistes vidéo du haut vers le bas), lumière dans l'ordre (L1, L2…).
fn family_tracks<'a>(show: &'a Show, family: &str) -> Vec<&'a arklight_live_protocol::show::Track> {
    if family == "light" {
        show.tracks.iter().filter(|t| t.kind == TrackKind::Light).collect()
    } else {
        show.tracks.iter().rev().filter(|t| t.kind == TrackKind::Video).collect()
    }
}

impl LibPattern {
    /// Pattern d'un show rangé pour la bibliothèque (lignes visant des rangs de pistes).
    pub fn from_pattern(p: &Pattern, show: &Show) -> LibPattern {
        let lanes = p
            .lanes
            .iter()
            .filter_map(|l| {
                let track = show.tracks.iter().find(|t| t.id == l.track)?;
                let family = if track.kind == TrackKind::Light { "light" } else { "video" };
                let rank = family_tracks(show, family).iter().position(|t| t.id == track.id)?;
                Some(LibLane { family: family.into(), rank, effect: l.effect.clone(), on: l.on, steps: l.steps.clone() })
            })
            .collect();
        LibPattern { name: p.name.clone(), steps: p.steps, bars: p.bars, lanes }
    }

    /// Pattern prêt à ajouter au show `show` : chaque ligne va à la piste de son rang.
    pub fn to_pattern(&self, id: &str, name: &str, show: &Show) -> Pattern {
        let steps = if PATTERN_STEPS.contains(&self.steps) { self.steps } else { 16 };
        let bars = if PATTERN_BARS.contains(&self.bars) { self.bars } else { 1 };
        let mut p = Pattern::sequencer(id, name, steps, bars);
        for l in &self.lanes {
            let Some(track) = family_tracks(show, &l.family).get(l.rank).map(|t| t.id.clone()) else { continue };
            let mut values = l.steps.clone();
            values.resize(steps as usize, 0.0);
            p.lanes.push(Lane { track, effect: l.effect.clone(), on: l.on, steps: values });
        }
        p
    }
}

/// Pas allumés aux positions données (les autres éteints).
fn hits(n: usize, on: &[usize]) -> Vec<f64> {
    (0..n).map(|i| f64::from(u8::from(on.contains(&i)))).collect()
}

fn lane(family: &str, rank: usize, steps: Vec<f64>) -> LibLane {
    LibLane { family: family.into(), rank, effect: None, on: true, steps }
}

/// Patterns tout prêts : (nom français, nom anglais, pattern).
pub fn presets() -> Vec<(&'static str, &'static str, LibPattern)> {
    let p = |steps: u32, bars: u32, lanes: Vec<LibLane>| LibPattern { name: String::new(), steps, bars, lanes };
    let n = 16;
    let beats = [0, 4, 8, 12];
    let offbeats = [2, 6, 10, 14];
    vec![
        ("Quatre temps", "Four on the floor", p(16, 1, vec![lane("video", 0, hits(n, &beats)), lane("light", 0, hits(n, &beats))])),
        ("Contretemps", "Offbeat", p(16, 1, vec![lane("video", 0, hits(n, &offbeats)), lane("light", 0, hits(n, &offbeats))])),
        (
            "Ping-pong",
            "Ping-pong",
            p(
                16,
                1,
                vec![
                    lane("video", 0, hits(n, &[0, 1, 2, 3, 8, 9, 10, 11])),
                    lane("video", 1, hits(n, &[4, 5, 6, 7, 12, 13, 14, 15])),
                    lane("light", 0, hits(n, &beats)),
                    lane("light", 1, hits(n, &offbeats)),
                ],
            ),
        ),
        (
            "Chenillard",
            "Chaser",
            p(
                16,
                1,
                vec![
                    lane("video", 0, hits(n, &[0, 1, 2, 3])),
                    lane("video", 1, hits(n, &[4, 5, 6, 7])),
                    lane("video", 2, hits(n, &[8, 9, 10, 11])),
                    lane("video", 3, hits(n, &[12, 13, 14, 15])),
                    lane("light", 0, hits(n, &[0, 1, 2, 3, 4, 5, 6, 7])),
                    lane("light", 1, hits(n, &[8, 9, 10, 11, 12, 13, 14, 15])),
                ],
            ),
        ),
        ("Demi-temps", "Half-time", p(16, 2, vec![lane("video", 0, hits(n, &[0, 1, 2, 8, 9, 10])), lane("light", 0, hits(n, &[0, 8]))])),
        (
            "Breakbeat",
            "Breakbeat",
            p(
                16,
                1,
                vec![
                    lane("video", 0, hits(n, &[0, 6, 10])),
                    lane("video", 1, hits(n, &[4, 12])),
                    lane("light", 0, hits(n, &[0, 6, 10])),
                    lane("light", 1, hits(n, &[4, 12])),
                ],
            ),
        ),
        ("Stroboscope", "Strobe", p(16, 1, vec![lane("video", 0, hits(n, &[0, 2, 4, 6, 8, 10, 12, 14])), lane("light", 0, hits(n, &[0, 2, 4, 6, 8, 10, 12, 14]))])),
        (
            "Montée",
            "Build-up",
            p(32, 4, vec![lane("video", 0, hits(32, &[0, 8, 16, 20, 24, 26, 28, 29, 30, 31])), lane("light", 0, hits(32, &[0, 8, 16, 20, 24, 26, 28, 29, 30, 31]))]),
        ),
        (
            "Glitch sur le temps",
            "Glitch on the beat",
            p(
                16,
                1,
                vec![
                    LibLane { family: "video".into(), rank: 0, effect: Some("glitch_slices".into()), on: true, steps: hits(n, &[3, 7, 11, 14, 15]) },
                    LibLane { family: "video".into(), rank: 0, effect: Some("glitch_chroma".into()), on: true, steps: hits(n, &[0, 8]) },
                    lane("light", 0, hits(n, &beats)),
                ],
            ),
        ),
    ]
}

fn path() -> Option<std::path::PathBuf> {
    crate::settings::dir().map(|d| d.join("patterns.json"))
}

/// Patterns enregistrés par l'utilisateur (fichier absent ou abîmé : aucun).
pub fn saved() -> Vec<LibPattern> {
    path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Enregistre la liste (fichier temporaire puis remplacement).
fn write(list: &[LibPattern]) -> Result<(), String> {
    let path = path().ok_or("dossier des réglages introuvable")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

/// Ajoute un pattern à la bibliothèque ; un pattern du même nom est remplacé.
pub fn save(p: LibPattern) -> Result<(), String> {
    let mut list = saved();
    list.retain(|q| q.name != p.name);
    list.push(p);
    write(&list)
}

/// Retire de la bibliothèque le pattern enregistré `name`.
pub fn remove(name: &str) -> Result<(), String> {
    let mut list = saved();
    list.retain(|q| q.name != name);
    write(&list)
}

/// Toute la bibliothèque, dans l'ordre du menu : (nom affiché, pattern, enregistré par l'utilisateur).
pub fn all() -> Vec<(String, LibPattern, bool)> {
    let mut v: Vec<(String, LibPattern, bool)> = presets().into_iter().map(|(fr, en, p)| (crate::lang::tr(fr, en).to_string(), p, false)).collect();
    v.extend(saved().into_iter().map(|p| (format!("★ {}", p.name), p.clone(), true)));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les patterns tout prêts sont justes : longueurs connues, autant de valeurs que de pas.
    #[test]
    fn presets_are_well_formed() {
        let list = presets();
        assert!(list.len() >= 8);
        for (name, _, p) in &list {
            assert!(PATTERN_STEPS.contains(&p.steps) && PATTERN_BARS.contains(&p.bars), "{name}");
            for l in &p.lanes {
                assert_eq!(l.steps.len(), p.steps as usize, "{name}");
                assert!(l.steps.iter().any(|v| *v > 0.0), "{name} : une ligne sans pas allumé");
                if let Some(fx) = &l.effect {
                    assert!(arklight_live_protocol::show::VIDEO_EFFECTS.iter().any(|e| e.0 == fx.as_str()), "{name} : effet {fx} inconnu");
                }
            }
        }
    }

    /// Un pattern rangé dans la bibliothèque puis ajouté à un autre show vise les pistes de même rang.
    #[test]
    fn library_pattern_follows_track_ranks() {
        let mut a = Show::empty("a");
        a.add_starters();
        let v2 = family_tracks(&a, "video")[1].id.clone();
        let l1 = family_tracks(&a, "light")[0].id.clone();
        let mut p = Pattern::sequencer("q1", "Mon pattern", 16, 1);
        p.lane_mut(&v2).steps = hits(16, &[0, 4]);
        p.lane_mut(&l1).steps = hits(16, &[2]);
        let lib = LibPattern::from_pattern(&p, &a);
        // rang 0 : la couche vidéo du bas (V1)
        assert_eq!(family_tracks(&a, "video")[0].id, a.tracks.iter().rfind(|t| t.kind == TrackKind::Video).unwrap().id);
        assert_eq!(lib.lanes.len(), 2);
        assert_eq!((lib.lanes[0].family.as_str(), lib.lanes[0].rank), ("video", 1));
        // relu depuis le fichier : identique
        let text = serde_json::to_string(&lib).unwrap();
        assert_eq!(serde_json::from_str::<LibPattern>(&text).unwrap(), lib);
        // un show dont les pistes portent d'autres noms
        let mut b = Show::empty("b");
        b.add_starters();
        for t in &mut b.tracks {
            t.id = format!("x{}", t.id);
        }
        let q = lib.to_pattern("q9", "Copie", &b);
        assert_eq!(q.lanes[0].track, family_tracks(&b, "video")[1].id);
        assert_eq!(q.lanes[0].steps, hits(16, &[0, 4]));
        assert_eq!(q.lanes[1].track, family_tracks(&b, "light")[0].id);
        // un show trop petit : les lignes sans piste sont laissées de côté
        let preset = presets().into_iter().find(|(fr, ..)| *fr == "Chenillard").unwrap().2;
        let mut small = Show::empty("c");
        small.add_starters();
        let videos = family_tracks(&small, "video").len();
        let q = preset.to_pattern("q1", "C", &small);
        assert_eq!(q.lanes.iter().filter(|l| family_tracks(&small, "video").iter().any(|t| t.id == l.track)).count(), videos.min(4));
    }
}
