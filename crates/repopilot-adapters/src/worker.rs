use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use jiff::{SignedDuration, Timestamp};
use repopilot_app::bulk::BulkPushCoordinator;
use repopilot_app::commands::{AppCommand, AppEvent};
use repopilot_app::inventory::{apply_user_flags, merge_scan_results, relocate_checkout};
use repopilot_app::monitoring::{
    deduplicate_events, enforce_retention, merge_github_inventory, purge_connection_data,
};
use repopilot_app::ports::{
    LocalScannerPort, OperationStorePort, PortError, PreferencesStorePort, PushPrecheckSnapshot,
    PushTransportPort, TransportPushResult,
};
use repopilot_app::publishing::PushCoordinator;
use repopilot_app::scheduler::GenerationGate;
use repopilot_domain::activity::{ActivityEvent, ActivityKind, diff_tag_snapshots};
use repopilot_domain::bulk::{BulkBatchRecord, BulkBatchStatus, BulkItemStatus, BulkPushItem};
use repopilot_domain::checkout::{AppPreferences, CheckoutRecord, canonical_checkout_key};
use repopilot_domain::freshness::background_request_allowance;
use repopilot_domain::groups::{SavedGroup, normalize_group_name};
use repopilot_domain::identity::{RemoteTransport, RepoIdentity, normalize_github_remote};
use repopilot_domain::monitoring::{
    BranchSnapshot, CommitSummary, ConnectionRecord, FailureCategory, GitHubRepoRecord,
    SourceSyncState, compute_backoff_seconds, diff_branch_commits, find_remote_match,
    is_source_overdue,
};
use repopilot_domain::notifications::{CoalescedAlert, PendingAlert, coalesce_alerts};
use repopilot_domain::push::{
    OperationPhase, OperationRecord, PushBlocker, PushEligibilityInput, PushOutcome, PushPlan,
    PushReviewPreview, check_push_eligibility,
};
use repopilot_domain::sync::SyncState;
use zeroize::Zeroizing;

use crate::diagnostics::{LogSanitizer, RotatingLogWriter};
use crate::fakes::SystemClock;
use crate::git2_adapter::{
    ExpectedPushUpdate, collect_push_preview_details, fetch_comparison_ref, inspect_push_preflight,
    is_fast_forward_ancestor, preflight_no_redirect, push_single_branch_guarded,
    read_push_file_diff, read_remote_ref_oid_via_ls_remote, validate_github_https_url,
};
use crate::github_adapter::{ConditionalFetch, GitHubRestAdapter, RateLimitInfo};
use crate::keyring_store::{CredentialBroker, OsKeyringStore, SecretPersistence};
use crate::redb_store::RedbStore;
use crate::scanner::Git2LocalScanner;
use crate::watcher::LocalCheckoutWatcher;

const ACTIVE_FALLBACK_INTERVAL: Duration = Duration::from_secs(30);
const INACTIVE_FALLBACK_INTERVAL: Duration = Duration::from_secs(300);
const REPO_POLL_INTERVAL_SECS: i64 = 300;
const INVENTORY_POLL_INTERVAL_SECS: i64 = 600;
const LOG_RETENTION_DAYS: i64 = 30;
const PERSISTENCE_KEYRING: &str = "Windows Credential Manager";
const PERSISTENCE_SESSION: &str = "Session-only memory";

/// Returns the per-user local cache path (`%LOCALAPPDATA%\RepoPilot\cache.redb` on Windows).
pub fn default_cache_path() -> PathBuf {
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local_app_data)
            .join("RepoPilot")
            .join("cache.redb");
    }
    PathBuf::from("repopilot-cache.redb")
}

/// Spawns the background local-inventory and GitHub-monitoring worker so I/O never blocks the UI thread.
pub fn spawn_local_worker(
    db_path: PathBuf,
    on_repaint: Arc<dyn Fn() + Send + Sync>,
) -> (mpsc::Sender<AppCommand>, mpsc::Receiver<AppEvent>) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<AppCommand>();
    let (evt_tx, evt_rx) = mpsc::channel::<AppEvent>();
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let cancel_for_thread = cancel_flag.clone();

    std::thread::spawn(move || {
        let log_dir = db_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("logs");
        let store = match RedbStore::open(&db_path) {
            Ok(s) => s,
            Err(err) => {
                emit(
                    &evt_tx,
                    &on_repaint,
                    AppEvent::Error(format!(
                        "Unable to open local cache at {}: {err}",
                        db_path.display()
                    )),
                );
                return;
            }
        };

        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(r) => Some(Arc::new(r)),
            Err(err) => {
                emit(
                    &evt_tx,
                    &on_repaint,
                    AppEvent::Error(format!("Unable to initialize async runtime: {err}")),
                );
                None
            }
        };

        let github = GitHubRestAdapter::github_com().ok();
        let broker = CredentialBroker::with_keyring(Arc::new(OsKeyringStore::default()));
        let mut ctx = WorkerContext::new(
            store,
            broker,
            github,
            rt,
            RotatingLogWriter::new(log_dir, LOG_RETENTION_DAYS),
            evt_tx,
            on_repaint,
            cancel_for_thread,
        );
        ctx.run(cmd_rx);
    });

    (cmd_tx, evt_rx)
}

struct WorkerContext {
    store: RedbStore,
    scanner: Git2LocalScanner,
    broker: CredentialBroker,
    github: Option<GitHubRestAdapter>,
    rt: Option<Arc<tokio::runtime::Runtime>>,
    sanitizer: LogSanitizer,
    logger: RotatingLogWriter,
    generation_gate: GenerationGate,
    evt_tx: mpsc::Sender<AppEvent>,
    on_repaint: Arc<dyn Fn() + Send + Sync>,
    cancel_flag: Arc<AtomicBool>,
    prefs: AppPreferences,
    checkouts: Vec<CheckoutRecord>,
    connections: Vec<ConnectionRecord>,
    github_repos: Vec<GitHubRepoRecord>,
    activity_events: Vec<ActivityEvent>,
    sync_states: HashMap<String, SourceSyncState>,
    commits_by_repo: BTreeMap<u64, Vec<CommitSummary>>,
    tag_peel_cache: HashMap<String, String>,
    backoff_attempts: HashMap<String, u32>,
    rate_remaining: Option<u32>,
    rate_limit: Option<u32>,
    enable_comparison_fetch: bool,
    active_checkout_id: Option<String>,
    push_coordinator: PushCoordinator,
    bulk_coordinator: BulkPushCoordinator,
    operations: Vec<OperationRecord>,
    bulk_batches: Vec<BulkBatchRecord>,
    saved_groups: Vec<SavedGroup>,
    seen_alert_ids: HashSet<String>,
    active_alerts: Vec<CoalescedAlert>,
    bulk_stop_flag: Arc<AtomicBool>,
    active_push_repos: HashSet<String>,
    preview_counter: u64,
    batch_counter: u64,
    #[cfg(test)]
    test_push_transport: Option<Arc<dyn PushTransportPort>>,
}

impl WorkerContext {
    #[allow(clippy::too_many_arguments)]
    fn new(
        store: RedbStore,
        broker: CredentialBroker,
        github: Option<GitHubRestAdapter>,
        rt: Option<Arc<tokio::runtime::Runtime>>,
        logger: RotatingLogWriter,
        evt_tx: mpsc::Sender<AppEvent>,
        on_repaint: Arc<dyn Fn() + Send + Sync>,
        cancel_flag: Arc<AtomicBool>,
    ) -> Self {
        let mut prefs = store.load_preferences().unwrap_or_default();
        let mut checkouts = store.load_checkouts().unwrap_or_default();
        apply_user_flags(&mut checkouts, &prefs);
        let connections = store.load_connections().unwrap_or_default();
        let github_repos = store.load_github_repos().unwrap_or_default();
        let activity_events = store.load_activity_events().unwrap_or_default();
        let sync_states: HashMap<String, SourceSyncState> = store
            .load_sync_states()
            .unwrap_or_default()
            .into_iter()
            .map(|s| (s.source_key.clone(), s))
            .collect();
        let operations = store.load_operations().unwrap_or_default();
        let bulk_batches = store.load_bulk_batches().unwrap_or_default();
        let saved_groups = store.load_saved_groups().unwrap_or_default();
        prefs.schema_version = repopilot_domain::checkout::PREFS_SCHEMA_VERSION;

        Self {
            store,
            scanner: Git2LocalScanner::new(),
            broker,
            github,
            rt,
            sanitizer: LogSanitizer::new(),
            logger,
            generation_gate: GenerationGate::new(),
            evt_tx,
            on_repaint,
            cancel_flag,
            prefs,
            checkouts,
            connections,
            github_repos,
            activity_events,
            sync_states,
            commits_by_repo: BTreeMap::new(),
            tag_peel_cache: HashMap::new(),
            backoff_attempts: HashMap::new(),
            rate_remaining: None,
            rate_limit: None,
            enable_comparison_fetch: true,
            active_checkout_id: None,
            push_coordinator: PushCoordinator::new(),
            bulk_coordinator: BulkPushCoordinator::new(),
            operations,
            bulk_batches,
            saved_groups,
            seen_alert_ids: HashSet::new(),
            active_alerts: Vec::new(),
            bulk_stop_flag: Arc::new(AtomicBool::new(false)),
            active_push_repos: HashSet::new(),
            preview_counter: 0,
            batch_counter: 0,
            #[cfg(test)]
            test_push_transport: None,
        }
    }

