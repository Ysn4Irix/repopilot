//! Centralized user-facing text catalog. Keep all UI strings here without em dashes.

pub const APP_NAME: &str = "RepoPilot";
pub const WINDOW_TITLE: &str = "RepoPilot";
pub const M1_BANNER: &str = "Local inventory (M1) · GitHub sync in M2, push in M3";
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
pub const BTN_SCAN_FOLDERS: &str = "Scan folders";
pub const BTN_CANCEL_SCAN: &str = "Cancel scan";
pub const BTN_ADD_ROOT: &str = "Add folder";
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

pub const COL_REPOSITORY: &str = "Repository";
pub const COL_BRANCH: &str = "Branch";
pub const COL_WORKING_TREE: &str = "Working tree";
pub const COL_REMOTE_COMPARE: &str = "Local tracking ref";
pub const COL_LATEST_COMMIT: &str = "Latest commit";
pub const COL_CHECKED: &str = "Inspected";
pub const COL_ACTION: &str = "Action";

pub const DOCK_TAB_DETAIL: &str = "Selected detail";
pub const DOCK_TAB_CHANGES: &str = "Changes";
pub const DOCK_TAB_ACTIVITY: &str = "Activity";
pub const DOCK_TAB_OPERATIONS: &str = "Operations";
pub const DOCK_COLLAPSE: &str = "Hide dock";
pub const DOCK_EXPAND: &str = "Show dock";
pub const DOCK_NO_SELECTION: &str = "Select a checkout row to inspect its details.";
pub const DOCK_CHANGES_EMPTY: &str = "Working tree is clean.";
pub const DOCK_CHANGES_LOADING: &str = "Reading changed files...";
pub const DOCK_CHANGES_UNSUPPORTED: &str = "Changed-file listing is unavailable for this item.";

pub const STATE_EMPTY_TITLE: &str = "No local checkouts yet";
pub const STATE_EMPTY_BODY: &str = "Add a folder root to scan for Git checkouts and linked worktrees. No GitHub credential is required for local inspection.";
pub const STATE_SCANNING_TITLE: &str = "Scanning selected folders";
pub const STATE_NO_MATCH_TITLE: &str = "No matching checkouts";
pub const STATE_NO_MATCH_BODY: &str =
    "Adjust your search query or clear active filters to view all discovered checkouts.";
pub const STATE_MISSING_NOTE: &str = "Folder not found. Relocate it to a new path or forget it from RepoPilot (files on disk are untouched).";

pub const SCAN_ROOT_LABEL: &str = "Folder root path";
pub const SCAN_ROOT_HINT: &str = "Example: C:\\dev";
pub const EXCLUSIONS_LABEL: &str = "Excluded directory names (comma-separated)";
pub const SCAN_ERRORS_HEADING: &str = "Paths skipped with errors";
pub const SCAN_ROOTS_HEADING: &str = "Monitored folder roots";
pub const SCAN_NO_ROOTS: &str = "No folder roots configured yet.";

pub const ACTIVITY_SUBTITLE: &str =
    "Unified commit and tag observation feed arrives in M2 (GitHub monitoring).";
pub const OPERATIONS_SUBTITLE: &str = "Push preview, confirmation, and recovery logs arrive in M3 (publishing gate remains disabled).";
pub const SETTINGS_SUBTITLE: &str =
    "Folder roots, exclusions, appearance, and privacy settings are saved locally in redb.";
pub const SETTINGS_APPEARANCE: &str = "Appearance";
pub const SETTINGS_SECURITY: &str = "Credentials and privacy";
pub const SETTINGS_SECURITY_BODY: &str = "No GitHub credentials are requested or stored in M1. Cached local checkout metadata in redb is unencrypted and scoped to your OS account. Telemetry is off by default.";
pub const SETTINGS_PUBLISHING_GATE: &str = "Publishing transport gate";
pub const SETTINGS_PUBLISHING_GATE_BODY: &str = "Live pushes remain disabled until M3 adds reqwest Policy::none() redirect preflight, WinHTTP bad-certificate tests, and disposable sandbox verification.";

pub const RELOCATE_PLACEHOLDER: &str = "New checkout folder path";
pub const RELOCATE_A11Y: &str = "New folder path for missing checkout";

pub const SYNC_DISCLAIMER: &str =
    "Compares local HEAD against local remote-tracking refs only (no network fetch in M1).";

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
    format!("{total} checkouts · {ahead} ahead · {diverged} diverged · {modified} modified")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_avoid_em_dash() {
        let all = [
            APP_NAME,
            M1_BANNER,
            STATE_EMPTY_BODY,
            STATE_NO_MATCH_BODY,
            STATE_MISSING_NOTE,
            ACTIVITY_SUBTITLE,
            OPERATIONS_SUBTITLE,
            SETTINGS_SUBTITLE,
            SETTINGS_SECURITY_BODY,
            SETTINGS_PUBLISHING_GATE_BODY,
            SYNC_DISCLAIMER,
        ];
        for s in all {
            assert!(!s.contains('\u{2014}'), "unexpected em dash in: {s}");
        }
    }
}
