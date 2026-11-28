//! Exécution des actions. Tous les contrôleurs (interface, clavier, et plus tard MIDI, OSC,
//! tablette) passent par ici : aucun n'agit directement sur le moteur.

use crate::shared::{Shared, lock};
use arklight_live_protocol::show::ControlAction;
use arklight_live_protocol::{Action, ClockSource};
use std::time::Instant;

/// Bouton de contrôleur → action du moteur.
pub fn control(shared: &Shared, action: ControlAction) {
    let t = shared.transport();
    let markers: Vec<f64> = shared.prepared().show.markers.iter().map(|m| m.beat).collect();
    let a = match action {
        ControlAction::TogglePlay => Action::TogglePlay,
        ControlAction::Stop => Action::Stop,
        ControlAction::Tap => Action::Tap,
        ControlAction::Blackout => Action::SetBlackout { on: !t.blackout },
        ControlAction::BpmUp => Action::NudgeBpm { delta: 1.0 },
        ControlAction::BpmDown => Action::NudgeBpm { delta: -1.0 },
        ControlAction::NextMarker => match markers.iter().copied().filter(|b| *b > t.beats + 1e-6).reduce(f64::min) {
            Some(beat) => Action::Seek { beat },
            None => return,
        },
        // marqueur précédent : celui d'avant si on vient de passer le marqueur (moins d'un temps)
        ControlAction::PrevMarker => match markers.iter().copied().filter(|b| *b < t.beats - 1.0).reduce(f64::max) {
            Some(beat) => Action::Seek { beat },
            None => Action::Seek { beat: 0.0 },
        },
    };
    apply(shared, &a);
}

pub fn apply(shared: &Shared, action: &Action) {
    let mut t = lock(&shared.transport);
    match action {
        Action::Play => t.clock.start(),
        Action::Pause => {
            if t.clock.is_running() {
                t.clock.stop();
            }
        }
        Action::TogglePlay => {
            if t.clock.is_running() {
                t.clock.stop();
            } else {
                t.clock.start();
            }
        }
        Action::Stop => t.clock.reset(),
        Action::SetBpm { bpm } => t.clock.set_bpm(*bpm),
        Action::NudgeBpm { delta } => {
            let bpm = t.clock.bpm() + if delta.is_finite() { *delta } else { 0.0 };
            t.clock.set_bpm(bpm);
        }
        Action::Tap => {
            if let Some(bpm) = t.tap.tap(Instant::now()) {
                t.clock.set_bpm(bpm);
            }
        }
        Action::SetBlackout { on } => t.blackout = *on,
        Action::Seek { beat } => t.clock.seek(*beat),
        Action::SetClockSource { source } => t.midi_clock = *source == ClockSource::MidiClock,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arklight_live_protocol::show::{Marker, Show};

    #[test]
    fn controller_markers() {
        let s = Shared::new(120.0);
        s.edit_show(|show: &mut Show| {
            show.markers = vec![Marker { beat: 0.0, name: "A".into() }, Marker { beat: 32.0, name: "B".into() }, Marker { beat: 64.0, name: "C".into() }];
        })
        .unwrap();
        control(&s, ControlAction::NextMarker);
        assert_eq!(s.transport().beats, 32.0);
        control(&s, ControlAction::NextMarker);
        assert_eq!(s.transport().beats, 64.0);
        control(&s, ControlAction::PrevMarker);
        assert_eq!(s.transport().beats, 32.0);
        control(&s, ControlAction::Blackout);
        assert!(s.transport().blackout);
        control(&s, ControlAction::BpmUp);
        assert_eq!(s.transport().bpm, 125.0);
    }

    #[test]
    fn transport_actions() {
        let s = Shared::new(120.0);
        apply(&s, &Action::TogglePlay);
        assert!(s.transport().playing);
        apply(&s, &Action::Pause);
        assert!(!s.transport().playing);
        apply(&s, &Action::NudgeBpm { delta: 4.0 });
        assert_eq!(s.transport().bpm, 124.0);
        apply(&s, &Action::NudgeBpm { delta: f64::NAN });
        assert_eq!(s.transport().bpm, 124.0);
        apply(&s, &Action::Seek { beat: 16.0 });
        assert_eq!(s.transport().beats, 16.0);
        apply(&s, &Action::Seek { beat: -3.0 });
        assert_eq!(s.transport().beats, 0.0);
        apply(&s, &Action::Play);
        apply(&s, &Action::Stop);
        let t = s.transport();
        assert!(!t.playing);
        assert_eq!(t.beats, 0.0);
    }
}
