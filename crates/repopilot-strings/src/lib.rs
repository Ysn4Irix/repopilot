//! Centralized user-facing text catalog. Keep all UI strings here without em dashes.

pub const APP_NAME: &str = "RepoPilot";
pub const WINDOW_TITLE: &str = "RepoPilot";
pub const M2_BANNER: &str =
    "Safe publishing (M3) · Single tracked HTTPS branch · Live GitHub sandbox test pending";
pub const PLATFORM_LABEL: &str = "Windows 11 x64";

pub const NAV_DASHBOARD: &str = "Dashboard";
pub const NAV_ACTIVITY: &str = "Activity";
pub const NAV_OPERATIONS: &str = "Operations";
pub const NAV_SETTINGS: &str = "Settings";

pub const FILTER_FAVORITE: &str = "Favorite";
pub const FILTER_AHEAD: &str = "Ahead";
pub const FILTER_DIVERGED: &str = "Diverged";
pub const FILTER_MODIFIED: &str = "Modified";
pub const FILTER_STALE: &str = "Stale";
pub const FILTER_ATTENTION: &str = "Attention";
pub const FILTER_SHOW_HIDDEN: &str = "Show hidden";
pub const SEARCH_PLACEHOLDER: &str = "Search repo, path, branch (Ctrl+K)";
pub const SEARCH_A11Y_LABEL: &str = "Search repositories, paths, and branches";
pub const BTN_REFRESH: &str = "Refresh (F5)";
pub const BTN_REFRESH_GITHUB: &str = "Refresh GitHub";
pub const BTN_SCAN_FOLDERS: &str = "Scan folders";
pub const BTN_CANCEL_SCAN: &str = "Cancel scan";
pub const BTN_REMOVE: &str = "Remove";
pub const BTN_THEME_LIGHT: &str = "Light";
pub const BTN_THEME_DARK: &str = "Dark";
pub const BTN_CLEAR_FILTERS: &str = "Clear filters";
pub const BTN_OPEN_FOLDER: &str = "Open folder";
pub const BTN_FAVORITE: &str = "Favorite";
pub const BTN_UNFAVORITE: &str = "Unfavorite";
pub const BTN_HIDE: &str = "Hide";
pub const BTN_UNHIDE: &str = "Unhide";
pub const BTN_FORGET: &str = "Forget";
pub const BTN_RELOCATE: &str = "Relocate";
pub const BTN_APPLY_RELOCATE: &str = "Update path";
pub const BTN_CANCEL: &str = "Cancel";
pub const BTN_SAVE_EXCLUSIONS: &str = "Save exclusions";
pub const BTN_ADD_AND_SCAN: &str = "Add & scan";
pub const BTN_CONNECT_GITHUB: &str = "Connect GitHub";
pub const BTN_DISCONNECT: &str = "Disconnect";
pub const BTN_LINK_REPO: &str = "Link repo";
pub const BTN_UNLINK_REPO: &str = "Unlink";
pub const BTN_MARK_READ: &str = "Mark read";
pub const BTN_MARK_ALL_READ: &str = "Mark all read";
pub const BTN_CLEAR_LOCAL_DATA: &str = "Clear local data";
pub const BTN_CONFIRM_CLEAR: &str = "Confirm clear cached data";
pub const BTN_DISMISS: &str = "Dismiss";
pub const BTN_STOP_MONITORING: &str = "Stop monitoring";
pub const BTN_MONITOR: &str = "Monitor";
pub const BTN_REFRESH_REPO: &str = "Refresh";
pub const LABEL_LINKED_REPO: &str = "Linked GitHub repo";
pub const LABEL_UNLINKED: &str = "Unlinked";
pub const LABEL_RATE_LIMIT: &str = "API rate limit";
pub const LABEL_NOT_CHECKED: &str = "Not checked";
pub const LABEL_NO_COMMITS: &str = "No commits observed";
pub const LABEL_MONITORED: &str = "Monitored";
pub const LABEL_PAUSED: &str = "Paused";
pub const LABEL_PRIVATE: &str = "Private";
pub const LABEL_PUBLIC: &str = "Public";
pub const LABEL_ARCHIVED: &str = "Archived";
pub const LABEL_FORK: &str = "Fork";
pub const LABEL_SESSION_ONLY: &str = "Session-only memory";
pub const LABEL_OS_KEYRING: &str = "Windows Credential Manager";
pub const LABEL_CHECKOUT_WORKING: &str = "Working tree";
pub const LABEL_CHECKOUT_WORKTREE: &str = "Linked worktree";
pub const LABEL_CHECKOUT_BARE: &str = "Bare repository";
pub const LABEL_CHECKOUT_SUBMODULE: &str = "Uninitialized submodule";
pub const ACTIVITY_SEARCH_PLACEHOLDER: &str = "Filter by repository or ref";
pub const ACTIVITY_SEARCH_A11Y: &str = "Filter activity observations by repository or ref";
pub const EVENT_COMMIT_OBSERVED: &str = "Commit";
pub const EVENT_HISTORY_REWRITTEN: &str = "Rewrite";
pub const EVENT_TAG_ADDED: &str = "Tag added";
pub const EVENT_TAG_MOVED: &str = "Tag moved";
pub const EVENT_TAG_REMOVED: &str = "Tag removed";
pub const EVENT_READ: &str = "Read";
pub const EVENT_UNREAD: &str = "Unread";
pub const SETTINGS_RATE_LIMIT_UNKNOWN: &str =
    "API rate limit: unavailable until next GitHub response";
