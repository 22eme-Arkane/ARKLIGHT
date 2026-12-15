//! Le show côté interface : copie du show du moteur, affichée dans la timeline, modifiée par
//! l'interface puis renvoyée au moteur (`set_show`). Le moteur reste la référence : à la
//! connexion et à chaque nouveau show, l'interface redemande son show.

use crate::engine_link::EngineLink;
use crate::{AppWindow, ClipView, LiveCell, LiveColumn, LiveSlotView, MarkerView, MediaRow, MidiRow, SceneView, TrackInfo};
use arklight_live_protocol::Command;
use arklight_live_protocol::show::{Clip, ClipContent, CueEffect, LightCue, PatternRef, Show, TrackKind, VideoClip};
use slint::{Color, ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

thread_local! {
    /// show affiché (fil de l'interface seulement)
    static CURRENT: RefCell<Option<Show>> = const { RefCell::new(None) };
    /// fichier du show, s'il a été ouvert ou enregistré
    static PATH: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    /// historique : états précédents (annuler) et annulés (rétablir), 200 au plus
    static UNDO: RefCell<Vec<Show>> = const { RefCell::new(Vec::new()) };
    static REDO: RefCell<Vec<Show>> = const { RefCell::new(Vec::new()) };
    /// modifié depuis la dernière ouverture ou le dernier enregistrement
    static DIRTY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

const UNDO_LIMIT: usize = 200;

/// Garde l'état actuel pour « Annuler » (avant une modification, ou au début d'un glissé).
pub fn remember_for_undo() {
    if let Some(show) = CURRENT.with(|c| c.borrow().clone()) {
        UNDO.with(|u| {
            let mut u = u.borrow_mut();
            if u.last() != Some(&show) {
                u.push(show);
                if u.len() > UNDO_LIMIT {
                    u.remove(0);
                }
            }
        });
        REDO.with(|r| r.borrow_mut().clear());
    }
    DIRTY.with(|d| d.set(true));
}

/// Annuler (`redo` = false) ou rétablir la dernière modification.
pub fn undo(app: &AppWindow, link: &EngineLink, redo: bool) -> bool {
    let (from, to) = if redo { (&REDO, &UNDO) } else { (&UNDO, &REDO) };
    let Some(previous) = from.with(|s| s.borrow_mut().pop()) else { return false };
    if let Some(now) = CURRENT.with(|c| c.borrow_mut().replace(previous.clone())) {
        to.with(|s| s.borrow_mut().push(now));
    }
    DIRTY.with(|d| d.set(true));
    refresh(app, &previous);
    link.send(Command::SetShow { show: Box::new(previous) });
    true
}

pub fn is_dirty() -> bool {
    DIRTY.with(|d| d.get())
}

fn forget_history() {
    UNDO.with(|u| u.borrow_mut().clear());
    REDO.with(|r| r.borrow_mut().clear());
    DIRTY.with(|d| d.set(false));
}

/// Show reçu du moteur.
pub fn received(app: &AppWindow, show: Show) {
    // glissé en cours sur la page Mapping : le show local est plus récent
    if crate::mapping_view::dragging() || crate::lighting_view::dragging() {
        return;
    }
    refresh(app, &show);
    CURRENT.with(|c| *c.borrow_mut() = Some(show));
}

fn color(rgb: [f64; 3]) -> Color {
    let c = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::from_rgb_u8(c(rgb[0]), c(rgb[1]), c(rgb[2]))
}

pub fn file_name(media: &str) -> String {
    Path::new(media).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| media.to_string())
}

fn tracks(show: &Show, kind: TrackKind, playhead: f64) -> ModelRc<TrackInfo> {
    let rows: Vec<TrackInfo> = show
        .tracks
        .iter()
        .filter(|t| t.kind == kind)
        .map(|t| {
            let clips: Vec<ClipView> = t
                .clips
                .iter()
                .map(|c| {
                    // vignette : médias vidéo (pas les titres)
                    let thumb = match &c.content {
                        ClipContent::Video(v) if v.title.is_none() => crate::thumbs::get(&v.media),
                        _ => None,
                    };
                    let (label, tint) = match &c.content {
                        ClipContent::Video(v) => match &v.title {
                            Some(t) => (format!("T · {}", t.text.replace('\n', " ")), None),
                            None => (file_name(&v.media), None),
                        },
                        ClipContent::Light(q) => (cue_label(&show, q), Some(q.color)),
                        ClipContent::Audio(a) => (file_name(&a.media), None),
                        ClipContent::Pattern(r) => {
                            let name = show.patterns.iter().find(|p| p.id == r.pattern).map(|p| p.name.clone()).unwrap_or_else(|| r.pattern.clone());
                            (format!("{name} · pattern"), None)
                        }
                    };
                    let mut cv = ClipView {
                        id: c.id.as_str().into(),
                        start: c.start as f32,
                        length: c.length as f32,
                        label: label.into(),
                        // couleur de la cue (donnée du show) ; sinon couleur de la famille (thème)
                        use_color: tint.is_some(),
                        // luminance perçue : texte foncé sur une couleur claire
                        bright: tint.is_some_and(|[r, g, b]| 0.299 * r + 0.587 * g + 0.114 * b > 0.6),
                        fade_in: c.fades().0 as f32,
                        fade_out: c.fades().1 as f32,
                        color: color(tint.unwrap_or([0.0, 0.0, 0.0])),
                        thumb: thumb.clone().unwrap_or_default(),
                        has_thumb: thumb.is_some(),
                        ..Default::default()
                    };
                    crate::keyframes::clip_view(c, playhead, &mut cv);
                    cv
                })
                .collect();
            // jeu live : case qui joue sur la piste, passages déjà joués
            let (live, live_from, live_stopped) = LIVE.with(|l| {
                l.borrow()
                    .tracks
                    .iter()
                    .find(|x| x.track == t.id)
                    .and_then(|x| match &x.playing {
                        arklight_live_protocol::TrackPlay::Slot { slot } => show.live.iter().find(|s| &s.id == slot).map(|s| (slot_label(show, &s.content).0, pass_start(&x.track, x.since), false)),
                        arklight_live_protocol::TrackPlay::Stopped => Some((String::new(), 0.0, true)),
                        _ => None,
                    })
                    .unwrap_or_default()
            });
            let ghosts: Vec<ClipView> = GHOSTS.with(|g| {
                g.borrow()
                    .iter()
                    .filter(|g| g.track == t.id)
                    .map(|g| ClipView {
                        id: "".into(),
                        start: g.a as f32,
                        length: (g.b - g.a) as f32,
                        label: show.live.iter().find(|s| s.id == g.slot).map(|s| slot_label(show, &s.content).0).unwrap_or_default().into(),
                        ..Default::default()
                    })
                    .collect()
            });
            TrackInfo {
                code: t.id.as_str().into(),
                name: t.name.as_str().into(),
                muted: t.mute,
                solo: t.solo,
                locked: t.lock,
                clips: ModelRc::from(Rc::new(VecModel::from(clips))),
                live: live.into(),
                live_from: live_from as f32,
                live_stopped,
                ghosts: ModelRc::from(Rc::new(VecModel::from(ghosts))),
            }
        })
        .collect();
    ModelRc::from(Rc::new(VecModel::from(rows)))
}

fn refresh(app: &AppWindow, show: &Show) {
    app.set_show_name(SharedString::from(show.name.as_str()));
    app.set_beats_per_bar(show.beats_per_bar.max(1) as i32);
    app.set_video_tracks(tracks(show, TrackKind::Video, app.get_playhead() as f64));
    app.set_light_tracks(tracks(show, TrackKind::Light, app.get_playhead() as f64));
    app.set_audio_tracks(tracks(show, TrackKind::Audio, app.get_playhead() as f64));
    let markers: Vec<MarkerView> = show.markers.iter().map(|m| MarkerView { beat: m.beat as f32, name: m.name.as_str().into() }).collect();
    app.set_markers(ModelRc::from(Rc::new(VecModel::from(markers))));
    crate::sequencer::refresh(app, show);
    app.set_media_rows(media_rows(show));
    // une ligne par commande générale, puis celles apprises sur un élément (scène, case, piste)
    use arklight_live_protocol::show::ControlAction;
    let mut actions: Vec<ControlAction> = ControlAction::ALL.to_vec();
    actions.push(ControlAction::Bpm);
    for m in &show.midi_map {
        if !actions.contains(&m.action) {
            actions.push(m.action.clone());
        }
    }
    let rows: Vec<MidiRow> = actions
        .iter()
        .map(|a| MidiRow {
            key: a.key().into(),
            label: a.label(show).into(),
            source: show.midi_map.iter().find(|m| m.action == *a).map(|m| m.source.label()).unwrap_or_default().into(),
        })
        .collect();
    app.set_midi_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
    app.set_sim_has_underlay(show.underlay.is_some());
    // étiquettes MIDI sous les faders et boutons (global MidiLearn)
    MIDI_LABELS.with(|m| *m.borrow_mut() = show.midi_map.iter().map(|m| (m.action.key(), m.source.short())).collect());
    let midi = slint::ComponentHandle::global::<crate::MidiLearn>(app);
    midi.set_rev(midi.get_rev().wrapping_add(1));
    console_strips(app, show);
    console_macros(app, show);
    refresh_live(app, show);
    crate::mapping_view::refresh(app, show);
    crate::lighting_view::refresh(app, show);
    crate::simulator::show_changed(show);
    crate::inspector::refresh(app, show);
    app.set_sim_fixtures(show.fixtures.len() as i32);
    let strings = |v: Vec<String>| ModelRc::from(Rc::new(VecModel::from(v.into_iter().map(SharedString::from).collect::<Vec<_>>())));
    app.set_net_osc_out(strings(show.network.osc_out.clone()));
    app.set_net_artnet_in(strings(show.network.artnet_in.iter().map(|u| u.to_string()).collect()));
    app.set_net_sacn_in(strings(show.network.sacn_in.iter().map(|u| u.to_string()).collect()));
    app.set_video_outputs(strings(show.mapping.outputs.iter().map(|o| o.name.clone()).collect()));
}

/// Page Sorties : destinations OSC et univers Art-Net reçus (rangés dans le show).
pub fn net_edit(app: &AppWindow, link: &EngineLink, what: &str, arg: &str) -> Result<(), String> {
    let arg = arg.trim();
    match what {
        "add_osc" => {
            let target: std::net::SocketAddr = arg.parse().map_err(|_| format!("« {arg} » : adresse:port attendu (192.168.1.30:9000)"))?;
            edit(app, link, |s| {
                if !s.network.osc_out.contains(&target.to_string()) {
                    s.network.osc_out.push(target.to_string());
                }
            });
        }
        "remove_osc" => {
            let i: usize = arg.parse().map_err(|_| "ligne inconnue".to_string())?;
            edit(app, link, |s| {
                if i < s.network.osc_out.len() {
                    s.network.osc_out.remove(i);
                }
            });
        }
        "add_artnet" => {
            let u: u16 = arg.parse().ok().filter(|u| *u < 32768).ok_or_else(|| format!("« {arg} » : numéro d'univers attendu (0 à 32767)"))?;
            edit(app, link, |s| {
                if !s.network.artnet_in.contains(&u) {
                    s.network.artnet_in.push(u);
                    s.network.artnet_in.sort_unstable();
                }
            });
        }
        "add_sacn" => {
            let u: u16 = arg.parse().ok().filter(|u| (1..=63999).contains(u)).ok_or_else(|| format!("« {arg} » : numéro d'univers sACN attendu (1 à 63999)"))?;
            edit(app, link, |s| {
                if !s.network.sacn_in.contains(&u) {
                    s.network.sacn_in.push(u);
                    s.network.sacn_in.sort_unstable();
                }
            });
        }
        "remove_sacn" => {
            let i: usize = arg.parse().map_err(|_| "ligne inconnue".to_string())?;
            edit(app, link, |s| {
                if i < s.network.sacn_in.len() {
                    s.network.sacn_in.remove(i);
                }
            });
        }
        "remove_artnet" => {
            let i: usize = arg.parse().map_err(|_| "ligne inconnue".to_string())?;
            edit(app, link, |s| {
                if i < s.network.artnet_in.len() {
                    s.network.artnet_in.remove(i);
                }
            });
        }
        _ => {}
    }
    Ok(())
}

/// Modifie le show affiché, l'affiche et l'envoie au moteur (pour les autres pages).
pub fn edit_pub(app: &AppWindow, link: &EngineLink, change: impl FnOnce(&mut Show)) {
    edit(app, link, change);
}

/// Modifie le show affiché sans l'envoyer (l'appelant l'envoie) ; renvoie le show modifié.
pub fn edit_local(app: &AppWindow, change: impl FnOnce(&mut Show)) -> Option<Show> {
    let _ = app;
    CURRENT.with(|c| {
        let mut c = c.borrow_mut();
        let show = c.as_mut()?;
        change(show);
        Some(show.clone())
    })
}

/// Lecture du show affiché.
pub fn with_current(f: impl FnOnce(&Show)) {
    CURRENT.with(|c| {
        if let Some(show) = c.borrow().as_ref() {
            f(show);
        }
    });
}

pub fn current() -> Option<Show> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Modifie le show affiché, l'affiche et l'envoie au moteur.
pub fn edit(app: &AppWindow, link: &EngineLink, change: impl FnOnce(&mut Show)) {
    let before = CURRENT.with(|c| c.borrow().clone());
    let show = CURRENT.with(|c| {
        let mut c = c.borrow_mut();
        let show = c.as_mut()?;
        change(show);
        // séquenceur par piste (décision du 10/12) : plus de rythme par clip ; les scènes et le
        // show ne visent que des patterns qui existent
        show.drop_old_rhythms();
        Some(show.clone())
    });
    if let Some(show) = show {
        // rien n'a changé : pas d'étape d'historique
        if before.as_ref() == Some(&show) {
            return;
        }
        if let Some(before) = before {
            UNDO.with(|u| {
                let mut u = u.borrow_mut();
                u.push(before);
                if u.len() > UNDO_LIMIT {
                    u.remove(0);
                }
            });
            REDO.with(|r| r.borrow_mut().clear());
        }
        DIRTY.with(|d| d.set(true));
        refresh(app, &show);
        link.send(Command::SetShow { show: Box::new(show) });
    }
}

/// Muet, solo ou verrou d'une piste.
pub fn toggle(app: &AppWindow, link: &EngineLink, id: &str, what: &str) {
    edit(app, link, |show| {
        if let Some(t) = show.track_mut(id) {
            match what {
                "mute" => t.mute = !t.mute,
                "solo" => t.solo = !t.solo,
                "lock" => t.lock = !t.lock,
                _ => {}
            }
        }
    });
}

/// Ouvre un fichier show et l'envoie au moteur. Erreur : message lisible.
pub fn open(app: &AppWindow, link: &EngineLink) -> Result<Option<PathBuf>, String> {
    let mut dialog = rfd::FileDialog::new().add_filter("Show", &["json"]).set_title("Ouvrir un projet");
    let dir = crate::projects::projects_dir();
    if dir.is_dir() {
        dialog = dialog.set_directory(dir);
    }
    let Some(path) = dialog.pick_file() else { return Ok(None) };
    open_path(app, link, &path)?;
    Ok(Some(path))
}

/// Ouvre ce show et l'envoie au moteur.
pub fn open_path(app: &AppWindow, link: &EngineLink, path: &Path) -> Result<(), String> {
    let show = load(app, path)?;
    // médias pas encore en HAP (show venu d'un autre ordinateur…) : optimisés en tâche de fond
    crate::optimize::imported(app, link, &show.media);
    link.send(Command::SetShow { show: Box::new(show) });
    Ok(())
}

/// Nouveau projet vide nommé `name`, enregistré dans `path`, ouvert.
pub fn create_at(app: &AppWindow, link: &EngineLink, path: &Path, name: &str) -> Result<(), String> {
    let mut show = Show::empty(name);
    show.add_starters();
    write_show(&show, path)?;
    PATH.with(|p| *p.borrow_mut() = Some(path.to_path_buf()));
    refresh(app, &show);
    CURRENT.with(|c| *c.borrow_mut() = Some(show.clone()));
    forget_history();
    crate::setlist::refresh(app);
    link.send(Command::SetShow { show: Box::new(show) });
    Ok(())
}

/// Le fichier du show ouvert a été renommé (page Projets).
pub fn moved(from: &Path, to: &Path, _name: &str) {
    PATH.with(|p| {
        let mut p = p.borrow_mut();
        if p.as_deref() == Some(from) {
            *p = Some(to.to_path_buf());
        }
    });
}

/// Copie de secours reprise au lancement (`autosave::offer`) : affichée, envoyée au moteur dès la
/// connexion, rattachée à son fichier et marquée modifiée (elle n'est pas encore enregistrée).
pub fn restore(app: &AppWindow, show: Show, path: Option<PathBuf>) {
    PATH.with(|p| *p.borrow_mut() = path);
    refresh(app, &show);
    CURRENT.with(|c| *c.borrow_mut() = Some(show.clone()));
    forget_history();
    DIRTY.with(|d| d.set(true));
    crate::setlist::refresh(app);
    crate::engine_link::send_when_connected(Command::SetShow { show: Box::new(show) });
}

/// Show donné au lancement (`arklight-live.exe mon-show.json`) : envoyé au moteur dès la connexion.
pub fn open_at_start(app: &AppWindow, path: &Path) -> Result<(), String> {
    let show = load(app, path)?;
    crate::engine_link::send_when_connected(Command::SetShow { show: Box::new(show) });
    Ok(())
}

/// Lit un show, le vérifie et l'affiche.
fn load(app: &AppWindow, path: &Path) -> Result<Show, String> {
    let path = path.to_path_buf();
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{} : {e}", path.display()))?;
    let mut show: Show = serde_json::from_str(&text).map_err(|e| format!("show illisible : {e}"))?;
    if let Some(base) = path.parent() {
        show.absolutize_media(base);
    }
    let problems = show.validate();
    if !problems.is_empty() {
        return Err(problems.join(" ; "));
    }
    PATH.with(|p| *p.borrow_mut() = Some(path));
    refresh(app, &show);
    CURRENT.with(|c| *c.borrow_mut() = Some(show.clone()));
    forget_history();
    crate::setlist::refresh(app);
    Ok(show)
}

/// Fichier du show en cours, s'il en a un.
pub fn current_path() -> Option<PathBuf> {
    PATH.with(|p| p.borrow().clone())
}

/// Enregistre le show affiché (JSON lisible).
/// Enregistre le show : dans son fichier, ou en demandant où (`ask`, ou show jamais enregistré).
/// Renvoie le fichier écrit (`None` : abandon).
pub fn save(ask: bool) -> Result<Option<PathBuf>, String> {
    let Some(show) = CURRENT.with(|c| c.borrow().clone()) else { return Err("aucun show à enregistrer".into()) };
    let previous = PATH.with(|p| p.borrow().clone());
    if let (false, Some(path)) = (ask, &previous) {
        write_show(&show, path)?;
        DIRTY.with(|d| d.set(false));
        return Ok(Some(path.clone()));
    }
    let mut dialog = rfd::FileDialog::new().add_filter("Show", &["json"]).set_title("Enregistrer le show");
    dialog = match &previous {
        Some(p) => dialog.set_directory(p.parent().unwrap_or(Path::new("."))).set_file_name(p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
        None => dialog.set_file_name(format!("{}.json", if show.name.is_empty() { "show" } else { &show.name })),
    };
    let Some(path) = dialog.save_file() else { return Ok(None) };
    write_show(&show, &path)?;
    PATH.with(|p| *p.borrow_mut() = Some(path.clone()));
    DIRTY.with(|d| d.set(false));
    Ok(Some(path))
}

/// Écrit le show (fichier temporaire puis remplacement : jamais de fichier à moitié écrit).
fn write_show(show: &Show, path: &Path) -> Result<(), String> {
    let json = serde_json::to_string_pretty(show).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| format!("{} : {e}", path.display()))
}

// ── Édition de la timeline ──────────────────────────────────────────────

/// Couleurs proposées pour les cues (mêmes que la barre d'édition, dans le même ordre).
const CUE_COLORS: [[f64; 3]; 9] = [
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

/// Identifiant libre : préfixe + numéro suivant.
fn next_id(show: &Show, prefix: &str) -> String {
    let n = show.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| c.id.strip_prefix(prefix)?.parse::<u32>().ok()).max().unwrap_or(0);
    format!("{prefix}{}", n + 1)
}

/// Piste visée : celle choisie si elle est de la bonne famille, sinon V1 (la plus basse des
/// pistes vidéo, comme dans Resolve) ou L1 (la première des pistes lumière).
fn target_track(show: &Show, wanted: &str, kind: TrackKind) -> Option<String> {
    let mut family = show.tracks.iter().filter(|t| t.kind == kind);
    show.tracks
        .iter()
        .find(|t| t.id == wanted && t.kind == kind)
        .or_else(|| if kind == TrackKind::Video { family.last() } else { family.next() })
        .map(|t| t.id.clone())
}

fn locked(show: &Show, track: &str) -> bool {
    show.tracks.iter().any(|t| t.id == track && t.lock)
}

thread_local! {
    /// point d'insertion choisi par un clic droit sur un couloir (sinon : la tête de lecture)
    static INSERT_AT: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

/// Point d'insertion des prochains ajouts (`None` : la tête de lecture).
pub fn set_insert_at(beat: Option<f64>) {
    INSERT_AT.with(|c| c.set(beat));
}

fn insert_point(app: &AppWindow) -> f64 {
    INSERT_AT.with(|c| c.get()).unwrap_or_else(|| app.get_playhead() as f64)
}

/// Nouvelle piste vidéo nommée « Titres » (les titres sont des clips de piste vidéo).
pub fn add_title_track(app: &AppWindow, link: &EngineLink) {
    add_track_named(app, link, TrackKind::Video, Some("Titres"));
}

/// Ajoute un clip vidéo (fichier choisi) au point d'insertion (tête de lecture ou temps
/// cliqué), calé sur la mesure.
pub fn add_video(app: &AppWindow, link: &EngineLink, track: &str) -> Result<(), String> {
    let Some(target) = CURRENT.with(|c| c.borrow().as_ref().and_then(|s| target_track(s, track, TrackKind::Video))) else {
        return Err("aucune piste vidéo".into());
    };
    if CURRENT.with(|c| c.borrow().as_ref().is_some_and(|s| locked(s, &target))) {
        return Err(format!("piste {target} verrouillée"));
    }
    let Some(file) = rfd::FileDialog::new().add_filter("Vidéos et images", &crate::os_drop::media_extensions()).set_title("Ajouter un clip vidéo").pick_file() else { return Ok(()) };
    let playhead = insert_point(app);
    edit(app, link, |show| {
        let bar = show.beats_per_bar.max(1) as f64;
        let id = next_id(show, "c");
        if let Some(t) = show.track_mut(&target) {
            t.clips.push(Clip { anim: Vec::new(),
                id,
                start: (playhead / bar).floor() * bar,
                length: 4.0 * bar,
                content: ClipContent::Video(VideoClip { media: file.to_string_lossy().into_owned(), media_bpm: 120.0, offset: 0.0, opacity: 1.0, fade_in: 0.0, fade_out: 0.0, title: None, effects: Vec::new(), ..Default::default() }),
            });
        }
    });
    Ok(())
}

/// Ajoute une cue lumière d'une mesure à la tête de lecture, calée sur le temps.
pub fn add_cue(app: &AppWindow, link: &EngineLink, track: &str) -> Result<(), String> {
    let Some(target) = CURRENT.with(|c| c.borrow().as_ref().and_then(|s| target_track(s, track, TrackKind::Light))) else {
        return Err("aucune piste lumière".into());
    };
    if CURRENT.with(|c| c.borrow().as_ref().is_some_and(|s| locked(s, &target))) {
        return Err(format!("piste {target} verrouillée"));
    }
    let playhead = insert_point(app);
    edit(app, link, |show| {
        let bar = show.beats_per_bar.max(1) as f64;
        let id = next_id(show, "q");
        let name = format!("Cue {}", id.trim_start_matches('q'));
        if let Some(t) = show.track_mut(&target) {
            t.clips.push(Clip { anim: Vec::new(),
                id,
                start: playhead.floor(),
                length: bar,
                content: ClipContent::Light(LightCue { name, fixtures: Vec::new(), color: [1.0, 1.0, 1.0], intensity: 1.0, effect: CueEffect::Static, fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: Default::default(), channels: Vec::new(), groups: Vec::new() }),
            });
        }
    });
    Ok(())
}

/// Modifie un clip (sauf sur une piste verrouillée).
fn edit_clip(app: &AppWindow, link: &EngineLink, track: &str, id: &str, change: impl FnOnce(&mut Clip, f64)) {
    edit(app, link, |show| {
        let bar = show.beats_per_bar.max(1) as f64;
        if let Some(t) = show.track_mut(track).filter(|t| !t.lock) {
            if let Some(c) = t.clips.iter_mut().find(|c| c.id == id) {
                change(c, bar);
            }
        }
    });
}

pub fn move_clip(app: &AppWindow, link: &EngineLink, track: &str, id: &str, start: f64) {
    edit_clip(app, link, track, id, |c, _| c.start = start.max(0.0).round());
}

/// Rognage du début : le contenu reste à sa place dans le temps (le média avance d'autant).
pub fn trim_clip_start(app: &AppWindow, link: &EngineLink, track: &str, id: &str, start: f64) {
    edit_clip(app, link, track, id, |c, _| {
        let start = start.round().clamp(0.0, c.start + c.length - 1.0);
        let delta = start - c.start;
        c.start = start;
        c.length = (c.length - delta).max(1.0);
        // les keyframes gardent leur place dans le temps
        arklight_live_protocol::anim::shift(&mut c.anim, delta);
        if let ClipContent::Video(v) = &mut c.content {
            v.offset = (v.offset + delta).max(0.0);
        }
    });
}

pub fn resize_clip(app: &AppWindow, link: &EngineLink, track: &str, id: &str, length: f64) {
    edit_clip(app, link, track, id, |c, _| c.length = length.round().max(1.0));
}

pub fn cue_color(app: &AppWindow, link: &EngineLink, track: &str, id: &str, index: usize) {
    let Some(&color) = CUE_COLORS.get(index) else { return };
    edit_clip(app, link, track, id, |c, _| {
        if let ClipContent::Light(q) = &mut c.content {
            q.color = color;
        }
    });
}

pub fn cue_effect(app: &AppWindow, link: &EngineLink, track: &str, id: &str, effect: &str) {
    edit_clip(app, link, track, id, |c, bar| {
        if let ClipContent::Light(q) = &mut c.content {
            q.effect = match effect {
                "beat_flash" => CueEffect::BeatFlash,
                "pulse" => CueEffect::Pulse { every: bar },
                "strobe" => CueEffect::Strobe { per_beat: 4.0 },
                _ => CueEffect::Static,
            };
        }
    });
}

/// Durées de fondu proposées, en temps (un clic passe à la suivante).
const FADES: [f64; 5] = [0.0, 1.0, 2.0, 4.0, 8.0];

/// Fondu d'entrée (`out` faux) ou de sortie du clip : passe à la durée suivante.
pub fn cycle_fade(app: &AppWindow, link: &EngineLink, track: &str, id: &str, out: bool) {
    edit_clip(app, link, track, id, |c, _| {
        let length = c.length;
        let field = match &mut c.content {
            ClipContent::Video(v) => if out { &mut v.fade_out } else { &mut v.fade_in },
            ClipContent::Light(q) => if out { &mut q.fade_out } else { &mut q.fade_in },
            _ => return,
        };
        let i = FADES.iter().position(|f| (*f - *field).abs() < 1e-9).map_or(1, |i| (i + 1) % FADES.len());
        // un fondu ne dépasse pas la moitié du clip
        *field = FADES[i].min(length / 2.0);
    });
}

/// Partie gardée quand on scinde un clip.
#[derive(Clone, Copy, PartialEq)]
pub enum Keep {
    Both,
    Left,
    Right,
}

/// Scinde le clip choisi (ou, sans choix, celui de la piste choisie sous la tête de lecture) au
/// temps `at` ; la seconde partie reprend le média là où la première s'arrête.
pub fn split_at(app: &AppWindow, link: &EngineLink, track: &str, clip: &str, at: f64, keep: Keep) {
    edit(app, link, |show| {
        let Some(t) = show.tracks.iter_mut().find(|t| t.id == track) else { return };
        let Some(i) = t.clips.iter().position(|c| (clip.is_empty() || c.id == clip) && c.start < at && c.start + c.length > at) else { return };
        let original = t.clips[i].clone();
        let mut right = original.clone();
        right.start = at;
        right.length = original.start + original.length - at;
        // keyframes : chaque partie garde sa portion de courbe (valeur tenue à la coupe)
        right.anim = arklight_live_protocol::anim::slice(&original.anim, at - original.start, original.length);
        if let ClipContent::Video(v) = &mut right.content {
            v.offset += at - original.start;
            v.fade_in = 0.0;
        }
        let mut left = original;
        left.length = at - left.start;
        left.anim = arklight_live_protocol::anim::slice(&left.anim, 0.0, left.length);
        if let ClipContent::Video(v) = &mut left.content {
            v.fade_out = 0.0;
        }
        let ids: Vec<String> = t.clips.iter().map(|c| c.id.clone()).collect();
        let prefix: String = left.id.chars().take_while(|c| c.is_alphabetic()).collect();
        let mut n = 1;
        right.id = loop {
            let id = format!("{}{}", if prefix.is_empty() { "c" } else { &prefix }, ids.len() + n);
            if !ids.contains(&id) {
                break id;
            }
            n += 1;
        };
        t.clips.remove(i);
        if keep != Keep::Right {
            t.clips.push(left);
        }
        if keep != Keep::Left {
            t.clips.push(right);
        }
        t.clips.sort_by(|a, b| a.start.total_cmp(&b.start));
    });
}

/// Duplique un clip juste après lui-même.
pub fn duplicate_clip(app: &AppWindow, link: &EngineLink, track: &str, clip: &str) {
    edit(app, link, |show| {
        let prefix = if matches!(show.track(track).map(|t| t.kind), Some(TrackKind::Light)) { "q" } else { "c" };
        let id = next_id(show, prefix);
        let Some(t) = show.track_mut(track) else { return };
        let Some(c) = t.clips.iter().find(|c| c.id == clip).cloned() else { return };
        let mut copy = c.clone();
        copy.id = id;
        copy.start = c.start + c.length;
        t.clips.push(copy);
    });
}

/// Colle un clip copié à `at`, sur la piste choisie si elle est de la même famille (sinon la
/// première de cette famille).
pub fn paste_clip(app: &AppWindow, link: &EngineLink, track: &str, kind: TrackKind, clip: Clip, at: f64) {
    edit(app, link, |show| {
        let target = show.track(track).filter(|t| t.kind == kind).map(|t| t.id.clone()).or_else(|| show.tracks.iter().find(|t| t.kind == kind).map(|t| t.id.clone()));
        let Some(target) = target else { return };
        let prefix = if kind == TrackKind::Light { "q" } else { "c" };
        let id = next_id(show, prefix);
        if let Some(t) = show.track_mut(&target) {
            let mut c = clip;
            c.id = id;
            c.start = at;
            t.clips.push(c);
        }
    });
}

pub fn delete_clip(app: &AppWindow, link: &EngineLink, track: &str, id: &str) {
    edit(app, link, |show| {
        if let Some(t) = show.track_mut(track).filter(|t| !t.lock) {
            t.clips.retain(|c| c.id != id);
        }
    });
}

/// La sélection est-elle une cue lumière ?
/// Deck du crossfader d'une piste vidéo : aucun → A → B → aucun.
pub fn cycle_deck(app: &AppWindow, link: &EngineLink, track: &str) {
    use arklight_live_protocol::show::Deck;
    edit(app, link, |show| {
        if let Some(t) = show.track_mut(track) {
            t.deck = match t.deck {
                None => Some(Deck::A),
                Some(Deck::A) => Some(Deck::B),
                Some(Deck::B) => None,
            };
        }
    });
}

/// Texte du titre choisi (`None` : la sélection n'est pas un titre).
pub fn title_of(track: &str, id: &str) -> Option<String> {
    CURRENT.with(|c| {
        let c = c.borrow();
        let clip = c.as_ref()?.tracks.iter().find(|t| t.id == track)?.clips.iter().find(|c| c.id == id)?;
        match &clip.content {
            ClipContent::Video(VideoClip { title: Some(t), .. }) => Some(t.text.clone()),
            _ => None,
        }
    })
}

/// Ajoute un titre de 2 mesures à la tête de lecture, sur la piste vidéo choisie (ou la plus haute).
pub fn add_title(app: &AppWindow, link: &EngineLink, track: &str) -> Result<(), String> {
    let Some(target) = CURRENT.with(|c| c.borrow().as_ref().and_then(|s| target_track(s, track, TrackKind::Video))) else {
        return Err("aucune piste vidéo".into());
    };
    if CURRENT.with(|c| c.borrow().as_ref().is_some_and(|s| locked(s, &target))) {
        return Err(format!("piste {target} verrouillée"));
    }
    let playhead = insert_point(app);
    edit(app, link, |show| {
        let bar = show.beats_per_bar.max(1) as f64;
        let id = next_id(show, "c");
        if let Some(t) = show.track_mut(&target) {
            let title = arklight_live_protocol::show::Title { text: "TITRE".into(), ..Default::default() };
            t.clips.push(Clip { anim: Vec::new(),
                id,
                start: (playhead / bar).floor() * bar,
                length: 2.0 * bar,
                content: ClipContent::Video(VideoClip { media: String::new(), media_bpm: 120.0, offset: 0.0, opacity: 1.0, fade_in: 0.5, fade_out: 0.5, title: Some(title), effects: Vec::new(), ..Default::default() }),
            });
        }
    });
    Ok(())
}

/// Modifie le titre choisi : texte, taille, hauteur, couleur (numéro de la palette des cues).
pub fn title_edit(app: &AppWindow, link: &EngineLink, track: &str, id: &str, what: &str, value: &str) {
    let palette: Vec<[f64; 3]> = {
        use slint::Model;
        let p = app.global::<crate::Theme>().get_cue_palette();
        (0..p.row_count()).filter_map(|i| p.row_data(i)).map(|c| [c.red() as f64 / 255.0, c.green() as f64 / 255.0, c.blue() as f64 / 255.0]).collect()
    };
    edit(app, link, |show| {
        let Some(c) = show.track_mut(track).and_then(|t| t.clips.iter_mut().find(|c| c.id == id)) else { return };
        let ClipContent::Video(VideoClip { title: Some(t), .. }) = &mut c.content else { return };
        match what {
            "text" => t.text = value.replace("\\n", "\n"),
            "size" => t.size = value.parse().unwrap_or(t.size),
            "y" => t.position[1] = value.parse().unwrap_or(t.position[1]),
            "color" => {
                if let Some(rgb) = value.parse::<usize>().ok().and_then(|i| palette.get(i)) {
                    t.color = *rgb;
                }
            }
            _ => {}
        }
    });
}

pub fn is_cue(track: &str, id: &str) -> bool {
    CURRENT.with(|c| {
        c.borrow().as_ref().is_some_and(|s| s.tracks.iter().any(|t| t.id == track && t.clips.iter().any(|c| c.id == id && matches!(c.content, ClipContent::Light(_)))))
    })
}

// ── Médias ──────────────────────────────────────────────────────────────

thread_local! {
    /// infos des médias déjà lues (l'en-tête n'est relu qu'à l'import ou à la conversion)
    static PROBED: RefCell<std::collections::HashMap<String, Option<arklight_live_media::MediaInfo>>> = RefCell::new(std::collections::HashMap::new());
}

fn media_rows(show: &Show) -> ModelRc<MediaRow> {
    let rows: Vec<MediaRow> = show
        .media
        .iter()
        .map(|path| {
            let info = PROBED.with(|p| p.borrow_mut().entry(path.clone()).or_insert_with(|| arklight_live_media::probe(Path::new(path)).ok()).clone());
            // média optimisé (HAP Q) écrit à côté : c'est lui que le moteur lit
            let optimized = arklight_live_media::optimized_path(Path::new(path)).is_some_and(|p| p.is_file());
            let (text, hap, missing) = match &info {
                Some(i) => {
                    let mut text = format!("{} · {}×{} · {:.2} i/s · {:.1} s", i.codec, i.width, i.height, i.fps, i.duration);
                    if optimized && !i.hap {
                        text.push_str(" · média optimisé (Hap Q)");
                    } else if !i.hap {
                        text.push_str(" · lecture directe");
                    }
                    (text, i.hap || optimized, false)
                }
                None => (String::new(), false, true),
            };
            let thumb = crate::thumbs::get(path);
            // colonnes de la vue « Détails » du chutier (retour du 13/12)
            let (codec, size, fps, duration) = match &info {
                Some(i) => (i.codec.clone(), format!("{}×{}", i.width, i.height), format!("{:.2}", i.fps), format!("{}:{:04.1}", (i.duration / 60.0).floor() as u64, i.duration % 60.0)),
                None => Default::default(),
            };
            let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            let weight = match bytes {
                0 => String::new(),
                b if b >= 1 << 30 => format!("{:.1} Go", b as f64 / (1u64 << 30) as f64),
                b if b >= 1 << 20 => format!("{:.0} Mo", b as f64 / (1u64 << 20) as f64),
                b => format!("{:.0} Ko", (b as f64 / 1024.0).max(1.0)),
            };
            let state = if missing {
                crate::lang::tr("introuvable", "missing").to_string()
            } else if info.as_ref().is_some_and(|i| i.hap) {
                "HAP".to_string()
            } else if optimized {
                crate::lang::tr("optimisé (Hap Q)", "optimized (Hap Q)").to_string()
            } else {
                crate::lang::tr("lecture directe", "direct playback").to_string()
            };
            let folder = Path::new(path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            MediaRow {
                path: path.as_str().into(),
                name: file_name(path).into(),
                codec: codec.into(),
                size: size.into(),
                fps: fps.into(),
                duration: duration.into(),
                weight: weight.into(),
                state: state.into(),
                folder: folder.into(),
                info: text.into(),
                hap,
                missing,
                chosen: crate::bin_select::is_selected(path),
                drag: crate::bin_select::drag_text(path).into(),
                has_thumb: thumb.is_some(),
                thumb: thumb.unwrap_or_default(),
            }
        })
        .collect();
    ModelRc::from(Rc::new(VecModel::from(rows)))
}

/// Image de fond du plan de feu (simulateur, Plan 2D) : choisir, élargir, tourner, retirer.
pub fn underlay_edit(app: &AppWindow, link: &EngineLink, what: &str) {
    use arklight_live_protocol::show::Underlay;
    if what == "choose" {
        let Some(file) = crate::picture::pick() else { return };
        // PNG, JPEG, WebP : tels quels ; les autres (HEIC d'iPhone, TIFF, RAW…) convertis à côté du show
        let ext = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let path = if ["png", "jpg", "jpeg", "webp"].contains(&ext.as_str()) {
            file.to_string_lossy().into_owned()
        } else {
            let converted = crate::picture::load(&file, 4096).and_then(|pic| {
                let dir = current_path().and_then(|p| p.parent().map(|d| d.join("Plans dessinés"))).unwrap_or_else(|| std::env::temp_dir().join("ArkLight").join("Plans dessinés"));
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "plan".into());
                let out = dir.join(format!("{stem}.{}", pic.ext()));
                std::fs::write(&out, &pic.bytes).map_err(|e| e.to_string())?;
                Ok(out.to_string_lossy().into_owned())
            });
            match converted {
                Ok(p) => p,
                Err(e) => {
                    app.set_engine_error(format!("image de fond : {e}").into());
                    return;
                }
            }
        };
        edit(app, link, |show| {
            let keep = show.underlay.take();
            show.underlay = Some(match keep {
                Some(u) => Underlay { path, ..u },
                None => Underlay { path, x: 0.0, z: 0.0, width: 14.0, rotation: 0.0, opacity: 0.6, floor3d: false },
            });
        });
    } else {
        edit(app, link, |show| {
            match (what, show.underlay.as_mut()) {
                ("wider", Some(u)) => u.width = (u.width + 1.0).min(200.0),
                ("narrower", Some(u)) => u.width = (u.width - 1.0).max(1.0),
                ("rotate", Some(u)) => u.rotation = (u.rotation + 90.0).rem_euclid(360.0),
                ("remove", _) => show.underlay = None,
                _ => {}
            }
        });
    }
    app.set_sim_has_underlay(current().is_some_and(|s| s.underlay.is_some()));
}

/// Pistes vidéo et chutiers redessinés (vignette arrivée).
pub fn refresh_tracks(app: &AppWindow) {
    with_current(|show| {
        app.set_video_tracks(tracks(show, TrackKind::Video, app.get_playhead() as f64));
        refresh_bins(app, show);
        refresh_live(app, show);
    });
}

/// Chutiers redessinés (sélection, vignettes). Les lignes sont mises à jour sur place quand les
/// médias n'ont pas changé : recréer la liste pendant un appui couperait le glisser qui commence.
pub fn refresh_bins(app: &AppWindow, show: &Show) {
    use slint::Model;
    let rows = app.get_media_rows();
    let fresh = media_rows(show);
    if rows.row_count() == fresh.row_count() && (0..rows.row_count()).all(|i| rows.row_data(i).map(|r| r.path) == fresh.row_data(i).map(|r| r.path)) {
        for i in 0..rows.row_count() {
            if let Some(r) = fresh.row_data(i)
                && rows.row_data(i).as_ref() != Some(&r)
            {
                rows.set_row_data(i, r);
            }
        }
    } else {
        app.set_media_rows(fresh);
    }
    crate::inspector::refresh_bin(app, show);
}

/// Oublie les infos lues d'un média (relues au prochain affichage, après une conversion).
pub fn forget_probe(path: &Path) {
    let p = path.to_string_lossy().into_owned();
    PROBED.with(|c| c.borrow_mut().remove(&p));
}

/// Page Médias redessinée (après une conversion).
pub fn refresh_media(app: &AppWindow, show: &Show) {
    app.set_media_rows(media_rows(show));
}

/// Importe des médias (vidéos de tous formats, images) dans le show ; ceux qui ne sont pas en
/// HAP sont optimisés en tâche de fond.
pub fn media_import(app: &AppWindow, link: &EngineLink) {
    let Some(files) = rfd::FileDialog::new().add_filter("Vidéos et images", &crate::os_drop::media_extensions()).set_title("Importer des médias").pick_files() else { return };
    let mut added = Vec::new();
    edit(app, link, |show| {
        for f in files {
            let p = f.to_string_lossy().into_owned();
            PROBED.with(|c| c.borrow_mut().remove(&p));
            if !show.media.contains(&p) {
                show.media.push(p.clone());
            }
            added.push(p);
        }
    });
    crate::optimize::imported(app, link, &added);
}

pub fn media_remove(app: &AppWindow, link: &EngineLink, path: &str) {
    edit(app, link, |show| show.media.retain(|m| m != path));
}

/// Pose un média des médias du show sur la piste vidéo choisie (sinon V1), à la tête de lecture.
pub fn media_add(app: &AppWindow, link: &EngineLink, path: &str) -> Result<(), String> {
    let wanted = app.get_selected_track().to_string();
    let Some(target) = CURRENT.with(|c| c.borrow().as_ref().and_then(|s| target_track(s, &wanted, TrackKind::Video))) else {
        return Err("aucune piste vidéo".into());
    };
    if CURRENT.with(|c| c.borrow().as_ref().is_some_and(|s| locked(s, &target))) {
        return Err(format!("piste {target} verrouillée"));
    }
    let playhead = app.get_playhead() as f64;
    let path = path.to_string();
    edit(app, link, |show| {
        let bar = show.beats_per_bar.max(1) as f64;
        let id = next_id(show, "c");
        if let Some(t) = show.track_mut(&target) {
            t.clips.push(Clip { anim: Vec::new(),
                id,
                start: (playhead / bar).floor() * bar,
                length: 4.0 * bar,
                content: ClipContent::Video(VideoClip { media: path, media_bpm: 120.0, offset: 0.0, opacity: 1.0, fade_in: 0.0, fade_out: 0.0, title: None, effects: Vec::new(), ..Default::default() }),
            });
        }
    });
    Ok(())
}

// ── Grille live ─────────────────────────────────────────────────────────

thread_local! {
    /// dernier état live reçu du moteur (qui joue quoi)
    static LIVE: RefCell<arklight_live_protocol::LiveState> = RefCell::new(arklight_live_protocol::LiveState::default());
}

/// Libellé d'une cue : les projecteurs qu'elle vise (« Astera AX9 », « Face + Contre »,
/// « Face + 3 autres », « Tous les projecteurs »), puis son nom s'il a été choisi (pas « Cue 7 »).
pub fn cue_label(show: &Show, q: &LightCue) -> String {
    let names: Vec<&str> = q.fixtures.iter().map(|id| show.fixtures.iter().find(|f| &f.id == id).map(|f| f.name.as_str()).unwrap_or(id.as_str())).collect();
    let target = match names.as_slice() {
        [] => "Tous les projecteurs".to_string(),
        [one] => one.to_string(),
        [a, b] => format!("{a} + {b}"),
        [a, rest @ ..] => format!("{a} + {} autres", rest.len()),
    };
    let automatic = q.name.trim().is_empty() || q.name.strip_prefix("Cue ").is_some_and(|n| n.trim().parse::<u32>().is_ok());
    if automatic { target } else { format!("{target} · {}", q.name) }
}

fn slot_label(show: &Show, content: &ClipContent) -> (String, &'static str, Option<[f64; 3]>) {
    match content {
        ClipContent::Video(v) => (file_name(&v.media), "video", None),
        ClipContent::Light(q) => (cue_label(show, q), "cue", Some(q.color)),
        ClipContent::Pattern(r) => (show.patterns.iter().find(|p| p.id == r.pattern).map(|p| p.name.clone()).unwrap_or_else(|| r.pattern.clone()), "pattern", None),
        ClipContent::Audio(a) => (file_name(&a.media), "", None),
    }
}

fn play_key(p: &arklight_live_protocol::TrackPlay) -> &'static str {
    match p {
        arklight_live_protocol::TrackPlay::Timeline => "timeline",
        arklight_live_protocol::TrackPlay::Slot { .. } => "slot",
        arklight_live_protocol::TrackPlay::Stopped => "stopped",
    }
}

/// Grille live, façon Resolume : une ligne par couche (vidéo du dessus en haut, comme sur la
/// timeline, puis lumière), une colonne par scène, et l'inspecteur.
fn refresh_live(app: &AppWindow, show: &Show) {
    let live = LIVE.with(|l| l.borrow().clone());
    let is_slot = |p: &Option<arklight_live_protocol::TrackPlay>, id: &str| matches!(p, Some(arklight_live_protocol::TrackPlay::Slot { slot }) if slot == id);
    let mut tracks: Vec<&arklight_live_protocol::show::Track> = show.tracks.iter().filter(|t| t.kind == TrackKind::Video).collect();
    tracks.extend(show.tracks.iter().filter(|t| t.kind == TrackKind::Light));
    let columns: Vec<LiveColumn> = tracks
        .iter()
        .map(|t| {
            let state = live.tracks.iter().find(|l| l.track == t.id);
            let cells: Vec<LiveCell> = show
                .scenes
                .iter()
                .map(|sc| match show.slot_at(&t.id, &sc.id) {
                    Some(slot) => {
                        let (label, kind, tint) = slot_label(show, &slot.content);
                        // vignette du média (demandée au besoin : la grille est redessinée à son arrivée)
                        let thumb = match &slot.content {
                            ClipContent::Video(v) if v.title.is_none() => crate::thumbs::get(&v.media),
                            _ => None,
                        };
                        LiveCell {
                            has_thumb: thumb.is_some(),
                            thumb: thumb.unwrap_or_default(),
                            slot: slot.id.as_str().into(),
                            label: label.into(),
                            kind: kind.into(),
                            color: color(tint.unwrap_or([0.0, 0.0, 0.0])),
                            use_color: tint.is_some(),
                            bright: tint.is_some_and(|[r, g, b]| 0.299 * r + 0.587 * g + 0.114 * b > 0.6),
                            playing: state.is_some_and(|s| is_slot(&Some(s.playing.clone()), &slot.id)),
                            queued: state.is_some_and(|s| is_slot(&s.next, &slot.id)),
                        }
                    }
                    None => LiveCell::default(),
                })
                .collect();
            LiveColumn {
                track: t.id.as_str().into(),
                name: t.name.as_str().into(),
                kind: if t.kind == TrackKind::Video { "video".into() } else { "light".into() },
                cells: ModelRc::from(Rc::new(VecModel::from(cells))),
                state: state.map(|s| play_key(&s.playing)).unwrap_or("timeline").into(),
                next: state.and_then(|s| s.next.as_ref().map(play_key)).unwrap_or("").into(),
                deck: match t.deck {
                    Some(arklight_live_protocol::show::Deck::A) => "A".into(),
                    Some(arklight_live_protocol::show::Deck::B) => "B".into(),
                    None => "".into(),
                },
            }
        })
        .collect();
    app.set_live_columns(ModelRc::from(Rc::new(VecModel::from(columns))));
    let scenes: Vec<SceneView> = show
        .scenes
        .iter()
        .map(|sc| {
            let slots: Vec<&str> = show.live.iter().filter(|s| s.scene == sc.id).map(|s| s.id.as_str()).collect();
            let playing = !slots.is_empty() && slots.iter().all(|id| live.tracks.iter().any(|l| is_slot(&Some(l.playing.clone()), id)));
            let queued = slots.iter().any(|id| live.tracks.iter().any(|l| is_slot(&l.next, id)));
            let seq = match sc.pattern.as_deref() {
                None => String::new(),
                Some("") => "■".to_string(),
                Some(id) => show.patterns.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default(),
            };
            if playing {
                LAST_SCENE.with(|l| *l.borrow_mut() = Some(sc.id.clone()));
            }
            SceneView { id: sc.id.as_str().into(), name: sc.name.as_str().into(), playing, queued, seq: seq.into() }
        })
        .collect();
    app.set_live_scenes(ModelRc::from(Rc::new(VecModel::from(scenes))));
    let names: Vec<SharedString> = show.patterns.iter().map(|p| SharedString::from(p.name.as_str())).collect();
    app.set_pattern_names(ModelRc::from(Rc::new(VecModel::from(names))));
    live_selected(app, show);
}

/// Inspecteur de la page Live : la case (ou la scène) choisie.
fn live_selected(app: &AppWindow, show: &Show) {
    let track = app.get_live_sel_track().to_string();
    let scene = app.get_live_sel_scene().to_string();
    let t = show.track(&track);
    let mut v = LiveSlotView {
        track: track.as_str().into(),
        track_name: t.map(|t| format!("{} {}", t.id, t.name)).unwrap_or_default().into(),
        track_kind: match t.map(|t| t.kind) {
            Some(TrackKind::Video) => "video".into(),
            Some(TrackKind::Light) => "light".into(),
            _ => "".into(),
        },
        scene: scene.as_str().into(),
        scene_name: show.scenes.iter().find(|s| s.id == scene).map(|s| s.name.clone()).unwrap_or_default().into(),
        ..Default::default()
    };
    if track.is_empty() && !scene.is_empty() {
        let (labels, values, index) = crate::sequencer::scene_choices(show, &scene);
        v.seq_labels = ModelRc::from(Rc::new(VecModel::from(labels)));
        v.seq_values = ModelRc::from(Rc::new(VecModel::from(values)));
        v.seq_index = index;
    }
    if let Some(slot) = show.slot_at(&track, &scene) {
        let (label, kind, tint) = slot_label(show, &slot.content);
        v.exists = true;
        v.slot = slot.id.as_str().into();
        v.kind = kind.into();
        v.label = label.into();
        v.color = color(tint.unwrap_or([1.0, 1.0, 1.0]));
        if let ClipContent::Video(vc) = &slot.content {
            let mut iv = crate::InspectorView { kind: "video".into(), ..Default::default() };
            crate::inspector::video_view(vc, &mut iv);
            app.set_live_clip_view(iv);
        }
        match &slot.content {
            ClipContent::Light(q) => {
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
                v.fade_in = q.fade_in as f32;
            }
            ClipContent::Video(c) => v.fade_in = c.fade_in as f32,
            _ => {}
        }
    }
    app.set_live_selected(v);
}

/// Sélection changée dans la grille.
pub fn live_selection_changed(app: &AppWindow) {
    CURRENT.with(|c| {
        if let Some(show) = c.borrow().as_ref() {
            live_selected(app, show);
        }
    });
}

/// État live reçu du moteur : la grille n'est redessinée que si ce qui joue a changé.
pub fn live_state(app: &AppWindow, state: &arklight_live_protocol::LiveState) {
    app.set_live_quantize(state.quantize.key().into());
    app.set_live_recording(state.recording);
    crate::sequencer::engine_state(app, state.sequencer.clone(), state.sequencer_next.clone());
    app.set_master_video(state.masters.video as f32);
    app.set_master_crossfade(state.masters.crossfade as f32);
    app.set_master_light(state.masters.light as f32);
    app.set_master_strobe(state.masters.strobe);
    app.set_master_flash(state.masters.flash);
    // niveaux des pistes (console) : seules les tranches sont redessinées
    let levels_changed = LIVE.with(|l| {
        let l = l.borrow();
        l.tracks.len() != state.tracks.len() || l.tracks.iter().zip(&state.tracks).any(|(a, b)| a.level != b.level)
    });
    let changed = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        let same_but_level = l.tracks.len() == state.tracks.len() && l.tracks.iter().zip(&state.tracks).all(|(a, b)| arklight_live_protocol::LiveTrack { level: b.level, ..a.clone() } == *b);
        let changed = !same_but_level;
        if changed {
            if std::env::var_os("ARKLIGHT_LIVE_TRACE").is_some() {
                let short = |v: &[arklight_live_protocol::LiveTrack]| v.iter().map(|t| format!("{}={:?}@{}", t.track, t.playing, t.since)).collect::<Vec<_>>().join(" ");
                eprintln!("[live] {:.2} : {} -> {}", app.get_playhead(), short(&l.tracks), short(&state.tracks));
            }
            note_passes(&l.tracks, &state.tracks, app.get_playhead() as f64);
        }
        *l = state.clone();
        changed
    });
    if changed {
        // toutes les pistes sur la grille (au moins une case qui joue) : la timeline attend
        let on_grid = state.tracks.iter().all(|t| !matches!(t.playing, arklight_live_protocol::TrackPlay::Timeline));
        let any_slot = state.tracks.iter().any(|t| matches!(t.playing, arklight_live_protocol::TrackPlay::Slot { .. }));
        app.set_live_mode(!state.tracks.is_empty() && on_grid && any_slot);
        // bouton de mode : « Live » dès qu'une piste a quitté la timeline (case ou arrêt)
        app.set_live_engaged(state.tracks.iter().any(|t| !matches!(t.playing, arklight_live_protocol::TrackPlay::Timeline)));
        CURRENT.with(|c| {
            if let Some(show) = c.borrow().as_ref() {
                refresh_live(app, show);
                app.set_video_tracks(tracks(show, TrackKind::Video, app.get_playhead() as f64));
                app.set_light_tracks(tracks(show, TrackKind::Light, app.get_playhead() as f64));
            }
        });
        app.set_live_takes(takes(app.get_playhead() as f64) as i32);
    }
    if levels_changed && !changed {
        with_current(|show| console_strips(app, show));
    }
}

