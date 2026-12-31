pub mod commands;
pub mod dashboards;
pub mod discovery;
pub mod error;
pub mod models;
pub mod processes;
pub mod providers;
pub mod security;
pub mod services;
pub mod storage;
pub mod util;
#[cfg(windows)]
pub mod winapi;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, RunEvent};

use commands::{show_window, AppState};
use dashboards::DashboardManager;
use discovery::DiscoveryEngine;
use models::{DiscoveryEventReason, Settings, EVENT_REFRESH_REQUESTED};
use processes::ProcessSampler;
use providers::ProviderManager;
use services::{ManagedManager, TauriManagedHost};
use storage::Store;

static LOG_GUARD: OnceLock<tracing_appender::non_blocking::WorkerGuard> = OnceLock::new();
static EXIT_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        // Single-instance must be the first plugin so a second launch cannot
        // construct a second application state before being redirected.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_window(app);
            let _ = app.emit(EVENT_REFRESH_REQUESTED, ());
        }))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let app_handle = app.handle().clone();
            let data_dir = app_handle
                .path()
                .app_data_dir()
                .map_err(|error| format!("Unable to resolve LocalDock data directory: {error}"))?;
            std::fs::create_dir_all(&data_dir)?;
            let log_dir = app_handle
                .path()
                .app_log_dir()
                .map_err(|error| format!("Unable to resolve LocalDock log directory: {error}"))?;
            std::fs::create_dir_all(&log_dir)?;
            init_logging(&log_dir);

            let store = Arc::new(Store::open(&data_dir.join("localdock.sqlite3"))?);
            let settings = Arc::new(RwLock::new(store.load_settings().unwrap_or_else(|error| {
                tracing::error!(%error, "unable to load settings; using defaults");
                Settings::default()
            })));
            let sampler = Arc::new(Mutex::new(ProcessSampler::new()));
            let managed = ManagedManager::new(
                Arc::new(TauriManagedHost::new(
                    app_handle.clone(),
                    Some(log_dir.join("managed")),
                )),
                store.clone(),
                settings.clone(),
            );
            let providers = Arc::new(tokio::sync::Mutex::new(ProviderManager::new()));
            let engine = DiscoveryEngine::new(
                app_handle.clone(),
                settings.clone(),
                sampler.clone(),
                store.clone(),
                managed.clone(),
                providers.clone(),
            );
            let dashboards = DashboardManager::new(app_handle.clone(), settings.clone());

            let state = AppState {
                app: app_handle.clone(),
                store,
                settings: settings.clone(),
                sampler,
                managed,
                engine: engine.clone(),
                dashboards,
                providers,
            };
            app.manage(state);
            setup_tray(app)?;

            if settings
                .read()
                .map(|settings| settings.start_minimized)
                .unwrap_or(false)
            {
                if let Some(window) = app_handle.get_webview_window("main") {
                    let _ = window.hide();
                }
            }

            {
                let engine = engine.clone();
                let settings = settings.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    engine.scan(DiscoveryEventReason::Startup, true).await;
                    loop {
                        let seconds = settings
                            .read()
                            .map(|settings| settings.refresh_interval_seconds)
                            .unwrap_or(6)
                            .clamp(2, 120);
                        tokio::time::sleep(Duration::from_secs(seconds)).await;
                        engine.scan(DiscoveryEventReason::Timer, false).await;
                    }
                });
            }
            {
                let managed = app.state::<AppState>().managed.clone();
                let settings = settings.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(1200)).await;
                    if settings
                        .read()
                        .map(|settings| settings.auto_start_managed)
                        .unwrap_or(false)
                    {
                        managed.start_auto_services().await;
                    }
                });
            }

            tracing::info!(
                version = env!("CARGO_PKG_VERSION"),
                data_dir = %data_dir.display(),
                log_dir = %log_dir.display(),
                "LocalDock started"
            );
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let close_to_tray = app
                    .state::<AppState>()
                    .settings
                    .read()
                    .map(|settings| settings.close_to_tray)
                    .unwrap_or(true);
                if close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap,
            commands::get_discovery_snapshot,
            commands::refresh_discovery,
            commands::get_providers,
            commands::get_processes,
            commands::get_process_details,
            commands::stop_process,
            commands::force_stop_process,
            commands::open_process_location,
            commands::get_settings,
            commands::update_settings,
            commands::set_service_metadata,
            commands::clear_service_metadata,
            commands::list_managed_services,
            commands::create_managed_service,
            commands::update_managed_service,
            commands::delete_managed_service,
            commands::start_managed_service,
            commands::stop_managed_service,
            commands::restart_managed_service,
            commands::start_all_managed_services,
            commands::stop_all_managed_services,
            commands::start_managed_group,
            commands::stop_managed_group,
            commands::rename_managed_group,
            commands::export_managed_services,
            commands::import_managed_services,
            commands::get_managed_logs,
            commands::get_all_managed_logs,
            commands::export_managed_logs,
            commands::clear_managed_logs,
            commands::get_docker_containers,
            commands::docker_container_action,
            commands::get_docker_logs,
            commands::get_wsl_distributions,
            commands::open_dashboard,
            commands::set_dashboard_bounds,
            commands::set_dashboard_visible,
            commands::navigate_dashboard,
            commands::reload_dashboard,
            commands::dashboard_history,
            commands::set_dashboard_zoom,
            commands::close_dashboard,
            commands::list_dashboard_sessions,
            commands::open_external_url,
            commands::show_main_window,
            commands::report_client_error,
        ])
        .build(tauri::generate_context!())
        .expect("error while building LocalDock");

    app.run(|app_handle, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            // Managed processes were launched by LocalDock; stop them gracefully
            // before the application exits. The exit `begin_shutdown` requests
            // afterwards arrives with `EXIT_IN_PROGRESS` already set, so that one
            // is let through.
            if !EXIT_IN_PROGRESS.load(Ordering::SeqCst) {
                api.prevent_exit();
                begin_shutdown(app_handle);
            }
        }
    });
}

