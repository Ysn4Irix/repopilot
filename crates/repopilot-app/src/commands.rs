use std::fmt;

use repopilot_domain::activity::ActivityEvent;
use repopilot_domain::bulk::BulkBatchRecord;
use repopilot_domain::checkout::{AppPreferences, ChangedFile, CheckoutRecord, ScanError};
use repopilot_domain::groups::SavedGroup;
use repopilot_domain::identity::RepoIdentity;
use repopilot_domain::monitoring::{ConnectionRecord, GitHubRepoRecord, SourceSyncState};
use repopilot_domain::notifications::{CoalescedAlert, NotificationPreferences};
use repopilot_domain::push::{
    OperationRecord, PushBlocker, PushFileDiff, PushOutcome, PushReviewPreview,
};
use zeroize::Zeroizing;

pub enum AppCommand {
    LoadCached,
    ScanRoots {
        roots: Vec<String>,
        exclusions: Vec<String>,
    },
    RefreshAll,
    RefreshCheckout {
        checkout_id: String,
        path: String,
    },
    LoadChanges {
        checkout_id: String,
        path: String,
    },
    RelocateCheckout {
        old_id: String,
        new_path: String,
    },
    SetActiveCheckout {
        checkout_id: Option<String>,
    },
    SavePreferences(AppPreferences),
    CancelScan,
    ConnectGitHub {
        token: Zeroizing<String>,
        owner_scope: String,
        allow_session_fallback: bool,
        allow_push: bool,
    },
    SetConnectionPushEnabled {
        connection_id: String,
        allow_push: bool,
    },
    DisconnectConnection {
        connection_id: String,
    },
    PreparePush {
        checkout_id: String,
    },
    ConfirmPush {
        preview_id: String,
    },
    CancelPush {
        preview_id: String,
    },
    LoadPushFileDiff {
        preview_id: String,
        path: String,
    },
    ReconcileOperation {
        operation_id: String,
    },
    PrepareBulkPush {
        checkout_ids: Vec<String>,
    },
    ConfirmBulkPush {
        batch_id: String,
    },
    CancelBulkPush {
        batch_id: String,
    },
    StopBulkPush,
    SaveGroup {
        name: String,
        checkout_ids: Vec<String>,
        repo_ids: Vec<u64>,
    },
    DeleteGroup {
        group_id: String,
    },
    SetNotificationPreferences(NotificationPreferences),
    DismissAlerts,
    LoadDiagnostics,
    RefreshGitHubAll,
    RefreshGitHubRepo {
        repo_id: u64,
    },
    ToggleRepoMonitored {
        repo_id: u64,
        monitored: bool,
    },
    ToggleRepoFavorite {
        repo_id: u64,
        favorite: bool,
    },
    LinkCheckoutRepo {
        checkout_id: String,
        repo: Option<RepoIdentity>,
    },
    MarkEventRead {
        event_id: String,
    },
    MarkAllEventsRead,
    SetOfflineMode(bool),
    SetBackgroundPaused(bool),
    ClearLocalData,
    Shutdown,
}

impl AppCommand {
    /// Moves a plaintext token buffer into a `Zeroizing<String>` without copying it.
    pub fn connect_github(
        token: String,
        owner_scope: String,
        allow_session_fallback: bool,
        allow_push: bool,
    ) -> Self {
        Self::ConnectGitHub {
            token: Zeroizing::new(token),
            owner_scope,
            allow_session_fallback,
            allow_push,
        }
    }
}

