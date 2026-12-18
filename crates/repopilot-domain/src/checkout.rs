use std::cmp::Ordering;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::identity::{CheckoutId, RemoteTransport, RepoIdentity, SharedGitDirId};
use crate::sync::{SyncState, WorkingTreeCounts};

pub const PREFS_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckoutKind {
    WorkingTree,
    LinkedWorktree,
    BareRepository,
    UninitializedSubmodule,
}

impl CheckoutKind {
    pub fn is_supported_for_local_status(self) -> bool {
        matches!(self, Self::WorkingTree | Self::LinkedWorktree)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangedFileStatus {
    Staged,
    Unstaged,
    StagedAndUnstaged,
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedFile {
    pub path: String,
    pub status: ChangedFileStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckoutRecord {
    pub checkout_id: CheckoutId,
    pub shared_git_dir_id: SharedGitDirId,
    pub kind: CheckoutKind,
    pub owner: String,
    pub repo_name: String,
    pub canonical_path: String,
    pub git_dir_path: String,
    pub remote_slug: Option<String>,
    pub remote_url: Option<String>,
    pub remote_transport: Option<RemoteTransport>,
    pub head_branch: Option<String>,
    pub head_oid: Option<String>,
    pub latest_commit_subject: Option<String>,
    pub latest_commit_time: Option<DateTime<Utc>>,
    pub upstream_ref: Option<String>,
    pub upstream_oid: Option<String>,
    pub active_operation: Option<String>,
    pub working_tree: WorkingTreeCounts,
    pub sync_state: SyncState,
    pub is_shallow: bool,
    pub is_missing: bool,
    pub is_favorite: bool,
    pub is_hidden: bool,
    pub last_inspected_at: DateTime<Utc>,
    pub unsupported_reason: Option<String>,
    #[serde(default)]
    pub linked_repo_id: Option<RepoIdentity>,
    #[serde(default)]
    pub last_remote_check_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub upstream_missing: bool,
    #[serde(default)]
    pub remote_sync_label: Option<String>,
}

impl CheckoutRecord {
    pub fn display_repo(&self) -> String {
        if self.owner.is_empty() {
            self.repo_name.clone()
        } else {
            format!("{}/{}", self.owner, self.repo_name)
        }
    }

    pub fn branch_label(&self) -> &str {
        match &self.sync_state {
            SyncState::DetachedHead => "detached HEAD",
            SyncState::UnbornBranch => "unborn branch",
            _ => self.head_branch.as_deref().unwrap_or("unknown"),
        }
    }

    pub fn is_attention(&self) -> bool {
        self.is_missing
            || !self.kind.is_supported_for_local_status()
            || self.active_operation.is_some()
            || matches!(
                self.sync_state,
                SyncState::DetachedHead
                    | SyncState::UnbornBranch
                    | SyncState::NoUpstream
                    | SyncState::UpstreamMissing
                    | SyncState::UnknownAncestry { .. }
            )
    }

    pub fn is_ahead(&self) -> bool {
        matches!(self.sync_state, SyncState::Ahead { ahead } if ahead > 0)
    }

    pub fn is_diverged(&self) -> bool {
        matches!(self.sync_state, SyncState::Diverged { .. })
    }

    pub fn is_stale(&self) -> bool {
        matches!(self.sync_state, SyncState::Stale)
    }

    pub fn is_modified(&self) -> bool {
        !self.working_tree.is_clean()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanError {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanResult {
    pub checkouts: Vec<CheckoutRecord>,
    pub errors: Vec<ScanError>,
    pub skipped_cycles: usize,
    pub canceled: bool,
    pub scanned_at: DateTime<Utc>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilterPreferences {
    pub only_favorites: bool,
    pub only_ahead: bool,
    pub only_diverged: bool,
    pub only_modified: bool,
    pub only_stale: bool,
    pub only_attention: bool,
    pub show_hidden: bool,
    pub search_query: String,
}

impl FilterPreferences {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn has_active_filter(&self) -> bool {
        self.only_favorites
            || self.only_ahead
            || self.only_diverged
            || self.only_modified
            || self.only_stale
            || self.only_attention
            || self.show_hidden
            || !self.search_query.trim().is_empty()
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortKey {
    #[default]
    Repository,
    WorkingTree,
    Ahead,
    LastChecked,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortDir {
    #[default]
    Asc,
    Desc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppPreferences {
    pub schema_version: u32,
    pub roots: Vec<String>,
    pub exclusions: Vec<String>,
    pub filters: FilterPreferences,
    pub sort_key: SortKey,
    pub sort_dir: SortDir,
    pub dark_theme: bool,
    pub dock_open: bool,
    pub dock_tab: String,
    pub favorite_ids: Vec<String>,
    pub hidden_ids: Vec<String>,
    #[serde(default)]
    pub offline_mode: bool,
    #[serde(default)]
    pub background_paused: bool,
    #[serde(default)]
    pub notifications: crate::notifications::NotificationPreferences,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            schema_version: PREFS_SCHEMA_VERSION,
            roots: Vec::new(),
            exclusions: vec![
                "node_modules".to_owned(),
                "target".to_owned(),
                ".cargo".to_owned(),
                "dist".to_owned(),
                "bin".to_owned(),
                "obj".to_owned(),
            ],
            filters: FilterPreferences::default(),
            sort_key: SortKey::Repository,
            sort_dir: SortDir::Asc,
            dark_theme: false,
            dock_open: true,
            dock_tab: "detail".to_owned(),
            favorite_ids: Vec::new(),
            hidden_ids: Vec::new(),
            offline_mode: false,
            background_paused: false,
            notifications: crate::notifications::NotificationPreferences::default(),
        }
    }
}

/// Evaluates combinable dashboard filters (for example favorite + ahead + modified).
pub fn matches_filters(record: &CheckoutRecord, filters: &FilterPreferences) -> bool {
    if !filters.show_hidden && record.is_hidden {
        return false;
    }
    if filters.only_favorites && !record.is_favorite {
        return false;
    }
    if filters.only_ahead && !record.is_ahead() {
        return false;
    }
    if filters.only_diverged && !record.is_diverged() {
        return false;
    }
    if filters.only_modified && !record.is_modified() {
        return false;
    }
    if filters.only_stale && !record.is_stale() {
        return false;
    }
    if filters.only_attention && !record.is_attention() {
        return false;
    }
    let query = filters.search_query.trim().to_ascii_lowercase();
    if !query.is_empty() {
        let hit = record.owner.to_ascii_lowercase().contains(&query)
            || record.repo_name.to_ascii_lowercase().contains(&query)
            || record.canonical_path.to_ascii_lowercase().contains(&query)
            || record.branch_label().to_ascii_lowercase().contains(&query)
            || record
                .upstream_ref
                .as_deref()
                .is_some_and(|u| u.to_ascii_lowercase().contains(&query));
        if !hit {
            return false;
        }
    }
    true
}

/// Sorts checkout rows numerically with unknown values always placed last.
pub fn compare_checkouts(
    a: &CheckoutRecord,
    b: &CheckoutRecord,
    key: SortKey,
    dir: SortDir,
) -> Ordering {
    let base = match key {
        SortKey::Repository => a
            .display_repo()
            .to_ascii_lowercase()
            .cmp(&b.display_repo().to_ascii_lowercase()),
        SortKey::WorkingTree => a
            .working_tree
            .total_dirty()
            .cmp(&b.working_tree.total_dirty()),
        SortKey::Ahead => match (
            ahead_sort_value(&a.sync_state),
            ahead_sort_value(&b.sync_state),
        ) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => return Ordering::Less,
            (None, Some(_)) => return Ordering::Greater,
            (None, None) => a
                .display_repo()
                .to_ascii_lowercase()
                .cmp(&b.display_repo().to_ascii_lowercase()),
        },
        SortKey::LastChecked => a.last_inspected_at.cmp(&b.last_inspected_at),
    };
    let ordered = match dir {
        SortDir::Asc => base,
        SortDir::Desc => base.reverse(),
    };
    if ordered == Ordering::Equal {
        a.canonical_path
            .to_ascii_lowercase()
            .cmp(&b.canonical_path.to_ascii_lowercase())
    } else {
        ordered
    }
}

fn ahead_sort_value(state: &SyncState) -> Option<usize> {
    match state {
        SyncState::Synced => Some(0),
        SyncState::Ahead { ahead } => Some(*ahead),
        SyncState::Behind { .. } => Some(0),
        SyncState::Diverged { ahead, .. } => Some(*ahead),
        _ => None,
    }
}

/// Normalizes a filesystem path into a stable lowercase checkout key on Windows.
pub fn canonical_checkout_key(path: &str) -> String {
    let trimmed = path.trim().trim_end_matches(['\\', '/']);
    let stripped = trimmed.strip_prefix(r"\\?\").unwrap_or(trimmed);
    #[cfg(windows)]
    {
        stripped.replace('/', "\\").to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        stripped.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str, sync: SyncState, dirty: usize, fav: bool) -> CheckoutRecord {
        CheckoutRecord {
            checkout_id: CheckoutId(format!("c:\\dev\\{name}")),
            shared_git_dir_id: SharedGitDirId(format!("c:\\dev\\{name}\\.git")),
            kind: CheckoutKind::WorkingTree,
            owner: "acme".to_owned(),
            repo_name: name.to_owned(),
            canonical_path: format!("C:\\dev\\{name}"),
            git_dir_path: format!("C:\\dev\\{name}\\.git"),
            remote_slug: Some(format!("github.com/acme/{name}")),
            remote_url: Some(format!("https://github.com/acme/{name}.git")),
            remote_transport: Some(RemoteTransport::Https),
            head_branch: Some("main".to_owned()),
            head_oid: Some("abc".to_owned()),
            latest_commit_subject: Some("init".to_owned()),
            latest_commit_time: None,
            upstream_ref: Some("refs/remotes/origin/main".to_owned()),
            upstream_oid: Some("abc".to_owned()),
            active_operation: None,
            working_tree: WorkingTreeCounts {
                unstaged: dirty,
                ..WorkingTreeCounts::default()
            },
            sync_state: sync,
            is_shallow: false,
            is_missing: false,
            is_favorite: fav,
            is_hidden: false,
            last_inspected_at: Utc::now(),
            unsupported_reason: None,
            linked_repo_id: None,
            last_remote_check_at: None,
            upstream_missing: false,
            remote_sync_label: None,
        }
    }

    #[test]
    fn combines_favorite_ahead_and_modified_filters() {
        let match_row = sample("api", SyncState::Ahead { ahead: 2 }, 1, true);
        let clean_ahead = sample("cli", SyncState::Ahead { ahead: 1 }, 0, true);
        let non_fav = sample("docs", SyncState::Ahead { ahead: 4 }, 2, false);

        let filters = FilterPreferences {
            only_favorites: true,
            only_ahead: true,
            only_modified: true,
            ..FilterPreferences::default()
        };
        assert!(matches_filters(&match_row, &filters));
        assert!(!matches_filters(&clean_ahead, &filters));
        assert!(!matches_filters(&non_fav, &filters));
    }

    #[test]
    fn sorts_unknown_ahead_values_last_in_both_directions() {
        let known = sample("api", SyncState::Ahead { ahead: 2 }, 0, false);
        let unknown = sample("client", SyncState::DetachedHead, 0, false);
        assert_eq!(
            compare_checkouts(&known, &unknown, SortKey::Ahead, SortDir::Asc),
            Ordering::Less
        );
        assert_eq!(
            compare_checkouts(&known, &unknown, SortKey::Ahead, SortDir::Desc),
            Ordering::Less
        );
    }
}
