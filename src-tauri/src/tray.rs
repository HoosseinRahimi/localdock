//! System tray: global actions plus one Start/Stop pair per managed group.
//!
//! The menu is rebuilt every time managed services change, so a group added in
//! the UI is reachable from the tray immediately and a group that disappears
//! cannot leave a stale action behind.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::commands::{show_window, AppState};
use crate::models::{DiscoveryEventReason, ManagedService, ManagedState, EVENT_REFRESH_REQUESTED};
use crate::util::stable_hash;

const TRAY_ID: &str = "localdock-tray";
const GROUP_START_PREFIX: &str = "group-start:";
const GROUP_STOP_PREFIX: &str = "group-stop:";

/// One managed group as the tray presents it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupSummary {
    pub name: String,
    pub total: usize,
    pub running: usize,
}

/// Groups of managed services ordered by name. A definition without a group
/// label is not a group and never appears here.
pub fn summarize_groups(services: &[ManagedService]) -> Vec<GroupSummary> {
    let mut groups: BTreeMap<String, GroupSummary> = BTreeMap::new();
    for service in services {
        let Some(name) = service
            .definition
            .group
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let entry = groups
            .entry(name.to_ascii_lowercase())
            .or_insert_with(|| GroupSummary {
                name: name.to_string(),
                total: 0,
                running: 0,
            });
        entry.total += 1;
        if service.runtime.state == ManagedState::Running {
            entry.running += 1;
        }
    }
    groups.into_values().collect()
}

/// Menu item ids embed a hash instead of the raw label so a group name that
/// contains separators cannot be confused with a global action id.
fn group_menu_id(prefix: &str, name: &str) -> String {
    format!("{prefix}{}", stable_hash(&name.to_ascii_lowercase()))
}

fn groups_state() -> &'static Mutex<Vec<GroupSummary>> {
    static GROUPS: OnceLock<Mutex<Vec<GroupSummary>>> = OnceLock::new();
    GROUPS.get_or_init(|| Mutex::new(Vec::new()))
}

/// The group a menu id refers to, from the snapshot taken when the menu was built.
fn group_for_menu_id(id: &str, prefix: &str) -> Option<(String, Vec<GroupSummary>)> {
    let hash = id.strip_prefix(prefix)?;
    let groups = groups_state()
        .lock()
        .map(|groups| groups.clone())
        .ok()?;
    let name = groups
        .iter()
        .find(|group| stable_hash(&group.name.to_ascii_lowercase()) == hash)
        .map(|group| group.name.clone())?;
    Some((name, groups))
}

fn build_menu(app: &AppHandle, groups: &[GroupSummary]) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;
    let show = MenuItem::with_id(app, "show", "Open LocalDock", true, None::<&str>)?;
    let refresh = MenuItem::with_id(app, "refresh", "Refresh services", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit LocalDock", true, None::<&str>)?;
    menu.append(&show)?;
    menu.append(&refresh)?;
    if !groups.is_empty() {
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        let group_root = Submenu::new(app, "Managed groups", true)?;
        for group in groups {
            let label = format!("{} ({}/{})", group.name, group.running, group.total);
            let root = Submenu::new(app, label, true)?;
            let start = MenuItem::with_id(
                app,
                group_menu_id(GROUP_START_PREFIX, &group.name),
                "Start group",
                group.running < group.total,
                None::<&str>,
            )?;
            let stop = MenuItem::with_id(
                app,
                group_menu_id(GROUP_STOP_PREFIX, &group.name),
                "Stop group",
                group.running > 0,
                None::<&str>,
            )?;
            root.append(&start)?;
            root.append(&stop)?;
            group_root.append(&root)?;
        }
        menu.append(&group_root)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&quit)?;
    Ok(menu)
}

pub fn setup(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let services = app.state::<AppState>().managed.snapshot();
    let groups = summarize_groups(&services);
    if let Ok(mut state) = groups_state().lock() {
        *state = groups.clone();
    }
    let menu = build_menu(app.handle(), &groups)?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("LocalDock — localhost service manager")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| handle_menu_event(app, event.id.as_ref()))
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

fn handle_menu_event(app: &AppHandle, id: &str) {
    match id {
        "show" => show_window(app),
        "refresh" => {
            let engine = app.state::<AppState>().engine.clone();
            tauri::async_runtime::spawn(async move {
                engine.scan(DiscoveryEventReason::Manual, true).await;
            });
            let _ = app.emit(EVENT_REFRESH_REQUESTED, ());
        }
        "quit" => crate::begin_shutdown(app),
        _ => {
            if let Some((group, groups)) = group_for_menu_id(id, GROUP_START_PREFIX) {
                run_group_action(app, group, groups, true);
            } else if let Some((group, groups)) = group_for_menu_id(id, GROUP_STOP_PREFIX) {
                run_group_action(app, group, groups, false);
            }
        }
    }
}

