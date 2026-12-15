//! ARKLIGHT LIVE — interface (Slint).
//!
//! Fenêtre de départ : barre du haut (transport, BPM, position), timeline avec pistes séparées
//! vidéo / lumière / audio (muet, solo, verrou), barre d'état et navigation en bas.
//! Apparence « Resolve » (sombre, par défaut) ou « Studio clair ». L'interface pilote le moteur
//! par la socket locale (docs/PROTOCOLE.md) et ne fait aucun temps réel : fermer l'interface
//! n'arrête pas le show.

// programme Windows sans console (en « release » : celui de l'installeur) ; en mode debug, la
// console garde les messages pour les essais
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai_tools;
mod assistant;
mod autosave;
mod pattern_lib;
mod commands;
mod engine_link;
mod facade;
mod ffmpeg;
mod inspector;
mod lang;
mod lighting_view;
mod news;
mod loop_gen;
mod mapping_view;
mod onboard;
mod media_view;
mod bin_select;
mod optimize;
mod thumbs;
mod monitors;
mod os_drop;
mod projects;
mod shortcut_page;
mod shortcuts;
mod setlist;
mod keyframes;
mod sequencer;
mod settings;
mod show_view;
mod sim_console;
mod sim_plans;
mod sim_midi;
mod picture;
mod sim_inspector;
mod sim_panels;
mod plan2d;
mod simulator;
mod stage;
mod updates;

