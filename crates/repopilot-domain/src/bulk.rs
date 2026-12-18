use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::push::PushPlan;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BulkItemStatus {
    Eligible,
    Blocked { reasons: Vec<String> },
    DuplicateDestination,
    Verified { verified_oid: String },
    Rejected { sanitized_reason: String },
    Skipped { reason: String },
    Canceled,
    OutcomeUnknown { reason: String },
}

impl BulkItemStatus {
    pub fn is_eligible(&self) -> bool {
        matches!(self, Self::Eligible)
    }

    pub fn is_retryable_failure(&self) -> bool {
        matches!(self, Self::Rejected { .. } | Self::Skipped { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkPushItem {
    pub checkout_id: String,
    pub repo_full_name: String,
    pub destination_url: String,
    pub destination_ref: String,
    pub outgoing_commit_count: usize,
    pub plan: Option<PushPlan>,
    pub status: BulkItemStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BulkBatchStatus {
    Previewed,
    Running,
    Paused { reason: String },
    Stopped,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkBatchRecord {
    pub batch_id: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub status: BulkBatchStatus,
    pub items: Vec<BulkPushItem>,
}

impl BulkBatchRecord {
    pub fn eligible_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.status.is_eligible() && item.plan.is_some())
            .count()
    }

    pub fn can_confirm(&self) -> bool {
        matches!(self.status, BulkBatchStatus::Previewed) && self.eligible_count() > 0
    }

    pub fn summary(&self) -> BulkPushSummary {
        summarize_items(&self.items)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkPushSummary {
    pub verified: usize,
    pub rejected: usize,
    pub skipped: usize,
    pub canceled: usize,
    pub unknown: usize,
    pub blocked: usize,
}

pub fn summarize_items(items: &[BulkPushItem]) -> BulkPushSummary {
    let mut s = BulkPushSummary::default();
    for item in items {
        match item.status {
            BulkItemStatus::Verified { .. } => s.verified += 1,
            BulkItemStatus::Rejected { .. } => s.rejected += 1,
            BulkItemStatus::Skipped { .. } => s.skipped += 1,
            BulkItemStatus::Canceled => s.canceled += 1,
            BulkItemStatus::OutcomeUnknown { .. } => s.unknown += 1,
            BulkItemStatus::Blocked { .. } | BulkItemStatus::DuplicateDestination => {
                s.blocked += 1;
            }
            BulkItemStatus::Eligible => {}
        }
    }
    s
}

/// Normalizes `(destination_url, destination_ref)` and blocks every item sharing a target (BULK-02).
pub fn mark_duplicate_destinations(items: &mut [BulkPushItem]) -> usize {
    let mut counts: HashMap<(String, String), usize> = HashMap::new();
    for item in items.iter() {
        if !item.status.is_eligible() || item.destination_url.trim().is_empty() {
            continue;
        }
        let key = normalized_dest_key(&item.destination_url, &item.destination_ref);
        *counts.entry(key).or_insert(0) += 1;
    }

    let mut marked = 0usize;
    for item in items.iter_mut() {
        if !item.status.is_eligible() || item.destination_url.trim().is_empty() {
            continue;
        }
        let key = normalized_dest_key(&item.destination_url, &item.destination_ref);
        if counts.get(&key).copied().unwrap_or(0) > 1 {
            item.status = BulkItemStatus::DuplicateDestination;
            item.plan = None;
            marked += 1;
        }
    }
    marked
}

fn normalized_dest_key(url: &str, dest_ref: &str) -> (String, String) {
    let norm_url = url
        .trim()
        .trim_end_matches('/')
        .strip_suffix(".git")
        .unwrap_or_else(|| url.trim().trim_end_matches('/'))
        .to_ascii_lowercase();
    (norm_url, dest_ref.trim().to_owned())
}

/// Counts explicitly selected checkouts currently hidden by active dashboard filters (BULK-01).
pub fn hidden_selection_count(
    selected_ids: &HashSet<String>,
    visible_checkout_ids: &HashSet<String>,
) -> usize {
    selected_ids
        .iter()
        .filter(|id| !visible_checkout_ids.contains(*id))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::{CheckoutId, RepoIdentity};

    fn mk_item(id: &str, url: &str, dest_ref: &str, eligible: bool) -> BulkPushItem {
        let plan = eligible.then(|| PushPlan {
            preview_id: format!("pv-{id}"),
            connection_id: "gh-1".to_owned(),
            account_login: "dev".to_owned(),
            repo: RepoIdentity::github_com(1),
            checkout_id: CheckoutId(id.to_owned()),
            source_ref: "refs/heads/main".to_owned(),
            proposed_commit_oid: "new".to_owned(),
            destination_url: url.to_owned(),
            destination_ref: dest_ref.to_owned(),
            expected_old_remote_oid: "old".to_owned(),
            outgoing_commit_count: 1,
            excluded_dirty_files: 0,
            created_at: Timestamp::now(),
        });
        BulkPushItem {
            checkout_id: id.to_owned(),
            repo_full_name: "acme/api".to_owned(),
            destination_url: url.to_owned(),
            destination_ref: dest_ref.to_owned(),
            outgoing_commit_count: 1,
            plan,
            status: if eligible {
                BulkItemStatus::Eligible
            } else {
                BulkItemStatus::Blocked {
                    reasons: vec!["diverged".to_owned()],
                }
            },
        }
    }

    #[test]
    fn blocks_duplicate_destinations_case_insensitively_and_counts_hidden() {
        let mut items = vec![
            mk_item(
                "c1",
                "https://github.com/Acme/API.git",
                "refs/heads/main",
                true,
            ),
            mk_item("c2", "https://github.com/acme/api", "refs/heads/main", true),
            mk_item(
                "c3",
                "https://github.com/acme/other.git",
                "refs/heads/main",
                true,
            ),
            mk_item(
                "c4",
                "https://github.com/acme/blocked.git",
                "refs/heads/main",
                false,
            ),
        ];
        assert_eq!(mark_duplicate_destinations(&mut items), 2);
        assert_eq!(items[0].status, BulkItemStatus::DuplicateDestination);
        assert!(items[0].plan.is_none());
        assert_eq!(items[1].status, BulkItemStatus::DuplicateDestination);
        assert!(items[1].plan.is_none());
        assert_eq!(items[2].status, BulkItemStatus::Eligible);

        let batch = BulkBatchRecord {
            batch_id: "b1".to_owned(),
            created_at: Timestamp::now(),
            updated_at: Timestamp::now(),
            status: BulkBatchStatus::Previewed,
            items,
        };
        assert_eq!(batch.eligible_count(), 1);
        assert!(batch.can_confirm());

        let selected = HashSet::from(["c1".to_owned(), "c2".to_owned(), "c3".to_owned()]);
        let visible = HashSet::from(["c1".to_owned()]);
        assert_eq!(hidden_selection_count(&selected, &visible), 2);
    }

    #[test]
    fn batch_with_only_blocked_rows_cannot_confirm() {
        let batch = BulkBatchRecord {
            batch_id: "b2".to_owned(),
            created_at: Timestamp::now(),
            updated_at: Timestamp::now(),
            status: BulkBatchStatus::Previewed,
            items: vec![mk_item(
                "c1",
                "https://github.com/acme/a.git",
                "refs/heads/main",
                false,
            )],
        };
        assert!(!batch.can_confirm());
        assert_eq!(batch.summary().blocked, 1);
    }
}
