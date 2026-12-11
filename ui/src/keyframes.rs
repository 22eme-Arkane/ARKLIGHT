//! Keyframes de la timeline, comme dans FilmCraft : losange ◆ à côté de chaque réglage animable
//! de l'inspecteur (poser / retirer une clé à la tête de lecture, aller à la clé voisine), et
//! losanges sur les clips de la timeline (glisser pour déplacer, clic droit pour l'interpolation).
//! Dès qu'un réglage a une clé, le changer pose (ou met à jour) la clé à la tête de lecture : sa
//! valeur fixe ne bouge plus. Les courbes vivent dans `Clip::anim` (`arklight_live_protocol::anim`).

use crate::engine_link::EngineLink;
use crate::show_view;
use crate::{AppWindow, ClipView, CurveSeg, InspectorView};
use arklight_live_protocol::anim::{self, Curve};
use arklight_live_protocol::show::{Clip, ClipContent, Show};
use slint::{Model, ModelRc, VecModel};
use std::rc::Rc;

/// Paramètres de clé d'un réglage de l'inspecteur : la couleur anime rouge, vert et bleu ensemble.
pub fn parts(param: &str) -> Vec<String> {
    match param {
        "color" | "palette_apply" => vec!["red".into(), "green".into(), "blue".into()],
        p => vec![p.to_string()],
    }
}

/// Valeur fixe d'un paramètre animable du clip (`None` : pas animable sur ce clip).
pub fn base_value(content: &ClipContent, param: &str) -> Option<f64> {
    match content {
        ClipContent::Video(v) => match param {
            "opacity" => Some(v.opacity),
            "tx" => Some(v.transform.x),
            "ty" => Some(v.transform.y),
            "scale_x" => Some(v.transform.scale_x),
            "scale_y" => Some(v.transform.scale_y),
            "rotate" => Some(v.transform.rotate),
            p => p.strip_prefix("effect_amount_").and_then(|n| n.parse::<usize>().ok()).and_then(|n| v.effects.get(n)).map(|e| e.amount),
        },
        ClipContent::Light(q) => match param {
            "intensity" => Some(q.intensity),
            "red" => Some(q.color[0]),
            "green" => Some(q.color[1]),
            "blue" => Some(q.color[2]),
            _ => None,
        },
        _ => None,
    }
}

/// Remet la valeur fixe d'un paramètre (après qu'une édition l'a changée alors qu'il est animé).
fn set_base(content: &mut ClipContent, param: &str, x: f64) {
    match content {
        ClipContent::Video(v) => match param {
            "opacity" => v.opacity = x,
            "tx" => v.transform.x = x,
            "ty" => v.transform.y = x,
            "scale_x" => v.transform.scale_x = x,
            "scale_y" => v.transform.scale_y = x,
            "rotate" => v.transform.rotate = x,
            p => {
                if let Some(e) = p.strip_prefix("effect_amount_").and_then(|n| n.parse::<usize>().ok()).and_then(|n| v.effects.get_mut(n)) {
                    e.amount = x;
                }
            }
        },
        ClipContent::Light(q) => match param {
            "intensity" => q.intensity = x,
            "red" => q.color[0] = x,
            "green" => q.color[1] = x,
            "blue" => q.color[2] = x,
            _ => {}
        },
        _ => {}
    }
}

/// Temps de la tête de lecture dans le clip, borné au clip.
pub fn local(c: &Clip, playhead: f64) -> f64 {
    (playhead - c.start).clamp(0.0, c.length.max(0.0))
}

/// Valeur du paramètre à la tête de lecture (keyframes comprises).
pub fn value_now(c: &Clip, param: &str, playhead: f64) -> Option<f64> {
    // au pas des clés, comme le losange : sur une clé, sa valeur (pas celle d'un poil avant)
    base_value(&c.content, param).map(|b| anim::value(&c.anim, param, anim::snap(local(c, playhead)), b))
}

/// État d'un réglage pour l'inspecteur : 0 non animable, 1 sans clé, 2 animé, 3 clé à la tête
/// de lecture.
pub fn state(c: &Clip, param: &str, playhead: f64) -> i32 {
    let ps = parts(param);
    if ps.iter().any(|p| base_value(&c.content, p).is_none()) {
        return 0;
    }
    if !ps.iter().any(|p| anim::is_animated(&c.anim, p)) {
        return 1;
    }
    // la tête de lecture hors du clip ne « tombe » jamais sur une clé
    let inside = playhead >= c.start && playhead <= c.start + c.length;
    if inside && ps.iter().any(|p| anim::key_at(&c.anim, p, playhead - c.start)) { 3 } else { 2 }
}

