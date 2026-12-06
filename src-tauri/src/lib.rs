mod commands;
mod tray;
mod windows;

use std::sync::Arc;
use tauri::{Emitter, Manager, RunEvent};
use velocity_core::engine::Engine;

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

            // Forward core EngineEvents to all Tauri windows + sync Windows Taskbar progress
            let app_handle = app.handle().clone();
            let engine_for_events = Arc::clone(&engine);
            let mut rx = engine.subscribe();
            tauri::async_runtime::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(event) => {
                            let _ = app_handle.emit("engine-event", &event);
                            tray::update_taskbar_progress(&app_handle, &engine_for_events);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::probe_url,
            commands::add_task,
            commands::list_tasks,
            commands::get_task,
            commands::list_categories,
            commands::resolve_category_folder,
            commands::list_recent_folders,
            commands::start_task,
            commands::pause_task,
            commands::pause_all,
            commands::remove_task,
            commands::verify_checksum,
            commands::relink_task,
            commands::get_settings,
            commands::save_settings,
            commands::open_file,
            commands::reveal_in_explorer,
            commands::open_file_info_window,
            commands::open_progress_window,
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
