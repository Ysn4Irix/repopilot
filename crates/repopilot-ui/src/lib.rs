pub mod state;
pub mod theme;

use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc;

use egui::{
    Align, CentralPanel, ComboBox, Context, Frame, Key, Layout, Margin, Modifiers, Panel, RichText,
    ScrollArea, Stroke, Vec2, Window,
};
use egui_extras::{Column, TableBuilder};
use jiff::Timestamp;
use repopilot_app::commands::{AppCommand, AppEvent};
use repopilot_app::inventory::{apply_user_flags, forget_checkout};
use repopilot_domain::activity::ActivityEvent;
use repopilot_domain::bulk::{
    BulkBatchRecord, BulkBatchStatus, BulkItemStatus, hidden_selection_count,
};
use repopilot_domain::checkout::{
    AppPreferences, ChangedFile, CheckoutRecord, ScanError, SortDir, SortKey, compare_checkouts,
    matches_filters,
};
use repopilot_domain::groups::{SavedGroup, group_matches_checkout};
use repopilot_domain::identity::RepoIdentity;
use repopilot_domain::monitoring::{
    ConnectionRecord, GitHubRepoRecord, SourceSyncState, find_remote_match,
};
use repopilot_domain::notifications::CoalescedAlert;
use repopilot_domain::push::{
    OperationPhase, OperationRecord, PushFileDiff, PushOutcome, PushReviewPreview,
};
use repopilot_domain::sync::SyncState;
use repopilot_strings as s;
use state::{
    ActivityKindFilter, DashboardSelection, DockTab, Screen, checkout_kind_label,
    format_activity_kind, format_age, format_changed_status, format_recent_tag,
    format_remote_status, format_sync_state, format_working_tree, short_oid,
};
use theme::{MossTokens, ThemeMode, apply_theme};

const PUSH_COMMITS_PER_PAGE: usize = 10;

#[derive(Debug, Clone)]
struct PushBlockedDialog {
    reasons: Vec<String>,
    github_url: Option<String>,
    folder_path: String,
}

#[derive(Debug)]
pub struct RepoPilotApp {
    cmd_tx: Option<mpsc::Sender<AppCommand>>,
    evt_rx: Option<mpsc::Receiver<AppEvent>>,
    prefs: AppPreferences,
    theme_mode: ThemeMode,
    screen: Screen,
    checkouts: Vec<CheckoutRecord>,
    connections: Vec<ConnectionRecord>,
    github_repos: Vec<GitHubRepoRecord>,
    activity_events: Vec<ActivityEvent>,
    sync_states: Vec<SourceSyncState>,
    operations: Vec<OperationRecord>,
    saved_groups: Vec<SavedGroup>,
    bulk_batches: Vec<BulkBatchRecord>,
    active_alerts: Vec<CoalescedAlert>,
    selected_bulk_ids: HashSet<String>,
    active_group_filter: Option<String>,
    group_name_input: String,
    active_bulk_preview: Option<BulkBatchRecord>,
    bulk_preview_just_opened: bool,
    bulk_submitting: bool,
    diagnostic_log_lines: Vec<String>,
    offline: bool,
    background_paused: bool,
    rate_remaining: Option<u32>,
    rate_limit: Option<u32>,
    scan_errors: Vec<ScanError>,
    is_scanning: bool,
    skipped_cycles: usize,
    selection: Option<DashboardSelection>,
    dock_open: bool,
    dock_tab: DockTab,
    loaded_changes_for: Option<String>,
    loaded_changes: Vec<ChangedFile>,
    root_input: String,
    exclusions_input: String,
    owner_scope_input: String,
    token_input: String,
    allow_session_fallback: bool,
    allow_push_on_connect: bool,
    confirm_clear_data: bool,
    active_push_preview: Option<PushReviewPreview>,
    push_preview_just_opened: bool,
    push_commit_page: usize,
    loaded_push_diff: Option<(String, PushFileDiff)>,
    push_blocked_dialog: Option<PushBlockedDialog>,
    push_in_flight_preview_id: Option<String>,
    activity_filter: ActivityKindFilter,
    activity_unread_only: bool,
    activity_search: String,
    relocate_target_id: Option<String>,
    relocate_input: String,
    focus_search_requested: bool,
    status_note: String,
    last_error: Option<String>,
}

impl Default for RepoPilotApp {
    fn default() -> Self {
        Self::detached()
    }
}

enum DashboardRow {
    Checkout(usize),
    RemoteRepo(usize),
}

impl RepoPilotApp {
    pub fn with_worker(cmd_tx: mpsc::Sender<AppCommand>, evt_rx: mpsc::Receiver<AppEvent>) -> Self {
        let _ = cmd_tx.send(AppCommand::LoadCached);
        Self {
            cmd_tx: Some(cmd_tx),
            evt_rx: Some(evt_rx),
            ..Self::detached()
        }
    }

    pub fn detached() -> Self {
        let prefs = AppPreferences::default();
        let exclusions_input = prefs.exclusions.join(", ");
        Self {
            cmd_tx: None,
            evt_rx: None,
            prefs,
            theme_mode: ThemeMode::Light,
            screen: Screen::Dashboard,
            checkouts: Vec::new(),
            connections: Vec::new(),
            github_repos: Vec::new(),
            activity_events: Vec::new(),
            sync_states: Vec::new(),
            operations: Vec::new(),
            saved_groups: Vec::new(),
            bulk_batches: Vec::new(),
            active_alerts: Vec::new(),
            selected_bulk_ids: HashSet::new(),
            active_group_filter: None,
            group_name_input: String::new(),
            active_bulk_preview: None,
            bulk_preview_just_opened: false,
            bulk_submitting: false,
            diagnostic_log_lines: Vec::new(),
            offline: false,
            background_paused: false,
            rate_remaining: None,
            rate_limit: None,
            scan_errors: Vec::new(),
            is_scanning: false,
            skipped_cycles: 0,
            selection: None,
            dock_open: true,
            dock_tab: DockTab::Detail,
            loaded_changes_for: None,
            loaded_changes: Vec::new(),
            root_input: String::new(),
            exclusions_input,
            owner_scope_input: String::new(),
            token_input: String::new(),
            allow_session_fallback: false,
            allow_push_on_connect: false,
            confirm_clear_data: false,
            active_push_preview: None,
            push_preview_just_opened: false,
            push_commit_page: 0,
            loaded_push_diff: None,
            push_blocked_dialog: None,
            push_in_flight_preview_id: None,
            activity_filter: ActivityKindFilter::All,
            activity_unread_only: false,
            activity_search: String::new(),
            relocate_target_id: None,
            relocate_input: String::new(),
            focus_search_requested: false,
            status_note: String::new(),
            last_error: None,
        }
    }

