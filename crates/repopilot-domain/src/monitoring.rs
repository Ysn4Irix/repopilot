use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::activity::{ActivityEvent, ActivityKind};
use crate::identity::{RepoIdentity, normalize_github_remote};

pub const MAX_COMMITS_PER_REPO: usize = 500;
pub const ACTIVITY_RETENTION_DAYS: i64 = 90;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionRecord {
    pub connection_id: String,
    pub github_user_id: u64,
    pub login: String,
    pub owner_scope: String,
    pub credential_handle: String,
    pub persistence_label: String,
    pub last_validated_at: Option<Timestamp>,
    pub last_error: Option<String>,
    #[serde(default)]
    pub allow_push: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitHubRepoRecord {
    pub identity: RepoIdentity,
    pub connection_id: String,
    pub full_name: String,
    pub owner: String,
    pub name: String,
    pub default_branch: String,
    pub is_private: bool,
    pub is_archived: bool,
    pub is_fork: bool,
    pub monitored: bool,
    pub is_favorite: bool,
    pub last_checked_at: Option<Timestamp>,
    pub last_error: Option<String>,
    pub last_etag: Option<String>,
    pub latest_commit_oid: Option<String>,
    pub latest_commit_subject: Option<String>,
    pub latest_commit_time: Option<Timestamp>,
    pub latest_tag_name: Option<String>,
    pub latest_tag_observed_at: Option<Timestamp>,
    pub tag_scan_incomplete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchSnapshot {
    pub repo: RepoIdentity,
    pub branch_name: String,
    pub tip_oid: String,
    pub generation: u64,
    pub observed_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitSummary {
    pub repo: RepoIdentity,
    pub oid: String,
    pub parent_oids: Vec<String>,
    pub subject: String,
    pub author: String,
    pub committed_at: Timestamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailureCategory {
    Unauthorized,
    ForbiddenPolicy,
    RateLimited,
    Offline,
    PartialScan,
    NotFoundOrInaccessible,
    RedirectRejected,
    NetworkError,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSyncState {
    pub source_key: String,
    pub etag: Option<String>,
    pub last_attempt: Option<Timestamp>,
    pub last_success: Option<Timestamp>,
    pub complete: bool,
    pub retry_after: Option<Timestamp>,
    pub failure_category: Option<FailureCategory>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchDiffResult {
    pub events: Vec<ActivityEvent>,
    pub baseline_advanced: bool,
    pub history_rewritten: bool,
    pub has_gap: bool,
}

/// Computes commit observations between branch snapshots without duplicating events or falsely flagging rewrites on partial pages.
#[allow(clippy::too_many_arguments)]
pub fn diff_branch_commits(
    repo: &RepoIdentity,
    branch_name: &str,
    previous: Option<&BranchSnapshot>,
    incoming_commits_newest_first: &[CommitSummary],
    new_tip_oid: &str,
    generation: u64,
    observed_at: Timestamp,
    page_complete: bool,
) -> BranchDiffResult {
    let ref_name = format!("refs/heads/{branch_name}");
    let Some(prev) = previous else {
        // First successful scan stores a baseline without marking historical commits as new.
        return BranchDiffResult {
            events: Vec::new(),
            baseline_advanced: true,
            history_rewritten: false,
            has_gap: !page_complete,
        };
    };

    if prev.tip_oid == new_tip_oid {
        return BranchDiffResult {
            events: Vec::new(),
            baseline_advanced: true,
            history_rewritten: false,
            has_gap: false,
        };
    }

    let mut reached_previous_tip = false;
    let mut newly_reachable = Vec::new();
    for commit in incoming_commits_newest_first {
        if commit.oid == prev.tip_oid {
            reached_previous_tip = true;
            break;
        }
        newly_reachable.push(commit);
    }

    if reached_previous_tip {
        let mut events = Vec::with_capacity(newly_reachable.len());
        for commit in newly_reachable.into_iter().rev() {
            events.push(ActivityEvent {
                id: format!(
                    "{}:{}:{}:commit:{}",
                    repo.github_repo_id, ref_name, generation, commit.oid
                ),
                repo: repo.clone(),
                ref_name: ref_name.clone(),
                kind: ActivityKind::CommitObserved,
                prior_target: Some(prev.tip_oid.clone()),
                current_target: Some(commit.oid.clone()),
                observed_at,
                read: false,
            });
        }
        return BranchDiffResult {
            events,
            baseline_advanced: true,
            history_rewritten: false,
            has_gap: false,
        };
    }

    if !page_complete {
        // Avoid inferring a rewrite solely from an incomplete history page (ACT-02).
        return BranchDiffResult {
            events: Vec::new(),
            baseline_advanced: false,
            history_rewritten: false,
            has_gap: true,
        };
    }

    let rewrite_event = ActivityEvent {
        id: format!(
            "{}:{}:{}:rewrite:{}->{}",
            repo.github_repo_id, ref_name, generation, prev.tip_oid, new_tip_oid
        ),
        repo: repo.clone(),
        ref_name,
        kind: ActivityKind::HistoryRewritten,
        prior_target: Some(prev.tip_oid.clone()),
        current_target: Some(new_tip_oid.to_owned()),
        observed_at,
        read: false,
    };

    BranchDiffResult {
        events: vec![rewrite_event],
        baseline_advanced: true,
        history_rewritten: true,
        has_gap: false,
    }
}

/// Finds a matching GitHub repository candidate for a local remote URL by normalized host and owner/repo (INV-03).
pub fn find_remote_match<'a>(
    remote_url: &str,
    repos: &'a [GitHubRepoRecord],
) -> Option<&'a GitHubRepoRecord> {
    let norm = normalize_github_remote(remote_url)?;
    repos.iter().find(|r| {
        r.identity.host.eq_ignore_ascii_case(&norm.host)
            && r.owner.eq_ignore_ascii_case(&norm.owner)
            && r.name.eq_ignore_ascii_case(&norm.repo)
    })
}

/// Bounded exponential backoff with caller-supplied jitter fraction in `[0.0, 1.0]`.
pub fn compute_backoff_seconds(attempt: u32, jitter_fraction: f32) -> i64 {
    let clamped_attempt = attempt.min(8);
    let base = 15_i64.saturating_mul(1_i64 << clamped_attempt).min(1800);
    let jitter = ((base as f32) * 0.2 * jitter_fraction.clamp(0.0, 1.0)) as i64;
    (base + jitter).min(1800)
}

/// Returns true once when a job is overdue (for example after system sleep) without replaying missed ticks.
pub fn is_source_overdue(
    last_attempt: Option<Timestamp>,
    interval_secs: i64,
    now: Timestamp,
) -> bool {
    let Some(last) = last_attempt else {
        return true;
    };
    now.duration_since(last) >= SignedDuration::from_secs(interval_secs.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(oid: &str, parent: Option<&str>) -> CommitSummary {
        CommitSummary {
            repo: RepoIdentity::github_com(99),
            oid: oid.to_owned(),
            parent_oids: parent.into_iter().map(str::to_owned).collect(),
            subject: format!("commit {oid}"),
            author: "dev".to_owned(),
            committed_at: Timestamp::now(),
        }
    }

    #[test]
    fn t05_baseline_fast_forward_partial_gap_and_rewrite() {
        let repo = RepoIdentity::github_com(99);
        let now = Timestamp::now();
        let initial = diff_branch_commits(
            &repo,
            "main",
            None,
            &[commit("c1", None)],
            "c1",
            1,
            now,
            true,
        );
        assert!(initial.baseline_advanced);
        assert!(initial.events.is_empty());

        let snap1 = BranchSnapshot {
            repo: repo.clone(),
            branch_name: "main".to_owned(),
            tip_oid: "c1".to_owned(),
            generation: 1,
            observed_at: now,
        };

        // Fast-forward by two commits
        let ff = diff_branch_commits(
            &repo,
            "main",
            Some(&snap1),
            &[
                commit("c3", Some("c2")),
                commit("c2", Some("c1")),
                commit("c1", None),
            ],
            "c3",
            2,
            now,
            true,
        );
        assert_eq!(ff.events.len(), 2);
        assert_eq!(ff.events[0].kind, ActivityKind::CommitObserved);
        assert_eq!(ff.events[0].current_target.as_deref(), Some("c2"));
        assert_eq!(ff.events[1].current_target.as_deref(), Some("c3"));

        // Incomplete page must not falsely infer rewrite
        let partial = diff_branch_commits(
            &repo,
            "main",
            Some(&snap1),
            &[commit("c9", Some("c8"))],
            "c9",
            3,
            now,
            false,
        );
        assert!(!partial.baseline_advanced);
        assert!(!partial.history_rewritten);
        assert!(partial.has_gap);

        // Complete history without previous tip records rewrite
        let rewrite = diff_branch_commits(
            &repo,
            "main",
            Some(&snap1),
            &[commit("r2", Some("r1")), commit("r1", None)],
            "r2",
            4,
            now,
            true,
        );
        assert!(rewrite.baseline_advanced);
        assert!(rewrite.history_rewritten);
        assert_eq!(rewrite.events[0].kind, ActivityKind::HistoryRewritten);
        assert_eq!(rewrite.events[0].prior_target.as_deref(), Some("c1"));
        assert_eq!(rewrite.events[0].current_target.as_deref(), Some("r2"));
    }

    #[test]
    fn t01_matches_renamed_and_ssh_remote_without_merging_distinct_ids() {
        let repo_a = GitHubRepoRecord {
            identity: RepoIdentity::github_com(101),
            connection_id: "conn-1".to_owned(),
            full_name: "acme/api".to_owned(),
            owner: "acme".to_owned(),
            name: "api".to_owned(),
            default_branch: "main".to_owned(),
            is_private: true,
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
        };
        let mut fork = repo_a.clone();
        fork.identity = RepoIdentity::github_com(202);
        fork.owner = "other".to_owned();
        fork.full_name = "other/api".to_owned();
        fork.is_fork = true;

        let list = [repo_a, fork];
        let matched = find_remote_match("git@github.com:Acme/api.git", &list);
        assert_eq!(matched.map(|r| r.identity.github_repo_id), Some(101));
        let fork_match = find_remote_match("https://github.com/other/api.git", &list);
        assert_eq!(fork_match.map(|r| r.identity.github_repo_id), Some(202));
    }

    #[test]
    fn backoff_is_bounded_and_sleep_recovery_runs_once() {
        assert_eq!(compute_backoff_seconds(0, 0.0), 15);
        assert_eq!(compute_backoff_seconds(20, 1.0), 1800);
        let now = Timestamp::now();
        assert!(is_source_overdue(None, 300, now));
        assert!(is_source_overdue(
            Some(now - SignedDuration::from_hours(5)),
            300,
            now
        ));
        assert!(!is_source_overdue(
            Some(now - SignedDuration::from_secs(60)),
            300,
            now
        ));
    }
}
