use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use repopilot_app::commands::{AppCommand, AppEvent};
use repopilot_app::inventory::{apply_user_flags, merge_scan_results, relocate_checkout};
use repopilot_app::monitoring::{
    deduplicate_events, enforce_retention, merge_github_inventory, purge_connection_data,
};
use repopilot_app::ports::{LocalScannerPort, PortError, PreferencesStorePort};
use repopilot_app::scheduler::GenerationGate;
use repopilot_domain::activity::{ActivityEvent, ActivityKind, diff_tag_snapshots};
use repopilot_domain::checkout::{AppPreferences, CheckoutRecord, canonical_checkout_key};
use repopilot_domain::freshness::background_request_allowance;
use repopilot_domain::identity::{RepoIdentity, normalize_github_remote};
use repopilot_domain::monitoring::{
    BranchSnapshot, CommitSummary, ConnectionRecord, FailureCategory, GitHubRepoRecord,
    SourceSyncState, compute_backoff_seconds, diff_branch_commits, find_remote_match,
    is_source_overdue,
};
use repopilot_domain::sync::SyncState;
use zeroize::Zeroizing;

use crate::diagnostics::{LogSanitizer, RotatingLogWriter};
use crate::git2_adapter::{fetch_comparison_ref, validate_github_https_url};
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
                        self.run_scheduled_poll_if_due(Utc::now());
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
                    offline: self.prefs.offline_mode,
                    background_paused: self.prefs.background_paused,
                });
            }
            AppCommand::SavePreferences(next_prefs) => {
                let offline = self.prefs.offline_mode;
                let paused = self.prefs.background_paused;
                self.prefs = next_prefs;
                self.prefs.offline_mode = offline;
                self.prefs.background_paused = paused;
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
            } => {
                self.connect_github(token, owner_scope, allow_session_fallback);
            }
            AppCommand::DisconnectConnection { connection_id } => {
                self.disconnect_connection(&connection_id);
            }
            AppCommand::RefreshGitHubAll => {
                self.refresh_github_all(true, Utc::now());
            }
            AppCommand::RefreshGitHubRepo { repo_id } => {
                self.refresh_github_repo(repo_id, true, Utc::now());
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
            last_validated_at: Some(Utc::now()),
            last_error: None,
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
        self.refresh_connection_inventory(&connection_id, true, Utc::now());
        self.refresh_github_repos_for_connection(&connection_id, true, Utc::now());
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
        self.rate_remaining = None;
        self.rate_limit = None;
        sync_watcher(watcher, &self.checkouts);
        self.emit_event(AppEvent::DataCleared);
        self.emit_event(AppEvent::StatusNotice(
            "Local cache and stored credentials cleared. Local checkout files untouched."
                .to_owned(),
        ));
    }

    fn run_scheduled_poll_if_due(&mut self, now: DateTime<Utc>) {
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

    fn refresh_github_all(&mut self, interactive: bool, now: DateTime<Utc>) {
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
        now: DateTime<Utc>,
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
        now: DateTime<Utc>,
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

    fn refresh_github_repo(&mut self, repo_id: u64, interactive: bool, now: DateTime<Utc>) {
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
        now: DateTime<Utc>,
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
        now: DateTime<Utc>,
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
        now: DateTime<Utc>,
    ) -> (FailureCategory, String, Option<DateTime<Utc>>) {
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
                Some(now + chrono::Duration::seconds(wait_secs)),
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
                Some(now + chrono::Duration::seconds(wait_secs)),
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
                conn.last_validated_at = Some(Utc::now());
            }
            let _ = self.store.save_connections(&self.connections);
        }
    }

    fn update_repo_error(&mut self, repo_id: u64, error: Option<String>, now: DateTime<Utc>) {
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
        now: DateTime<Utc>,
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
        retry_after: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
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

    fn source_is_due(&self, source_key: &str, interval_secs: i64, now: DateTime<Utc>) -> bool {
        if !self.retry_window_elapsed(source_key, now) {
            return false;
        }
        let last_attempt = self
            .sync_states
            .get(source_key)
            .and_then(|s| s.last_attempt);
        is_source_overdue(last_attempt, interval_secs, now)
    }

    fn retry_window_elapsed(&self, source_key: &str, now: DateTime<Utc>) -> bool {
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
        let _ = self.logger.append_line(&self.sanitizer, Utc::now(), line);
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
            AppCommand::connect_github("github_pat_T04_FAKE".to_owned(), String::new(), false),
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
            AppCommand::connect_github("github_pat_T07_FAKE".to_owned(), String::new(), false),
            &mut watcher,
        );
        assert_eq!(ctx.github_repos.len(), 1);

        // Background pause blocks scheduled polling, but manual refresh still runs.
        ctx.handle_command(AppCommand::SetBackgroundPaused(true), &mut watcher);
        ctx.run_scheduled_poll_if_due(Utc::now() + chrono::Duration::hours(1));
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
            AppCommand::connect_github(secret.to_owned(), String::new(), false),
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
}
