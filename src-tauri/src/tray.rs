use crate::windows;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::{ProgressBarState, ProgressBarStatus};
use tauri::{AppHandle, Manager};
use velocity_core::engine::Engine;
use velocity_core::models::TaskStatus;

pub fn setup_tray(app: &AppHandle) -> Result<(), tauri::Error> {
    let show_i = MenuItem::with_id(app, "show", "Show VelocityDM", true, None::<&str>)?;
    let add_i = MenuItem::with_id(app, "add_url", "Add URL...", true, None::<&str>)?;
    let basket_i = MenuItem::with_id(app, "drop_basket", "Toggle Drop Basket", true, None::<&str>)?;
    let pause_i = MenuItem::with_id(app, "pause_all", "Pause All Downloads", true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "quit", "Exit VelocityDM", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_i, &add_i, &basket_i, &pause_i, &quit_i])?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("VelocityDM — High-Speed Download Manager")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => windows::show_main(app),
            "add_url" => {
                let handle = app.clone();
                std::thread::spawn(move || {
                    let _ = windows::open_file_info(&handle, None, None);
                });
            }
            "drop_basket" => {
                let handle = app.clone();
                std::thread::spawn(move || {
                    let _ = windows::toggle_drop_basket(&handle);
                });
            }
            "pause_all" => {
                if let Some(engine) = app.try_state::<Arc<Engine>>() {
                    let eng = Arc::clone(engine.inner());
                    tauri::async_runtime::spawn(async move {
                        let _ = eng.pause_all().await;
                    });
                }
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                windows::show_main(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

pub fn update_taskbar_progress(app: &AppHandle, engine: &Engine) {
    let Some(main_win) = app.get_webview_window("main") else {
        return;
    };
    let Ok(tasks) = engine.list_tasks() else {
        return;
    };

    let active: Vec<_> = tasks
        .iter()
        .filter(|t| t.status == TaskStatus::Running)
        .collect();

    if active.is_empty() {
        let paused_with_progress: Vec<_> = tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Paused && t.downloaded_bytes > 0)
            .collect();
        let state = if let Some(p) = paused_with_progress.first() {
            let pct = p
                .total_size
                .filter(|&s| s > 0)
                .map(|s| ((p.downloaded_bytes as f64 / s as f64) * 100.0).round() as u64);
            ProgressBarState {
                status: Some(ProgressBarStatus::Paused),
                progress: pct.map(|v| v.min(100)),
            }
        } else if tasks.iter().any(|t| t.status == TaskStatus::Failed) {
            ProgressBarState {
                status: Some(ProgressBarStatus::Error),
                progress: Some(100),
            }
        } else {
            ProgressBarState {
                status: Some(ProgressBarStatus::None),
                progress: None,
            }
        };
        let _ = main_win.set_progress_bar(state);
        return;
    }

    let mut total_size: u64 = 0;
    let mut total_done: u64 = 0;
    let mut known_all = true;

    for t in &active {
        if let Some(sz) = t.total_size.filter(|&s| s > 0) {
            total_size += sz;
            total_done += t.downloaded_bytes.min(sz);
        } else {
            known_all = false;
        }
    }

    let state = if known_all && total_size > 0 {
        let pct = ((total_done as f64 / total_size as f64) * 100.0).round() as u64;
        ProgressBarState {
            status: Some(ProgressBarStatus::Normal),
            progress: Some(pct.min(100)),
        }
    } else {
        ProgressBarState {
            status: Some(ProgressBarStatus::Indeterminate),
            progress: None,
        }
    };
    let _ = main_win.set_progress_bar(state);
}
