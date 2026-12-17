use chrono::{DateTime, Utc};
use repopilot_domain::checkout::{ChangedFileStatus, CheckoutKind, CheckoutRecord};
use repopilot_domain::sync::{SyncState, UnknownAncestryReason};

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
        SyncState::UpstreamMissing => "Upstream missing".to_owned(),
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

pub fn format_age(now: DateTime<Utc>, then: DateTime<Utc>) -> String {
    let secs = now.signed_duration_since(then).num_seconds().max(0);
    if secs < 60 {
        "Just now".to_owned()
    } else if secs < 3600 {
        format!("{} min ago", secs / 60)
    } else if secs < 86_400 {
        format!("{} hr ago", secs / 3600)
    } else {
        then.format("%Y-%m-%d").to_string()
    }
}