/// Avant une édition de l'inspecteur : paramètres animés touchés par ce champ, avec leur valeur
/// fixe actuelle (rendue après l'édition, la nouvelle valeur devenant une clé).
pub fn before_edit(c: &Clip, field: &str) -> Vec<(String, f64)> {
    parts(field)
        .into_iter()
        .filter(|p| anim::is_animated(&c.anim, p))
        .filter_map(|p| base_value(&c.content, &p).map(|b| (p, b)))
        .collect()
}

/// Après une édition : la nouvelle valeur de chaque paramètre animé devient une clé à la tête de
/// lecture, et sa valeur fixe revient à ce qu'elle était.
pub fn after_edit(c: &mut Clip, touched: Vec<(String, f64)>, playhead: f64) {
    let t = local(c, playhead);
    for (p, old) in touched {
        if let Some(new) = base_value(&c.content, &p) {
            if (new - old).abs() > 1e-12 {
                anim::set_key(&mut c.anim, &p, t, new);
                set_base(&mut c.content, &p, old);
            }
        }
    }
}

/// Losange de l'inspecteur (« toggle », « prev », « next ») pour le réglage `param` du clip choisi.
pub fn inspector_key(app: &AppWindow, link: &EngineLink, what: &str, param: &str) {
    let (track, id) = (app.get_selected_track().to_string(), app.get_selected_clip().to_string());
    let playhead = app.get_playhead() as f64;
    let Some(show) = show_view::current() else { return };
    let Some(c) = show.track(&track).and_then(|t| t.clips.iter().find(|c| c.id == id)) else { return };
    let ps = parts(param);
    match what {
        "prev" | "next" => {
            let names: Vec<&str> = ps.iter().map(String::as_str).collect();
            let times = anim::times_of(&c.anim, &names);
            let (prev, next) = anim::neighbours(&times, playhead - c.start);
            if let Some(t) = if what == "prev" { prev } else { next } {
                seek(app, link, c.start + t);
            }
        }
        _ => {
            // la clé se pose dans le clip : tête de lecture hors du clip, elle va à son bord
            let at = playhead.clamp(c.start, c.start + c.length);
            let on = state(c, param, at) == 3;
            show_view::edit_pub(app, link, |show| {
                let Some(c) = show.track_mut(&track).and_then(|t| t.clips.iter_mut().find(|c| c.id == id)) else { return };
                let t = local(c, at);
                for p in &ps {
                    if on {
                        anim::remove_key(&mut c.anim, p, t);
                    } else if let Some(v) = value_now(c, p, at) {
                        anim::set_key(&mut c.anim, p, t, v);
                    }
                }
            });
            if (at - playhead).abs() > 1e-9 {
                seek(app, link, at);
            }
        }
    }
}

/// Clic sur un losange de la timeline : « key.seek:T », « key.move:A:B », « key.curve.<courbe>:T »,
/// « key.delete:T » (temps depuis le début du clip). Faux si l'action n'en est pas une.
pub fn timeline_key(app: &AppWindow, link: &EngineLink, track: &str, clip: &str, action: &str) -> bool {
    let Some(rest) = action.strip_prefix("key.") else { return false };
    let Some(c) = show_view::current().and_then(|s| s.track(track).and_then(|t| t.clips.iter().find(|c| c.id == clip).cloned())) else { return true };
    let (what, args) = rest.split_once(':').unwrap_or((rest, ""));
    let nums: Vec<f64> = args.split(':').filter_map(|x| x.trim().parse::<f64>().ok()).filter(|x| x.is_finite()).collect();
    let Some(&t) = nums.first() else { return true };
    match what {
        "seek" => seek(app, link, c.start + t),
        "move" => {
            let Some(&to) = nums.get(1) else { return true };
            let to = to.clamp(0.0, c.length.max(0.0));
            edit_clip(app, link, track, clip, |c| anim::move_keys(&mut c.anim, t, to));
            seek(app, link, c.start + anim::snap(to));
        }
        "delete" => edit_clip(app, link, track, clip, |c| anim::remove_all_at(&mut c.anim, t)),
        w => {
            if let Some(curve) = w.strip_prefix("curve.").and_then(Curve::from_key) {
                edit_clip(app, link, track, clip, |c| anim::set_curve(&mut c.anim, t, curve));
            }
        }
    }
    true
}

