//! Joshua+ application (desktop and phone): Tauri shell around `joshua-core` and
//! `joshua-engine`.
#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod backfill;
#[cfg(desktop)]
mod balance;
mod camera;
mod catalog;
mod commands;
mod desktop_entry;
mod devices;
mod error;
mod film_video;
mod guide;
mod inbox;
mod jobs;
#[cfg(desktop)]
mod level;
mod library;
mod limits;
#[cfg(desktop)]
mod lyrics_lookup;
mod microphone;
mod mix;
mod mix_export;
mod mp4_priming;
mod native;
mod phone;
mod phone_player;
mod player;
mod practice;
mod recorder;
mod settings;
mod state;
mod storage;
mod takes;
mod ticker;
mod updates;
mod video;
mod watchdog;

use tauri::Manager;

use crate::jobs::JobQueue;
use crate::state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(mobile)]
    let builder = builder.plugin(joshua_phone::init());
    let log = tauri_plugin_log::Builder::default();
    // On a phone the lines come without a time.
    #[cfg(mobile)]
    let log = log.format(|out, message, record| {
        let now = tauri_plugin_log::TimezoneStrategy::UseLocal.get_now();
        let (h, m, s, ms) = (now.hour(), now.minute(), now.second(), now.millisecond());
        out.finish(format_args!("{h:02}:{m:02}:{s:02}.{ms:03} [{}] {message}", record.target()));
    });
    let result = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            log.level(if cfg!(debug_assertions) { log::LevelFilter::Debug } else { log::LevelFilter::Info }).build(),
        )
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let models_dir = app.path().app_data_dir()?.join("models");
            let handle = app.handle().clone();
            let phone = phone::is_phone(&handle);
            app.manage(AppState::new(config_dir.join("settings.json"), models_dir, JobQueue::default(), phone));
            let state = app.state::<AppState>();
            if phone {
                if let Err(e) = state.open_phone_library(&phone::library_dir(&handle)?) {
                    log::error!("could not open the library: {e}");
                }
                phone::clear_exports(&state);
                takes::recover(&handle);
                state.jobs.start_worker(handle.clone());
                state.jobs.start_separation_worker(handle.clone());
                inbox::start(handle.clone());
                phone_player::start(handle.clone());
                ticker::start(handle);
                return Ok(());
            }
            // An AppImage that was moved keeps a working menu entry.
            if let (Some(dirs), Some((image, appdir))) =
                (desktop_entry::Dirs::for_user(), desktop_entry::running_appimage())
                && let Err(e) = desktop_entry::follow_move(&dirs, &image, appdir.as_deref())
            {
                log::warn!("could not update the menu entry: {e}");
            }
            state.start_engine();
            devices::restart_inputs(&state);
            devices::connect_midi(&handle);
            state.jobs.start_worker(handle.clone());
            inbox::start(handle.clone());
            backfill::start(handle.clone());
            #[cfg(desktop)]
            lyrics_lookup::start_prefetch(handle.clone());
            watchdog::start(handle.clone());
            ticker::start(handle);
            Ok(())
        })
        // The video studio needs the webcam; the microphone is never needed
        // (audio comes from the mixer), and nothing else is granted.
        .on_permission_request(|_, kind| match kind {
            tauri::webview::PermissionKind::Camera => tauri::webview::PermissionResponse::Allow,
            _ => tauri::webview::PermissionResponse::Deny,
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                ticker::flush_dirty(&window.state::<AppState>());
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::set_locale,
            commands::set_separator,
            commands::set_workspace,
            commands::list_songs,
            commands::rename_song,
            commands::import_files,
            phone::import_picked,
            phone::separate_song,
            phone::free_song_space,
            phone::share_export,
            phone::song_loudness,
            catalog::add_catalog_folder,
            catalog::list_catalog,
            catalog::rescan_catalog_folder,
            catalog::remove_catalog_folder,
            catalog::import_catalog_song,
            phone_player::set_play_queue,
            practice::set_practice,
            camera::open_camera,
            camera::close_camera,
            camera::watch_export,
            camera::remove_take_film,
            film_video::open_film,
            film_video::film_still,
            film_video::export_take_video,
            film_video::cancel_take_video,
            microphone::open_microphone,
            microphone::close_microphone,
            microphone::choose_input,
            microphone::choose_channels,
            phone_player::current_song,
            commands::cancel_job,
            commands::delete_song,
            commands::load_song,
            commands::play,
            commands::pause,
            commands::seek,
            commands::set_loop,
            commands::update_track,
            commands::update_metronome,
            commands::edit_tempo,
            commands::forget_typed_bpm,
            commands::reanalyze_tempo,
            commands::update_song_bus,
            commands::set_master_gain,
            commands::list_output_devices,
            commands::set_output_device,
            commands::list_folders,
            commands::create_folder,
            commands::update_folder,
            commands::delete_folder,
            commands::move_song,
            commands::reorder_folder,
            commands::download_model,
            #[cfg(desktop)]
            commands::set_cloud_key,
            #[cfg(desktop)]
            commands::clear_cloud_key,
            devices::list_audio_inputs,
            devices::get_inputs,
            devices::add_audio_input,
            devices::remove_audio_input,
            devices::update_audio_input,
            devices::get_drums,
            devices::set_midi_port,
            devices::set_drum_brand,
            devices::drum_learn,
            commands::start_recording,
            commands::stop_recording,
            commands::update_take,
            takes::start_take,
            takes::stop_take,
            takes::list_takes,
            takes::use_take,
            takes::rename_take,
            takes::shift_take,
            takes::remove_take,
            takes::get_left_recordings,
            takes::save_left_recording,
            takes::discard_recording,
            mix::reset_mix,
            #[cfg(desktop)]
            balance::auto_balance,
            #[cfg(desktop)]
            level::level_takes,
            #[cfg(desktop)]
            balance::match_tone,
            guide::get_lyrics,
            guide::set_lyrics,
            guide::set_lyrics_offset,
            guide::get_chords,
            commands::set_record_offset,
            mix_export::export_mix,
            mix_export::mix_sound_begin,
            mix_export::mix_sound_read,
            commands::reveal_export,
            commands::list_exports,
            commands::open_export,
            commands::open_export_dir,
            commands::desktop_entry_status,
            commands::set_desktop_entry,
            commands::check_for_update,
            commands::skip_update,
            commands::set_update_check,
            commands::set_auto_balance,
            commands::set_stem_format,
            storage::get_wav_stems,
            storage::convert_wav_stems,
            #[cfg(desktop)]
            lyrics_lookup::set_lyrics_auto,
            commands::set_export_dir,
            video::render_clip_audio,
            video::video_save_begin,
            video::video_save_chunk,
            video::video_save_end,
            video::clip_save_begin,
            video::clip_save_end,
            video::clip_load,
            video::clip_read,
            video::clip_mark_exported,
        ])
        .run(tauri::generate_context!());
    if let Err(e) = result {
        eprintln!("Joshua+ failed to start: {e}");
        std::process::exit(1);
    }
}