pub const SETTINGS_OTHER_REPOS_HEADING: &str = "Discovered GitHub repositories";
pub const SETTINGS_NO_REPOS: &str = "Connect a GitHub account to discover repositories.";

pub const COL_REPOSITORY: &str = "Repository";
pub const COL_BRANCH: &str = "Branch";
pub const COL_WORKING_TREE: &str = "Working tree";
pub const COL_REMOTE_COMPARE: &str = "Sync status";
pub const COL_LATEST_COMMIT: &str = "Latest commit";
pub const COL_RECENT_TAG: &str = "Recent tag";
pub const COL_CHECKED: &str = "Checked";
pub const COL_ACTION: &str = "Action";

pub const DOCK_TAB_DETAIL: &str = "Selected detail";
pub const DOCK_TAB_CHANGES: &str = "Changes";
pub const DOCK_TAB_ACTIVITY: &str = "Activity";
pub const DOCK_TAB_OPERATIONS: &str = "Operations";
pub const DOCK_COLLAPSE: &str = "Hide dock";
pub const DOCK_EXPAND: &str = "Show dock";
pub const DOCK_NO_SELECTION: &str = "Select a row to inspect its details.";
pub const DOCK_CHANGES_EMPTY: &str = "Working tree is clean.";
pub const DOCK_CHANGES_LOADING: &str = "Reading changed files...";
pub const DOCK_CHANGES_UNSUPPORTED: &str = "Changed-file listing is unavailable for this item.";

pub const STATE_EMPTY_TITLE: &str = "No repositories or checkouts yet";
pub const STATE_EMPTY_BODY: &str = "Add a local folder root to inspect checkouts offline, or connect a GitHub fine-grained token in Settings to monitor commits and tags.";
pub const STATE_SCANNING_TITLE: &str = "Scanning selected folders";
pub const STATE_NO_MATCH_TITLE: &str = "No matching rows";
pub const STATE_NO_MATCH_BODY: &str =
    "Adjust your search query or clear active filters to view all rows.";
pub const STATE_MISSING_NOTE: &str = "Folder not found. Relocate it to a new path or forget it from RepoPilot (files on disk are untouched).";
pub const STATE_NO_NEW_TAGS: &str = "No new tags";
pub const STATE_TAG_SCAN_INCOMPLETE: &str = "Tag scan incomplete";
pub const STATE_UPSTREAM_MISSING: &str = "Upstream missing";
pub const STATE_REMOTE_ONLY: &str = "Remote only";
pub const STATE_OFFLINE: &str = "Offline";
pub const STATE_PARTIAL_DATA: &str = "Partial data";
pub const STATE_ACCESS_LOST: &str = "Access lost";

pub const SCAN_ROOT_LABEL: &str = "Folder root path";
pub const SCAN_ROOT_HINT: &str = "Example: C:\\dev";
pub const EXCLUSIONS_LABEL: &str = "Excluded directory names (comma-separated)";
pub const SCAN_ERRORS_HEADING: &str = "Paths skipped with errors";
pub const SCAN_ROOTS_HEADING: &str = "Monitored folder roots";
pub const SCAN_NO_ROOTS: &str = "No folder roots configured yet.";

