//! Panneaux de la page Timeline (façon DaVinci Resolve) : chutier et effets à gauche,
//! inspecteur du clip choisi à droite ; dépôt d'un média sur une piste ; clics droits sur les
//! clips et les en-têtes de pistes.

use crate::commands::{self, Ctx};
use crate::engine_link::EngineLink;
use crate::show_view;
use crate::{AppWindow, BinItem, EffectItem, FixtureItem, InspEffect, InspFixture, InspectorView};
use arklight_live_protocol::show::{Clip, ClipContent, ColorMode, CueEffect, LightCue, Show, TrackKind, VIDEO_EFFECTS, VideoClip, VideoEffect};
use slint::{Color, Model, ModelRc, SharedString, VecModel};
use std::path::Path;
use std::rc::Rc;

fn rgb(c: [f64; 3]) -> Color {
    let v = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::from_rgb_u8(v(c[0]), v(c[1]), v(c[2]))
}

fn file_name(p: &str) -> String {
    Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string())
}

/// « mesure 3.1 · 8 temps » (début et durée d'un clip).
fn place(show: &Show, c: &Clip) -> String {
    let bar = show.beats_per_bar.max(1) as f64;
    let start = c.start.max(0.0);
    let m = (start / bar).floor() as i64 + 1;
    let b = (start % bar).floor() as i64 + 1;
    if c.length >= 1.0e6 {
        format!("mesure {m}.{b} · sans fin")
    } else if c.length % bar == 0.0 {
        format!("mesure {m}.{b} · {} mesure(s)", (c.length / bar) as i64)
    } else {
        format!("mesure {m}.{b} · {} temps", c.length)
    }
}

/// Chutier, effets et inspecteur, d'après le show et la sélection.
pub fn refresh(app: &AppWindow, show: &Show) {
    refresh_bin(app, show);
    refresh_effects(app);
    refresh_rest(app, show);
}