thread_local! {
    /// bouton ou fader MIDI appris, par clé de commande (« CC7 »…)
    static MIDI_LABELS: RefCell<std::collections::HashMap<String, String>> = RefCell::new(std::collections::HashMap::new());
}

/// Étiquette MIDI d'une commande (global MidiLearn).
pub fn midi_label(key: &str) -> String {
    MIDI_LABELS.with(|m| m.borrow().get(key).cloned().unwrap_or_default())
}

/// Console : une tranche par piste vidéo puis lumière, au niveau reçu du moteur.
pub fn console_strips(app: &AppWindow, show: &Show) {
    let level = |id: &str| LIVE.with(|l| l.borrow().tracks.iter().find(|t| t.track == id).map(|t| t.level).unwrap_or(1.0));
    let strips: Vec<crate::ConsoleStrip> = [TrackKind::Video, TrackKind::Light]
        .iter()
        .flat_map(|k| show.tracks.iter().filter(move |t| t.kind == *k))
        .map(|t| crate::ConsoleStrip {
            track: t.id.as_str().into(),
            name: t.name.as_str().into(),
            kind: if t.kind == TrackKind::Video { "video" } else { "light" }.into(),
            level: level(&t.id) as f32,
        })
        .collect();
    set_rows_in_place(&app.get_console_strips(), strips, |m| app.set_console_strips(m), |a, b| a.track == b.track);
}