pub const ACTIVITY_SUBTITLE: &str = "Snapshot-based observations. A tag created and removed between checks can go unseen. Marking read never changes baselines.";
pub const ACTIVITY_EMPTY: &str = "No new observations recorded yet. First successful checks establish a baseline without marking old history as new.";
pub const ACTIVITY_FILTER_UNREAD: &str = "Unread only";
pub const ACTIVITY_FILTER_ALL: &str = "All kinds";
pub const ACTIVITY_FILTER_COMMITS: &str = "Commits";
pub const ACTIVITY_FILTER_TAGS: &str = "Tags";
pub const ACTIVITY_FILTER_REWRITES: &str = "Rewrites";

pub const OPERATIONS_SUBTITLE: &str = "Push preview, confirmation, and recovery logs arrive in M3 (publishing gate remains disabled).";
pub const SETTINGS_SUBTITLE: &str =
    "GitHub connections, folder roots, monitoring controls, appearance, and privacy.";
pub const SETTINGS_CONNECTIONS_HEADING: &str = "GitHub connections (fine-grained PAT)";
pub const SETTINGS_CONNECTIONS_SCOPE: &str = "Request metadata and contents read access for monitoring. Pushing (M3) requires contents write access. RepoPilot never requests organization administration privileges.";
pub const SETTINGS_OWNER_LABEL: &str = "Owner scope (optional filter, e.g. acme)";
pub const SETTINGS_TOKEN_LABEL: &str = "Fine-grained personal access token";
pub const SETTINGS_TOKEN_HINT: &str = "github_pat_...";
pub const SETTINGS_SESSION_FALLBACK: &str =
    "Allow session-only memory fallback if Windows Credential Manager is locked";
pub const SETTINGS_DISCONNECT_NOTE: &str = "Disconnecting removes the local credential and purges private cached metadata unique to that connection. It does not revoke the token on GitHub.";
pub const SETTINGS_NO_CONNECTIONS: &str = "No GitHub connections configured yet.";
pub const SETTINGS_MONITORING_HEADING: &str = "Monitoring controls";
pub const SETTINGS_OFFLINE_TOGGLE: &str = "Offline mode (suspend network requests)";
pub const SETTINGS_PAUSE_TOGGLE: &str = "Pause background polling (manual refresh stays enabled)";
pub const SETTINGS_APPEARANCE: &str = "Appearance";
pub const SETTINGS_SECURITY: &str = "Credentials and privacy";
pub const SETTINGS_SECURITY_BODY: &str = "Tokens live only in Windows Credential Manager via keyring (or optional session-only memory). Cached private repo names and commit subjects in redb are unencrypted and scoped to your OS account. Telemetry is off by default.";
pub const SETTINGS_CLEAR_DATA_NOTE: &str = "Clears cached inventory, observations, preferences, and stored credentials. Local checkout files and Git config are never touched.";
pub const SETTINGS_PUBLISHING_GATE: &str = "Publishing transport gate";
pub const SETTINGS_PUBLISHING_GATE_BODY: &str = "Every HTTPS push runs a reqwest Policy::none() redirect preflight (rejecting all 3xx including same-host redirects) and libgit2 push_negotiation OID verification. Live GitHub sandbox push and WinHTTP bad-certificate tests remain pending external verification.";
pub const SETTINGS_ALLOW_PUSH_CHECKBOX: &str =
    "Allow publishing with this token (requires Contents write access)";
pub const SETTINGS_CONN_PUSH_ENABLED: &str = "Publishing enabled";
pub const SETTINGS_CONN_READ_ONLY: &str = "Read-only";

pub const BTN_REVIEW_PUSH: &str = "Review push";
pub const BTN_VIEW_ON_GITHUB: &str = "View on GitHub";
pub const BTN_CHECK_REMOTE: &str = "Check remote";
pub const BTN_REVIEW_AGAIN: &str = "Review again";
pub const BTN_PREV_PAGE: &str = "Previous";
pub const BTN_NEXT_PAGE: &str = "Next";
pub const BTN_VIEW_DIFF: &str = "View diff";
pub const BTN_COPY_DIAGNOSTIC: &str = "Copy sanitized diagnostic";
pub const BTN_REFRESH_LOGS: &str = "Load recent logs";
pub const OPERATIONS_LOGS_EMPTY: &str = "No diagnostic log entries loaded yet.";

