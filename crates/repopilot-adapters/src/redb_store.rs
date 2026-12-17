use std::fs;
use std::path::{Path, PathBuf};

use redb::{Database, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition};
use repopilot_app::ports::{OperationStorePort, PortError, PreferencesStorePort};
use repopilot_domain::activity::ActivityEvent;
use repopilot_domain::checkout::{AppPreferences, CheckoutRecord};
use repopilot_domain::push::{OperationPhase, OperationRecord};

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

const META_TABLE: TableDefinition<&str, u32> = TableDefinition::new("meta");
const SNAPSHOTS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("ref_snapshots");
const EVENTS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("activity_events");
const OPERATIONS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("operations");
const PREFERENCES_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("preferences");
const CHECKOUTS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("checkouts");

const KEY_SCHEMA_VERSION: &str = "schema_version";
const KEY_APP_PREFERENCES: &str = "app_preferences";

#[derive(Debug)]
pub struct RedbStore {
    db: Database,
    path: PathBuf,
}

impl RedbStore {
    /// Opens or creates the cache DB, verifying schema version and writing a backup before upgrades.
    pub fn open(path: &Path) -> Result<Self, PortError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| PortError::Storage(e.to_string()))?;
        }
        let db = Database::create(path).map_err(|e| PortError::Storage(e.to_string()))?;
        let store = Self {
            db,
            path: path.to_path_buf(),
        };
        store.ensure_schema()?;
        Ok(store)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn ensure_schema(&self) -> Result<(), PortError> {
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        {
            let mut meta = write_txn
                .open_table(META_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let existing = meta
                .get(KEY_SCHEMA_VERSION)
                .map_err(|e| PortError::Storage(e.to_string()))?
                .map(|g| g.value());
            match existing {
                None => {
                    meta.insert(KEY_SCHEMA_VERSION, CURRENT_SCHEMA_VERSION)
                        .map_err(|e| PortError::Storage(e.to_string()))?;
                }
                Some(v) if v == CURRENT_SCHEMA_VERSION => {}
                Some(v) => {
                    let backup = self.backup_before_migration(v)?;
                    return Err(PortError::Storage(format!(
                        "schema version mismatch (found {v}, expected {CURRENT_SCHEMA_VERSION}); backup saved at {}",
                        backup.display()
                    )));
                }
            }
            let _ = write_txn
                .open_table(SNAPSHOTS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let _ = write_txn
                .open_table(EVENTS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let _ = write_txn
                .open_table(OPERATIONS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let _ = write_txn
                .open_table(PREFERENCES_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let _ = write_txn
                .open_table(CHECKOUTS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
        }
        write_txn
            .commit()
            .map_err(|e| PortError::Storage(e.to_string()))
    }

    pub fn backup_before_migration(&self, from_version: u32) -> Result<PathBuf, PortError> {
        let backup_path = self
            .path
            .with_extension(format!("v{from_version}.redb.bak"));
        fs::copy(&self.path, &backup_path).map_err(|e| PortError::Storage(e.to_string()))?;
        Ok(backup_path)
    }

    pub fn load_unresolved_operations(&self) -> Result<Vec<OperationRecord>, PortError> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let table = read_txn
            .open_table(OPERATIONS_TABLE)
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let mut unresolved = Vec::new();
        for entry in table
            .iter()
            .map_err(|e| PortError::Storage(e.to_string()))?
        {
            let (_, val) = entry.map_err(|e| PortError::Storage(e.to_string()))?;
            let record: OperationRecord = serde_json::from_slice(val.value())
                .map_err(|e| PortError::Storage(e.to_string()))?;
            if record.phase == OperationPhase::InFlightPersisted {
                unresolved.push(record);
            }
        }
        Ok(unresolved)
    }

    pub fn read_snapshot(&self, key: &str) -> Result<Option<Vec<u8>>, PortError> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let table = read_txn
            .open_table(SNAPSHOTS_TABLE)
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let val = table
            .get(key)
            .map_err(|e| PortError::Storage(e.to_string()))?;
        Ok(val.map(|g| g.value().to_vec()))
    }

    pub fn count_events(&self) -> Result<u64, PortError> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let table = read_txn
            .open_table(EVENTS_TABLE)
            .map_err(|e| PortError::Storage(e.to_string()))?;
        table.len().map_err(|e| PortError::Storage(e.to_string()))
    }
}

impl OperationStorePort for RedbStore {
    fn save_operation(&self, record: &OperationRecord) -> Result<(), PortError> {
        let payload = serde_json::to_vec(record).map_err(|e| PortError::Storage(e.to_string()))?;
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        {
            let mut table = write_txn
                .open_table(OPERATIONS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            table
                .insert(record.operation_id.as_str(), payload.as_slice())
                .map_err(|e| PortError::Storage(e.to_string()))?;
        }
        write_txn
            .commit()
            .map_err(|e| PortError::Storage(e.to_string()))
    }

    fn commit_snapshot_and_events(
        &self,
        snapshot_key: &str,
        snapshot_bytes: &[u8],
        events: &[ActivityEvent],
    ) -> Result<(), PortError> {
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        {
            let mut snaps = write_txn
                .open_table(SNAPSHOTS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            snaps
                .insert(snapshot_key, snapshot_bytes)
                .map_err(|e| PortError::Storage(e.to_string()))?;

            let mut ev_table = write_txn
                .open_table(EVENTS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            for event in events {
                let bytes =
                    serde_json::to_vec(event).map_err(|e| PortError::Storage(e.to_string()))?;
                ev_table
                    .insert(event.id.as_str(), bytes.as_slice())
                    .map_err(|e| PortError::Storage(e.to_string()))?;
            }
        }
        // Snapshot and derived events commit together or roll back together.
        write_txn
            .commit()
            .map_err(|e| PortError::Storage(e.to_string()))
    }
}

impl PreferencesStorePort for RedbStore {
    fn load_preferences(&self) -> Result<AppPreferences, PortError> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let table = read_txn
            .open_table(PREFERENCES_TABLE)
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let Some(guard) = table
            .get(KEY_APP_PREFERENCES)
            .map_err(|e| PortError::Storage(e.to_string()))?
        else {
            return Ok(AppPreferences::default());
        };
        serde_json::from_slice(guard.value()).map_err(|e| PortError::Storage(e.to_string()))
    }

    fn save_preferences(&self, prefs: &AppPreferences) -> Result<(), PortError> {
        let bytes = serde_json::to_vec(prefs).map_err(|e| PortError::Storage(e.to_string()))?;
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        {
            let mut table = write_txn
                .open_table(PREFERENCES_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            table
                .insert(KEY_APP_PREFERENCES, bytes.as_slice())
                .map_err(|e| PortError::Storage(e.to_string()))?;
        }
        write_txn
            .commit()
            .map_err(|e| PortError::Storage(e.to_string()))
    }

    fn load_checkouts(&self) -> Result<Vec<CheckoutRecord>, PortError> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let table = read_txn
            .open_table(CHECKOUTS_TABLE)
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for entry in table
            .iter()
            .map_err(|e| PortError::Storage(e.to_string()))?
        {
            let (_, val) = entry.map_err(|e| PortError::Storage(e.to_string()))?;
            let record: CheckoutRecord = serde_json::from_slice(val.value())
                .map_err(|e| PortError::Storage(e.to_string()))?;
            out.push(record);
        }
        Ok(out)
    }

    fn save_checkouts(&self, checkouts: &[CheckoutRecord]) -> Result<(), PortError> {
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        {
            // Clear and rewrite atomically inside one transaction so forgotten rows disappear cleanly.
            let mut table = write_txn
                .open_table(CHECKOUTS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let existing_keys: Vec<String> = table
                .iter()
                .map_err(|e| PortError::Storage(e.to_string()))?
                .filter_map(|res| res.ok().map(|(k, _)| k.value().to_owned()))
                .collect();
            for key in existing_keys {
                let _ = table.remove(key.as_str());
            }
            for row in checkouts {
                let bytes =
                    serde_json::to_vec(row).map_err(|e| PortError::Storage(e.to_string()))?;
                table
                    .insert(row.checkout_id.0.as_str(), bytes.as_slice())
                    .map_err(|e| PortError::Storage(e.to_string()))?;
            }
        }
        write_txn
            .commit()
            .map_err(|e| PortError::Storage(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use repopilot_domain::activity::ActivityKind;
    use repopilot_domain::identity::{CheckoutId, RepoIdentity};
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn commits_snapshot_events_and_recovers_pending_op_across_reopen() {
        let Ok(tmp) = tempdir() else {
            panic!("tempdir failed");
        };
        let db_path = tmp.path().join("cache.redb");

        {
            let Ok(store) = RedbStore::open(&db_path) else {
                panic!("open failed");
            };
            let ev = ActivityEvent {
                id: "1:refs/tags/v1:1:add".to_owned(),
                repo: RepoIdentity::github_com(1),
                ref_name: "refs/tags/v1".to_owned(),
                kind: ActivityKind::TagAdded,
                prior_target: None,
                current_target: Some("abc".to_owned()),
                observed_at: Utc::now(),
                read: false,
            };
            assert!(
                store
                    .commit_snapshot_and_events("repo:1", b"{}", &[ev])
                    .is_ok()
            );

            let op = OperationRecord {
                operation_id: "op-crash".to_owned(),
                checkout_id: CheckoutId("chk-1".to_owned()),
                sanitized_destination: "https://github.com/acme/api.git".to_owned(),
                destination_ref: "refs/heads/main".to_owned(),
                expected_old_oid: "old".to_owned(),
                proposed_new_oid: "new".to_owned(),
                phase: OperationPhase::InFlightPersisted,
                outcome: None,
                updated_at: Utc::now(),
            };
            assert!(store.save_operation(&op).is_ok());
        }

        let Ok(reopened) = RedbStore::open(&db_path) else {
            panic!("reopen failed");
        };
        assert_eq!(reopened.count_events().unwrap_or(0), 1);
        assert_eq!(
            reopened.read_snapshot("repo:1").ok().flatten().as_deref(),
            Some(b"{}".as_slice())
        );
        let pending = reopened.load_unresolved_operations().unwrap_or_default();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].operation_id, "op-crash");
    }

    #[test]
    fn aborted_write_transaction_leaves_previous_state_intact() {
        let Ok(tmp) = tempdir() else {
            panic!("tempdir failed");
        };
        let db_path = tmp.path().join("abort.redb");
        let Ok(store) = RedbStore::open(&db_path) else {
            panic!("open failed");
        };
        assert!(store.commit_snapshot_and_events("k", b"v1", &[]).is_ok());

        // Drop uncommitted write transaction to simulate interruption before commit.
        if let Ok(txn) = store.db.begin_write()
            && let Ok(mut tbl) = txn.open_table(SNAPSHOTS_TABLE)
        {
            let _ = tbl.insert("k", b"v2".as_slice());
        }
        assert_eq!(
            store.read_snapshot("k").ok().flatten().as_deref(),
            Some(b"v1".as_slice())
        );
    }

    #[test]
    fn detects_corrupt_database_file_without_panic() {
        let Ok(tmp) = tempdir() else {
            panic!("tempdir failed");
        };
        let db_path = tmp.path().join("corrupt.redb");
        assert!(fs::write(&db_path, b"not a valid redb database file").is_ok());
        assert!(RedbStore::open(&db_path).is_err());
    }

    #[test]
    fn persists_combined_filters_roots_and_checkouts_across_reopen() {
        use repopilot_domain::checkout::{
            CheckoutKind, CheckoutRecord, FilterPreferences, SortDir, SortKey,
        };
        use repopilot_domain::identity::SharedGitDirId;
        use repopilot_domain::sync::{SyncState, WorkingTreeCounts};

        let Ok(tmp) = tempdir() else {
            panic!("tempdir failed");
        };
        let db_path = tmp.path().join("prefs.redb");
        {
            let Ok(store) = RedbStore::open(&db_path) else {
                panic!("open failed");
            };
            let prefs = AppPreferences {
                roots: vec![r"C:\dev".to_owned()],
                filters: FilterPreferences {
                    only_favorites: true,
                    only_ahead: true,
                    only_modified: true,
                    ..FilterPreferences::default()
                },
                sort_key: SortKey::Ahead,
                sort_dir: SortDir::Desc,
                dark_theme: true,
                favorite_ids: vec![r"c:\dev\api".to_owned()],
                ..AppPreferences::default()
            };
            assert!(store.save_preferences(&prefs).is_ok());
            let row = CheckoutRecord {
                checkout_id: CheckoutId(r"c:\dev\api".to_owned()),
                shared_git_dir_id: SharedGitDirId(r"c:\dev\api\.git".to_owned()),
                kind: CheckoutKind::WorkingTree,
                owner: "acme".to_owned(),
                repo_name: "api".to_owned(),
                canonical_path: r"C:\dev\api".to_owned(),
                git_dir_path: r"C:\dev\api\.git".to_owned(),
                remote_slug: Some("github.com/acme/api".to_owned()),
                remote_url: Some("https://github.com/acme/api.git".to_owned()),
                remote_transport: None,
                head_branch: Some("main".to_owned()),
                head_oid: Some("abc".to_owned()),
                latest_commit_subject: Some("init".to_owned()),
                latest_commit_time: None,
                upstream_ref: Some("refs/remotes/origin/main".to_owned()),
                upstream_oid: Some("def".to_owned()),
                active_operation: None,
                working_tree: WorkingTreeCounts {
                    unstaged: 1,
                    ..WorkingTreeCounts::default()
                },
                sync_state: SyncState::Ahead { ahead: 2 },
                is_shallow: false,
                is_missing: false,
                is_favorite: true,
                is_hidden: false,
                last_inspected_at: Utc::now(),
                unsupported_reason: None,
            };
            assert!(store.save_checkouts(&[row]).is_ok());
        }

        let Ok(reopened) = RedbStore::open(&db_path) else {
            panic!("reopen failed");
        };
        let Ok(prefs) = reopened.load_preferences() else {
            panic!("load_preferences failed");
        };
        assert_eq!(prefs.roots, vec![r"C:\dev".to_owned()]);
        assert!(
            prefs.filters.only_favorites && prefs.filters.only_ahead && prefs.filters.only_modified
        );
        assert_eq!(prefs.sort_key, SortKey::Ahead);
        assert_eq!(prefs.sort_dir, SortDir::Desc);
        assert!(prefs.dark_theme);
        let Ok(rows) = reopened.load_checkouts() else {
            panic!("load_checkouts failed");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].repo_name, "api");
    }
}