/// Met à jour une liste affichée sans la recréer quand ses lignes sont les mêmes (`same`) : un
/// fader en cours de glisser n'est pas remplacé par un autre (sinon le glisser s'arrête au premier
/// niveau renvoyé par le moteur). Autre liste : remplacée.
pub fn set_rows_in_place<T: Clone + PartialEq + 'static>(current: &ModelRc<T>, rows: Vec<T>, set: impl FnOnce(ModelRc<T>), same: impl Fn(&T, &T) -> bool) {
    use slint::Model;
    let same_rows = current.row_count() == rows.len() && rows.iter().enumerate().all(|(i, r)| current.row_data(i).is_some_and(|c| same(&c, r)));
    if same_rows {
        for (i, r) in rows.into_iter().enumerate() {
            if current.row_data(i).as_ref() != Some(&r) {
                current.set_row_data(i, r);
            }
        }
    } else {
        set(ModelRc::from(Rc::new(VecModel::from(rows))));
    }
}

/// Console : boutons des macros, pas de celle qu'on modifie et commandes proposées.
pub fn console_macros(app: &AppWindow, show: &Show) {
    use arklight_live_protocol::show::ControlAction;
    let rows: Vec<crate::MacroRow> = show
        .macros
        .iter()
        .map(|m| {
            let beats: f64 = m.steps.iter().map(|s| s.wait.max(0.0)).sum();
            let info = if beats > 0.0 { format!("{} pas · {} t", m.steps.len(), beats) } else { format!("{} pas", m.steps.len()) };
            crate::MacroRow { id: m.id.as_str().into(), name: m.name.as_str().into(), info: info.into() }
        })
        .collect();
    app.set_console_macros(ModelRc::from(Rc::new(VecModel::from(rows))));
    let editing = app.get_console_macro_editing().to_string();
    let steps: Vec<crate::MacroStepRow> = match show.macros.iter().find(|m| m.id == editing) {
        Some(m) => m.steps.iter().map(|s| crate::MacroStepRow { label: macro_step_label(&s.control, s.value, show).into(), wait: format!("{}", s.wait).into() }).collect(),
        None => {
            if !editing.is_empty() {
                app.set_console_macro_editing("".into());
            }
            Vec::new()
        }
    };
    app.set_console_macro_steps(ModelRc::from(Rc::new(VecModel::from(steps))));
    // commandes proposées : boutons généraux, masters à 0 / 100 %, scènes, pistes
    let mut commands: Vec<crate::MacroCommand> = Vec::new();
    let mut push = |key: String, label: String| commands.push(crate::MacroCommand { key: key.into(), label: label.into() });
    for a in ControlAction::ALL.iter().filter(|a| a.in_macro()) {
        if a.is_fader() {
            for v in [0.0, 1.0] {
                push(format!("{}@{v}", a.key()), macro_step_label(a, v, show));
            }
        } else {
            push(a.key(), a.label(show));
        }
    }
    for sc in &show.scenes {
        let a = ControlAction::LaunchScene { scene: sc.id.clone() };
        push(a.key(), a.label(show));
    }
    for t in show.tracks.iter().filter(|t| t.kind != TrackKind::Audio) {
        for a in [ControlAction::StopTrack { track: t.id.clone() }, ControlAction::TrackTimeline { track: t.id.clone() }] {
            push(a.key(), a.label(show));
        }
    }
    app.set_console_macro_commands(ModelRc::from(Rc::new(VecModel::from(commands))));
}