pub const BTN_SELECT_VISIBLE: &str = "Select visible";
pub const BTN_CLEAR_SELECTION: &str = "Clear selection";
pub const BTN_REVIEW_BULK_PUSH: &str = "Review bulk push";
pub const BTN_STOP_BATCH: &str = "Stop remaining";
pub const BTN_REVIEW_FAILED_BATCH: &str = "Review failed selection";
pub const BTN_SAVE_GROUP: &str = "Save group";
pub const BTN_DELETE_GROUP: &str = "Delete group";
pub const BTN_DISMISS_ALERTS: &str = "Dismiss alerts";
pub const BTN_ALL_GROUPS: &str = "All groups";
pub const BULK_REVIEW_TITLE: &str = "Review bulk push batch";
pub const BULK_ELIGIBLE_HEADING: &str = "Eligible (approved for sequential push)";
pub const BULK_BLOCKED_HEADING: &str = "Blocked or duplicate (will not be sent)";
pub const BULK_DUPLICATE_NOTE: &str = "Duplicate destination detected. Neither item will be sent.";
pub const BULK_NO_ROLLBACK_NOTE: &str = "Executes one push at a time. Already-published repositories stay pushed if you stop or a later item fails.";
pub const BULK_BATCHES_HEADING: &str = "Bulk push batches";
pub const BULK_COL_SELECT: &str = "Sel";
pub const BULK_BATCH_PREVIEWED: &str = "Previewed";
pub const BULK_BATCH_RUNNING: &str = "Running";
pub const BULK_BATCH_PAUSED: &str = "Paused";
pub const BULK_BATCH_STOPPED: &str = "Stopped";
pub const BULK_BATCH_COMPLETED: &str = "Completed";
pub const BULK_ITEM_ELIGIBLE: &str = "Eligible";
pub const BULK_ITEM_BLOCKED: &str = "Blocked";
pub const BULK_ITEM_DUPLICATE: &str = "Duplicate destination";
pub const BULK_ITEM_VERIFIED: &str = "Verified";
pub const BULK_ITEM_REJECTED: &str = "Rejected";
pub const BULK_ITEM_SKIPPED: &str = "Skipped";
pub const BULK_ITEM_CANCELED: &str = "Canceled";
pub const BULK_ITEM_UNKNOWN: &str = "Outcome unknown";
pub const SETTINGS_GROUPS_HEADING: &str = "Saved groups";
pub const SETTINGS_GROUP_NAME_LABEL: &str = "Group name";
pub const SETTINGS_GROUP_HINT: &str = "Example: Core APIs";
pub const SETTINGS_NO_GROUPS: &str =
    "No saved groups yet. Select checkouts on Dashboard and save them as a group.";
pub const SETTINGS_ALERTS_HEADING: &str = "In-app alerts (opt-in)";
pub const SETTINGS_ALERTS_ENABLE: &str = "Enable coalesced in-app activity alerts";
pub const SETTINGS_ALERTS_HIDE_PRIVATE: &str = "Hide private repository commit details in alerts";
pub const SETTINGS_ALERTS_COMMITS: &str = "Alert on observed commits";
pub const SETTINGS_ALERTS_TAGS: &str = "Alert on tag additions, moves, and removals";
pub const SETTINGS_ALERTS_REWRITES: &str = "Alert on history rewrites";
pub const SETTINGS_ALERTS_NOTE: &str = "Native Windows tray and toast bindings are deferred until a tray/toast crate is vetted. Alerts stay inside RepoPilot and coalesce bursts.";

pub fn bulk_selection_label(total: usize, hidden: usize) -> String {
    if hidden > 0 {
        format!("{total} selected ({hidden} hidden by filters)")
    } else {
        format!("{total} selected")
    }
}

pub fn bulk_confirm_label(eligible: usize) -> String {
    let noun = if eligible == 1 { "repo" } else { "repos" };
    format!("Push {eligible} approved {noun} sequentially")
}

