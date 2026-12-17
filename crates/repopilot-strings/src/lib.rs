//! Centralized user-facing text catalog. Keep all UI strings here without em dashes.

pub const APP_NAME: &str = "RepoPilot";
pub const WINDOW_TITLE: &str = "RepoPilot";
pub const PREVIEW_BANNER: &str = "M0 validation shell (sample rows from PRD section 3.3)";
pub const PLATFORM_LABEL: &str = "Windows 11 x64";

pub const NAV_DASHBOARD: &str = "Dashboard";
pub const NAV_ACTIVITY: &str = "Activity";
pub const NAV_OPERATIONS: &str = "Operations";
pub const NAV_SETTINGS: &str = "Settings";

pub const FILTER_ALL: &str = "All";
pub const FILTER_AHEAD: &str = "Ahead";
pub const FILTER_DIVERGED: &str = "Diverged";
pub const FILTER_MODIFIED: &str = "Modified";
pub const FILTER_STALE: &str = "Stale";
pub const FILTER_ATTENTION: &str = "Attention";
pub const SEARCH_PLACEHOLDER: &str = "Search repo, path, branch (Ctrl+K)";
pub const SEARCH_A11Y_LABEL: &str = "Search repositories, paths, and branches";
pub const BTN_REFRESH: &str = "Refresh (F5)";
pub const BTN_THEME_LIGHT: &str = "Light";
pub const BTN_THEME_DARK: &str = "Dark";
pub const BTN_CANCEL: &str = "Cancel";
pub const BTN_CLEAR_FILTERS: &str = "Clear filters";
pub const BTN_RESTORE_SAMPLE: &str = "Restore sample rows";
pub const BTN_MARK_ALL_READ: &str = "Mark all read";
pub const BTN_RESET_FIXTURE: &str = "Reset sample state";

pub const COL_REPOSITORY: &str = "Repository";
pub const COL_BRANCH: &str = "Branch";
pub const COL_WORKING_TREE: &str = "Working tree";
pub const COL_REMOTE_COMPARE: &str = "Remote comparison";
pub const COL_LATEST_COMMIT: &str = "Latest observed commit";
pub const COL_RECENT_TAG: &str = "Recent tag";
pub const COL_LAST_CHECKED: &str = "Checked";
pub const COL_ACTION: &str = "Action";

pub const DOCK_TAB_DETAIL: &str = "Selected detail";
pub const DOCK_TAB_ACTIVITY: &str = "Recent activity";
pub const DOCK_TAB_OPERATIONS: &str = "Operations";
pub const DOCK_COLLAPSE: &str = "Hide dock";
pub const DOCK_EXPAND: &str = "Show dock";
pub const DOCK_NO_SELECTION: &str = "Select a repository row to inspect its details.";

pub const STATE_EMPTY_TITLE: &str = "No repositories monitored yet";
pub const STATE_EMPTY_BODY: &str = "Connect a GitHub fine-grained token or scan a local folder root to build your inventory. Local inspection works without a credential.";
pub const STATE_LOADING_TITLE: &str = "Checking monitored sources";
pub const STATE_LOADING_BODY: &str = "Refreshing local checkout state and remote comparison refs.";
pub const STATE_OFFLINE_TITLE: &str = "Offline: GitHub could not be reached";
pub const STATE_OFFLINE_BODY: &str = "Cached results are preserved without advancing baselines. Local checkout status stays available offline.";
pub const STATE_NO_MATCH_TITLE: &str = "No matching results";
pub const STATE_NO_MATCH_BODY: &str =
    "Adjust your search query or clear active filters to view all rows.";

pub const PUSH_DIALOG_TITLE_PREFIX: &str = "Push review:";
pub const PUSH_DIALOG_SUBTITLE: &str =
    "M0 preview confirmation. No network or Git push is executed from this validation shell.";
pub const PUSH_FIELD_ACCOUNT: &str = "Account";
pub const PUSH_FIELD_DEST_URL: &str = "Destination URL";
pub const PUSH_FIELD_REF_UPDATE: &str = "Ref update";
pub const PUSH_FIELD_OID_CHANGE: &str = "Expected remote -> proposed";
pub const PUSH_OUTGOING_COMMITS: &str = "Outgoing commits";
pub const PUSH_WARNING_MODIFIED: &str =
    "Warning: Modified working-tree files stay local and are excluded from this push.";

pub const ACTIVITY_SUBTITLE: &str =
    "Snapshot-based commit and tag observations. Marking read never shifts the sync baseline.";
pub const OPERATIONS_SUBTITLE: &str =
    "Persisted push intent, verified remote reads, and recovery state.";
pub const SETTINGS_SUBTITLE: &str =
    "Appearance, connections, roots, monitoring cadence, and privacy.";
pub const SETTINGS_APPEARANCE: &str = "Appearance";
pub const SETTINGS_SECURITY: &str = "Credentials and privacy";
pub const SETTINGS_SECURITY_BODY: &str = "Fine-grained PATs live only in Windows Credential Manager via keyring. Telemetry is off by default. Cached metadata in redb is unencrypted and scoped to your OS account.";
pub const SETTINGS_STATE_PREVIEW: &str = "Preview data state (M0 test control)";
pub const SETTINGS_STATE_NORMAL: &str = "Normal";
pub const SETTINGS_STATE_EMPTY: &str = "Empty";
pub const SETTINGS_STATE_LOADING: &str = "Loading";
pub const SETTINGS_STATE_OFFLINE: &str = "Offline";
pub const SETTINGS_PUBLISHING_GATE: &str = "Publishing transport gate";
pub const SETTINGS_PUBLISHING_GATE_BODY: &str = "M0 validation mode keeps live pushes disabled until transport, redirect, and preflight checks pass.";

pub fn push_confirm_button_label(count: usize, owner: &str, repo: &str, branch: &str) -> String {
    let noun = if count == 1 { "commit" } else { "commits" };
    format!("Push {count} {noun} to {owner}/{repo} -> {branch}")
}

pub fn activity_nav_label(unread: usize) -> String {
    if unread > 0 {
        format!("{NAV_ACTIVITY} ({unread})")
    } else {
        NAV_ACTIVITY.to_owned()
    }
}

pub fn row_a11y_label(owner: &str, repo: &str, branch: &str, sync_label: &str) -> String {
    format!("{owner}/{repo}, branch {branch}, {sync_label}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_avoid_em_dash() {
        let all = [
            APP_NAME,
            PREVIEW_BANNER,
            STATE_EMPTY_BODY,
            STATE_OFFLINE_BODY,
            PUSH_DIALOG_SUBTITLE,
            PUSH_WARNING_MODIFIED,
            ACTIVITY_SUBTITLE,
            OPERATIONS_SUBTITLE,
            SETTINGS_SECURITY_BODY,
            SETTINGS_PUBLISHING_GATE_BODY,
        ];
        for s in all {
            assert!(!s.contains('\u{2014}'), "unexpected em dash in: {s}");
        }
    }
}