impl fmt::Debug for AppCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConnectGitHub {
                owner_scope,
                allow_session_fallback,
                allow_push,
                ..
            } => f
                .debug_struct("ConnectGitHub")
                .field("token", &"[REDACTED]")
                .field("owner_scope", owner_scope)
                .field("allow_session_fallback", allow_session_fallback)
                .field("allow_push", allow_push)
                .finish(),
            Self::SetConnectionPushEnabled {
                connection_id,
                allow_push,
            } => f
                .debug_struct("SetConnectionPushEnabled")
                .field("connection_id", connection_id)
                .field("allow_push", allow_push)
                .finish(),
            Self::PreparePush { checkout_id } => f
                .debug_struct("PreparePush")
                .field("checkout_id", checkout_id)
                .finish(),
            Self::ConfirmPush { preview_id } => f
                .debug_struct("ConfirmPush")
                .field("preview_id", preview_id)
                .finish(),
            Self::CancelPush { preview_id } => f
                .debug_struct("CancelPush")
                .field("preview_id", preview_id)
                .finish(),
            Self::LoadPushFileDiff { preview_id, path } => f
                .debug_struct("LoadPushFileDiff")
                .field("preview_id", preview_id)
                .field("path", path)
                .finish(),
            Self::ReconcileOperation { operation_id } => f
                .debug_struct("ReconcileOperation")
                .field("operation_id", operation_id)
                .finish(),
            Self::PrepareBulkPush { checkout_ids } => f
                .debug_struct("PrepareBulkPush")
                .field("count", &checkout_ids.len())
                .finish(),
            Self::ConfirmBulkPush { batch_id } => f
                .debug_struct("ConfirmBulkPush")
                .field("batch_id", batch_id)
                .finish(),
            Self::CancelBulkPush { batch_id } => f
                .debug_struct("CancelBulkPush")
                .field("batch_id", batch_id)
                .finish(),
            Self::StopBulkPush => f.write_str("StopBulkPush"),
            Self::SaveGroup { name, .. } => {
                f.debug_struct("SaveGroup").field("name", name).finish()
            }
            Self::DeleteGroup { group_id } => f
                .debug_struct("DeleteGroup")
                .field("group_id", group_id)
                .finish(),
            Self::SetNotificationPreferences(_) => f.write_str("SetNotificationPreferences"),
            Self::DismissAlerts => f.write_str("DismissAlerts"),
            Self::LoadDiagnostics => f.write_str("LoadDiagnostics"),
            Self::LoadCached => f.write_str("LoadCached"),
            Self::ScanRoots { roots, .. } => {
                f.debug_struct("ScanRoots").field("roots", roots).finish()
            }
            Self::RefreshAll => f.write_str("RefreshAll"),
            Self::RefreshCheckout { checkout_id, .. } => f
                .debug_struct("RefreshCheckout")
                .field("checkout_id", checkout_id)
                .finish(),
            Self::LoadChanges { checkout_id, .. } => f
                .debug_struct("LoadChanges")
                .field("checkout_id", checkout_id)
                .finish(),
            Self::RelocateCheckout { old_id, .. } => f
                .debug_struct("RelocateCheckout")
                .field("old_id", old_id)
                .finish(),
            Self::SetActiveCheckout { checkout_id } => f
                .debug_struct("SetActiveCheckout")
                .field("checkout_id", checkout_id)
                .finish(),
            Self::SavePreferences(_) => f.write_str("SavePreferences"),
            Self::CancelScan => f.write_str("CancelScan"),
            Self::DisconnectConnection { connection_id } => f
                .debug_struct("DisconnectConnection")
                .field("connection_id", connection_id)
                .finish(),
            Self::RefreshGitHubAll => f.write_str("RefreshGitHubAll"),
            Self::RefreshGitHubRepo { repo_id } => f
                .debug_struct("RefreshGitHubRepo")
                .field("repo_id", repo_id)
                .finish(),
            Self::ToggleRepoMonitored { repo_id, monitored } => f
                .debug_struct("ToggleRepoMonitored")
                .field("repo_id", repo_id)
                .field("monitored", monitored)
                .finish(),
            Self::ToggleRepoFavorite { repo_id, favorite } => f
                .debug_struct("ToggleRepoFavorite")
                .field("repo_id", repo_id)
                .field("favorite", favorite)
                .finish(),
            Self::LinkCheckoutRepo { checkout_id, repo } => f
                .debug_struct("LinkCheckoutRepo")
                .field("checkout_id", checkout_id)
                .field("repo", repo)
                .finish(),
            Self::MarkEventRead { event_id } => f
                .debug_struct("MarkEventRead")
                .field("event_id", event_id)
                .finish(),
            Self::MarkAllEventsRead => f.write_str("MarkAllEventsRead"),
            Self::SetOfflineMode(v) => f.debug_tuple("SetOfflineMode").field(v).finish(),
            Self::SetBackgroundPaused(v) => f.debug_tuple("SetBackgroundPaused").field(v).finish(),
            Self::ClearLocalData => f.write_str("ClearLocalData"),
            Self::Shutdown => f.write_str("Shutdown"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    CacheLoaded {
        prefs: AppPreferences,
        checkouts: Vec<CheckoutRecord>,
        connections: Vec<ConnectionRecord>,
        github_repos: Vec<GitHubRepoRecord>,
        activity_events: Vec<ActivityEvent>,
        sync_states: Vec<SourceSyncState>,
        operations: Vec<OperationRecord>,
        saved_groups: Vec<SavedGroup>,
        bulk_batches: Vec<BulkBatchRecord>,
        alerts: Vec<CoalescedAlert>,
        offline: bool,
        background_paused: bool,
    },
    ScanStarted,
    ScanFinished {
        checkouts: Vec<CheckoutRecord>,
        errors: Vec<ScanError>,
        skipped_cycles: usize,
        canceled: bool,
    },
    CheckoutUpdated {
        checkout: CheckoutRecord,
    },
    CheckoutMissing {
        checkout_id: String,
    },
    ChangesLoaded {
        checkout_id: String,
        files: Vec<ChangedFile>,
    },
    Relocated {
        old_id: String,
        new_checkout: CheckoutRecord,
    },
    MonitoringUpdated {
        connections: Vec<ConnectionRecord>,
        github_repos: Vec<GitHubRepoRecord>,
        activity_events: Vec<ActivityEvent>,
        sync_states: Vec<SourceSyncState>,
        rate_remaining: Option<u32>,
        rate_limit: Option<u32>,
    },
    CheckoutsReplaced {
        checkouts: Vec<CheckoutRecord>,
    },
    PushPreviewReady {
        preview: PushReviewPreview,
    },
    PushBlocked {
        checkout_id: String,
        blockers: Vec<PushBlocker>,
        reasons: Vec<String>,
        github_url: Option<String>,
        folder_path: String,
    },
    PushFileDiffLoaded {
        preview_id: String,
        diff: PushFileDiff,
    },
    PushCompleted {
        preview_id: String,
        outcome: PushOutcome,
        operation: Option<OperationRecord>,
    },
    OperationsUpdated {
        operations: Vec<OperationRecord>,
    },
    BulkPreviewReady {
        batch: BulkBatchRecord,
    },
    BulkBatchUpdated {
        batch: BulkBatchRecord,
    },
    BulkBatchesUpdated {
        batches: Vec<BulkBatchRecord>,
    },
    GroupsUpdated {
        groups: Vec<SavedGroup>,
    },
    AlertsUpdated {
        alerts: Vec<CoalescedAlert>,
    },
    DiagnosticsLoaded {
        lines: Vec<String>,
    },
    DataCleared,
    StatusNotice(String),
    Error(String),
}
