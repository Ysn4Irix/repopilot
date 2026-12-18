use jiff::Timestamp;
use jiff::tz::TimeZone;
use repopilot_domain::activity::ActivityKind;
use repopilot_domain::checkout::{ChangedFileStatus, CheckoutKind, CheckoutRecord};
use repopilot_domain::monitoring::{FailureCategory, GitHubRepoRecord, SourceSyncState};
use repopilot_domain::sync::{SyncState, UnknownAncestryReason};
use repopilot_strings as s;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Dashboard,
    Activity,
    Operations,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockTab {
    Detail,
    Changes,
    Activity,
    Operations,
}

impl DockTab {
    pub fn as_key(self) -> &'static str {
        match self {
            Self::Detail => "detail",
            Self::Changes => "changes",
            Self::Activity => "activity",
            Self::Operations => "operations",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "changes" => Self::Changes,
            "activity" => Self::Activity,
            "operations" => Self::Operations,
            _ => Self::Detail,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DashboardSelection {
    Checkout(String),
    RemoteRepo(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityKindFilter {
    All,
    Commits,
    Tags,
    Rewrites,
}

impl ActivityKindFilter {
    pub fn matches(self, kind: &ActivityKind) -> bool {
        match self {
            Self::All => true,
            Self::Commits => matches!(kind, ActivityKind::CommitObserved),
            Self::Tags => matches!(
                kind,
                ActivityKind::TagAdded | ActivityKind::TagMoved | ActivityKind::TagRemoved
            ),
            Self::Rewrites => matches!(kind, ActivityKind::HistoryRewritten),
        }
    }
}

pub fn format_activity_kind(kind: &ActivityKind) -> &'static str {
    match kind {
        ActivityKind::CommitObserved => s::EVENT_COMMIT_OBSERVED,
        ActivityKind::HistoryRewritten => s::EVENT_HISTORY_REWRITTEN,
        ActivityKind::TagAdded => s::EVENT_TAG_ADDED,
        ActivityKind::TagMoved => s::EVENT_TAG_MOVED,
        ActivityKind::TagRemoved => s::EVENT_TAG_REMOVED,
    }
}

pub fn checkout_kind_label(kind: CheckoutKind) -> &'static str {
    match kind {
        CheckoutKind::WorkingTree => s::LABEL_CHECKOUT_WORKING,
        CheckoutKind::LinkedWorktree => s::LABEL_CHECKOUT_WORKTREE,
        CheckoutKind::BareRepository => s::LABEL_CHECKOUT_BARE,
        CheckoutKind::UninitializedSubmodule => s::LABEL_CHECKOUT_SUBMODULE,
    }
}

pub fn short_oid(oid: Option<&str>) -> &str {
    match oid {
        Some(full) if full.len() > 7 => &full[..7],
        Some(full) if !full.is_empty() => full,
        _ => "-",
    }
}

pub fn format_recent_tag(repo: Option<&GitHubRepoRecord>) -> String {
    let Some(r) = repo else {
        return "-".to_owned();
    };
    if r.tag_scan_incomplete {
        return s::STATE_TAG_SCAN_INCOMPLETE.to_owned();
    }
    match &r.latest_tag_name {
        Some(name) if !name.is_empty() => name.clone(),
        _ => s::STATE_NO_NEW_TAGS.to_owned(),
    }
}

pub fn format_remote_status(
    repo: &GitHubRepoRecord,
    sync_state: Option<&SourceSyncState>,
    offline: bool,
) -> &'static str {
    if offline {
        return s::STATE_OFFLINE;
    }
    if let Some(st) = sync_state {
        match st.failure_category {
            Some(FailureCategory::Unauthorized)
            | Some(FailureCategory::ForbiddenPolicy)
            | Some(FailureCategory::NotFoundOrInaccessible) => return s::STATE_ACCESS_LOST,
            Some(FailureCategory::PartialScan) => return s::STATE_PARTIAL_DATA,
            Some(FailureCategory::Offline) => return s::STATE_OFFLINE,
            Some(FailureCategory::RateLimited)
            | Some(FailureCategory::RedirectRejected)
            | Some(FailureCategory::NetworkError) => return s::STATE_PARTIAL_DATA,
            None => {}
        }
    }
    if repo.tag_scan_incomplete {
        return s::STATE_TAG_SCAN_INCOMPLETE;
    }
    if repo.last_error.is_some() {
        return s::STATE_PARTIAL_DATA;
    }
    if repo.monitored {
        s::LABEL_MONITORED
    } else {
        s::LABEL_PAUSED
    }
}

pub fn format_working_tree(record: &CheckoutRecord) -> String {
    if record.is_missing {
        return "Missing folder".to_owned();
    }
    match record.kind {
        CheckoutKind::BareRepository => return "Bare repo".to_owned(),
        CheckoutKind::UninitializedSubmodule => return "Uninitialized submodule".to_owned(),
        CheckoutKind::WorkingTree | CheckoutKind::LinkedWorktree => {}
    }
    let wt = record.working_tree;
    if wt.is_clean() {
        return "Clean".to_owned();
    }
    let mut parts = Vec::new();
    if wt.conflicted > 0 {
        parts.push(format!("{} conflict", wt.conflicted));
    }
    if wt.staged > 0 {
        parts.push(format!("{} staged", wt.staged));
    }
    if wt.unstaged > 0 {
        parts.push(format!("{} modified", wt.unstaged));
    }
    if wt.untracked > 0 {
        parts.push(format!("{} untracked", wt.untracked));
    }
    parts.join(", ")
}

pub fn format_sync_state(record: &CheckoutRecord) -> String {
    if record.is_missing {
        return "Missing".to_owned();
    }
    if record.upstream_missing {
        return s::STATE_UPSTREAM_MISSING.to_owned();
    }
    if let Some(op) = &record.active_operation {
        return format!("In progress: {op}");
    }
    match &record.sync_state {
        SyncState::Synced => "Synced".to_owned(),
        SyncState::Ahead { ahead } => format!("{ahead} ahead, 0 behind"),
        SyncState::Behind { behind } => format!("0 ahead, {behind} behind"),
        SyncState::Diverged { ahead, behind } => format!("{ahead} ahead, {behind} behind"),
        SyncState::UnbornBranch => "Unborn branch".to_owned(),
        SyncState::DetachedHead => "Detached HEAD".to_owned(),
        SyncState::NoUpstream => "No upstream".to_owned(),
        SyncState::UpstreamMissing => s::STATE_UPSTREAM_MISSING.to_owned(),
        SyncState::UnknownAncestry { reason } => match reason {
            UnknownAncestryReason::ShallowBoundary => "Unknown (shallow)".to_owned(),
            UnknownAncestryReason::NoCommonHistory => "Unknown (no base)".to_owned(),
            UnknownAncestryReason::MissingObjects => "Unknown (missing obj)".to_owned(),
        },
        SyncState::Stale => "Stale".to_owned(),
    }
}

pub fn format_changed_status(status: ChangedFileStatus) -> &'static str {
    match status {
        ChangedFileStatus::Staged => "Staged",
        ChangedFileStatus::Unstaged => "Modified",
        ChangedFileStatus::StagedAndUnstaged => "Staged + modified",
        ChangedFileStatus::Untracked => "Untracked",
        ChangedFileStatus::Conflicted => "Conflicted",
    }
}

pub fn format_age(now: Timestamp, then: Timestamp) -> String {
    let secs = now.duration_since(then).as_secs().max(0);
    if secs < 60 {
        "Just now".to_owned()
    } else if secs < 3600 {
        format!("{} min ago", secs / 60)
    } else if secs < 86_400 {
        format!("{} hr ago", secs / 3600)
    } else {
        TimeZone::UTC.to_datetime(then).date().to_string()
    }
}
