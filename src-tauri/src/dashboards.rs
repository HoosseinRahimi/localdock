use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use serde::Serialize;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, Position, Size, WebviewUrl};

use crate::error::{ApiError, ApiResult};
use crate::models::{DashboardBounds, DashboardSession, Settings};
use crate::security::validate_dashboard_url;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionInfo {
    label: String,
    url: String,
    created_at: String,
}

/// Owns native WebView2 dashboard surfaces. These are deliberately separate
/// webviews from the privileged LocalDock shell: they are not listed in any
/// Tauri capability and therefore cannot invoke LocalDock IPC commands.
pub struct DashboardManager {
    app: AppHandle,
    settings: Arc<RwLock<Settings>>,
    sessions: Mutex<HashMap<String, SessionInfo>>,
}

impl DashboardManager {
    pub fn new(app: AppHandle, settings: Arc<RwLock<Settings>>) -> Arc<Self> {
        Arc::new(Self {
            app,
            settings,
            sessions: Mutex::new(HashMap::new()),
        })
    }

    pub fn open(
        &self,
        label: &str,
        url: &str,
        bounds: &DashboardBounds,
    ) -> ApiResult<DashboardSession> {
        validate_label(label)?;
        validate_bounds(bounds)?;
        let settings = self
            .settings
            .read()
            .map(|settings| settings.clone())
            .unwrap_or_default();
        let parsed = validate_dashboard_url(url, &settings)?;
        if let Ok(sessions) = self.sessions.lock() {
            if !sessions.contains_key(label)
                && sessions.len() >= settings.dashboard_max_tabs as usize
            {
                return Err(ApiError::new(
                    "tab_limit_reached",
                    format!(
                        "The maximum of {} embedded dashboard tabs is open. Close a tab before opening another.",
                        settings.dashboard_max_tabs
                    ),
                ));
            }
        }
        if let Some(existing) = self.app.get_webview(label) {
            self.apply_bounds(&existing, bounds)?;
            existing.show().map_err(webview_error)?;
            if existing
                .url()
                .map(|current| current.as_str() != parsed.as_str())
                .unwrap_or(true)
            {
                existing.navigate(parsed.clone()).map_err(webview_error)?;
            }
            if let Ok(mut sessions) = self.sessions.lock() {
                match sessions.get_mut(label) {
                    Some(info) => info.url = parsed.to_string(),
                    None => {
                        // Recover a session left over from a frontend reload.
                        sessions.insert(
                            label.to_string(),
                            SessionInfo {
                                label: label.to_string(),
                                url: parsed.to_string(),
                                created_at: crate::util::now_rfc3339(),
                            },
                        );
                    }
                }
            }
            return Ok(DashboardSession {
                label: label.into(),
                url: parsed.to_string(),
            });
        }
        let window = self
            .app
            .get_window("main")
            .ok_or_else(|| ApiError::internal("The main LocalDock window is unavailable."))?;
        let settings_for_navigation = self.settings.clone();
        let builder =
            tauri::webview::WebviewBuilder::new(label, WebviewUrl::External(parsed.clone()))
                .on_navigation(move |candidate| {
                    let settings = settings_for_navigation
                        .read()
                        .map(|settings| settings.clone())
                        .unwrap_or_default();
                    match crate::security::validate_parsed_url(candidate, &settings) {
                        Ok(_) => true,
                        Err(error) => {
                            tracing::warn!(
                                origin = %crate::security::origin_of(candidate),
                                %error,
                                "blocked embedded dashboard navigation by origin policy"
                            );
                            false
                        }
                    }
                });
        let webview = window
            .add_child(
                builder,
                LogicalPosition::new(bounds.x, bounds.y),
                LogicalSize::new(bounds.width, bounds.height),
            )
            .map_err(webview_error)?;
        webview.show().map_err(webview_error)?;
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.insert(
                label.to_string(),
                SessionInfo {
                    label: label.to_string(),
                    url: parsed.to_string(),
                    created_at: crate::util::now_rfc3339(),
                },
            );
        }
        Ok(DashboardSession {
            label: label.into(),
            url: parsed.to_string(),
        })
    }

    pub fn set_bounds(&self, label: &str, bounds: &DashboardBounds) -> ApiResult<()> {
        validate_label(label)?;
        validate_bounds(bounds)?;
        let webview = self
            .app
            .get_webview(label)
            .ok_or_else(|| ApiError::not_found("Dashboard tab was not found."))?;
        self.apply_bounds(&webview, bounds)
    }

    fn apply_bounds(&self, webview: &tauri::Webview, bounds: &DashboardBounds) -> ApiResult<()> {
        webview
            .set_position(Position::Logical(LogicalPosition::new(bounds.x, bounds.y)))
            .map_err(webview_error)?;
        webview
            .set_size(Size::Logical(LogicalSize::new(bounds.width, bounds.height)))
            .map_err(webview_error)?;
        Ok(())
    }

    pub fn set_visible(&self, label: &str, visible: bool) -> ApiResult<()> {
        validate_label(label)?;
        let webview = self
            .app
            .get_webview(label)
            .ok_or_else(|| ApiError::not_found("Dashboard tab was not found."))?;
        if visible {
            webview.show().map_err(webview_error)
        } else {
            webview.hide().map_err(webview_error)
        }
    }

    pub fn navigate(&self, label: &str, url: &str) -> ApiResult<DashboardSession> {
        validate_label(label)?;
        let settings = self
            .settings
            .read()
            .map(|settings| settings.clone())
            .unwrap_or_default();
        let parsed = validate_dashboard_url(url, &settings)?;
        let webview = self
            .app
            .get_webview(label)
            .ok_or_else(|| ApiError::not_found("Dashboard tab was not found."))?;
        webview.navigate(parsed.clone()).map_err(webview_error)?;
        if let Ok(mut sessions) = self.sessions.lock() {
            if let Some(info) = sessions.get_mut(label) {
                info.url = parsed.to_string();
            }
        }
        Ok(DashboardSession {
            label: label.into(),
            url: parsed.to_string(),
        })
    }

    pub fn reload(&self, label: &str) -> ApiResult<()> {
        validate_label(label)?;
        let webview = self
            .app
            .get_webview(label)
            .ok_or_else(|| ApiError::not_found("Dashboard tab was not found."))?;
        webview.reload().map_err(webview_error)
    }

    pub fn history(&self, label: &str, direction: &str) -> ApiResult<()> {
        validate_label(label)?;
        let webview = self
            .app
            .get_webview(label)
            .ok_or_else(|| ApiError::not_found("Dashboard tab was not found."))?;
        let script = match direction {
            "back" => "window.history.back();",
            "forward" => "window.history.forward();",
            _ => {
                return Err(ApiError::validation(
                    "History direction must be 'back' or 'forward'.",
                ))
            }
        };
        webview.eval(script).map_err(webview_error)
    }

    /// Scale the embedded page between 50% and 300%. The value is clamped by the
    /// caller and validated here so a compromised renderer cannot pass NaN.
    pub fn set_zoom(&self, label: &str, scale: f64) -> ApiResult<()> {
        validate_label(label)?;
        if !scale.is_finite() || !(0.5..=3.0).contains(&scale) {
            return Err(ApiError::validation("Zoom must be between 50% and 300%."));
        }
        let webview = self
            .app
            .get_webview(label)
            .ok_or_else(|| ApiError::not_found("Dashboard tab was not found."))?;
        webview.set_zoom(scale).map_err(webview_error)
    }

    pub fn close(&self, label: &str) -> ApiResult<()> {
        validate_label(label)?;
        if let Some(webview) = self.app.get_webview(label) {
            webview.close().map_err(webview_error)?;
        }
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.remove(label);
        }
        Ok(())
    }

    pub fn sessions(&self) -> Vec<DashboardSession> {
        self.sessions
            .lock()
            .map(|sessions| {
                let mut list: Vec<SessionInfo> = sessions.values().cloned().collect();
                list.sort_by(|a, b| a.created_at.cmp(&b.created_at));
                list.into_iter()
                    .map(|info| DashboardSession {
                        label: info.label,
                        url: info.url,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn open_external(&self, url: &str) -> ApiResult<()> {
        let settings = self
            .settings
            .read()
            .map(|settings| settings.clone())
            .unwrap_or_default();
        let parsed = validate_dashboard_url(url, &settings)?;
        tauri_plugin_opener::open_url(parsed.as_str(), None::<&str>)
            .map_err(|error| ApiError::new("open_external_failed", error.to_string()))
    }
}

fn validate_label(label: &str) -> ApiResult<()> {
    let valid = label.starts_with("dash-")
        && label.len() <= 64
        && label.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        });
    if valid {
        Ok(())
    } else {
        Err(ApiError::validation("Invalid dashboard webview label."))
    }
}

fn validate_bounds(bounds: &DashboardBounds) -> ApiResult<()> {
    let valid = bounds.width >= 1.0
        && bounds.height >= 1.0
        && bounds.width <= 20_000.0
        && bounds.height <= 20_000.0
        && bounds.x.is_finite()
        && bounds.y.is_finite()
        && bounds.width.is_finite()
        && bounds.height.is_finite();
    if valid {
        Ok(())
    } else {
        Err(ApiError::validation("Invalid dashboard bounds."))
    }
}

fn webview_error(error: tauri::Error) -> ApiError {
    ApiError::new("webview_error", error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_restricted() {
        assert!(validate_label("dash-abc123").is_ok());
        assert!(validate_label("main").is_err());
        assert!(validate_label("dash-../../evil").is_err());
    }

    #[test]
    fn bounds_must_be_finite_and_positive() {
        let good = DashboardBounds {
            x: 0.0,
            y: 80.0,
            width: 800.0,
            height: 600.0,
        };
        assert!(validate_bounds(&good).is_ok());
        let bad = DashboardBounds {
            x: f64::NAN,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        };
        assert!(validate_bounds(&bad).is_err());
    }
}
