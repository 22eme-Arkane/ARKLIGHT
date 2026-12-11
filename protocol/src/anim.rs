//! Keyframes d'un clip de la timeline, comme dans FilmCraft : une courbe par paramètre animé
//! (opacité, position, échelle, rotation, réglage d'un effet, intensité, couleur…), faite de
//! clés (temps depuis le début du clip, valeur) et, entre deux clés, d'une interpolation choisie
//! sur la clé de gauche (linéaire, maintien, douce…). Avant la première clé et après la dernière,
//! la valeur reste celle de la clé du bord. Un paramètre sans clé garde sa valeur fixe.
//!
//! Partagé par le moteur (valeurs au rendu) et l'interface (losanges, inspecteur).

use serde::{Deserialize, Serialize};

/// Pas des temps des clés : 1/96 de temps (4 tops d'horloge MIDI), assez fin pour la musique
/// et assez gros pour qu'une clé posée « à la tête de lecture » se retrouve au clic suivant.
pub const KEY_STEP: f64 = 1.0 / 96.0;

/// Temps arrondi au pas des clés.
pub fn snap(t: f64) -> f64 {
    if t.is_finite() { (t / KEY_STEP).round() * KEY_STEP } else { 0.0 }
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < KEY_STEP / 2.0
}

/// Façon d'aller d'une clé à la suivante.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Curve {
    /// ligne droite
    #[default]
    Linear,
    /// la valeur tient jusqu'à la clé suivante, puis saute
    Hold,
    /// départ et arrivée en douceur
    Smooth,
    /// départ en douceur
    EaseIn,
    /// arrivée en douceur
    EaseOut,
}

impl Curve {
    pub const ALL: [Curve; 5] = [Curve::Linear, Curve::Hold, Curve::Smooth, Curve::EaseIn, Curve::EaseOut];

    pub fn key(self) -> &'static str {
        match self {
            Curve::Linear => "linear",
            Curve::Hold => "hold",
            Curve::Smooth => "smooth",
            Curve::EaseIn => "ease_in",
            Curve::EaseOut => "ease_out",
        }
    }

    pub fn from_key(k: &str) -> Option<Curve> {
        Curve::ALL.into_iter().find(|c| c.key() == k)
    }

    /// Avancement 0..1 sur le segment, une fois la courbe appliquée.
    pub fn ease(self, p: f64) -> f64 {
        let p = if p.is_finite() { p.clamp(0.0, 1.0) } else { 0.0 };
        match self {
            Curve::Linear => p,
            Curve::Hold => 0.0,
            Curve::Smooth => p * p * (3.0 - 2.0 * p),
            Curve::EaseIn => p * p,
            Curve::EaseOut => 1.0 - (1.0 - p) * (1.0 - p),
        }
    }
}

fn is_linear(c: &Curve) -> bool {
    *c == Curve::Linear
}

/// Une clé : temps depuis le début du clip (en temps), valeur, et courbe vers la clé suivante.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub t: f64,
    pub v: f64,
    #[serde(default, skip_serializing_if = "is_linear")]
    pub curve: Curve,
}

/// La courbe d'un paramètre : ses clés, rangées par temps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    /// paramètre animé : « opacity », « tx », « ty », « scale_x », « scale_y », « rotate »,
    /// « effect_amount_N » (réglage du N-ième effet), « intensity », « red », « green », « blue »
    pub param: String,
    pub keys: Vec<Key>,
}

/// Valeur des clés `keys` (rangées par temps) au temps `t` ; `fallback` sans clé.
pub fn value_of(keys: &[Key], t: f64, fallback: f64) -> f64 {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else { return fallback };
    if !t.is_finite() || t <= first.t {
        return finite_or(first.v, fallback);
    }
    if t >= last.t {
        return finite_or(last.v, fallback);
    }
    for w in keys.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t >= a.t && t < b.t {
            let span = b.t - a.t;
            if !(span > 0.0) {
                return finite_or(b.v, fallback);
            }
            let p = a.curve.ease((t - a.t) / span);
            return finite_or(a.v + (b.v - a.v) * p, fallback);
        }
    }
    finite_or(last.v, fallback)
}