use arklight_live_protocol::{Action, ClockSource};
use settings::Settings;
use std::cell::RefCell;
use std::rc::Rc;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    // plantages écrits dans %APPDATA%\ARKLIGHT LIVE\plantages.log
    arkane_common::crash::install(settings::APP_DIR, "interface");
    // menus (clic droit, listes déroulantes, barre des menus) dessinés par Slint dans la fenêtre,
    // pas en menus natifs de Windows : un menu natif ouvert arrête la boucle de l'interface (tête
    // de lecture, niveaux, moniteurs figés tant qu'il est ouvert : « freeze » du retour du 11/12),
    // et il s'affichait en clair au milieu du thème sombre. Lu par le backend winit au lancement.
    if std::env::var_os("SLINT_NO_MUDA").is_none() {
        // SAFETY : tout début de main, avant tout autre fil (le gestionnaire de plantage n'en lance pas)
        unsafe { std::env::set_var("SLINT_NO_MUDA", "1") };
    }
    // une seule fenêtre : un second lancement (double-clic sur un show) passe son show à la
    // fenêtre ouverte et s'arrête (port propre à chaque moteur : essais et version installée à part)
    let show_arg = std::env::args_os().nth(1).map(std::path::PathBuf::from).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")));
    let single = match arkane_common::single::claim(engine_link::port().wrapping_add(20), "ARKLIGHT", show_arg.as_deref()) {
        arkane_common::single::Claim::Forwarded => return Ok(()),
        arkane_common::single::Claim::Primary(l) => Some(l),
        arkane_common::single::Claim::Alone => None,
    };
    // rendu par wgpu : le simulateur 3D partage la carte graphique de l'interface (limites
    // normales de wgpu, carte la plus puissante sur les portables à deux cartes)
    let mut wgpu_settings = slint::wgpu_30::WGPUSettings::default();
    wgpu_settings.device_required_limits = slint::wgpu_30::wgpu::Limits::default();
    wgpu_settings.power_preference = slint::wgpu_30::wgpu::PowerPreference::HighPerformance;
    slint::BackendSelector::new().require_wgpu_30(slint::wgpu_30::WGPUConfiguration::Automatic(wgpu_settings)).select()?;
    let app = AppWindow::new()?;
    let settings = Rc::new(RefCell::new(Settings::load()));

    // Langue : celle enregistrée, sinon celle du système (anglais si ce n'est pas du français).
    let language = settings.borrow().language.clone().unwrap_or_else(|| {
        let locale = sys_locale::get_locale().unwrap_or_default();
        if locale.to_lowercase().starts_with("fr") { "fr".into() } else { "en".into() }
    });
    if language == "en" {
        let _ = slint::select_bundled_translation("en");
    }
    lang::set(&language);
    app.set_language(language.into());
    app.global::<Theme>().set_light(settings.borrow().light);
    // essais : page d'ouverture imposée (« timeline », « sequencer », « media », « settings »…) ;
    // sinon la page Projets, sauf pour un show donné en argument (retour du 14/12)
    let show_arg = std::env::args_os().nth(1).is_some_and(|p| std::path::Path::new(&p).extension().is_some_and(|e| e.eq_ignore_ascii_case("json")));
    if let Ok(page) = std::env::var("ARKLIGHT_LIVE_PAGE") {
        app.set_current_page(page.into());
    } else if !show_arg {
        app.set_current_page("projects".into());
    }
    // avant tout show ouvert : ses vignettes sont demandées dès son affichage
    crate::thumbs::init(&app);
    // show donné en argument (raccourcis des démos, double-clic sur un show)
    if let Some(path) = std::env::args_os().nth(1).map(std::path::PathBuf::from).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")))
        && let Err(e) = show_view::open_at_start(&app, &path)
    {
        app.set_engine_error(e.into());
    }
    // essais : sources des moniteurs au départ (« sim,program »)
    if let Some((l, r)) = std::env::var("ARKLIGHT_LIVE_MONITORS").ok().as_deref().and_then(|v| v.split_once(',')) {
        app.set_monitor_left(l.into());
        app.set_monitor_right(r.into());
    }
    // essais : clip choisi au départ sur la timeline (« V4:t1 » : piste et clip)
    if let Some((track, clip)) = std::env::var("ARKLIGHT_LIVE_CLIP").ok().as_deref().and_then(|v| v.split_once(':')) {
        app.set_selected_track(track.into());
        app.set_selected_clip(clip.into());
    }
    // essais : case de la grille choisie au départ (« L1:s3 » : piste et scène ; « :s3 » : scène)
    if let Some((track, scene)) = std::env::var("ARKLIGHT_LIVE_SELECT").ok().as_deref().and_then(|v| v.split_once(':')) {
        app.set_live_sel_track(track.into());
        app.set_live_sel_scene(scene.into());
    }

    {
        let settings = settings.clone();
        app.on_set_language(move |lang| {
            let _ = slint::select_bundled_translation(lang.as_str());
            crate::lang::set(lang.as_str());
            let mut s = settings.borrow_mut();
            s.language = Some(lang.to_string());
            s.save();
        });
    }
    {
        let settings = settings.clone();
        app.on_appearance_changed(move |light| {
            let mut s = settings.borrow_mut();
            s.light = light;
            s.save();
        });
    }

    // Mises à jour : vérification discrète quelques secondes après le démarrage.
    app.set_app_version(updates::VERSION.into());
    updates::check(app.as_weak(), std::time::Duration::from_secs(5));
    {
        let weak = app.as_weak();
        app.on_check_update(move || updates::check(weak.clone(), std::time::Duration::ZERO));
    }
    {
        let weak = app.as_weak();
        app.on_install_update(move || {
            let playing = weak.upgrade().is_some_and(|a| a.get_playing());
            updates::install(weak.clone(), playing);
        });
    }

    let link = engine_link::start(app.as_weak());
    // lancements suivants : leur show est ouvert ici, la fenêtre revient devant
    if let Some(listener) = single {
        let weak = app.as_weak();
        let link = link.clone();
        arkane_common::single::listen(listener, "ARKLIGHT", move |path| {
            let link = link.clone();
            let _ = weak.upgrade_in_event_loop(move |app| {
                app.window().set_minimized(false);
                if !path.is_empty()
                    && let Err(e) = show_view::open_path(&app, &link, std::path::Path::new(&path))
                {
                    app.set_engine_error(e.into());
                }
            });
        });
    }
    // show donné au lancement : ses médias pas encore en HAP sont optimisés en tâche de fond
    if let Some(show) = show_view::current() {
        optimize::imported(&app, &link, &show.media);
    }
    {
        let link = link.clone();
        let weak = app.as_weak();
        app.on_action(move |name| {
            let action = match name.as_str() {
                "toggle_play" => Action::TogglePlay,
                "stop" => Action::Stop,
                "tap" => Action::Tap,
                "blackout" => Action::SetBlackout { on: !weak.upgrade().is_some_and(|a| a.get_blackout()) },
                // INT → MIDI → LINK → INT
                "clock_source" => Action::SetClockSource {
                    // INT → MIDI → LINK → AUDIO → TC (timecode) → INT
                    source: match weak.upgrade().map(|a| (a.get_midi_clock(), a.get_link_clock(), a.get_audio_clock(), a.get_tc_clock())) {
                        Some((true, _, _, _)) => ClockSource::Link,
                        Some((_, true, _, _)) => ClockSource::Audio,
                        Some((_, _, true, _)) => ClockSource::Timecode,
                        Some((_, _, _, true)) => ClockSource::Internal,
                        _ => ClockSource::MidiClock,
                    },
                },
                _ => return,
            };
            link.action(action);
        });
    }
    {
        let link = link.clone();
        app.on_set_bpm(move |text| {
            if let Ok(bpm) = text.trim().replace(',', ".").parse::<f64>() {
                link.action(Action::SetBpm { bpm });
            }
        });
    }
    {
        let link = link.clone();
        app.on_nudge_bpm(move |delta| link.action(Action::NudgeBpm { delta: delta as f64 }));
    }
    {
        let link = link.clone();
        app.on_seek(move |beat| link.action(Action::Seek { beat: beat as f64 }));
    }
    {
        let link = link.clone();
        let weak = app.as_weak();
        app.on_track_toggle(move |id, what| {
            if let Some(app) = weak.upgrade() {
                show_view::toggle(&app, &link, &id, &what);
            }
        });
    }
    {
        let link = link.clone();
        let weak = app.as_weak();
        let _ = (&link, &weak);
    }
    // édition de la timeline : chaque modification part au moteur
    {
        let weak = app.as_weak();
        app.on_selection_changed(move |track, clip| {
            if let Some(app) = weak.upgrade() {
                app.set_selected_is_cue(show_view::is_cue(&track, &clip));
                show_view::with_current(|show| inspector::inspect(&app, show));
                let title = show_view::title_of(&track, &clip);
                app.set_selected_is_title(title.is_some());
                app.set_selected_title(title.unwrap_or_default().into());
                show_view::with_current(|show| lighting_view::refresh(&app, show));
            }
        });
    }
    macro_rules! on_edit {
        ($setter:ident, |$app:ident, $link:ident $(, $arg:ident)*| $body:expr) => {{
            let $link = link.clone();
            let weak = app.as_weak();
            app.$setter(move |$($arg),*| {
                if let Some($app) = weak.upgrade() {
                    $body
                }
            });
        }};
    }
    on_edit!(on_clip_move, |a, l, track, id, start| show_view::move_clip(&a, &l, &track, &id, start as f64));
    on_edit!(on_clip_resize, |a, l, track, id, length| show_view::resize_clip(&a, &l, &track, &id, length as f64));
    on_edit!(on_clip_trim_start, |a, l, track, id, start| show_view::trim_clip_start(&a, &l, &track, &id, start as f64));
    on_edit!(on_cue_color, |a, l, track, id, i| show_view::cue_color(&a, &l, &track, &id, i.max(0) as usize));
    on_edit!(on_cue_effect, |a, l, track, id, e| show_view::cue_effect(&a, &l, &track, &id, &e));
    on_edit!(on_delete_clip, |a, l, track, id| show_view::delete_clip(&a, &l, &track, &id));
    on_edit!(on_fade, |a, l, track, id, out| show_view::cycle_fade(&a, &l, &track, &id, out));
    on_edit!(on_add_video, |a, l, track| if let Err(e) = show_view::add_video(&a, &l, &track) {
        a.set_engine_error(e.into());
    });
    on_edit!(on_add_cue, |a, l, track| if let Err(e) = show_view::add_cue(&a, &l, &track) {
        a.set_engine_error(e.into());
    });
    on_edit!(on_add_title, |a, l, track| if let Err(e) = show_view::add_title(&a, &l, &track) {
        a.set_engine_error(e.into());
    });
    on_edit!(on_title_edit, |a, l, track, id, what, value| {
        show_view::title_edit(&a, &l, &track, &id, &what, &value);
        if let Some(t) = show_view::title_of(&track, &id) {
            a.set_selected_title(t.into());
        }
    });
    // MIDI learn (page Réglages, ou clic droit sur n'importe quel fader / bouton) : le moteur
    // attend le prochain bouton ou fader ; redemander la même commande annule
    {
        let learn = {
            let link = link.clone();
            let weak = app.as_weak();
            move |key: slint::SharedString| {
                let same = weak.upgrade().is_some_and(|a| a.get_midi_learning() == key);
                let action = if same { None } else { arklight_live_protocol::show::ControlAction::from_key(&key) };
                link.send(arklight_live_protocol::Command::MidiLearn { action });
            }
        };
        let forget = {
            let link = link.clone();
            move |key: slint::SharedString| {
                if let Some(action) = arklight_live_protocol::show::ControlAction::from_key(&key) {
                    link.send(arklight_live_protocol::Command::MidiForget { action });
                }
            }
        };
        app.on_midi_learn(learn.clone());
        app.on_midi_forget(forget.clone());
        let midi = app.global::<MidiLearn>();
        midi.on_learn(learn);
        midi.on_forget(forget);
        midi.on_label(|key: slint::SharedString, _rev: i32| show_view::midi_label(key.as_str()).into());
    }
    // console : niveau d'une piste (action du moteur, comme les masters)
    {
        let link = link.clone();
        app.on_track_level(move |track, value| {
            link.action(arklight_live_protocol::Action::SetTrackLevel { track: track.to_string(), value: value as f64 });
        });
    }
    // page Médias
    // FFmpeg (« Générer un média optimisé ») : cherché au démarrage, dans un fil
    media_view::check_ffmpeg(&app);
    on_edit!(on_media_import, |a, l| show_view::media_import(&a, &l));
    on_edit!(on_media_remove, |a, l, p| show_view::media_remove(&a, &l, &p));
    on_edit!(on_media_optimize, |a, l, p| media_view::optimize(&a, &l, &p));
    on_edit!(on_media_add_file, |a, l, p| media_view::add_file(&a, &l, &p));
    {
        let weak = app.as_weak();
        app.on_media_browse(move |p| {
            if let Some(app) = weak.upgrade() {
                media_view::browse(&app, &p);
            }
        });
    }
    {
        let weak = app.as_weak();
        app.on_media_install_ffmpeg(move || {
            if let Some(app) = weak.upgrade() {
                media_view::install_ffmpeg(&app);
            }
        });
    }
    // dépôt dans le chutier de la page Médias : un chemin par ligne (plusieurs fichiers)
    app.on_media_drag_text(|d| inspector::dropped_paths(&d).join("\n").into());
    {
        let weak = app.as_weak();
        app.on_media_entry_click(move |i, ctrl, shift| {
            if let Some(app) = weak.upgrade() {
                media_view::entry_click(&app, i.max(0) as usize, ctrl, shift);
            }
        });
    }
    app.on_media_entry_drag_data(|p| media_view::entry_drag_data(&p));
    on_edit!(on_media_add_selection, |a, l| media_view::add_selection(&a, &l));
    on_edit!(on_media_add, |a, l, p| if let Err(e) = show_view::media_add(&a, &l, &p) {
        a.set_engine_error(e.into());
    });
    // grille live et masters
    {
        let link = link.clone();
        let weak = app.as_weak();
        app.on_live_action(move |what, arg| {
            let arg = arg.to_string();
            // aperçu (retour du 14/12) : scène, case ou pattern joué dans le moniteur, pas sur la sortie
            if let Some(kind) = what.strip_prefix("preview_") {
                if let Some(app) = weak.upgrade() {
                    monitors::live_preview(&app, &link, kind, &arg);
                }
                return;
            }
            let action = match what.as_str() {
                "launch_slot" => Action::LaunchSlot { slot: arg },
                "launch_scene" => Action::LaunchScene { scene: arg },
                "stop_track" => Action::StopTrack { track: arg },
                "stop_all" => Action::StopAll,
                "resync" => Action::Resync,
                "timeline" => Action::ReturnToTimeline { track: (!arg.is_empty()).then_some(arg) },
                // bouton de mode « Live » : relance la dernière scène (sinon la première)
                "mode_live" => match show_view::scene_for_live_mode() {
                    Some(scene) => Action::LaunchScene { scene },
                    None => {
                        if let Some(app) = weak.upgrade() {
                            app.set_engine_error(lang::tr("Aucune scène à lancer : crée-en une sur la page Live.", "No scene to launch: create one on the Live page.").into());
                        }
                        return;
                    }
                },
                "quantize" => match arklight_live_protocol::show::Quantize::from_key(&arg) {
                    Some(quantize) => Action::SetQuantize { quantize },
                    None => return,
                },
                "record" => Action::SetRecord { on: !weak.upgrade().is_some_and(|a| a.get_live_recording()) },
                "deck" => {
                    if let Some(app) = weak.upgrade() {
                        show_view::cycle_deck(&app, &link, &arg);
                    }
                    return;
                }
                "add_track" => {
                    if let Some(app) = weak.upgrade() {
                        let kind = if arg == "video" { arklight_live_protocol::show::TrackKind::Video } else { arklight_live_protocol::show::TrackKind::Light };
                        show_view::add_track(&app, &link, kind);
                    }
                    return;
                }
                "rename_track" => {
                    if let Some(app) = weak.upgrade() {
                        let name = show_view::current().and_then(|s| s.track(&arg).map(|t| t.name.clone())).unwrap_or_default();
                        ask_name(&app, "track", &arg, &slint::SharedString::from("Renommer la piste"), &name);
                    }
                    return;
                }
                "delete_track" => {
                    if let Some(app) = weak.upgrade() {
                        show_view::delete_track(&app, &link, &arg);
                    }
                    return;
                }
                "autopilot" => Action::SetAutopilot { on: !weak.upgrade().is_some_and(|a| a.get_live_autopilot()), phrase_bars: None },
                "phrase" => Action::SetAutopilot { on: weak.upgrade().is_some_and(|a| a.get_live_autopilot()), phrase_bars: arg.parse().ok() },
                _ => return,
            };
            link.action(action);
        });
    }
    {
        let link = link.clone();
        app.on_set_master(move |which, value| {
            let master = match which.as_str() {
                "video" => arklight_live_protocol::Master::Video,
                "crossfade" => arklight_live_protocol::Master::Crossfade,
                _ => arklight_live_protocol::Master::Light,
            };
            link.action(Action::SetMaster { master, value: value as f64 });
        });
    }
    {
        let link = link.clone();
        app.on_master_hold(move |what, on| {
            link.action(if what == "strobe" { Action::SetStrobe { on } } else { Action::SetFlash { on } });
        });
    }
    {
        let weak = app.as_weak();
        app.on_live_selection_changed(move || {
            if let Some(app) = weak.upgrade() {
                show_view::live_selection_changed(&app);
                show_view::with_current(|show| lighting_view::refresh(&app, show));
            }
        });
    }
    on_edit!(on_live_edit, |a, l, what, id, arg| show_view::live_edit(&a, &l, &what, &id, &arg));
    on_edit!(on_live_new_slot, |a, l, track, scene, kind| if let Err(e) = show_view::live_new_slot(&a, &l, &track, &scene, &kind) {
        a.set_engine_error(e.into());
    });
    // page Lumière
    on_edit!(on_light_edit, |a, l, what, arg| lighting_view::edit(&a, &l, &what, &arg));
    {
        let weak = app.as_weak();
        app.on_light_plan_press(move |x, y| {
            if let Some(a) = weak.upgrade() {
                lighting_view::plan_press(&a, x, y);
            }
        });
    }
    on_edit!(on_light_plan_move, |a, l, x, y| lighting_view::plan_move(&a, &l, x, y));
    {
        let link = link.clone();
        app.on_light_plan_release(move || lighting_view::plan_release(&link));
    }
    // page Mapping
    on_edit!(on_map_edit, |a, l, what, arg| mapping_view::edit(&a, &l, &what, &arg));
    on_edit!(on_map_out_press, |a, l, x, y| mapping_view::out_press(&a, &l, x, y));
    on_edit!(on_map_out_move, |a, l, x, y| mapping_view::out_move(&a, &l, x, y));
    on_edit!(on_map_out_context, |a, l, x, y| mapping_view::out_context(&a, &l, x, y));
    on_edit!(on_map_canvas_press, |a, l, x, y| mapping_view::canvas_press(&a, &l, x, y));
    on_edit!(on_map_canvas_move, |a, l, x, y| mapping_view::canvas_move(&a, &l, x, y));
    {
        let link = link.clone();
        app.on_map_release(move || mapping_view::release(&link));
    }
    // séquenceur : une ligne par piste
    on_edit!(on_seq, |a, l, what, x, y| sequencer::act(&a, &l, &what, &x, &y));
    // ── commandes (menu, raccourcis, clics droits), projets, saisie d'un nom ──
    let ctx = commands::Ctx { link: link.clone(), settings: settings.clone() };
    {
        // grille du Live à 70 % par défaut (retour du 14/12), une fois pour les réglages d'avant
        {
            let mut s = settings.borrow_mut();
            if !s.live_zoom_70 {
                s.live_zoom = 0.7;
                s.live_zoom_70 = true;
                s.save();
            }
        }
        let s = settings.borrow();
        app.set_left_panel(s.left_panel);
        app.set_inspector_open(s.inspector);
        app.set_left_width(s.left_width.clamp(200.0, 640.0));
        app.set_insp_width(s.insp_width.clamp(240.0, 640.0));
        app.set_monitors_height(s.monitors_height.clamp(120.0, 900.0));
        app.set_console_height(s.console_height.clamp(160.0, 900.0));
        app.set_live_zoom(if s.live_zoom.is_finite() { s.live_zoom.clamp(0.5, 1.6) } else { 0.7 });
        app.set_masters_open(s.masters);
        app.set_monitors_open(s.monitors);
        app.set_console_open(s.console);
        app.set_assistant_open(s.assistant);
        // nouveautés de la version, tant qu'elles n'ont pas été écartées
        news::at_start(&app, &s.news_seen);
    }
    if app.get_current_page() == "projects" {
        projects::refresh(&app, &ctx);
    }
    // copie de secours : proposée si la session d'avant ne s'est pas fermée normalement, puis
    // refaite toutes les minutes tant que le show n'est pas enregistré
    {
        let weak = app.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(800), move || {
            if let Some(app) = weak.upgrade()
                && !show_arg
            {
                autosave::offer(&app);
            }
        });
    }
    // fermer la fenêtre (croix, Alt+F4) : la fenêtre « Quitter » d'abord (retour du 14/12)
    {
        let weak = app.as_weak();
        app.window().on_close_requested(move || {
            if let Some(app) = weak.upgrade() {
                commands::ask_quit(&app);
            }
            slint::CloseRequestResponse::KeepWindowShown
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        {
            let weak = app.as_weak();
            app.on_restore_answer(move |restore| {
                if let Some(app) = weak.upgrade() {
                    autosave::answer(&app, restore);
                }
            });
        }
        app.on_quit_answer(move |answer| {
            if let Some(app) = weak.upgrade() {
                commands::quit_answer(&app, &ctx, answer);
            }
        });
    }
    // liens de la fenêtre « Faire un don » : adresses https seulement, ouvertes par le navigateur
    app.on_open_url(|url| {
        if url.starts_with("https://") {
            let _ = std::process::Command::new("explorer").arg(url.as_str()).spawn();
        }
    });
    let autosave_timer = slint::Timer::default();
    autosave_timer.start(slint::TimerMode::Repeated, autosave::EVERY, autosave::tick);
    {
        let ctx = ctx.clone();
        app.on_news_close(move |hide| {
            if hide {
                let mut s = ctx.settings.borrow_mut();
                s.news_seen = env!("CARGO_PKG_VERSION").to_string();
                s.save();
            }
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_panels_changed(move || {
            if let Some(app) = weak.upgrade() {
                remember_panels(&app, &ctx);
            }
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_command(move |id| {
            if let Some(app) = weak.upgrade() {
                commands::run(&app, &ctx, &id);
                remember_panels(&app, &ctx);
            }
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_open_show(move || {
            if let Some(app) = weak.upgrade() {
                commands::run(&app, &ctx, "file.open");
            }
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_save_show(move || {
            if let Some(app) = weak.upgrade() {
                commands::run(&app, &ctx, "file.save");
            }
        });
    }
    {
        let weak = app.as_weak();
        app.on_project_new(move || {
            if let Some(app) = weak.upgrade() {
                ask_name(&app, "new_project", "", &slint::SharedString::from("Nom du nouveau projet"), "Nouveau projet");
            }
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_project_open_other(move || {
            if let Some(app) = weak.upgrade() {
                commands::run(&app, &ctx, "file.open");
            }
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_project_open(move |path| {
            if let Some(app) = weak.upgrade() {
                projects::open(&app, &ctx, std::path::Path::new(path.as_str()));
            }
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_project_action(move |action, path| {
            if let Some(app) = weak.upgrade() {
                if action == "rename" {
                    let stem = std::path::Path::new(path.as_str()).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    ask_name(&app, "rename_project", &path, &slint::SharedString::from("Renommer le projet"), &stem);
                } else {
                    projects::card_action(&app, &ctx, &action, &path, "");
                }
            }
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_projects_search(move |_| {
            if let Some(app) = weak.upgrade() {
                projects::refresh(&app, &ctx);
            }
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_prompt_done(move |kind, arg, value| {
            let Some(app) = weak.upgrade() else { return };
            let value = value.trim().to_string();
            if value.is_empty() {
                return;
            }
            match kind.as_str() {
                "new_project" => projects::create(&app, &ctx, &value),
                "rename_project" => projects::card_action(&app, &ctx, "rename", &arg, &value),
                "sim_plan" => sim_plans::rename(&app, &ctx.link, &arg, &value),
                "sim_midi_preset" => sim_midi::save_preset(&app, &value),
                other => show_view::rename(&app, &ctx.link, other, &arg, &value),
            }
        });
    }
    {
        let settings = settings.clone();
        let weak = app.as_weak();
        app.on_shortcut_edit(move |what, id| {
            if let Some(app) = weak.upgrade() {
                shortcut_page::edit(&app, &mut settings.borrow_mut(), &what, &id);
            }
        });
    }
    // panneaux de la page Timeline : chutier, effets, inspecteur, dépôts, clics droits
    app.on_media_drag_data(|path| inspector::drag_data(&path));
    app.on_effect_drag_data(|id| inspector::effect_drag_data(&id));
    app.on_slot_drag_data(|id| slint::DataTransfer::from(slint::SharedString::from(format!("slot:{id}"))));
    {
        let weak = app.as_weak();
        app.on_effect_group(move |g| {
            if let Some(app) = weak.upgrade() {
                inspector::toggle_effect_group(&app, &g);
            }
        });
    }
    {
        let weak = app.as_weak();
        app.on_bin_click(move |i, ctrl, shift| {
            if let Some(app) = weak.upgrade() {
                bin_select::click(&app, i, ctrl, shift);
            }
        });
    }
    {
        let weak = app.as_weak();
        app.on_bin_lasso(move |view, x0, y0, x1, y1, add, _grid, width| {
            if let Some(app) = weak.upgrade() {
                bin_select::lasso(&app, &view, [x0, y0, x1, y1], add, width);
            }
        });
    }
    on_edit!(on_insp_drop, |a, l, data| inspector::inspector_drop(&a, &l, &data));
    on_edit!(on_media_preview_play, |a, l, playing| monitors::preview_play(&a, &l, playing));
    {
        let weak = app.as_weak();
        app.on_fixture_search(move |t| {
            if let Some(app) = weak.upgrade() {
                inspector::fixture_search(&app, &t);
            }
        });
    }
    on_edit!(on_fixture_action, |a, l, action, id| inspector::fixture_action(&a, &l, &action, &id));
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_bin_menu(move |action, path| {
            if let Some(app) = weak.upgrade() {
                inspector::bin_menu(&app, &ctx.link, &action, &path);
            }
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_insp_edit(move |field, value| {
            if let Some(app) = weak.upgrade() {
                inspector::edit(&app, &ctx.link, &field, &value);
            }
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_clip_menu(move |track, clip, action| {
            if let Some(app) = weak.upgrade() {
                inspector::clip_menu(&app, &ctx, &track, &clip, &action);
            }
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_header_menu(move |track, action| {
            if let Some(app) = weak.upgrade() {
                inspector::header_menu(&app, &ctx, &track, &action);
            }
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_drop_data(move |track, data, beat| {
            if let Some(app) = weak.upgrade() {
                inspector::drop_media(&app, &ctx.link, &track, &data, beat as f64);
            }
        });
    }
    {
        let ctx = ctx.clone();
        let weak = app.as_weak();
        app.on_live_drop(move |track, scene, data, copy| {
            if let Some(app) = weak.upgrade() {
                // case du Live glissée sur une autre : déplacée (Ctrl : copiée)
                if let Ok(text) = data.plain_text()
                    && let Some(slot) = text.strip_prefix("slot:")
                {
                    show_view::live_move_slot(&app, &ctx.link, slot, &track, &scene, copy);
                    return;
                }
                // effet du panneau Effets : ajouté au clip vidéo de la case (retour du 13/12)
                if let Ok(text) = data.plain_text()
                    && let Some(kind) = text.strip_prefix("effect:")
                {
                    show_view::live_drop_effect(&app, &ctx.link, &track, &scene, kind);
                    return;
                }
                // projecteur (show ou bibliothèque) : dans la cue de la case lumière
                if let Ok(text) = data.plain_text()
                    && inspector::is_fixture_drag(&text)
                {
                    let light = show_view::current().is_some_and(|s| s.track(&track).is_some_and(|t| t.kind == arklight_live_protocol::show::TrackKind::Light));
                    if !light {
                        app.set_engine_error(lang::tr("Projecteur : lâchez-le sur une case lumière.", "Fixture: drop it on a light slot.").into());
                    } else if let Some(Some(fixture)) = inspector::dragged_fixture(&app, &ctx.link, &text) {
                        show_view::live_drop_fixture(&app, &ctx.link, &track, &scene, &fixture);
                    }
                    return;
                }
                let paths = inspector::dropped_paths(&data);
                if !paths.is_empty() {
                    show_view::live_drop(&app, &ctx.link, &track, &scene, &paths);
                    optimize::imported(&app, &ctx.link, &paths);
                }
            }
        });
    }
    install_keyboard(&app, &ctx);
    // page d'ouverture : remplie comme si on l'avait choisie (Projets, Médias)
    let start = app.get_current_page().to_string();
    commands::run(&app, &ctx, &format!("page.{start}"));

    // entrée audio (page Réglages) : numéro de l'entrée, -1 pour celle par défaut
    {
        let link = link.clone();
        app.on_audio_input(move |on, device| link.action(Action::SetAudioInput { on, device: u32::try_from(device).ok() }));
    }
    {
        let link = link.clone();
        let weak = app.as_weak();
        app.on_audio_filter_set(move |on| {
            if let Some(a) = weak.upgrade() {
                a.set_audio_filter(on);
            }
            link.action(Action::SetAudioFilter { on });
        });
    }
    // page Sorties
    on_edit!(on_net_edit, |a, l, what, arg| if let Err(e) = show_view::net_edit(&a, &l, &what, &arg) {
        a.set_engine_error(e.into());
    });
    // page Simulateur : rendu 3D dans la carte graphique de Slint, lumière recalculée 30 fois par seconde
    if let Err(e) = simulator::install(&app) {
        eprintln!("simulateur 3D indisponible : {e:?}");
    }
    app.on_sim_orbit(|dx, dy| simulator::orbit(dx, dy));
    app.on_sim_pan(|dx, dy, h| simulator::pan(dx, dy, h));
    app.on_sim_zoom(|s| simulator::zoom(s));
    {
        let weak = app.as_weak();
        app.on_sim_preset(move |n| {
            let Some(a) = weak.upgrade() else { return };
            if n == "look" {
                if !simulator::look(&a, None) {
                    a.set_engine_error(lang::tr("Ajoute d'abord une caméra : bibliothèque › Décor", "Add a camera first: library › Set").into());
                }
            } else {
                simulator::stop_look(&a, false);
                simulator::preset(&n);
            }
        });
    }
    // simulateur : choisir et déplacer les projecteurs, plan 2D, écran vidéo
    {
        let weak = app.as_weak();
        app.on_sim_press(move |x, y, ctrl, shift| {
            weak.upgrade().is_some_and(|a| {
                // plan 2D : l'éditeur d'ARKLIGHT (sauf les projecteurs définis dans le show)
                if simulator::plan_on() && !simulator::custom_at(&a, x, y) {
                    plan2d::down(&a, x, y, ctrl, shift)
                } else {
                    simulator::press(&a, x, y, ctrl, shift)
                }
            })
        });
    }
    {
        let weak = app.as_weak();
        app.on_sim_drag_to(move |x, y| {
            if let Some(a) = weak.upgrade() {
                if plan2d::active() {
                    plan2d::moved(&a, x, y);
                } else {
                    simulator::drag_to(&a, x, y);
                }
            }
        });
    }
    on_edit!(on_sim_release, |a, l, x, y| {
        if plan2d::active() {
            plan2d::up(&a, &l, x, y);
        } else {
            simulator::release(&a, &l, x, y);
        }
        sim_panels::refresh(&a);
    });
    // simulateur : console canal par canal (comme celle d'ARKLIGHT)
    {
        let g = app.global::<SimConsole>();
        let (w, l) = (app.as_weak(), link.clone());
        g.on_fader(move |i, v| {
            if let Some(a) = w.upgrade() {
                sim_console::fader(&a, &l, i.max(0) as usize, v);
            }
        });
        let (w, l) = (app.as_weak(), link.clone());
        g.on_act(move |what, arg| {
            let Some(a) = w.upgrade() else { return };
            match what.as_str() {
                "open" => sim_console::open(&a, true),
                "close" => sim_console::open(&a, false),
                _ => sim_console::act(&a, &l, &what, &arg),
            }
        });
    }
    // simulateur : séquences et plans (comme ARKLIGHT)
    {
        let (w, l) = (app.as_weak(), link.clone());
        app.global::<SimPlans>().on_act(move |what, id, arg| {
            if let Some(a) = w.upgrade() {
                sim_plans::act(&a, &l, &what, &id, &arg);
            }
        });
    }
    // simulateur : contrôleur MIDI d'ARKLIGHT
    {
        sim_midi::init(&app, &ctx);
        let g = app.global::<SimMidi>();
        let w = app.as_weak();
        g.on_act(move |what, arg| {
            if let Some(a) = w.upgrade() {
                sim_midi::act(&a, &what, &arg);
            }
        });
        let w = app.as_weak();
        g.on_kind(move |id, i| {
            if let Some(a) = w.upgrade() {
                sim_midi::set_kind(&a, &id, i);
            }
        });
        let w = app.as_weak();
        g.on_param(move |id, i| {
            if let Some(a) = w.upgrade() {
                sim_midi::set_param(&a, &id, i);
            }
        });
    }
    // simulateur : plan 2D d'ARKLIGHT (outils, affichage, élément choisi, fond et cartouche)
    {
        let g = app.global::<SimPlan>();
        let w = app.as_weak();
        g.on_set_tool(move |i| {
            if let Some(a) = w.upgrade() {
                plan2d::set_tool(&a, i.max(0) as usize);
            }
        });
        let w = app.as_weak();
        g.on_flag(move |k| {
            if let Some(a) = w.upgrade() {
                plan2d::toggle_flag(&a, &k);
            }
        });
        let (w, l) = (app.as_weak(), link.clone());
        g.on_item(move |k, v| {
            if let Some(a) = w.upgrade() {
                plan2d::item_change(&a, &l, &k, &v);
            }
        });
        let (w, l) = (app.as_weak(), link.clone());
        g.on_meta(move |k, v| {
            if let Some(a) = w.upgrade() {
                plan2d::meta_change(&a, &l, &k, &v);
            }
        });
        let (w, l) = (app.as_weak(), link.clone());
        g.on_option(move |k| {
            let Some(a) = w.upgrade() else { return };
            match k.as_str() {
                "underlay-import" => show_view::underlay_edit(&a, &l, "choose"),
                "underlay-remove" => show_view::underlay_edit(&a, &l, "remove"),
                "calibrate" => plan2d::start_calibration(&a),
                "calib-cancel" => plan2d::cancel_calibration(&a),
                "print" => a.set_engine_error(simulator::print_sheet().into()),
                _ => {}
            }
            plan2d::refresh(&a);
        });
        let (w, l) = (app.as_weak(), link.clone());
        g.on_calib_apply(move |t| {
            if let Some(a) = w.upgrade() {
                plan2d::apply_calibration(&a, &l, &t);
            }
        });
        let (w, l) = (app.as_weak(), link.clone());
        g.on_double(move || {
            if let Some(a) = w.upgrade() {
                plan2d::double_click(&a, &l);
            }
        });
    }
    // simulateur : bibliothèque et liste Scène d'ARKLIGHT (panneau de gauche)
    sim_panels::init(&app, settings.borrow().sim_panels.clone());
    app.set_sim_left(settings.borrow().sim_left);
    app.set_sim_right(settings.borrow().sim_right);
    {
        let settings = settings.clone();
        let weak = app.as_weak();
        app.on_sim_set_right(move |on| {
            if let Some(a) = weak.upgrade() {
                a.set_sim_right(on);
                sim_inspector::refresh(&a);
            }
            let mut s = settings.borrow_mut();
            s.sim_right = on;
            s.save();
        });
    }
    // simulateur : ambiance et affichage de la vue 3D
    {
        let v = app.global::<SimView>();
        let (l1, l2) = (link.clone(), link.clone());
        let (w1, w2) = (app.as_weak(), app.as_weak());
        v.on_set_env(move |k, x| {
            if let Some(a) = w1.upgrade() {
                sim_panels::set_env(&a, &l1, &k, x);
            }
        });
        v.on_set_flag(move |k, on| {
            if let Some(a) = w2.upgrade() {
                sim_panels::set_flag(&a, &l2, &k, on);
            }
        });
        v.on_set_tool(simulator::set_tool);
    }
    // simulateur : inspecteur d'ARKLIGHT
    {
        let g = app.global::<SimInsp>();
        let (l1, l2, l3, l4, l5) = (link.clone(), link.clone(), link.clone(), link.clone(), link.clone());
        let (w1, w2, w3, w4, w5, w6) = (app.as_weak(), app.as_weak(), app.as_weak(), app.as_weak(), app.as_weak(), app.as_weak());
        g.on_field_text(move |k, t| {
            if let Some(a) = w1.upgrade() {
                sim_inspector::field_text(&a, &l1, &k, &t);
            }
        });
        g.on_field_value(move |k, v| {
            if let Some(a) = w2.upgrade() {
                sim_inspector::field_value(&a, &l2, &k, v);
            }
        });
        g.on_field_index(move |k, i| {
            if let Some(a) = w3.upgrade() {
                sim_inspector::field_index(&a, &l3, &k, i.max(0) as usize);
            }
        });
        g.on_field_toggle(move |k, on| {
            if let Some(a) = w4.upgrade() {
                sim_inspector::field_toggle(&a, &l4, &k, on);
            }
        });
        g.on_field_button(move |k| {
            if let Some(a) = w5.upgrade() {
                sim_inspector::field_button(&a, &l5, &k);
            }
        });
        g.on_select_row(move |id, add| {
            if let Some(a) = w6.upgrade() {
                sim_panels::select_row(&a, &id, add);
            }
        });
    }
    {
        let settings = settings.clone();
        let weak = app.as_weak();
        app.on_sim_set_left(move |on| {
            if let Some(a) = weak.upgrade() {
                a.set_sim_left(on);
            }
            let mut s = settings.borrow_mut();
            s.sim_left = on;
            s.save();
        });
    }
    {
        let g = app.global::<SimLeft>();
        let (s1, s2) = (settings.clone(), settings.clone());
        let (w1, w2, w3) = (app.as_weak(), app.as_weak(), app.as_weak());
        g.on_lib_action(move |what, arg| {
            if let Some(a) = w1.upgrade()
                && sim_panels::lib_action(&a, &what, &arg)
            {
                let mut s = s1.borrow_mut();
                s.sim_panels = sim_panels::prefs();
                s.save();
            }
        });
        g.on_scene_action(move |what, arg| {
            if let Some(a) = w2.upgrade()
                && sim_panels::scene_action(&a, &what, &arg)
            {
                let mut s = s2.borrow_mut();
                s.sim_panels = sim_panels::prefs();
                s.save();
            }
        });
        g.on_select_row(move |id, add| {
            if let Some(a) = w3.upgrade() {
                sim_panels::select_row(&a, &id, add);
            }
        });
        let (l1, l2, l3) = (link.clone(), link.clone(), link.clone());
        let (w4, w5, w6) = (app.as_weak(), app.as_weak(), app.as_weak());
        g.on_add_item(move |kind, id| {
            if let Some(a) = w4.upgrade() {
                sim_panels::add_item(&a, &l1, &kind, &id, None);
            }
        });
        g.on_drop_item(move |kind, id, x, y| {
            if let Some(a) = w5.upgrade()
                && let Some(at) = simulator::floor_point(&a, x, y)
            {
                sim_panels::add_item(&a, &l2, &kind, &id, Some(at));
            }
        });
        g.on_row_action(move |what, arg| {
            if let Some(a) = w6.upgrade() {
                sim_panels::row_action(&a, &l3, &what, &arg);
            }
        });
    }
    {
        let weak = app.as_weak();
        app.on_sim_set_plan(move |on| {
            if let Some(a) = weak.upgrade() {
                simulator::set_plan(&a, on);
            }
        });
    }
    {
        let weak = app.as_weak();
        app.on_sim_set_screen(move |on| {
            if let Some(a) = weak.upgrade() {
                simulator::set_screen(&a, on);
            }
        });
    }
    app.on_sim_plan_pan(|dx, dy| simulator::plan_pan(dx, dy));
    {
        let weak = app.as_weak();
        app.on_dmx_pick(move |i| {
            if let Some(a) = weak.upgrade() {
                lighting_view::dmx_pick(&a, i.max(0) as usize);
            }
        });
    }
    app.on_sim_plan_zoom(|st, x, y| simulator::plan_zoom(st, x, y));
    on_edit!(on_light_face_tick, |a, l| onboard::refresh(&a, &l));
    // setlist : choisir un morceau dans la liste
    on_edit!(on_setlist_go, |a, l, i| setlist::action(&a, &l, &format!("go:{i}")));
    // « Générer une loop » (IA vidéo de PANDORA, payant)
    {
        let weak = app.as_weak();
        app.on_loop_open_request(move || {
            if let Some(a) = weak.upgrade() {
                loop_gen::open(&a);
            }
        });
        let weak = app.as_weak();
        app.on_loop_duration(move |d| {
            if let Some(a) = weak.upgrade() {
                loop_gen::estimate_for(&a, d);
            }
        });
        app.on_loop_stop(loop_gen::cancel);
    }
    on_edit!(on_loop_generate, |a, l, prompt, seconds, aspect| loop_gen::start(&a, &l, &prompt, seconds, &aspect));
    // assistant IA
    assistant::init(&app, &link);
    {
        let weak = app.as_weak();
        app.on_ai(move |what, arg| {
            if let Some(a) = weak.upgrade() {
                assistant::action(&a, &what, &arg);
            }
        });
    }
    app.global::<FacePanel>().set_remote_keys(slint::ModelRc::new(slint::VecModel::from(onboard::remote_keys(false))));
    {
        let link = link.clone();
        let weak = app.as_weak();
        app.global::<FacePanel>().on_remote(move |what, arg| {
            if let Some(a) = weak.upgrade() {
                onboard::remote(&a, &link, &what, &arg);
            }
        });
    }
    {
        let face = app.global::<FacePanel>();
        let (link_k, link_t, link_s) = (link.clone(), link.clone(), link.clone());
        let (wk, wt, ws) = (app.as_weak(), app.as_weak(), app.as_weak());
        face.on_panel_key(move |key, down| {
            if let Some(a) = wk.upgrade() {
                let g = if down { onboard::Gesture::Press(key.to_string()) } else { onboard::Gesture::Release(key.to_string()) };
                onboard::gesture(&a, &link_k, g);
            }
        });
        face.on_panel_turn(move |knob, steps| {
            if let Some(a) = wt.upgrade() {
                onboard::gesture(&a, &link_t, onboard::Gesture::Turn(knob.to_string(), steps));
            }
        });
        face.on_panel_shake(move || {
            if let Some(a) = ws.upgrade() {
                onboard::gesture(&a, &link_s, onboard::Gesture::Shake);
            }
        });
    }
    on_edit!(on_light_profile, |a, l, what, arg| lighting_view::profile(&a, &l, &what, &arg));
    on_edit!(on_console_macro, |a, l, what, id, arg| show_view::macro_edit(&a, &l, &what, &id, &arg));
    app.set_sim_object_labels(slint::ModelRc::new(slint::VecModel::from(simulator::object_labels())));
    on_edit!(on_sim_objects, |a, l, what| {
        // « add:<rang> » → modèle de la liste
        let what = match what.strip_prefix("add:").and_then(|i| i.parse::<usize>().ok()) {
            Some(i) => simulator::OBJECT_KINDS.get(i).map(|k| format!("add:{k}")).unwrap_or_default(),
            None => what.to_string(),
        };
        simulator::objects(&a, &l, &what)
    });
    on_edit!(on_sim_underlay, |a, l, what| show_view::underlay_edit(&a, &l, &what));
    on_edit!(on_light_command, |a, l, text| lighting_view::run_command(&a, &l, &text));
    {
        let weak = app.as_weak();
        app.on_sim_export(move |what| {
            let msg = if what == "print" { Some(simulator::print_sheet()) } else { simulator::export(&what) };
            if let (Some(a), Some(msg)) = (weak.upgrade(), msg) {
                a.set_engine_error(msg.into());
            }
        });
    }
    // moniteurs : images du moteur pendant qu'ils sont affichés ; aperçu suivant la sélection
    monitors::start(&app, engine_link::port());
    let sim_timer = slint::Timer::default();
    {
        let weak = app.as_weak();
        let link = link.clone();
        let mut n = 0u32;
        sim_timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(33), move || {
            if let Some(app) = weak.upgrade() {
                simulator::tick(&app);
                // liste Scène : pastilles de couleur et show modifié ailleurs, 2 fois par seconde
                if app.get_current_page() == "simulator" && n % 15 == 0 {
                    sim_panels::refresh(&app);
                }
                // moniteur DMX de la page Lumière : trames du moteur, 10 fois par seconde
                if app.get_current_page() == "light" && app.get_dmx_view() && n % 3 == 0 {
                    lighting_view::dmx_monitor(&app);
                }
                // images des moniteurs : pages avec moniteurs, et visionneuse de la page Médias
                // (et page Simulateur avec son écran vidéo : l'image de la sortie y est projetée)
                let shown = (app.get_monitors_open() && matches!(app.get_current_page().as_str(), "timeline" | "live" | "sequencer"))
                    || app.get_current_page() == "media"
                    || (app.get_current_page() == "simulator" && app.get_sim_screen())
                    || app.get_current_page() == "mapping";
                monitors::WATCH.store(shown, std::sync::atomic::Ordering::Relaxed);
                n = n.wrapping_add(1);
                if n % 3 == 0 && (shown || app.get_current_page() == "media") {
                    monitors::sync_preview(&app, &link);
                }
            }
        });
    }

    app.run()
}

/// Ouvre la fenêtre de saisie d'un nom ; la réponse arrive dans `prompt-done`.
pub fn ask_name(app: &AppWindow, kind: &str, arg: &str, title: &slint::SharedString, value: &str) {
    app.set_prompt_kind(kind.into());
    app.set_prompt_arg(arg.into());
    app.set_prompt_title(title.clone());
    app.set_prompt_value(value.into());
    app.set_prompt_open(true);
}

/// Panneaux repliés ou ouverts : retenus d'une session à l'autre.
/// Panneaux ouverts et leurs tailles, mémorisés quand ils changent.
fn remember_panels(app: &AppWindow, ctx: &commands::Ctx) {
    let mut s = ctx.settings.borrow_mut();
    let now = (app.get_left_panel(), app.get_inspector_open(), app.get_left_width(), app.get_insp_width(), app.get_monitors_height(), app.get_masters_open(), app.get_monitors_open(), app.get_console_open(), app.get_assistant_open(), app.get_console_height(), app.get_live_zoom());
    if now != (s.left_panel, s.inspector, s.left_width, s.insp_width, s.monitors_height, s.masters, s.monitors, s.console, s.assistant, s.console_height, s.live_zoom) {
        (s.left_panel, s.inspector, s.left_width, s.insp_width, s.monitors_height, s.masters, s.monitors, s.console, s.assistant, s.console_height, s.live_zoom) = now;
        s.save();
    }
}

/// Raccourcis clavier : lus sur les événements de la fenêtre, avant l'interface (une saisie de
/// texte en cours les laisse passer ; « Modifier » de la page Raccourcis capte la combinaison).
fn install_keyboard(app: &AppWindow, ctx: &commands::Ctx) {
    use slint::winit_030::{EventResult, WinitWindowAccessor, winit};
    let weak = app.as_weak();
    let ctx = ctx.clone();
    let mut mods = winit::keyboard::ModifiersState::empty();
    app.window().on_winit_window_event(move |_, event| {
        let winit::event::WindowEvent::KeyboardInput { event: key, .. } = event else {
            match event {
                winit::event::WindowEvent::ModifiersChanged(m) => mods = m.state(),
                // clic : le focus clavier quitte le champ de texte (le champ cliqué le reprend)
                winit::event::WindowEvent::MouseInput { state: winit::event::ElementState::Pressed, .. } => {
                    if let Some(app) = weak.upgrade()
                        && app.get_prompt_open() == false
                        && app.global::<Keys>().get_capturing().is_empty()
                    {
                        app.invoke_drop_text_focus();
                    }
                }
                // fichiers glissés depuis l'explorateur
                winit::event::WindowEvent::DroppedFile(path) => {
                    if let Some(app) = weak.upgrade() {
                        os_drop::file_dropped(&app, &ctx.link, path.clone());
                    }
                }
                _ => {}
            }
            return EventResult::Propagate;
        };
        if key.state != winit::event::ElementState::Pressed {
            return EventResult::Propagate;
        }
        let Some(app) = weak.upgrade() else { return EventResult::Propagate };
        let Some(chord) = shortcuts::chord(key, mods) else { return EventResult::Propagate };
        // ARKLIGHT_KEYS_TRACE : chaque combinaison reconnue, et ce qui l'empêche d'agir (essais)
        if std::env::var_os("ARKLIGHT_KEYS_TRACE").is_some() {
            eprintln!("[touches] {chord} (saisie : {}, dialogue : {})", app.global::<Keys>().get_typing(), app.get_prompt_open());
        }
        // page Raccourcis : la combinaison va à l'action en cours de réglage
        let capturing = app.global::<Keys>().get_capturing();
        if !capturing.is_empty() {
            if chord != "escape" {
                shortcut_page::captured(&app, &mut ctx.settings.borrow_mut(), &capturing, &chord);
            }
            app.global::<Keys>().set_capturing("".into());
            return EventResult::PreventDefault;
        }
        if app.global::<Keys>().get_typing() || app.get_prompt_open() {
            return EventResult::Propagate;
        }
        let action = shortcut_page::shortcuts(&ctx.settings.borrow()).action_for(&chord);
        let Some(action) = action else { return EventResult::Propagate };
        if key.repeat && !action.repeat {
            return EventResult::PreventDefault;
        }
        if commands::run(&app, &ctx, action.id) {
            remember_panels(&app, &ctx);
            EventResult::PreventDefault
        } else {
            EventResult::Propagate
        }
    });
}
