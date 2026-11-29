//! ARKLIGHT LIVE — interface (Slint).
//!
//! Fenêtre de départ : barre du haut (transport, BPM, position), timeline avec pistes séparées
//! vidéo / lumière / audio (muet, solo, verrou), barre d'état et navigation en bas.
//! Apparence « Resolve » (sombre, par défaut) ou « Studio clair ». L'interface pilote le moteur
//! par la socket locale (docs/PROTOCOLE.md) et ne fait aucun temps réel : fermer l'interface
//! n'arrête pas le show.

mod engine_link;
mod lighting_view;
mod mapping_view;
mod settings;
mod show_view;
mod simulator;
mod updates;

use arklight_live_protocol::{Action, ClockSource};
use settings::Settings;
use std::cell::RefCell;
use std::rc::Rc;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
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
    app.set_language(language.into());
    app.global::<Theme>().set_light(settings.borrow().light);
    // essais : page d'ouverture imposée (« timeline », « sequencer », « media », « settings »…)
    if let Ok(page) = std::env::var("ARKLIGHT_LIVE_PAGE") {
        app.set_current_page(page.into());
    }
    // show donné en argument (raccourcis des démos, double-clic sur un show)
    if let Some(path) = std::env::args_os().nth(1).map(std::path::PathBuf::from).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")))
        && let Err(e) = show_view::open_at_start(&app, &path)
    {
        app.set_engine_error(e.into());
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
                    // INT → MIDI → LINK → AUDIO → INT
                    source: match weak.upgrade().map(|a| (a.get_midi_clock(), a.get_link_clock(), a.get_audio_clock())) {
                        Some((true, _, _)) => ClockSource::Link,
                        Some((_, true, _)) => ClockSource::Audio,
                        Some((_, _, true)) => ClockSource::Internal,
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
        app.on_open_show(move || {
            if let Some(app) = weak.upgrade() {
                if let Err(e) = show_view::open(&app, &link) {
                    app.set_engine_error(e.into());
                }
            }
        });
    }
    // édition de la timeline : chaque modification part au moteur
    {
        let weak = app.as_weak();
        app.on_selection_changed(move |track, clip| {
            if let Some(app) = weak.upgrade() {
                app.set_selected_is_cue(show_view::is_cue(&track, &clip));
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
    // MIDI learn : le moteur attend le prochain bouton ; recliquer annule
    {
        let link = link.clone();
        let weak = app.as_weak();
        app.on_midi_learn(move |key| {
            let same = weak.upgrade().is_some_and(|a| a.get_midi_learning() == key);
            let action = if same { None } else { arklight_live_protocol::show::ControlAction::from_key(&key) };
            link.send(arklight_live_protocol::Command::MidiLearn { action });
        });
    }
    {
        let link = link.clone();
        app.on_midi_forget(move |key| {
            if let Some(action) = arklight_live_protocol::show::ControlAction::from_key(&key) {
                link.send(arklight_live_protocol::Command::MidiForget { action });
            }
        });
    }
    // page Médias
    {
        let weak = app.as_weak();
        let _ = std::thread::Builder::new().name("ffmpeg".into()).spawn(move || {
            let found = show_view::ffmpeg_available();
            let _ = weak.upgrade_in_event_loop(move |app| app.set_ffmpeg(found));
        });
    }
    on_edit!(on_media_import, |a, l| show_view::media_import(&a, &l));
    on_edit!(on_media_remove, |a, l, p| show_view::media_remove(&a, &l, &p));
    on_edit!(on_media_optimize, |a, l, p| show_view::media_optimize(&a, &l, &p));
    on_edit!(on_media_add, |a, l, p| if let Err(e) = show_view::media_add(&a, &l, &p) {
        a.set_engine_error(e.into());
    });
    // grille live et masters
    {
        let link = link.clone();
        let weak = app.as_weak();
        app.on_live_action(move |what, arg| {
            let arg = arg.to_string();
            let action = match what.as_str() {
                "launch_slot" => Action::LaunchSlot { slot: arg },
                "launch_scene" => Action::LaunchScene { scene: arg },
                "stop_track" => Action::StopTrack { track: arg },
                "stop_all" => Action::StopAll,
                "timeline" => Action::ReturnToTimeline { track: (!arg.is_empty()).then_some(arg) },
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
    on_edit!(on_map_canvas_press, |a, l, x, y| mapping_view::canvas_press(&a, &l, x, y));
    on_edit!(on_map_canvas_move, |a, l, x, y| mapping_view::canvas_move(&a, &l, x, y));
    {
        let link = link.clone();
        app.on_map_release(move || mapping_view::release(&link));
    }
    // séquenceur à pas
    on_edit!(on_seq_add_pattern, |a, l| show_view::seq_add_pattern(&a, &l));
    on_edit!(on_seq_set_steps, |a, l, id, n| show_view::seq_set_steps(&a, &l, &id, n.max(0) as u32));
    on_edit!(on_seq_set_bars, |a, l, id, n| show_view::seq_set_bars(&a, &l, &id, n.max(0) as u32));
    on_edit!(on_seq_toggle_step, |a, l, id, r, i| show_view::seq_toggle_step(&a, &l, &id, r.max(0) as usize, i.max(0) as usize));
    on_edit!(on_seq_add_row, |a, l, id| show_view::seq_add_row(&a, &l, &id));
    on_edit!(on_seq_row_color, |a, l, id, r| show_view::seq_row_color(&a, &l, &id, r.max(0) as usize));
    on_edit!(on_seq_row_mode, |a, l, id, r| show_view::seq_row_mode(&a, &l, &id, r.max(0) as usize));
    on_edit!(on_seq_delete_row, |a, l, id, r| show_view::seq_delete_row(&a, &l, &id, r.max(0) as usize));
    on_edit!(on_seq_place, |a, l, id| if let Err(e) = show_view::seq_place(&a, &l, &id) {
        a.set_engine_error(e.into());
    });
    {
        let weak = app.as_weak();
        app.on_save_show(move || {
            if let (Err(e), Some(app)) = (show_view::save(), weak.upgrade()) {
                app.set_engine_error(e.into());
            }
        });
    }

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
    app.on_sim_preset(|n| simulator::preset(&n));
    let sim_timer = slint::Timer::default();
    {
        let weak = app.as_weak();
        sim_timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(33), move || {
            if let Some(app) = weak.upgrade() {
                simulator::tick(&app);
            }
        });
    }

    app.run()
}
