use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{ApiError, ApiResult};
use crate::models::{HealthSample, ManagedServiceDefinition, ServiceMetadata, Settings};
use crate::util::now_unix;

/// How long persisted health samples survive. The UI charts at most 24 hours,
/// so 48 hours leaves room for a full window plus clock skew.
pub const HEALTH_RETENTION_HOURS: u32 = 48;
pub const HEALTH_RETENTION_SECS: i64 = HEALTH_RETENTION_HOURS as i64 * 3600;

pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &Path) -> ApiResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| {
                ApiError::internal(format!(
                    "Unable to create LocalDock data directory '{}': {err}",
                    parent.display()
                ))
            })?;
        }
        let conn = Connection::open(path).map_err(|err| {
            ApiError::internal(format!("Unable to open LocalDock database: {err}"))
        })?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let store = Self {
            conn: Mutex::new(conn),
        };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> ApiResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ApiError::internal("Database lock poisoned"))?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS settings (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS managed_services (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS service_metadata (
                fingerprint TEXT PRIMARY KEY,
                favorite INTEGER NOT NULL DEFAULT 0,
                custom_label TEXT,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS service_health_history (
                fingerprint TEXT NOT NULL,
                at INTEGER NOT NULL,
                status TEXT NOT NULL,
                latency_ms INTEGER,
                cpu_percent REAL NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_health_fingerprint_at
                ON service_health_history (fingerprint, at);
            CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at INTEGER NOT NULL
            );
            "#,
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES (1, ?1)",
            params![now_unix()],
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES (2, ?1)",
            params![now_unix()],
        )?;
        let has_settings: bool = conn
            .query_row("SELECT 1 FROM settings WHERE id = 1", [], |row| {
                row.get::<_, i64>(0)
            })
            .optional()?
            .is_some();
        if !has_settings {
            let defaults = Settings::default();
            let json = serde_json::to_string(&defaults)?;
            conn.execute(
                "INSERT INTO settings(id, json, updated_at) VALUES (1, ?1, ?2)",
                params![json, now_unix()],
            )?;
        }
        Ok(())
    }

    pub fn load_settings(&self) -> ApiResult<Settings> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ApiError::internal("Database lock poisoned"))?;
        let json: String = conn.query_row("SELECT json FROM settings WHERE id = 1", [], |row| {
            row.get(0)
        })?;
        let settings = serde_json::from_str::<Settings>(&json)
            .unwrap_or_else(|_| Settings::default())
            .sanitize();
        Ok(settings)
    }

    pub fn save_settings(&self, settings: &Settings) -> ApiResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ApiError::internal("Database lock poisoned"))?;
        let json = serde_json::to_string(settings)?;
        conn.execute(
            "INSERT INTO settings(id, json, updated_at) VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET json = excluded.json, updated_at = excluded.updated_at",
            params![json, now_unix()],
        )?;
        Ok(())
    }

    pub fn list_managed_services(&self) -> ApiResult<Vec<ManagedServiceDefinition>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ApiError::internal("Database lock poisoned"))?;
        let mut stmt =
            conn.prepare("SELECT json FROM managed_services ORDER BY name COLLATE NOCASE")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut result = Vec::new();
        for row in rows {
            let json = row?;
            match serde_json::from_str::<ManagedServiceDefinition>(&json) {
                Ok(service) => result.push(service),
                Err(err) => tracing::warn!(%err, "ignoring malformed managed service row"),
            }
        }
        Ok(result)
    }

    pub fn get_managed_service(&self, id: &str) -> ApiResult<Option<ManagedServiceDefinition>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ApiError::internal("Database lock poisoned"))?;
        let json: Option<String> = conn
            .query_row(
                "SELECT json FROM managed_services WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        match json {
            Some(json) => Ok(Some(serde_json::from_str::<ManagedServiceDefinition>(
                &json,
            )?)),
            None => Ok(None),
        }
    }

    pub fn save_managed_service(&self, service: &ManagedServiceDefinition) -> ApiResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ApiError::internal("Database lock poisoned"))?;
        let json = serde_json::to_string(service)?;
        conn.execute(
            "INSERT INTO managed_services(id, name, json, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, json = excluded.json, updated_at = excluded.updated_at",
            params![service.id, service.name, json, now_unix()],
        )?;
        Ok(())
    }

    pub fn delete_managed_service(&self, id: &str) -> ApiResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ApiError::internal("Database lock poisoned"))?;
        conn.execute("DELETE FROM managed_services WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn all_metadata(&self) -> ApiResult<Vec<ServiceMetadata>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ApiError::internal("Database lock poisoned"))?;
        let mut stmt =
            conn.prepare("SELECT fingerprint, favorite, custom_label FROM service_metadata")?;
        let rows = stmt.query_map([], |row| {
            Ok(ServiceMetadata {
                fingerprint: row.get(0)?,
                favorite: row.get::<_, i64>(1)? != 0,
                custom_label: row.get(2)?,
            })
        })?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row?);
        }
        Ok(result)
    }

    pub fn set_metadata(&self, metadata: &ServiceMetadata) -> ApiResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ApiError::internal("Database lock poisoned"))?;
        if !metadata.favorite && metadata.custom_label.as_deref().unwrap_or("").is_empty() {
            conn.execute(
                "DELETE FROM service_metadata WHERE fingerprint = ?1",
                params![metadata.fingerprint],
            )?;
        } else {
            conn.execute(
                "INSERT INTO service_metadata(fingerprint, favorite, custom_label, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(fingerprint) DO UPDATE SET favorite = excluded.favorite,
                   custom_label = excluded.custom_label, updated_at = excluded.updated_at",
                params![
                    metadata.fingerprint,
                    if metadata.favorite { 1 } else { 0 },
                    metadata.custom_label,
                    now_unix()
                ],
            )?;
        }
        Ok(())
    }

    pub fn clear_metadata(&self) -> ApiResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ApiError::internal("Database lock poisoned"))?;
        conn.execute("DELETE FROM service_metadata", [])?;
        Ok(())
    }

    /// Append health samples collected by one discovery scan. Callers batch the
    /// whole scan into a single call to keep the write rate bounded.
    pub fn append_health_samples(&self, samples: &[(String, HealthSample)]) -> ApiResult<()> {
        if samples.is_empty() {
            return Ok(());
        }
        let conn = self
            .conn
            .lock()
            .map_err(|_| ApiError::internal("Database lock poisoned"))?;
        let mut stmt = conn.prepare(
            "INSERT INTO service_health_history(fingerprint, at, status, latency_ms, cpu_percent)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for (fingerprint, sample) in samples {
            stmt.execute(params![
                fingerprint,
                sample.at,
                sample.status.as_str(),
                sample.latency_ms.map(|latency| latency as i64),
                sample.cpu_percent as f64
            ])?;
        }
        Ok(())
    }

    /// Samples for one fingerprint within the window, oldest first. Returns the
    /// newest `limit` points and whether older points were dropped.
    pub fn health_history(
        &self,
        fingerprint: &str,
        since: i64,
        limit: usize,
    ) -> ApiResult<(Vec<HealthSample>, bool)> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ApiError::internal("Database lock poisoned"))?;
        let limit = limit.max(1);
        let mut stmt = conn.prepare(
            "SELECT at, status, latency_ms, cpu_percent FROM service_health_history
             WHERE fingerprint = ?1 AND at >= ?2
             ORDER BY at DESC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![fingerprint, since, (limit + 1) as i64], |row| {
            let status: String = row.get(1)?;
            Ok(HealthSample {
                at: row.get(0)?,
                status: crate::models::HealthStatus::parse(&status),
                latency_ms: row.get::<_, Option<i64>>(2)?.map(|value| value as u64),
                cpu_percent: row.get::<_, f64>(3)? as f32,
            })
        })?;
        let mut points = Vec::new();
        for row in rows {
            points.push(row?);
        }
        let truncated = points.len() > limit;
        points.truncate(limit);
        points.reverse();
        Ok((points, truncated))
    }

    pub fn prune_health_history(&self, older_than: i64) -> ApiResult<usize> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| ApiError::internal("Database lock poisoned"))?;
        let removed = conn.execute(
            "DELETE FROM service_health_history WHERE at < ?1",
            params![older_than],
        )?;
        Ok(removed)
    }
}

