//! Commandes de l'interface : ce que lancent le menu, les raccourcis clavier et les clics droits
//! (une même action, quel que soit le chemin). Chaque commande porte l'identifiant d'une action
//! de `shortcuts::ACTIONS` (« edit.undo », « play.toggle », « page.live »…).

use crate::AppWindow;
use crate::engine_link::EngineLink;
use crate::settings::Settings;
use crate::show_view;
use slint::ComponentHandle;
use arklight_live_protocol::Action;
use arklight_live_protocol::show::{Clip, Marker};
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    /// presse-papiers des clips (Copier / Couper, puis Coller)
    static CLIPBOARD: RefCell<Option<(arklight_live_protocol::show::TrackKind, Clip)>> = const { RefCell::new(None) };
}

/// Ce dont les commandes ont besoin.
#[derive(Clone)]
pub struct Ctx {
    pub link: EngineLink,
    pub settings: Rc<RefCell<Settings>>,
}

/// Lance une commande ; `false` si elle n'existe pas ou ne s'applique pas ici.
pub fn run(app: &AppWindow, ctx: &Ctx, id: &str) -> bool {
    let link = &ctx.link;
    let page = app.get_current_page().to_string();
    let error = |e: String| app.set_engine_error(e.into());
    // plan 2D du simulateur : Échap, Suppr, Entrée (fin d'un polygone) pour l'éditeur d'ARKLIGHT
    if page == "simulator" && crate::simulator::plan_on() {
        let key = match id {
            "edit.deselect" => "escape",
            "edit.delete" => "delete",
            "play.start" if crate::plan2d::busy() => "enter",
            _ => "",
        };
        if !key.is_empty() && crate::plan2d::key(app, link, key) {
            return true;
        }
    }
    // mapping : Entrée ou Échap termine le tracé d'un masque
    if page == "mapping" && crate::mapping_view::adding() && matches!(id, "play.start" | "edit.deselect") {
        crate::mapping_view::edit(app, link, "finish_mask", "");
        return true;
    }
    match id {
        // ── Fichier
        "file.new" => crate::ask_name(app, "new_project", "", &slint::SharedString::from("Nom du nouveau projet"), "Nouveau projet"),
        "file.open" => {
            if confirm_discard(app, ctx) {
                match show_view::open(app, link) {
                    Ok(Some(path)) => {
                        crate::projects::add_recent(ctx, &path);
                        app.set_current_page("timeline".into());
                    }
                    Ok(None) => {}
                    Err(e) => error(e),
                }
            }
        }
        "file.save" | "file.save_as" => match show_view::save(id == "file.save_as") {
            Ok(Some(path)) => {
                crate::projects::saved(app, ctx, &path);
                crate::setlist::refresh(app);
            }
            Ok(None) => {}
            Err(e) => error(e),
        },
        "file.import" => show_view::media_import(app, link),
        "file.example.night" => crate::projects::open_example(app, ctx, "exemple-tournage-de-nuit.json"),
        "file.example.clip" => crate::projects::open_example(app, ctx, "exemple-clip.json"),
        "help.news" => crate::news::open(app),
        // ── Setlist (morceaux du projet)
        "setlist.prev" | "setlist.next" | "setlist.new" | "setlist.up" | "setlist.remove" | "setlist.rig_all" => crate::setlist::action(app, link, &id["setlist.".len()..]),
        // fenêtre « Quitter » dessinée par l'interface (enregistrer, don, mise à jour)
        "file.quit" => ask_quit(app),
        "help.install_update" => {
            if confirm_discard(app, ctx) {
                crate::updates::install(app.as_weak(), app.get_playing());
            }
        }
        // ── Édition
        "edit.undo" | "edit.redo" => {
            show_view::undo(app, link, id == "edit.redo");
        }
        "edit.delete" => return delete(app, link, &page),
        // simulateur (vue 3D) : presse-papiers de la scène, comme ARKLIGHT
        "edit.copy" | "edit.cut" | "edit.paste" | "edit.duplicate" if page == "simulator" && !crate::simulator::plan_on() => {
            if id == "edit.duplicate" {
                crate::sim_panels::row_action(app, link, "duplicate", "");
                return true;
            }
            return crate::sim_panels::clipboard(app, link, &id["edit.".len()..]);
        }
        "edit.copy" | "edit.cut" => {
            let (track, clip) = (app.get_selected_track().to_string(), app.get_selected_clip().to_string());
            if page != "timeline" || clip.is_empty() {
                return false;
            }
            let found = show_view::current().and_then(|s| s.track(&track).and_then(|t| t.clips.iter().find(|c| c.id == clip).map(|c| (t.kind, c.clone()))));
            CLIPBOARD.with(|c| *c.borrow_mut() = found);
            if id == "edit.cut" {
                show_view::delete_clip(app, link, &track, &clip);
                app.set_selected_clip("".into());
            }
        }
        "edit.paste" => {
            let Some((kind, clip)) = CLIPBOARD.with(|c| c.borrow().clone()) else { return false };
            let at = app.get_playhead().max(0.0).round() as f64;
            let track = app.get_selected_track().to_string();
            show_view::paste_clip(app, link, &track, kind, clip, at);
        }
        "edit.duplicate" => {
            let (track, clip) = (app.get_selected_track().to_string(), app.get_selected_clip().to_string());
            if page != "timeline" || clip.is_empty() {
                return false;
            }
            show_view::duplicate_clip(app, link, &track, &clip);
        }
        "keyframe.toggle" | "keyframe.prev" | "keyframe.next" => {
            if page != "timeline" {
                return false;
            }
            crate::keyframes::command(app, link, &id["keyframe.".len()..]);
        }
        "edit.split" | "edit.split_left" | "edit.split_right" => {
            if page != "timeline" {
                return false;
            }
            let keep = match id {
                "edit.split_left" => show_view::Keep::Right,
                "edit.split_right" => show_view::Keep::Left,
                _ => show_view::Keep::Both,
            };
            let at = app.get_playhead().max(0.0).round() as f64;
            show_view::split_at(app, link, &app.get_selected_track(), &app.get_selected_clip(), at, keep);
        }
        "edit.deselect" => {
            if app.get_sim_full() {
                crate::simulator::set_full(app, false);
            }
            if crate::simulator::looking() {
                crate::simulator::stop_look(app, true);
            }
            app.set_selected_clip("".into());
            app.set_live_sel_track("".into());
            app.set_live_sel_scene("".into());
            app.set_selected_media(-1);
        }
        "edit.shortcuts" => {
            crate::shortcut_page::refresh(app, &ctx.settings.borrow());
            app.set_current_page("shortcuts".into());
        }
        // ── Lecture
        "play.toggle" => link.action(Action::TogglePlay),
        "play.stop" => link.action(Action::Stop),
        "play.back" | "play.forward" | "play.step_back" | "play.step_forward" | "play.jump_back" | "play.jump_forward" => {
            let bar = app.get_beats_per_bar().max(1) as f64;
            let delta = match id {
                "play.back" => -bar,
                "play.forward" => bar,
                "play.step_back" => -1.0,
                "play.step_forward" => 1.0,
                "play.jump_back" => -4.0 * bar,
                _ => 4.0 * bar,
            };
            let beat = (app.get_playhead() as f64 + delta).max(0.0);
            // calé sur la grille (temps ou mesure) pour retomber juste
            let grid = if delta.abs() >= bar { bar } else { 1.0 };
            let beat = if delta > 0.0 { (beat / grid).floor() * grid } else { (beat / grid).ceil() * grid };
            link.action(Action::Seek { beat });
        }
        "play.start" => link.action(Action::Seek { beat: 0.0 }),
        "play.end" => link.action(Action::Seek { beat: show_view::current().map(|s| show_length(&s)).unwrap_or(0.0) }),
        "play.prev_marker" | "play.next_marker" => {
            let now = app.get_playhead() as f64;
            let Some(show) = show_view::current() else { return false };
            let target = if id == "play.next_marker" {
                show.markers.iter().map(|m| m.beat).filter(|b| *b > now + 0.01).fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.min(b))))
            } else {
                show.markers.iter().map(|m| m.beat).filter(|b| *b < now - 0.5).fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.max(b))))
            };
            match target {
                Some(beat) => link.action(Action::Seek { beat }),
                None => return false,
            }
        }
        "play.tap" => link.action(Action::Tap),
        "play.resync" => link.action(Action::Resync),
        "play.blackout" => link.action(Action::SetBlackout { on: !app.get_blackout() }),
        "marker.add" => {
            let beat = app.get_playhead().max(0.0).round() as f64;
            show_view::edit_pub(app, link, |show| {
                if !show.markers.iter().any(|m| (m.beat - beat).abs() < 0.01) {
                    let name = format!("Marqueur {}", show.markers.len() + 1);
                    show.markers.push(Marker { beat, name });
                    show.markers.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                }
            });
        }
        // ── Affichage
        "view.zoom_in" => app.set_tl_zoom((app.get_tl_zoom() * 1.25).clamp(1.5, 400.0)),
        "view.zoom_out" => app.set_tl_zoom((app.get_tl_zoom() / 1.25).clamp(1.5, 400.0)),
        "view.zoom_fit" => {
            let beats = show_view::current().map(|s| show_length(&s)).unwrap_or(64.0).max(8.0);
            app.set_tl_fit_beats(beats as f32);
            app.set_tl_fit_request(app.get_tl_fit_request() + 1);
        }
        "view.left_panel" => app.set_left_panel(!app.get_left_panel()),
        "view.inspector" => app.set_inspector_open(!app.get_inspector_open()),
        "view.monitors" => app.set_monitors_open(!app.get_monitors_open()),
        // voir par la caméra de la scène (simulateur ; ARKLIGHT : C)
        "view.camera" => {
            if app.get_current_page() == "simulator" && !crate::simulator::look(app, None) {
                app.set_engine_error(crate::lang::tr("Ajoute d'abord une caméra : bibliothèque › Décor", "Add a camera first: library › Set").into());
            }
        }
        // plein écran : la vue du simulateur (ARKLIGHT : F11)
        "view.fullscreen" => {
            if app.get_current_page() != "simulator" {
                app.set_current_page("simulator".into());
            }
            crate::simulator::set_full(app, !app.get_sim_full());
        }
        "view.follow" => app.set_tl_follow(!app.get_tl_follow()),
        // jeu live : écrire dans la timeline ce qui a été joué sur la grille, ou l'oublier
        "live.keep" => show_view::live_keep(app, link),
        "live.forget" => show_view::live_forget(app),
        "view.masters" => app.set_masters_open(!app.get_masters_open()),
        "view.console" => app.set_console_open(!app.get_console_open()),
        "view.assistant" => app.set_assistant_open(!app.get_assistant_open()),
        // boutons Médias / Effets : ouvrent le panneau sur cet onglet, ou le ferment s'il y est déjà
        "view.media" | "view.effects" => {
            let tab = if id == "view.media" { "media" } else { "effects" };
            let on_tab = app.get_current_page() == "live" || app.get_left_tab() == tab;
            if app.get_left_panel() && on_tab {
                app.set_left_panel(false);
            } else {
                app.set_left_tab(tab.into());
                app.set_left_panel(true);
            }
        }
        "view.video_output" => {
            let on = !app.get_video_output_on();
            app.set_video_output_on(on);
            link.action(Action::SetVideoOutput { on });
            let mut s = ctx.settings.borrow_mut();
            s.video_output = on;
            s.save();
        }
        // ── Pages
        p if p.starts_with("page.") => {
            let name = match &p[5..] {
                "projects" => "projects",
                "media" => "media",
                "timeline" => "timeline",
                "live" => "live",
                "sequencer" => "sequencer",
                "light" => "light",
                "mapping" => "mapping",
                "simulator" => "simulator",
                "outputs" => "settings",
                "settings" => "settings",
                _ => return false,
            };
            if name == "projects" {
                crate::projects::refresh(app, ctx);
            }
            if name == "media" {
                crate::media_view::refresh(app);
            }
            app.set_current_page(name.into());
        }
        _ => return false,
    }
    true
}