fn edit_clip(app: &AppWindow, link: &EngineLink, track: &str, clip: &str, change: impl FnOnce(&mut Clip)) {
    show_view::edit_pub(app, link, |show| {
        if let Some(c) = show.track_mut(track).and_then(|t| t.clips.iter_mut().find(|c| c.id == clip)) {
            change(c);
        }
    });
}

/// Place la tête de lecture (moteur et interface tout de suite : l'inspecteur suit).
pub fn seek(app: &AppWindow, link: &EngineLink, beat: f64) {
    let beat = beat.max(0.0);
    link.action(arklight_live_protocol::Action::Seek { beat });
    app.set_playhead(beat as f32);
    follow(app);
}

/// Raccourcis : poser / retirer une clé de l'opacité (vidéo) ou de l'intensité (cue) du clip
/// choisi, aller à la clé précédente / suivante (tous paramètres).
pub fn command(app: &AppWindow, link: &EngineLink, what: &str) {
    let (track, id) = (app.get_selected_track().to_string(), app.get_selected_clip().to_string());
    let Some(c) = show_view::current().and_then(|s| s.track(&track).and_then(|t| t.clips.iter().find(|c| c.id == id).cloned())) else {
        app.set_engine_error(crate::lang::tr("keyframes : choisissez d'abord un clip vidéo ou une cue dans la timeline", "keyframes: first pick a video clip or a cue in the timeline").into());
        return;
    };
    let main = match c.content {
        ClipContent::Video(_) => "opacity",
        ClipContent::Light(_) => "intensity",
        _ => return,
    };
    match what {
        "toggle" => inspector_key(app, link, "toggle", main),
        _ => {
            let times = anim::times(&c.anim);
            let (prev, next) = anim::neighbours(&times, app.get_playhead() as f64 - c.start);
            if let Some(t) = if what == "prev" { prev } else { next } {
                seek(app, link, c.start + t);
            }
        }
    }
}

/// Losanges d'un clip de la timeline : temps des clés et clé sous la tête de lecture.
pub fn clip_keys(c: &Clip, playhead: f64) -> (Vec<f32>, Vec<bool>) {
    let times = anim::times(&c.anim);
    let on = times.iter().map(|t| (c.start + t - playhead).abs() < anim::KEY_STEP / 2.0).collect();
    (times.into_iter().map(|t| t as f32).collect(), on)
}

/// Courbe dessinée sur le clip : opacité (vidéo) ou intensité (cue), si elle est animée.
pub fn clip_curve(c: &Clip) -> Vec<CurveSeg> {
    let param = match &c.content {
        ClipContent::Video(_) => "opacity",
        ClipContent::Light(_) => "intensity",
        _ => return Vec::new(),
    };
    let (Some(ch), Some(base)) = (anim::channel(&c.anim, param), base_value(&c.content, param)) else { return Vec::new() };
    let len = c.length.clamp(0.0, 1.0e5);
    let v = |t: f64| anim::value_of(&ch.keys, t, base) as f32;
    let mut out = Vec::new();
    let mut push = |t0: f64, t1: f64, a: f32, b: f32| {
        if out.len() < 400 {
            out.push(CurveSeg { t0: t0 as f32, v0: a, t1: t1 as f32, v1: b });
        }
    };
    let first = ch.keys.first().map(|k| k.t.clamp(0.0, len)).unwrap_or(0.0);
    let last = ch.keys.last().map(|k| k.t.clamp(0.0, len)).unwrap_or(0.0);
    if first > 0.0 {
        push(0.0, first, v(first), v(first));
    }
    for w in ch.keys.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (t0, t1) = (a.t.clamp(0.0, len), b.t.clamp(0.0, len));
        if t1 <= t0 {
            continue;
        }
        match a.curve {
            Curve::Linear => push(t0, t1, a.v as f32, b.v as f32),
            Curve::Hold => {
                push(t0, t1, a.v as f32, a.v as f32);
                push(t1, t1, a.v as f32, b.v as f32);
            }
            _ => {
                let n = 12;
                for i in 0..n {
                    let (x0, x1) = (t0 + (t1 - t0) * i as f64 / n as f64, t0 + (t1 - t0) * (i + 1) as f64 / n as f64);
                    push(x0, x1, v(x0), if i + 1 == n { b.v as f32 } else { v(x1) });
                }
            }
        }
    }
    if last < len {
        push(last, len, v(last), v(last));
    }
    out
}