fn finite_or(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v } else { fallback }
}

/// Courbe du paramètre, s'il est animé.
pub fn channel<'a>(anim: &'a [Channel], param: &str) -> Option<&'a Channel> {
    anim.iter().find(|c| c.param == param && !c.keys.is_empty())
}

/// Le paramètre a-t-il au moins une clé ?
pub fn is_animated(anim: &[Channel], param: &str) -> bool {
    channel(anim, param).is_some()
}

/// Valeur du paramètre au temps `t` du clip (`fallback` : sa valeur fixe).
pub fn value(anim: &[Channel], param: &str, t: f64, fallback: f64) -> f64 {
    channel(anim, param).map(|c| value_of(&c.keys, t, fallback)).unwrap_or(fallback)
}

/// Une clé du paramètre se trouve-t-elle au temps `t` ?
pub fn key_at(anim: &[Channel], param: &str, t: f64) -> bool {
    channel(anim, param).is_some_and(|c| c.keys.iter().any(|k| same(k.t, snap(t))))
}

/// Pose (ou remplace) la clé du paramètre au temps `t` (arrondi au pas des clés).
pub fn set_key(anim: &mut Vec<Channel>, param: &str, t: f64, v: f64) {
    let t = snap(t.max(0.0));
    let v = if v.is_finite() { v } else { 0.0 };
    let ch = match anim.iter().position(|c| c.param == param) {
        Some(i) => &mut anim[i],
        None => {
            anim.push(Channel { param: param.to_string(), keys: Vec::new() });
            let n = anim.len() - 1;
            &mut anim[n]
        }
    };
    match ch.keys.iter_mut().find(|k| same(k.t, t)) {
        Some(k) => k.v = v,
        None => {
            // la nouvelle clé reprend la courbe de celle qui la précède
            let curve = ch.keys.iter().rev().find(|k| k.t < t).map(|k| k.curve).unwrap_or_default();
            ch.keys.push(Key { t, v, curve });
            ch.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
        }
    }
}

/// Retire la clé du paramètre au temps `t` ; la courbe disparaît avec sa dernière clé.
pub fn remove_key(anim: &mut Vec<Channel>, param: &str, t: f64) {
    for c in anim.iter_mut().filter(|c| c.param == param) {
        c.keys.retain(|k| !same(k.t, snap(t)));
    }
    anim.retain(|c| !c.keys.is_empty());
}

/// Retire toutes les clés posées au temps `t` (tous paramètres).
pub fn remove_all_at(anim: &mut Vec<Channel>, t: f64) {
    for c in anim.iter_mut() {
        c.keys.retain(|k| !same(k.t, snap(t)));
    }
    anim.retain(|c| !c.keys.is_empty());
}

/// Retire la courbe d'un paramètre (il reprend sa valeur fixe).
pub fn clear(anim: &mut Vec<Channel>, param: &str) {
    anim.retain(|c| c.param != param);
}

/// Déplace toutes les clés du temps `from` au temps `to` (elles remplacent celles déjà là).
pub fn move_keys(anim: &mut [Channel], from: f64, to: f64) {
    let (from, to) = (snap(from), snap(to.max(0.0)));
    if same(from, to) {
        return;
    }
    for c in anim.iter_mut() {
        let Some(i) = c.keys.iter().position(|k| same(k.t, from)) else { continue };
        let mut k = c.keys.remove(i);
        k.t = to;
        c.keys.retain(|x| !same(x.t, to));
        c.keys.push(k);
        c.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
    }
}

/// Courbe des clés posées au temps `t` (vers la clé suivante).
pub fn set_curve(anim: &mut [Channel], t: f64, curve: Curve) {
    for k in anim.iter_mut().flat_map(|c| c.keys.iter_mut()).filter(|k| same(k.t, snap(t))) {
        k.curve = curve;
    }
}