/// Fin du show : fin du dernier clip (hors blocs sans fin) ou dernier marqueur.
pub fn show_length(show: &arklight_live_protocol::show::Show) -> f64 {
    let clips = show.tracks.iter().flat_map(|t| t.clips.iter()).map(|c| c.start + c.length).filter(|e| *e < 1.0e6).fold(0.0, f64::max);
    let markers = show.markers.iter().map(|m| m.beat).fold(0.0, f64::max);
    clips.max(markers)
}

/// Supprimer : ce qui est choisi dans la page en cours.
fn delete(app: &AppWindow, link: &EngineLink, page: &str) -> bool {
    match page {
        "timeline" => {
            let (track, clip) = (app.get_selected_track().to_string(), app.get_selected_clip().to_string());
            if clip.is_empty() {
                return false;
            }
            show_view::delete_clip(app, link, &track, &clip);
            app.set_selected_clip("".into());
        }
        "live" => {
            let sel = app.get_live_selected();
            if sel.exists {
                show_view::live_edit(app, link, "delete_slot", &sel.slot, "");
            } else if app.get_live_sel_track().is_empty() && !app.get_live_sel_scene().is_empty() {
                show_view::live_edit(app, link, "delete_scene", &app.get_live_sel_scene(), "");
                app.set_live_sel_scene("".into());
            } else {
                return false;
            }
        }
        "media" => {
            // tous les médias choisis (Ctrl, Maj, lasso), sinon le média courant
            let mut paths = crate::bin_select::selected();
            if paths.is_empty() {
                let i = app.get_selected_media();
                paths.extend(show_view::current().and_then(|s| usize::try_from(i).ok().and_then(|i| s.media.get(i).cloned())));
            }
            if paths.is_empty() {
                return false;
            }
            for path in &paths {
                show_view::media_remove(app, link, path);
            }
            crate::bin_select::click(app, -1, false, false);
        }
        // surfaces et masques choisis dans la liste (un ou plusieurs)
        "mapping" => {
            if app.get_map_shape_count() == 0 {
                return false;
            }
            crate::mapping_view::edit(app, link, "delete", "");
        }
        _ => return false,
    }
    true
}