/// Inspecteur : valeurs à la tête de lecture et état des losanges de chaque réglage.
pub fn fill_view(c: &Clip, playhead: f64, v: &mut InspectorView) {
    let now = |p: &str, d: f32| value_now(c, p, playhead).map(|x| x as f32).unwrap_or(d);
    v.k_opacity = state(c, "opacity", playhead);
    v.k_tx = state(c, "tx", playhead);
    v.k_ty = state(c, "ty", playhead);
    v.k_scale_x = state(c, "scale_x", playhead);
    v.k_scale_y = state(c, "scale_y", playhead);
    v.k_rotate = state(c, "rotate", playhead);
    v.k_intensity = state(c, "intensity", playhead);
    v.k_color = state(c, "color", playhead);
    match &c.content {
        ClipContent::Video(_) => {
            v.opacity = now("opacity", v.opacity);
            v.tx = now("tx", v.tx);
            v.ty = now("ty", v.ty);
            v.scale_x = now("scale_x", v.scale_x);
            v.scale_y = now("scale_y", v.scale_y);
            v.rotate = now("rotate", v.rotate);
            let rows = v.effects.clone();
            for i in 0..rows.row_count() {
                if let Some(mut e) = rows.row_data(i) {
                    let p = format!("effect_amount_{i}");
                    let row = crate::InspEffect { amount: now(&p, e.amount), key: state(c, &p, playhead), ..e.clone() };
                    if row != e {
                        e = row;
                        rows.set_row_data(i, e);
                    }
                }
            }
        }
        ClipContent::Light(_) => {
            v.intensity = now("intensity", v.intensity);
            if anim::is_animated(&c.anim, "red") || anim::is_animated(&c.anim, "green") || anim::is_animated(&c.anim, "blue") {
                let rgb = [now("red", 0.0), now("green", 0.0), now("blue", 0.0)];
                let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
                v.color = slint::Color::from_rgb_u8(b(rgb[0]), b(rgb[1]), b(rgb[2]));
            }
        }
        _ => {}
    }
    let n = anim::times(&c.anim).len();
    v.key_info = if n == 0 {
        "".into()
    } else {
        let t = playhead - c.start;
        let en = crate::lang::english();
        let where_ = match (t < 0.0 || t > c.length, en) {
            (true, false) => "tête de lecture hors du clip".to_string(),
            (true, true) => "playhead outside the clip".to_string(),
            (false, false) => format!("tête de lecture au temps {:.2} du clip", t + 1.0),
            (false, true) => format!("playhead at beat {:.2} of the clip", t + 1.0),
        };
        format!("◆ {n} keyframe(s) · {where_}").into()
    };
}

/// La tête de lecture a bougé : l'inspecteur et les losanges du clip choisi suivent (rien à
/// faire si le clip n'a pas de keyframes).
pub fn follow(app: &AppWindow) {
    let (track, id) = (app.get_selected_track().to_string(), app.get_selected_clip().to_string());
    if id.is_empty() {
        return;
    }
    let playhead = app.get_playhead() as f64;
    let mut found = None;
    show_view::with_current(|show: &Show| found = show.track(&track).and_then(|t| t.clips.iter().find(|c| c.id == id)).filter(|c| !c.anim.is_empty()).cloned());
    let Some(c) = found else { return };
    let mut v = app.get_inspector_view();
    if v.clip.as_str() == id {
        fill_view(&c, playhead, &mut v);
        if v != app.get_inspector_view() {
            app.set_inspector_view(v);
        }
    }
    // losanges pleins sous la tête de lecture (lignes mises à jour sur place)
    for tracks in [app.get_video_tracks(), app.get_light_tracks()] {
        for i in 0..tracks.row_count() {
            let Some(row) = tracks.row_data(i) else { continue };
            if row.code.as_str() != track {
                continue;
            }
            let clips = row.clips.clone();
            for j in 0..clips.row_count() {
                if let Some(mut cv) = clips.row_data(j).filter(|cv| cv.id.as_str() == id) {
                    let (_, on) = clip_keys(&c, playhead);
                    let on = ModelRc::from(Rc::new(VecModel::from(on)));
                    if !same_bools(&cv.key_on, &on) {
                        cv.key_on = on;
                        clips.set_row_data(j, cv);
                    }
                }
            }
        }
    }
}