/// Secret values live in Windows Credential Manager, keyed by managed service and
/// environment-variable name. SQLite stores only names and a has-value marker.
pub struct SecretStore;

const KEYRING_SERVICE: &str = "LocalDock";

impl SecretStore {
    fn entry(service_id: &str, key: &str) -> ApiResult<keyring::Entry> {
        keyring::Entry::new(KEYRING_SERVICE, &format!("managed:{service_id}:{key}")).map_err(
            |err| {
                ApiError::new(
                    "credential_store_error",
                    format!("Unable to access Windows Credential Manager: {err}"),
                )
            },
        )
    }

    pub fn set(service_id: &str, key: &str, value: &str) -> ApiResult<()> {
        let entry = Self::entry(service_id, key)?;
        entry.set_password(value).map_err(|err| {
            ApiError::new(
                "credential_store_error",
                format!("Unable to store secret '{key}' in Windows Credential Manager: {err}"),
            )
        })
    }

    pub fn get(service_id: &str, key: &str) -> Option<String> {
        let entry = Self::entry(service_id, key).ok()?;
        match entry.get_password() {
            Ok(value) => Some(value),
            Err(keyring::Error::NoEntry) => None,
            Err(err) => {
                tracing::warn!(%err, key, "unable to read managed service secret");
                None
            }
        }
    }