/// Stop every managed service gracefully and then exit.
///
/// Both the tray Quit item and the runtime exit request go through this path.
/// Calling `AppHandle::exit` directly skips the `ExitRequested` cleanup, which
/// left managed child processes running after LocalDock itself had quit.
fn begin_shutdown(app: &tauri::AppHandle) {
    if EXIT_IN_PROGRESS.swap(true, Ordering::SeqCst) {
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let managed = handle.state::<AppState>().managed.clone();
        let results = managed.stop_all().await;
        let failures = results.iter().filter(|result| result.is_err()).count();
        if failures > 0 {
            tracing::warn!(
                failures,
                total = results.len(),
                "some managed services did not stop before exit"
            );
        } else {
            tracing::info!(
                total = results.len(),
                "managed services stopped before exit"
            );
        }
        handle.exit(0);
    });
}

fn init_logging(log_dir: &std::path::Path) {
    let appender = tracing_appender::rolling::daily(log_dir, "localdock.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let _ = LOG_GUARD.set(guard);
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("localdock=info,tauri=warn"));
    let result = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .with_target(true)
        .try_init();
    if result.is_err() {
        // A subscriber from a test harness or development trace is fine.
        eprintln!("LocalDock logging subscriber was already initialized");
    }
}

fn setup_tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let show = MenuItem::with_id(app, "show", "Open LocalDock", true, None::<&str>)?;
    let refresh = MenuItem::with_id(app, "refresh", "Refresh services", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit LocalDock", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &refresh, &separator, &quit])?;
    let mut builder = TrayIconBuilder::with_id("localdock-tray")
        .tooltip("LocalDock — localhost service manager")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_window(app),
            "refresh" => {
                let engine = app.state::<AppState>().engine.clone();
                tauri::async_runtime::spawn(async move {
                    engine.scan(DiscoveryEventReason::Manual, true).await;
                });
                let _ = app.emit(EVENT_REFRESH_REQUESTED, ());
            }
            "quit" => begin_shutdown(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}