fn run_group_action(app: &AppHandle, group: String, groups: Vec<GroupSummary>, start: bool) {
    if let Some(summary) = groups.iter().find(|summary| summary.name == group) {
        // Nothing to do: everything is already running, or nothing is.
        if (start && summary.running == summary.total) || (!start && summary.running == 0) {
            return;
        }
    }
    let managed = app.state::<AppState>().managed.clone();
    tauri::async_runtime::spawn(async move {
        let results = if start {
            managed.start_group(&group).await
        } else {
            managed.stop_group(&group).await
        };
        let failures = results.iter().filter(|result| result.is_err()).count();
        if failures > 0 {
            tracing::warn!(
                group = %group,
                failures,
                total = results.len(),
                "tray group action partially failed"
            );
        }
    });
}

/// Rebuild the tray menu from the current managed snapshot. Called on every
/// managed update and safe to call from any thread.
pub fn refresh(app: &AppHandle, services: &[ManagedService]) {
    let groups = summarize_groups(services);
    if let Ok(mut state) = groups_state().lock() {
        *state = groups.clone();
    }
    let app_for_menu = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(tray) = app_for_menu.tray_by_id(TRAY_ID) else {
            return;
        };
        match build_menu(&app_for_menu, &groups) {
            Ok(menu) => {
                if let Err(error) = tray.set_menu(Some(menu)) {
                    tracing::warn!(%error, "unable to install the rebuilt tray menu");
                }
            }
            Err(error) => tracing::warn!(%error, "unable to rebuild the tray menu"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ManagedRuntime, ManagedServiceDefinition};

    fn service(name: &str, group: Option<&str>, running: bool) -> ManagedService {
        ManagedService {
            definition: ManagedServiceDefinition {
                id: format!("id-{name}"),
                name: name.into(),
                project_directory: None,
                executable: "node.exe".into(),
                arguments: vec![],
                environment: vec![],
                working_directory: None,
                expected_port: None,
                health_check_url: None,
                startup_dependencies: vec![],
                startup_timeout_secs: 30,
                shutdown_strategy: crate::models::ShutdownStrategy::WindowClose,
                auto_start: false,
                group: group.map(str::to_string),
                restart_policy: crate::models::RestartPolicy::Never,
                max_restart_attempts: 3,
                created_at: "2026-01-01T00:00:00Z".into(),
                updated_at: "2026-01-01T00:00:00Z".into(),
            },
            runtime: ManagedRuntime {
                state: if running {
                    ManagedState::Running
                } else {
                    ManagedState::Stopped
                },
                ..ManagedRuntime::default()
            },
        }
    }

    #[test]
    fn groups_are_sorted_and_counted() {
        let services = vec![
            service("api", Some("Shop"), true),
            service("web", Some("shop"), false),
            service("cache", Some(" Infra "), true),
            service("loose", None, true),
            service("blank", Some("   "), false),
        ];
        let groups = summarize_groups(&services);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].name, "Infra");
        assert_eq!(groups[0].total, 1);
        assert_eq!(groups[0].running, 1);
        // Group matching is case-insensitive but keeps the display label.
        assert_eq!(groups[1].name, "Shop");
        assert_eq!(groups[1].total, 2);
        assert_eq!(groups[1].running, 1);
    }

    #[test]
    fn group_menu_ids_are_stable_and_disjoint() {
        let start = group_menu_id(GROUP_START_PREFIX, "Shop");
        let stop = group_menu_id(GROUP_STOP_PREFIX, "Shop");
        assert_eq!(start, group_menu_id(GROUP_START_PREFIX, "shop"));
        assert_ne!(start, stop);
        assert!(start.starts_with(GROUP_START_PREFIX));
    }

    #[test]
    fn global_action_ids_do_not_collide_with_group_ids() {
        for id in ["show", "refresh", "quit"] {
            assert!(group_for_menu_id(id, GROUP_START_PREFIX).is_none());
            assert!(group_for_menu_id(id, GROUP_STOP_PREFIX).is_none());
        }
        assert!(group_for_menu_id("group-start:unknown", GROUP_START_PREFIX).is_none());
    }
}