/// Libellé d'un pas de macro (« Noir général », « Master lumière (fader) → 0 % »).
fn macro_step_label(control: &arklight_live_protocol::show::ControlAction, value: f64, show: &Show) -> String {
    if control.is_fader() {
        format!("{} → {} %", control.label(show), (value * 100.0).round())
    } else {
        control.label(show)
    }
}

/// Console : actions sur les macros (lancer, créer, modifier les pas…).
pub fn macro_edit(app: &AppWindow, link: &EngineLink, what: &str, id: &str, arg: &str) {
    use arklight_live_protocol::show::{ControlAction, MAX_MACRO_STEPS, MacroStep};
    match what {
        "run" => link.action(arklight_live_protocol::Action::RunMacro { id: id.to_string() }),
        "new" => crate::ask_name(app, "new_macro", "", &"Nom de la macro".into(), "Macro"),
        "rename" => {
            let name = current().and_then(|s| s.macros.iter().find(|m| m.id == id).map(|m| m.name.clone())).unwrap_or_default();
            crate::ask_name(app, "macro", id, &"Nom de la macro".into(), &name);
        }
        "edit" | "done" => {
            app.set_console_macro_editing(if what == "edit" { id } else { "" }.into());
            with_current(|show| console_macros(app, show));
        }
        "delete" => edit(app, link, |show| show.macros.retain(|m| m.id != id)),
        "add_step" => {
            let (key, value) = match arg.split_once('@') {
                Some((k, v)) => (k, v.parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(0.0).clamp(0.0, 1.0)),
                None => (arg, 0.0),
            };
            let Some(control) = ControlAction::from_key(key).filter(|c| c.in_macro()) else { return };
            edit(app, link, |show| {
                if let Some(m) = show.macros.iter_mut().find(|m| m.id == id)
                    && m.steps.len() < MAX_MACRO_STEPS
                {
                    // un pas ajouté après d'autres attend un temps par défaut
                    let wait = if m.steps.is_empty() { 0.0 } else { 1.0 };
                    m.steps.push(MacroStep { control, value, wait });
                }
            });
        }
        "wait" | "remove_step" => {
            let (i, delta) = match arg.split_once(':') {
                Some((i, d)) => (i.parse::<usize>().ok(), d.parse::<f64>().unwrap_or(0.0)),
                None => (arg.parse::<usize>().ok(), 0.0),
            };
            let Some(i) = i else { return };
            edit(app, link, |show| {
                let Some(m) = show.macros.iter_mut().find(|m| m.id == id) else { return };
                if what == "remove_step" {
                    if i < m.steps.len() {
                        m.steps.remove(i);
                    }
                } else if let Some(s) = m.steps.get_mut(i) {
                    s.wait = (s.wait + delta).clamp(0.0, 64.0);
                }
            });
        }
        _ => {}
    }
}

