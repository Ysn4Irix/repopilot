use std::collections::{BTreeMap, HashSet};

use jiff::{SignedDuration, Timestamp};
use repopilot_domain::activity::ActivityEvent;
use repopilot_domain::checkout::CheckoutRecord;
use repopilot_domain::monitoring::{
    ACTIVITY_RETENTION_DAYS, CommitSummary, GitHubRepoRecord, MAX_COMMITS_PER_REPO,
};

/// Merges paginated inventory while preserving prior items and flags on incomplete scans (INV-01).
pub fn merge_github_inventory(
    existing: &[GitHubRepoRecord],
    incoming: Vec<GitHubRepoRecord>,
    connection_id: &str,
    complete_scan: bool,
) -> Vec<GitHubRepoRecord> {
    let mut by_id: BTreeMap<u64, GitHubRepoRecord> = existing
        .iter()
        .map(|r| (r.identity.github_repo_id, r.clone()))
        .collect();

    if complete_scan {
        let incoming_ids: HashSet<u64> =
            incoming.iter().map(|r| r.identity.github_repo_id).collect();
        // Retain prior entries if they belong to a different connection; keep inaccessible repos marked as error rather than deleting.
        for rec in by_id.values_mut() {
            if rec.connection_id == connection_id
                && !incoming_ids.contains(&rec.identity.github_repo_id)
            {
                rec.last_error = Some("Repository unavailable under this connection.".to_owned());
            }
        }
    }

    for mut next in incoming {
        if let Some(prev) = by_id.get(&next.identity.github_repo_id) {
            next.monitored = prev.monitored;
            next.is_favorite = prev.is_favorite;
            if next.latest_commit_oid.is_none() {
                next.latest_commit_oid = prev.latest_commit_oid.clone();
                next.latest_commit_subject = prev.latest_commit_subject.clone();
                next.latest_commit_time = prev.latest_commit_time;
            }
            if next.latest_tag_name.is_none() {
                next.latest_tag_name = prev.latest_tag_name.clone();
                next.latest_tag_observed_at = prev.latest_tag_observed_at;
            }
        }
        by_id.insert(next.identity.github_repo_id, next);
    }

    by_id.into_values().collect()
}

/// Inserts only unseen observation IDs so replays and restarts never duplicate events (ACT-06).
pub fn deduplicate_events(
    existing: &[ActivityEvent],
    incoming: Vec<ActivityEvent>,
) -> Vec<ActivityEvent> {
    let mut seen: HashSet<String> = existing.iter().map(|e| e.id.clone()).collect();
    let mut out = existing.to_vec();
    for event in incoming {
        if seen.insert(event.id.clone()) {
            out.push(event);
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.observed_at));
    out
}

/// Enforces 90-day activity retention and caps cached commit summaries at 500 per repository.
pub fn enforce_retention(
    events: &mut Vec<ActivityEvent>,
    commits_by_repo: &mut BTreeMap<u64, Vec<CommitSummary>>,
    now: Timestamp,
) {
    let cutoff = now - SignedDuration::from_hours(ACTIVITY_RETENTION_DAYS * 24);
    events.retain(|e| e.observed_at >= cutoff);
    for list in commits_by_repo.values_mut() {
        list.sort_by_key(|a| std::cmp::Reverse(a.committed_at));
        if list.len() > MAX_COMMITS_PER_REPO {
            list.truncate(MAX_COMMITS_PER_REPO);
        }
    }
}