/// Show modifié et pas enregistré : propose de l'enregistrer. `false` : l'utilisateur annule.
/// Ouvre la fenêtre « Voulez-vous vraiment quitter ARKLIGHT ? » (menu Fichier › Quitter, Alt+F4,
/// croix de la fenêtre).
pub fn ask_quit(app: &AppWindow) {
    let name = show_view::current_path()
        .and_then(|p| p.file_stem().map(|n| n.to_string_lossy().into_owned()))
        .or_else(|| show_view::current().map(|s| s.name))
        .unwrap_or_default();
    app.set_quit_name(name.into());
    app.set_quit_dirty(show_view::is_dirty());
    app.set_quit_open(true);
}

/// Réponse de la fenêtre « Quitter » : 0 annuler, 1 enregistrer et quitter, 2 quitter sans
/// enregistrer (ou quitter, show enregistré), 3 installer la mise à jour en quittant.
pub fn quit_answer(app: &AppWindow, ctx: &Ctx, answer: i32) {
    app.set_quit_open(false);
    let save_first = answer == 1 || (answer == 3 && show_view::is_dirty());
    if save_first {
        match show_view::save(false) {
            Ok(Some(path)) => crate::projects::saved(app, ctx, &path),
            // enregistrement abandonné : on reste
            Ok(None) => return,
            Err(e) => {
                app.set_engine_error(e.into());
                return;
            }
        }
    }
    match answer {
        1 | 2 => {
            crate::autosave::discard();
            let _ = slint::quit_event_loop();
        }
        3 => {
            crate::autosave::discard();
            // l'installeur ferme le programme lui-même une fois téléchargé
            crate::updates::install(app.as_weak(), app.get_playing());
        }
        _ => {}
    }
}

pub fn confirm_discard(app: &AppWindow, ctx: &Ctx) -> bool {
    if !show_view::is_dirty() {
        return true;
    }
    let answer = rfd::MessageDialog::new()
        .set_title("ARKLIGHT")
        .set_description("Le show a été modifié. L'enregistrer avant de continuer ?")
        .set_buttons(rfd::MessageButtons::YesNoCancel)
        .set_level(rfd::MessageLevel::Warning)
        .show();
    match answer {
        rfd::MessageDialogResult::Yes => match show_view::save(false) {
            Ok(Some(path)) => {
                crate::projects::saved(app, ctx, &path);
                crate::autosave::discard();
                true
            }
            Ok(None) => false,
            Err(e) => {
                app.set_engine_error(e.into());
                false
            }
        },
        rfd::MessageDialogResult::No => true,
        _ => false,
    }
}
