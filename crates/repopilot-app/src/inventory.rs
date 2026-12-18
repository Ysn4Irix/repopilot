use std::collections::{BTreeMap, HashSet};

use repopilot_domain::checkout::{AppPreferences, CheckoutRecord, ScanResult};

/// Merges a completed root scan with existing inventory without duplicating worktrees or deleting missing rows.
pub fn merge_scan_results(
    existing: &[CheckoutRecord],
    scanned: ScanResult,
    prefs: &AppPreferences,
) -> Vec<CheckoutRecord> {
    let fav_set: HashSet<&str> = prefs.favorite_ids.iter().map(String::as_str).collect();
    let hidden_set: HashSet<&str> = prefs.hidden_ids.iter().map(String::as_str).collect();

    let mut merged: BTreeMap<String, CheckoutRecord> = BTreeMap::new();

    if !scanned.canceled {
        for prev in existing {
            let mut row = prev.clone();
            row.is_missing = true;
            row.is_favorite = fav_set.contains(row.checkout_id.0.as_str());
            row.is_hidden = hidden_set.contains(row.checkout_id.0.as_str());
            merged.insert(row.checkout_id.0.clone(), row);
        }
    } else {
        for prev in existing {
            let mut row = prev.clone();
            row.is_favorite = fav_set.contains(row.checkout_id.0.as_str());
            row.is_hidden = hidden_set.contains(row.checkout_id.0.as_str());
            merged.insert(row.checkout_id.0.clone(), row);
        }
    }

    let existing_by_id: BTreeMap<&str, &CheckoutRecord> = existing
        .iter()
        .map(|r| (r.checkout_id.0.as_str(), r))
        .collect();

    for mut fresh in scanned.checkouts {
        fresh.is_missing = false;
        fresh.is_favorite = fav_set.contains(fresh.checkout_id.0.as_str());
        fresh.is_hidden = hidden_set.contains(fresh.checkout_id.0.as_str());
        if let Some(prev) = existing_by_id.get(fresh.checkout_id.0.as_str()) {
            fresh.linked_repo_id = prev.linked_repo_id.clone();
            fresh.last_remote_check_at = prev.last_remote_check_at;
            fresh.remote_sync_label = prev.remote_sync_label.clone();
            if prev.upstream_missing && prev.head_branch == fresh.head_branch {
                fresh.upstream_missing = true;
                fresh.sync_state = repopilot_domain::sync::SyncState::UpstreamMissing;
            }
        }
        merged.insert(fresh.checkout_id.0.clone(), fresh);
    }

    merged.into_values().collect()
}

/// Applies user favorite and hidden flags consistently from persisted preferences.
pub fn apply_user_flags(records: &mut [CheckoutRecord], prefs: &AppPreferences) {
    let fav_set: HashSet<&str> = prefs.favorite_ids.iter().map(String::as_str).collect();
    let hidden_set: HashSet<&str> = prefs.hidden_ids.iter().map(String::as_str).collect();
    for row in records {
        row.is_favorite = fav_set.contains(row.checkout_id.0.as_str());
        row.is_hidden = hidden_set.contains(row.checkout_id.0.as_str());
    }
}

/// Replaces a missing checkout entry with a newly inspected path while preserving favorite/hidden preferences.
pub fn relocate_checkout(
    records: &mut Vec<CheckoutRecord>,
    prefs: &mut AppPreferences,
    old_id: &str,
    mut relocated: CheckoutRecord,
) {
    let was_fav = prefs.favorite_ids.iter().any(|id| id == old_id);
    let was_hidden = prefs.hidden_ids.iter().any(|id| id == old_id);
    prefs.favorite_ids.retain(|id| id != old_id);
    prefs.hidden_ids.retain(|id| id != old_id);
    let new_id = relocated.checkout_id.0.clone();
    if was_fav && !prefs.favorite_ids.iter().any(|id| id == &new_id) {
        prefs.favorite_ids.push(new_id.clone());
    }
    if was_hidden && !prefs.hidden_ids.iter().any(|id| id == &new_id) {
        prefs.hidden_ids.push(new_id.clone());
    }
    let prev_link = records
        .iter()
        .find(|r| r.checkout_id.0 == old_id)
        .and_then(|r| r.linked_repo_id.clone());
    relocated.is_favorite = was_fav;
    relocated.is_hidden = was_hidden;
    relocated.is_missing = false;
    if relocated.linked_repo_id.is_none() {
        relocated.linked_repo_id = prev_link;
    }

    records.retain(|r| r.checkout_id.0 != old_id && r.checkout_id.0 != new_id);
    records.push(relocated);
}