/// Purges private cached repos and events unique to a disconnected connection (SEC-06).
pub fn purge_connection_data(
    connection_id: &str,
    repos: &mut Vec<GitHubRepoRecord>,
    events: &mut Vec<ActivityEvent>,
    checkouts: &mut [CheckoutRecord],
) {
    let private_removed: HashSet<u64> = repos
        .iter()
        .filter(|r| r.connection_id == connection_id && r.is_private)
        .map(|r| r.identity.github_repo_id)
        .collect();
    repos.retain(|r| r.connection_id != connection_id);
    let still_present: HashSet<u64> = repos.iter().map(|r| r.identity.github_repo_id).collect();
    events.retain(|e| {
        !private_removed.contains(&e.repo.github_repo_id)
            || still_present.contains(&e.repo.github_repo_id)
    });
    for chk in checkouts {
        if let Some(linked) = &chk.linked_repo_id
            && !still_present.contains(&linked.github_repo_id)
        {
            chk.linked_repo_id = None;
            chk.remote_sync_label = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use repopilot_domain::activity::ActivityKind;
    use repopilot_domain::identity::RepoIdentity;

    use super::*;

    fn mk_repo(id: u64, conn: &str, name: &str, is_private: bool) -> GitHubRepoRecord {
        GitHubRepoRecord {
            identity: RepoIdentity::github_com(id),
            connection_id: conn.to_owned(),
            full_name: format!("acme/{name}"),
            owner: "acme".to_owned(),
            name: name.to_owned(),
            default_branch: "main".to_owned(),
            is_private,
            is_archived: false,
            is_fork: false,
            monitored: true,
            is_favorite: false,
            last_checked_at: None,
            last_error: None,
            last_etag: None,
            latest_commit_oid: None,
            latest_commit_subject: None,
            latest_commit_time: None,
            latest_tag_name: None,
            latest_tag_observed_at: None,
            tag_scan_incomplete: false,
        }
    }

    #[test]
    fn partial_inventory_preserves_prior_entries_and_disconnect_purges_private() {
        let mut r1 = mk_repo(1, "conn-1", "private-api", true);
        r1.is_favorite = true;
        let existing = vec![r1, mk_repo(2, "conn-2", "public-lib", false)];

        let partial = merge_github_inventory(
            &existing,
            vec![mk_repo(3, "conn-1", "new-repo", false)],
            "conn-1",
            false,
        );
        assert_eq!(partial.len(), 3);
        assert!(partial.iter().any(|r| r.identity.github_repo_id == 1));
        assert!(
            partial
                .iter()
                .find(|r| r.identity.github_repo_id == 1)
                .is_some_and(|r| r.last_error.is_none())
        );

        let mut repos = partial;
        let mut events = vec![
            ActivityEvent {
                id: "ev-priv".to_owned(),
                repo: RepoIdentity::github_com(1),
                ref_name: "refs/heads/main".to_owned(),
                kind: ActivityKind::CommitObserved,
                prior_target: None,
                current_target: Some("abc".to_owned()),
                observed_at: Timestamp::now(),
                read: false,
            },
            ActivityEvent {
                id: "ev-pub".to_owned(),
                repo: RepoIdentity::github_com(2),
                ref_name: "refs/heads/main".to_owned(),
                kind: ActivityKind::CommitObserved,
                prior_target: None,
                current_target: Some("def".to_owned()),
                observed_at: Timestamp::now(),
                read: false,
            },
        ];
        purge_connection_data("conn-1", &mut repos, &mut events, &mut []);
        assert!(repos.iter().all(|r| r.connection_id != "conn-1"));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id, "ev-pub");
    }

    #[test]
    fn deduplicates_events_and_enforces_90_day_retention() {
        let now = Timestamp::now();
        let fresh = ActivityEvent {
            id: "e1".to_owned(),
            repo: RepoIdentity::github_com(1),
            ref_name: "refs/heads/main".to_owned(),
            kind: ActivityKind::CommitObserved,
            prior_target: None,
            current_target: Some("a".to_owned()),
            observed_at: now,
            read: false,
        };
        let old = ActivityEvent {
            id: "e-old".to_owned(),
            observed_at: now - SignedDuration::from_hours(120 * 24),
            ..fresh.clone()
        };
        let mut events = deduplicate_events(&[fresh.clone(), old], vec![fresh]);
        assert_eq!(events.len(), 2);
        let mut commits = BTreeMap::new();
        enforce_retention(&mut events, &mut commits, now);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id, "e1");
    }
}
