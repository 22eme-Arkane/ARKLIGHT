//! Macros : suites de commandes déclenchées d'un bouton (Console, MIDI appris, OSC
//! `/arklight/macro/N`), comme les macros de Blackout. Chaque pas est une commande du MIDI learn
//! (`ControlAction`), lancée après son attente en temps (au tempo du moment du lancement). Les
//! pas attendent dans `Shared::macro_queue` ; le fil « macros » les lance à leur heure.

use crate::actions;
use crate::shared::{MacroPending, Shared, lock};
use std::time::{Duration, Instant};

/// Pas en attente, au plus (plusieurs macros lancées à la suite).
const MAX_PENDING: usize = 256;

/// Programme les pas de la macro `id` à partir de `now`.
pub fn schedule(shared: &Shared, id: &str, now: Instant) {
    let show = shared.prepared();
    let Some(m) = show.show.macros.iter().find(|m| m.id == id) else { return };
    let bpm = shared.transport().bpm.max(1.0);
    let mut at = 0.0f64;
    let mut queue = lock(&shared.macro_queue);
    for step in m.steps.iter().take(arklight_live_protocol::show::MAX_MACRO_STEPS) {
        if !step.control.in_macro() {
            continue;
        }
        let wait = if step.wait.is_finite() { step.wait.clamp(0.0, 256.0) } else { 0.0 };
        at += wait * 60.0 / bpm;
        if queue.len() >= MAX_PENDING {
            break;
        }
        queue.push(MacroPending { due: now + Duration::from_secs_f64(at), control: step.control.clone(), value: step.value });
    }
}

/// Lance les pas arrivés à leur heure, dans l'ordre.
pub fn tick(shared: &Shared, now: Instant) {
    let due: Vec<MacroPending> = {
        let mut queue = lock(&shared.macro_queue);
        if queue.is_empty() {
            return;
        }
        let (ready, wait): (Vec<_>, Vec<_>) = queue.drain(..).partition(|p| p.due <= now);
        *queue = wait;
        ready
    };
    for p in due {
        actions::control(shared, &p.control, p.value, Some(true));
    }
}

/// Fil des macros.
pub fn run(shared: &Shared) {
    while !shared.quitting() {
        std::thread::sleep(Duration::from_millis(5));
        tick(shared, Instant::now());
    }
}