pub fn bulk_summary_label(
    verified: usize,
    rejected: usize,
    skipped: usize,
    canceled: usize,
    unknown: usize,
    blocked: usize,
) -> String {
    format!(
        "{verified} verified · {rejected} rejected · {skipped} skipped · {canceled} canceled · {unknown} unknown · {blocked} blocked"
    )
}

pub const PUSH_REVIEW_TITLE: &str = "Review push plan";
pub const PUSH_BLOCKED_TITLE: &str = "Push blocked";
pub const PUSH_UNCOMMITTED_WARNING: &str =
    "Uncommitted local changes stay on disk and are not included in this push.";
pub const PUSH_DIFF_BINARY: &str = "Binary file diff is omitted.";
pub const PUSH_DIFF_TRUNCATED: &str = "Diff preview truncated at 64 KiB or 400 lines.";
pub const PUSH_COMMITS_HEADING: &str = "Outgoing commits";
pub const PUSH_FILES_HEADING: &str = "Changed files";
pub const PUSH_SINGLE_BRANCH_NOTE: &str = "Submits exactly one non-forced branch update. Never sends wildcard refspecs, tags, or mirror operations.";

pub const OPERATIONS_HEADING: &str = "Push operations and recovery";
pub const OPERATIONS_SUBTITLE_M3: &str = "In-flight intent persists before transmission. Uncertain operations never retry automatically.";
pub const OPERATIONS_EMPTY: &str = "No push operations recorded yet.";
pub const OPERATIONS_DIAGNOSTIC_HEADING: &str = "Sanitized diagnostic preview";
pub const OPERATIONS_DIAGNOSTIC_NOTE: &str = "Tokens, authorization headers, and embedded URL credentials are redacted. Review before copying or sharing.";
pub const OP_STATE_IN_FLIGHT: &str = "Outcome unknown (check remote)";
pub const OP_STATE_VERIFIED: &str = "Verified on remote";
pub const OP_STATE_REJECTED: &str = "Rejected by server";
pub const OP_STATE_CHANGED: &str = "Changed since review";
pub const OP_STATE_CANCELED: &str = "Canceled";
pub const OP_STATE_FOUND_ON_REMOTE: &str = "Commit found on remote (author not inferred)";

pub fn push_confirm_label(count: usize, repo_full_name: &str, branch: &str) -> String {
    let noun = if count == 1 { "commit" } else { "commits" };
    format!("Push {count} {noun} to {repo_full_name} -> {branch}")
}

pub const RELOCATE_PLACEHOLDER: &str = "New checkout folder path";
pub const RELOCATE_A11Y: &str = "New folder path for missing checkout";

pub const SYNC_DISCLAIMER: &str = "Branch comparison uses local tracking refs updated by explicit Option A HTTPS comparison fetches when linked and online.";

pub fn activity_nav_label(unread: usize) -> String {
    if unread > 0 {
        format!("{NAV_ACTIVITY} ({unread})")
    } else {
        NAV_ACTIVITY.to_owned()
    }
}

pub fn row_a11y_label(repo: &str, branch: &str, sync_label: &str, dirty: &str) -> String {
    format!("{repo}, branch {branch}, {dirty}, {sync_label}")
}

pub fn summary_counts(total: usize, ahead: usize, diverged: usize, modified: usize) -> String {
    format!("{total} items · {ahead} ahead · {diverged} diverged · {modified} modified")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_avoid_em_dash() {
        let all = [
            APP_NAME,
            M2_BANNER,
            STATE_EMPTY_BODY,
            STATE_NO_MATCH_BODY,
            STATE_MISSING_NOTE,
            ACTIVITY_SUBTITLE,
            ACTIVITY_EMPTY,
            OPERATIONS_SUBTITLE,
            SETTINGS_SUBTITLE,
            SETTINGS_CONNECTIONS_SCOPE,
            SETTINGS_DISCONNECT_NOTE,
            SETTINGS_SECURITY_BODY,
            SETTINGS_CLEAR_DATA_NOTE,
            SETTINGS_PUBLISHING_GATE_BODY,
            SYNC_DISCLAIMER,
        ];
        for s in all {
            assert!(!s.contains('\u{2014}'), "unexpected em dash in: {s}");
        }
    }
}
