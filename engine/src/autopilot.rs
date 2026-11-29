//! Pilote automatique (V6) : enchaîne les scènes de la grille live au rythme des phrases
//! musicales (toutes les 4, 8 ou 16 mesures), comme un opérateur qui suivrait le morceau.
//!
//! - Chaque scène part **pile sur le début d'une phrase** (lancement programmé un temps avant).
//! - Avec l'entrée audio : la scène suit l'énergie de la musique — les scènes de la grille sont
//!   prises comme une montée (la première pour les passages calmes, la dernière pour les plus
//!   forts) ; l'énergie est lissée sur quelques secondes.
//! - Sans audio : les scènes s'enchaînent dans l'ordre.
//! - Jamais deux fois la même scène de suite ; un lancement à la main est respecté (le pilote
//!   repart de cette scène à la phrase suivante). Les logiciels liés (sortie OSC) suivent.

use crate::shared::{Shared, lock};
use std::time::{Duration, Instant};

/// Avance du lancement sur le début de la phrase (en temps).
const LEAD_BEATS: f64 = 1.0;

/// Choisit la scène suivante : `energy` (0..1, `None` sans audio), scène en cours.
pub fn choose(scenes: usize, current: Option<usize>, energy: Option<f64>) -> Option<usize> {
    if scenes == 0 {
        return None;
    }
    if scenes == 1 {
        return Some(0);
    }
    let pick = match energy {
        Some(e) => ((e.clamp(0.0, 1.0) * (scenes - 1) as f64).round() as usize).min(scenes - 1),
        None => current.map_or(0, |c| (c + 1) % scenes),
    };
    // jamais la même scène deux fois de suite : la voisine, du côté où l'énergie penche
    if Some(pick) == current {
        let up = energy.is_none_or(|e| e >= 0.5);
        return Some(if (up && pick + 1 < scenes) || pick == 0 { pick + 1 } else { pick - 1 });
    }
    Some(pick)
}

/// Fil du pilote automatique.
pub fn run(shared: &Shared) {
    let mut planned: Option<i64> = None;
    let mut energy = 0.0f64;
    let mut last = Instant::now();
    while !shared.quitting() {
        std::thread::sleep(Duration::from_millis(10));
        let dt = last.elapsed().as_secs_f64();
        last = Instant::now();
        // énergie : niveau et basses, lissés sur ~4 s
        let l = shared.audio_levels();
        let e = (0.5 * l.level + 0.5 * l.bass).clamp(0.0, 1.0);
        energy += (e - energy) * (dt / 4.0).min(1.0);

        let (enabled, phrase_bars) = {
            let a = lock(&shared.autopilot);
            (a.enabled, a.phrase_bars.clamp(1, 64))
        };
        let t = shared.transport();
        let show = shared.prepared();
        let scenes = show.show.scenes.len();
        if !enabled || !t.playing || scenes == 0 {
            planned = None;
            continue;
        }
        let phrase = phrase_bars as f64 * show.show.beats_per_bar.max(1) as f64;
        let index = (t.beats / phrase).floor() as i64 + 1;
        let at = index as f64 * phrase;
        {
            let mut a = lock(&shared.autopilot);
            a.next_at = at;
        }
        if planned == Some(index) || t.beats < at - LEAD_BEATS {
            continue;
        }
        planned = Some(index);
        let audio_on = lock(&shared.audio).enabled;
        let current = current_scene(shared);
        let Some(next) = choose(scenes, current, audio_on.then_some(energy)) else { continue };
        let id = show.show.scenes[next].id.clone();
        crate::actions::launch_scene_at(shared, &id, Some(at), true);
        let mut a = lock(&shared.autopilot);
        a.scene = show.show.scenes[next].name.clone();
        a.launches += 1;
    }
}

/// Scène jouée en ce moment : celle dont toutes les cases jouent (ou vont jouer).
fn current_scene(shared: &Shared) -> Option<usize> {
    use arklight_live_protocol::TrackPlay;
    let state = shared.state();
    let p = shared.prepared();
    let slot_of = |play: &TrackPlay| match play {
        TrackPlay::Slot { slot } => Some(slot.clone()),
        _ => None,
    };
    let playing: Vec<String> = state.live.tracks.iter().filter_map(|t| t.next.as_ref().map_or_else(|| slot_of(&t.playing), slot_of)).collect();
    p.show.scenes.iter().position(|scene| {
        let mut slots = p.show.live.iter().filter(|s| s.scene == scene.id).peekable();
        slots.peek().is_some() && slots.all(|s| playing.contains(&s.id))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choice_follows_energy_and_never_repeats() {
        assert_eq!(choose(0, None, None), None);
        assert_eq!(choose(1, Some(0), None), Some(0));
        // sans audio : dans l'ordre, en boucle
        assert_eq!(choose(4, None, None), Some(0));
        assert_eq!(choose(4, Some(1), None), Some(2));
        assert_eq!(choose(4, Some(3), None), Some(0));
        // avec audio : calme → première scène, fort → dernière
        assert_eq!(choose(5, Some(2), Some(0.0)), Some(0));
        assert_eq!(choose(5, Some(2), Some(1.0)), Some(4));
        // même scène que l'actuelle : la voisine
        assert_eq!(choose(5, Some(4), Some(1.0)), Some(3));
        assert_eq!(choose(5, Some(0), Some(0.0)), Some(1));
        assert_eq!(choose(5, Some(2), Some(0.5)), Some(3));
    }
}