/// Temps de toutes les clés, sans doublon, rangés.
pub fn times(anim: &[Channel]) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for k in anim.iter().flat_map(|c| c.keys.iter()) {
        if !out.iter().any(|t| same(*t, k.t)) {
            out.push(k.t);
        }
    }
    out.sort_by(f64::total_cmp);
    out
}

/// Temps des clés de ces paramètres (tous si `params` est vide), sans doublon, rangés.
pub fn times_of(anim: &[Channel], params: &[&str]) -> Vec<f64> {
    let picked: Vec<Channel> = anim.iter().filter(|c| params.is_empty() || params.contains(&c.param.as_str())).cloned().collect();
    times(&picked)
}

/// Clé précédente (strictement avant `t`) et suivante (strictement après).
pub fn neighbours(times: &[f64], t: f64) -> (Option<f64>, Option<f64>) {
    let t = snap(t);
    let prev = times.iter().rev().find(|x| **x < t && !same(**x, t)).copied();
    let next = times.iter().find(|x| **x > t && !same(**x, t)).copied();
    (prev, next)
}

/// Décale toutes les clés de `delta` (rognage du début : le contenu garde sa place dans le temps).
/// Les clés passées avant le début sont remplacées par une clé au début qui garde la valeur.
pub fn shift(anim: &mut Vec<Channel>, delta: f64) {
    if !delta.is_finite() || delta == 0.0 {
        return;
    }
    for c in anim.iter_mut() {
        let at_start = value_of(&c.keys, delta, 0.0);
        let curve = c.keys.iter().rev().find(|k| k.t <= delta).map(|k| k.curve).unwrap_or_default();
        let cut = c.keys.iter().any(|k| k.t - delta < -KEY_STEP / 2.0);
        c.keys.retain(|k| k.t - delta >= -KEY_STEP / 2.0);
        for k in c.keys.iter_mut() {
            k.t = snap(k.t - delta).max(0.0);
        }
        if cut && !c.keys.iter().any(|k| same(k.t, 0.0)) {
            c.keys.insert(0, Key { t: 0.0, v: at_start, curve });
        }
    }
    anim.retain(|c| !c.keys.is_empty());
}

/// Les courbes entre `from` et `to` (temps du clip), ramenées à partir de 0 : pour scinder un
/// clip. Une courbe coupée garde sa valeur au bord par une clé posée exactement à la coupe.
pub fn slice(anim: &[Channel], from: f64, to: f64) -> Vec<Channel> {
    let mut out = Vec::new();
    for c in anim.iter().filter(|c| !c.keys.is_empty()) {
        let mut keys: Vec<Key> = Vec::new();
        let start_v = value_of(&c.keys, from, 0.0);
        let end_v = value_of(&c.keys, to, 0.0);
        let curve_at = |t: f64| c.keys.iter().rev().find(|k| k.t <= t).map(|k| k.curve).unwrap_or_default();
        if !c.keys.iter().any(|k| same(k.t, from)) {
            keys.push(Key { t: 0.0, v: start_v, curve: curve_at(from) });
        }
        for k in c.keys.iter().filter(|k| k.t >= from - KEY_STEP / 2.0 && k.t <= to + KEY_STEP / 2.0) {
            keys.push(Key { t: snap(k.t - from).max(0.0), ..*k });
        }
        if !c.keys.iter().any(|k| same(k.t, to)) && to > from {
            keys.push(Key { t: snap(to - from), v: end_v, curve: Curve::Linear });
        }
        keys.sort_by(|a, b| a.t.total_cmp(&b.t));
        keys.dedup_by(|a, b| same(a.t, b.t));
        out.push(Channel { param: c.param.clone(), keys });
    }
    out
}

