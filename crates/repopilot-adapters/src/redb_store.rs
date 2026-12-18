use std::fs;
use std::path::{Path, PathBuf};

use redb::{Database, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition};
use repopilot_app::ports::{OperationStorePort, PortError, PreferencesStorePort};
use repopilot_domain::activity::{ActivityEvent, TagSnapshot};
use repopilot_domain::bulk::BulkBatchRecord;
use repopilot_domain::checkout::{AppPreferences, CheckoutRecord};
use repopilot_domain::groups::SavedGroup;
use repopilot_domain::monitoring::{
    BranchSnapshot, ConnectionRecord, GitHubRepoRecord, SourceSyncState,
};
use repopilot_domain::push::{OperationPhase, OperationRecord};

pub const CURRENT_SCHEMA_VERSION: u32 = 2;

const META_TABLE: TableDefinition<&str, u32> = TableDefinition::new("meta");
const SNAPSHOTS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("ref_snapshots");
const EVENTS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("activity_events");
const OPERATIONS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("operations");
const PREFERENCES_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("preferences");
const CHECKOUTS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("checkouts");
const CONNECTIONS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("connections");
const GITHUB_REPOS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("github_repos");
const BRANCH_SNAPSHOTS_TABLE: TableDefinition<&str, &[u8]> =
    TableDefinition::new("branch_snapshots");
const TAG_SNAPSHOTS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("tag_snapshots");
const SYNC_STATES_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("sync_states");
const SAVED_GROUPS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("saved_groups");
const BULK_BATCHES_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("bulk_batches");

const KEY_SCHEMA_VERSION: &str = "schema_version";
const KEY_APP_PREFERENCES: &str = "app_preferences";

fn peek_schema_version(path: &Path) -> Result<Option<u32>, PortError> {
    let db = Database::open(path).map_err(|e| PortError::Storage(e.to_string()))?;
    let read_txn = db
        .begin_read()
        .map_err(|e| PortError::Storage(e.to_string()))?;
    let meta = match read_txn.open_table(META_TABLE) {
        Ok(t) => t,
        Err(redb::TableError::TableDoesNotExist(_)) => return Ok(None),
        Err(e) => return Err(PortError::Storage(e.to_string())),
    };
    let existing = meta
        .get(KEY_SCHEMA_VERSION)
        .map_err(|e| PortError::Storage(e.to_string()))?
        .map(|g| g.value());
    Ok(existing)
}

