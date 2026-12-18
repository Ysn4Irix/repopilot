use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::identity::RepoIdentity;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagEntry {
    pub full_ref: String,
    pub object_id: String,
    pub object_type: String,
    pub peeled_target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagSnapshot {
    pub generation: u64,
    pub observed_at: Timestamp,
    pub tags: BTreeMap<String, TagEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivityKind {
    CommitObserved,
    HistoryRewritten,
    TagAdded,
    TagMoved,
    TagRemoved,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityEvent {
    pub id: String,
    pub repo: RepoIdentity,
    pub ref_name: String,
    pub kind: ActivityKind,
    pub prior_target: Option<String>,
    pub current_target: Option<String>,
    pub observed_at: Timestamp,
    pub read: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagDiffResult {
    pub events: Vec<ActivityEvent>,
    pub baseline_advanced: bool,
    pub scan_incomplete: bool,
}

/// Compares complete tag snapshots; incomplete scans never infer deletions or advance baselines.
pub fn diff_tag_snapshots(
    repo: &RepoIdentity,
    previous: Option<&TagSnapshot>,
    current: &TagSnapshot,
    complete_scan: bool,
) -> TagDiffResult {
    if !complete_scan {
        return TagDiffResult {
            events: Vec::new(),
            baseline_advanced: false,
            scan_incomplete: true,
        };
    }

    let Some(prev) = previous else {
        // First successful scan stores a baseline without marking historical tags as new.
        return TagDiffResult {
            events: Vec::new(),
            baseline_advanced: true,
            scan_incomplete: false,
        };
    };

    let mut events = Vec::new();
    for (ref_name, next_entry) in &current.tags {
        match prev.tags.get(ref_name) {
            None => {
                events.push(ActivityEvent {
                    id: format!(
                        "{}:{}:{}:add:none->{}",
                        repo.github_repo_id, ref_name, current.generation, next_entry.object_id
                    ),
                    repo: repo.clone(),
                    ref_name: ref_name.clone(),
                    kind: ActivityKind::TagAdded,
                    prior_target: None,
                    current_target: Some(next_entry.object_id.clone()),
                    observed_at: current.observed_at,
                    read: false,
                });
            }
            Some(old_entry) if old_entry.object_id != next_entry.object_id => {
                // Comparing exact tag object IDs preserves annotated tag identity even on same target commit.
                events.push(ActivityEvent {
                    id: format!(
                        "{}:{}:{}:move:{}->{}",
                        repo.github_repo_id,
                        ref_name,
                        current.generation,
                        old_entry.object_id,
                        next_entry.object_id
                    ),
                    repo: repo.clone(),
                    ref_name: ref_name.clone(),
                    kind: ActivityKind::TagMoved,
                    prior_target: Some(old_entry.object_id.clone()),
                    current_target: Some(next_entry.object_id.clone()),
                    observed_at: current.observed_at,
                    read: false,
                });
            }
            Some(_) => {}
        }
    }

    for (ref_name, old_entry) in &prev.tags {
        if !current.tags.contains_key(ref_name) {
            events.push(ActivityEvent {
                id: format!(
                    "{}:{}:{}:remove:{}->none",
                    repo.github_repo_id, ref_name, current.generation, old_entry.object_id
                ),
                repo: repo.clone(),
                ref_name: ref_name.clone(),
                kind: ActivityKind::TagRemoved,
                prior_target: Some(old_entry.object_id.clone()),
                current_target: None,
                observed_at: current.observed_at,
                read: false,
            });
        }
    }

    TagDiffResult {
        events,
        baseline_advanced: true,
        scan_incomplete: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, oid: &str, peeled: Option<&str>) -> (String, TagEntry) {
        (
            name.to_owned(),
            TagEntry {
                full_ref: name.to_owned(),
                object_id: oid.to_owned(),
                object_type: if peeled.is_some() { "tag" } else { "commit" }.to_owned(),
                peeled_target: peeled.map(str::to_owned),
            },
        )
    }

    #[test]
    fn initial_baseline_and_incomplete_scan_emit_no_events() {
        let repo = RepoIdentity::github_com(42);
        let snap1 = TagSnapshot {
            generation: 1,
            observed_at: Timestamp::now(),
            tags: BTreeMap::from([entry("refs/tags/v1.0.0", "aaa", Some("111"))]),
        };
        let baseline = diff_tag_snapshots(&repo, None, &snap1, true);
        assert!(baseline.baseline_advanced);
        assert!(baseline.events.is_empty());

        let partial = TagSnapshot {
            generation: 2,
            observed_at: Timestamp::now(),
            tags: BTreeMap::new(),
        };
        let res = diff_tag_snapshots(&repo, Some(&snap1), &partial, false);
        assert!(res.scan_incomplete);
        assert!(!res.baseline_advanced);
        assert!(res.events.is_empty());
    }

    #[test]
    fn detects_reannotated_tag_and_removal_recreation() {
        let repo = RepoIdentity::github_com(42);
        let snap1 = TagSnapshot {
            generation: 1,
            observed_at: Timestamp::now(),
            tags: BTreeMap::from([entry("refs/tags/v1.0.0", "tag_old", Some("commit_same"))]),
        };
        let snap2 = TagSnapshot {
            generation: 2,
            observed_at: Timestamp::now(),
            tags: BTreeMap::from([entry("refs/tags/v1.0.0", "tag_new", Some("commit_same"))]),
        };
        let moved = diff_tag_snapshots(&repo, Some(&snap1), &snap2, true);
        assert_eq!(moved.events.len(), 1);
        assert_eq!(moved.events[0].kind, ActivityKind::TagMoved);

        let snap3 = TagSnapshot {
            generation: 3,
            observed_at: Timestamp::now(),
            tags: BTreeMap::new(),
        };
        let removed = diff_tag_snapshots(&repo, Some(&snap2), &snap3, true);
        assert_eq!(removed.events[0].kind, ActivityKind::TagRemoved);

        let snap4 = TagSnapshot {
            generation: 4,
            observed_at: Timestamp::now(),
            tags: BTreeMap::from([entry("refs/tags/v1.0.0", "tag_new", Some("commit_same"))]),
        };
        let recreated = diff_tag_snapshots(&repo, Some(&snap3), &snap4, true);
        assert_eq!(recreated.events[0].kind, ActivityKind::TagAdded);
        assert_ne!(recreated.events[0].id, moved.events[0].id);
    }
}