/// Après le retrait du `index`-ième effet d'un clip vidéo : sa courbe disparaît, celles des
/// effets suivants avancent d'un rang.
pub fn effect_removed(anim: &mut Vec<Channel>, index: usize) {
    anim.retain(|c| c.param != format!("effect_amount_{index}"));
    for c in anim.iter_mut() {
        if let Some(n) = c.param.strip_prefix("effect_amount_").and_then(|n| n.parse::<usize>().ok()) {
            if n > index {
                c.param = format!("effect_amount_{}", n - 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(keys: &[(f64, f64)]) -> Vec<Channel> {
        let mut a = Vec::new();
        for (t, v) in keys {
            set_key(&mut a, "opacity", *t, *v);
        }
        a
    }

    #[test]
    fn interpolates_between_keys_and_holds_at_the_edges() {
        let a = ch(&[(4.0, 1.0), (0.0, 0.0)]);
        assert_eq!(value(&a, "opacity", -1.0, 0.5), 0.0);
        assert_eq!(value(&a, "opacity", 2.0, 0.5), 0.5);
        assert_eq!(value(&a, "opacity", 9.0, 0.5), 1.0);
        // paramètre sans clé : sa valeur fixe
        assert_eq!(value(&a, "tx", 2.0, 0.25), 0.25);
    }

    #[test]
    fn curves_shape_the_segment() {
        let mut a = ch(&[(0.0, 0.0), (4.0, 1.0)]);
        set_curve(&mut a, 0.0, Curve::Hold);
        assert_eq!(value(&a, "opacity", 3.9, 9.0), 0.0);
        set_curve(&mut a, 0.0, Curve::Smooth);
        assert!(value(&a, "opacity", 1.0, 9.0) < 0.25);
        assert!((value(&a, "opacity", 2.0, 9.0) - 0.5).abs() < 1e-9);
        set_curve(&mut a, 0.0, Curve::EaseOut);
        assert!(value(&a, "opacity", 1.0, 9.0) > 0.25);
    }

    #[test]
    fn set_move_and_remove_keys() {
        let mut a = ch(&[(0.0, 0.0), (4.0, 1.0)]);
        set_key(&mut a, "opacity", 4.0, 0.5);
        assert_eq!(a[0].keys.len(), 2);
        assert!(key_at(&a, "opacity", 4.001));
        move_keys(&mut a, 4.0, 8.0);
        assert_eq!(times(&a), vec![0.0, 8.0]);
        assert_eq!(neighbours(&times(&a), 3.0), (Some(0.0), Some(8.0)));
        remove_key(&mut a, "opacity", 0.0);
        remove_key(&mut a, "opacity", 8.0);
        assert!(a.is_empty());
    }

    #[test]
    fn slicing_keeps_the_values_at_the_cut() {
        let a = ch(&[(0.0, 0.0), (8.0, 1.0)]);
        let right = slice(&a, 4.0, 8.0);
        assert_eq!(value(&right, "opacity", 0.0, 9.0), 0.5);
        assert_eq!(value(&right, "opacity", 4.0, 9.0), 1.0);
        let left = slice(&a, 0.0, 4.0);
        assert_eq!(value(&left, "opacity", 4.0, 9.0), 0.5);
        assert_eq!(value(&left, "opacity", 2.0, 9.0), 0.25);
    }

    #[test]
    fn trimming_the_start_keeps_keys_in_place() {
        let mut a = ch(&[(0.0, 0.0), (8.0, 1.0)]);
        shift(&mut a, 4.0);
        assert_eq!(times(&a), vec![0.0, 4.0]);
        assert_eq!(value(&a, "opacity", 0.0, 9.0), 0.5);
        shift(&mut a, -2.0);
        assert_eq!(times(&a), vec![2.0, 6.0]);
    }

    #[test]
    fn removing_an_effect_renumbers_the_others() {
        let mut a = Vec::new();
        set_key(&mut a, "effect_amount_0", 0.0, 0.1);
        set_key(&mut a, "effect_amount_2", 0.0, 0.3);
        effect_removed(&mut a, 0);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].param, "effect_amount_1");
    }

    #[test]
    fn broken_values_never_escape() {
        let a = vec![Channel { param: "opacity".into(), keys: vec![Key { t: 0.0, v: f64::NAN, curve: Curve::Linear }, Key { t: 0.0, v: 1.0, curve: Curve::Linear }] }];
        assert!(value(&a, "opacity", 0.0, 0.7).is_finite());
        assert!(value(&a, "opacity", f64::NAN, 0.7).is_finite());
    }
}
