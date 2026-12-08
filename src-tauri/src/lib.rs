mod commands;
mod tray;
mod windows;

use std::sync::Arc;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};
use velocity_core::engine::Engine;
use velocity_core::events::EngineEvent;
use velocity_core::models::PostQueueAction;
use velocity_core::platform::execute_os_power_action;

pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "velocity_core=info,velocity_dm=info".into()),
        )
        .try_init();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            windows::show_main(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("unable to resolve app_data_dir");
            let engine = Engine::open(data_dir).expect("failed to initialize VelocityDM engine");
            app.manage(Arc::clone(&engine));

            if let Err(err) = tray::setup_tray(app.handle()) {
                tracing::warn!("Tray icon setup failed: {err}");
            }

            // Start Local WebSocket BrowserBridge + Scheduler on Tauri's Tokio runtime
            let engine_bg = Arc::clone(&engine);
            tauri::async_runtime::spawn(async move {
                engine_bg.start_background_services().await;
            });

            // Forward core EngineEvents to all Tauri windows + sync Taskbar & Post-Queue Actions
            let app_handle = app.handle().clone();
            let engine_for_events = Arc::clone(&engine);
            let mut rx = engine.subscribe();
            tauri::async_runtime::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(event) => {
                            if let EngineEvent::PostQueueActionTriggered { action, .. } = &event {
                                match action {
                                    PostQueueAction::ExitApp => app_handle.exit(0),
                                    PostQueueAction::Sleep
                                    | PostQueueAction::Hibernate
                                    | PostQueueAction::Shutdown => {
                                        let _ = execute_os_power_action(*action);
                                    }
                                    PostQueueAction::None => {}
                                }
                            }
                            let _ = app_handle.emit("engine-event", &event);
                            tray::update_taskbar_progress(&app_handle, &engine_for_events);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            });

            // Minimize main window to tray instead of destroying it when enabled in settings
            if let Some(main_win) = app.get_webview_window("main") {
                let win_clone = main_win.clone();
                let eng_close = Arc::clone(&engine);
                main_win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        let hide_to_tray = eng_close
                            .get_settings()
                            .map(|s| s.minimize_to_tray_on_close)
                            .unwrap_or(true);
                        if hide_to_tray {
                            api.prevent_close();
                            let _ = win_clone.hide();
                        }
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::probe_url,
            commands::add_task,
            commands::add_batch_tasks,
            commands::list_tasks,
            commands::get_task,
            commands::list_categories,
            commands::upsert_category,
            commands::list_queues,
            commands::upsert_queue,
            commands::delete_queue,
            commands::start_queue,
            commands::stop_queue,
            commands::set_task_queue,
            commands::set_task_speed_limit,
            commands::set_global_speed_limit,
            commands::get_bridge_status,
            commands::set_relink_capture_task,
            commands::resolve_category_folder,
            commands::list_recent_folders,
            commands::start_task,
            commands::pause_task,
            commands::pause_all,
            commands::remove_task,
            commands::verify_checksum,
            commands::rescan_task_security,
            commands::get_toolchain_status,
            commands::install_ytdlp,
            commands::relink_task,
            commands::get_settings,
            commands::save_settings,
            commands::open_file,
            commands::reveal_in_explorer,
            commands::open_file_info_window,
            commands::open_progress_window,
            commands::toggle_drop_basket_window,
            commands::lookup_spotify_preview,
            commands::inspect_instagram_grid,
            commands::open_search_in_browser,
        ])
        .build(tauri::generate_context!())
        .expect("error while building VelocityDM");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            if let Some(engine) = app_handle.try_state::<Arc<Engine>>() {
                let eng = Arc::clone(engine.inner());
                tauri::async_runtime::block_on(eng.shutdown());
            }
        }
    });
}
