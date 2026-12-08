use crate::{registry::now, ServiceError, ServiceResult};
use plan_core::{storage::Store, Access};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};

const ROOT_KEY: &str = "portable_data_root";

fn relocation_error(message: impl Into<String>) -> ServiceError {
    ServiceError::new("PORTABLE_RELOCATION", message.into())
}

pub(crate) fn relocate(db: &mut Connection, root: &Path) -> ServiceResult<()> {
    let root = root.canonicalize()?;
    let previous: Option<String> = db
        .query_row(
            "SELECT value FROM service_settings WHERE key=?1",
            [ROOT_KEY],
            |r| r.get(0),
        )
        .optional()?;
    let previous = previous.map(PathBuf::from);
    if previous.as_deref() == Some(root.as_path()) {
        return Ok(());
    }
    let tx = db.transaction()?;
    if let Some(previous) = previous {
        let projects = tx
            .prepare("SELECT project_key,vault_id,project_id,vault FROM projects")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        // Validate every candidate before committing any registry or job changes.
        for (key, vault_id, project_id, vault) in projects {
            let old = PathBuf::from(vault);
            let Ok(relative) = old.strip_prefix(&previous) else {
                continue;
            };
            let candidate = root.join(relative).canonicalize().map_err(|error| {
                relocation_error(format!(
                    "Cannot relocate project {key}; restore the complete data directory: {error}"
                ))
            })?;
            if !candidate.starts_with(&root) {
                return Err(relocation_error(format!(
                    "Relocated project {key} escapes the data directory"
                )));
            }
            let store =
                Store::open(&candidate, &project_id, Access::ReadOnly).map_err(|error| {
                    relocation_error(format!("Cannot verify relocated project {key}: {error}"))
                })?;
            if store.vault_id() != vault_id {
                return Err(relocation_error(format!(
                    "Relocated project {key} has a different vault identity"
                )));
            }
            tx.execute(
                "UPDATE projects SET vault=?1 WHERE project_key=?2",
                params![candidate.to_string_lossy(), key],
            )?;
        }
        // Frozen job inputs/approvals may reference the old location, even for external vaults.
        let error = serde_json::to_string(&relocation_error(
            "Data directory moved; prepare and review a new job",
        ))?;
        tx.execute("UPDATE maintenance_jobs SET state='cancelled',error=?1,updated_at=?2 WHERE state IN ('prepared','paused','interrupted','failed','queued','running')", params![error, now()])?;
    }
    tx.execute("INSERT INTO service_settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![ROOT_KEY, root.to_string_lossy()])?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Service;
    use std::fs;
    use uuid::Uuid;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../.agent/tmp/portable-tests")
                .join(Uuid::new_v4().to_string());
            fs::create_dir_all(&root).unwrap();
            Self(root.canonicalize().unwrap())
        }
        fn seed(&self) {
            let root = self.0.join("before");
            let service =
                Service::open_portable(root.join("service"), r"\\.\pipe\portable-test").unwrap();
            for (key, vault) in [
                ("internal", root.join("vault")),
                ("external", self.0.join("external")),
            ] {
                let store = Store::create(&vault, key, key, false).unwrap();
                service.registry.lock().unwrap().execute("INSERT INTO projects(project_key,vault_id,project_id,vault,name) VALUES(?1,?2,?1,?3,?1)", params![key,store.vault_id(),vault.canonicalize().unwrap().to_string_lossy()]).unwrap();
            }
            service.registry.lock().unwrap().execute("INSERT INTO maintenance_jobs VALUES('job','internal','{}','{}','frozen','prepared',NULL,NULL,0,0)", []).unwrap();
        }
        fn move_root(&self) -> PathBuf {
            let target = self.0.join("after");
            fs::rename(self.0.join("before"), &target).unwrap();
            target
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn move_rebases_internal_only_and_preserves_frozen_job_inputs() {
        let f = Fixture::new();
        f.seed();
        let root = f.move_root();
        let service =
            Service::open_portable(root.join("service"), r"\\.\pipe\portable-test").unwrap();
        let db = service.registry.lock().unwrap();
        for (key, expected) in [
            ("internal", root.join("vault")),
            ("external", f.0.join("external")),
        ] {
            let actual: String = db
                .query_row(
                    "SELECT vault FROM projects WHERE project_key=?1",
                    [key],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(PathBuf::from(actual), expected.canonicalize().unwrap());
        }
        let job: (String, String, String) = db
            .query_row(
                "SELECT state,hash,baseline FROM maintenance_jobs",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(job, ("cancelled".into(), "frozen".into(), "{}".into()));
    }

    #[test]
    fn missing_vault_rolls_back_and_allows_retry() {
        let f = Fixture::new();
        f.seed();
        let root = f.move_root();
        fs::rename(root.join("vault"), root.join("saved")).unwrap();
        assert!(
            matches!(Service::open_portable(root.join("service"), r"\\.\pipe\portable-test"), Err(error) if error.code == "PORTABLE_RELOCATION")
        );
        let db = Connection::open(root.join("service/service.sqlite3")).unwrap();
        let state: String = db
            .query_row("SELECT state FROM maintenance_jobs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(state, "prepared");
        drop(db);
        fs::rename(root.join("saved"), root.join("vault")).unwrap();
        assert!(Service::open_portable(root.join("service"), r"\\.\pipe\portable-test").is_ok());
    }

    #[test]
    fn wrong_vault_identity_is_not_adopted() {
        let f = Fixture::new();
        f.seed();
        let root = f.move_root();
        fs::rename(root.join("vault"), root.join("saved")).unwrap();
        drop(Store::create(root.join("vault"), "internal", "internal", false).unwrap());
        assert!(
            matches!(Service::open_portable(root.join("service"), r"\\.\pipe\portable-test"), Err(error) if error.code == "PORTABLE_RELOCATION")
        );
    }

    #[test]
    fn ordinary_service_does_not_opt_into_relocation() {
        let f = Fixture::new();
        let service = Service::open(f.0.join("service"), r"\\.\pipe\portable-test").unwrap();
        let count: i64 = service
            .registry
            .lock()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM service_settings WHERE key=?1",
                [ROOT_KEY],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    }
}