thread_local! {
    /// catégories ouvertes du panneau Effets (menus déroulants, toutes fermées au départ)
    static OPEN_GROUPS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Liste du panneau Effets : chaque effet avec sa catégorie (ouverte ou non) et le nombre
/// d'effets de la catégorie, pour son en-tête.
pub fn refresh_effects(app: &AppWindow) {
    let open = OPEN_GROUPS.with(|o| o.borrow().clone());
    let effects: Vec<EffectItem> = VIDEO_EFFECTS
        .iter()
        .map(|(id, _, group, _)| {
            let (name, group_label, description) = effect_text(id);
            EffectItem {
                id: (*id).into(),
                name: name.into(),
                group: (*group).into(),
                group_label: group_label.into(),
                group_count: VIDEO_EFFECTS.iter().filter(|e| e.2 == *group).count() as i32,
                open: open.iter().any(|g| g == group),
                description: description.into(),
            }
        })
        .collect();
    app.set_effect_items(ModelRc::from(Rc::new(VecModel::from(effects))));
    // mêmes effets, par catégorie (menus)
    let mut groups: Vec<(&str, Vec<SharedString>, Vec<SharedString>)> = Vec::new();
    for (id, _, group, _) in VIDEO_EFFECTS {
        if groups.last().is_none_or(|g| g.0 != *group) {
            groups.push((group, Vec::new(), Vec::new()));
        }
        if let Some(g) = groups.last_mut() {
            g.1.push((*id).into());
            g.2.push(effect_text(id).0.into());
        }
    }
    let groups: Vec<crate::EffectGroup> = groups
        .into_iter()
        .map(|(g, ids, names)| crate::EffectGroup { label: effect_text(VIDEO_EFFECTS.iter().find(|e| e.2 == g).map(|e| e.0).unwrap_or("")).1.into(), ids: ModelRc::from(Rc::new(VecModel::from(ids))), names: ModelRc::from(Rc::new(VecModel::from(names))) })
        .collect();
    app.set_effect_groups(ModelRc::from(Rc::new(VecModel::from(groups))));
}

/// Ouvre ou ferme une catégorie du panneau Effets.
pub fn toggle_effect_group(app: &AppWindow, group: &str) {
    OPEN_GROUPS.with(|o| {
        let mut o = o.borrow_mut();
        match o.iter().position(|g| g == group) {
            Some(i) => {
                o.remove(i);
            }
            None => o.push(group.to_string()),
        }
    });
    refresh_effects(app);
}

/// Nom, catégorie et description d'un effet, dans la langue de l'interface.
pub fn effect_text(id: &str) -> (&'static str, &'static str, &'static str) {
    let Some((_, name, group, desc)) = VIDEO_EFFECTS.iter().find(|e| e.0 == id) else { return ("?", "", "") };
    if !crate::lang::english() {
        return (name, group, desc);
    }
    let group = match *group {
        "Couleur" => "Color",
        "Rythme" => "Rhythm",
        other => other,
    };
    let (n, d) = match id {
        "invert" => ("Negative", "Inverts the colours"),
        "grayscale" => ("Black and white", "Desaturates the image"),
        "sepia" => ("Sepia", "Old-style tint"),
        "hue" => ("Hue rotation", "Rotates the colours"),
        "posterize" => ("Posterize", "Fewer shades"),
        "vignette" => ("Vignette", "Darkens the edges"),
        "pixelate" => ("Pixelate", "Big pixels"),
        "blur" => ("Blur", "Softens the image"),
        "zoom" => ("Zoom", "Enlarges the centre"),
        "mirror_h" => ("Horizontal mirror", "Left / right symmetry"),
        "mirror_v" => ("Vertical mirror", "Top / bottom symmetry"),
        "kaleido" => ("Kaleidoscope", "Star-shaped reflections"),
        "rgb_shift" => ("RGB shift", "Splits the colours"),
        "strobe" => ("Strobe", "Flashes on the tempo"),
        "glitch_slices" => ("Slices", "Shifted horizontal bands"),
        "glitch_stretch" => ("Stretch", "Lines stretched to the right"),
        "glitch_drip" => ("Drip", "Columns dripping down"),
        "glitch_blocks" => ("Blocks", "Moved blocks, swapped colours"),
        "glitch_chroma" => ("Aberration", "Red and blue split from the centre"),
        "glitch_vhs" => ("VHS", "Lines, grain and a jumping band"),
        "glitch_wave" => ("Liquid wave", "Horizontal ripple"),
        "glitch_shatter" => ("Shatter", "The image breaks into pieces"),
        "glitch_noise" => ("Digital snow", "Grain and black holes"),
        "glitch_bits" => ("Broken colours", "Fewer, shifted shades"),
        "glitch_ghost" => ("Echo", "Red and cyan double image"),
        "glitch_jitter" => ("Jitter", "The image jumps and rolls"),
        "glitch_streak" => ("Streaks", "Horizontal light streaks"),
        _ => (*name, *desc),
    };
    (n, group, d)
}

/// Chutier du panneau Médias : les médias du show (vidéos, pas les titres), choisis ou non.
pub fn refresh_bin(app: &AppWindow, show: &Show) {
    let items: Vec<BinItem> = show
        .media
        .iter()
        .map(|path| {
            let info = arklight_live_media::probe(Path::new(path)).ok();
            let thumb = crate::thumbs::get(path);
            BinItem {
                name: file_name(path).into(),
                path: path.as_str().into(),
                info: info.as_ref().map(|i| format!("{} · {}×{} · {:.1} s", i.codec, i.width, i.height, i.duration)).unwrap_or_default().into(),
                missing: info.is_none(),
                selected: crate::bin_select::is_selected(path),
                drag: crate::bin_select::drag_text(path).into(),
                thumb: thumb.clone().unwrap_or_default(),
                has_thumb: thumb.is_some(),
            }
        })
        .collect();
    // sur place si les médias n'ont pas changé (un glisser peut commencer pendant l'appui)
    use slint::Model;
    let rows = app.get_bin_items();
    if rows.row_count() == items.len() && items.iter().enumerate().all(|(i, it)| rows.row_data(i).is_some_and(|r| r.path == it.path)) {
        for (i, it) in items.into_iter().enumerate() {
            if rows.row_data(i).as_ref() != Some(&it) {
                rows.set_row_data(i, it);
            }
        }
    } else {
        app.set_bin_items(ModelRc::from(Rc::new(VecModel::from(items))));
    }
}

/// Projecteurs et inspecteur.
fn refresh_rest(app: &AppWindow, show: &Show) {
    // projecteurs du show (panneau Projecteurs)
    let lib = arklight_core::library();
    let patched: Vec<FixtureItem> = show
        .fixtures
        .iter()
        .map(|f| {
            let kind = match f.fixture.strip_prefix("show:") {
                Some(id) => show.fixture_types.iter().find(|t| t.id == id).map(|t| t.name.clone()).unwrap_or_else(|| id.to_string()),
                None => lib.fixture(&f.fixture).map(|t| format!("{} {}", t.brand, t.name).trim().to_string()).unwrap_or_else(|| f.fixture.clone()),
            };
            FixtureItem { id: f.id.as_str().into(), name: f.name.as_str().into(), info: format!("univ. {} · adr. {} · {kind}", f.universe.unwrap_or(show.dmx.universe), f.address).into(), group: "".into() }
        })
        .collect();
    app.set_fixture_patched(ModelRc::from(Rc::new(VecModel::from(patched))));
    if app.get_fixture_library().row_count() == 0 {
        fixture_search(app, "");
    }
    inspect(app, show);
}

/// Bibliothèque d'ARKLIGHT filtrée (marque, modèle, catégorie), groupée par marque.
pub fn fixture_search(app: &AppWindow, text: &str) {
    let needle = text.trim().to_lowercase();
    let mut items: Vec<FixtureItem> = arklight_core::library()
        .fixtures
        .iter()
        .filter(|t| needle.is_empty() || format!("{} {} {} {}", t.brand, t.name, t.category, t.id).to_lowercase().contains(&needle))
        .map(|t| {
            let modes = t.dmx.modes.len();
            FixtureItem { id: t.id.as_str().into(), name: t.name.as_str().into(), info: format!("{} · {} mode(s) DMX", t.category, modes).into(), group: t.brand.as_str().into() }
        })
        .collect();
    items.sort_by(|a, b| (a.group.to_lowercase(), a.name.to_lowercase()).cmp(&(b.group.to_lowercase(), b.name.to_lowercase())));
    app.set_fixture_library(ModelRc::from(Rc::new(VecModel::from(items))));
}

/// Panneau Projecteurs : ajouter un type de la bibliothèque au patch, créer une cue pour un
/// projecteur, le retirer, ouvrir ses réglages.
pub fn fixture_action(app: &AppWindow, link: &EngineLink, action: &str, id: &str) {
    match action {
        "add" => {
            crate::lighting_view::add_from_library(app, link, id);
        }
        "remove" => show_view::edit_pub(app, link, |show| {
            show.fixtures.retain(|f| f.id != id);
            for t in &mut show.tracks {
                for c in &mut t.clips {
                    if let ClipContent::Light(q) = &mut c.content {
                        q.fixtures.retain(|f| f != id);
                    }
                }
            }
        }),
        "cue" => {
            let track = show_view::current().and_then(|s| s.track(&app.get_selected_track()).filter(|t| t.kind == TrackKind::Light).map(|t| t.id.clone()).or_else(|| s.tracks.iter().find(|t| t.kind == TrackKind::Light).map(|t| t.id.clone())));
            match track {
                Some(track) => place_fixture_cue(app, link, &track, id, app.get_playhead() as f64),
                None => app.set_engine_error("aucune piste lumière : clic droit sur un en-tête de piste pour en ajouter une".into()),
            }
        }
        "open" => {
            crate::lighting_view::edit(app, link, "select", id);
            app.set_current_page("light".into());
        }
        _ => {}
    }
}

/// Projecteur glissé (« fixture:<id du show> » ou « lib:<id de la bibliothèque> ») : son
/// identifiant dans le show ; celui de la bibliothèque est d'abord ajouté au patch. `None` si
/// les données ne sont pas un projecteur.
pub fn dragged_fixture(app: &AppWindow, link: &EngineLink, text: &str) -> Option<Option<String>> {
    if let Some(id) = text.strip_prefix("fixture:") {
        return Some(Some(id.to_string()));
    }
    let lib = text.strip_prefix("lib:")?;
    Some(crate::lighting_view::add_from_library(app, link, lib))
}

/// Données glissées : un projecteur (du show ou de la bibliothèque) ?
pub fn is_fixture_drag(text: &str) -> bool {
    text.starts_with("fixture:") || text.starts_with("lib:")
}

/// Projecteur posé à `beat` sur une piste lumière : ajouté à la cue qui s'y trouve, sinon une
/// cue de 4 mesures pour lui.
pub fn place_fixture_cue(app: &AppWindow, link: &EngineLink, track: &str, fixture: &str, beat: f64) {
    let mut new_id = String::new();
    show_view::edit_pub(app, link, |show| {
        let bar = show.beats_per_bar.max(1) as f64;
        let id = show.fresh_id("q");
        let Some(t) = show.track_mut(track).filter(|t| t.kind == TrackKind::Light && !t.lock) else { return };
        // lâché sur une cue : le projecteur la rejoint
        if let Some(c) = t.clips.iter_mut().find(|c| beat >= c.start && beat < c.start + c.length && matches!(c.content, ClipContent::Light(_))) {
            if let ClipContent::Light(q) = &mut c.content
                && !q.fixtures.iter().any(|f| f == fixture)
            {
                q.fixtures.push(fixture.to_string());
            }
            new_id = c.id.clone();
            return;
        }
        t.clips.push(Clip { anim: Vec::new(),
            id: id.clone(),
            start: (beat.max(0.0) / bar).floor() * bar,
            length: 4.0 * bar,
            content: ClipContent::Light(LightCue { name: String::new(), fixtures: vec![fixture.to_string()], color: [1.0, 1.0, 1.0], intensity: 1.0, effect: CueEffect::Static, fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: arklight_live_protocol::show::CueTone { mode: ColorMode::White, ..Default::default() }, channels: Vec::new(), groups: Vec::new() }),
        });
        new_id = id;
    });
    if !new_id.is_empty() {
        app.set_selected_track(track.into());
        app.set_selected_clip(new_id.into());
        show_view::with_current(|show| inspect(app, show));
    }
}

/// Réglage d'un clip vidéo (inspecteur de la timeline, case vidéo du Live) : opacité, fusion,
/// transformation, cadrage, vitesse, fondus, effets. Faux si le champ n'en est pas un.
pub fn apply_video_field(vc: &mut VideoClip, field: &str, value: &str) -> bool {
    let num = value.parse::<f64>().ok().filter(|v| v.is_finite());
    match (field, num) {
        ("opacity", Some(x)) => vc.opacity = x.clamp(0.0, 1.0),
        // transformation (FilmCraft) : arrondie au pour cent, rotation au degré
        ("tx", Some(x)) => vc.transform.x = (x.clamp(-4.0, 4.0) * 100.0).round() / 100.0,
        ("ty", Some(x)) => vc.transform.y = (x.clamp(-4.0, 4.0) * 100.0).round() / 100.0,
        ("scale_x", Some(x)) => vc.transform.scale_x = (x.clamp(0.0, 16.0) * 100.0).round() / 100.0,
        ("scale_y", Some(x)) => vc.transform.scale_y = (x.clamp(0.0, 16.0) * 100.0).round() / 100.0,
        // échelle proportionnelle : X prend la valeur, Y suit dans le même rapport
        ("scale", Some(x)) => {
            let x = (x.clamp(0.0, 16.0) * 100.0).round() / 100.0;
            let t = &mut vc.transform;
            t.scale_y = if t.scale_x > 1e-6 { ((t.scale_y * x / t.scale_x).clamp(0.0, 16.0) * 100.0).round() / 100.0 } else { x };
            t.scale_x = x;
        }
        ("rotate", Some(x)) => vc.transform.rotate = x.clamp(-3600.0, 3600.0).round(),
        ("transform_reset", _) => vc.transform = Default::default(),
        ("fit", _) => vc.fit = arklight_live_protocol::show::Fit::from_key(value).unwrap_or_default(),
        ("blend", _) => vc.blend = arklight_live_protocol::show::Blend::from_key(value).unwrap_or_default(),
        ("speed", Some(x)) => vc.speed = (x.clamp(0.25, 4.0) * 100.0).round() / 100.0,
        ("reverse", Some(x)) => vc.reverse = x > 0.5,
        ("fade_in", Some(x)) => vc.fade_in = (x * 2.0).round() / 2.0,
        ("fade_out", Some(x)) => vc.fade_out = (x * 2.0).round() / 2.0,
        ("add_effect", _) => {
            if VIDEO_EFFECTS.iter().any(|e| e.0 == value) {
                vc.effects.push(VideoEffect { kind: value.to_string(), amount: 0.5 });
            }
        }
        (f, Some(x)) if f.starts_with("effect_amount_") => {
            if let Some(e) = f["effect_amount_".len()..].parse::<usize>().ok().and_then(|i| vc.effects.get_mut(i)) {
                e.amount = x.clamp(0.0, 1.0);
            }
        }
        ("remove_effect", Some(i)) => {
            let i = i as usize;
            if i < vc.effects.len() {
                vc.effects.remove(i);
            }
        }
        _ => return false,
    }
    true
}

/// Réglages d'un clip vidéo pour l'inspecteur (clip de la timeline ou case du Live).
pub fn video_view(vc: &VideoClip, v: &mut InspectorView) {
    v.opacity = vc.opacity as f32;
    v.fade_in = vc.fade_in as f32;
    v.fade_out = vc.fade_out as f32;
    v.tx = vc.transform.x as f32;
    v.ty = vc.transform.y as f32;
    v.scale_x = vc.transform.scale_x as f32;
    v.scale_y = vc.transform.scale_y as f32;
    v.rotate = vc.transform.rotate as f32;
    v.fit = vc.fit.key().into();
    v.blend = vc.blend.key().into();
    v.speed = vc.speed.abs() as f32;
    v.reverse = vc.reverse;
    let fx: Vec<InspEffect> = vc
        .effects
        .iter()
        .map(|e| InspEffect { name: effect_text(&e.kind).0.into(), amount: e.amount as f32, key: 0 })
        .collect();
    v.effects = ModelRc::from(Rc::new(VecModel::from(fx)));
}

/// Inspecteur du clip choisi.
pub fn inspect(app: &AppWindow, show: &Show) {
    let (track, id) = (app.get_selected_track().to_string(), app.get_selected_clip().to_string());
    let clip = show.track(&track).and_then(|t| t.clips.iter().find(|c| c.id == id));
    let mut v = InspectorView { kind: "none".into(), track: track.as_str().into(), clip: id.as_str().into(), ..Default::default() };
    let mut fixtures: Vec<InspFixture> = Vec::new();
    if let Some(c) = clip {
        v.place = place(show, c).into();
        match &c.content {
            ClipContent::Video(vc) => {
                v.opacity = vc.opacity as f32;
                v.tx = vc.transform.x as f32;
                v.ty = vc.transform.y as f32;
                v.scale_x = vc.transform.scale_x as f32;
                v.scale_y = vc.transform.scale_y as f32;
                v.rotate = vc.transform.rotate as f32;
                v.fit = vc.fit.key().into();
                v.blend = vc.blend.key().into();
                v.speed = vc.speed.abs() as f32;
                v.reverse = vc.reverse;
                v.fade_in = vc.fade_in as f32;
                v.fade_out = vc.fade_out as f32;
                let fx: Vec<InspEffect> = vc
                    .effects
                    .iter()
                    .map(|e| InspEffect { name: effect_text(&e.kind).0.into(), amount: e.amount as f32, key: 0 })
                    .collect();
                v.effects = ModelRc::from(Rc::new(VecModel::from(fx)));
                match &vc.title {
                    Some(t) => {
                        v.kind = "title".into();
                        v.name = format!("Titre · {}", t.text.replace('\n', " ")).into();
                        v.text = t.text.as_str().into();
                        v.size = t.size as f32;
                        v.pos_x = t.position[0] as f32;
                        v.pos_y = t.position[1] as f32;
                        v.font = t.font.as_str().into();
                        v.color = rgb(t.color);
                    }
                    None => {
                        v.kind = "video".into();
                        v.name = file_name(&vc.media).into();
                        v.media = vc.media.as_str().into();
                    }
                }
            }
            ClipContent::Light(q) => {
                v.kind = "light".into();
                v.name = q.name.as_str().into();
                v.color = rgb(q.color);
                v.intensity = q.intensity as f32;
                v.fade_in = q.fade_in as f32;
                v.fade_out = q.fade_out as f32;
                if let CueEffect::Timer { on, every } = q.effect {
                    let bar = show.beats_per_bar.max(1) as f64;
                    v.timer_on = format!("{}", (on / bar).round()).into();
                    v.timer_every = format!("{}", (every / bar).round()).into();
                }
                v.effect = match q.effect {
                    CueEffect::Static => "static",
                    CueEffect::BeatFlash => "beat_flash",
                    CueEffect::Pulse { .. } => "pulse",
                    CueEffect::Strobe { .. } => "strobe",
                    CueEffect::Chase { .. } => "chase",
                    CueEffect::Wave { .. } => "wave",
                    CueEffect::Random { .. } => "random",
                    CueEffect::Timer { .. } => "timer",
                }
                .into();
                v.audio = serde_json::to_value(q.fx.audio).ok().and_then(|x| x.as_str().map(str::to_string)).unwrap_or_else(|| "none".into()).into();
                v.all_fixtures = q.fixtures.is_empty();
                v.color_mode = match q.tone.mode {
                    ColorMode::Rgb => "rgb",
                    ColorMode::White => "white",
                    ColorMode::Hsi => "hsi",
                }
                .into();
                v.kelvin = q.tone.kelvin as f32;
                v.tint = q.tone.tint as f32;
                v.hue = q.tone.hue as f32;
                v.sat = q.tone.sat as f32;
                v.tone_hint = tone_hint(show, q).into();
                let (channels, hint) = cue_channels(show, q);
                v.channels = ModelRc::from(Rc::new(VecModel::from(channels)));
                v.channels_hint = hint.into();
                let lib = arklight_core::library();
                fixtures = show
                    .fixtures
                    .iter()
                    .map(|f| {
                        let kind = match f.fixture.strip_prefix("show:") {
                            Some(id) => show.fixture_types.iter().find(|t| t.id == id).map(|t| t.name.clone()).unwrap_or_else(|| id.to_string()),
                            None => lib.fixture(&f.fixture).map(|t| format!("{} {}", t.brand, t.name).trim().to_string()).unwrap_or_else(|| f.fixture.clone()),
                        };
                        InspFixture {
                            id: f.id.as_str().into(),
                            name: f.name.as_str().into(),
                            info: format!("univ. {} · adr. {} · {kind}", f.universe.unwrap_or(show.dmx.universe), f.address).into(),
                            on: q.target_ids(show).is_none_or(|ids| ids.contains(&f.id)),
                        }
                    })
                    .collect();
            }
            ClipContent::Pattern(r) => {
                v.kind = "pattern".into();
                v.name = show.patterns.iter().find(|p| p.id == r.pattern).map(|p| p.name.clone()).unwrap_or_default().into();
            }
            ClipContent::Audio(a) => {
                v.kind = "pattern".into();
                v.name = file_name(&a.media).into();
            }
        }
    }
    // groupes du show (visés ou non par la cue) et palettes
    let cue = clip.and_then(|c| match &c.content {
        ClipContent::Light(q) => Some(q),
        _ => None,
    });
    let groups: Vec<InspFixture> = show
        .groups
        .iter()
        .map(|g| InspFixture { id: g.id.as_str().into(), name: g.name.as_str().into(), info: format!("{} projecteur(s)", g.fixtures.len()).into(), on: cue.is_some_and(|q| q.groups.contains(&g.id)) })
        .collect();
    let palettes: Vec<crate::InspPalette> = show.palettes.iter().map(|p| crate::InspPalette { id: p.id.as_str().into(), name: p.name.as_str().into(), color: rgb(p.color) }).collect();
    app.set_insp_groups(ModelRc::from(Rc::new(VecModel::from(groups))));
    app.set_insp_palettes(ModelRc::from(Rc::new(VecModel::from(palettes))));
    if let Some(c) = clip {
        crate::keyframes::fill_view(c, app.get_playhead() as f64, &mut v);
    }
    app.set_inspector_view(v);
    app.set_insp_fixtures(ModelRc::from(Rc::new(VecModel::from(fixtures))));
}

/// Couleurs proposées (même ordre que `Theme.cue-palette`).
const PALETTE: [[f64; 3]; 9] = [
    [1.0, 1.0, 1.0],
    [1.0, 0.165, 0.165],
    [1.0, 0.541, 0.0],
    [1.0, 0.831, 0.0],
    [0.165, 1.0, 0.353],
    [0.0, 0.831, 1.0],
    [0.165, 0.302, 1.0],
    [0.706, 0.235, 1.0],
    [1.0, 0.235, 0.706],
];

/// Réglage changé dans l'inspecteur (clip choisi).
pub fn edit(app: &AppWindow, link: &EngineLink, field: &str, value: &str) {
    if field == "open_light_page" {
        app.set_current_page("light".into());
        return;
    }
    let (track, id) = (app.get_selected_track().to_string(), app.get_selected_clip().to_string());
    if field == "palette_save" {
        crate::ask_name(app, "new_palette", &format!("{track}\t{id}"), &"Nom de la palette".into(), "Palette");
        return;
    }
    if field == "palette_delete" {
        let value = value.to_string();
        show_view::edit_pub(app, link, |show| show.palettes.retain(|p| p.id != value));
        return;
    }
    // losange d'un réglage (keyframes) : « key.toggle », « key.prev », « key.next »
    if let Some(what) = field.strip_prefix("key.") {
        crate::keyframes::inspector_key(app, link, what, value);
        return;
    }
    let num = value.parse::<f64>().ok().filter(|v| v.is_finite());
    let bar = app.get_beats_per_bar().max(1) as f64;
    let playhead = app.get_playhead() as f64;
    show_view::edit_pub(app, link, |show| {
        let fixture_ids: Vec<String> = show.fixtures.iter().map(|f| f.id.clone()).collect();
        let palettes = show.palettes.clone();
        let Some(c) = show.track_mut(&track).and_then(|t| t.clips.iter_mut().find(|c| c.id == id)) else { return };
        // réglage animé : la nouvelle valeur devient une clé à la tête de lecture
        let touched = crate::keyframes::before_edit(c, field);
        if let ("remove_effect", Some(i)) = (field, num) {
            arklight_live_protocol::anim::effect_removed(&mut c.anim, i as usize);
        }
        match &mut c.content {
            ClipContent::Video(vc) => match (field, num) {
                _ if apply_video_field(vc, field, value) => {}
                _ => {
                    if let Some(t) = vc.title.as_mut() {
                        match (field, num) {
                            ("text", _) => t.text = value.to_string(),
                            ("size", Some(x)) => t.size = x.clamp(0.01, 1.0),
                            ("x", Some(x)) => t.position[0] = x.clamp(0.0, 1.0),
                            ("y", Some(x)) => t.position[1] = x.clamp(0.0, 1.0),
                            ("font", _) => t.font = value.to_string(),
                            ("color", Some(i)) => {
                                if let Some(c) = PALETTE.get(i as usize) {
                                    t.color = *c;
                                }
                            }
                            _ => {}
                        }
                    }
                }
            },
            ClipContent::Light(q) => match (field, num) {
                (f, _) if f.starts_with("channel_clear_") => {
                    if let Ok(i) = f["channel_clear_".len()..].parse::<u16>() {
                        q.channels.retain(|c| c.channel != i);
                    }
                }
                (f, Some(x)) if f.starts_with("channel_") => {
                    if let Ok(i) = f["channel_".len()..].parse::<u16>() {
                        let value = (x.clamp(0.0, 1.0) * 255.0).round() / 255.0;
                        let full = q.channels.len() >= arklight_live_protocol::show::MAX_RAW_CHANNELS;
                        match q.channels.iter_mut().find(|c| c.channel == i) {
                            Some(c) => c.value = value,
                            None if !full => q.channels.push(arklight_live_protocol::show::RawChannel { channel: i, value }),
                            None => {}
                        }
                    }
                }
                ("intensity", Some(x)) => q.intensity = x.clamp(0.0, 1.0),
                ("color_mode", _) => {
                    q.tone.mode = match value {
                        "white" => ColorMode::White,
                        "hsi" => ColorMode::Hsi,
                        _ => ColorMode::Rgb,
                    };
                    q.color = tone_color(q);
                }
                ("kelvin", Some(x)) => {
                    q.tone.kelvin = x.clamp(1800.0, 10000.0).round();
                    q.color = tone_color(q);
                }
                ("tint", Some(x)) => {
                    q.tone.tint = (x.clamp(-1.0, 1.0) * 100.0).round() / 100.0;
                    q.color = tone_color(q);
                }
                ("hue", Some(x)) => {
                    q.tone.hue = x.clamp(0.0, 360.0).round();
                    q.color = tone_color(q);
                }
                ("sat", Some(x)) => {
                    q.tone.sat = x.clamp(0.0, 1.0);
                    q.color = tone_color(q);
                }
                ("fade_in", Some(x)) => q.fade_in = (x * 2.0).round() / 2.0,
                ("fade_out", Some(x)) => q.fade_out = (x * 2.0).round() / 2.0,
                ("color", Some(i)) => {
                    if let Some(c) = PALETTE.get(i as usize) {
                        q.color = *c;
                        q.tone.mode = ColorMode::Rgb;
                    }
                }
                ("effect", _) => {
                    q.effect = match value {
                        "beat_flash" => CueEffect::BeatFlash,
                        "pulse" => CueEffect::Pulse { every: bar },
                        "strobe" => CueEffect::Strobe { per_beat: 4.0 },
                        "chase" => CueEffect::Chase { per_beat: 1.0 },
                        "wave" => CueEffect::Wave { beats: bar },
                        "random" => CueEffect::Random { per_beat: 2.0 },
                        // brouillard : 2 mesures toutes les 16 mesures
                        "timer" => CueEffect::Timer { on: 2.0 * bar, every: 16.0 * bar },
                        _ => CueEffect::Static,
                    }
                }
                // minuterie : durée allumée et période, en mesures (± 1)
                ("timer_on", Some(d)) | ("timer_every", Some(d)) => {
                    if let CueEffect::Timer { on, every } = &mut q.effect {
                        let bars = |v: f64| (v / bar).round();
                        if field == "timer_on" {
                            *on = (bars(*on) + d).clamp(1.0, bars(*every).max(1.0)) * bar;
                        } else {
                            *every = (bars(*every) + d).clamp(bars(*on).max(1.0), 256.0) * bar;
                        }
                    }
                }
                ("audio", _) => {
                    if let Ok(band) = serde_json::from_value(serde_json::Value::String(value.to_string())) {
                        q.fx.audio = band;
                    }
                }
                ("all_fixtures", _) => {
                    q.fixtures.clear();
                    q.groups.clear();
                }
                ("group", _) => {
                    if let Some(i) = q.groups.iter().position(|g| g == value) {
                        q.groups.remove(i);
                    } else {
                        q.groups.push(value.to_string());
                    }
                }
                ("palette_apply", _) => {
                    if let Some(p) = palettes.iter().find(|p| p.id == value) {
                        q.color = p.color;
                        q.tone = p.tone;
                    }
                }
                ("fixture", _) => {
                    // « tous » (rien de visé) : on part de tous, puis on bascule celui-là
                    let mut set: Vec<String> = if q.fixtures.is_empty() && q.groups.is_empty() { fixture_ids.clone() } else { q.fixtures.clone() };
                    if let Some(i) = set.iter().position(|f| f == value) {
                        set.remove(i);
                    } else {
                        set.push(value.to_string());
                    }
                    // tous cochés : de nouveau « tous » ; aucun : on garde celui-là
                    q.fixtures = if set.len() == fixture_ids.len() {
                        Vec::new()
                    } else if set.is_empty() {
                        vec![value.to_string()]
                    } else {
                        fixture_ids.iter().filter(|f| set.contains(f)).cloned().collect()
                    };
                }
                _ => {}
            },
            _ => {}
        }
        crate::keyframes::after_edit(c, touched, playhead);
    });
}

/// Données glissées depuis le chutier : le chemin du média.
pub fn drag_data(path: &str) -> slint::DataTransfer {
    slint::DataTransfer::from(SharedString::from(crate::bin_select::drag_text(path)))
}

/// Effet glissé depuis le panneau Effets (« effect:<genre> »).
pub fn effect_drag_data(id: &str) -> slint::DataTransfer {
    slint::DataTransfer::from(SharedString::from(format!("effect:{id}")))
}

/// Effet déposé sur un clip vidéo (piste et temps visés) : ajouté au clip, qui devient le clip
/// choisi. Faux si les données ne sont pas un effet.
fn drop_effect(app: &AppWindow, link: &EngineLink, track: &str, text: &str, beat: f64) -> bool {
    let Some(kind) = text.strip_prefix("effect:") else { return false };
    if !VIDEO_EFFECTS.iter().any(|e| e.0 == kind) {
        return true;
    }
    let clip = show_view::current().and_then(|s| s.track(track).and_then(|t| t.clips.iter().find(|c| beat >= c.start && beat < c.start + c.length && matches!(c.content, ClipContent::Video(_))).map(|c| c.id.clone())));
    let Some(id) = clip else {
        app.set_engine_error("effet : lâchez-le sur un clip vidéo".into());
        return true;
    };
    app.set_selected_track(track.into());
    app.set_selected_clip(id.as_str().into());
    edit(app, link, "add_effect", kind);
    true
}

/// Données lâchées dans l'inspecteur : un effet s'ajoute au clip choisi.
pub fn inspector_drop(app: &AppWindow, link: &EngineLink, data: &slint::DataTransfer) {
    if let Ok(text) = data.plain_text()
        && let Some(kind) = text.strip_prefix("effect:")
    {
        edit(app, link, "add_effect", kind);
    }
}

/// Chemins des médias glissés : un média du chutier (texte) ou des fichiers de l'explorateur.
pub fn dropped_paths(data: &slint::DataTransfer) -> Vec<String> {
    match data.plain_text() {
        // un ou plusieurs médias du chutier, un par ligne
        // (un projecteur ou un effet glissé n'est pas un média)
        Ok(p) if !p.is_empty() => p.lines().map(str::trim).filter(|l| !l.is_empty() && !is_fixture_drag(l) && !l.starts_with("effect:") && !l.starts_with("slot:")).map(String::from).collect(),
        _ => data.file_paths().map(|f| f.map(|p| p.to_string_lossy().into_owned()).collect()).unwrap_or_default(),
    }
}

/// Médias déposés sur une piste vidéo, à `beat` (calé sur le temps), les uns après les autres.
pub fn drop_media(app: &AppWindow, link: &EngineLink, track: &str, data: &slint::DataTransfer, beat: f64) {
    // projecteur glissé du panneau Projecteurs (show ou bibliothèque) sur une piste lumière :
    // il rejoint la cue visée, sinon une cue pour lui ; jamais sur une piste vidéo
    if let Ok(text) = data.plain_text()
        && is_fixture_drag(&text)
    {
        let light = show_view::current().is_some_and(|s| s.track(track).is_some_and(|t| t.kind == TrackKind::Light && !t.lock));
        if !light {
            app.set_engine_error(crate::lang::tr("Projecteur : lâchez-le sur une piste lumière.", "Fixture: drop it on a light track.").into());
            return;
        }
        if let Some(Some(fixture)) = dragged_fixture(app, link, &text) {
            place_fixture_cue(app, link, track, &fixture, beat);
        }
        return;
    }
    // effet glissé du panneau Effets sur un clip
    if let Ok(text) = data.plain_text()
        && drop_effect(app, link, track, &text, beat)
    {
        return;
    }
    let paths = dropped_paths(data);
    let mut at = beat;
    for path in &paths {
        at += place_media(app, link, track, path, at);
    }
    crate::optimize::imported(app, link, &paths);
}

/// Pose un média sur une piste vidéo (ajouté aux médias du show s'il n'y est pas) ; rend la
/// longueur posée, en temps.
pub fn place_media(app: &AppWindow, link: &EngineLink, track: &str, path: &str, beat: f64) -> f64 {
    let at = beat.max(0.0).round();
    let bpm_beats = arklight_live_media::probe(Path::new(path)).ok().map(|i| (i.duration * 2.0).round().max(1.0));
    let mut placed = 0.0;
    show_view::edit_pub(app, link, |show| {
        if !show.media.iter().any(|m| m == path) {
            show.media.push(path.to_string());
        }
        let Some(t) = show.track(track).filter(|t| t.kind == TrackKind::Video && !t.lock) else { return };
        let _ = t;
        let id = show.fresh_id("c");
        let bar = show.beats_per_bar.max(1) as f64;
        // durée : celle du média à 120 BPM (temps entiers), au moins une mesure
        let length = bpm_beats.unwrap_or(4.0 * bar).max(bar);
        placed = length;
        if let Some(t) = show.track_mut(track) {
            t.clips.push(Clip { anim: Vec::new(),
                id,
                start: at,
                length,
                content: ClipContent::Video(VideoClip { media: path.to_string(), media_bpm: 120.0, offset: 0.0, opacity: 1.0, fade_in: 0.0, fade_out: 0.0, title: None, effects: Vec::new(), ..Default::default() }),
            });
        }
    });
    placed
}

/// Fichiers glissés depuis l'explorateur dans la fenêtre : ajoutés aux médias du show, et posés
/// à la tête de lecture sur la piste vidéo choisie (page Timeline).
pub fn files_dropped(app: &AppWindow, link: &EngineLink, paths: &[std::path::PathBuf]) {
    let mut playhead = app.get_playhead() as f64;
    let mut accepted = Vec::new();
    for p in paths {
        if !crate::os_drop::is_video(p) {
            app.set_engine_error(format!("{} : format non pris en charge", p.display()).into());
            continue;
        }
        let path = p.to_string_lossy().into_owned();
        accepted.push(path.clone());
        if app.get_current_page() == "timeline" {
            let track = show_view::current()
                .and_then(|s| s.track(&app.get_selected_track()).filter(|t| t.kind == TrackKind::Video).map(|t| t.id.clone()).or_else(|| s.tracks.iter().rev().find(|t| t.kind == TrackKind::Video).map(|t| t.id.clone())));
            if let Some(track) = track {
                playhead += place_media(app, link, &track, &path, playhead);
                continue;
            }
        }
        show_view::edit_pub(app, link, |show| {
            if !show.media.contains(&path) {
                show.media.push(path.clone());
            }
        });
    }
    crate::optimize::imported(app, link, &accepted);
}

/// Clic droit dans le chutier.
pub fn bin_menu(app: &AppWindow, link: &EngineLink, action: &str, path: &str) {
    match action {
        "add_to_timeline" => {
            if let Err(e) = show_view::media_add(app, link, path) {
                app.set_engine_error(e.into());
            }
        }
        "reveal" => {
            let _ = std::process::Command::new("explorer").arg(format!("/select,{path}")).spawn();
        }
        "remove" => show_view::media_remove(app, link, path),
        _ => {}
    }
}

/// Clic droit sur un clip : il devient le clip choisi, puis la commande s'applique.
pub fn clip_menu(app: &AppWindow, ctx: &Ctx, track: &str, clip: &str, action: &str) {
    app.set_selected_track(track.into());
    app.set_selected_clip(clip.into());
    // losanges des keyframes (« key.… »)
    if crate::keyframes::timeline_key(app, &ctx.link, track, clip, action) {
        return;
    }
    match action {
        "fade_in" => show_view::cycle_fade(app, &ctx.link, track, clip, false),
        "fade_out" => show_view::cycle_fade(app, &ctx.link, track, clip, true),
        other => {
            commands::run(app, ctx, other);
        }
    }
}

/// Clic droit sur l'en-tête d'une piste.
pub fn header_menu(app: &AppWindow, ctx: &Ctx, track: &str, action: &str) {
    match action {
        "rename" => {
            let name = show_view::current().and_then(|s| s.track(track).map(|t| t.name.clone())).unwrap_or_default();
            crate::ask_name(app, "track", track, &SharedString::from("Renommer la piste"), &name);
        }
        "add_video_track" => show_view::add_track(app, &ctx.link, TrackKind::Video),
        "add_light_track" => show_view::add_track(app, &ctx.link, TrackKind::Light),
        "add_title_track" => show_view::add_title_track(app, &ctx.link),
        "back_to_timeline" => ctx.link.action(arklight_live_protocol::Action::ReturnToTimeline { track: Some(track.to_string()) }),
        // clic droit sur le couloir : « lane_video:12.5 » = ajouter au temps 12,5
        a if a.starts_with("lane_") => {
            let (what, beat) = a.split_once(':').unwrap_or((a, "-1"));
            show_view::set_insert_at(beat.trim().parse::<f64>().ok().filter(|b| *b >= 0.0));
            let result = match what {
                "lane_video" => show_view::add_video(app, &ctx.link, track),
                "lane_title" => show_view::add_title(app, &ctx.link, track),
                "lane_cue" => show_view::add_cue(app, &ctx.link, track),
                _ => Ok(()),
            };
            show_view::set_insert_at(None);
            if let Err(e) = result {
                app.set_engine_error(e.into());
            }
        }
        "delete_track" => {
            let has_clips = show_view::current().and_then(|s| s.track(track).map(|t| !t.clips.is_empty())).unwrap_or(false);
            let ok = !has_clips
                || rfd::MessageDialog::new()
                    .set_title("ARKLIGHT")
                    .set_description("Cette piste contient des clips. La supprimer quand même ? (Annuler : Ctrl+Z)")
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    == rfd::MessageDialogResult::Yes;
            if ok {
                show_view::delete_track(app, &ctx.link, track);
            }
        }
        _ => {}
    }
}

/// Couleur RVB d'une cue en blanc ou en teinte (affichée sur la timeline, dans Live).
fn tone_color(q: &LightCue) -> [f64; 3] {
    use arklight_core::color::{cct_to_rgb, hs_to_rgb};
    let t = q.tone;
    let rgb = match t.mode {
        ColorMode::Rgb => return q.color,
        ColorMode::White => cct_to_rgb(t.kelvin, t.tint),
        ColorMode::Hsi => hs_to_rgb(t.hue, t.sat, cct_to_rgb(t.kelvin, 0.0)),
    };
    let m = rgb.iter().cloned().fold(1e-9, f64::max);
    rgb.map(|c| (c / m).clamp(0.0, 1.0))
}

/// Ce que les projecteurs visés savent faire de la couleur choisie (canal de température, de
/// teinte, ou simple mélange de leurs LED), comme ARKLIGHT le calcule.
/// Canaux du mode DMX des projecteurs d'une cue, s'ils sont tous du même modèle et du même mode
/// (bibliothèque d'ARKLIGHT) : réglages propres (zoom, effet, ventilateur…), imposés ou libres.
fn cue_channels(show: &Show, q: &LightCue) -> (Vec<crate::InspChannel>, String) {
    let lib = arklight_core::library();
    let targets: Vec<_> = show.fixtures.iter().filter(|f| q.fixtures.is_empty() || q.fixtures.contains(&f.id)).collect();
    let Some(first) = targets.first() else { return (Vec::new(), "Aucun projecteur visé.".into()) };
    if targets.iter().any(|f| f.fixture != first.fixture || f.mode != first.mode) {
        return (Vec::new(), "Projecteurs de modèles ou de modes différents : choisis-en un (section Projecteurs) pour régler ses canaux.".into());
    }
    let Some((ty, mode)) = lib.fixture(&first.fixture).and_then(|t| t.mode(Some(&first.mode)).map(|m| (t, m))) else {
        return (Vec::new(), "Projecteur défini dans le show : ses canaux se règlent par la couleur et le mouvement.".into());
    };
    let base = arklight_core::engine::console::default_faders(mode);
    let slots = &mode.compiled().slots;
    let rows = slots
        .iter()
        .enumerate()
        .take(64)
        .map(|(i, slot)| {
            let max = if slot.bytes() == 2 { 65535.0 } else { 255.0 };
            let set = q.channels.iter().find(|c| c.channel as usize == i);
            let name = slot.def.label.clone().unwrap_or_else(|| slot.func().name().to_string());
            let name = if slot.px >= 0 { format!("{} {} (pixel {})", i + 1, name, slot.px + 1) } else { format!("{} {}", i + 1, name) };
            crate::InspChannel {
                index: i as i32,
                name: name.into(),
                value: set.map(|c| c.value).unwrap_or(base.get(i).copied().unwrap_or(0) as f64 / max) as f32,
                set: set.is_some(),
            }
        })
        .collect();
    let used = q.channels.len();
    (
        rows,
        format!(
            "{} · {} : canaux imposés par la cue par-dessus sa couleur ({used} / {} ; « libre » : le projecteur garde sa valeur).",
            ty.name,
            if mode.name.is_empty() { mode.id.as_str() } else { mode.name.as_str() },
            arklight_live_protocol::show::MAX_RAW_CHANNELS
        ),
    )
}

fn tone_hint(show: &Show, q: &LightCue) -> String {
    use arklight_core::engine::dmx::Func;
    let lib = arklight_core::library();
    let targets: Vec<_> = show.fixtures.iter().filter(|f| q.fixtures.is_empty() || q.fixtures.contains(&f.id)).collect();
    let (mut cct, mut hue, mut rgb, mut dim) = (0, 0, 0, 0);
    for f in &targets {
        let Some(mode) = lib.fixture(&f.fixture).and_then(|t| t.mode(Some(&f.mode))) else { continue };
        let c = mode.compiled();
        if c.has(Func::Cct) {
            cct += 1;
        }
        if c.has(Func::Hue) {
            hue += 1;
        }
        if c.has(Func::Red) || c.has(Func::Green) || c.has(Func::Blue) {
            rgb += 1;
        }
        if !c.slots.iter().any(|s| s.func().is_emitter() || matches!(s.func(), Func::Cct | Func::Hue)) {
            dim += 1;
        }
    }
    match q.tone.mode {
        ColorMode::White if cct > 0 => format!("{cct} projecteur(s) avec canal de température : réglage exact."),
        ColorMode::White if rgb > 0 => "Pas de canal de température : blanc obtenu en mélangeant les LED.".into(),
        ColorMode::Hsi if hue > 0 => format!("{hue} projecteur(s) avec canaux teinte / saturation."),
        _ if dim > 0 && dim == targets.len() => "Projecteur(s) sans couleur : seule l'intensité agit.".into(),
        _ => String::new(),
    }
}