fn same_bools(a: &ModelRc<bool>, b: &ModelRc<bool>) -> bool {
    a.row_count() == b.row_count() && (0..a.row_count()).all(|i| a.row_data(i) == b.row_data(i))
}

/// Champs d'un `ClipView` pour les keyframes.
pub fn clip_view(c: &Clip, playhead: f64, v: &mut ClipView) {
    let (times, on) = clip_keys(c, playhead);
    v.keys = ModelRc::from(Rc::new(VecModel::from(times)));
    v.key_on = ModelRc::from(Rc::new(VecModel::from(on)));
    v.curve = ModelRc::from(Rc::new(VecModel::from(clip_curve(c))));
}

#[cfg(test)]
mod tests {
    use super::*;
    use arklight_live_protocol::show::{LightCue, VideoClip};

    fn video() -> Clip {
        Clip { id: "c1".into(), start: 8.0, length: 8.0, content: ClipContent::Video(VideoClip { media: "a.mov".into(), ..Default::default() }), anim: Vec::new() }
    }

    #[test]
    fn editing_an_animated_setting_sets_a_key() {
        let mut c = video();
        // pas encore animé : l'édition change la valeur fixe
        assert!(before_edit(&c, "opacity").is_empty());
        anim::set_key(&mut c.anim, "opacity", 0.0, 1.0);
        let touched = before_edit(&c, "opacity");
        if let ClipContent::Video(v) = &mut c.content {
            v.opacity = 0.25;
        }
        after_edit(&mut c, touched, 12.0);
        assert_eq!(base_value(&c.content, "opacity"), Some(1.0), "valeur fixe inchangée");
        assert_eq!(anim::times(&c.anim), vec![0.0, 4.0]);
        assert_eq!(value_now(&c, "opacity", 12.0), Some(0.25));
        assert_eq!(state(&c, "opacity", 12.0), 3);
        assert_eq!(state(&c, "opacity", 13.0), 2);
        assert_eq!(state(&c, "tx", 13.0), 1);
        assert_eq!(state(&c, "intensity", 13.0), 0, "pas de réglage d'intensité sur une vidéo");
    }

    #[test]
    fn colour_keys_move_together() {
        let mut c = Clip { id: "q1".into(), start: 0.0, length: 8.0, content: ClipContent::Light(LightCue { name: String::new(), fixtures: vec![], color: [1.0, 0.0, 0.0], intensity: 1.0, effect: Default::default(), fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: Default::default(), channels: vec![], groups: vec![] }), anim: Vec::new() };
        for p in parts("color") {
            anim::set_key(&mut c.anim, &p, 0.0, 1.0);
        }
        let touched = before_edit(&c, "color");
        assert_eq!(touched.len(), 3);
        if let ClipContent::Light(q) = &mut c.content {
            q.color = [0.0, 0.0, 1.0];
        }
        after_edit(&mut c, touched, 4.0);
        assert_eq!(value_now(&c, "blue", 4.0), Some(1.0));
        assert_eq!(value_now(&c, "red", 4.0), Some(0.0));
        assert_eq!(value_now(&c, "red", 2.0), Some(0.5));
        assert_eq!(state(&c, "color", 4.0), 3);
    }

    #[test]
    fn curve_follows_the_keys() {
        let mut c = video();
        anim::set_key(&mut c.anim, "opacity", 2.0, 0.0);
        anim::set_key(&mut c.anim, "opacity", 6.0, 1.0);
        let segs = clip_curve(&c);
        assert_eq!(segs.first().map(|s| (s.t0, s.v0)), Some((0.0, 0.0)));
        assert_eq!(segs.last().map(|s| (s.t1, s.v1)), Some((8.0, 1.0)));
        anim::set_curve(&mut c.anim, 2.0, Curve::Smooth);
        assert!(clip_curve(&c).len() > 10);
    }
}