    pub fn delete(service_id: &str, key: &str) -> ApiResult<()> {
        let entry = Self::entry(service_id, key)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(ApiError::new(
                "credential_store_error",
                format!("Unable to delete secret '{key}' from Windows Credential Manager: {err}"),
            )),
        }
    }

    pub fn delete_all_for_service(service_id: &str, keys: &[String]) {
        for key in keys {
            if let Err(err) = Self::delete(service_id, key) {
                tracing::warn!(%err, key, "failed to clean up managed service secret");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{EnvVarInfo, ShutdownStrategy};
    use crate::util::now_rfc3339;

    fn temp_store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("localdock.db")).unwrap();
        (dir, store)
    }

    fn managed(id: &str) -> ManagedServiceDefinition {
        ManagedServiceDefinition {
            id: id.into(),
            name: format!("Service {id}"),
            project_directory: Some("C:\\dev".into()),
            executable: "node.exe".into(),
            arguments: vec!["server.js".into()],
            environment: vec![EnvVarInfo {
                key: "PORT".into(),
                is_secret: false,
                has_value: true,
                value: Some("3000".into()),
            }],
            working_directory: Some("C:\\dev".into()),
            expected_port: Some(3000),
            health_check_url: None,
            startup_dependencies: vec![],
            startup_timeout_secs: 30,
            shutdown_strategy: ShutdownStrategy::WindowClose,
            auto_start: false,
            group: None,
            restart_policy: crate::models::RestartPolicy::Never,
            max_restart_attempts: 3,
            created_at: now_rfc3339(),
            updated_at: now_rfc3339(),
        }
    }

    #[test]
    fn settings_roundtrip_and_sanitize() {
        let (_dir, store) = temp_store();
        let mut settings = store.load_settings().unwrap();
        settings.probe_concurrency = 999;
        store.save_settings(&settings).unwrap();
        let loaded = store.load_settings().unwrap();
        assert_eq!(loaded.probe_concurrency, 64);
    }

    #[test]
    fn managed_service_roundtrip_and_delete() {
        let (_dir, store) = temp_store();
        let svc = managed("svc-1");
        store.save_managed_service(&svc).unwrap();
        assert_eq!(store.list_managed_services().unwrap().len(), 1);
        let loaded = store.get_managed_service("svc-1").unwrap().unwrap();
        assert_eq!(loaded.name, "Service svc-1");
        store.delete_managed_service("svc-1").unwrap();
        assert!(store.list_managed_services().unwrap().is_empty());
    }

    #[test]
    fn metadata_roundtrip() {
        let (_dir, store) = temp_store();
        let meta = ServiceMetadata {
            fingerprint: "abc".into(),
            favorite: true,
            custom_label: Some("My API".into()),
        };
        store.set_metadata(&meta).unwrap();
        let all = store.all_metadata().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].custom_label.as_deref(), Some("My API"));
        store
            .set_metadata(&ServiceMetadata {
                fingerprint: "abc".into(),
                favorite: false,
                custom_label: None,
            })
            .unwrap();
        assert!(store.all_metadata().unwrap().is_empty());
    }

    fn sample(
        at: i64,
        status: crate::models::HealthStatus,
        latency: Option<u64>,
    ) -> HealthSample {
        HealthSample {
            at,
            status,
            latency_ms: latency,
            cpu_percent: 1.5,
        }
    }

    #[test]
    fn health_samples_roundtrip_newest_last() {
        use crate::models::HealthStatus;
        let (_dir, store) = temp_store();
        store
            .append_health_samples(&[
                ("fp".into(), sample(100, HealthStatus::Healthy, Some(12))),
                ("fp".into(), sample(200, HealthStatus::Unhealthy, None)),
                ("other".into(), sample(300, HealthStatus::Healthy, Some(40))),
            ])
            .unwrap();
        let (points, truncated) = store.health_history("fp", 0, 10).unwrap();
        assert!(!truncated);
        assert_eq!(points.len(), 2);
        assert_eq!(points[0].at, 100);
        assert_eq!(points[1].status, HealthStatus::Unhealthy);
        assert_eq!(points[0].latency_ms, Some(12));
        // A fingerprint filter must not leak another service's samples.
        assert_eq!(store.health_history("other", 0, 10).unwrap().0.len(), 1);
    }

    #[test]
    fn health_history_applies_window_and_limit() {
        use crate::models::HealthStatus;
        let (_dir, store) = temp_store();
        let batch: Vec<(String, HealthSample)> = (1..=5)
            .map(|step| {
                (
                    "fp".to_string(),
                    sample(step * 100, HealthStatus::Healthy, Some(step as u64)),
                )
            })
            .collect();
        store.append_health_samples(&batch).unwrap();
        let (points, truncated) = store.health_history("fp", 250, 2).unwrap();
        assert!(truncated);
        assert_eq!(points.len(), 2);
        // The newest samples survive the limit.
        assert_eq!(points[1].at, 500);
        assert_eq!(points[0].at, 400);
    }

    #[test]
    fn pruning_drops_only_samples_older_than_the_retention_line() {
        use crate::models::HealthStatus;
        let (_dir, store) = temp_store();
        store
            .append_health_samples(&[
                ("fp".into(), sample(1, HealthStatus::Healthy, None)),
                ("fp".into(), sample(10, HealthStatus::Healthy, None)),
                ("fp".into(), sample(20, HealthStatus::Healthy, None)),
            ])
            .unwrap();
        assert_eq!(store.prune_health_history(10).unwrap(), 1);
        let (points, _) = store.health_history("fp", 0, 10).unwrap();
        assert_eq!(points.len(), 1);
        assert_eq!(points[0].at, 20);
    }
}