/// Passage d'une case sur une piste (jeu live), noté pour la timeline.
#[derive(Debug, Clone)]
struct LivePass {
    track: String,
    slot: String,
    /// temps où la case est partie (la vidéo reprend de là), début et fin du passage
    since: f64,
    a: f64,
    b: f64,
}

thread_local! {
    static GHOSTS: RefCell<Vec<LivePass>> = const { RefCell::new(Vec::new()) };
    /// coupures des cases qui jouent encore : (piste, départ de la case, temps de la coupure) ;
    /// « Garder le live » et « Effacer » traitent ce qui a été joué avant (retour du 11/12 : les
    /// boutons semblaient ne rien faire, la case en cours restait comptée et affichée)
    static CUTS: RefCell<Vec<(String, f64, f64)>> = const { RefCell::new(Vec::new()) };
}

/// Début de ce qui reste à garder d'une case partie à `since` sur `track`.
fn pass_start(track: &str, since: f64) -> f64 {
    CUTS.with(|c| c.borrow().iter().find(|(t, s, _)| t == track && *s == since).map_or(since, |(_, _, at)| at.max(since)))
}

/// Coupe les cases qui jouent à `now` : ce qui précède est traité.
fn cut_playing(now: f64) {
    let playing: Vec<(String, f64)> = LIVE.with(|l| {
        l.borrow().tracks.iter().filter(|t| matches!(t.playing, arklight_live_protocol::TrackPlay::Slot { .. })).map(|t| (t.track.clone(), t.since)).collect()
    });
    CUTS.with(|c| *c.borrow_mut() = playing.into_iter().map(|(t, s)| (t, s, now)).collect());
}

