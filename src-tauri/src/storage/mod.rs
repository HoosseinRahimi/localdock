use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{ApiError, ApiResult};
use crate::models::{ManagedServiceDefinition, ServiceMetadata, Settings};
use crate::util::now_unix;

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
}