/// Removes a checkout from RepoPilot inventory only; disk files and Git config are untouched.
pub fn forget_checkout(records: &mut Vec<CheckoutRecord>, prefs: &mut AppPreferences, id: &str) {
    records.retain(|r| r.checkout_id.0 != id);
    prefs.favorite_ids.retain(|x| x != id);
    prefs.hidden_ids.retain(|x| x != id);
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use repopilot_domain::checkout::{CheckoutKind, CheckoutRecord, ScanResult};
    use repopilot_domain::identity::{CheckoutId, SharedGitDirId};
    use repopilot_domain::sync::{SyncState, WorkingTreeCounts};

    use super::*;

    fn mk(id: &str, name: &str) -> CheckoutRecord {
        CheckoutRecord {
            checkout_id: CheckoutId(id.to_owned()),
            shared_git_dir_id: SharedGitDirId(format!("{id}\\.git")),
            kind: CheckoutKind::WorkingTree,
            owner: "acme".to_owned(),
            repo_name: name.to_owned(),
            canonical_path: id.to_owned(),
            git_dir_path: format!("{id}\\.git"),
            remote_slug: None,
            remote_url: None,
            remote_transport: None,
            head_branch: Some("main".to_owned()),
            head_oid: Some("111".to_owned()),
            latest_commit_subject: None,
            latest_commit_time: None,
            upstream_ref: None,
            upstream_oid: None,
            active_operation: None,
            working_tree: WorkingTreeCounts::default(),
            sync_state: SyncState::NoUpstream,
            is_shallow: false,
            is_missing: false,
            is_favorite: false,
            is_hidden: false,
            last_inspected_at: Timestamp::now(),
            unsupported_reason: None,
            linked_repo_id: None,
            last_remote_check_at: None,
            upstream_missing: false,
            remote_sync_label: None,
        }
    }

    #[test]
    fn preserves_flags_marks_missing_and_relocates_cleanly() {
        let mut prefs = AppPreferences {
            favorite_ids: vec!["c:\\old".to_owned()],
            ..AppPreferences::default()
        };
        let existing = vec![mk("c:\\old", "api"), mk("c:\\stay", "cli")];
        let scanned = ScanResult {
            checkouts: vec![mk("c:\\stay", "cli")],
            errors: Vec::new(),
            skipped_cycles: 0,
            canceled: false,
            scanned_at: Timestamp::now(),
        };

        let mut merged = merge_scan_results(&existing, scanned, &prefs);
        let old = merged.iter().find(|r| r.checkout_id.0 == "c:\\old");
        assert!(old.is_some_and(|r| r.is_missing && r.is_favorite));

        relocate_checkout(&mut merged, &mut prefs, "c:\\old", mk("c:\\new", "api"));
        assert!(merged.iter().all(|r| r.checkout_id.0 != "c:\\old"));
        assert!(
            merged
                .iter()
                .any(|r| r.checkout_id.0 == "c:\\new" && r.is_favorite && !r.is_missing)
        );

        forget_checkout(&mut merged, &mut prefs, "c:\\new");
        assert!(merged.iter().all(|r| r.checkout_id.0 != "c:\\new"));
        assert!(prefs.favorite_ids.is_empty());
    }

    #[test]
    fn canceled_scan_does_not_mark_existing_checkouts_missing() {
        let prefs = AppPreferences::default();
        let existing = vec![mk("c:\\one", "api")];
        let canceled = ScanResult {
            checkouts: Vec::new(),
            errors: Vec::new(),
            skipped_cycles: 0,
            canceled: true,
            scanned_at: Timestamp::now(),
        };
        let merged = merge_scan_results(&existing, canceled, &prefs);
        assert_eq!(merged.len(), 1);
        assert!(!merged[0].is_missing);
    }
}