    fn send(&self, cmd: AppCommand) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(cmd);
        }
    }

    fn persist_prefs(&mut self) {
        self.prefs.dark_theme = self.theme_mode == ThemeMode::Dark;
        self.prefs.dock_open = self.dock_open;
        self.prefs.dock_tab = self.dock_tab.as_key().to_owned();
        apply_user_flags(&mut self.checkouts, &self.prefs);
        self.send(AppCommand::SavePreferences(self.prefs.clone()));
    }

    fn drain_events(&mut self, ctx: &Context) {
        let Some(rx) = &self.evt_rx else {
            return;
        };
        let events: Vec<AppEvent> = rx.try_iter().collect();
        for ev in events {
            match ev {
                AppEvent::CacheLoaded {
                    prefs,
                    checkouts,
                    connections,
                    github_repos,
                    activity_events,
                    sync_states,
                    operations,
                    saved_groups,
                    bulk_batches,
                    alerts,
                    offline,
                    background_paused,
                } => {
                    self.prefs = prefs;
                    self.exclusions_input = self.prefs.exclusions.join(", ");
                    self.theme_mode = if self.prefs.dark_theme {
                        ThemeMode::Dark
                    } else {
                        ThemeMode::Light
                    };
                    apply_theme(ctx, self.theme_mode);
                    self.dock_open = self.prefs.dock_open;
                    self.dock_tab = DockTab::from_key(&self.prefs.dock_tab);
                    self.checkouts = checkouts;
                    self.connections = connections;
                    self.github_repos = github_repos;
                    self.activity_events = activity_events;
                    self.sync_states = sync_states;
                    self.operations = operations;
                    self.saved_groups = saved_groups;
                    self.bulk_batches = bulk_batches;
                    self.active_alerts = alerts;
                    self.offline = offline;
                    self.background_paused = background_paused;
                    self.ensure_selection();
                }
                AppEvent::ScanStarted => {
                    self.is_scanning = true;
                    self.status_note = s::STATE_SCANNING_TITLE.to_owned();
                }
                AppEvent::ScanFinished {
                    checkouts,
                    errors,
                    skipped_cycles,
                    canceled,
                } => {
                    self.is_scanning = false;
                    self.checkouts = checkouts;
                    self.scan_errors = errors;
                    self.skipped_cycles = skipped_cycles;
                    self.status_note = if canceled {
                        "Scan canceled".to_owned()
                    } else {
                        format!("{} checkouts indexed", self.checkouts.len())
                    };
                    self.ensure_selection();
                }
                AppEvent::CheckoutUpdated { checkout } => {
                    let id = checkout.checkout_id.0.clone();
                    if let Some(slot) = self.checkouts.iter_mut().find(|r| r.checkout_id.0 == id) {
                        *slot = checkout;
                    } else {
                        self.checkouts.push(checkout);
                    }
                    if self.dock_tab == DockTab::Changes
                        && matches!(&self.selection, Some(DashboardSelection::Checkout(sel)) if sel == &id)
                        && let Some(row) = self.checkouts.iter().find(|r| r.checkout_id.0 == id)
                        && !row.is_missing
                        && row.kind.is_supported_for_local_status()
                    {
                        self.send(AppCommand::LoadChanges {
                            checkout_id: id,
                            path: row.canonical_path.clone(),
                        });
                    }
                }
                AppEvent::CheckoutMissing { checkout_id } => {
                    if let Some(row) = self
                        .checkouts
                        .iter_mut()
                        .find(|r| r.checkout_id.0 == checkout_id)
                    {
                        row.is_missing = true;
                    }
                }
                AppEvent::ChangesLoaded { checkout_id, files } => {
                    if matches!(&self.selection, Some(DashboardSelection::Checkout(sel)) if sel == &checkout_id)
                    {
                        self.loaded_changes_for = Some(checkout_id);
                        self.loaded_changes = files;
                    }
                }
                AppEvent::Relocated {
                    old_id,
                    new_checkout,
                } => {
                    let new_id = new_checkout.checkout_id.0.clone();
                    self.checkouts
                        .retain(|r| r.checkout_id.0 != old_id && r.checkout_id.0 != new_id);
                    self.checkouts.push(new_checkout);
                    self.selected_bulk_ids.remove(&old_id);
                    self.selection = Some(DashboardSelection::Checkout(new_id));
                    self.relocate_target_id = None;
                    self.relocate_input.clear();
                    self.last_error = None;
                    self.status_note = "Checkout relocated".to_owned();
                }
                AppEvent::MonitoringUpdated {
                    connections,
                    github_repos,
                    activity_events,
                    sync_states,
                    rate_remaining,
                    rate_limit,
                } => {
                    self.connections = connections;
                    self.github_repos = github_repos;
                    self.activity_events = activity_events;
                    self.sync_states = sync_states;
                    if rate_remaining.is_some() {
                        self.rate_remaining = rate_remaining;
                    }
                    if rate_limit.is_some() {
                        self.rate_limit = rate_limit;
                    }
                    self.ensure_selection();
                }
                AppEvent::CheckoutsReplaced { checkouts } => {
                    self.checkouts = checkouts;
                    self.ensure_selection();
                }
                AppEvent::PushPreviewReady { preview } => {
                    self.push_blocked_dialog = None;
                    self.push_in_flight_preview_id = None;
                    self.push_commit_page = 0;
                    self.loaded_push_diff = None;
                    self.push_preview_just_opened = true;
                    self.active_push_preview = Some(preview);
                }
                AppEvent::PushBlocked {
                    reasons,
                    github_url,
                    folder_path,
                    ..
                } => {
                    self.push_in_flight_preview_id = None;
                    self.push_blocked_dialog = Some(PushBlockedDialog {
                        reasons,
                        github_url,
                        folder_path,
                    });
                }
                AppEvent::PushFileDiffLoaded { preview_id, diff } => {
                    if self
                        .active_push_preview
                        .as_ref()
                        .is_some_and(|p| p.plan.preview_id == preview_id)
                    {
                        self.loaded_push_diff = Some((preview_id, diff));
                    }
                }
                AppEvent::PushCompleted {
                    preview_id,
                    outcome,
                    ..
                } => {
                    if self
                        .active_push_preview
                        .as_ref()
                        .is_some_and(|p| p.plan.preview_id == preview_id)
                    {
                        self.active_push_preview = None;
                        self.loaded_push_diff = None;
                    }
                    if self.push_in_flight_preview_id.as_deref() == Some(preview_id.as_str()) {
                        self.push_in_flight_preview_id = None;
                    }
                    match outcome {
                        PushOutcome::Verified { verified_oid } => {
                            self.status_note = format!(
                                "{}: {}",
                                s::OP_STATE_VERIFIED,
                                short_oid(Some(&verified_oid))
                            );
                        }
                        PushOutcome::Canceled => {
                            self.status_note = s::OP_STATE_CANCELED.to_owned();
                        }
                        PushOutcome::Rejected { sanitized_reason } => {
                            self.last_error = Some(sanitized_reason);
                            self.screen = Screen::Operations;
                        }
                        PushOutcome::ChangedSinceReview { reason } => {
                            self.last_error = Some(reason);
                            self.screen = Screen::Operations;
                        }
                        PushOutcome::OutcomeUnknown { reason } => {
                            self.last_error = Some(reason);
                            self.screen = Screen::Operations;
                        }
                    }
                }
                AppEvent::OperationsUpdated { operations } => {
                    self.operations = operations;
                }
                AppEvent::BulkPreviewReady { batch } => {
                    self.bulk_submitting = false;
                    self.bulk_preview_just_opened = true;
                    self.active_bulk_preview = Some(batch);
                }
                AppEvent::BulkBatchUpdated { batch } => {
                    let is_active_modal = self
                        .active_bulk_preview
                        .as_ref()
                        .is_some_and(|p| p.batch_id == batch.batch_id);
                    if is_active_modal && !matches!(batch.status, BulkBatchStatus::Previewed) {
                        self.active_bulk_preview = None;
                        self.bulk_submitting = false;
                        self.screen = Screen::Operations;
                    }
                    if let Some(slot) = self
                        .bulk_batches
                        .iter_mut()
                        .find(|b| b.batch_id == batch.batch_id)
                    {
                        *slot = batch;
                    } else {
                        self.bulk_batches.insert(0, batch);
                    }
                }
                AppEvent::BulkBatchesUpdated { batches } => {
                    self.bulk_batches = batches;
                }
                AppEvent::GroupsUpdated { groups } => {
                    self.saved_groups = groups;
                    if let Some(active_id) = &self.active_group_filter
                        && !self.saved_groups.iter().any(|g| &g.group_id == active_id)
                    {
                        self.active_group_filter = None;
                    }
                }
                AppEvent::AlertsUpdated { alerts } => {
                    self.active_alerts = alerts;
                }
                AppEvent::DiagnosticsLoaded { lines } => {
                    self.diagnostic_log_lines = lines;
                }
                AppEvent::DataCleared => {
                    self.prefs = AppPreferences::default();
                    self.exclusions_input = self.prefs.exclusions.join(", ");
                    self.theme_mode = ThemeMode::Light;
                    apply_theme(ctx, self.theme_mode);
                    self.checkouts.clear();
                    self.connections.clear();
                    self.github_repos.clear();
                    self.activity_events.clear();
                    self.sync_states.clear();
                    self.operations.clear();
                    self.saved_groups.clear();
                    self.bulk_batches.clear();
                    self.active_alerts.clear();
                    self.selected_bulk_ids.clear();
                    self.active_group_filter = None;
                    self.group_name_input.clear();
                    self.active_bulk_preview = None;
                    self.bulk_preview_just_opened = false;
                    self.bulk_submitting = false;
                    self.offline = false;
                    self.background_paused = false;
                    self.rate_remaining = None;
                    self.rate_limit = None;
                    self.selection = None;
                    self.loaded_changes_for = None;
                    self.loaded_changes.clear();
                    self.active_push_preview = None;
                    self.loaded_push_diff = None;
                    self.push_blocked_dialog = None;
                    self.push_in_flight_preview_id = None;
                    self.diagnostic_log_lines.clear();
                    self.confirm_clear_data = false;
                    self.last_error = None;
                }
                AppEvent::StatusNotice(msg) => {
                    self.status_note = msg;
                }
                AppEvent::Error(err) => {
                    self.last_error = Some(err);
                }
            }
        }
    }

    fn ensure_selection(&mut self) {
        if self.selection.is_some() {
            return;
        }
        if let Some(first_chk) = self.checkouts.first() {
            self.selection = Some(DashboardSelection::Checkout(
                first_chk.checkout_id.0.clone(),
            ));
        } else if let Some(first_repo) = self.github_repos.iter().find(|r| r.monitored) {
            self.selection = Some(DashboardSelection::RemoteRepo(
                first_repo.identity.github_repo_id,
            ));
        }
    }

    fn handle_shortcuts(&mut self, ctx: &Context) {
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K)) {
            self.screen = Screen::Dashboard;
            self.focus_search_requested = true;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5)) {
            if !self.prefs.roots.is_empty() {
                self.send(AppCommand::RefreshAll);
            } else if let Some(sel) = self.selected_checkout().cloned()
                && !sel.is_missing
            {
                self.send(AppCommand::RefreshCheckout {
                    checkout_id: sel.checkout_id.0,
                    path: sel.canonical_path,
                });
            }
            if !self.connections.is_empty() && !self.offline {
                self.send(AppCommand::RefreshGitHubAll);
            }
        }
        if self.active_push_preview.is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            && let Some(preview) = self.active_push_preview.take()
        {
            self.loaded_push_diff = None;
            self.push_in_flight_preview_id = None;
            self.send(AppCommand::CancelPush {
                preview_id: preview.plan.preview_id,
            });
        }
        if self.active_bulk_preview.is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            && let Some(batch) = self.active_bulk_preview.take()
        {
            self.bulk_submitting = false;
            self.send(AppCommand::CancelBulkPush {
                batch_id: batch.batch_id,
            });
        }
        if self.push_blocked_dialog.is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.push_blocked_dialog = None;
        }
        if self.relocate_target_id.is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.relocate_target_id = None;
            self.relocate_input.clear();
        }
    }

    fn selected_checkout(&self) -> Option<&CheckoutRecord> {
        let Some(DashboardSelection::Checkout(id)) = &self.selection else {
            return None;
        };
        self.checkouts.iter().find(|r| &r.checkout_id.0 == id)
    }

    fn selected_remote_repo(&self) -> Option<&GitHubRepoRecord> {
        let Some(DashboardSelection::RemoteRepo(repo_id)) = &self.selection else {
            return None;
        };
        self.github_repos
            .iter()
            .find(|r| r.identity.github_repo_id == *repo_id)
    }

    fn matched_github_repo_for(&self, checkout: &CheckoutRecord) -> Option<&GitHubRepoRecord> {
        if let Some(linked) = &checkout.linked_repo_id {
            return self
                .github_repos
                .iter()
                .find(|r| r.identity.github_repo_id == linked.github_repo_id);
        }
        checkout
            .remote_url
            .as_deref()
            .and_then(|u| find_remote_match(u, &self.github_repos))
    }

    fn sync_state_for_repo(&self, repo_id: u64) -> Option<&SourceSyncState> {
        let key = format!("repo:{repo_id}");
        self.sync_states.iter().find(|st| st.source_key == key)
    }

    fn repo_full_name(&self, repo_id: u64) -> String {
        self.github_repos
            .iter()
            .find(|r| r.identity.github_repo_id == repo_id)
            .map_or_else(|| format!("repo:{repo_id}"), |r| r.full_name.clone())
    }

    fn select_checkout(&mut self, id: String) {
        let changed =
            !matches!(&self.selection, Some(DashboardSelection::Checkout(cur)) if cur == &id);
        if changed {
            self.selection = Some(DashboardSelection::Checkout(id.clone()));
            self.loaded_changes_for = None;
            self.loaded_changes.clear();
            self.send(AppCommand::SetActiveCheckout {
                checkout_id: Some(id.clone()),
            });
            if self.dock_tab == DockTab::Changes
                && let Some(row) = self.checkouts.iter().find(|r| r.checkout_id.0 == id)
                && !row.is_missing
                && row.kind.is_supported_for_local_status()
            {
                self.send(AppCommand::LoadChanges {
                    checkout_id: id,
                    path: row.canonical_path.clone(),
                });
            }
        }
    }

    fn select_remote_repo(&mut self, repo_id: u64) {
        self.selection = Some(DashboardSelection::RemoteRepo(repo_id));
        self.loaded_changes_for = None;
        self.loaded_changes.clear();
        self.send(AppCommand::SetActiveCheckout { checkout_id: None });
    }

    fn toggle_favorite(&mut self, id: &str) {
        if let Some(pos) = self.prefs.favorite_ids.iter().position(|x| x == id) {
            self.prefs.favorite_ids.remove(pos);
        } else {
            self.prefs.favorite_ids.push(id.to_owned());
        }
        self.persist_prefs();
    }

    fn toggle_hidden(&mut self, id: &str) {
        if let Some(pos) = self.prefs.hidden_ids.iter().position(|x| x == id) {
            self.prefs.hidden_ids.remove(pos);
        } else {
            self.prefs.hidden_ids.push(id.to_owned());
        }
        self.persist_prefs();
    }

    fn forget_row(&mut self, id: &str) {
        forget_checkout(&mut self.checkouts, &mut self.prefs, id);
        self.selected_bulk_ids.remove(id);
        if matches!(&self.selection, Some(DashboardSelection::Checkout(sel)) if sel == id) {
            self.selection = None;
            self.ensure_selection();
        }
        self.persist_prefs();
        self.status_note = "Checkout removed from inventory (files untouched).".to_owned();
    }

    fn add_root_and_scan(&mut self) {
        let trimmed = self.root_input.trim().to_owned();
        if trimmed.is_empty() {
            self.last_error = Some("Enter a folder path to scan.".to_owned());
            return;
        }
        if !Path::new(&trimmed).is_dir() {
            self.last_error = Some(format!("Folder does not exist: {trimmed}"));
            return;
        }
        if !self
            .prefs
            .roots
            .iter()
            .any(|r| r.eq_ignore_ascii_case(&trimmed))
        {
            self.prefs.roots.push(trimmed);
        }
        self.root_input.clear();
        self.last_error = None;
        self.persist_prefs();
        self.send(AppCommand::ScanRoots {
            roots: self.prefs.roots.clone(),
            exclusions: self.prefs.exclusions.clone(),
        });
    }

    fn connect_github_from_form(&mut self) {
        let raw_token = std::mem::take(&mut self.token_input);
        if raw_token.trim().is_empty() {
            self.last_error = Some("Enter a GitHub fine-grained personal access token.".to_owned());
            return;
        }
        let owner_scope = self.owner_scope_input.trim().to_owned();
        self.last_error = None;
        self.send(AppCommand::connect_github(
            raw_token,
            owner_scope,
            self.allow_session_fallback,
            self.allow_push_on_connect,
        ));
    }

    fn visible_rows(&self) -> Vec<DashboardRow> {
        let active_group = self
            .active_group_filter
            .as_deref()
            .and_then(|gid| self.saved_groups.iter().find(|g| g.group_id == gid));
        let mut checkout_indices: Vec<usize> = self
            .checkouts
            .iter()
            .enumerate()
            .filter(|(_, r)| matches_filters(r, &self.prefs.filters))
            .filter(|(_, r)| {
                let Some(group) = active_group else {
                    return true;
                };
                let linked_rid = self
                    .matched_github_repo_for(r)
                    .map(|m| m.identity.github_repo_id);
                group_matches_checkout(group, &r.checkout_id.0, linked_rid)
            })
            .map(|(i, _)| i)
            .collect();
        let key = self.prefs.sort_key;
        let dir = self.prefs.sort_dir;
        checkout_indices
            .sort_by(|&a, &b| compare_checkouts(&self.checkouts[a], &self.checkouts[b], key, dir));

        let linked_repo_ids: HashSet<u64> = self
            .checkouts
            .iter()
            .filter_map(|c| {
                self.matched_github_repo_for(c)
                    .map(|r| r.identity.github_repo_id)
            })
            .collect();

        let query = self.prefs.filters.search_query.trim().to_ascii_lowercase();
        let mut remote_indices: Vec<usize> = self
            .github_repos
            .iter()
            .enumerate()
            .filter(|(_, r)| r.monitored && !linked_repo_ids.contains(&r.identity.github_repo_id))
            .filter(|(_, r)| {
                if let Some(group) = active_group
                    && !group.repo_ids.contains(&r.identity.github_repo_id)
                {
                    return false;
                }
                if self.prefs.filters.only_ahead
                    || self.prefs.filters.only_diverged
                    || self.prefs.filters.only_modified
                    || self.prefs.filters.only_stale
                {
                    return false;
                }
                if self.prefs.filters.only_favorites && !r.is_favorite {
                    return false;
                }
                if self.prefs.filters.only_attention
                    && r.last_error.is_none()
                    && !r.tag_scan_incomplete
                {
                    return false;
                }
                if !query.is_empty() {
                    let hit = r.full_name.to_ascii_lowercase().contains(&query)
                        || r.default_branch.to_ascii_lowercase().contains(&query);
                    if !hit {
                        return false;
                    }
                }
                true
            })
            .map(|(i, _)| i)
            .collect();
        remote_indices.sort_by(|&a, &b| {
            self.github_repos[a]
                .full_name
                .to_ascii_lowercase()
                .cmp(&self.github_repos[b].full_name.to_ascii_lowercase())
        });

        let mut rows = Vec::with_capacity(checkout_indices.len() + remote_indices.len());
        rows.extend(checkout_indices.into_iter().map(DashboardRow::Checkout));
        rows.extend(remote_indices.into_iter().map(DashboardRow::RemoteRepo));
        rows
    }

    fn toggle_sort(&mut self, key: SortKey) {
        if self.prefs.sort_key == key {
            self.prefs.sort_dir = match self.prefs.sort_dir {
                SortDir::Asc => SortDir::Desc,
                SortDir::Desc => SortDir::Asc,
            };
        } else {
            self.prefs.sort_key = key;
            self.prefs.sort_dir = SortDir::Asc;
        }
        self.persist_prefs();
    }

    fn render_top_chrome(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        Panel::top("rp_title_strip")
            .frame(
                Frame::new()
                    .fill(t.rail)
                    .inner_margin(Margin::symmetric(14, 6))
                    .stroke(Stroke::new(1.0, t.divider)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(s::APP_NAME).strong().color(t.ink));
                    ui.label(RichText::new(s::M2_BANNER).small().color(t.muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(s::PLATFORM_LABEL).small().color(t.muted));
                        if self.offline {
                            ui.label(RichText::new(s::STATE_OFFLINE).small().color(t.warning));
                        }
                        if !self.status_note.is_empty() {
                            ui.label(
                                RichText::new(&self.status_note)
                                    .small()
                                    .color(t.accent_text),
                            );
                        }
                    });
                });
            });

        let unread = self.activity_events.iter().filter(|e| !e.read).count();
        let activity_label = s::activity_nav_label(unread);
        Panel::top("rp_nav_bar")
            .frame(
                Frame::new()
                    .fill(t.surface)
                    .inner_margin(Margin::symmetric(14, 8))
                    .stroke(Stroke::new(1.0, t.divider)),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (screen, label) in [
                        (Screen::Dashboard, s::NAV_DASHBOARD.to_owned()),
                        (Screen::Activity, activity_label),
                        (Screen::Operations, s::NAV_OPERATIONS.to_owned()),
                        (Screen::Settings, s::NAV_SETTINGS.to_owned()),
                    ] {
                        let active = self.screen == screen;
                        let btn = egui::Button::new(
                            RichText::new(label)
                                .color(if active { t.accent_fg } else { t.ink })
                                .strong(),
                        )
                        .fill(if active { t.accent } else { t.surface })
                        .stroke(Stroke::new(
                            1.0,
                            if active { t.accent } else { t.control_border },
                        ));
                        if ui.add(btn).clicked() {
                            self.screen = screen;
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let remote_only = self.count_remote_only_monitored();
                        let total = self.checkouts.len() + remote_only;
                        let ahead = self.checkouts.iter().filter(|r| r.is_ahead()).count();
                        let diverged = self.checkouts.iter().filter(|r| r.is_diverged()).count();
                        let modified = self.checkouts.iter().filter(|r| r.is_modified()).count();
                        ui.label(
                            RichText::new(s::summary_counts(total, ahead, diverged, modified))
                                .small()
                                .color(t.muted),
                        );
                    });
                });
            });
    }

    fn count_remote_only_monitored(&self) -> usize {
        let linked: HashSet<u64> = self
            .checkouts
            .iter()
            .filter_map(|c| {
                self.matched_github_repo_for(c)
                    .map(|r| r.identity.github_repo_id)
            })
            .collect();
        self.github_repos
            .iter()
            .filter(|r| r.monitored && !linked.contains(&r.identity.github_repo_id))
            .count()
    }

    fn render_dashboard(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        if let Some(err) = self.last_error.clone() {
            Frame::new()
                .fill(t.error_tint)
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(err).color(t.error_on_tint));
                        if ui.button(s::BTN_DISMISS).clicked() {
                            self.last_error = None;
                        }
                    });
                });
            ui.add_space(6.0);
        }

        if !self.active_alerts.is_empty() {
            Frame::new()
                .fill(t.selected)
                .stroke(Stroke::new(1.0, t.accent))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for alert in self.active_alerts.iter().take(2) {
                            ui.label(RichText::new(&alert.title).strong().small().color(t.ink));
                            ui.label(RichText::new(&alert.body).small().color(t.muted));
                        }
                        if self.active_alerts.len() > 2 {
                            ui.label(
                                RichText::new(format!("+{} more", self.active_alerts.len() - 2))
                                    .small()
                                    .color(t.muted),
                            );
                        }
                        if ui.button(s::BTN_DISMISS_ALERTS).clicked() {
                            self.send(AppCommand::DismissAlerts);
                        }
                    });
                });
            ui.add_space(6.0);
        }

        // Combinable filter strip and search bar rendered first for exact UIA/Narrator order.
        let mut prefs_dirty = false;
        ui.horizontal_wrapped(|ui| {
            type FilterToggle = (&'static str, bool, fn(&mut AppPreferences));
            let toggles: [FilterToggle; 7] = [
                (s::FILTER_FAVORITE, self.prefs.filters.only_favorites, |p| {
                    p.filters.only_favorites = !p.filters.only_favorites
                }),
                (s::FILTER_AHEAD, self.prefs.filters.only_ahead, |p| {
                    p.filters.only_ahead = !p.filters.only_ahead
                }),
                (s::FILTER_DIVERGED, self.prefs.filters.only_diverged, |p| {
                    p.filters.only_diverged = !p.filters.only_diverged
                }),
                (s::FILTER_MODIFIED, self.prefs.filters.only_modified, |p| {
                    p.filters.only_modified = !p.filters.only_modified
                }),
                (s::FILTER_STALE, self.prefs.filters.only_stale, |p| {
                    p.filters.only_stale = !p.filters.only_stale
                }),
                (
                    s::FILTER_ATTENTION,
                    self.prefs.filters.only_attention,
                    |p| p.filters.only_attention = !p.filters.only_attention,
                ),
                (s::FILTER_SHOW_HIDDEN, self.prefs.filters.show_hidden, |p| {
                    p.filters.show_hidden = !p.filters.show_hidden
                }),
            ];
            for (label, active, toggle_fn) in toggles {
                let btn = egui::Button::new(RichText::new(label).color(if active {
                    t.accent_fg
                } else {
                    t.ink
                }))
                .fill(if active { t.accent } else { t.surface })
                .stroke(Stroke::new(
                    1.0,
                    if active { t.accent } else { t.control_border },
                ));
                if ui.add(btn).clicked() {
                    toggle_fn(&mut self.prefs);
                    prefs_dirty = true;
                }
            }
            if self.prefs.filters.has_active_filter() && ui.button(s::BTN_CLEAR_FILTERS).clicked() {
                self.prefs.filters.clear();
                prefs_dirty = true;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.is_scanning {
                    if ui.button(s::BTN_CANCEL_SCAN).clicked() {
                        self.send(AppCommand::CancelScan);
                    }
                } else if ui
                    .add_enabled(
                        !self.prefs.roots.is_empty(),
                        egui::Button::new(s::BTN_REFRESH),
                    )
                    .clicked()
                {
                    self.send(AppCommand::RefreshAll);
                }
                if ui
                    .add_enabled(
                        !self.connections.is_empty() && !self.offline,
                        egui::Button::new(s::BTN_REFRESH_GITHUB),
                    )
                    .clicked()
                {
                    self.send(AppCommand::RefreshGitHubAll);
                }
                let edit = egui::TextEdit::singleline(&mut self.prefs.filters.search_query)
                    .hint_text(s::SEARCH_PLACEHOLDER)
                    .desired_width(210.0);
                let resp = ui.add(edit);
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, s::SEARCH_A11Y_LABEL)
                });
                if resp.changed() {
                    prefs_dirty = true;
                }
                if self.focus_search_requested {
                    resp.request_focus();
                    self.focus_search_requested = false;
                }
            });
        });
        if prefs_dirty {
            self.persist_prefs();
        }

        if !self.saved_groups.is_empty() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let all_active = self.active_group_filter.is_none();
                let all_btn =
                    egui::Button::new(RichText::new(s::BTN_ALL_GROUPS).color(if all_active {
                        t.accent_fg
                    } else {
                        t.ink
                    }))
                    .fill(if all_active { t.accent } else { t.surface })
                    .stroke(Stroke::new(
                        1.0,
                        if all_active {
                            t.accent
                        } else {
                            t.control_border
                        },
                    ));
                if ui.add(all_btn).clicked() {
                    self.active_group_filter = None;
                }
                for group in &self.saved_groups {
                    let active =
                        self.active_group_filter.as_deref() == Some(group.group_id.as_str());
                    let btn = egui::Button::new(RichText::new(&group.name).color(if active {
                        t.accent_fg
                    } else {
                        t.ink
                    }))
                    .fill(if active { t.accent } else { t.surface })
                    .stroke(Stroke::new(
                        1.0,
                        if active { t.accent } else { t.control_border },
                    ));
                    if ui.add(btn).clicked() {
                        self.active_group_filter = Some(group.group_id.clone());
                    }
                }
            });
        }

        ui.add_space(4.0);
        ui.label(RichText::new(s::SYNC_DISCLAIMER).small().color(t.muted));
        ui.add_space(6.0);

        if self.checkouts.is_empty()
            && self.github_repos.iter().all(|r| !r.monitored)
            && !self.is_scanning
        {
            self.render_empty_onboarding(ui, t);
            return;
        }

        if self.checkouts.is_empty() && self.github_repos.is_empty() && self.is_scanning {
            Frame::new()
                .fill(t.surface)
                .stroke(Stroke::new(1.0, t.divider))
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(s::STATE_SCANNING_TITLE).strong().color(t.ink));
                    });
                });
            return;
        }

        let visible = self.visible_rows();
        let visible_checkout_ids: HashSet<String> = visible
            .iter()
            .filter_map(|row| match row {
                DashboardRow::Checkout(idx) => Some(self.checkouts[*idx].checkout_id.0.clone()),
                DashboardRow::RemoteRepo(_) => None,
            })
            .collect();
        let hidden_selected =
            hidden_selection_count(&self.selected_bulk_ids, &visible_checkout_ids);
        if !self.checkouts.is_empty() || !self.selected_bulk_ids.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !visible_checkout_ids.is_empty(),
                        egui::Button::new(s::BTN_SELECT_VISIBLE),
                    )
                    .clicked()
                {
                    for id in &visible_checkout_ids {
                        self.selected_bulk_ids.insert(id.clone());
                    }
                }
                if ui
                    .add_enabled(
                        !self.selected_bulk_ids.is_empty(),
                        egui::Button::new(s::BTN_CLEAR_SELECTION),
                    )
                    .clicked()
                {
                    self.selected_bulk_ids.clear();
                }
                let sel_color = if hidden_selected > 0 {
                    t.warning
                } else {
                    t.muted
                };
                ui.label(
                    RichText::new(s::bulk_selection_label(
                        self.selected_bulk_ids.len(),
                        hidden_selected,
                    ))
                    .small()
                    .color(sel_color),
                );
                let review_bulk = egui::Button::new(RichText::new(s::BTN_REVIEW_BULK_PUSH).color(
                    if self.selected_bulk_ids.is_empty() {
                        t.disabled_fg
                    } else {
                        t.accent_fg
                    },
                ))
                .fill(if self.selected_bulk_ids.is_empty() {
                    t.disabled_bg
                } else {
                    t.accent
                });
                if ui
                    .add_enabled(!self.selected_bulk_ids.is_empty(), review_bulk)
                    .clicked()
                {
                    let mut ids: Vec<String> = self.selected_bulk_ids.iter().cloned().collect();
                    ids.sort();
                    self.send(AppCommand::PrepareBulkPush { checkout_ids: ids });
                }
            });
            ui.add_space(4.0);
        }

        let dock_reserve = if self.dock_open { 190.0 } else { 42.0 };
        let table_height = (ui.available_height() - dock_reserve).max(160.0);

        if visible.is_empty() {
            Frame::new()
                .fill(t.surface)
                .stroke(Stroke::new(1.0, t.divider))
                .inner_margin(Margin::same(20))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(s::STATE_NO_MATCH_TITLE).strong().color(t.ink));
                        ui.label(RichText::new(s::STATE_NO_MATCH_BODY).color(t.muted));
                        if ui.button(s::BTN_CLEAR_FILTERS).clicked() {
                            self.prefs.filters.clear();
                            self.persist_prefs();
                        }
                    });
                });
        } else {
            self.render_table(ui, t, &visible, table_height);
        }

        ui.add_space(6.0);
        // Context dock rendered AFTER the table inside CentralPanel so UIA/Narrator order matches visual order.
        self.render_inline_dock(ui, t);
    }

    fn render_empty_onboarding(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        Frame::new()
            .fill(t.surface)
            .stroke(Stroke::new(1.0, t.divider))
            .inner_margin(Margin::same(28))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(s::STATE_EMPTY_TITLE).strong().color(t.ink));
                    ui.add_space(4.0);
                    ui.label(RichText::new(s::STATE_EMPTY_BODY).color(t.muted));
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(s::SCAN_ROOT_LABEL).color(t.ink));
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.root_input)
                                .hint_text(s::SCAN_ROOT_HINT)
                                .desired_width(300.0),
                        );
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::TextInput,
                                true,
                                s::SCAN_ROOT_LABEL,
                            )
                        });
                        let scan_btn = egui::Button::new(
                            RichText::new(s::BTN_ADD_AND_SCAN).color(t.accent_fg),
                        )
                        .fill(t.accent);
                        if ui.add(scan_btn).clicked()
                            || (resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                        {
                            self.add_root_and_scan();
                        }
                    });
                });
            });
    }

    fn render_table(
        &mut self,
        ui: &mut egui::Ui,
        t: MossTokens,
        visible: &[DashboardRow],
        max_height: f32,
    ) {
        let now = Timestamp::now();
        let mut clicked_sort: Option<SortKey> = None;
        let mut select_next: Option<DashboardSelection> = None;
        let mut open_folder_path: Option<String> = None;
        let mut toggle_fav_checkout: Option<String> = None;
        let mut toggle_fav_repo: Option<(u64, bool)> = None;
        let mut refresh_repo_id: Option<u64> = None;
        let mut toggle_bulk_id: Option<(String, bool)> = None;

        Frame::new()
            .fill(t.surface)
            .stroke(Stroke::new(1.0, t.divider))
            .show(ui, |ui| {
                TableBuilder::new(ui)
                    .striped(false)
                    .resizable(true)
                    .max_scroll_height(max_height)
                    .column(Column::initial(36.0).at_least(32.0))
                    .column(Column::initial(170.0).at_least(115.0))
                    .column(Column::initial(105.0).at_least(75.0))
                    .column(Column::initial(115.0).at_least(80.0))
                    .column(Column::initial(130.0).at_least(95.0))
                    .column(Column::remainder().at_least(130.0))
                    .column(Column::initial(110.0).at_least(80.0))
                    .column(Column::initial(75.0).at_least(60.0))
                    .column(Column::initial(140.0).at_least(110.0))
                    .header(28.0, |mut header| {
                        let headers = [
                            (s::BULK_COL_SELECT, None),
                            (s::COL_REPOSITORY, Some(SortKey::Repository)),
                            (s::COL_BRANCH, None),
                            (s::COL_WORKING_TREE, Some(SortKey::WorkingTree)),
                            (s::COL_REMOTE_COMPARE, Some(SortKey::Ahead)),
                            (s::COL_LATEST_COMMIT, None),
                            (s::COL_RECENT_TAG, None),
                            (s::COL_CHECKED, Some(SortKey::LastChecked)),
                            (s::COL_ACTION, None),
                        ];
                        for (label, sort_opt) in headers {
                            header.col(|ui| {
                                if let Some(key) = sort_opt {
                                    let suffix = if self.prefs.sort_key == key {
                                        match self.prefs.sort_dir {
                                            SortDir::Asc => " (asc)",
                                            SortDir::Desc => " (desc)",
                                        }
                                    } else {
                                        ""
                                    };
                                    if ui
                                        .button(
                                            RichText::new(format!("{label}{suffix}"))
                                                .small()
                                                .strong()
                                                .color(t.muted),
                                        )
                                        .clicked()
                                    {
                                        clicked_sort = Some(key);
                                    }
                                } else {
                                    ui.label(RichText::new(label).small().strong().color(t.muted));
                                }
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(34.0, visible.len(), |mut row_ui| {
                            match &visible[row_ui.index()] {
                                DashboardRow::Checkout(idx) => {
                                    let row = &self.checkouts[*idx];
                                    let matched = self.matched_github_repo_for(row);
                                    let is_sel = matches!(
                                        &self.selection,
                                        Some(DashboardSelection::Checkout(cur)) if cur == &row.checkout_id.0
                                    );
                                    let wt_label = format_working_tree(row);
                                    let sync_label = format_sync_state(row);
                                    let display = row.display_repo();
                                    let tag_label = format_recent_tag(matched);
                                    let a11y = s::row_a11y_label(
                                        &display,
                                        row.branch_label(),
                                        &sync_label,
                                        &wt_label,
                                    );
                                    row_ui.set_selected(is_sel);

                                    row_ui.col(|ui| {
                                        let mut bulk_checked =
                                            self.selected_bulk_ids.contains(&row.checkout_id.0);
                                        let sel_a11y = format!("Select {display} for bulk push");
                                        let cb_resp = ui.checkbox(&mut bulk_checked, "");
                                        cb_resp.widget_info(|| {
                                            egui::WidgetInfo::selected(
                                                egui::Role::CheckBox,
                                                true,
                                                bulk_checked,
                                                &sel_a11y,
                                            )
                                        });
                                        if cb_resp.changed() {
                                            toggle_bulk_id =
                                                Some((row.checkout_id.0.clone(), bulk_checked));
                                        }
                                    });
                                    row_ui.col(|ui| {
                                        let label = if row.is_favorite {
                                            format!("* {display}")
                                        } else {
                                            display.clone()
                                        };
                                        let resp = ui.selectable_label(is_sel, label);
                                        resp.widget_info(|| {
                                            egui::WidgetInfo::selected(
                                                egui::Role::Button,
                                                true,
                                                is_sel,
                                                &a11y,
                                            )
                                        });
                                        if resp.clicked() {
                                            select_next = Some(DashboardSelection::Checkout(
                                                row.checkout_id.0.clone(),
                                            ));
                                        }
                                    });
                                    row_ui.col(|ui| {
                                        ui.label(
                                            RichText::new(row.branch_label())
                                                .monospace()
                                                .color(t.muted),
                                        );
                                    });
                                    row_ui.col(|ui| {
                                        let col = if row.is_missing {
                                            t.error
                                        } else if row.is_modified() {
                                            t.warning
                                        } else {
                                            t.muted
                                        };
                                        ui.label(RichText::new(wt_label).color(col));
                                    });
                                    row_ui.col(|ui| {
                                        let col = if row.is_missing || row.upstream_missing {
                                            t.error
                                        } else {
                                            match row.sync_state {
                                                SyncState::Ahead { .. } => t.accent_text,
                                                SyncState::Diverged { .. }
                                                | SyncState::DetachedHead
                                                | SyncState::UpstreamMissing => t.error,
                                                SyncState::Stale => t.warning,
                                                SyncState::Synced => t.ok,
                                                _ => t.muted,
                                            }
                                        };
                                        ui.label(RichText::new(sync_label).color(col));
                                    });
                                    row_ui.col(|ui| {
                                        let subject = row
                                            .latest_commit_subject
                                            .as_deref()
                                            .or_else(|| {
                                                matched.and_then(|m| {
                                                    m.latest_commit_subject.as_deref()
                                                })
                                            })
                                            .or(row.unsupported_reason.as_deref())
                                            .unwrap_or("");
                                        ui.label(RichText::new(subject).color(t.muted));
                                    });
                                    row_ui.col(|ui| {
                                        let col = if matched
                                            .is_some_and(|m| m.tag_scan_incomplete)
                                        {
                                            t.warning
                                        } else {
                                            t.muted
                                        };
                                        ui.label(RichText::new(tag_label).color(col));
                                    });
                                    row_ui.col(|ui| {
                                        ui.label(
                                            RichText::new(format_age(now, row.last_inspected_at))
                                                .color(t.muted),
                                        );
                                    });
                                    row_ui.col(|ui| {
                                        ui.horizontal(|ui| {
                                            let fav_lbl = if row.is_favorite {
                                                s::BTN_UNFAVORITE
                                            } else {
                                                s::BTN_FAVORITE
                                            };
                                            if ui.button(fav_lbl).clicked() {
                                                toggle_fav_checkout =
                                                    Some(row.checkout_id.0.clone());
                                            }
                                            if !row.is_missing
                                                && ui.button(s::BTN_OPEN_FOLDER).clicked()
                                            {
                                                open_folder_path =
                                                    Some(row.canonical_path.clone());
                                            }
                                        });
                                    });
                                }
                                DashboardRow::RemoteRepo(idx) => {
                                    let repo = &self.github_repos[*idx];
                                    let repo_id = repo.identity.github_repo_id;
                                    let sync_st = self.sync_state_for_repo(repo_id);
                                    let is_sel = matches!(
                                        &self.selection,
                                        Some(DashboardSelection::RemoteRepo(cur)) if *cur == repo_id
                                    );
                                    let status_lbl =
                                        format_remote_status(repo, sync_st, self.offline);
                                    let tag_label = format_recent_tag(Some(repo));
                                    let a11y = s::row_a11y_label(
                                        &repo.full_name,
                                        &repo.default_branch,
                                        status_lbl,
                                        s::STATE_REMOTE_ONLY,
                                    );
                                    row_ui.set_selected(is_sel);

                                    row_ui.col(|ui| {
                                        ui.label("");
                                    });
                                    row_ui.col(|ui| {
                                        let label = if repo.is_favorite {
                                            format!("* {}", repo.full_name)
                                        } else {
                                            repo.full_name.clone()
                                        };
                                        let resp = ui.selectable_label(is_sel, label);
                                        resp.widget_info(|| {
                                            egui::WidgetInfo::selected(
                                                egui::Role::Button,
                                                true,
                                                is_sel,
                                                &a11y,
                                            )
                                        });
                                        if resp.clicked() {
                                            select_next =
                                                Some(DashboardSelection::RemoteRepo(repo_id));
                                        }
                                    });
                                    row_ui.col(|ui| {
                                        ui.label(
                                            RichText::new(&repo.default_branch)
                                                .monospace()
                                                .color(t.muted),
                                        );
                                    });
                                    row_ui.col(|ui| {
                                        ui.label(RichText::new(s::STATE_REMOTE_ONLY).color(t.muted));
                                    });
                                    row_ui.col(|ui| {
                                        let col = if status_lbl == s::STATE_ACCESS_LOST {
                                            t.error
                                        } else if status_lbl == s::STATE_OFFLINE
                                            || status_lbl == s::STATE_PARTIAL_DATA
                                            || status_lbl == s::STATE_TAG_SCAN_INCOMPLETE
                                        {
                                            t.warning
                                        } else {
                                            t.ok
                                        };
                                        ui.label(RichText::new(status_lbl).color(col));
                                    });
                                    row_ui.col(|ui| {
                                        let subj = repo
                                            .latest_commit_subject
                                            .as_deref()
                                            .unwrap_or(s::LABEL_NO_COMMITS);
                                        ui.label(RichText::new(subj).color(t.muted));
                                    });
                                    row_ui.col(|ui| {
                                        let col = if repo.tag_scan_incomplete {
                                            t.warning
                                        } else {
                                            t.muted
                                        };
                                        ui.label(RichText::new(tag_label).color(col));
                                    });
                                    row_ui.col(|ui| {
                                        let age = repo
                                            .last_checked_at
                                            .map_or_else(|| s::LABEL_NOT_CHECKED.to_owned(), |ts| format_age(now, ts));
                                        ui.label(RichText::new(age).color(t.muted));
                                    });
                                    row_ui.col(|ui| {
                                        ui.horizontal(|ui| {
                                            let fav_lbl = if repo.is_favorite {
                                                s::BTN_UNFAVORITE
                                            } else {
                                                s::BTN_FAVORITE
                                            };
                                            if ui.button(fav_lbl).clicked() {
                                                toggle_fav_repo = Some((repo_id, !repo.is_favorite));
                                            }
                                            if ui
                                                .add_enabled(
                                                    !self.offline,
                                                    egui::Button::new(s::BTN_REFRESH_REPO),
                                                )
                                                .clicked()
                                            {
                                                refresh_repo_id = Some(repo_id);
                                            }
                                        });
                                    });
                                }
                            }
                        });
                    });
            });

        if let Some(key) = clicked_sort {
            self.toggle_sort(key);
        }
        if let Some((cid, checked)) = toggle_bulk_id {
            if checked {
                self.selected_bulk_ids.insert(cid);
            } else {
                self.selected_bulk_ids.remove(&cid);
            }
        }
        if let Some(sel) = select_next {
            match sel {
                DashboardSelection::Checkout(id) => self.select_checkout(id),
                DashboardSelection::RemoteRepo(id) => self.select_remote_repo(id),
            }
        }
        if let Some(id) = toggle_fav_checkout {
            self.toggle_favorite(&id);
        }
        if let Some((repo_id, fav)) = toggle_fav_repo {
            self.send(AppCommand::ToggleRepoFavorite {
                repo_id,
                favorite: fav,
            });
        }
        if let Some(repo_id) = refresh_repo_id {
            self.send(AppCommand::RefreshGitHubRepo { repo_id });
        }
        if let Some(path) = open_folder_path {
            self.open_folder_in_explorer(&path);
        }
    }

    fn render_inline_dock(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        Frame::new()
            .fill(t.surface)
            .stroke(Stroke::new(1.0, t.divider))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (tab, label) in [
                        (DockTab::Detail, s::DOCK_TAB_DETAIL),
                        (DockTab::Changes, s::DOCK_TAB_CHANGES),
                        (DockTab::Activity, s::DOCK_TAB_ACTIVITY),
                        (DockTab::Operations, s::DOCK_TAB_OPERATIONS),
                    ] {
                        let active = self.dock_open && self.dock_tab == tab;
                        if ui.selectable_label(active, label).clicked() {
                            self.dock_tab = tab;
                            self.dock_open = true;
                            if tab == DockTab::Changes
                                && let Some(row) = self.selected_checkout().cloned()
                                && !row.is_missing
                                && row.kind.is_supported_for_local_status()
                            {
                                self.send(AppCommand::LoadChanges {
                                    checkout_id: row.checkout_id.0,
                                    path: row.canonical_path,
                                });
                            }
                            self.persist_prefs();
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let toggle = if self.dock_open {
                            s::DOCK_COLLAPSE
                        } else {
                            s::DOCK_EXPAND
                        };
                        if ui.button(toggle).clicked() {
                            self.dock_open = !self.dock_open;
                            self.persist_prefs();
                        }
                    });
                });

                if !self.dock_open {
                    return;
                }
                ui.separator();

                match self.dock_tab {
                    DockTab::Detail => self.render_dock_detail(ui, t),
                    DockTab::Changes => self.render_dock_changes(ui, t),
                    DockTab::Activity => self.render_dock_activity(ui, t),
                    DockTab::Operations => {
                        ui.label(RichText::new(s::OPERATIONS_SUBTITLE).color(t.muted));
                    }
                }
            });
    }

    fn render_dock_detail(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        if let Some(row) = self.selected_checkout().cloned() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(row.display_repo()).strong().color(t.ink));
                ui.label(
                    RichText::new(checkout_kind_label(row.kind))
                        .small()
                        .color(t.muted),
                );
                ui.label(
                    RichText::new(&row.canonical_path)
                        .monospace()
                        .small()
                        .color(t.muted),
                );
            });
            if let Some(url) = &row.remote_url {
                ui.label(
                    RichText::new(format!("Remote: {url}"))
                        .monospace()
                        .small()
                        .color(t.muted),
                );
            }
            if !self.github_repos.is_empty() {
                let current_label = row
                    .linked_repo_id
                    .as_ref()
                    .map(|id| self.repo_full_name(id.github_repo_id))
                    .unwrap_or_else(|| s::LABEL_UNLINKED.to_owned());
                let mut next_link: Option<Option<RepoIdentity>> = None;
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(s::LABEL_LINKED_REPO).small().color(t.muted));
                    ComboBox::from_id_salt("rp_link_repo_combo")
                        .selected_text(current_label)
                        .show_ui(ui, |ui| {
                            for repo in &self.github_repos {
                                let selected = row.linked_repo_id.as_ref().is_some_and(|id| {
                                    id.github_repo_id == repo.identity.github_repo_id
                                });
                                if ui.selectable_label(selected, &repo.full_name).clicked() {
                                    next_link = Some(Some(repo.identity.clone()));
                                }
                            }
                        });
                    if row.linked_repo_id.is_some() && ui.button(s::BTN_UNLINK_REPO).clicked() {
                        next_link = Some(None);
                    }
                });
                if let Some(link) = next_link {
                    self.send(AppCommand::LinkCheckoutRepo {
                        checkout_id: row.checkout_id.0.clone(),
                        repo: link,
                    });
                }
            }
            if let Some(reason) = &row.unsupported_reason {
                ui.label(RichText::new(reason).small().color(t.warning));
            }
            if row.is_missing {
                ui.label(RichText::new(s::STATE_MISSING_NOTE).small().color(t.error));
            }
            ui.horizontal_wrapped(|ui| {
                if !row.is_missing {
                    let review_btn =
                        egui::Button::new(RichText::new(s::BTN_REVIEW_PUSH).color(t.accent_fg))
                            .fill(t.accent);
                    if ui.add(review_btn).clicked() {
                        self.send(AppCommand::PreparePush {
                            checkout_id: row.checkout_id.0.clone(),
                        });
                    }
                    if ui.button(s::BTN_OPEN_FOLDER).clicked() {
                        self.open_folder_in_explorer(&row.canonical_path);
                    }
                }
                let fav_btn = if row.is_favorite {
                    s::BTN_UNFAVORITE
                } else {
                    s::BTN_FAVORITE
                };
                if ui.button(fav_btn).clicked() {
                    self.toggle_favorite(&row.checkout_id.0);
                }
                let hide_btn = if row.is_hidden {
                    s::BTN_UNHIDE
                } else {
                    s::BTN_HIDE
                };
                if ui.button(hide_btn).clicked() {
                    self.toggle_hidden(&row.checkout_id.0);
                }
                if row.is_missing && ui.button(s::BTN_RELOCATE).clicked() {
                    self.relocate_target_id = Some(row.checkout_id.0.clone());
                    self.relocate_input = row.canonical_path.clone();
                }
                if ui.button(s::BTN_FORGET).clicked() {
                    self.forget_row(&row.checkout_id.0);
                }
            });
            return;
        }

        if let Some(repo) = self.selected_remote_repo().cloned() {
            let repo_id = repo.identity.github_repo_id;
            let mut flags = vec![if repo.is_private {
                s::LABEL_PRIVATE
            } else {
                s::LABEL_PUBLIC
            }];
            if repo.is_archived {
                flags.push(s::LABEL_ARCHIVED);
            }
            if repo.is_fork {
                flags.push(s::LABEL_FORK);
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&repo.full_name).strong().color(t.ink));
                ui.label(RichText::new(flags.join(" · ")).small().color(t.muted));
                ui.label(
                    RichText::new(&repo.default_branch)
                        .monospace()
                        .small()
                        .color(t.muted),
                );
            });
            let commit_line = format!(
                "{} ({})",
                repo.latest_commit_subject
                    .as_deref()
                    .unwrap_or(s::LABEL_NO_COMMITS),
                short_oid(repo.latest_commit_oid.as_deref())
            );
            ui.label(RichText::new(commit_line).small().color(t.muted));
            ui.label(
                RichText::new(format!(
                    "{}: {}",
                    s::COL_RECENT_TAG,
                    format_recent_tag(Some(&repo))
                ))
                .small()
                .color(if repo.tag_scan_incomplete {
                    t.warning
                } else {
                    t.muted
                }),
            );
            if let Some(err) = &repo.last_error {
                ui.label(RichText::new(err).small().color(t.error));
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!self.offline, egui::Button::new(s::BTN_REFRESH_REPO))
                    .clicked()
                {
                    self.send(AppCommand::RefreshGitHubRepo { repo_id });
                }
                let fav_lbl = if repo.is_favorite {
                    s::BTN_UNFAVORITE
                } else {
                    s::BTN_FAVORITE
                };
                if ui.button(fav_lbl).clicked() {
                    self.send(AppCommand::ToggleRepoFavorite {
                        repo_id,
                        favorite: !repo.is_favorite,
                    });
                }
                if ui.button(s::BTN_STOP_MONITORING).clicked() {
                    self.send(AppCommand::ToggleRepoMonitored {
                        repo_id,
                        monitored: false,
                    });
                }
            });
            return;
        }

        ui.label(RichText::new(s::DOCK_NO_SELECTION).color(t.muted));
    }

    fn render_dock_changes(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        let Some(row) = self.selected_checkout().cloned() else {
            ui.label(RichText::new(s::DOCK_CHANGES_UNSUPPORTED).color(t.muted));
            return;
        };
        if row.is_missing || !row.kind.is_supported_for_local_status() {
            ui.label(RichText::new(s::DOCK_CHANGES_UNSUPPORTED).color(t.muted));
            return;
        }
        if self.loaded_changes_for.as_deref() != Some(row.checkout_id.0.as_str()) {
            ui.label(RichText::new(s::DOCK_CHANGES_LOADING).color(t.muted));
            return;
        }
        if self.loaded_changes.is_empty() {
            ui.label(RichText::new(s::DOCK_CHANGES_EMPTY).color(t.ok));
        } else {
            ScrollArea::vertical().max_height(88.0).show(ui, |ui| {
                for file in &self.loaded_changes {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format_changed_status(file.status))
                                .small()
                                .color(t.warning),
                        );
                        ui.label(RichText::new(&file.path).monospace().small().color(t.ink));
                    });
                }
            });
        }
    }

    fn render_dock_activity(&self, ui: &mut egui::Ui, t: MossTokens) {
        ui.label(RichText::new(s::ACTIVITY_SUBTITLE).small().color(t.muted));
        let filter_repo_id = match &self.selection {
            Some(DashboardSelection::RemoteRepo(id)) => Some(*id),
            Some(DashboardSelection::Checkout(_)) => self
                .selected_checkout()
                .and_then(|c| self.matched_github_repo_for(c))
                .map(|r| r.identity.github_repo_id),
            None => None,
        };
        let matching: Vec<&ActivityEvent> = self
            .activity_events
            .iter()
            .filter(|e| filter_repo_id.is_none_or(|id| e.repo.github_repo_id == id))
            .take(5)
            .collect();
        if matching.is_empty() {
            ui.label(RichText::new(s::ACTIVITY_EMPTY).small().color(t.muted));
            return;
        }
        let now = Timestamp::now();
        for ev in matching {
            let line = format!(
                "{} · {} · {} ({} -> {}) · {}",
                format_activity_kind(&ev.kind),
                self.repo_full_name(ev.repo.github_repo_id),
                ev.ref_name,
                short_oid(ev.prior_target.as_deref()),
                short_oid(ev.current_target.as_deref()),
                format_age(now, ev.observed_at)
            );
            ui.label(RichText::new(line).small().color(t.ink));
        }
    }

    fn render_activity_screen(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        ui.label(RichText::new(s::NAV_ACTIVITY).strong().color(t.ink));
        ui.label(RichText::new(s::ACTIVITY_SUBTITLE).small().color(t.muted));
        ui.add_space(6.0);

        ui.horizontal_wrapped(|ui| {
            for (filter, label) in [
                (ActivityKindFilter::All, s::ACTIVITY_FILTER_ALL),
                (ActivityKindFilter::Commits, s::ACTIVITY_FILTER_COMMITS),
                (ActivityKindFilter::Tags, s::ACTIVITY_FILTER_TAGS),
                (ActivityKindFilter::Rewrites, s::ACTIVITY_FILTER_REWRITES),
            ] {
                let active = self.activity_filter == filter;
                let btn = egui::Button::new(RichText::new(label).color(if active {
                    t.accent_fg
                } else {
                    t.ink
                }))
                .fill(if active { t.accent } else { t.surface })
                .stroke(Stroke::new(
                    1.0,
                    if active { t.accent } else { t.control_border },
                ));
                if ui.add(btn).clicked() {
                    self.activity_filter = filter;
                }
            }

            let unread_btn = egui::Button::new(RichText::new(s::ACTIVITY_FILTER_UNREAD).color(
                if self.activity_unread_only {
                    t.accent_fg
                } else {
                    t.ink
                },
            ))
            .fill(if self.activity_unread_only {
                t.accent
            } else {
                t.surface
            })
            .stroke(Stroke::new(
                1.0,
                if self.activity_unread_only {
                    t.accent
                } else {
                    t.control_border
                },
            ));
            if ui.add(unread_btn).clicked() {
                self.activity_unread_only = !self.activity_unread_only;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let has_unread = self.activity_events.iter().any(|e| !e.read);
                if ui
                    .add_enabled(has_unread, egui::Button::new(s::BTN_MARK_ALL_READ))
                    .clicked()
                {
                    self.send(AppCommand::MarkAllEventsRead);
                }
                let edit = egui::TextEdit::singleline(&mut self.activity_search)
                    .hint_text(s::ACTIVITY_SEARCH_PLACEHOLDER)
                    .desired_width(220.0);
                let resp = ui.add(edit);
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, s::ACTIVITY_SEARCH_A11Y)
                });
            });
        });
        ui.add_space(8.0);

        let query = self.activity_search.trim().to_ascii_lowercase();
        let filtered: Vec<ActivityEvent> = self
            .activity_events
            .iter()
            .filter(|e| self.activity_filter.matches(&e.kind))
            .filter(|e| !self.activity_unread_only || !e.read)
            .filter(|e| {
                if query.is_empty() {
                    return true;
                }
                let name = self
                    .repo_full_name(e.repo.github_repo_id)
                    .to_ascii_lowercase();
                name.contains(&query) || e.ref_name.to_ascii_lowercase().contains(&query)
            })
            .cloned()
            .collect();

        if filtered.is_empty() {
            Frame::new()
                .fill(t.surface)
                .stroke(Stroke::new(1.0, t.divider))
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.label(RichText::new(s::ACTIVITY_EMPTY).color(t.muted));
                });
            return;
        }

        let now = Timestamp::now();
        let mut mark_read_id: Option<String> = None;
        ScrollArea::vertical().show(ui, |ui| {
            for ev in filtered {
                Frame::new()
                    .fill(if ev.read { t.surface } else { t.selected })
                    .stroke(Stroke::new(1.0, t.divider))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format_activity_kind(&ev.kind))
                                    .strong()
                                    .color(t.ink),
                            );
                            ui.label(
                                RichText::new(self.repo_full_name(ev.repo.github_repo_id))
                                    .strong()
                                    .color(t.accent_text),
                            );
                            ui.label(RichText::new(&ev.ref_name).monospace().color(t.muted));
                            ui.label(
                                RichText::new(format!(
                                    "{} -> {}",
                                    short_oid(ev.prior_target.as_deref()),
                                    short_oid(ev.current_target.as_deref())
                                ))
                                .monospace()
                                .small()
                                .color(t.muted),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if !ev.read && ui.button(s::BTN_MARK_READ).clicked() {
                                    mark_read_id = Some(ev.id.clone());
                                }
                                let read_lbl = if ev.read {
                                    s::EVENT_READ
                                } else {
                                    s::EVENT_UNREAD
                                };
                                ui.label(RichText::new(read_lbl).small().color(t.muted));
                                ui.label(
                                    RichText::new(format_age(now, ev.observed_at))
                                        .small()
                                        .color(t.muted),
                                );
                            });
                        });
                    });
                ui.add_space(4.0);
            }
        });

        if let Some(event_id) = mark_read_id {
            self.send(AppCommand::MarkEventRead { event_id });
        }
    }

    fn render_settings_screen(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        ScrollArea::vertical().show(ui, |ui| {
            ui.label(RichText::new(s::NAV_SETTINGS).strong().color(t.ink));
            ui.label(RichText::new(s::SETTINGS_SUBTITLE).color(t.muted));
            ui.separator();

            if let Some(err) = self.last_error.clone() {
                Frame::new()
                    .fill(t.error_tint)
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(err).color(t.error_on_tint));
                            if ui.button(s::BTN_DISMISS).clicked() {
                                self.last_error = None;
                            }
                        });
                    });
                ui.add_space(6.0);
            }

            // GitHub connections (fine-grained PAT)
            ui.label(
                RichText::new(s::SETTINGS_CONNECTIONS_HEADING)
                    .strong()
                    .color(t.ink),
            );
            ui.label(
                RichText::new(s::SETTINGS_CONNECTIONS_SCOPE)
                    .small()
                    .color(t.muted),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(s::SETTINGS_OWNER_LABEL).color(t.ink));
                let owner_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.owner_scope_input).desired_width(180.0),
                );
                owner_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, s::SETTINGS_OWNER_LABEL)
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(s::SETTINGS_TOKEN_LABEL).color(t.ink));
                let tok_edit = egui::TextEdit::singleline(&mut self.token_input)
                    .password(true)
                    .hint_text(s::SETTINGS_TOKEN_HINT)
                    .desired_width(300.0);
                let resp = ui.add(tok_edit);
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, s::SETTINGS_TOKEN_LABEL)
                });
                let connect_btn =
                    egui::Button::new(RichText::new(s::BTN_CONNECT_GITHUB).color(t.accent_fg))
                        .fill(t.accent);
                if ui.add_enabled(!self.offline, connect_btn).clicked() {
                    self.connect_github_from_form();
                }
            });
            ui.checkbox(
                &mut self.allow_session_fallback,
                s::SETTINGS_SESSION_FALLBACK,
            );
            ui.checkbox(
                &mut self.allow_push_on_connect,
                s::SETTINGS_ALLOW_PUSH_CHECKBOX,
            );
            ui.label(
                RichText::new(s::SETTINGS_DISCONNECT_NOTE)
                    .small()
                    .color(t.muted),
            );
            ui.add_space(4.0);

            if self.connections.is_empty() {
                ui.label(RichText::new(s::SETTINGS_NO_CONNECTIONS).color(t.muted));
            } else {
                let mut disconnect_id: Option<String> = None;
                let mut toggle_push: Option<(String, bool)> = None;
                let now = Timestamp::now();
                for conn in &self.connections {
                    Frame::new()
                        .fill(t.surface)
                        .stroke(Stroke::new(1.0, t.divider))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(&conn.login).strong().color(t.ink));
                                let scope_lbl = if conn.owner_scope.is_empty() {
                                    "all accessible owners"
                                } else {
                                    conn.owner_scope.as_str()
                                };
                                ui.label(RichText::new(scope_lbl).small().color(t.muted));
                                ui.label(
                                    RichText::new(&conn.persistence_label)
                                        .small()
                                        .color(t.muted),
                                );
                                let push_lbl = if conn.allow_push {
                                    s::SETTINGS_CONN_PUSH_ENABLED
                                } else {
                                    s::SETTINGS_CONN_READ_ONLY
                                };
                                ui.label(RichText::new(push_lbl).small().color(t.muted));
                                if let Some(ts) = conn.last_validated_at {
                                    ui.label(
                                        RichText::new(format_age(now, ts)).small().color(t.muted),
                                    );
                                }
                                let mut next_push = conn.allow_push;
                                if ui
                                    .checkbox(&mut next_push, s::SETTINGS_ALLOW_PUSH_CHECKBOX)
                                    .changed()
                                {
                                    toggle_push = Some((conn.connection_id.clone(), next_push));
                                }
                                if ui.button(s::BTN_DISCONNECT).clicked() {
                                    disconnect_id = Some(conn.connection_id.clone());
                                }
                            });
                            if let Some(err) = &conn.last_error {
                                ui.label(RichText::new(err).small().color(t.error));
                            }
                        });
                    ui.add_space(4.0);
                }
                if let Some((connection_id, allow_push)) = toggle_push {
                    self.send(AppCommand::SetConnectionPushEnabled {
                        connection_id,
                        allow_push,
                    });
                }
                if let Some(connection_id) = disconnect_id {
                    self.send(AppCommand::DisconnectConnection { connection_id });
                }
            }

            // Monitoring controls
            ui.add_space(12.0);
            ui.label(
                RichText::new(s::SETTINGS_MONITORING_HEADING)
                    .strong()
                    .color(t.ink),
            );
            let mut next_offline = self.offline;
            if ui
                .checkbox(&mut next_offline, s::SETTINGS_OFFLINE_TOGGLE)
                .changed()
            {
                self.offline = next_offline;
                self.send(AppCommand::SetOfflineMode(next_offline));
            }
            let mut next_paused = self.background_paused;
            if ui
                .checkbox(&mut next_paused, s::SETTINGS_PAUSE_TOGGLE)
                .changed()
            {
                self.background_paused = next_paused;
                self.send(AppCommand::SetBackgroundPaused(next_paused));
            }
            let rate_text = match (self.rate_remaining, self.rate_limit) {
                (Some(rem), Some(lim)) => format!("{}: {rem} / {lim}", s::LABEL_RATE_LIMIT),
                _ => s::SETTINGS_RATE_LIMIT_UNKNOWN.to_owned(),
            };
            ui.label(RichText::new(rate_text).small().color(t.muted));

            if !self.github_repos.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(s::SETTINGS_OTHER_REPOS_HEADING)
                        .strong()
                        .color(t.ink),
                );
                let mut toggle_monitor: Option<(u64, bool)> = None;
                ScrollArea::vertical()
                    .id_salt("rp_settings_repos_scroll")
                    .max_height(140.0)
                    .show(ui, |ui| {
                        for repo in &self.github_repos {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&repo.full_name).color(t.ink));
                                let vis = if repo.is_private {
                                    s::LABEL_PRIVATE
                                } else {
                                    s::LABEL_PUBLIC
                                };
                                ui.label(RichText::new(vis).small().color(t.muted));
                                let btn_lbl = if repo.monitored {
                                    s::BTN_STOP_MONITORING
                                } else {
                                    s::BTN_MONITOR
                                };
                                if ui.button(btn_lbl).clicked() {
                                    toggle_monitor =
                                        Some((repo.identity.github_repo_id, !repo.monitored));
                                }
                            });
                        }
                    });
                if let Some((repo_id, monitored)) = toggle_monitor {
                    self.send(AppCommand::ToggleRepoMonitored { repo_id, monitored });
                }
            } else if self.connections.is_empty() {
                ui.label(RichText::new(s::SETTINGS_NO_REPOS).small().color(t.muted));
            }

            // Local folder roots
            ui.add_space(12.0);
            ui.label(RichText::new(s::SCAN_ROOTS_HEADING).strong().color(t.ink));
            ui.horizontal_wrapped(|ui| {
                let edit = egui::TextEdit::singleline(&mut self.root_input)
                    .hint_text(s::SCAN_ROOT_HINT)
                    .desired_width(320.0);
                let resp = ui.add(edit);
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, s::SCAN_ROOT_LABEL)
                });
                if ui.button(s::BTN_ADD_AND_SCAN).clicked() {
                    self.add_root_and_scan();
                }
                if self.is_scanning {
                    if ui.button(s::BTN_CANCEL_SCAN).clicked() {
                        self.send(AppCommand::CancelScan);
                    }
                } else if ui
                    .add_enabled(
                        !self.prefs.roots.is_empty(),
                        egui::Button::new(s::BTN_SCAN_FOLDERS),
                    )
                    .clicked()
                {
                    self.send(AppCommand::ScanRoots {
                        roots: self.prefs.roots.clone(),
                        exclusions: self.prefs.exclusions.clone(),
                    });
                }
            });

            if self.prefs.roots.is_empty() {
                ui.label(RichText::new(s::SCAN_NO_ROOTS).color(t.muted));
            } else {
                let mut remove_idx: Option<usize> = None;
                for (i, root) in self.prefs.roots.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(root).monospace().color(t.ink));
                        if ui.button(s::BTN_REMOVE).clicked() {
                            remove_idx = Some(i);
                        }
                    });
                }
                if let Some(i) = remove_idx {
                    self.prefs.roots.remove(i);
                    self.persist_prefs();
                }
            }

            ui.add_space(10.0);
            ui.label(RichText::new(s::EXCLUSIONS_LABEL).strong().color(t.ink));
            ui.horizontal_wrapped(|ui| {
                let excl_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.exclusions_input).desired_width(360.0),
                );
                excl_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, s::EXCLUSIONS_LABEL)
                });
                if ui.button(s::BTN_SAVE_EXCLUSIONS).clicked() {
                    self.prefs.exclusions = self
                        .exclusions_input
                        .split(',')
                        .map(str::trim)
                        .filter(|p| !p.is_empty())
                        .map(str::to_owned)
                        .collect();
                    self.persist_prefs();
                    self.status_note = "Exclusions saved".to_owned();
                }
            });

            if !self.scan_errors.is_empty() {
                ui.add_space(10.0);
                ui.label(
                    RichText::new(s::SCAN_ERRORS_HEADING)
                        .strong()
                        .color(t.error),
                );
                for err in &self.scan_errors {
                    ui.label(
                        RichText::new(format!("{}: {}", err.path, err.reason))
                            .small()
                            .color(t.error),
                    );
                }
            }
            if self.skipped_cycles > 0 {
                ui.label(
                    RichText::new(format!(
                        "Skipped {} symlink/reparse or duplicate directory references.",
                        self.skipped_cycles
                    ))
                    .small()
                    .color(t.muted),
                );
            }

            // Saved groups
            ui.add_space(12.0);
            ui.label(
                RichText::new(s::SETTINGS_GROUPS_HEADING)
                    .strong()
                    .color(t.ink),
            );
            ui.horizontal_wrapped(|ui| {
                let grp_edit = egui::TextEdit::singleline(&mut self.group_name_input)
                    .hint_text(s::SETTINGS_GROUP_HINT)
                    .desired_width(220.0);
                let grp_resp = ui.add(grp_edit);
                grp_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::TextInput,
                        true,
                        s::SETTINGS_GROUP_NAME_LABEL,
                    )
                });
                let can_save =
                    !self.group_name_input.trim().is_empty() && !self.selected_bulk_ids.is_empty();
                if ui
                    .add_enabled(can_save, egui::Button::new(s::BTN_SAVE_GROUP))
                    .clicked()
                {
                    let mut checkout_ids: Vec<String> =
                        self.selected_bulk_ids.iter().cloned().collect();
                    checkout_ids.sort();
                    let mut repo_ids: Vec<u64> = checkout_ids
                        .iter()
                        .filter_map(|cid| {
                            self.checkouts
                                .iter()
                                .find(|c| &c.checkout_id.0 == cid)
                                .and_then(|c| self.matched_github_repo_for(c))
                                .map(|r| r.identity.github_repo_id)
                        })
                        .collect();
                    repo_ids.sort_unstable();
                    repo_ids.dedup();
                    let name = std::mem::take(&mut self.group_name_input);
                    self.send(AppCommand::SaveGroup {
                        name,
                        checkout_ids,
                        repo_ids,
                    });
                }
                ui.label(
                    RichText::new(s::bulk_selection_label(self.selected_bulk_ids.len(), 0))
                        .small()
                        .color(t.muted),
                );
            });
            if self.saved_groups.is_empty() {
                ui.label(RichText::new(s::SETTINGS_NO_GROUPS).small().color(t.muted));
            } else {
                let mut delete_group_id: Option<String> = None;
                for group in &self.saved_groups {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&group.name).strong().color(t.ink));
                        ui.label(
                            RichText::new(format!(
                                "{} checkouts · {} repos",
                                group.checkout_ids.len(),
                                group.repo_ids.len()
                            ))
                            .small()
                            .color(t.muted),
                        );
                        if ui.button(s::BTN_DELETE_GROUP).clicked() {
                            delete_group_id = Some(group.group_id.clone());
                        }
                    });
                }
                if let Some(group_id) = delete_group_id {
                    self.send(AppCommand::DeleteGroup { group_id });
                }
            }

            // In-app alerts (opt-in; native tray/toast deferred pending crate vetting)
            ui.add_space(12.0);
            ui.label(
                RichText::new(s::SETTINGS_ALERTS_HEADING)
                    .strong()
                    .color(t.ink),
            );
            ui.label(
                RichText::new(s::SETTINGS_ALERTS_NOTE)
                    .small()
                    .color(t.muted),
            );
            let mut notif_dirty = false;
            if ui
                .checkbox(
                    &mut self.prefs.notifications.enabled,
                    s::SETTINGS_ALERTS_ENABLE,
                )
                .changed()
            {
                notif_dirty = true;
            }
            if ui
                .checkbox(
                    &mut self.prefs.notifications.hide_private_subjects,
                    s::SETTINGS_ALERTS_HIDE_PRIVATE,
                )
                .changed()
            {
                notif_dirty = true;
            }
            if ui
                .checkbox(
                    &mut self.prefs.notifications.notify_commits,
                    s::SETTINGS_ALERTS_COMMITS,
                )
                .changed()
            {
                notif_dirty = true;
            }
            if ui
                .checkbox(
                    &mut self.prefs.notifications.notify_tags,
                    s::SETTINGS_ALERTS_TAGS,
                )
                .changed()
            {
                notif_dirty = true;
            }
            if ui
                .checkbox(
                    &mut self.prefs.notifications.notify_rewrites,
                    s::SETTINGS_ALERTS_REWRITES,
                )
                .changed()
            {
                notif_dirty = true;
            }
            if notif_dirty {
                self.send(AppCommand::SetNotificationPreferences(
                    self.prefs.notifications.clone(),
                ));
            }

            // Appearance
            ui.add_space(12.0);
            ui.label(RichText::new(s::SETTINGS_APPEARANCE).strong().color(t.ink));
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(self.theme_mode == ThemeMode::Light, s::BTN_THEME_LIGHT)
                    .clicked()
                {
                    self.theme_mode = ThemeMode::Light;
                    apply_theme(ui.ctx(), self.theme_mode);
                    self.persist_prefs();
                }
                if ui
                    .selectable_label(self.theme_mode == ThemeMode::Dark, s::BTN_THEME_DARK)
                    .clicked()
                {
                    self.theme_mode = ThemeMode::Dark;
                    apply_theme(ui.ctx(), self.theme_mode);
                    self.persist_prefs();
                }
            });

            // Privacy & clear data
            ui.add_space(12.0);
            ui.label(RichText::new(s::SETTINGS_SECURITY).strong().color(t.ink));
            ui.label(RichText::new(s::SETTINGS_SECURITY_BODY).color(t.muted));
            ui.add_space(6.0);
            ui.label(
                RichText::new(s::SETTINGS_CLEAR_DATA_NOTE)
                    .small()
                    .color(t.muted),
            );
            ui.horizontal(|ui| {
                if self.confirm_clear_data {
                    if ui.button(s::BTN_CONFIRM_CLEAR).clicked() {
                        self.confirm_clear_data = false;
                        self.send(AppCommand::ClearLocalData);
                    }
                    if ui.button(s::BTN_CANCEL).clicked() {
                        self.confirm_clear_data = false;
                    }
                } else if ui.button(s::BTN_CLEAR_LOCAL_DATA).clicked() {
                    self.confirm_clear_data = true;
                }
            });

            ui.add_space(8.0);
            ui.label(
                RichText::new(s::SETTINGS_PUBLISHING_GATE)
                    .strong()
                    .color(t.ink),
            );
            ui.label(RichText::new(s::SETTINGS_PUBLISHING_GATE_BODY).color(t.warning));
        });
    }

    fn render_operations_screen(&mut self, ui: &mut egui::Ui, t: MossTokens) {
        ui.label(RichText::new(s::OPERATIONS_HEADING).strong().color(t.ink));
        ui.label(
            RichText::new(s::OPERATIONS_SUBTITLE_M3)
                .small()
                .color(t.muted),
        );
        ui.add_space(6.0);

        if let Some(err) = self.last_error.clone() {
            Frame::new()
                .fill(t.error_tint)
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(err).color(t.error_on_tint));
                        if ui.button(s::BTN_DISMISS).clicked() {
                            self.last_error = None;
                        }
                    });
                });
            ui.add_space(6.0);
        }

        let mut reconcile_id: Option<String> = None;
        let mut review_checkout_id: Option<String> = None;
        let mut open_url: Option<String> = None;
        let mut stop_batch_clicked = false;
        let mut review_failed_ids: Option<Vec<String>> = None;
        let now = Timestamp::now();

        ScrollArea::vertical().show(ui, |ui| {
            if !self.bulk_batches.is_empty() {
                ui.label(RichText::new(s::BULK_BATCHES_HEADING).strong().color(t.ink));
                ui.add_space(4.0);
                for batch in &self.bulk_batches {
                    let (st_label, st_color) = match &batch.status {
                        BulkBatchStatus::Previewed => (s::BULK_BATCH_PREVIEWED, t.muted),
                        BulkBatchStatus::Running => (s::BULK_BATCH_RUNNING, t.accent_text),
                        BulkBatchStatus::Paused { .. } => (s::BULK_BATCH_PAUSED, t.warning),
                        BulkBatchStatus::Stopped => (s::BULK_BATCH_STOPPED, t.warning),
                        BulkBatchStatus::Completed => (s::BULK_BATCH_COMPLETED, t.ok),
                    };
                    let sum = batch.summary();
                    let failed_ids: Vec<String> = batch
                        .items
                        .iter()
                        .filter(|item| item.status.is_retryable_failure())
                        .map(|item| item.checkout_id.clone())
                        .collect();
                    Frame::new()
                        .fill(t.surface)
                        .stroke(Stroke::new(1.0, t.divider))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(st_label).strong().color(st_color));
                                ui.label(
                                    RichText::new(&batch.batch_id)
                                        .monospace()
                                        .small()
                                        .color(t.muted),
                                );
                                ui.label(
                                    RichText::new(s::bulk_summary_label(
                                        sum.verified,
                                        sum.rejected,
                                        sum.skipped,
                                        sum.canceled,
                                        sum.unknown,
                                        sum.blocked,
                                    ))
                                    .small()
                                    .color(t.muted),
                                );
                                ui.label(
                                    RichText::new(format_age(now, batch.updated_at))
                                        .small()
                                        .color(t.muted),
                                );
                            });
                            if let BulkBatchStatus::Paused { reason } = &batch.status {
                                ui.label(RichText::new(reason).small().color(t.warning));
                            }
                            for item in &batch.items {
                                let (item_lbl, item_col, reason) = match &item.status {
                                    BulkItemStatus::Eligible => {
                                        (s::BULK_ITEM_ELIGIBLE, t.muted, None)
                                    }
                                    BulkItemStatus::Blocked { reasons } => {
                                        (s::BULK_ITEM_BLOCKED, t.error, Some(reasons.join("; ")))
                                    }
                                    BulkItemStatus::DuplicateDestination => (
                                        s::BULK_ITEM_DUPLICATE,
                                        t.error,
                                        Some(s::BULK_DUPLICATE_NOTE.to_owned()),
                                    ),
                                    BulkItemStatus::Verified { verified_oid } => (
                                        s::BULK_ITEM_VERIFIED,
                                        t.ok,
                                        Some(short_oid(Some(verified_oid)).to_owned()),
                                    ),
                                    BulkItemStatus::Rejected { sanitized_reason } => (
                                        s::BULK_ITEM_REJECTED,
                                        t.error,
                                        Some(sanitized_reason.clone()),
                                    ),
                                    BulkItemStatus::Skipped { reason } => {
                                        (s::BULK_ITEM_SKIPPED, t.warning, Some(reason.clone()))
                                    }
                                    BulkItemStatus::Canceled => {
                                        (s::BULK_ITEM_CANCELED, t.muted, None)
                                    }
                                    BulkItemStatus::OutcomeUnknown { reason } => {
                                        (s::BULK_ITEM_UNKNOWN, t.warning, Some(reason.clone()))
                                    }
                                };
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(item_lbl).small().strong().color(item_col),
                                    );
                                    ui.label(
                                        RichText::new(&item.repo_full_name).small().color(t.ink),
                                    );
                                    ui.label(
                                        RichText::new(&item.destination_ref)
                                            .monospace()
                                            .small()
                                            .color(t.muted),
                                    );
                                    if let Some(detail) = reason {
                                        ui.label(RichText::new(detail).small().color(t.muted));
                                    }
                                });
                            }
                            ui.horizontal_wrapped(|ui| {
                                if matches!(batch.status, BulkBatchStatus::Running)
                                    && ui.button(s::BTN_STOP_BATCH).clicked()
                                {
                                    stop_batch_clicked = true;
                                }
                                if !matches!(batch.status, BulkBatchStatus::Running)
                                    && !failed_ids.is_empty()
                                    && ui.button(s::BTN_REVIEW_FAILED_BATCH).clicked()
                                {
                                    review_failed_ids = Some(failed_ids.clone());
                                }
                            });
                        });
                    ui.add_space(4.0);
                }
                ui.add_space(10.0);
            }

            if self.operations.is_empty() {
                Frame::new()
                    .fill(t.surface)
                    .stroke(Stroke::new(1.0, t.divider))
                    .inner_margin(Margin::same(18))
                    .show(ui, |ui| {
                        ui.label(RichText::new(s::OPERATIONS_EMPTY).color(t.muted));
                    });
            } else {
                for op in &self.operations {
                    let (label, color) = match (&op.phase, &op.outcome) {
                        (OperationPhase::InFlightPersisted, _) => {
                            (s::OP_STATE_IN_FLIGHT, t.warning)
                        }
                        (_, Some(PushOutcome::Verified { .. })) => (s::OP_STATE_VERIFIED, t.ok),
                        (_, Some(PushOutcome::Rejected { .. })) => (s::OP_STATE_REJECTED, t.error),
                        (_, Some(PushOutcome::ChangedSinceReview { .. })) => {
                            (s::OP_STATE_CHANGED, t.warning)
                        }
                        (_, Some(PushOutcome::OutcomeUnknown { .. })) => {
                            (s::OP_STATE_IN_FLIGHT, t.warning)
                        }
                        (_, Some(PushOutcome::Canceled)) => (s::OP_STATE_CANCELED, t.muted),
                        _ => (s::OP_STATE_IN_FLIGHT, t.muted),
                    };
                    Frame::new()
                        .fill(t.surface)
                        .stroke(Stroke::new(1.0, t.divider))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(label).strong().color(color));
                                ui.label(
                                    RichText::new(&op.sanitized_destination)
                                        .monospace()
                                        .small()
                                        .color(t.ink),
                                );
                                ui.label(
                                    RichText::new(&op.destination_ref)
                                        .monospace()
                                        .small()
                                        .color(t.muted),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{} -> {}",
                                        short_oid(Some(&op.expected_old_oid)),
                                        short_oid(Some(&op.proposed_new_oid))
                                    ))
                                    .monospace()
                                    .small()
                                    .color(t.muted),
                                );
                                ui.label(
                                    RichText::new(format_age(now, op.updated_at))
                                        .small()
                                        .color(t.muted),
                                );
                            });
                            let detail = match &op.outcome {
                                Some(PushOutcome::Rejected { sanitized_reason }) => {
                                    Some(sanitized_reason.as_str())
                                }
                                Some(PushOutcome::ChangedSinceReview { reason }) => {
                                    Some(reason.as_str())
                                }
                                Some(PushOutcome::OutcomeUnknown { reason }) => {
                                    Some(reason.as_str())
                                }
                                Some(PushOutcome::Verified { .. }) => {
                                    Some(s::OP_STATE_FOUND_ON_REMOTE)
                                }
                                _ => None,
                            };
                            if let Some(text) = detail {
                                ui.label(RichText::new(text).small().color(t.muted));
                            }
                            ui.horizontal_wrapped(|ui| {
                                if op.phase == OperationPhase::InFlightPersisted
                                    && ui.button(s::BTN_CHECK_REMOTE).clicked()
                                {
                                    reconcile_id = Some(op.operation_id.clone());
                                }
                                if matches!(
                                    op.outcome,
                                    Some(PushOutcome::ChangedSinceReview { .. })
                                ) && ui.button(s::BTN_REVIEW_AGAIN).clicked()
                                {
                                    review_checkout_id = Some(op.checkout_id.0.clone());
                                }
                                let web_url =
                                    op.sanitized_destination.trim_end_matches(".git").to_owned();
                                if web_url.starts_with("https://github.com/")
                                    && ui.button(s::BTN_VIEW_ON_GITHUB).clicked()
                                {
                                    open_url = Some(web_url);
                                }
                            });
                        });
                    ui.add_space(4.0);
                }
            }

            ui.add_space(12.0);
            ui.label(
                RichText::new(s::OPERATIONS_DIAGNOSTIC_HEADING)
                    .strong()
                    .color(t.ink),
            );
            ui.label(
                RichText::new(s::OPERATIONS_DIAGNOSTIC_NOTE)
                    .small()
                    .color(t.muted),
            );
            let mut diag_text = self.build_sanitized_diagnostic();
            ui.add(
                egui::TextEdit::multiline(&mut diag_text)
                    .desired_rows(5)
                    .desired_width(f32::INFINITY)
                    .interactive(false),
            );
            ui.horizontal(|ui| {
                if ui.button(s::BTN_REFRESH_LOGS).clicked() {
                    self.send(AppCommand::LoadDiagnostics);
                }
                if ui.button(s::BTN_COPY_DIAGNOSTIC).clicked() {
                    ui.ctx().copy_text(diag_text);
                    self.status_note = "Sanitized diagnostic copied".to_owned();
                }
            });
            if self.diagnostic_log_lines.is_empty() {
                ui.label(
                    RichText::new(s::OPERATIONS_LOGS_EMPTY)
                        .small()
                        .color(t.muted),
                );
            }
        });

        if let Some(operation_id) = reconcile_id {
            self.send(AppCommand::ReconcileOperation { operation_id });
        }
        if let Some(checkout_id) = review_checkout_id {
            self.send(AppCommand::PreparePush { checkout_id });
        }
        if let Some(url) = open_url {
            self.open_validated_github_url(ui.ctx(), &url);
        }
        if stop_batch_clicked {
            self.send(AppCommand::StopBulkPush);
        }
        if let Some(checkout_ids) = review_failed_ids {
            self.send(AppCommand::PrepareBulkPush { checkout_ids });
        }
    }

    fn build_sanitized_diagnostic(&self) -> String {
        let mut lines = vec![format!(
            "RepoPilot {} | checkouts={} repos={} connections={} operations={} offline={} paused={}",
            env!("CARGO_PKG_VERSION"),
            self.checkouts.len(),
            self.github_repos.len(),
            self.connections.len(),
            self.operations.len(),
            self.offline,
            self.background_paused
        )];
        for op in self.operations.iter().take(20) {
            lines.push(format!(
                "op={} dest={} ref={} {}->{} phase={:?} outcome={:?}",
                op.operation_id,
                op.sanitized_destination,
                op.destination_ref,
                short_oid(Some(&op.expected_old_oid)),
                short_oid(Some(&op.proposed_new_oid)),
                op.phase,
                op.outcome
            ));
        }
        if !self.diagnostic_log_lines.is_empty() {
            lines.push("--- recent sanitized logs ---".to_owned());
            for entry in self.diagnostic_log_lines.iter().take(50) {
                lines.push(entry.clone());
            }
        }
        lines.join("\n")
    }

    fn render_push_review_modal(&mut self, ctx: &Context, t: MossTokens) {
        let Some(preview) = self.active_push_preview.clone() else {
            return;
        };
        let mut cancel_clicked = false;
        let mut confirm_clicked = false;
        let mut load_diff_path: Option<String> = None;
        let preview_id = preview.plan.preview_id.clone();
        let is_submitting = self.push_in_flight_preview_id.as_deref() == Some(preview_id.as_str());
        let branch_name = preview
            .plan
            .destination_ref
            .strip_prefix("refs/heads/")
            .unwrap_or(&preview.plan.destination_ref);
        let confirm_label = s::push_confirm_label(
            preview.plan.outgoing_commit_count,
            &preview.repo_full_name,
            branch_name,
        );

        Window::new(s::PUSH_REVIEW_TITLE)
            .collapsible(false)
            .resizable(true)
            .default_width(680.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                Frame::window(&ctx.global_style())
                    .fill(t.surface)
                    .stroke(Stroke::new(1.0, t.control_border))
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} ({})",
                        preview.repo_full_name, preview.plan.account_login
                    ))
                    .strong()
                    .color(t.ink),
                );
                ui.label(
                    RichText::new(format!("Destination: {}", preview.plan.destination_url))
                        .monospace()
                        .small()
                        .color(t.muted),
                );
                ui.label(
                    RichText::new(format!(
                        "{} ({}) -> {} (expected {})",
                        preview.plan.source_ref,
                        short_oid(Some(&preview.plan.proposed_commit_oid)),
                        preview.plan.destination_ref,
                        short_oid(Some(&preview.plan.expected_old_remote_oid)),
                    ))
                    .monospace()
                    .small()
                    .color(t.muted),
                );
                ui.label(
                    RichText::new(s::PUSH_SINGLE_BRANCH_NOTE)
                        .small()
                        .color(t.muted),
                );
                for note in &preview.preflight_notes {
                    ui.label(RichText::new(note).small().color(t.warning));
                }
                if preview.plan.excluded_dirty_files > 0 {
                    Frame::new()
                        .fill(t.warning_tint)
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} ({} excluded)",
                                    s::PUSH_UNCOMMITTED_WARNING,
                                    preview.plan.excluded_dirty_files
                                ))
                                .small()
                                .color(t.warning_on_tint),
                            );
                        });
                }

                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!(
                        "{} ({})",
                        s::PUSH_COMMITS_HEADING,
                        preview.outgoing_commits.len()
                    ))
                    .strong()
                    .color(t.ink),
                );
                let total_pages = preview
                    .outgoing_commits
                    .len()
                    .div_ceil(PUSH_COMMITS_PER_PAGE)
                    .max(1);
                if self.push_commit_page >= total_pages {
                    self.push_commit_page = total_pages - 1;
                }
                let start = self.push_commit_page * PUSH_COMMITS_PER_PAGE;
                let end = (start + PUSH_COMMITS_PER_PAGE).min(preview.outgoing_commits.len());
                for commit in &preview.outgoing_commits[start..end] {
                    ui.label(
                        RichText::new(format!(
                            "{}  {} ({})",
                            commit.short_oid, commit.subject, commit.author
                        ))
                        .monospace()
                        .small()
                        .color(t.ink),
                    );
                }
                if total_pages > 1 {
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                self.push_commit_page > 0,
                                egui::Button::new(s::BTN_PREV_PAGE),
                            )
                            .clicked()
                        {
                            self.push_commit_page = self.push_commit_page.saturating_sub(1);
                        }
                        ui.label(
                            RichText::new(format!(
                                "Page {} / {total_pages}",
                                self.push_commit_page + 1
                            ))
                            .small()
                            .color(t.muted),
                        );
                        if ui
                            .add_enabled(
                                self.push_commit_page + 1 < total_pages,
                                egui::Button::new(s::BTN_NEXT_PAGE),
                            )
                            .clicked()
                        {
                            self.push_commit_page += 1;
                        }
                    });
                }

                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!(
                        "{} ({})",
                        s::PUSH_FILES_HEADING,
                        preview.changed_files.len()
                    ))
                    .strong()
                    .color(t.ink),
                );
                ScrollArea::vertical()
                    .id_salt("rp_push_files_scroll")
                    .max_height(110.0)
                    .show(ui, |ui| {
                        for file in &preview.changed_files {
                            ui.horizontal(|ui| {
                                let marker = if file.is_binary {
                                    "binary"
                                } else {
                                    file.status.as_str()
                                };
                                ui.label(
                                    RichText::new(format!(
                                        "{marker}  {} (+{}/-{})",
                                        file.path, file.additions, file.deletions
                                    ))
                                    .monospace()
                                    .small()
                                    .color(t.muted),
                                );
                                if ui.button(s::BTN_VIEW_DIFF).clicked() {
                                    load_diff_path = Some(file.path.clone());
                                }
                            });
                        }
                    });

                if let Some((pid, diff)) = &self.loaded_push_diff
                    && pid == &preview_id
                {
                    ui.add_space(6.0);
                    ui.label(RichText::new(&diff.path).strong().small().color(t.ink));
                    if diff.is_binary {
                        ui.label(RichText::new(s::PUSH_DIFF_BINARY).small().color(t.muted));
                    } else {
                        if diff.truncated {
                            ui.label(
                                RichText::new(s::PUSH_DIFF_TRUNCATED)
                                    .small()
                                    .color(t.warning),
                            );
                        }
                        let mut diff_text = diff.text.clone();
                        ScrollArea::vertical()
                            .id_salt("rp_push_diff_scroll")
                            .max_height(130.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(&mut diff_text)
                                        .font(egui::TextStyle::Monospace)
                                        .desired_width(f32::INFINITY)
                                        .interactive(false),
                                );
                            });
                    }
                }

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let cancel_resp = ui.button(s::BTN_CANCEL);
                    if self.push_preview_just_opened {
                        // Cancel receives default focus on open (PUSH-04).
                        cancel_resp.request_focus();
                        self.push_preview_just_opened = false;
                    }
                    if cancel_resp.clicked() {
                        cancel_clicked = true;
                    }
                    let confirm_btn = egui::Button::new(
                        RichText::new(&confirm_label).color(t.accent_fg).strong(),
                    )
                    .fill(t.accent);
                    if ui.add_enabled(!is_submitting, confirm_btn).clicked() {
                        confirm_clicked = true;
                    }
                });
            });

        if let Some(path) = load_diff_path {
            self.send(AppCommand::LoadPushFileDiff {
                preview_id: preview_id.clone(),
                path,
            });
        }
        if cancel_clicked {
            self.active_push_preview = None;
            self.loaded_push_diff = None;
            self.push_in_flight_preview_id = None;
            self.send(AppCommand::CancelPush { preview_id });
        } else if confirm_clicked {
            self.push_in_flight_preview_id = Some(preview_id.clone());
            self.send(AppCommand::ConfirmPush { preview_id });
        }
    }

    fn render_push_blocked_modal(&mut self, ctx: &Context, t: MossTokens) {
        let Some(dialog) = self.push_blocked_dialog.clone() else {
            return;
        };
        let mut close = false;
        let mut open_folder = false;
        let mut open_url: Option<String> = None;

        Window::new(s::PUSH_BLOCKED_TITLE)
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                Frame::window(&ctx.global_style())
                    .fill(t.surface)
                    .stroke(Stroke::new(1.0, t.control_border))
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                for reason in &dialog.reasons {
                    ui.label(RichText::new(format!("- {reason}")).color(t.error));
                }
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(s::BTN_OPEN_FOLDER).clicked() {
                        open_folder = true;
                    }
                    if let Some(url) = &dialog.github_url
                        && url.starts_with("https://github.com/")
                        && ui.button(s::BTN_VIEW_ON_GITHUB).clicked()
                    {
                        open_url = Some(url.clone());
                    }
                    if ui.button(s::BTN_DISMISS).clicked() {
                        close = true;
                    }
                });
            });

        if open_folder {
            self.open_folder_in_explorer(&dialog.folder_path);
        }
        if let Some(url) = open_url {
            self.open_validated_github_url(ctx, &url);
        }
        if close {
            self.push_blocked_dialog = None;
        }
    }

    fn open_validated_github_url(&mut self, ctx: &Context, raw: &str) {
        if raw.starts_with("https://github.com/")
            && !raw.contains('@')
            && !raw.chars().any(char::is_whitespace)
        {
            ctx.open_url(egui::OpenUrl::new_tab(raw));
        } else {
            self.last_error = Some("Refusing to open untrusted external URL.".to_owned());
        }
    }

    fn render_bulk_review_modal(&mut self, ctx: &Context, t: MossTokens) {
        let Some(batch) = self.active_bulk_preview.clone() else {
            return;
        };
        let mut cancel_clicked = false;
        let mut confirm_clicked = false;
        let eligible_count = batch.eligible_count();
        let can_confirm = batch.can_confirm() && !self.bulk_submitting;
        let confirm_label = s::bulk_confirm_label(eligible_count);

        Window::new(s::BULK_REVIEW_TITLE)
            .collapsible(false)
            .resizable(true)
            .default_width(700.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                Frame::window(&ctx.global_style())
                    .fill(t.surface)
                    .stroke(Stroke::new(1.0, t.control_border))
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(s::BULK_NO_ROLLBACK_NOTE)
                        .small()
                        .color(t.warning),
                );
                ui.add_space(8.0);

                ui.label(
                    RichText::new(format!("{} ({eligible_count})", s::BULK_ELIGIBLE_HEADING))
                        .strong()
                        .color(t.ok),
                );
                ScrollArea::vertical()
                    .id_salt("rp_bulk_eligible_scroll")
                    .max_height(150.0)
                    .show(ui, |ui| {
                        for item in batch.items.iter().filter(|i| i.status.is_eligible()) {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(&item.repo_full_name).strong().color(t.ink));
                                ui.label(
                                    RichText::new(&item.destination_url)
                                        .monospace()
                                        .small()
                                        .color(t.muted),
                                );
                                ui.label(
                                    RichText::new(&item.destination_ref)
                                        .monospace()
                                        .small()
                                        .color(t.muted),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{} commit(s)",
                                        item.outgoing_commit_count
                                    ))
                                    .small()
                                    .color(t.accent_text),
                                );
                            });
                        }
                    });

                let blocked_items: Vec<_> = batch
                    .items
                    .iter()
                    .filter(|i| !i.status.is_eligible())
                    .collect();
                if !blocked_items.is_empty() {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!(
                            "{} ({})",
                            s::BULK_BLOCKED_HEADING,
                            blocked_items.len()
                        ))
                        .strong()
                        .color(t.error),
                    );
                    ScrollArea::vertical()
                        .id_salt("rp_bulk_blocked_scroll")
                        .max_height(140.0)
                        .show(ui, |ui| {
                            for item in blocked_items {
                                let detail = match &item.status {
                                    BulkItemStatus::DuplicateDestination => {
                                        s::BULK_DUPLICATE_NOTE.to_owned()
                                    }
                                    BulkItemStatus::Blocked { reasons } => reasons.join("; "),
                                    _ => String::new(),
                                };
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(&item.repo_full_name).strong().color(t.ink),
                                    );
                                    ui.label(RichText::new(detail).small().color(t.error));
                                });
                            }
                        });
                }

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let cancel_resp = ui.button(s::BTN_CANCEL);
                    if self.bulk_preview_just_opened {
                        cancel_resp.request_focus();
                        self.bulk_preview_just_opened = false;
                    }
                    if cancel_resp.clicked() {
                        cancel_clicked = true;
                    }
                    let confirm_btn = egui::Button::new(
                        RichText::new(&confirm_label)
                            .color(if can_confirm {
                                t.accent_fg
                            } else {
                                t.disabled_fg
                            })
                            .strong(),
                    )
                    .fill(if can_confirm { t.accent } else { t.disabled_bg });
                    if ui.add_enabled(can_confirm, confirm_btn).clicked() {
                        confirm_clicked = true;
                    }
                });
            });

        if cancel_clicked {
            self.active_bulk_preview = None;
            self.bulk_submitting = false;
            self.send(AppCommand::CancelBulkPush {
                batch_id: batch.batch_id,
            });
        } else if confirm_clicked {
            self.bulk_submitting = true;
            self.send(AppCommand::ConfirmBulkPush {
                batch_id: batch.batch_id,
            });
        }
    }

    fn render_relocate_modal(&mut self, ctx: &Context, t: MossTokens) {
        let Some(old_id) = self.relocate_target_id.clone() else {
            return;
        };
        Window::new(s::BTN_RELOCATE)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                Frame::window(&ctx.global_style())
                    .fill(t.surface)
                    .stroke(Stroke::new(1.0, t.control_border))
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                let edit = egui::TextEdit::singleline(&mut self.relocate_input)
                    .hint_text(s::RELOCATE_PLACEHOLDER)
                    .desired_width(340.0);
                let resp = ui.add(edit);
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, s::RELOCATE_A11Y)
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(s::BTN_CANCEL).clicked() {
                        self.relocate_target_id = None;
                        self.relocate_input.clear();
                    }
                    if ui.button(s::BTN_APPLY_RELOCATE).clicked() {
                        self.send(AppCommand::RelocateCheckout {
                            old_id,
                            new_path: self.relocate_input.trim().to_owned(),
                        });
                    }
                });
            });
    }

    fn open_folder_in_explorer(&mut self, path: &str) {
        let candidate = Path::new(path);
        if !candidate.is_dir() {
            self.last_error = Some(format!("Folder does not exist: {path}"));
            return;
        }
        #[cfg(windows)]
        {
            if let Err(err) = std::process::Command::new("explorer.exe")
                .arg(candidate)
                .spawn()
            {
                self.last_error = Some(format!("Unable to open folder: {err}"));
            }
        }
        #[cfg(not(windows))]
        {
            self.status_note = format!("Open folder is implemented for Windows: {path}");
        }
    }
}

impl eframe::App for RepoPilotApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_events(&ctx);
        self.handle_shortcuts(&ctx);
        let t = MossTokens::for_mode(self.theme_mode);
        self.render_top_chrome(ui, t);
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(t.canvas)
                    .inner_margin(Margin::symmetric(14, 10)),
            )
            .show(ui, |ui| match self.screen {
                Screen::Dashboard => self.render_dashboard(ui, t),
                Screen::Activity => self.render_activity_screen(ui, t),
                Screen::Operations => self.render_operations_screen(ui, t),
                Screen::Settings => self.render_settings_screen(ui, t),
            });
        self.render_push_review_modal(&ctx, t);
        self.render_bulk_review_modal(&ctx, t);
        self.render_push_blocked_modal(&ctx, t);
        self.render_relocate_modal(&ctx, t);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.send(AppCommand::Shutdown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detached_app_starts_empty_with_no_fake_rows() {
        let app = RepoPilotApp::detached();
        assert!(app.checkouts.is_empty());
        assert!(app.github_repos.is_empty());
        assert!(app.connections.is_empty());
        assert!(app.activity_events.is_empty());
        assert_eq!(app.screen, Screen::Dashboard);
        assert_eq!(app.dock_tab, DockTab::Detail);
    }
}