/// Une piste quitte une case : son passage est noté (jusqu'au départ de la suivante, sinon
/// jusqu'à la tête de lecture).
fn note_passes(before: &[arklight_live_protocol::LiveTrack], after: &[arklight_live_protocol::LiveTrack], now: f64) {
    use arklight_live_protocol::TrackPlay;
    for old in before {
        let TrackPlay::Slot { slot } = &old.playing else { continue };
        let new = after.iter().find(|t| t.track == old.track);
        let same = new.is_some_and(|n| n.playing == old.playing && n.since == old.since);
        if same {
            continue;
        }
        let end = match new {
            Some(n) if matches!(n.playing, TrackPlay::Slot { .. }) && n.since > old.since => n.since,
            _ => now,
        };
        let a = pass_start(&old.track, old.since);
        if end > a + 1e-6 {
            GHOSTS.with(|g| g.borrow_mut().push(LivePass { track: old.track.clone(), slot: slot.clone(), since: old.since, a, b: end }));
        }
    }
}

thread_local! {
    /// dernière scène jouée en entier (bouton de mode « Live » : la relance)
    static LAST_SCENE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Scène lancée par le bouton de mode « Live » : la dernière jouée, sinon la première qui a des cases.
pub fn scene_for_live_mode() -> Option<String> {
    let show = current()?;
    LAST_SCENE
        .with(|l| l.borrow().clone())
        .filter(|id| show.scenes.iter().any(|s| &s.id == id))
        .or_else(|| show.scenes.iter().find(|sc| show.live.iter().any(|s| s.scene == sc.id)).map(|s| s.id.clone()))
}

/// Passages à garder : ceux notés, et ceux qui jouent encore (jusqu'à la tête de lecture).
fn takes(now: f64) -> usize {
    let playing = LIVE.with(|l| {
        l.borrow().tracks.iter().filter(|t| matches!(t.playing, arklight_live_protocol::TrackPlay::Slot { .. }) && now > pass_start(&t.track, t.since) + 0.05).count()
    });
    GHOSTS.with(|g| g.borrow().len()) + playing
}

/// Met à jour le nombre de passages à garder (appelé quand la tête de lecture avance).
pub fn refresh_takes(app: &AppWindow) {
    let n = takes(app.get_playhead() as f64) as i32;
    if app.get_live_takes() != n {
        app.set_live_takes(n);
    }
}

/// « Garder le live » : chaque passage devient un bloc de la timeline (la plage est écrasée,
/// comme l'enregistrement du moteur) ; les cases qui jouent encore sont gardées jusqu'à la tête
/// de lecture.
pub fn live_keep(app: &AppWindow, link: &EngineLink) {
    let now = app.get_playhead() as f64;
    let mut passes: Vec<LivePass> = GHOSTS.with(|g| std::mem::take(&mut *g.borrow_mut()));
    LIVE.with(|l| {
        for t in &l.borrow().tracks {
            let a = pass_start(&t.track, t.since);
            if let arklight_live_protocol::TrackPlay::Slot { slot } = &t.playing
                && now > a
            {
                passes.push(LivePass { track: t.track.clone(), slot: slot.clone(), since: t.since, a, b: now });
            }
        }
    });
    cut_playing(now);
    if passes.is_empty() {
        app.set_live_takes(0);
        return;
    }
    edit(app, link, |show| {
        for p in &passes {
            let (Some(track), Some(slot)) = (show.tracks.iter().position(|t| t.id == p.track), show.live.iter().position(|s| s.id == p.slot)) else { continue };
            show.place_live_block(track, slot, p.since, p.a, p.b);
        }
    });
    app.set_live_takes(takes(app.get_playhead() as f64) as i32);
}

/// « Effacer » : les passages notés sont oubliés (la timeline n'est pas touchée).
pub fn live_forget(app: &AppWindow) {
    GHOSTS.with(|g| g.borrow_mut().clear());
    cut_playing(app.get_playhead() as f64);
    with_current(|show| {
        app.set_video_tracks(tracks(show, TrackKind::Video, app.get_playhead() as f64));
        app.set_light_tracks(tracks(show, TrackKind::Light, app.get_playhead() as f64));
    });
    app.set_live_takes(takes(app.get_playhead() as f64) as i32);
}

/// Modifie une case de la grille.
fn edit_slot(app: &AppWindow, link: &EngineLink, id: &str, change: impl FnOnce(&mut ClipContent, &Show)) {
    edit(app, link, |show| {
        let snapshot = show.clone();
        if let Some(s) = show.live.iter_mut().find(|s| s.id == id) {
            change(&mut s.content, &snapshot);
        }
    });
}

/// Édition de la grille : (quoi, identifiant, argument).
pub fn live_edit(app: &AppWindow, link: &EngineLink, what: &str, id: &str, arg: &str) {
    if what == "seq_play" {
        crate::sequencer::play(app, link, Some(id.to_string()).filter(|s| !s.is_empty()));
        return;
    }
    if what == "scene_pattern" {
        crate::sequencer::set_scene_pattern(app, link, id, arg);
        return;
    }
    // réglages FilmCraft d'une case vidéo (mêmes champs que l'inspecteur de la timeline)
    if let Some(field) = what.strip_prefix("clip:") {
        let field = field.to_string();
        edit_slot(app, link, id, |content, _| {
            if let ClipContent::Video(vc) = content {
                crate::inspector::apply_video_field(vc, &field, arg);
            }
        });
        return;
    }
    match what {
        "add_scene" => edit(app, link, |show| {
            new_scene(show);
        }),
        "rename_scene" => {
            let name = arg.trim().to_string();
            if !name.is_empty() {
                edit(app, link, |show| {
                    if let Some(s) = show.scenes.iter_mut().find(|s| s.id == id) {
                        s.name = name;
                    }
                });
            }
        }
        "delete_scene" => edit(app, link, |show| {
            show.scenes.retain(|s| s.id != id);
            show.live.retain(|s| s.scene != id);
        }),
        "delete_slot" => edit(app, link, |show| show.live.retain(|s| s.id != id)),
        "color" => {
            let Some(&rgb) = arg.parse::<usize>().ok().and_then(|i| CUE_COLORS.get(i)) else { return };
            edit_slot(app, link, id, |c, _| {
                if let ClipContent::Light(q) = c {
                    q.color = rgb;
                }
            });
        }
        "effect" => edit_slot(app, link, id, |c, show| {
            if let ClipContent::Light(q) = c {
                q.effect = match arg {
                    "beat_flash" => CueEffect::BeatFlash,
                    "pulse" => CueEffect::Pulse { every: show.beats_per_bar.max(1) as f64 },
                    "strobe" => CueEffect::Strobe { per_beat: 4.0 },
                    _ => CueEffect::Static,
                };
            }
        }),
        "fade" => edit_slot(app, link, id, |c, _| {
            let field = match c {
                ClipContent::Video(v) => &mut v.fade_in,
                ClipContent::Light(q) => &mut q.fade_in,
                _ => return,
            };
            let i = FADES.iter().position(|f| (*f - *field).abs() < 1e-9).map_or(1, |i| (i + 1) % FADES.len());
            *field = FADES[i];
        }),
        "next_media" => edit_slot(app, link, id, |c, show| {
            if let ClipContent::Video(v) = c {
                if let Some(i) = show.media.iter().position(|m| *m == v.media).map(|i| (i + 1) % show.media.len()).or((!show.media.is_empty()).then_some(0)) {
                    v.media = show.media[i].clone();
                }
            }
        }),
        "next_pattern" => edit_slot(app, link, id, |c, show| {
            if let ClipContent::Pattern(r) = c {
                if let Some(i) = show.patterns.iter().position(|p| p.id == r.pattern).map(|i| (i + 1) % show.patterns.len()) {
                    r.pattern = show.patterns[i].id.clone();
                }
            }
        }),
        _ => {}
    }
}

/// Crée une case : cue (couleur suivante de la palette), pattern (le premier) ou clip vidéo
/// (premier média du show, sinon un fichier choisi).
/// Média du chutier déposé dans une case de la grille : la case joue ce média (créée si libre).
/// Médias déposés sur une case Live : le premier dans la case, les suivants dans les cases des
/// scènes suivantes (comme dans Ableton) ; au-delà de la dernière scène, dans le chutier.
/// Case « + » (scène `""`) : chaque média reçoit une nouvelle scène.
pub fn live_drop(app: &AppWindow, link: &EngineLink, track: &str, scene: &str, paths: &[String]) {
    edit(app, link, |show| {
        let video = show.track(track).is_some_and(|t| t.kind == TrackKind::Video);
        let first = if scene.is_empty() { show.scenes.len() } else { show.scenes.iter().position(|s| s.id == scene).unwrap_or(0) };
        for (i, path) in paths.iter().enumerate() {
            if !show.media.contains(path) {
                show.media.push(path.clone());
            }
            // case « + » : une scène neuve par média ; sinon les médias en trop restent au chutier
            if video && scene.is_empty() && first + i >= show.scenes.len() {
                new_scene(show);
            }
            let Some(scene) = show.scenes.get(first + i).map(|s| s.id.clone()) else { continue };
            drop_in_slot(show, track, &scene, path);
        }
    });
}

/// Case du Live glissée sur une autre case (piste `track`, scène `scene` ; `""` : la case « + »,
/// une scène neuve) : déplacée, ou copiée (`copy`, Ctrl au lâcher). Sur une case occupée, un
/// déplacement échange les deux cases, une copie remplace le contenu. Seulement entre pistes de
/// même famille (vidéo vers vidéo, lumière vers lumière). Annulable comme toute modification.
pub fn live_move_slot(app: &AppWindow, link: &EngineLink, slot: &str, track: &str, scene: &str, copy: bool) {
    let Some(show) = current() else { return };
    let Some(src) = show.live.iter().find(|s| s.id == slot) else { return };
    let kind = |t: &str| show.track(t).map(|t| t.kind);
    if kind(&src.track) != kind(track) || kind(track).is_none() {
        app.set_engine_error(crate::lang::tr("Case : glissez-la sur une piste de même famille (vidéo vers vidéo, lumière vers lumière).", "Slot: drag it onto a track of the same kind (video to video, light to light).").into());
        return;
    }
    if src.track == track && src.scene == scene {
        return;
    }
    edit(app, link, |show| move_slot(show, slot, track, scene, copy));
}

/// Déplace (ou copie) la case `slot` vers la piste `track` et la scène `scene` (`""` : une scène
/// neuve) ; voir `live_move_slot`.
fn move_slot(show: &mut Show, slot: &str, track: &str, scene: &str, copy: bool) {
    {
        let scene = if scene.is_empty() { new_scene(show) } else { scene.to_string() };
        let Some(i) = show.live.iter().position(|s| s.id == slot) else { return };
        let (from_track, from_scene) = (show.live[i].track.clone(), show.live[i].scene.clone());
        let target = show.live.iter().position(|s| s.track == track && s.scene == scene);
        if copy {
            let mut dup = show.live[i].clone();
            dup.id = show.fresh_id("g");
            dup.track = track.to_string();
            dup.scene = scene.clone();
            match target {
                Some(j) => show.live[j].content = dup.content,
                None => show.live.push(dup),
            }
        } else {
            // la case garde son identifiant (MIDI appris, case en cours suivent)
            if let Some(j) = target {
                show.live[j].track = from_track;
                show.live[j].scene = from_scene;
            }
            show.live[i].track = track.to_string();
            show.live[i].scene = scene;
        }
    }
}

/// Ajoute une scène « Scène N » au bout de la grille ; renvoie son identifiant.
fn new_scene(show: &mut Show) -> String {
    let id = show.fresh_id("s");
    let name = format!("Scène {}", show.scenes.len() + 1);
    show.scenes.push(arklight_live_protocol::show::Scene { id: id.clone(), name, pattern: None });
    id
}

/// Effet glissé depuis le panneau Effets sur une case du Live : ajouté à son clip vidéo (4 au plus
/// sont rendus, comme sur la timeline).
pub fn live_drop_effect(app: &AppWindow, link: &EngineLink, track: &str, scene: &str, kind: &str) {
    let slot = current().and_then(|s| s.live.iter().find(|l| l.track == track && l.scene == scene && matches!(l.content, ClipContent::Video(_))).map(|l| l.id.clone()));
    let Some(slot) = slot else {
        app.set_engine_error(crate::lang::tr("Effet : lâchez-le sur une case vidéo qui contient un clip.", "Effect: drop it on a video slot that holds a clip.").into());
        return;
    };
    live_edit(app, link, "clip:add_effect", &slot, kind);
}

/// Projecteur déposé sur une case lumière du Live : il rejoint sa cue (créée si la case est libre).
pub fn live_drop_fixture(app: &AppWindow, link: &EngineLink, track: &str, scene: &str, fixture: &str) {
    edit(app, link, |show| {
        if !show.track(track).is_some_and(|t| t.kind == TrackKind::Light) {
            return;
        }
        // case « + » : nouvelle scène
        let scene = if scene.is_empty() { new_scene(show) } else { scene.to_string() };
        let scene = scene.as_str();
        let n = show.live.len();
        match show.live.iter_mut().find(|s| s.track == track && s.scene == scene) {
            Some(slot) => match &mut slot.content {
                ClipContent::Light(q) => {
                    if !q.fixtures.iter().any(|f| f == fixture) {
                        q.fixtures.push(fixture.to_string());
                    }
                }
                other => {
                    *other = ClipContent::Light(LightCue { name: format!("Cue {}", n + 1), fixtures: vec![fixture.to_string()], color: CUE_COLORS[(n + 1) % CUE_COLORS.len()], intensity: 1.0, effect: CueEffect::Static, fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: Default::default(), channels: Vec::new(), groups: Vec::new() });
                }
            },
            None => {
                let id = show.fresh_id("g");
                let cue = LightCue { name: format!("Cue {}", n + 1), fixtures: vec![fixture.to_string()], color: CUE_COLORS[(n + 1) % CUE_COLORS.len()], intensity: 1.0, effect: CueEffect::Static, fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: Default::default(), channels: Vec::new(), groups: Vec::new() };
                show.live.push(arklight_live_protocol::show::LiveSlot { id, track: track.to_string(), scene: scene.to_string(), content: ClipContent::Light(cue) });
            }
        }
    });
}

fn drop_in_slot(show: &mut Show, track: &str, scene: &str, path: &str) {
    let path = path.to_string();
    {
        if !show.track(track).is_some_and(|t| t.kind == TrackKind::Video) {
            return;
        }
        let video = VideoClip { media: path.clone(), media_bpm: 120.0, offset: 0.0, opacity: 1.0, fade_in: 0.0, fade_out: 0.0, title: None, effects: Vec::new(), ..Default::default() };
        match show.live.iter_mut().find(|s| s.track == track && s.scene == scene) {
            Some(slot) => {
                if let ClipContent::Video(v) = &mut slot.content {
                    v.media = path.clone();
                } else {
                    slot.content = ClipContent::Video(video);
                }
            }
            None => {
                let id = show.fresh_id("g");
                show.live.push(arklight_live_protocol::show::LiveSlot { id, track: track.to_string(), scene: scene.to_string(), content: ClipContent::Video(video) });
            }
        }
    }
}

pub fn live_new_slot(app: &AppWindow, link: &EngineLink, track: &str, scene: &str, kind: &str) -> Result<(), String> {
    let media = CURRENT.with(|c| c.borrow().as_ref().and_then(|s| s.media.first().cloned()));
    let content = match kind {
        "cue" => {
            let n = CURRENT.with(|c| c.borrow().as_ref().map(|s| s.live.len()).unwrap_or(0));
            let color = CUE_COLORS[(n + 1) % CUE_COLORS.len()];
            ClipContent::Light(LightCue { name: format!("Cue {}", n + 1), fixtures: Vec::new(), color, intensity: 1.0, effect: CueEffect::Static, fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: Default::default(), channels: Vec::new(), groups: Vec::new() })
        }
        "pattern" => {
            let Some(p) = CURRENT.with(|c| c.borrow().as_ref().and_then(|s| s.patterns.first().map(|p| p.id.clone()))) else { return Err("aucun pattern (page Séquenceur)".into()) };
            ClipContent::Pattern(PatternRef { pattern: p })
        }
        "video" => {
            let media = match media {
                Some(m) => m,
                None => match rfd::FileDialog::new().add_filter("Vidéos et images", &crate::os_drop::media_extensions()).set_title("Clip vidéo de la case").pick_file() {
                    Some(f) => f.to_string_lossy().into_owned(),
                    None => return Ok(()),
                },
            };
            ClipContent::Video(VideoClip { media, media_bpm: 120.0, offset: 0.0, opacity: 1.0, fade_in: 0.0, fade_out: 0.0, title: None, effects: Vec::new(), ..Default::default() })
        }
        _ => return Ok(()),
    };
    let (track, scene) = (track.to_string(), scene.to_string());
    edit(app, link, |show| {
        if show.slot_at(&track, &scene).is_none() {
            let id = show.fresh_id("g");
            show.live.push(arklight_live_protocol::show::LiveSlot { id, track, scene, content });
        }
    });
    Ok(())
}

/// Nouvelle piste : vidéo en haut des pistes vidéo (comme dans Resolve), lumière après la dernière.
pub fn add_track(app: &AppWindow, link: &EngineLink, kind: TrackKind) {
    add_track_named(app, link, kind, None);
}

/// Nouvelle piste ; `name` : son nom (sinon « Vidéo 3 », « Lumière 2 »…).
pub fn add_track_named(app: &AppWindow, link: &EngineLink, kind: TrackKind, name: Option<&str>) {
    let mut videos = 0;
    with_current(|show| videos = show.tracks.iter().filter(|t| t.kind == TrackKind::Video).count());
    if kind == TrackKind::Video && videos >= arklight_live_protocol::MAX_VIDEO_TRACKS {
        app.set_engine_error(crate::lang::tr("16 pistes vidéo au plus : le moteur compose 16 couches.", "16 video tracks at most: the engine composes 16 layers.").into());
        return;
    }
    edit(app, link, |show| {
        let (prefix, label) = match kind {
            TrackKind::Video => ("V", "Vidéo"),
            TrackKind::Light => ("L", "Lumière"),
            TrackKind::Audio => ("A", "Audio"),
        };
        let n = (1..).find(|n| !show.tracks.iter().any(|t| t.id == format!("{prefix}{n}"))).unwrap_or(1);
        let track = arklight_live_protocol::show::Track { id: format!("{prefix}{n}"), kind, name: name.map(str::to_string).unwrap_or_else(|| format!("{label} {n}")), mute: false, solo: false, lock: false, deck: None, clips: Vec::new() };
        let at = match kind {
            TrackKind::Video => show.tracks.iter().position(|t| t.kind == TrackKind::Video).unwrap_or(0),
            _ => show.tracks.iter().rposition(|t| t.kind == kind).map(|i| i + 1).unwrap_or(show.tracks.len()),
        };
        show.tracks.insert(at, track);
    });
}

/// Supprime une piste, ses clips et ses cases de la grille live.
pub fn delete_track(app: &AppWindow, link: &EngineLink, id: &str) {
    edit(app, link, |show| {
        show.tracks.retain(|t| t.id != id);
        show.live.retain(|s| s.track != id);
        for p in &mut show.patterns {
            p.lanes.retain(|l| l.track != id);
        }
        show.renumber_tracks();
    });
}

/// Renommer (fenêtre de saisie) : piste, ligne du séquenceur, scène, pattern.
pub fn rename(app: &AppWindow, link: &EngineLink, kind: &str, arg: &str, name: &str) {
    let name = name.to_string();
    // nouveau morceau de la setlist (même plateau)
    if kind == "new_song" {
        crate::setlist::new_song(app, link, &name);
        return;
    }
    // nouveau profil de projecteur : un gradateur pour commencer, choisi dans l'éditeur
    if kind == "new_profile" {
        let mut new_id = String::new();
        edit(app, link, |show| {
            new_id = crate::lighting_view::fresh_profile_id(show);
            show.fixture_types.push(arklight_live_protocol::lighting::FixtureDef {
                id: new_id.clone(),
                name,
                channels: vec![arklight_live_protocol::lighting::Channel { kind: arklight_live_protocol::lighting::ChannelKind::Dimmer, value: 0 }],
                pixel_channels: Vec::new(),
                cols: 1,
                rows: 1,
                pan_degrees: 540.0,
                tilt_degrees: 270.0,
            });
        });
        app.set_light_profile_sel(new_id.into());
        with_current(|show| crate::lighting_view::refresh(app, show));
        return;
    }
    // nouvelle macro : créée vide, ouverte pour ajouter ses pas
    if kind == "new_macro" {
        let mut new_id = String::new();
        edit(app, link, |show| {
            new_id = show.fresh_id("macro");
            show.macros.push(arklight_live_protocol::show::Macro { id: new_id.clone(), name, steps: Vec::new() });
        });
        app.set_console_macro_editing(new_id.into());
        with_current(|show| console_macros(app, show));
        return;
    }
    edit(app, link, |show| match kind {
        "profile" => {
            if let Some(t) = show.fixture_types.iter_mut().find(|t| t.id == arg) {
                t.name = name;
            }
        }
        "macro" => {
            if let Some(m) = show.macros.iter_mut().find(|m| m.id == arg) {
                m.name = name;
            }
        }
        // palette : la couleur de la cue (« piste<tab>clip ») enregistrée sous ce nom
        "new_palette" => {
            let (track, clip) = arg.split_once('\t').unwrap_or((arg, ""));
            let found = show.track(track).and_then(|t| t.clips.iter().find(|c| c.id == clip)).and_then(|c| match &c.content {
                ClipContent::Light(q) => Some((q.color, q.tone)),
                _ => None,
            });
            if let Some((color, tone)) = found {
                let id = show.fresh_id("pal");
                show.palettes.push(arklight_live_protocol::show::Palette { id, name, color, tone });
            }
        }
        // groupe : créé avec le projecteur choisi (page Lumière)
        "new_group" => {
            let id = show.fresh_id("grp");
            let fixtures = if arg.is_empty() { Vec::new() } else { vec![arg.to_string()] };
            show.groups.push(arklight_live_protocol::show::FixtureGroup { id, name, fixtures });
        }
        "group" => {
            if let Some(g) = show.groups.iter_mut().find(|g| g.id == arg) {
                g.name = name;
            }
        }
        // palette de position des lyres : « pan,tilt » enregistré sous ce nom
        "new_position" => {
            let v: Vec<f64> = arg.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).filter(|x| x.is_finite()).collect();
            if v.len() == 2 {
                let id = show.fresh_id("pos");
                show.positions.push(arklight_live_protocol::show::PositionPalette { id, name, pan: v[0].clamp(0.0, 1.0), tilt: v[1].clamp(0.0, 1.0) });
            }
        }
        // patch en série : « nombre écart » copies du projecteur choisi, à la suite
        "series" => crate::lighting_view::patch_series(show, arg, &name),
        "track" => {
            if let Some(t) = show.track_mut(arg) {
                t.name = name;
            }
        }
        "scene" => {
            if let Some(s) = show.scenes.iter_mut().find(|s| s.id == arg) {
                s.name = name;
            }
        }
        "pattern" => {
            if let Some(p) = show.patterns.iter_mut().find(|p| p.id == arg) {
                p.name = name;
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod cue_label_tests {
    use super::*;

    fn show_with(names: &[&str]) -> Show {
        let demo = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../shows/demo-morceau.json")).expect("démo");
        let mut show: Show = serde_json::from_str(&demo).expect("show de démo");
        show.fixtures.clear();
        for (i, n) in names.iter().enumerate() {
            show.fixtures.push(serde_json::from_value(serde_json::json!({"id": format!("f{i}"), "name": n, "fixture": "astera.ax9", "mode": "", "address": 1})).unwrap());
        }
        show
    }

    fn cue(name: &str, fixtures: &[&str]) -> LightCue {
        LightCue { name: name.into(), fixtures: fixtures.iter().map(|f| f.to_string()).collect(), color: [1.0; 3], intensity: 1.0, effect: CueEffect::Static, fade_in: 0.0, fade_out: 0.0, fx: Default::default(), tone: Default::default(), channels: Vec::new(), groups: Vec::new() }
    }

    #[test]
    fn cues_are_named_after_their_fixtures() {
        let show = show_with(&["Face", "Contre", "Douche", "Latéral"]);
        assert_eq!(cue_label(&show, &cue("Cue 3", &[])), "Tous les projecteurs");
        assert_eq!(cue_label(&show, &cue("Cue 3", &["f0"])), "Face");
        assert_eq!(cue_label(&show, &cue("", &["f0", "f1"])), "Face + Contre");
        assert_eq!(cue_label(&show, &cue("Cue 12", &["f0", "f1", "f2", "f3"])), "Face + 3 autres");
        assert_eq!(cue_label(&show, &cue("Intro bleue", &["f0"])), "Face · Intro bleue");
    }
}

#[cfg(test)]
mod live_pass_tests {
    use super::*;
    use arklight_live_protocol::{LiveTrack, TrackPlay};

    fn t(track: &str, slot: Option<&str>, since: f64, next: Option<&str>) -> LiveTrack {
        LiveTrack {
            level: 1.0,
            track: track.into(),
            playing: slot.map(|s| TrackPlay::Slot { slot: s.into() }).unwrap_or(TrackPlay::Timeline),
            since,
            next: next.map(|s| TrackPlay::Slot { slot: s.into() }),
            next_at: 0.0,
        }
    }

    #[test]
    fn a_finished_pass_is_noted() {
        GHOSTS.with(|g| g.borrow_mut().clear());
        let timeline = vec![t("V1", None, 0.0, None)];
        let drop = vec![t("V1", Some("g9"), 29.0, None)];
        let queued = vec![t("V1", Some("g9"), 29.0, Some("g5"))];
        let montee = vec![t("V1", Some("g5"), 37.0, None)];
        note_passes(&timeline, &drop, 29.0);
        note_passes(&drop, &queued, 35.0);
        assert_eq!(GHOSTS.with(|g| g.borrow().len()), 0, "rien tant que la case joue");
        note_passes(&queued, &montee, 37.2);
        let g = GHOSTS.with(|g| g.borrow().clone());
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].slot.as_str(), g[0].a, g[0].b), ("g9", 29.0, 37.0));
    }

    #[test]
    fn keep_and_forget_cut_the_playing_cell() {
        // « Garder le live » ou « Effacer » à 33 : la case qui joue depuis 29 ne compte plus que
        // ce qu'elle joue après 33 (retour du 11/12 : les boutons semblaient ne rien faire)
        GHOSTS.with(|g| g.borrow_mut().clear());
        let drop = vec![t("V1", Some("g9"), 29.0, None)];
        let montee = vec![t("V1", Some("g5"), 37.0, None)];
        LIVE.with(|l| l.borrow_mut().tracks = drop.clone());
        assert_eq!(takes(31.0), 1);
        cut_playing(33.0);
        assert_eq!(takes(33.0), 0, "rien de neuf juste après la coupure");
        assert_eq!(pass_start("V1", 29.0), 33.0);
        note_passes(&drop, &montee, 37.2);
        let g = GHOSTS.with(|g| g.borrow().clone());
        assert_eq!((g[0].a, g[0].b), (33.0, 37.0));
        CUTS.with(|c| c.borrow_mut().clear());
        LIVE.with(|l| l.borrow_mut().tracks.clear());
        GHOSTS.with(|g| g.borrow_mut().clear());
    }
}

#[cfg(test)]
mod move_slot_tests {
    use super::*;

    fn demo() -> Show {
        let demo = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../shows/demo-morceau.json")).expect("démo");
        serde_json::from_str(&demo).expect("show de démo")
    }

    fn at(show: &Show, track: &str, scene: &str) -> Option<String> {
        show.live.iter().find(|s| s.track == track && s.scene == scene).map(|s| s.id.clone())
    }

    /// Demande du 14/12 : une case du Live glissée vers une autre scène ou un autre emplacement.
    #[test]
    fn slots_move_swap_and_copy() {
        let mut show = demo();
        let scenes: Vec<String> = show.scenes.iter().map(|s| s.id.clone()).collect();
        let (intro, montee, drop) = (&scenes[0], &scenes[1], &scenes[2]);
        let a = at(&show, "V1", intro).expect("case V1 · Intro");
        assert!(at(&show, "V1", montee).is_none(), "V1 · Montée est libre dans la démo");
        // déplacement vers une case libre : même identifiant, l'ancienne place se libère
        move_slot(&mut show, &a, "V1", montee, false);
        assert_eq!(at(&show, "V1", montee).as_deref(), Some(a.as_str()));
        assert!(at(&show, "V1", intro).is_none());
        // vers une autre piste vidéo
        move_slot(&mut show, &a, "V3", montee, false);
        assert_eq!(at(&show, "V3", montee).as_deref(), Some(a.as_str()));
        // vers une case occupée : les deux cases s'échangent
        let b = at(&show, "V1", drop).expect("case V1 · Drop");
        move_slot(&mut show, &a, "V1", drop, false);
        assert_eq!(at(&show, "V1", drop).as_deref(), Some(a.as_str()));
        assert_eq!(at(&show, "V3", montee).as_deref(), Some(b.as_str()));
        // copie : l'original reste, la copie a son propre identifiant
        let before = show.live.len();
        move_slot(&mut show, &a, "V4", intro, true);
        let c = at(&show, "V4", intro).expect("copie");
        assert_ne!(c, a);
        assert_eq!(show.live.len(), before + 1);
        assert_eq!(at(&show, "V1", drop).as_deref(), Some(a.as_str()));
        // sur la case « + » : une scène neuve
        let n = show.scenes.len();
        move_slot(&mut show, &a, "V1", "", false);
        assert_eq!(show.scenes.len(), n + 1);
        assert_eq!(at(&show, "V1", &show.scenes[n].id).as_deref(), Some(a.as_str()));
    }
}