fn backup_file_before_migration(path: &Path, from_version: u32) -> Result<PathBuf, PortError> {
    let backup_path = path.with_extension(format!("v{from_version}.redb.bak"));
    fs::copy(path, &backup_path).map_err(|e| PortError::Storage(e.to_string()))?;
    Ok(backup_path)
}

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
        if path.is_file() {
            // Read and release the redb handle before copying; Windows locks open database files.
            let existing = peek_schema_version(path)?;
            if let Some(v) = existing
                && v != CURRENT_SCHEMA_VERSION
            {
                let backup = backup_file_before_migration(path, v)?;
                if v != 1 {
                    return Err(PortError::Storage(format!(
                        "schema version mismatch (found {v}, expected {CURRENT_SCHEMA_VERSION}); backup saved at {}",
                        backup.display()
                    )));
                }
            }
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
                None | Some(1) => {
                    meta.insert(KEY_SCHEMA_VERSION, CURRENT_SCHEMA_VERSION)
                        .map_err(|e| PortError::Storage(e.to_string()))?;
                }
                Some(v) if v == CURRENT_SCHEMA_VERSION => {}
                Some(v) => {
                    return Err(PortError::Storage(format!(
                        "schema version mismatch (found {v}, expected {CURRENT_SCHEMA_VERSION})"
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
            let _ = write_txn
                .open_table(CONNECTIONS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let _ = write_txn
                .open_table(GITHUB_REPOS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let _ = write_txn
                .open_table(BRANCH_SNAPSHOTS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let _ = write_txn
                .open_table(TAG_SNAPSHOTS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let _ = write_txn
                .open_table(SYNC_STATES_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let _ = write_txn
                .open_table(SAVED_GROUPS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let _ = write_txn
                .open_table(BULK_BATCHES_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
        }
        write_txn
            .commit()
            .map_err(|e| PortError::Storage(e.to_string()))
    }

    pub fn backup_before_migration(&self, from_version: u32) -> Result<PathBuf, PortError> {
        backup_file_before_migration(&self.path, from_version)
    }

    pub fn load_saved_groups(&self) -> Result<Vec<SavedGroup>, PortError> {
        let mut groups: Vec<SavedGroup> = self.load_all_json(SAVED_GROUPS_TABLE)?;
        groups.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
        Ok(groups)
    }

    pub fn save_saved_groups(&self, groups: &[SavedGroup]) -> Result<(), PortError> {
        let pairs: Vec<(String, Vec<u8>)> = groups
            .iter()
            .map(|g| {
                serde_json::to_vec(g)
                    .map(|b| (g.group_id.clone(), b))
                    .map_err(|e| PortError::Storage(e.to_string()))
            })
            .collect::<Result<_, _>>()?;
        self.replace_table_bytes(SAVED_GROUPS_TABLE, &pairs)
    }

    pub fn load_bulk_batches(&self) -> Result<Vec<BulkBatchRecord>, PortError> {
        let mut batches: Vec<BulkBatchRecord> = self.load_all_json(BULK_BATCHES_TABLE)?;
        batches.sort_by_key(|b| std::cmp::Reverse(b.updated_at));
        Ok(batches)
    }

    pub fn save_bulk_batches(&self, batches: &[BulkBatchRecord]) -> Result<(), PortError> {
        let pairs: Vec<(String, Vec<u8>)> = batches
            .iter()
            .map(|b| {
                serde_json::to_vec(b)
                    .map(|bytes| (b.batch_id.clone(), bytes))
                    .map_err(|e| PortError::Storage(e.to_string()))
            })
            .collect::<Result<_, _>>()?;
        self.replace_table_bytes(BULK_BATCHES_TABLE, &pairs)
    }

    pub fn load_operations(&self) -> Result<Vec<OperationRecord>, PortError> {
        let mut ops: Vec<OperationRecord> = self.load_all_json(OPERATIONS_TABLE)?;
        ops.sort_by_key(|o| std::cmp::Reverse(o.updated_at));
        Ok(ops)
    }

    pub fn save_operations(&self, ops: &[OperationRecord]) -> Result<(), PortError> {
        let pairs: Vec<(String, Vec<u8>)> = ops
            .iter()
            .map(|o| {
                serde_json::to_vec(o)
                    .map(|b| (o.operation_id.clone(), b))
                    .map_err(|e| PortError::Storage(e.to_string()))
            })
            .collect::<Result<_, _>>()?;
        self.replace_table_bytes(OPERATIONS_TABLE, &pairs)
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

    pub fn load_connections(&self) -> Result<Vec<ConnectionRecord>, PortError> {
        self.load_all_json(CONNECTIONS_TABLE)
    }

    pub fn save_connections(&self, records: &[ConnectionRecord]) -> Result<(), PortError> {
        let pairs: Vec<(String, Vec<u8>)> = records
            .iter()
            .map(|r| {
                serde_json::to_vec(r)
                    .map(|b| (r.connection_id.clone(), b))
                    .map_err(|e| PortError::Storage(e.to_string()))
            })
            .collect::<Result<_, _>>()?;
        self.replace_table_bytes(CONNECTIONS_TABLE, &pairs)
    }

    pub fn load_github_repos(&self) -> Result<Vec<GitHubRepoRecord>, PortError> {
        self.load_all_json(GITHUB_REPOS_TABLE)
    }

    pub fn save_github_repos(&self, records: &[GitHubRepoRecord]) -> Result<(), PortError> {
        let pairs: Vec<(String, Vec<u8>)> = records
            .iter()
            .map(|r| {
                serde_json::to_vec(r)
                    .map(|b| (r.identity.github_repo_id.to_string(), b))
                    .map_err(|e| PortError::Storage(e.to_string()))
            })
            .collect::<Result<_, _>>()?;
        self.replace_table_bytes(GITHUB_REPOS_TABLE, &pairs)
    }

    pub fn load_activity_events(&self) -> Result<Vec<ActivityEvent>, PortError> {
        let mut events: Vec<ActivityEvent> = self.load_all_json(EVENTS_TABLE)?;
        events.sort_by_key(|a| std::cmp::Reverse(a.observed_at));
        Ok(events)
    }

    pub fn save_activity_events(&self, events: &[ActivityEvent]) -> Result<(), PortError> {
        let pairs: Vec<(String, Vec<u8>)> = events
            .iter()
            .map(|e| {
                serde_json::to_vec(e)
                    .map(|b| (e.id.clone(), b))
                    .map_err(|err| PortError::Storage(err.to_string()))
            })
            .collect::<Result<_, _>>()?;
        self.replace_table_bytes(EVENTS_TABLE, &pairs)
    }

    pub fn load_sync_states(&self) -> Result<Vec<SourceSyncState>, PortError> {
        self.load_all_json(SYNC_STATES_TABLE)
    }

    pub fn save_sync_states(&self, states: &[SourceSyncState]) -> Result<(), PortError> {
        let pairs: Vec<(String, Vec<u8>)> = states
            .iter()
            .map(|s| {
                serde_json::to_vec(s)
                    .map(|b| (s.source_key.clone(), b))
                    .map_err(|e| PortError::Storage(e.to_string()))
            })
            .collect::<Result<_, _>>()?;
        self.replace_table_bytes(SYNC_STATES_TABLE, &pairs)
    }

    pub fn load_branch_snapshot(&self, key: &str) -> Result<Option<BranchSnapshot>, PortError> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let table = read_txn
            .open_table(BRANCH_SNAPSHOTS_TABLE)
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let Some(val) = table
            .get(key)
            .map_err(|e| PortError::Storage(e.to_string()))?
        else {
            return Ok(None);
        };
        serde_json::from_slice(val.value())
            .map(Some)
            .map_err(|e| PortError::Storage(e.to_string()))
    }

    pub fn commit_branch_snapshot_and_events(
        &self,
        key: &str,
        snapshot: &BranchSnapshot,
        events: &[ActivityEvent],
    ) -> Result<(), PortError> {
        let snap_bytes =
            serde_json::to_vec(snapshot).map_err(|e| PortError::Storage(e.to_string()))?;
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        {
            let mut snaps = write_txn
                .open_table(BRANCH_SNAPSHOTS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            snaps
                .insert(key, snap_bytes.as_slice())
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let mut ev_tbl = write_txn
                .open_table(EVENTS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            for ev in events {
                let bytes =
                    serde_json::to_vec(ev).map_err(|e| PortError::Storage(e.to_string()))?;
                ev_tbl
                    .insert(ev.id.as_str(), bytes.as_slice())
                    .map_err(|e| PortError::Storage(e.to_string()))?;
            }
        }
        write_txn
            .commit()
            .map_err(|e| PortError::Storage(e.to_string()))
    }

    pub fn load_tag_snapshot(&self, key: &str) -> Result<Option<TagSnapshot>, PortError> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let table = read_txn
            .open_table(TAG_SNAPSHOTS_TABLE)
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let Some(val) = table
            .get(key)
            .map_err(|e| PortError::Storage(e.to_string()))?
        else {
            return Ok(None);
        };
        serde_json::from_slice(val.value())
            .map(Some)
            .map_err(|e| PortError::Storage(e.to_string()))
    }

    pub fn commit_tag_snapshot_and_events(
        &self,
        key: &str,
        snapshot: &TagSnapshot,
        events: &[ActivityEvent],
    ) -> Result<(), PortError> {
        let snap_bytes =
            serde_json::to_vec(snapshot).map_err(|e| PortError::Storage(e.to_string()))?;
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        {
            let mut snaps = write_txn
                .open_table(TAG_SNAPSHOTS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            snaps
                .insert(key, snap_bytes.as_slice())
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let mut ev_tbl = write_txn
                .open_table(EVENTS_TABLE)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            for ev in events {
                let bytes =
                    serde_json::to_vec(ev).map_err(|e| PortError::Storage(e.to_string()))?;
                ev_tbl
                    .insert(ev.id.as_str(), bytes.as_slice())
                    .map_err(|e| PortError::Storage(e.to_string()))?;
            }
        }
        write_txn
            .commit()
            .map_err(|e| PortError::Storage(e.to_string()))
    }

    /// Removes cached branch/tag snapshots and sync states for disconnected private repos (SEC-06).
    pub fn purge_repo_snapshots_and_sync(&self, repo_ids: &[u64]) -> Result<(), PortError> {
        if repo_ids.is_empty() {
            return Ok(());
        }
        let prefixes: Vec<String> = repo_ids.iter().map(|id| format!("{id}:")).collect();
        let exact_sync: Vec<String> = repo_ids.iter().map(|id| format!("repo:{id}")).collect();
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        for (def, match_exact) in [
            (BRANCH_SNAPSHOTS_TABLE, false),
            (TAG_SNAPSHOTS_TABLE, false),
            (SYNC_STATES_TABLE, true),
        ] {
            let mut tbl = write_txn
                .open_table(def)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let keys_to_remove: Vec<String> = tbl
                .iter()
                .map_err(|e| PortError::Storage(e.to_string()))?
                .filter_map(|res| res.ok().map(|(k, _)| k.value().to_owned()))
                .filter(|key| {
                    prefixes.iter().any(|p| key.starts_with(p))
                        || (match_exact
                            && exact_sync
                                .iter()
                                .any(|ex| key == ex || key.starts_with(&format!("{ex}:"))))
                })
                .collect();
            for key in keys_to_remove {
                let _ = tbl.remove(key.as_str());
            }
        }
        write_txn
            .commit()
            .map_err(|e| PortError::Storage(e.to_string()))
    }

    /// Clears all cached metadata and preferences while leaving local checkouts untouched (SEC-05).
    pub fn clear_all_local_data(&self) -> Result<(), PortError> {
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        for def in [
            SNAPSHOTS_TABLE,
            EVENTS_TABLE,
            PREFERENCES_TABLE,
            CHECKOUTS_TABLE,
            CONNECTIONS_TABLE,
            GITHUB_REPOS_TABLE,
            BRANCH_SNAPSHOTS_TABLE,
            TAG_SNAPSHOTS_TABLE,
            SYNC_STATES_TABLE,
            SAVED_GROUPS_TABLE,
            BULK_BATCHES_TABLE,
        ] {
            let mut tbl = write_txn
                .open_table(def)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let keys: Vec<String> = tbl
                .iter()
                .map_err(|e| PortError::Storage(e.to_string()))?
                .filter_map(|res| res.ok().map(|(k, _)| k.value().to_owned()))
                .collect();
            for key in keys {
                let _ = tbl.remove(key.as_str());
            }
        }
        write_txn
            .commit()
            .map_err(|e| PortError::Storage(e.to_string()))
    }

    fn load_all_json<T: serde::de::DeserializeOwned>(
        &self,
        def: TableDefinition<&str, &[u8]>,
    ) -> Result<Vec<T>, PortError> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let table = read_txn
            .open_table(def)
            .map_err(|e| PortError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for entry in table
            .iter()
            .map_err(|e| PortError::Storage(e.to_string()))?
        {
            let (_, val) = entry.map_err(|e| PortError::Storage(e.to_string()))?;
            let item: T = serde_json::from_slice(val.value())
                .map_err(|e| PortError::Storage(e.to_string()))?;
            out.push(item);
        }
        Ok(out)
    }

    fn replace_table_bytes(
        &self,
        def: TableDefinition<&str, &[u8]>,
        pairs: &[(String, Vec<u8>)],
    ) -> Result<(), PortError> {
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| PortError::Storage(e.to_string()))?;
        {
            let mut table = write_txn
                .open_table(def)
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let keys: Vec<String> = table
                .iter()
                .map_err(|e| PortError::Storage(e.to_string()))?
                .filter_map(|res| res.ok().map(|(k, _)| k.value().to_owned()))
                .collect();
            for key in keys {
                let _ = table.remove(key.as_str());
            }
            for (k, v) in pairs {
                table
                    .insert(k.as_str(), v.as_slice())
                    .map_err(|e| PortError::Storage(e.to_string()))?;
            }
        }
        write_txn
            .commit()
            .map_err(|e| PortError::Storage(e.to_string()))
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
    use jiff::Timestamp;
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
                observed_at: Timestamp::now(),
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
                updated_at: Timestamp::now(),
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
                last_inspected_at: Timestamp::now(),
                unsupported_reason: None,
                linked_repo_id: None,
                last_remote_check_at: None,
                upstream_missing: false,
                remote_sync_label: None,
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

    #[test]
    fn t17_schema_v1_to_v2_migration_creates_backup_and_preserves_data() {
        let Ok(tmp) = tempdir() else {
            panic!("tempdir failed");
        };
        let db_path = tmp.path().join("v1.redb");
        {
            let db = Database::create(&db_path).unwrap_or_else(|e| panic!("{e}"));
            let txn = db.begin_write().unwrap_or_else(|e| panic!("{e}"));
            {
                let mut meta = txn.open_table(META_TABLE).unwrap_or_else(|e| panic!("{e}"));
                let _ = meta.insert(KEY_SCHEMA_VERSION, 1u32);
                let mut ev = txn
                    .open_table(EVENTS_TABLE)
                    .unwrap_or_else(|e| panic!("{e}"));
                let sample = ActivityEvent {
                    id: "ev-v1".to_owned(),
                    repo: RepoIdentity::github_com(1),
                    ref_name: "refs/heads/main".to_owned(),
                    kind: ActivityKind::CommitObserved,
                    prior_target: None,
                    current_target: Some("abc".to_owned()),
                    observed_at: Timestamp::now(),
                    read: false,
                };
                let bytes = serde_json::to_vec(&sample).unwrap_or_default();
                let _ = ev.insert("ev-v1", bytes.as_slice());
            }
            txn.commit().unwrap_or_else(|e| panic!("{e}"));
        }

        let reopened = RedbStore::open(&db_path).unwrap_or_else(|e| panic!("{e}"));
        let backup = db_path.with_extension("v1.redb.bak");
        assert!(
            backup.is_file(),
            "expected pre-migration backup at {backup:?}"
        );
        assert_eq!(reopened.count_events().unwrap_or(0), 1);
        assert!(reopened.load_saved_groups().unwrap_or_default().is_empty());
        assert!(reopened.load_bulk_batches().unwrap_or_default().is_empty());
    }
}