    fn run(&mut self, cmd_rx: mpsc::Receiver<AppCommand>) {
        let (watch_tx, watch_rx) = mpsc::channel::<PathBuf>();
        let mut watcher = LocalCheckoutWatcher::start(watch_tx).ok();
        sync_watcher(&mut watcher, &self.checkouts);

        let mut last_active_check = Instant::now();
        let mut last_inactive_check = Instant::now();
        let mut last_background_tick = Instant::now();

        loop {
            while let Ok(changed_path) = watch_rx.try_recv() {
                let target_pair = match_checkout_for_path(&self.checkouts, &changed_path)
                    .map(|t| (t.checkout_id.0.clone(), t.canonical_path.clone()));
                if let Some((target_id, target_path)) = target_pair {
                    self.refresh_single(&target_id, &target_path);
                }
            }

            match cmd_rx.recv_timeout(Duration::from_millis(250)) {
                Ok(cmd) => {
                    if !self.handle_command(cmd, &mut watcher) {
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if last_active_check.elapsed() >= ACTIVE_FALLBACK_INTERVAL
                        && let Some(active_id) = self.active_checkout_id.clone()
                        && let Some(rec) = self
                            .checkouts
                            .iter()
                            .find(|r| r.checkout_id.0 == active_id && !r.is_missing)
                            .cloned()
                    {
                        self.refresh_single(&rec.checkout_id.0, &rec.canonical_path);
                        last_active_check = Instant::now();
                    }

                    if last_inactive_check.elapsed() >= INACTIVE_FALLBACK_INTERVAL {
                        let inactive: Vec<(String, String)> = self
                            .checkouts
                            .iter()
                            .filter(|r| !r.is_missing)
                            .filter(|r| {
                                Some(r.checkout_id.0.as_str()) != self.active_checkout_id.as_deref()
                            })
                            .map(|r| (r.checkout_id.0.clone(), r.canonical_path.clone()))
                            .collect();
                        for (id, path) in inactive {
                            self.refresh_single(&id, &path);
                        }
                        last_inactive_check = Instant::now();
                    }

                    if last_background_tick.elapsed() >= Duration::from_secs(30) {
                        self.run_scheduled_poll_if_due(Timestamp::now());
                        last_background_tick = Instant::now();
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    fn handle_command(
        &mut self,
        cmd: AppCommand,
        watcher: &mut Option<LocalCheckoutWatcher>,
    ) -> bool {
        match cmd {
            AppCommand::Shutdown => return false,
            AppCommand::CancelScan => {
                self.cancel_flag.store(true, Ordering::Relaxed);
            }
            AppCommand::LoadCached => {
                self.emit_event(AppEvent::CacheLoaded {
                    prefs: self.prefs.clone(),
                    checkouts: self.checkouts.clone(),
                    connections: self.connections.clone(),
                    github_repos: self.github_repos.clone(),
                    activity_events: self.activity_events.clone(),
                    sync_states: self.sorted_sync_states(),
                    operations: self.operations.clone(),
                    saved_groups: self.saved_groups.clone(),
                    bulk_batches: self.bulk_batches.clone(),
                    alerts: self.active_alerts.clone(),
                    offline: self.prefs.offline_mode,
                    background_paused: self.prefs.background_paused,
                });
            }
            AppCommand::SavePreferences(next_prefs) => {
                let offline = self.prefs.offline_mode;
                let paused = self.prefs.background_paused;
                let notifications = self.prefs.notifications.clone();
                self.prefs = next_prefs;
                self.prefs.offline_mode = offline;
                self.prefs.background_paused = paused;
                self.prefs.notifications = notifications;
                apply_user_flags(&mut self.checkouts, &self.prefs);
                if let Err(err) = self.store.save_preferences(&self.prefs) {
                    self.report_error(format!("Failed to save preferences: {err}"));
                }
                let _ = self.store.save_checkouts(&self.checkouts);
            }
            AppCommand::SetActiveCheckout { checkout_id } => {
                self.active_checkout_id = checkout_id;
            }
            AppCommand::ScanRoots { roots, exclusions } => {
                self.cancel_flag.store(false, Ordering::Relaxed);
                self.prefs.roots = roots.clone();
                self.prefs.exclusions = exclusions.clone();
                let _ = self.store.save_preferences(&self.prefs);
                self.emit_event(AppEvent::ScanStarted);
                let res = self
                    .scanner
                    .scan_roots(&roots, &exclusions, &self.cancel_flag);
                let errors = res.errors.clone();
                let skipped_cycles = res.skipped_cycles;
                let canceled = res.canceled;
                self.checkouts = merge_scan_results(&self.checkouts, res, &self.prefs);
                let _ = self.store.save_checkouts(&self.checkouts);
                sync_watcher(watcher, &self.checkouts);
                self.emit_event(AppEvent::ScanFinished {
                    checkouts: self.checkouts.clone(),
                    errors,
                    skipped_cycles,
                    canceled,
                });
            }
            AppCommand::RefreshAll => {
                self.cancel_flag.store(false, Ordering::Relaxed);
                self.emit_event(AppEvent::ScanStarted);
                let res = self.scanner.scan_roots(
                    &self.prefs.roots,
                    &self.prefs.exclusions,
                    &self.cancel_flag,
                );
                let errors = res.errors.clone();
                let skipped_cycles = res.skipped_cycles;
                let canceled = res.canceled;
                self.checkouts = merge_scan_results(&self.checkouts, res, &self.prefs);
                let _ = self.store.save_checkouts(&self.checkouts);
                sync_watcher(watcher, &self.checkouts);
                self.emit_event(AppEvent::ScanFinished {
                    checkouts: self.checkouts.clone(),
                    errors,
                    skipped_cycles,
                    canceled,
                });
            }
            AppCommand::RefreshCheckout { checkout_id, path } => {
                self.refresh_single(&checkout_id, &path);
            }
            AppCommand::LoadChanges { checkout_id, path } => {
                match self.scanner.list_changed_files(Path::new(&path)) {
                    Ok(files) => {
                        self.emit_event(AppEvent::ChangesLoaded { checkout_id, files });
                    }
                    Err(err) => {
                        self.report_error(format!("Failed to list changes: {err}"));
                    }
                }
            }
            AppCommand::RelocateCheckout { old_id, new_path } => {
                match self.scanner.inspect_checkout(Path::new(&new_path)) {
                    Ok(new_rec) => {
                        relocate_checkout(
                            &mut self.checkouts,
                            &mut self.prefs,
                            &old_id,
                            new_rec.clone(),
                        );
                        let _ = self.store.save_preferences(&self.prefs);
                        let _ = self.store.save_checkouts(&self.checkouts);
                        sync_watcher(watcher, &self.checkouts);
                        self.emit_event(AppEvent::Relocated {
                            old_id,
                            new_checkout: new_rec,
                        });
                    }
                    Err(err) => {
                        self.report_error(format!("Cannot relocate checkout: {err}"));
                    }
                }
            }
            AppCommand::ConnectGitHub {
                token,
                owner_scope,
                allow_session_fallback,
                allow_push,
            } => {
                self.connect_github(token, owner_scope, allow_session_fallback, allow_push);
            }
            AppCommand::SetConnectionPushEnabled {
                connection_id,
                allow_push,
            } => {
                if let Some(conn) = self
                    .connections
                    .iter_mut()
                    .find(|c| c.connection_id == connection_id)
                {
                    conn.allow_push = allow_push;
                    let _ = self.store.save_connections(&self.connections);
                    self.emit_monitoring_updated();
                }
            }
            AppCommand::DisconnectConnection { connection_id } => {
                self.disconnect_connection(&connection_id);
            }
            AppCommand::PreparePush { checkout_id } => {
                self.prepare_push(&checkout_id);
            }
            AppCommand::ConfirmPush { preview_id } => {
                self.confirm_push(&preview_id);
            }
            AppCommand::CancelPush { preview_id } => {
                self.cancel_push(&preview_id);
            }
            AppCommand::LoadPushFileDiff { preview_id, path } => {
                self.load_push_file_diff(&preview_id, &path);
            }
            AppCommand::ReconcileOperation { operation_id } => {
                self.reconcile_operation(&operation_id);
            }
            AppCommand::PrepareBulkPush { checkout_ids } => {
                self.prepare_bulk_push(&checkout_ids);
            }
            AppCommand::ConfirmBulkPush { batch_id } => {
                self.confirm_bulk_push(&batch_id);
            }
            AppCommand::CancelBulkPush { batch_id } => {
                self.cancel_bulk_push(&batch_id);
            }
            AppCommand::StopBulkPush => {
                self.bulk_stop_flag.store(true, Ordering::Relaxed);
            }
            AppCommand::SaveGroup {
                name,
                checkout_ids,
                repo_ids,
            } => {
                self.save_group(name, checkout_ids, repo_ids);
            }
            AppCommand::DeleteGroup { group_id } => {
                self.saved_groups.retain(|g| g.group_id != group_id);
                let _ = self.store.save_saved_groups(&self.saved_groups);
                self.emit_event(AppEvent::GroupsUpdated {
                    groups: self.saved_groups.clone(),
                });
            }
            AppCommand::SetNotificationPreferences(notif_prefs) => {
                self.prefs.notifications = notif_prefs;
                let _ = self.store.save_preferences(&self.prefs);
            }
            AppCommand::DismissAlerts => {
                self.active_alerts.clear();
                self.emit_event(AppEvent::AlertsUpdated { alerts: Vec::new() });
            }
            AppCommand::LoadDiagnostics => {
                let lines = self.logger.read_recent_sanitized(&self.sanitizer, 100);
                self.emit_event(AppEvent::DiagnosticsLoaded { lines });
            }
            AppCommand::RefreshGitHubAll => {
                self.refresh_github_all(true, Timestamp::now());
            }
            AppCommand::RefreshGitHubRepo { repo_id } => {
                self.refresh_github_repo(repo_id, true, Timestamp::now());
            }
            AppCommand::ToggleRepoMonitored { repo_id, monitored } => {
                if let Some(repo) = self
                    .github_repos
                    .iter_mut()
                    .find(|r| r.identity.github_repo_id == repo_id)
                {
                    repo.monitored = monitored;
                    let _ = self.store.save_github_repos(&self.github_repos);
                    self.emit_monitoring_updated();
                }
            }
            AppCommand::ToggleRepoFavorite { repo_id, favorite } => {
                if let Some(repo) = self
                    .github_repos
                    .iter_mut()
                    .find(|r| r.identity.github_repo_id == repo_id)
                {
                    repo.is_favorite = favorite;
                    let _ = self.store.save_github_repos(&self.github_repos);
                    self.emit_monitoring_updated();
                }
            }
            AppCommand::LinkCheckoutRepo { checkout_id, repo } => {
                self.link_checkout_repo(&checkout_id, repo);
            }
            AppCommand::MarkEventRead { event_id } => {
                if let Some(ev) = self.activity_events.iter_mut().find(|e| e.id == event_id) {
                    ev.read = true;
                    let _ = self.store.save_activity_events(&self.activity_events);
                    self.emit_monitoring_updated();
                }
            }
            AppCommand::MarkAllEventsRead => {
                for ev in &mut self.activity_events {
                    ev.read = true;
                }
                let _ = self.store.save_activity_events(&self.activity_events);
                self.emit_monitoring_updated();
            }
            AppCommand::SetOfflineMode(enabled) => {
                self.prefs.offline_mode = enabled;
                let _ = self.store.save_preferences(&self.prefs);
                self.emit_event(AppEvent::StatusNotice(if enabled {
                    "Offline mode enabled".to_owned()
                } else {
                    "Offline mode disabled".to_owned()
                }));
            }
            AppCommand::SetBackgroundPaused(paused) => {
                self.prefs.background_paused = paused;
                let _ = self.store.save_preferences(&self.prefs);
                self.emit_event(AppEvent::StatusNotice(if paused {
                    "Background polling paused".to_owned()
                } else {
                    "Background polling resumed".to_owned()
                }));
            }
            AppCommand::ClearLocalData => {
                self.clear_local_data(watcher);
            }
        }
        true
    }

    fn connect_github(
        &mut self,
        raw_token: Zeroizing<String>,
        owner_scope: String,
        allow_session_fallback: bool,
        allow_push: bool,
    ) {
        let token = Zeroizing::new(raw_token.trim().to_owned());
        if token.is_empty() {
            self.report_error("Enter a GitHub fine-grained personal access token.".to_owned());
            return;
        }
        self.sanitizer.register_secret(&token);

        if self.prefs.offline_mode {
            self.report_error("Cannot connect to GitHub while offline mode is enabled.".to_owned());
            return;
        }
        let (Some(adapter), Some(rt)) = (self.github.clone(), self.rt.as_ref()) else {
            self.report_error("GitHub client is unavailable.".to_owned());
            return;
        };

        let user_res = rt.block_on(adapter.fetch_authenticated_user(&token));
        let (user, rate) = match user_res {
            Ok(pair) => pair,
            Err(err) => {
                let msg = self
                    .sanitizer
                    .sanitize(&format!("GitHub connection failed: {err}"));
                self.report_error(msg);
                return;
            }
        };
        self.record_rate(&rate);

        let connection_id = format!("gh-{}", user.id);
        let handle = format!("conn-{}", user.id);
        let persistence = match self.broker.store(&handle, &token, allow_session_fallback) {
            Ok(SecretPersistence::OsKeyring) => PERSISTENCE_KEYRING,
            Ok(SecretPersistence::SessionOnly) => PERSISTENCE_SESSION,
            Err(err) => {
                let msg = self.sanitizer.sanitize(&format!(
                    "Unable to save token in Windows Credential Manager: {err}. Enable session-only fallback if you want temporary in-memory access."
                ));
                self.report_error(msg);
                return;
            }
        };

        let record = ConnectionRecord {
            connection_id: connection_id.clone(),
            github_user_id: user.id,
            login: user.login.clone(),
            owner_scope: owner_scope.trim().to_owned(),
            credential_handle: handle,
            persistence_label: persistence.to_owned(),
            last_validated_at: Some(Timestamp::now()),
            last_error: None,
            allow_push,
        };
        self.connections
            .retain(|c| c.connection_id != connection_id);
        self.connections.push(record);
        if let Err(err) = self.store.save_connections(&self.connections) {
            self.report_error(format!("Failed to persist connection metadata: {err}"));
            return;
        }

        self.emit_event(AppEvent::StatusNotice(format!(
            "Connected to GitHub as {} ({persistence})",
            user.login
        )));
        self.refresh_connection_inventory(&connection_id, true, Timestamp::now());
        self.refresh_github_repos_for_connection(&connection_id, true, Timestamp::now());
        self.emit_monitoring_updated();
    }

    fn disconnect_connection(&mut self, connection_id: &str) {
        let Some(conn) = self
            .connections
            .iter()
            .find(|c| c.connection_id == connection_id)
            .cloned()
        else {
            return;
        };

        if let Err(err) = self.broker.clear(&conn.credential_handle) {
            let msg = self
                .sanitizer
                .sanitize(&format!("Failed to delete stored credential: {err}"));
            self.report_error(msg);
        }

        let private_ids: Vec<u64> = self
            .github_repos
            .iter()
            .filter(|r| r.connection_id == connection_id && r.is_private)
            .map(|r| r.identity.github_repo_id)
            .collect();

        self.connections
            .retain(|c| c.connection_id != connection_id);
        self.push_coordinator = PushCoordinator::new();
        purge_connection_data(
            connection_id,
            &mut self.github_repos,
            &mut self.activity_events,
            &mut self.checkouts,
        );

        let still_present: HashSet<u64> = self
            .github_repos
            .iter()
            .map(|r| r.identity.github_repo_id)
            .collect();
        let purged_private: Vec<u64> = private_ids
            .into_iter()
            .filter(|id| !still_present.contains(id))
            .collect();
        for id in &purged_private {
            self.commits_by_repo.remove(id);
            let prefix = format!("repo:{id}");
            self.sync_states
                .retain(|k, _| k != &prefix && !k.starts_with(&format!("{prefix}:")));
        }
        let inv_key = format!("inventory:{connection_id}");
        self.sync_states.remove(&inv_key);
        let _ = self.store.purge_repo_snapshots_and_sync(&purged_private);
        let _ = self.store.save_connections(&self.connections);
        let _ = self.store.save_github_repos(&self.github_repos);
        let _ = self.store.save_activity_events(&self.activity_events);
        let _ = self.store.save_sync_states(&self.sorted_sync_states());
        let _ = self.store.save_checkouts(&self.checkouts);

        self.emit_event(AppEvent::CheckoutsReplaced {
            checkouts: self.checkouts.clone(),
        });
        self.emit_monitoring_updated();
        self.emit_event(AppEvent::StatusNotice(format!(
            "Disconnected {}. Revoke the token on GitHub if needed.",
            conn.login
        )));
    }

    fn link_checkout_repo(&mut self, checkout_id: &str, repo: Option<RepoIdentity>) {
        let Some(row) = self
            .checkouts
            .iter_mut()
            .find(|r| r.checkout_id.0 == checkout_id)
        else {
            return;
        };
        row.linked_repo_id = repo.clone();
        row.upstream_missing = false;
        row.remote_sync_label = repo.as_ref().and_then(|id| {
            self.github_repos
                .iter()
                .find(|r| r.identity.github_repo_id == id.github_repo_id)
                .map(|r| r.full_name.clone())
        });
        let _ = self.store.save_checkouts(&self.checkouts);
        self.emit_event(AppEvent::CheckoutsReplaced {
            checkouts: self.checkouts.clone(),
        });
    }

    fn clear_local_data(&mut self, watcher: &mut Option<LocalCheckoutWatcher>) {
        for conn in &self.connections {
            let _ = self.broker.clear(&conn.credential_handle);
        }
        if let Err(err) = self.store.clear_all_local_data() {
            self.report_error(format!("Failed to clear local cache: {err}"));
            return;
        }
        self.prefs = AppPreferences::default();
        self.checkouts.clear();
        self.connections.clear();
        self.github_repos.clear();
        self.activity_events.clear();
        self.sync_states.clear();
        self.commits_by_repo.clear();
        self.tag_peel_cache.clear();
        self.backoff_attempts.clear();
        self.push_coordinator = PushCoordinator::new();
        self.bulk_coordinator = BulkPushCoordinator::new();
        self.bulk_batches.clear();
        self.saved_groups.clear();
        self.active_alerts.clear();
        self.seen_alert_ids.clear();
        self.rate_remaining = None;
        self.rate_limit = None;
        sync_watcher(watcher, &self.checkouts);
        self.emit_event(AppEvent::DataCleared);
        self.emit_event(AppEvent::StatusNotice(
            "Local cache and stored credentials cleared. Local checkout files untouched."
                .to_owned(),
        ));
    }

    fn prepare_push(&mut self, checkout_id: &str) {
        match self.build_push_preview(checkout_id) {
            Ok(preview) => {
                self.push_coordinator.register_preview(preview.plan.clone());
                self.emit_event(AppEvent::PushPreviewReady { preview });
            }
            Err(PushPrepError::NotFound(msg)) => self.report_error(msg),
            Err(PushPrepError::Blocked {
                checkout_id,
                blockers,
                reasons,
                github_url,
                folder_path,
            }) => {
                self.emit_event(AppEvent::PushBlocked {
                    checkout_id,
                    blockers,
                    reasons,
                    github_url,
                    folder_path,
                });
            }
        }
    }

    fn prepare_bulk_push(&mut self, checkout_ids: &[String]) {
        if checkout_ids.is_empty() {
            return;
        }
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        for cid in checkout_ids {
            if !seen.insert(cid.clone()) {
                continue;
            }
            match self.build_push_preview(cid) {
                Ok(preview) => items.push(BulkPushItem {
                    checkout_id: preview.plan.checkout_id.0.clone(),
                    repo_full_name: preview.repo_full_name,
                    destination_url: preview.plan.destination_url.clone(),
                    destination_ref: preview.plan.destination_ref.clone(),
                    outgoing_commit_count: preview.plan.outgoing_commit_count,
                    plan: Some(preview.plan),
                    status: BulkItemStatus::Eligible,
                }),
                Err(PushPrepError::Blocked {
                    checkout_id,
                    reasons,
                    ..
                }) => {
                    let repo_full_name = self
                        .checkouts
                        .iter()
                        .find(|c| c.checkout_id.0 == checkout_id)
                        .map_or_else(|| checkout_id.clone(), CheckoutRecord::display_repo);
                    items.push(BulkPushItem {
                        checkout_id,
                        repo_full_name,
                        destination_url: String::new(),
                        destination_ref: String::new(),
                        outgoing_commit_count: 0,
                        plan: None,
                        status: BulkItemStatus::Blocked { reasons },
                    });
                }
                Err(PushPrepError::NotFound(msg)) => items.push(BulkPushItem {
                    checkout_id: cid.clone(),
                    repo_full_name: cid.clone(),
                    destination_url: String::new(),
                    destination_ref: String::new(),
                    outgoing_commit_count: 0,
                    plan: None,
                    status: BulkItemStatus::Blocked { reasons: vec![msg] },
                }),
            }
        }
        self.batch_counter += 1;
        let now = Timestamp::now();
        let batch = BulkBatchRecord {
            batch_id: format!("bulk-{}-{}", now.as_millisecond(), self.batch_counter),
            created_at: now,
            updated_at: now,
            status: BulkBatchStatus::Previewed,
            items,
        };
        let registered = self.bulk_coordinator.register_batch(batch);
        self.emit_event(AppEvent::BulkPreviewReady { batch: registered });
    }

    fn cancel_bulk_push(&mut self, batch_id: &str) {
        if let Some(batch) = self.bulk_coordinator.cancel_batch(batch_id) {
            self.upsert_bulk_batch(batch.clone());
            self.emit_event(AppEvent::BulkBatchUpdated { batch });
            self.emit_event(AppEvent::BulkBatchesUpdated {
                batches: self.bulk_batches.clone(),
            });
        }
    }

    fn confirm_bulk_push(&mut self, batch_id: &str) {
        let Some(preview) = self.bulk_coordinator.get_batch(batch_id).cloned() else {
            return;
        };
        self.bulk_stop_flag.store(false, Ordering::Relaxed);

        let mut git2_inputs: HashMap<
            String,
            (
                PathBuf,
                GitHubRepoRecord,
                ConnectionRecord,
                Zeroizing<String>,
            ),
        > = HashMap::new();
        for item in &preview.items {
            if let Some(plan) = &item.plan
                && let Some(chk) = self
                    .checkouts
                    .iter()
                    .find(|c| c.checkout_id == plan.checkout_id)
                && let Some(repo) = self
                    .github_repos
                    .iter()
                    .find(|r| r.identity.github_repo_id == plan.repo.github_repo_id)
                && let Some(conn) = self
                    .connections
                    .iter()
                    .find(|c| c.connection_id == plan.connection_id)
                && let Ok(Some(token)) = self.broker.read(&conn.credential_handle)
            {
                self.sanitizer.register_secret(&token);
                git2_inputs.insert(
                    plan.preview_id.clone(),
                    (
                        PathBuf::from(&chk.canonical_path),
                        repo.clone(),
                        conn.clone(),
                        token,
                    ),
                );
            }
        }

        #[cfg(test)]
        let test_override = self.test_push_transport.clone();
        let github = self.github.clone();
        let rt = self.rt.clone();
        let sanitizer = self.sanitizer.clone();
        let stop_flag = self.bulk_stop_flag.clone();
        let evt_tx = self.evt_tx.clone();
        let repaint = self.on_repaint.clone();

        let completed = self.bulk_coordinator.execute_sequential(
            batch_id,
            &stop_flag,
            |plan| {
                #[cfg(test)]
                if let Some(t) = &test_override {
                    return Some(ArcTransportWrapper(t.clone()));
                }
                let (path, repo, conn, token) = git2_inputs.get(&plan.preview_id)?.clone();
                Some(ArcTransportWrapper(Arc::new(Git2PushTransport {
                    checkout_path: path,
                    repo,
                    conn,
                    token,
                    github: github.clone(),
                    rt: rt.clone(),
                    sanitizer: sanitizer.clone(),
                })))
            },
            &self.store,
            &SystemClock,
            |progress| {
                emit(
                    &evt_tx,
                    &repaint,
                    AppEvent::BulkBatchUpdated {
                        batch: progress.clone(),
                    },
                );
            },
        );

        if let Some(batch) = completed {
            let verified_ids: Vec<String> = batch
                .items
                .iter()
                .filter(|i| matches!(i.status, BulkItemStatus::Verified { .. }))
                .map(|i| i.checkout_id.clone())
                .collect();
            for cid in verified_ids {
                if let Some(path) = self
                    .checkouts
                    .iter()
                    .find(|c| c.checkout_id.0 == cid)
                    .map(|c| c.canonical_path.clone())
                {
                    self.refresh_single(&cid, &path);
                }
            }
            self.upsert_bulk_batch(batch.clone());
            self.operations = self.store.load_operations().unwrap_or_default();
            self.emit_event(AppEvent::OperationsUpdated {
                operations: self.operations.clone(),
            });
            self.emit_event(AppEvent::BulkBatchesUpdated {
                batches: self.bulk_batches.clone(),
            });
        }
    }

    fn upsert_bulk_batch(&mut self, batch: BulkBatchRecord) {
        self.bulk_batches.retain(|b| b.batch_id != batch.batch_id);
        self.bulk_batches.insert(0, batch);
        let _ = self.store.save_bulk_batches(&self.bulk_batches);
    }

    fn save_group(&mut self, raw_name: String, checkout_ids: Vec<String>, repo_ids: Vec<u64>) {
        let name = match normalize_group_name(&raw_name) {
            Ok(n) => n,
            Err(err) => {
                self.report_error(err.to_owned());
                return;
            }
        };
        let group_id = format!("grp-{}", name.to_ascii_lowercase().replace(' ', "-"));
        let group = SavedGroup {
            group_id: group_id.clone(),
            name,
            checkout_ids,
            repo_ids,
            created_at: Timestamp::now(),
        };
        self.saved_groups.retain(|g| g.group_id != group_id);
        self.saved_groups.push(group);
        self.saved_groups.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
        let _ = self.store.save_saved_groups(&self.saved_groups);
        self.emit_event(AppEvent::GroupsUpdated {
            groups: self.saved_groups.clone(),
        });
    }

    fn push_alerts_for_events(&mut self, repo: &GitHubRepoRecord, events: &[ActivityEvent]) {
        if !self.prefs.notifications.enabled || events.is_empty() {
            return;
        }
        let pending: Vec<PendingAlert> = events
            .iter()
            .map(|e| PendingAlert {
                event_id: e.id.clone(),
                repo_full_name: repo.full_name.clone(),
                is_private: repo.is_private,
                kind: e.kind.clone(),
                detail: format!("{} updated", e.ref_name),
                observed_at: e.observed_at,
            })
            .collect();
        let coalesced = coalesce_alerts(
            &mut self.seen_alert_ids,
            &pending,
            &self.prefs.notifications,
        );
        if !coalesced.is_empty() {
            self.active_alerts.extend(coalesced);
            if self.active_alerts.len() > 20 {
                let keep = self.active_alerts.len() - 20;
                self.active_alerts.drain(0..keep);
            }
            self.emit_event(AppEvent::AlertsUpdated {
                alerts: self.active_alerts.clone(),
            });
        }
    }

    fn build_push_preview(
        &mut self,
        checkout_id: &str,
    ) -> Result<PushReviewPreview, PushPrepError> {
        let Some(checkout) = self
            .checkouts
            .iter()
            .find(|c| c.checkout_id.0 == checkout_id)
            .cloned()
        else {
            return Err(PushPrepError::NotFound(
                "Checkout not found for push review.".to_owned(),
            ));
        };
        let github_url = checkout
            .remote_url
            .as_deref()
            .and_then(normalize_github_remote)
            .map(|n| format!("https://{}/{}/{}", n.host, n.owner, n.repo));

        let repo = checkout.linked_repo_id.as_ref().and_then(|id| {
            self.github_repos
                .iter()
                .find(|r| r.identity.github_repo_id == id.github_repo_id)
                .cloned()
        });
        let conn = repo.as_ref().and_then(|r| {
            self.connections
                .iter()
                .find(|c| c.connection_id == r.connection_id)
                .cloned()
        });

        let has_unresolved = self.operations.iter().any(|o| {
            o.checkout_id == checkout.checkout_id && o.phase == OperationPhase::InFlightPersisted
        });

        let mut blockers_extra = Vec::new();
        let preflight = if !checkout.is_missing && checkout.kind.is_supported_for_local_status() {
            match checkout.head_branch.as_deref() {
                Some(branch) => {
                    inspect_push_preflight(Path::new(&checkout.canonical_path), branch).ok()
                }
                None => None,
            }
        } else {
            None
        };

        let effective_push_url = preflight
            .as_ref()
            .and_then(|p| p.effective_push_urls.first())
            .cloned();
        let push_target_count = preflight
            .as_ref()
            .map_or(0, |p| p.effective_push_urls.len());
        let transport = preflight
            .as_ref()
            .map_or(RemoteTransport::Unsupported, |p| p.transport);
        let destination_matches_linked = match (repo.as_ref(), effective_push_url.as_deref()) {
            (Some(r), Some(url)) => find_remote_match(url, std::slice::from_ref(r)).is_some(),
            _ => false,
        };

        let dst_branch = checkout
            .upstream_ref
            .as_deref()
            .and_then(extract_remote_branch_name)
            .map(str::to_owned);
        let dst_ref = dst_branch.as_ref().map(|b| format!("refs/heads/{b}"));

        // Live remote tip verification before building preview (PUSH-02).
        let live_remote_oid = if !self.prefs.offline_mode
            && let (Some(dest_ref), Some(dest_url)) =
                (dst_ref.as_deref(), effective_push_url.as_deref())
        {
            self.read_live_remote_oid(
                &checkout.canonical_path,
                repo.as_ref(),
                conn.as_ref(),
                dest_url,
                dest_ref,
            )
        } else {
            Ok(None)
        };
        let remote_tip_oid = match live_remote_oid {
            Ok(opt) => opt,
            Err(err) => {
                blockers_extra.push(
                    self.sanitizer
                        .sanitize(&format!("Unable to verify live remote branch tip: {err}")),
                );
                None
            }
        };

        let mut sync_state = checkout.sync_state.clone();
        if let (Some(remote_oid), Some(local_oid)) =
            (remote_tip_oid.as_deref(), checkout.head_oid.as_deref())
        {
            match is_fast_forward_ancestor(
                Path::new(&checkout.canonical_path),
                remote_oid,
                local_oid,
            ) {
                Ok(true) if remote_oid == local_oid => sync_state = SyncState::Synced,
                Ok(true) => {}
                Ok(false) => {
                    sync_state = SyncState::Diverged {
                        ahead: 1,
                        behind: 1,
                    };
                }
                Err(_) => {}
            }
        }

        let input = PushEligibilityInput {
            sync_state,
            connection_can_write: conn.as_ref().is_some_and(|c| c.allow_push),
            repo_archived: repo.as_ref().is_some_and(|r| r.is_archived),
            transport,
            has_embedded_credentials: preflight
                .as_ref()
                .is_some_and(|p| p.has_embedded_credentials),
            destination_matches_linked_repo: destination_matches_linked,
            push_target_count,
            has_url_rewrite_rule: preflight.as_ref().is_some_and(|p| p.has_url_rewrite_rule),
            active_git_operation: checkout.active_operation.is_some(),
            has_conflicts: checkout.working_tree.conflicted > 0,
            has_pre_push_hook: preflight.as_ref().is_some_and(|p| p.has_pre_push_hook),
            requires_lfs: preflight.as_ref().is_some_and(|p| p.requires_lfs),
            is_bare_or_submodule: !checkout.kind.is_supported_for_local_status(),
            upstream_missing: checkout.upstream_missing,
            has_unresolved_operation: has_unresolved,
            is_linked: repo.is_some() && conn.is_some(),
            is_offline: self.prefs.offline_mode,
            destination_branch_exists: remote_tip_oid.is_some() && dst_ref.is_some(),
        };

        if let Err(blockers) = check_push_eligibility(&input) {
            let mut reasons: Vec<String> = blockers.iter().map(describe_push_blocker).collect();
            reasons.extend(blockers_extra);
            return Err(PushPrepError::Blocked {
                checkout_id: checkout.checkout_id.0,
                blockers,
                reasons,
                github_url,
                folder_path: checkout.canonical_path,
            });
        }

        let (
            Some(repo),
            Some(conn),
            Some(head_branch),
            Some(head_oid),
            Some(dest_url),
            Some(dest_ref),
            Some(expected_old_oid),
        ) = (
            repo,
            conn,
            checkout.head_branch.clone(),
            checkout.head_oid.clone(),
            effective_push_url,
            dst_ref,
            remote_tip_oid,
        )
        else {
            return Err(PushPrepError::NotFound(
                "Missing checkout metadata for push preview.".to_owned(),
            ));
        };

        let (outgoing_commits, changed_files) = match collect_push_preview_details(
            Path::new(&checkout.canonical_path),
            &expected_old_oid,
            &head_oid,
        ) {
            Ok(pair) => pair,
            Err(err) => {
                return Err(PushPrepError::NotFound(format!(
                    "Unable to build push preview: {err}"
                )));
            }
        };
        if outgoing_commits.is_empty() {
            return Err(PushPrepError::Blocked {
                checkout_id: checkout.checkout_id.0,
                blockers: vec![PushBlocker::NotEligibleSyncState],
                reasons: vec!["No outgoing commits ahead of the remote branch.".to_owned()],
                github_url,
                folder_path: checkout.canonical_path,
            });
        }

        self.preview_counter += 1;
        let preview_id = format!(
            "pv-{}-{}",
            Timestamp::now().as_millisecond(),
            self.preview_counter
        );
        let plan = PushPlan {
            preview_id: preview_id.clone(),
            connection_id: conn.connection_id,
            account_login: conn.login,
            repo: repo.identity,
            checkout_id: checkout.checkout_id,
            source_ref: format!("refs/heads/{head_branch}"),
            proposed_commit_oid: head_oid,
            destination_url: dest_url,
            destination_ref: dest_ref,
            expected_old_remote_oid: expected_old_oid,
            outgoing_commit_count: outgoing_commits.len(),
            excluded_dirty_files: checkout.working_tree.total_dirty(),
            created_at: Timestamp::now(),
        };
        let mut preflight_notes = Vec::new();
        if let Some(branch) = extract_remote_branch_name(&plan.destination_ref)
            && branch != head_branch
        {
            preflight_notes.push(format!(
                "Local branch '{head_branch}' pushes to remote branch '{branch}'."
            ));
        }
        Ok(PushReviewPreview {
            plan,
            repo_full_name: repo.full_name,
            checkout_path: checkout.canonical_path,
            outgoing_commits,
            changed_files,
            preflight_notes,
        })
    }

    fn load_push_file_diff(&self, preview_id: &str, file_path: &str) {
        let Some(plan) = self.push_coordinator.get_preview(preview_id) else {
            self.report_error("Push preview is no longer active.".to_owned());
            return;
        };
        let Some(checkout) = self
            .checkouts
            .iter()
            .find(|c| c.checkout_id == plan.checkout_id)
        else {
            return;
        };
        match read_push_file_diff(
            Path::new(&checkout.canonical_path),
            &plan.expected_old_remote_oid,
            &plan.proposed_commit_oid,
            file_path,
        ) {
            Ok(diff) => self.emit_event(AppEvent::PushFileDiffLoaded {
                preview_id: preview_id.to_owned(),
                diff,
            }),
            Err(err) => self.report_error(format!("Unable to load diff for {file_path}: {err}")),
        }
    }

    fn cancel_push(&mut self, preview_id: &str) {
        if let Some(plan) = self.push_coordinator.get_preview(preview_id).cloned()
            && self.push_coordinator.cancel_preview(preview_id).is_some()
        {
            let rec = OperationRecord {
                operation_id: format!("op-{preview_id}"),
                checkout_id: plan.checkout_id,
                sanitized_destination: plan.destination_url,
                destination_ref: plan.destination_ref,
                expected_old_oid: plan.expected_old_remote_oid,
                proposed_new_oid: plan.proposed_commit_oid,
                phase: OperationPhase::Completed,
                outcome: Some(PushOutcome::Canceled),
                updated_at: Timestamp::now(),
            };
            let _ = self.store.save_operation(&rec);
            self.operations = self.store.load_operations().unwrap_or_default();
            self.emit_event(AppEvent::PushCompleted {
                preview_id: preview_id.to_owned(),
                outcome: PushOutcome::Canceled,
                operation: Some(rec),
            });
            self.emit_event(AppEvent::OperationsUpdated {
                operations: self.operations.clone(),
            });
        }
    }

    fn confirm_push(&mut self, preview_id: &str) {
        let Some(plan_snapshot) = self.push_coordinator.get_preview(preview_id).cloned() else {
            self.emit_event(AppEvent::PushCompleted {
                preview_id: preview_id.to_owned(),
                outcome: PushOutcome::ChangedSinceReview {
                    reason: "Preview was already consumed or canceled.".to_owned(),
                },
                operation: None,
            });
            return;
        };
        let Some(checkout) = self
            .checkouts
            .iter()
            .find(|c| c.checkout_id == plan_snapshot.checkout_id)
            .cloned()
        else {
            self.push_coordinator.cancel_preview(preview_id);
            self.report_error("Checkout no longer exists in inventory.".to_owned());
            return;
        };

        let lock_key = checkout.shared_git_dir_id.0.clone();
        if !self.active_push_repos.insert(lock_key.clone()) {
            self.emit_event(AppEvent::PushCompleted {
                preview_id: preview_id.to_owned(),
                outcome: PushOutcome::ChangedSinceReview {
                    reason: "Another push is already running for this repository.".to_owned(),
                },
                operation: None,
            });
            return;
        }

        let outcome = {
            #[cfg(test)]
            let injected = self.test_push_transport.clone();
            #[cfg(test)]
            if let Some(transport) = injected {
                self.push_coordinator.confirm_and_execute(
                    preview_id,
                    transport.as_ref(),
                    &self.store,
                    &SystemClock,
                )
            } else {
                self.execute_with_git2_transport(preview_id, &plan_snapshot, &checkout)
            }
            #[cfg(not(test))]
            {
                self.execute_with_git2_transport(preview_id, &plan_snapshot, &checkout)
            }
        };

        self.active_push_repos.remove(&lock_key);
        self.operations = self.store.load_operations().unwrap_or_default();
        let op_record = self
            .operations
            .iter()
            .find(|o| o.operation_id == format!("op-{preview_id}"))
            .cloned();

        if matches!(outcome, PushOutcome::Verified { .. }) {
            self.refresh_single(&checkout.checkout_id.0, &checkout.canonical_path);
        }

        let sanitized_outcome = sanitize_outcome(&self.sanitizer, outcome);
        self.emit_event(AppEvent::PushCompleted {
            preview_id: preview_id.to_owned(),
            outcome: sanitized_outcome,
            operation: op_record,
        });
        self.emit_event(AppEvent::OperationsUpdated {
            operations: self.operations.clone(),
        });
    }

    fn execute_with_git2_transport(
        &mut self,
        preview_id: &str,
        plan: &PushPlan,
        checkout: &CheckoutRecord,
    ) -> PushOutcome {
        let Some(conn) = self
            .connections
            .iter()
            .find(|c| c.connection_id == plan.connection_id)
            .cloned()
        else {
            return PushOutcome::ChangedSinceReview {
                reason: "Selected account connection was removed.".to_owned(),
            };
        };
        let Some(repo) = self
            .github_repos
            .iter()
            .find(|r| r.identity.github_repo_id == plan.repo.github_repo_id)
            .cloned()
        else {
            return PushOutcome::ChangedSinceReview {
                reason: "Linked GitHub repository is no longer present.".to_owned(),
            };
        };
        let Ok(Some(token)) = self.broker.read(&conn.credential_handle) else {
            return PushOutcome::ChangedSinceReview {
                reason: "Credential unavailable in vault. Reconnect account.".to_owned(),
            };
        };
        self.sanitizer.register_secret(&token);
        let transport = Git2PushTransport {
            checkout_path: PathBuf::from(&checkout.canonical_path),
            repo,
            conn,
            token,
            github: self.github.clone(),
            rt: self.rt.clone(),
            sanitizer: self.sanitizer.clone(),
        };
        self.push_coordinator
            .confirm_and_execute(preview_id, &transport, &self.store, &SystemClock)
    }

    fn reconcile_operation(&mut self, operation_id: &str) {
        let Some(op_idx) = self
            .operations
            .iter()
            .position(|o| o.operation_id == operation_id)
        else {
            return;
        };
        let mut op = self.operations[op_idx].clone();
        if op.phase != OperationPhase::InFlightPersisted {
            return;
        }
        let Some(checkout) = self
            .checkouts
            .iter()
            .find(|c| c.checkout_id == op.checkout_id)
            .cloned()
        else {
            self.report_error(
                "Checkout missing from local inventory; cannot reconcile.".to_owned(),
            );
            return;
        };
        let repo = checkout.linked_repo_id.as_ref().and_then(|id| {
            self.github_repos
                .iter()
                .find(|r| r.identity.github_repo_id == id.github_repo_id)
                .cloned()
        });
        let conn = repo.as_ref().and_then(|r| {
            self.connections
                .iter()
                .find(|c| c.connection_id == r.connection_id)
                .cloned()
        });

        let remote_res = self.read_live_remote_oid(
            &checkout.canonical_path,
            repo.as_ref(),
            conn.as_ref(),
            &op.sanitized_destination,
            &op.destination_ref,
        );
        match remote_res {
            Ok(Some(remote_oid)) if remote_oid == op.proposed_new_oid => {
                op.phase = OperationPhase::Completed;
                op.outcome = Some(PushOutcome::Verified {
                    verified_oid: remote_oid,
                });
                op.updated_at = Timestamp::now();
                let _ = self.store.save_operation(&op);
                self.operations[op_idx] = op;
                self.refresh_single(&checkout.checkout_id.0, &checkout.canonical_path);
                self.emit_event(AppEvent::OperationsUpdated {
                    operations: self.operations.clone(),
                });
                self.emit_event(AppEvent::StatusNotice(
                    "Commit found on remote (author not inferred).".to_owned(),
                ));
            }
            Ok(Some(_)) | Ok(None) => {
                op.phase = OperationPhase::Completed;
                op.outcome = Some(PushOutcome::ChangedSinceReview {
                    reason: "Proposed commit not found on remote. Refresh and review again."
                        .to_owned(),
                });
                op.updated_at = Timestamp::now();
                let _ = self.store.save_operation(&op);
                self.operations[op_idx] = op;
                self.emit_event(AppEvent::OperationsUpdated {
                    operations: self.operations.clone(),
                });
            }
            Err(err) => {
                let msg = self
                    .sanitizer
                    .sanitize(&format!("Unable to check remote for reconciliation: {err}"));
                self.report_error(msg);
            }
        }
    }

    fn read_live_remote_oid(
        &mut self,
        checkout_path: &str,
        repo: Option<&GitHubRepoRecord>,
        conn: Option<&ConnectionRecord>,
        destination_url: &str,
        destination_ref: &str,
    ) -> Result<Option<String>, PortError> {
        #[cfg(test)]
        if let Some(transport) = &self.test_push_transport {
            return transport.read_remote_ref_oid(destination_url, destination_ref);
        }
        if self.prefs.offline_mode {
            return Err(PortError::Network("offline mode enabled".to_owned()));
        }
        let token = if let Some(c) = conn {
            let tok = self.broker.read(&c.credential_handle)?;
            if let Some(ref t) = tok {
                self.sanitizer.register_secret(t);
            }
            tok
        } else {
            None
        };
        if let (Some(r), Some(tok), Some(adapter), Some(rt)) =
            (repo, token.as_deref(), self.github.clone(), self.rt.clone())
            && let Some(branch) = destination_ref.strip_prefix("refs/heads/")
        {
            return rt
                .block_on(adapter.fetch_branch_ref_oid(&r.owner, &r.name, branch, tok))
                .map(|(oid, _)| oid);
        }
        read_remote_ref_oid_via_ls_remote(
            Path::new(checkout_path),
            destination_url,
            destination_ref,
            token.as_deref().map(String::as_str),
        )
    }

    fn run_scheduled_poll_if_due(&mut self, now: Timestamp) {
        if self.prefs.offline_mode || self.prefs.background_paused || self.connections.is_empty() {
            return;
        }
        if let (Some(rem), Some(lim)) = (self.rate_remaining, self.rate_limit)
            && background_request_allowance(rem, lim) == 0
        {
            return;
        }
        self.refresh_github_all(false, now);
    }

    fn refresh_github_all(&mut self, interactive: bool, now: Timestamp) {
        if self.prefs.offline_mode {
            let conn_ids: Vec<String> = self
                .connections
                .iter()
                .map(|c| c.connection_id.clone())
                .collect();
            for conn_id in conn_ids {
                self.record_sync_failure(
                    &format!("inventory:{conn_id}"),
                    FailureCategory::Offline,
                    "Offline mode enabled.".to_owned(),
                    None,
                    now,
                );
            }
            let _ = self.store.save_sync_states(&self.sorted_sync_states());
            self.emit_monitoring_updated();
            self.emit_event(AppEvent::StatusNotice(
                "Offline mode is enabled; GitHub refresh skipped.".to_owned(),
            ));
            return;
        }
        if !interactive && self.prefs.background_paused {
            return;
        }

        let conn_ids: Vec<String> = self
            .connections
            .iter()
            .map(|c| c.connection_id.clone())
            .collect();
        for conn_id in conn_ids {
            if interactive
                || self.source_is_due(
                    &format!("inventory:{conn_id}"),
                    INVENTORY_POLL_INTERVAL_SECS,
                    now,
                )
            {
                self.refresh_connection_inventory(&conn_id, interactive, now);
            }
            self.refresh_github_repos_for_connection(&conn_id, interactive, now);
        }

        enforce_retention(&mut self.activity_events, &mut self.commits_by_repo, now);
        let _ = self.store.save_activity_events(&self.activity_events);
        let _ = self.store.save_sync_states(&self.sorted_sync_states());
        self.emit_monitoring_updated();
    }

    fn refresh_connection_inventory(
        &mut self,
        connection_id: &str,
        interactive: bool,
        now: Timestamp,
    ) {
        let Some(conn) = self
            .connections
            .iter()
            .find(|c| c.connection_id == connection_id)
            .cloned()
        else {
            return;
        };
        let source_key = format!("inventory:{connection_id}");
        if !interactive && !self.retry_window_elapsed(&source_key, now) {
            return;
        }
        let token = match self.broker.read(&conn.credential_handle) {
            Ok(Some(tok)) => tok,
            Ok(None) => {
                self.set_connection_error(
                    connection_id,
                    Some("Credential missing from vault. Reconnect account.".to_owned()),
                );
                self.record_sync_failure(
                    &source_key,
                    FailureCategory::Unauthorized,
                    "Credential missing.".to_owned(),
                    None,
                    now,
                );
                return;
            }
            Err(err) => {
                let msg = self.sanitizer.sanitize(&format!("Vault error: {err}"));
                self.set_connection_error(connection_id, Some(msg.clone()));
                self.record_sync_failure(
                    &source_key,
                    FailureCategory::Unauthorized,
                    msg,
                    None,
                    now,
                );
                return;
            }
        };
        self.sanitizer.register_secret(&token);
        let (Some(adapter), Some(rt)) = (self.github.clone(), self.rt.clone()) else {
            return;
        };

        let generation = self.generation_gate.next_generation(&source_key);
        let prior_etag = self
            .sync_states
            .get(&source_key)
            .and_then(|s| s.etag.clone());
        let res = rt.block_on(adapter.fetch_all_repos_paginated(
            connection_id,
            &conn.owner_scope,
            &token,
            prior_etag.as_deref(),
        ));
        if !self
            .generation_gate
            .accept_if_current(&source_key, generation)
        {
            return;
        }

        match res {
            Ok(None) => {
                self.backoff_attempts.remove(&source_key);
                self.set_connection_error(connection_id, None);
                self.record_sync_success(&source_key, prior_etag, true, now);
            }
            Ok(Some(outcome)) => {
                self.record_rate(&outcome.rate);
                let complete = outcome.complete;
                let partial_err = outcome.partial_error.map(|e| self.sanitizer.sanitize(&e));
                self.github_repos = merge_github_inventory(
                    &self.github_repos,
                    outcome.repos,
                    connection_id,
                    complete,
                );
                let _ = self.store.save_github_repos(&self.github_repos);
                if complete {
                    self.backoff_attempts.remove(&source_key);
                    self.set_connection_error(connection_id, None);
                    self.record_sync_success(&source_key, outcome.etag, true, now);
                } else {
                    self.record_sync_failure(
                        &source_key,
                        FailureCategory::PartialScan,
                        partial_err.unwrap_or_else(|| "Partial inventory scan.".to_owned()),
                        None,
                        now,
                    );
                }
            }
            Err(err) => {
                let (cat, sanitized, retry_after) =
                    self.classify_port_error(&source_key, &err, now);
                self.set_connection_error(connection_id, Some(sanitized.clone()));
                self.record_sync_failure(&source_key, cat, sanitized, retry_after, now);
            }
        }
    }

    fn refresh_github_repos_for_connection(
        &mut self,
        connection_id: &str,
        interactive: bool,
        now: Timestamp,
    ) {
        let repo_ids: Vec<u64> = self
            .github_repos
            .iter()
            .filter(|r| r.connection_id == connection_id && r.monitored)
            .map(|r| r.identity.github_repo_id)
            .collect();
        for repo_id in repo_ids {
            if !interactive {
                let source_key = format!("repo:{repo_id}");
                if !self.source_is_due(&source_key, REPO_POLL_INTERVAL_SECS, now) {
                    continue;
                }
                if let (Some(rem), Some(lim)) = (self.rate_remaining, self.rate_limit)
                    && background_request_allowance(rem, lim) == 0
                {
                    break;
                }
            }
            self.refresh_github_repo(repo_id, interactive, now);
        }
    }

    fn refresh_github_repo(&mut self, repo_id: u64, interactive: bool, now: Timestamp) {
        if self.prefs.offline_mode {
            return;
        }
        if !interactive && self.prefs.background_paused {
            return;
        }
        let Some(repo) = self
            .github_repos
            .iter()
            .find(|r| r.identity.github_repo_id == repo_id)
            .cloned()
        else {
            return;
        };
        let Some(conn) = self
            .connections
            .iter()
            .find(|c| c.connection_id == repo.connection_id)
            .cloned()
        else {
            return;
        };
        let source_key = format!("repo:{repo_id}");
        if !interactive && !self.retry_window_elapsed(&source_key, now) {
            return;
        }
        let Ok(Some(token)) = self.broker.read(&conn.credential_handle) else {
            self.update_repo_error(repo_id, Some("Credential unavailable.".to_owned()), now);
            return;
        };
        self.sanitizer.register_secret(&token);
        let (Some(adapter), Some(rt)) = (self.github.clone(), self.rt.clone()) else {
            return;
        };

        let generation = self.generation_gate.next_generation(&source_key);
        let branch_res = rt.block_on(adapter.fetch_branch_ref_oid(
            &repo.owner,
            &repo.name,
            &repo.default_branch,
            &token,
        ));
        if !self
            .generation_gate
            .accept_if_current(&source_key, generation)
        {
            return;
        }

        let mut tip_changed = false;
        let mut repo_complete = true;
        let mut repo_error: Option<String> = None;
        let mut repo_etag = repo.last_etag.clone();

        match branch_res {
            Ok((None, rate)) => {
                self.record_rate(&rate);
                repo_complete = false;
                repo_error = Some("Upstream branch missing (404).".to_owned());
                self.mark_linked_checkouts_upstream_missing(repo_id, &repo.default_branch, now);
                self.record_sync_failure(
                    &source_key,
                    FailureCategory::NotFoundOrInaccessible,
                    "Default branch missing (404).".to_owned(),
                    None,
                    now,
                );
            }
            Ok((Some(new_tip_oid), rate)) => {
                self.record_rate(&rate);
                let branch_key = format!("{repo_id}:branch:{}", repo.default_branch);
                let previous = self.store.load_branch_snapshot(&branch_key).ok().flatten();
                let should_fetch_commits =
                    previous.as_ref().is_none_or(|p| p.tip_oid != new_tip_oid);
                if should_fetch_commits {
                    tip_changed = previous.is_some();
                    let commits_res = rt.block_on(adapter.fetch_commits(
                        &repo.owner,
                        &repo.name,
                        repo_id,
                        &new_tip_oid,
                        &token,
                        repo.last_etag.as_deref(),
                    ));
                    if !self
                        .generation_gate
                        .accept_if_current(&source_key, generation)
                    {
                        return;
                    }
                    match commits_res {
                        Ok(ConditionalFetch::NotModified) => {}
                        Ok(ConditionalFetch::Updated {
                            body: (commits, page_complete),
                            etag,
                            rate,
                            ..
                        }) => {
                            self.record_rate(&rate);
                            repo_etag = etag;
                            let diff = diff_branch_commits(
                                &repo.identity,
                                &repo.default_branch,
                                previous.as_ref(),
                                &commits,
                                &new_tip_oid,
                                generation,
                                now,
                                page_complete,
                            );
                            if let Some(latest) = commits.first()
                                && let Some(slot) = self
                                    .github_repos
                                    .iter_mut()
                                    .find(|r| r.identity.github_repo_id == repo_id)
                            {
                                slot.latest_commit_oid = Some(latest.oid.clone());
                                slot.latest_commit_subject = Some(latest.subject.clone());
                                slot.latest_commit_time = Some(latest.committed_at);
                            }
                            if diff.baseline_advanced {
                                let next_snap = BranchSnapshot {
                                    repo: repo.identity.clone(),
                                    branch_name: repo.default_branch.clone(),
                                    tip_oid: new_tip_oid.clone(),
                                    generation,
                                    observed_at: now,
                                };
                                let _ = self.store.commit_branch_snapshot_and_events(
                                    &branch_key,
                                    &next_snap,
                                    &diff.events,
                                );
                                self.push_alerts_for_events(&repo, &diff.events);
                                self.activity_events =
                                    deduplicate_events(&self.activity_events, diff.events);
                            }
                            if diff.has_gap {
                                repo_complete = false;
                                repo_error = Some("Partial commit history page.".to_owned());
                            }
                            let stored = self.commits_by_repo.entry(repo_id).or_default();
                            stored.extend(commits);
                            self.backoff_attempts.remove(&source_key);
                        }
                        Err(err) => {
                            let (cat, sanitized, retry_after) =
                                self.classify_port_error(&source_key, &err, now);
                            repo_complete = false;
                            repo_error = Some(sanitized.clone());
                            self.record_sync_failure(&source_key, cat, sanitized, retry_after, now);
                        }
                    }
                } else {
                    self.backoff_attempts.remove(&source_key);
                }

                if self.enable_comparison_fetch && tip_changed {
                    self.run_comparison_fetch_for_linked(&repo, &token, now);
                }
            }
            Err(err) => {
                let (cat, sanitized, retry_after) =
                    self.classify_port_error(&source_key, &err, now);
                self.update_repo_error(repo_id, Some(sanitized.clone()), now);
                self.record_sync_failure(&source_key, cat, sanitized, retry_after, now);
                if interactive {
                    self.emit_monitoring_updated();
                }
                return;
            }
        }

        // Tag snapshot check (peels only uncached annotated tags; incomplete scans never infer removal).
        let tag_key = format!("{repo_id}:tags");
        let prev_tags = self.store.load_tag_snapshot(&tag_key).ok().flatten();
        let tag_res = rt.block_on(adapter.fetch_tag_snapshot(
            &repo.owner,
            &repo.name,
            &token,
            generation,
            &mut self.tag_peel_cache,
        ));
        if !self
            .generation_gate
            .accept_if_current(&source_key, generation)
        {
            return;
        }
        let tag_scan_incomplete;
        let mut new_tag_label: Option<String> = None;
        match tag_res {
            Ok(outcome) => {
                self.record_rate(&outcome.rate);
                let diff = diff_tag_snapshots(
                    &repo.identity,
                    prev_tags.as_ref(),
                    &outcome.snapshot,
                    outcome.complete,
                );
                tag_scan_incomplete = diff.scan_incomplete;
                if diff.baseline_advanced {
                    if let Some(added) = diff
                        .events
                        .iter()
                        .find(|e| matches!(e.kind, ActivityKind::TagAdded | ActivityKind::TagMoved))
                    {
                        new_tag_label = Some(
                            added
                                .ref_name
                                .strip_prefix("refs/tags/")
                                .unwrap_or(&added.ref_name)
                                .to_owned(),
                        );
                    }
                    let _ = self.store.commit_tag_snapshot_and_events(
                        &tag_key,
                        &outcome.snapshot,
                        &diff.events,
                    );
                    self.push_alerts_for_events(&repo, &diff.events);
                    self.activity_events = deduplicate_events(&self.activity_events, diff.events);
                } else if let Some(err) = outcome.error {
                    let clean = self.sanitizer.sanitize(&err);
                    repo_error.get_or_insert(clean);
                }
            }
            Err(err) => {
                tag_scan_incomplete = true;
                let (_, clean, _) = self.classify_port_error(&source_key, &err, now);
                repo_error.get_or_insert(clean);
            }
        }

        if let Some(slot) = self
            .github_repos
            .iter_mut()
            .find(|r| r.identity.github_repo_id == repo_id)
        {
            slot.last_checked_at = Some(now);
            slot.last_etag = repo_etag.clone();
            slot.last_error = repo_error.clone();
            slot.tag_scan_incomplete = tag_scan_incomplete;
            if let Some(tag_name) = new_tag_label {
                slot.latest_tag_name = Some(tag_name);
                slot.latest_tag_observed_at = Some(now);
            }
        }
        if repo_error.is_none() && repo_complete && !tag_scan_incomplete {
            self.record_sync_success(&source_key, repo_etag, true, now);
        } else if let Some(err) = repo_error {
            let cat = if tag_scan_incomplete || !repo_complete {
                FailureCategory::PartialScan
            } else {
                FailureCategory::NetworkError
            };
            self.record_sync_failure(&source_key, cat, err, None, now);
        }

        enforce_retention(&mut self.activity_events, &mut self.commits_by_repo, now);
        let _ = self.store.save_github_repos(&self.github_repos);
        let _ = self.store.save_activity_events(&self.activity_events);
        let _ = self.store.save_sync_states(&self.sorted_sync_states());
        if interactive {
            self.emit_monitoring_updated();
        }
    }

    fn run_comparison_fetch_for_linked(
        &mut self,
        repo: &GitHubRepoRecord,
        token: &str,
        now: Timestamp,
    ) {
        let targets: Vec<(String, String, String, String)> = self
            .checkouts
            .iter()
            .filter(|c| !c.is_missing && c.kind.is_supported_for_local_status())
            .filter(|c| {
                if let Some(linked) = &c.linked_repo_id {
                    linked.github_repo_id == repo.identity.github_repo_id
                } else {
                    c.remote_url
                        .as_deref()
                        .is_some_and(|u| find_remote_match(u, std::slice::from_ref(repo)).is_some())
                }
            })
            .filter_map(|c| {
                let branch = c.head_branch.as_ref()?;
                if branch != &repo.default_branch {
                    return None;
                }
                let raw_remote = c.remote_url.as_deref()?;
                let norm = normalize_github_remote(raw_remote)?;
                Some((
                    c.checkout_id.0.clone(),
                    c.canonical_path.clone(),
                    norm.canonical_https_url(),
                    branch.clone(),
                ))
            })
            .collect();

        for (checkout_id, path, https_url, branch) in targets {
            if validate_github_https_url(&https_url).is_err() {
                continue;
            }
            match fetch_comparison_ref(Path::new(&path), &https_url, &branch, "origin", Some(token))
            {
                Ok(_) => {
                    if let Some(row) = self
                        .checkouts
                        .iter_mut()
                        .find(|r| r.checkout_id.0 == checkout_id)
                    {
                        row.last_remote_check_at = Some(now);
                        row.upstream_missing = false;
                    }
                    self.refresh_single(&checkout_id, &path);
                }
                Err(err) => {
                    let msg = self
                        .sanitizer
                        .sanitize(&format!("Comparison fetch skipped for {path}: {err}"));
                    self.log_sanitized(&msg);
                }
            }
        }
    }

    fn mark_linked_checkouts_upstream_missing(
        &mut self,
        repo_id: u64,
        branch: &str,
        now: Timestamp,
    ) {
        let mut changed = false;
        for row in &mut self.checkouts {
            let matches_repo = row
                .linked_repo_id
                .as_ref()
                .is_some_and(|id| id.github_repo_id == repo_id);
            if matches_repo && row.head_branch.as_deref() == Some(branch) {
                row.upstream_missing = true;
                row.sync_state = SyncState::UpstreamMissing;
                row.last_remote_check_at = Some(now);
                changed = true;
            }
        }
        if changed {
            let _ = self.store.save_checkouts(&self.checkouts);
            self.emit_event(AppEvent::CheckoutsReplaced {
                checkouts: self.checkouts.clone(),
            });
        }
    }

    fn refresh_single(&mut self, checkout_id: &str, path: &str) {
        if !Path::new(path).exists() {
            if let Some(row) = self
                .checkouts
                .iter_mut()
                .find(|r| r.checkout_id.0 == checkout_id)
            {
                row.is_missing = true;
            }
            let _ = self.store.save_checkouts(&self.checkouts);
            self.emit_event(AppEvent::CheckoutMissing {
                checkout_id: checkout_id.to_owned(),
            });
            return;
        }

        match self.scanner.inspect_checkout(Path::new(path)) {
            Ok(mut updated) => {
                if let Some(row) = self
                    .checkouts
                    .iter_mut()
                    .find(|r| r.checkout_id.0 == checkout_id)
                {
                    updated.is_favorite =
                        self.prefs.favorite_ids.iter().any(|id| id == checkout_id);
                    updated.is_hidden = self.prefs.hidden_ids.iter().any(|id| id == checkout_id);
                    updated.linked_repo_id = row.linked_repo_id.clone();
                    updated.last_remote_check_at = row.last_remote_check_at;
                    updated.remote_sync_label = row.remote_sync_label.clone();
                    if row.upstream_missing && row.head_branch == updated.head_branch {
                        updated.upstream_missing = true;
                        updated.sync_state = SyncState::UpstreamMissing;
                    }
                    *row = updated.clone();
                }
                let _ = self.store.save_checkouts(&self.checkouts);
                self.emit_event(AppEvent::CheckoutUpdated { checkout: updated });
            }
            Err(err) => {
                self.report_error(format!("Refresh failed for {path}: {err}"));
            }
        }
    }

    fn classify_port_error(
        &mut self,
        source_key: &str,
        err: &PortError,
        now: Timestamp,
    ) -> (FailureCategory, String, Option<Timestamp>) {
        let raw = err.to_string();
        let sanitized = self.sanitizer.sanitize(&raw);
        let lower = raw.to_ascii_lowercase();
        let (cat, retry_after) = if lower.contains("401") {
            (FailureCategory::Unauthorized, None)
        } else if lower.contains("redirect") {
            (FailureCategory::RedirectRejected, None)
        } else if lower.contains("rate limited") || lower.contains("429") {
            let attempt = self
                .backoff_attempts
                .entry(source_key.to_owned())
                .or_insert(0);
            let wait_secs = compute_backoff_seconds(*attempt, 0.25);
            *attempt = attempt.saturating_add(1);
            (
                FailureCategory::RateLimited,
                Some(now + SignedDuration::from_secs(wait_secs)),
            )
        } else if lower.contains("403") {
            (FailureCategory::ForbiddenPolicy, None)
        } else if lower.contains("404") {
            (FailureCategory::NotFoundOrInaccessible, None)
        } else {
            let attempt = self
                .backoff_attempts
                .entry(source_key.to_owned())
                .or_insert(0);
            let wait_secs = compute_backoff_seconds(*attempt, 0.25);
            *attempt = attempt.saturating_add(1);
            (
                FailureCategory::NetworkError,
                Some(now + SignedDuration::from_secs(wait_secs)),
            )
        };
        self.log_sanitized(&sanitized);
        (cat, sanitized, retry_after)
    }

    fn record_rate(&mut self, rate: &RateLimitInfo) {
        if let Some(rem) = rate.remaining {
            self.rate_remaining = Some(rem);
        }
        if let Some(lim) = rate.limit {
            self.rate_limit = Some(lim);
        }
    }

    fn set_connection_error(&mut self, connection_id: &str, error: Option<String>) {
        if let Some(conn) = self
            .connections
            .iter_mut()
            .find(|c| c.connection_id == connection_id)
        {
            conn.last_error = error;
            if conn.last_error.is_none() {
                conn.last_validated_at = Some(Timestamp::now());
            }
            let _ = self.store.save_connections(&self.connections);
        }
    }

    fn update_repo_error(&mut self, repo_id: u64, error: Option<String>, now: Timestamp) {
        if let Some(repo) = self
            .github_repos
            .iter_mut()
            .find(|r| r.identity.github_repo_id == repo_id)
        {
            repo.last_error = error;
            repo.last_checked_at = Some(now);
            let _ = self.store.save_github_repos(&self.github_repos);
        }
    }

    fn record_sync_success(
        &mut self,
        source_key: &str,
        etag: Option<String>,
        complete: bool,
        now: Timestamp,
    ) {
        self.sync_states.insert(
            source_key.to_owned(),
            SourceSyncState {
                source_key: source_key.to_owned(),
                etag,
                last_attempt: Some(now),
                last_success: Some(now),
                complete,
                retry_after: None,
                failure_category: None,
                last_error: None,
            },
        );
    }

    fn record_sync_failure(
        &mut self,
        source_key: &str,
        category: FailureCategory,
        error: String,
        retry_after: Option<Timestamp>,
        now: Timestamp,
    ) {
        let prev = self.sync_states.get(source_key);
        let etag = prev.and_then(|s| s.etag.clone());
        let last_success = prev.and_then(|s| s.last_success);
        self.sync_states.insert(
            source_key.to_owned(),
            SourceSyncState {
                source_key: source_key.to_owned(),
                etag,
                last_attempt: Some(now),
                last_success,
                complete: false,
                retry_after,
                failure_category: Some(category),
                last_error: Some(self.sanitizer.sanitize(&error)),
            },
        );
    }

    fn source_is_due(&self, source_key: &str, interval_secs: i64, now: Timestamp) -> bool {
        if !self.retry_window_elapsed(source_key, now) {
            return false;
        }
        let last_attempt = self
            .sync_states
            .get(source_key)
            .and_then(|s| s.last_attempt);
        is_source_overdue(last_attempt, interval_secs, now)
    }

    fn retry_window_elapsed(&self, source_key: &str, now: Timestamp) -> bool {
        self.sync_states
            .get(source_key)
            .and_then(|s| s.retry_after)
            .is_none_or(|until| now >= until)
    }

    fn sorted_sync_states(&self) -> Vec<SourceSyncState> {
        let mut list: Vec<SourceSyncState> = self.sync_states.values().cloned().collect();
        list.sort_by(|a, b| a.source_key.cmp(&b.source_key));
        list
    }

    fn emit_monitoring_updated(&self) {
        self.emit_event(AppEvent::MonitoringUpdated {
            connections: self.connections.clone(),
            github_repos: self.github_repos.clone(),
            activity_events: self.activity_events.clone(),
            sync_states: self.sorted_sync_states(),
            rate_remaining: self.rate_remaining,
            rate_limit: self.rate_limit,
        });
    }

    fn report_error(&self, message: String) {
        let clean = self.sanitizer.sanitize(&message);
        self.log_sanitized(&clean);
        self.emit_event(AppEvent::Error(clean));
    }

    fn log_sanitized(&self, line: &str) {
        let _ = self
            .logger
            .append_line(&self.sanitizer, Timestamp::now(), line);
    }

    fn emit_event(&self, event: AppEvent) {
        emit(&self.evt_tx, &self.on_repaint, event);
    }
}

fn emit(
    evt_tx: &mpsc::Sender<AppEvent>,
    on_repaint: &Arc<dyn Fn() + Send + Sync>,
    event: AppEvent,
) {
    if evt_tx.send(event).is_ok() {
        on_repaint();
    }
}

fn sync_watcher(watcher: &mut Option<LocalCheckoutWatcher>, checkouts: &[CheckoutRecord]) {
    if let Some(w) = watcher.as_mut() {
        let paths: Vec<PathBuf> = checkouts
            .iter()
            .filter(|r| !r.is_missing && r.kind.is_supported_for_local_status())
            .map(|r| PathBuf::from(&r.canonical_path))
            .collect();
        w.sync_paths(&paths);
    }
}

enum PushPrepError {
    NotFound(String),
    Blocked {
        checkout_id: String,
        blockers: Vec<PushBlocker>,
        reasons: Vec<String>,
        github_url: Option<String>,
        folder_path: String,
    },
}

struct ArcTransportWrapper(Arc<dyn PushTransportPort>);

impl PushTransportPort for ArcTransportWrapper {
    fn inspect_live_state(&self, plan: &PushPlan) -> Result<PushPrecheckSnapshot, PortError> {
        self.0.inspect_live_state(plan)
    }

    fn execute_single_branch_push(&self, plan: &PushPlan) -> TransportPushResult {
        self.0.execute_single_branch_push(plan)
    }

    fn read_remote_ref_oid(
        &self,
        destination_url: &str,
        destination_ref: &str,
    ) -> Result<Option<String>, PortError> {
        self.0.read_remote_ref_oid(destination_url, destination_ref)
    }
}

fn extract_remote_branch_name(full_ref: &str) -> Option<&str> {
    if let Some(rest) = full_ref.strip_prefix("refs/heads/") {
        return Some(rest);
    }
    if let Some(rest) = full_ref.strip_prefix("refs/remotes/") {
        return rest.split_once('/').map(|(_, branch)| branch);
    }
    None
}

fn describe_push_blocker(blocker: &PushBlocker) -> String {
    match blocker {
        PushBlocker::OfflineMode => "Offline mode is enabled. Go online to review or publish.".to_owned(),
        PushBlocker::UnsupportedRepositoryKind => "Bare repositories and uninitialized submodules cannot be published.".to_owned(),
        PushBlocker::NotLinkedToGitHub => "Link this checkout to a discovered GitHub repository in Selected detail first.".to_owned(),
        PushBlocker::ReadOnlyConnection => "This connection is read-only. Enable publishing (Contents write access) in Settings.".to_owned(),
        PushBlocker::ArchivedRepository => "This repository is archived on GitHub and cannot accept pushes.".to_owned(),
        PushBlocker::UnsupportedTransport(RemoteTransport::Ssh) => "SSH push destinations are blocked in v1.0. Use an HTTPS remote or your Git client.".to_owned(),
        PushBlocker::UnsupportedTransport(_) => "Unsupported remote transport. Only HTTPS GitHub.com remotes are allowed.".to_owned(),
        PushBlocker::EmbeddedCredentialsInUrl => "Embedded credentials in remote URL are forbidden. Remove them from Git config.".to_owned(),
        PushBlocker::UrlRewriteRuleDetected => "Git url.*.insteadOf or pushInsteadOf rewrite rule detected. Publish from your Git client.".to_owned(),
        PushBlocker::MismatchedPushDestination => "Effective push URL does not match the linked GitHub repository.".to_owned(),
        PushBlocker::MultiplePushTargets => "Multiple or missing push URLs detected. RepoPilot requires exactly one push target.".to_owned(),
        PushBlocker::UpstreamMissing => "Upstream branch is missing on the remote.".to_owned(),
        PushBlocker::DestinationBranchMissing => "Destination branch does not exist on the remote. New branch publishing arrives later.".to_owned(),
        PushBlocker::UnresolvedOperationPending => "An uncertain push operation is pending. Open Operations and click Check remote first.".to_owned(),
        PushBlocker::RepositoryInActiveOperation => "Finish or abort the active merge, rebase, or cherry-pick before publishing.".to_owned(),
        PushBlocker::HasConflicts => "Resolve working-tree merge conflicts before publishing.".to_owned(),
        PushBlocker::PrePushHookDetected => "A pre-push hook is configured. RepoPilot will not bypass hooks; open the folder to push with Git.".to_owned(),
        PushBlocker::LfsRequired => "Git LFS is configured for this checkout. Open the folder to push with Git LFS.".to_owned(),
        PushBlocker::NotEligibleSyncState => "Only an existing tracked branch strictly ahead of its remote tip can be pushed.".to_owned(),
    }
}

fn sanitize_outcome(sanitizer: &LogSanitizer, outcome: PushOutcome) -> PushOutcome {
    match outcome {
        PushOutcome::Rejected { sanitized_reason } => PushOutcome::Rejected {
            sanitized_reason: sanitizer.sanitize(&sanitized_reason),
        },
        PushOutcome::ChangedSinceReview { reason } => PushOutcome::ChangedSinceReview {
            reason: sanitizer.sanitize(&reason),
        },
        PushOutcome::OutcomeUnknown { reason } => PushOutcome::OutcomeUnknown {
            reason: sanitizer.sanitize(&reason),
        },
        other => other,
    }
}

struct Git2PushTransport {
    checkout_path: PathBuf,
    repo: GitHubRepoRecord,
    conn: ConnectionRecord,
    token: Zeroizing<String>,
    github: Option<GitHubRestAdapter>,
    rt: Option<Arc<tokio::runtime::Runtime>>,
    sanitizer: LogSanitizer,
}

impl PushTransportPort for Git2PushTransport {
    fn inspect_live_state(&self, plan: &PushPlan) -> Result<PushPrecheckSnapshot, PortError> {
        if !self.checkout_path.exists() {
            return Err(PortError::Rejected(
                "checkout folder no longer exists".to_owned(),
            ));
        }
        let rec = crate::scanner::inspect_checkout_path(&self.checkout_path)?;
        let Some(head_branch) = rec.head_branch.as_deref() else {
            return Err(PortError::Rejected(
                "HEAD is no longer on a local branch".to_owned(),
            ));
        };
        let Some(local_tip_oid) = rec.head_oid else {
            return Err(PortError::Rejected(
                "local branch has no commit OID".to_owned(),
            ));
        };
        if rec.active_operation.is_some() {
            return Err(PortError::Rejected(
                "active Git operation started since review".to_owned(),
            ));
        }
        if rec.working_tree.conflicted > 0 {
            return Err(PortError::Rejected(
                "merge conflicts detected since review".to_owned(),
            ));
        }
        let pre = inspect_push_preflight(&self.checkout_path, head_branch)?;
        if pre.has_pre_push_hook {
            return Err(PortError::Rejected(
                "pre-push hook detected since review".to_owned(),
            ));
        }
        if pre.requires_lfs {
            return Err(PortError::Rejected(
                "Git LFS configuration detected since review".to_owned(),
            ));
        }
        if pre.has_url_rewrite_rule {
            return Err(PortError::Rejected(
                "Git URL rewrite rule detected since review".to_owned(),
            ));
        }
        if pre.has_embedded_credentials {
            return Err(PortError::Rejected(
                "embedded credentials detected in push URL".to_owned(),
            ));
        }
        if pre.transport != RemoteTransport::Https || pre.effective_push_urls.len() != 1 {
            return Err(PortError::Rejected(
                "push target changed or is not a single HTTPS URL".to_owned(),
            ));
        }
        let destination_url = pre.effective_push_urls[0].clone();
        validate_github_https_url(&destination_url)?;
        if find_remote_match(&destination_url, std::slice::from_ref(&self.repo)).is_none() {
            return Err(PortError::Rejected(
                "push URL no longer matches linked repository".to_owned(),
            ));
        }
        let destination_ref = rec
            .upstream_ref
            .as_deref()
            .and_then(extract_remote_branch_name)
            .map(|b| format!("refs/heads/{b}"))
            .ok_or_else(|| PortError::Rejected("upstream tracking branch missing".to_owned()))?;
        let remote_tip_oid = self
            .read_remote_ref_oid(&destination_url, &destination_ref)?
            .ok_or_else(|| {
                PortError::Rejected("remote destination branch no longer exists".to_owned())
            })?;
        if plan.destination_url != destination_url {
            return Err(PortError::Rejected(
                "effective push URL changed since review".to_owned(),
            ));
        }
        Ok(PushPrecheckSnapshot {
            connection_id: self.conn.connection_id.clone(),
            source_ref: format!("refs/heads/{head_branch}"),
            local_tip_oid,
            destination_url,
            destination_ref,
            remote_tip_oid,
        })
    }

    fn execute_single_branch_push(&self, plan: &PushPlan) -> TransportPushResult {
        if let Err(err) = validate_github_https_url(&plan.destination_url) {
            return TransportPushResult::NegotiationAborted {
                reason: self.sanitizer.sanitize(&err.to_string()),
            };
        }
        let Some(rt) = self.rt.as_ref() else {
            return TransportPushResult::NegotiationAborted {
                reason: "async runtime unavailable for redirect preflight".to_owned(),
            };
        };
        // Mandatory reqwest Policy::none() preflight closes libgit2 v1.9.8 same-host and http:// redirect gaps.
        if let Err(err) = rt.block_on(preflight_no_redirect(
            &plan.destination_url,
            Some(&self.token),
        )) {
            return TransportPushResult::NegotiationAborted {
                reason: self.sanitizer.sanitize(&err.to_string()),
            };
        }
        let (Ok(expected_old_oid), Ok(proposed_new_oid)) = (
            git2::Oid::from_str(&plan.expected_old_remote_oid),
            git2::Oid::from_str(&plan.proposed_commit_oid),
        ) else {
            return TransportPushResult::NegotiationAborted {
                reason: "invalid commit OID in push plan".to_owned(),
            };
        };
        let expected = ExpectedPushUpdate {
            src_refname: plan.source_ref.clone(),
            dst_refname: plan.destination_ref.clone(),
            expected_old_oid,
            proposed_new_oid,
        };
        let raw_result = push_single_branch_guarded(
            &self.checkout_path,
            &plan.destination_url,
            &expected,
            Some(&self.token),
        );
        match raw_result {
            TransportPushResult::ServerRejected { sanitized_reason } => {
                TransportPushResult::ServerRejected {
                    sanitized_reason: self.sanitizer.sanitize(&sanitized_reason),
                }
            }
            TransportPushResult::NegotiationAborted { reason } => {
                TransportPushResult::NegotiationAborted {
                    reason: self.sanitizer.sanitize(&reason),
                }
            }
            TransportPushResult::ConnectionLostAfterSend { reason } => {
                TransportPushResult::ConnectionLostAfterSend {
                    reason: self.sanitizer.sanitize(&reason),
                }
            }
            TransportPushResult::ServerAccepted => TransportPushResult::ServerAccepted,
        }
    }

    fn read_remote_ref_oid(
        &self,
        destination_url: &str,
        destination_ref: &str,
    ) -> Result<Option<String>, PortError> {
        if let (Some(adapter), Some(rt)) = (self.github.as_ref(), self.rt.as_ref())
            && let Some(branch) = destination_ref.strip_prefix("refs/heads/")
        {
            return rt
                .block_on(adapter.fetch_branch_ref_oid(
                    &self.repo.owner,
                    &self.repo.name,
                    branch,
                    &self.token,
                ))
                .map(|(oid, _)| oid);
        }
        read_remote_ref_oid_via_ls_remote(
            &self.checkout_path,
            destination_url,
            destination_ref,
            Some(&self.token),
        )
    }
}

fn match_checkout_for_path<'a>(
    checkouts: &'a [CheckoutRecord],
    changed_path: &Path,
) -> Option<&'a CheckoutRecord> {
    let changed_key = canonical_checkout_key(&changed_path.to_string_lossy());
    checkouts
        .iter()
        .filter(|r| !r.is_missing)
        .filter(|r| {
            changed_key == r.checkout_id.0
                || changed_key.starts_with(&format!("{}\\", r.checkout_id.0))
                || changed_key.starts_with(&format!("{}/", r.checkout_id.0))
        })
        .max_by_key(|r| r.checkout_id.0.len())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use git2::{Repository, Signature};
    use repopilot_app::ports::KeyringPort;
    use tempfile::tempdir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;
    use crate::fakes::MemoryKeyring;

    fn build_test_ctx(
        dir: &Path,
        base_url: Option<String>,
        keyring: Arc<MemoryKeyring>,
    ) -> (WorkerContext, mpsc::Receiver<AppEvent>) {
        let store = RedbStore::open(&dir.join("cache.redb")).unwrap_or_else(|e| panic!("{e}"));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap_or_else(|e| panic!("{e}"));
        let github = base_url
            .map(|u| GitHubRestAdapter::for_test_loopback(u).unwrap_or_else(|e| panic!("{e}")));
        let (evt_tx, evt_rx) = mpsc::channel();
        let mut ctx = WorkerContext::new(
            store,
            CredentialBroker::with_keyring(keyring),
            github,
            Some(Arc::new(rt)),
            RotatingLogWriter::new(dir.join("logs"), 30),
            evt_tx,
            Arc::new(|| {}),
            Arc::new(AtomicBool::new(false)),
        );
        ctx.enable_comparison_fetch = false;
        (ctx, evt_rx)
    }

    type MockResponse = (u16, Vec<(&'static str, String)>, String);

    async fn serve_script(listener: TcpListener, responses: Vec<MockResponse>) {
        for (status, headers, body) in responses {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let mut buf = [0u8; 4096];
            let _ = sock.read(&mut buf).await;
            let mut raw = if status == 304 {
                "HTTP/1.1 304 Not Modified\r\nConnection: close\r\n".to_owned()
            } else {
                format!(
                    "HTTP/1.1 {status} Status\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                    body.len()
                )
            };
            for (k, v) in headers {
                raw.push_str(&format!("{k}: {v}\r\n"));
            }
            raw.push_str("\r\n");
            if status != 304 {
                raw.push_str(&body);
            }
            let _ = sock.write_all(raw.as_bytes()).await;
        }
    }

    fn init_temp_checkout(dir: &Path) -> git2::Oid {
        let repo = Repository::init(dir).unwrap_or_else(|e| panic!("{e}"));
        assert!(fs::write(dir.join("notes.txt"), "keep-me").is_ok());
        let mut index = repo.index().unwrap_or_else(|e| panic!("{e}"));
        assert!(index.add_path(Path::new("notes.txt")).is_ok());
        assert!(index.write().is_ok());
        let tree_id = index.write_tree().unwrap_or_else(|e| panic!("{e}"));
        let tree = repo.find_tree(tree_id).unwrap_or_else(|e| panic!("{e}"));
        let sig = Signature::now("Dev", "dev@example.com").unwrap_or_else(|e| panic!("{e}"));
        let oid = repo
            .commit(Some("refs/heads/main"), &sig, &sig, "init", &tree, &[])
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(repo.set_head("refs/heads/main").is_ok());
        let _ = repo.tag_lightweight(
            "v1.0.0",
            &repo
                .find_object(oid, None)
                .unwrap_or_else(|e| panic!("{e}")),
            false,
        );
        oid
    }

    #[test]
    fn t04_deleted_upstream_sets_upstream_missing_and_preserves_local_tags() {
        let tmp = tempdir().unwrap_or_else(|e| panic!("{e}"));
        let chk_dir = tmp.path().join("checkout");
        assert!(fs::create_dir_all(&chk_dir).is_ok());
        let oid = init_temp_checkout(&chk_dir);

        let std_listener =
            std::net::TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
        assert!(std_listener.set_nonblocking(true).is_ok());
        let addr = std_listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
        let base_url = format!("http://{addr}");

        let kr = Arc::new(MemoryKeyring::new());
        let (mut ctx, _rx) = build_test_ctx(tmp.path(), Some(base_url.clone()), kr);
        let local_rec = ctx
            .scanner
            .inspect_checkout(&chk_dir)
            .unwrap_or_else(|e| panic!("{e}"));
        let chk_id = local_rec.checkout_id.0.clone();
        ctx.checkouts.push(local_rec);
        let rt_server = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap_or_else(|e| panic!("{e}"));
            rt.block_on(async move {
                let listener = TcpListener::from_std(std_listener).unwrap_or_else(|e| panic!("{e}"));
                let user = r#"{"id":7,"login":"octo"}"#.to_owned();
                let repos = r#"[{"id":42,"full_name":"acme/api","default_branch":"main","archived":false,"private":true,"fork":false}]"#.to_owned();
                let commits = format!(
                    r#"[{{"sha":"{oid}","commit":{{"message":"init","author":{{"name":"Dev","date":"2026-01-01T00:00:00Z"}}}},"parents":[]}}]"#
                );
                let tags = "[]".to_owned();
                serve_script(
                    listener,
                    vec![
                        (200, vec![("x-ratelimit-limit", "5000".to_owned()), ("x-ratelimit-remaining", "4999".to_owned())], user),
                        (200, vec![], repos),
                        (200, vec![], format!(r#"{{"ref":"refs/heads/main","object":{{"sha":"{oid}","type":"commit"}}}}"#)),
                        (200, vec![], commits),
                        (200, vec![], tags.clone()),
                        // Second refresh: remote branch deleted (404)
                        (404, vec![], "{}".to_owned()),
                        (200, vec![], tags),
                    ],
                )
                .await;
            });
        });

        let mut watcher = None;
        ctx.handle_command(
            AppCommand::connect_github(
                "github_pat_T04_FAKE".to_owned(),
                String::new(),
                false,
                false,
            ),
            &mut watcher,
        );
        ctx.handle_command(
            AppCommand::LinkCheckoutRepo {
                checkout_id: chk_id.clone(),
                repo: Some(RepoIdentity::github_com(42)),
            },
            &mut watcher,
        );
        ctx.handle_command(AppCommand::RefreshGitHubRepo { repo_id: 42 }, &mut watcher);
        let _ = rt_server.join();

        let updated = ctx
            .checkouts
            .iter()
            .find(|c| c.checkout_id.0 == chk_id)
            .unwrap_or_else(|| panic!("checkout missing"));
        assert!(updated.upstream_missing);
        assert_eq!(updated.sync_state, SyncState::UpstreamMissing);

        let local_repo = Repository::open(&chk_dir).unwrap_or_else(|e| panic!("{e}"));
        assert!(local_repo.find_reference("refs/tags/v1.0.0").is_ok());
        assert_eq!(
            fs::read_to_string(chk_dir.join("notes.txt")).unwrap_or_default(),
            "keep-me"
        );
    }

    #[test]
    fn t07_offline_pause_304_and_generation_guard() {
        let tmp = tempdir().unwrap_or_else(|e| panic!("{e}"));
        let std_listener =
            std::net::TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
        assert!(std_listener.set_nonblocking(true).is_ok());
        let addr = std_listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
        let kr = Arc::new(MemoryKeyring::new());
        let (mut ctx, _rx) = build_test_ctx(tmp.path(), Some(format!("http://{addr}")), kr);

        let server = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap_or_else(|e| panic!("{e}"));
            rt.block_on(async move {
                let listener = TcpListener::from_std(std_listener).unwrap_or_else(|e| panic!("{e}"));
                let user = r#"{"id":7,"login":"octo"}"#.to_owned();
                let repos = r#"[{"id":10,"full_name":"acme/web","default_branch":"main","archived":false,"private":false,"fork":false}]"#.to_owned();
                serve_script(
                    listener,
                    vec![
                        (200, vec![("x-ratelimit-limit", "5000".to_owned()), ("x-ratelimit-remaining", "5000".to_owned())], user),
                        (200, vec![("ETag", "\"inv-1\"".to_owned())], repos),
                        (404, vec![], "{}".to_owned()),
                        (200, vec![], "[]".to_owned()),
                        // Manual refresh while paused returns 304 on inventory
                        (304, vec![], String::new()),
                        (404, vec![], "{}".to_owned()),
                        (200, vec![], "[]".to_owned()),
                    ],
                )
                .await;
            });
        });

        let mut watcher = None;
        ctx.handle_command(
            AppCommand::connect_github(
                "github_pat_T07_FAKE".to_owned(),
                String::new(),
                false,
                false,
            ),
            &mut watcher,
        );
        assert_eq!(ctx.github_repos.len(), 1);

        // Background pause blocks scheduled polling, but manual refresh still runs.
        ctx.handle_command(AppCommand::SetBackgroundPaused(true), &mut watcher);
        ctx.run_scheduled_poll_if_due(Timestamp::now() + SignedDuration::from_hours(1));
        ctx.handle_command(AppCommand::RefreshGitHubAll, &mut watcher);
        assert_eq!(ctx.github_repos.len(), 1);

        // Offline mode suspends manual refresh too.
        ctx.handle_command(AppCommand::SetOfflineMode(true), &mut watcher);
        ctx.handle_command(AppCommand::RefreshGitHubAll, &mut watcher);
        assert_eq!(
            ctx.sync_states
                .get("inventory:gh-7")
                .and_then(|s| s.failure_category),
            Some(FailureCategory::Offline)
        );
        let _ = server.join();
    }

    #[test]
    fn t12_and_t13_never_leaks_secret_and_disconnect_purges_private_data() {
        let secret = "github_pat_SUPER_SECRET_M2_TOKEN_987654";
        let tmp = tempdir().unwrap_or_else(|e| panic!("{e}"));
        let chk_dir = tmp.path().join("local-repo");
        assert!(fs::create_dir_all(&chk_dir).is_ok());
        let oid = init_temp_checkout(&chk_dir);

        let std_listener =
            std::net::TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
        assert!(std_listener.set_nonblocking(true).is_ok());
        let addr = std_listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
        let kr = Arc::new(MemoryKeyring::new());
        let (mut ctx, evt_rx) =
            build_test_ctx(tmp.path(), Some(format!("http://{addr}")), kr.clone());
        let local_rec = ctx
            .scanner
            .inspect_checkout(&chk_dir)
            .unwrap_or_else(|e| panic!("{e}"));
        let chk_id = local_rec.checkout_id.0.clone();
        ctx.checkouts.push(local_rec);

        let server = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap_or_else(|e| panic!("{e}"));
            rt.block_on(async move {
                let listener = TcpListener::from_std(std_listener).unwrap_or_else(|e| panic!("{e}"));
                let user = r#"{"id":9,"login":"alice"}"#.to_owned();
                let repos = r#"[{"id":77,"full_name":"acme/secret-core","default_branch":"main","archived":false,"private":true,"fork":false}]"#.to_owned();
                let commits = format!(
                    r#"[{{"sha":"{oid}","commit":{{"message":"init","author":{{"name":"Dev","date":"2026-01-01T00:00:00Z"}}}},"parents":[]}}]"#
                );
                serve_script(
                    listener,
                    vec![
                        (200, vec![], user),
                        (200, vec![], repos),
                        (200, vec![], format!(r#"{{"ref":"refs/heads/main","object":{{"sha":"{oid}","type":"commit"}}}}"#)),
                        (200, vec![], commits),
                        (200, vec![], "[]".to_owned()),
                        // Simulate revoked token (401) and redirect (302)
                        (401, vec![], "{}".to_owned()),
                        (302, vec![("Location", "https://evil.example/bounce".to_owned())], String::new()),
                    ],
                )
                .await;
            });
        });

        let mut watcher = None;
        ctx.handle_command(
            AppCommand::connect_github(secret.to_owned(), String::new(), false, false),
            &mut watcher,
        );
        ctx.handle_command(
            AppCommand::LinkCheckoutRepo {
                checkout_id: chk_id.clone(),
                repo: Some(RepoIdentity::github_com(77)),
            },
            &mut watcher,
        );
        // RefreshGitHubAll hits 401 on inventory and 302 redirect on repo:77.
        ctx.handle_command(AppCommand::RefreshGitHubAll, &mut watcher);
        assert_eq!(
            ctx.sync_states
                .get("inventory:gh-9")
                .and_then(|s| s.failure_category),
            Some(FailureCategory::Unauthorized)
        );
        assert_eq!(
            ctx.sync_states
                .get("repo:77")
                .and_then(|s| s.failure_category),
            Some(FailureCategory::RedirectRejected)
        );
        let _ = server.join();

        // Confirm token never appears in redb bytes, logs, or emitted events.
        let redb_bytes = fs::read(tmp.path().join("cache.redb")).unwrap_or_default();
        assert!(
            !String::from_utf8_lossy(&redb_bytes).contains(secret),
            "secret leaked into cache.redb"
        );
        if let Ok(entries) = fs::read_dir(tmp.path().join("logs")) {
            for entry in entries.flatten() {
                let text = fs::read_to_string(entry.path()).unwrap_or_default();
                assert!(!text.contains(secret), "secret leaked into log file");
            }
        }
        for ev in evt_rx.try_iter() {
            assert!(
                !format!("{ev:?}").contains(secret),
                "secret leaked into AppEvent"
            );
        }

        // Disconnect purges private repo metadata, snapshots, and credentials while keeping local checkout files intact.
        ctx.handle_command(
            AppCommand::DisconnectConnection {
                connection_id: "gh-9".to_owned(),
            },
            &mut watcher,
        );
        assert!(ctx.connections.is_empty());
        assert!(ctx.github_repos.is_empty());
        assert!(ctx.activity_events.is_empty());
        assert!(kr.read_secret("conn-9").ok().flatten().is_none());
        assert!(
            ctx.checkouts
                .iter()
                .find(|c| c.checkout_id.0 == chk_id)
                .is_some_and(|c| c.linked_repo_id.is_none())
        );
        assert_eq!(
            fs::read_to_string(chk_dir.join("notes.txt")).unwrap_or_default(),
            "keep-me"
        );
    }

    struct BareTestTransport {
        checkout_path: PathBuf,
        bare_url: String,
        mode: std::sync::Mutex<BareTestMode>,
        send_count: Arc<std::sync::atomic::AtomicUsize>,
    }

    #[derive(Clone)]
    enum BareTestMode {
        Accept,
        Reject(String),
        LoseConnectionAfterSend,
        ForceRemoteOid(Option<String>),
    }

    impl PushTransportPort for BareTestTransport {
        fn inspect_live_state(&self, plan: &PushPlan) -> Result<PushPrecheckSnapshot, PortError> {
            let rec = crate::scanner::inspect_checkout_path(&self.checkout_path)?;
            let branch = rec.head_branch.unwrap_or_default();
            let local_tip_oid = rec.head_oid.unwrap_or_default();
            let pre = inspect_push_preflight(&self.checkout_path, &branch)?;
            if pre.has_pre_push_hook || pre.requires_lfs || pre.has_url_rewrite_rule {
                return Err(PortError::Rejected("preflight blocked".to_owned()));
            }
            let remote_tip_oid = self
                .read_remote_ref_oid(&self.bare_url, &plan.destination_ref)?
                .unwrap_or_default();
            Ok(PushPrecheckSnapshot {
                connection_id: plan.connection_id.clone(),
                source_ref: format!("refs/heads/{branch}"),
                local_tip_oid,
                destination_url: pre.effective_push_urls.first().cloned().unwrap_or_default(),
                destination_ref: plan.destination_ref.clone(),
                remote_tip_oid,
            })
        }

        fn execute_single_branch_push(&self, plan: &PushPlan) -> TransportPushResult {
            self.send_count.fetch_add(1, Ordering::SeqCst);
            let mode = self
                .mode
                .lock()
                .map(|g| g.clone())
                .unwrap_or(BareTestMode::Accept);
            match mode {
                BareTestMode::Reject(reason) => TransportPushResult::ServerRejected {
                    sanitized_reason: reason,
                },
                BareTestMode::LoseConnectionAfterSend => {
                    // Simulate remote receiving the commit before connection drops.
                    let expected = ExpectedPushUpdate {
                        src_refname: plan.source_ref.clone(),
                        dst_refname: plan.destination_ref.clone(),
                        expected_old_oid: git2::Oid::from_str(&plan.expected_old_remote_oid)
                            .unwrap_or(git2::Oid::ZERO_SHA1),
                        proposed_new_oid: git2::Oid::from_str(&plan.proposed_commit_oid)
                            .unwrap_or(git2::Oid::ZERO_SHA1),
                    };
                    let _ = push_single_branch_guarded(
                        &self.checkout_path,
                        &self.bare_url,
                        &expected,
                        None,
                    );
                    TransportPushResult::ConnectionLostAfterSend {
                        reason: "socket closed after send".to_owned(),
                    }
                }
                BareTestMode::Accept | BareTestMode::ForceRemoteOid(_) => {
                    let expected = ExpectedPushUpdate {
                        src_refname: plan.source_ref.clone(),
                        dst_refname: plan.destination_ref.clone(),
                        expected_old_oid: git2::Oid::from_str(&plan.expected_old_remote_oid)
                            .unwrap_or(git2::Oid::ZERO_SHA1),
                        proposed_new_oid: git2::Oid::from_str(&plan.proposed_commit_oid)
                            .unwrap_or(git2::Oid::ZERO_SHA1),
                    };
                    push_single_branch_guarded(&self.checkout_path, &self.bare_url, &expected, None)
                }
            }
        }

        fn read_remote_ref_oid(
            &self,
            _destination_url: &str,
            destination_ref: &str,
        ) -> Result<Option<String>, PortError> {
            let mode = self
                .mode
                .lock()
                .map(|g| g.clone())
                .unwrap_or(BareTestMode::Accept);
            if let BareTestMode::ForceRemoteOid(val) = mode {
                return Ok(val);
            }
            read_remote_ref_oid_via_ls_remote(
                &self.checkout_path,
                &self.bare_url,
                destination_ref,
                None,
            )
        }
    }

    fn setup_push_fixture(
        tmp: &Path,
        allow_push: bool,
    ) -> (
        WorkerContext,
        mpsc::Receiver<AppEvent>,
        PathBuf,
        PathBuf,
        String,
        Arc<BareTestTransport>,
        git2::Oid,
        git2::Oid,
    ) {
        let bare_dir = tmp.join("remote.git");
        let work_dir = tmp.join("work");
        let _ = Repository::init_bare(&bare_dir).unwrap_or_else(|e| panic!("{e}"));
        let base_oid = init_temp_checkout(&work_dir);
        let bare_url = bare_dir.to_string_lossy().to_string();
        let seed = ExpectedPushUpdate {
            src_refname: "refs/heads/main".to_owned(),
            dst_refname: "refs/heads/main".to_owned(),
            expected_old_oid: git2::Oid::ZERO_SHA1,
            proposed_new_oid: base_oid,
        };
        assert_eq!(
            push_single_branch_guarded(&work_dir, &bare_url, &seed, None),
            TransportPushResult::ServerAccepted
        );
        let repo = Repository::open(&work_dir).unwrap_or_else(|e| panic!("{e}"));
        {
            let mut cfg = repo.config().unwrap_or_else(|e| panic!("{e}"));
            let _ = cfg.set_str("remote.origin.url", "https://github.com/acme/api.git");
            let _ = cfg.set_str("remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*");
            let _ = cfg.set_str("branch.main.remote", "origin");
            let _ = cfg.set_str("branch.main.merge", "refs/heads/main");
        }
        let _ = repo.reference(
            "refs/remotes/origin/main",
            base_oid,
            true,
            "seed tracking ref",
        );

        let mut tip_oid = base_oid;
        for i in 1..=3 {
            let file = format!("step{i}.txt");
            assert!(fs::write(work_dir.join(&file), format!("content {i}\n")).is_ok());
            let mut index = repo.index().unwrap_or_else(|e| panic!("{e}"));
            assert!(index.add_path(Path::new(&file)).is_ok());
            assert!(index.write().is_ok());
            let tree_id = index.write_tree().unwrap_or_else(|e| panic!("{e}"));
            let tree = repo.find_tree(tree_id).unwrap_or_else(|e| panic!("{e}"));
            let parent = repo.find_commit(tip_oid).unwrap_or_else(|e| panic!("{e}"));
            let sig = Signature::now("Dev", "dev@example.com").unwrap_or_else(|e| panic!("{e}"));
            tip_oid = repo
                .commit(
                    Some("HEAD"),
                    &sig,
                    &sig,
                    &format!("commit {i}"),
                    &tree,
                    &[&parent],
                )
                .unwrap_or_else(|e| panic!("{e}"));
        }
        // Leave an unstaged modification and local tag to verify they are excluded and preserved.
        assert!(fs::write(work_dir.join("notes.txt"), "unstaged-edit").is_ok());

        let kr = Arc::new(MemoryKeyring::new());
        let (mut ctx, evt_rx) = build_test_ctx(tmp, None, kr);
        let transport = Arc::new(BareTestTransport {
            checkout_path: work_dir.clone(),
            bare_url,
            mode: std::sync::Mutex::new(BareTestMode::Accept),
            send_count: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        });
        ctx.test_push_transport = Some(transport.clone());

        let local_rec = ctx
            .scanner
            .inspect_checkout(&work_dir)
            .unwrap_or_else(|e| panic!("{e}"));
        let chk_id = local_rec.checkout_id.0.clone();
        ctx.checkouts.push(local_rec);
        ctx.connections.push(ConnectionRecord {
            connection_id: "gh-1".to_owned(),
            github_user_id: 1,
            login: "maintainer".to_owned(),
            owner_scope: "acme".to_owned(),
            credential_handle: "conn-1".to_owned(),
            persistence_label: PERSISTENCE_SESSION.to_owned(),
            last_validated_at: Some(Timestamp::now()),
            last_error: None,
            allow_push,
        });
        ctx.github_repos.push(GitHubRepoRecord {
            identity: RepoIdentity::github_com(50),
            connection_id: "gh-1".to_owned(),
            full_name: "acme/api".to_owned(),
            owner: "acme".to_owned(),
            name: "api".to_owned(),
            default_branch: "main".to_owned(),
            is_private: true,
            is_archived: false,
            is_fork: false,
            monitored: true,
            is_favorite: false,
            last_checked_at: Some(Timestamp::now()),
            last_error: None,
            last_etag: None,
            latest_commit_oid: None,
            latest_commit_subject: None,
            latest_commit_time: None,
            latest_tag_name: None,
            latest_tag_observed_at: None,
            tag_scan_incomplete: false,
        });
        let mut watcher = None;
        ctx.handle_command(
            AppCommand::LinkCheckoutRepo {
                checkout_id: chk_id.clone(),
                repo: Some(RepoIdentity::github_com(50)),
            },
            &mut watcher,
        );
        (
            ctx, evt_rx, work_dir, bare_dir, chk_id, transport, base_oid, tip_oid,
        )
    }

    #[test]
    fn t08_and_t09_review_cancel_single_confirm_and_double_click_guard() {
        let tmp = tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (mut ctx, evt_rx, work_dir, bare_dir, chk_id, transport, base_oid, tip_oid) =
            setup_push_fixture(tmp.path(), true);
        let mut watcher = None;

        // T08: review 3 commits with dirty file + local tag, then cancel -> zero remote write.
        ctx.handle_command(
            AppCommand::PreparePush {
                checkout_id: chk_id.clone(),
            },
            &mut watcher,
        );
        let events: Vec<AppEvent> = evt_rx.try_iter().collect();
        let preview = events
            .iter()
            .find_map(|ev| match ev {
                AppEvent::PushPreviewReady { preview } => Some(preview.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected PushPreviewReady, got {events:?}"));
        assert_eq!(preview.outgoing_commits.len(), 3);
        assert_eq!(preview.plan.excluded_dirty_files, 1);
        assert_eq!(
            preview.plan.destination_url,
            "https://github.com/acme/api.git"
        );
        ctx.handle_command(
            AppCommand::CancelPush {
                preview_id: preview.plan.preview_id.clone(),
            },
            &mut watcher,
        );
        assert_eq!(transport.send_count.load(Ordering::SeqCst), 0);
        let bare = Repository::open_bare(&bare_dir).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            bare.find_reference("refs/heads/main")
                .ok()
                .and_then(|r| r.target()),
            Some(base_oid)
        );

        // T09: review again, confirm once, double-click confirm -> exactly one push and verified OID.
        ctx.handle_command(
            AppCommand::PreparePush {
                checkout_id: chk_id,
            },
            &mut watcher,
        );
        let preview2 = evt_rx
            .try_iter()
            .find_map(|ev| match ev {
                AppEvent::PushPreviewReady { preview } => Some(preview),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected second PushPreviewReady"));
        let pid = preview2.plan.preview_id.clone();
        ctx.handle_command(
            AppCommand::ConfirmPush {
                preview_id: pid.clone(),
            },
            &mut watcher,
        );
        ctx.handle_command(AppCommand::ConfirmPush { preview_id: pid }, &mut watcher);

        assert_eq!(transport.send_count.load(Ordering::SeqCst), 1);
        assert_eq!(
            bare.find_reference("refs/heads/main")
                .ok()
                .and_then(|r| r.target()),
            Some(tip_oid)
        );
        let outcomes: Vec<PushOutcome> = evt_rx
            .try_iter()
            .filter_map(|ev| match ev {
                AppEvent::PushCompleted { outcome, .. } => Some(outcome),
                _ => None,
            })
            .collect();
        assert!(matches!(
            outcomes.first(),
            Some(PushOutcome::Verified { .. })
        ));
        assert!(matches!(
            outcomes.get(1),
            Some(PushOutcome::ChangedSinceReview { .. })
        ));
        assert_eq!(
            fs::read_to_string(work_dir.join("notes.txt")).unwrap_or_default(),
            "unstaged-edit"
        );
        let local_repo = Repository::open(&work_dir).unwrap_or_else(|e| panic!("{e}"));
        assert!(local_repo.find_reference("refs/tags/v1.0.0").is_ok());
    }

    #[test]
    fn t10_blocks_readonly_hook_lfs_and_head_drift_before_send() {
        let tmp = tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (mut ctx, evt_rx, work_dir, _bare_dir, chk_id, transport, _base_oid, _tip_oid) =
            setup_push_fixture(tmp.path(), false);
        let mut watcher = None;

        // Read-only connection blocked.
        ctx.handle_command(
            AppCommand::PreparePush {
                checkout_id: chk_id.clone(),
            },
            &mut watcher,
        );
        let blocked = evt_rx.try_iter().any(|ev| matches!(
            ev,
            AppEvent::PushBlocked { blockers, .. } if blockers.contains(&PushBlocker::ReadOnlyConnection)
        ));
        assert!(blocked);

        // Enable write, prepare preview, then introduce pre-push hook before confirming -> stopped before send.
        ctx.handle_command(
            AppCommand::SetConnectionPushEnabled {
                connection_id: "gh-1".to_owned(),
                allow_push: true,
            },
            &mut watcher,
        );
        ctx.handle_command(
            AppCommand::PreparePush {
                checkout_id: chk_id.clone(),
            },
            &mut watcher,
        );
        let events: Vec<AppEvent> = evt_rx.try_iter().collect();
        let preview = events
            .iter()
            .find_map(|ev| match ev {
                AppEvent::PushPreviewReady { preview } => Some(preview.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected PushPreviewReady, got {events:?}"));
        let hook_dir = work_dir.join(".git").join("hooks");
        assert!(fs::create_dir_all(&hook_dir).is_ok());
        assert!(fs::write(hook_dir.join("pre-push"), "#!/bin/sh\nexit 1\n").is_ok());
        ctx.handle_command(
            AppCommand::ConfirmPush {
                preview_id: preview.plan.preview_id,
            },
            &mut watcher,
        );
        assert_eq!(transport.send_count.load(Ordering::SeqCst), 0);
        let drift = evt_rx.try_iter().any(|ev| {
            matches!(
                ev,
                AppEvent::PushCompleted {
                    outcome: PushOutcome::ChangedSinceReview { .. },
                    ..
                }
            )
        });
        assert!(drift);

        // Adding LFS blocks fresh review too.
        let _ = fs::remove_file(hook_dir.join("pre-push"));
        assert!(fs::write(work_dir.join(".gitattributes"), "*.bin filter=lfs\n").is_ok());
        ctx.handle_command(
            AppCommand::PreparePush {
                checkout_id: chk_id,
            },
            &mut watcher,
        );
        let lfs_blocked = evt_rx.try_iter().any(|ev| matches!(
            ev,
            AppEvent::PushBlocked { blockers, .. } if blockers.contains(&PushBlocker::LfsRequired)
        ));
        assert!(lfs_blocked);
        assert_eq!(transport.send_count.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn t11_rejection_connection_loss_and_restart_reconciliation() {
        let tmp = tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (mut ctx, evt_rx, _work_dir, _bare_dir, chk_id, transport, _base_oid, tip_oid) =
            setup_push_fixture(tmp.path(), true);
        let mut watcher = None;

        // Server rejection preserves local commits.
        if let Ok(mut m) = transport.mode.lock() {
            *m = BareTestMode::Reject("protected branch requires pull request".to_owned());
        }
        ctx.handle_command(
            AppCommand::PreparePush {
                checkout_id: chk_id.clone(),
            },
            &mut watcher,
        );
        let preview = evt_rx
            .try_iter()
            .find_map(|ev| match ev {
                AppEvent::PushPreviewReady { preview } => Some(preview),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected preview"));
        ctx.handle_command(
            AppCommand::ConfirmPush {
                preview_id: preview.plan.preview_id,
            },
            &mut watcher,
        );
        assert!(evt_rx.try_iter().any(|ev| matches!(
            ev,
            AppEvent::PushCompleted {
                outcome: PushOutcome::Rejected { .. },
                ..
            }
        )));

        // Connection lost after remote accepted -> OutcomeUnknown, InFlightPersisted, reconciled cleanly.
        if let Ok(mut m) = transport.mode.lock() {
            *m = BareTestMode::LoseConnectionAfterSend;
        }
        ctx.handle_command(
            AppCommand::PreparePush {
                checkout_id: chk_id,
            },
            &mut watcher,
        );
        let preview2 = evt_rx
            .try_iter()
            .find_map(|ev| match ev {
                AppEvent::PushPreviewReady { preview } => Some(preview),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected preview2"));
        ctx.handle_command(
            AppCommand::ConfirmPush {
                preview_id: preview2.plan.preview_id.clone(),
            },
            &mut watcher,
        );
        assert!(evt_rx.try_iter().any(|ev| matches!(
            ev,
            AppEvent::PushCompleted {
                outcome: PushOutcome::OutcomeUnknown { .. },
                ..
            }
        )));
        // Mark operation InFlightPersisted directly as if process crashed mid-transmission, then reconcile.
        let op_id = format!("op-{}", preview2.plan.preview_id);
        let mut crashed_op = ctx
            .operations
            .iter()
            .find(|o| o.operation_id == op_id)
            .cloned()
            .unwrap_or_else(|| panic!("op missing"));
        crashed_op.phase = OperationPhase::InFlightPersisted;
        crashed_op.outcome = None;
        assert!(ctx.store.save_operation(&crashed_op).is_ok());
        ctx.operations = ctx.store.load_operations().unwrap_or_default();

        if let Ok(mut m) = transport.mode.lock() {
            *m = BareTestMode::ForceRemoteOid(Some(tip_oid.to_string()));
        }
        ctx.handle_command(
            AppCommand::ReconcileOperation {
                operation_id: op_id.clone(),
            },
            &mut watcher,
        );
        let reconciled = ctx
            .operations
            .iter()
            .find(|o| o.operation_id == op_id)
            .unwrap_or_else(|| panic!("reconciled op missing"));
        assert_eq!(reconciled.phase, OperationPhase::Completed);
        assert_eq!(
            reconciled.outcome,
            Some(PushOutcome::Verified {
                verified_oid: tip_oid.to_string()
            })
        );
    }
}
