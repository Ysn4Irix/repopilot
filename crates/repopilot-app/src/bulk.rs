use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use repopilot_domain::bulk::{
    BulkBatchRecord, BulkBatchStatus, BulkItemStatus, mark_duplicate_destinations,
};
use repopilot_domain::push::{PushOutcome, PushPlan};

use crate::ports::{ClockPort, OperationStorePort, PushTransportPort};
use crate::publishing::PushCoordinator;

/// Coordinates immutable selective sequential bulk pushes (BULK-01 to BULK-04).
#[derive(Debug, Default)]
pub struct BulkPushCoordinator {
    pending_batches: HashMap<String, BulkBatchRecord>,
}

impl BulkPushCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_batch(&mut self, mut batch: BulkBatchRecord) -> BulkBatchRecord {
        mark_duplicate_destinations(&mut batch.items);
        self.pending_batches
            .insert(batch.batch_id.clone(), batch.clone());
        batch
    }

    pub fn get_batch(&self, batch_id: &str) -> Option<&BulkBatchRecord> {
        self.pending_batches.get(batch_id)
    }

    pub fn cancel_batch(&mut self, batch_id: &str) -> Option<BulkBatchRecord> {
        let mut batch = self.pending_batches.remove(batch_id)?;
        for item in &mut batch.items {
            if item.status.is_eligible() {
                item.status = BulkItemStatus::Canceled;
            }
        }
        batch.status = BulkBatchStatus::Stopped;
        Some(batch)
    }

    /// Consumes a previewed batch once and executes eligible items sequentially (one at a time).
    /// Pauses on uncertain outcome or shared credential failure; Stop cancels unsent items only.
    pub fn execute_sequential<F, T>(
        &mut self,
        batch_id: &str,
        stop_flag: &AtomicBool,
        mut make_transport: F,
        store: &dyn OperationStorePort,
        clock: &dyn ClockPort,
        mut on_progress: impl FnMut(&BulkBatchRecord),
    ) -> Option<BulkBatchRecord>
    where
        F: FnMut(&PushPlan) -> Option<T>,
        T: PushTransportPort,
    {
        let mut batch = self.pending_batches.remove(batch_id)?;
        if !batch.can_confirm() {
            return Some(batch);
        }
        batch.status = BulkBatchStatus::Running;
        batch.updated_at = clock.now_utc();
        on_progress(&batch);

        let mut paused_reason: Option<String> = None;
        let mut stopped = false;

        for idx in 0..batch.items.len() {
            if !batch.items[idx].status.is_eligible() {
                continue;
            }
            if stop_flag.load(Ordering::Relaxed) {
                stopped = true;
                batch.items[idx].status = BulkItemStatus::Canceled;
                continue;
            }
            if paused_reason.is_some() {
                continue;
            }

            let Some(plan) = batch.items[idx].plan.clone() else {
                batch.items[idx].status = BulkItemStatus::Skipped {
                    reason: "Missing immutable push preview.".to_owned(),
                };
                continue;
            };
            let Some(transport) = make_transport(&plan) else {
                batch.items[idx].status = BulkItemStatus::Skipped {
                    reason: "Connection or credential unavailable.".to_owned(),
                };
                paused_reason = Some("Credential unavailable for batch.".to_owned());
                continue;
            };

            let mut single = PushCoordinator::new();
            single.register_preview(plan.clone());
            let outcome = single.confirm_and_execute(&plan.preview_id, &transport, store, clock);
            batch.updated_at = clock.now_utc();
            match outcome {
                PushOutcome::Verified { verified_oid } => {
                    batch.items[idx].status = BulkItemStatus::Verified { verified_oid };
                }
                PushOutcome::Rejected { sanitized_reason } => {
                    let lower = sanitized_reason.to_ascii_lowercase();
                    if lower.contains("401")
                        || lower.contains("authentication")
                        || lower.contains("unauthorized")
                    {
                        paused_reason =
                            Some(format!("Shared credential failure: {sanitized_reason}"));
                    }
                    batch.items[idx].status = BulkItemStatus::Rejected { sanitized_reason };
                }
                PushOutcome::ChangedSinceReview { reason } => {
                    batch.items[idx].status = BulkItemStatus::Skipped { reason };
                }
                PushOutcome::OutcomeUnknown { reason } => {
                    paused_reason = Some(format!("Uncertain outcome: {reason}"));
                    batch.items[idx].status = BulkItemStatus::OutcomeUnknown { reason };
                }
                PushOutcome::Canceled => {
                    batch.items[idx].status = BulkItemStatus::Canceled;
                }
            }
            on_progress(&batch);
        }

        batch.status = if let Some(reason) = paused_reason {
            BulkBatchStatus::Paused { reason }
        } else if stopped {
            BulkBatchStatus::Stopped
        } else {
            BulkBatchStatus::Completed
        };
        batch.updated_at = clock.now_utc();
        on_progress(&batch);
        Some(batch)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use jiff::Timestamp;
    use repopilot_domain::activity::ActivityEvent;
    use repopilot_domain::bulk::BulkPushItem;
    use repopilot_domain::identity::{CheckoutId, RepoIdentity};
    use repopilot_domain::push::OperationRecord;

    use super::*;
    use crate::ports::{PortError, PushPrecheckSnapshot, TransportPushResult};

    struct FixedClock(Timestamp);
    impl ClockPort for FixedClock {
        fn now_utc(&self) -> Timestamp {
            self.0
        }
    }

    struct MemStore;
    impl OperationStorePort for MemStore {
        fn save_operation(&self, _record: &OperationRecord) -> Result<(), PortError> {
            Ok(())
        }
        fn commit_snapshot_and_events(
            &self,
            _k: &str,
            _b: &[u8],
            _e: &[ActivityEvent],
        ) -> Result<(), PortError> {
            Ok(())
        }
    }

    struct ItemTransport {
        live_remote_oid: String,
        result: TransportPushResult,
        post_oid: Option<String>,
        writes: Arc<Mutex<usize>>,
        stop_after_send: Option<Arc<AtomicBool>>,
    }

    impl PushTransportPort for ItemTransport {
        fn inspect_live_state(&self, plan: &PushPlan) -> Result<PushPrecheckSnapshot, PortError> {
            Ok(PushPrecheckSnapshot {
                connection_id: plan.connection_id.clone(),
                source_ref: plan.source_ref.clone(),
                local_tip_oid: plan.proposed_commit_oid.clone(),
                destination_url: plan.destination_url.clone(),
                destination_ref: plan.destination_ref.clone(),
                remote_tip_oid: self.live_remote_oid.clone(),
            })
        }
        fn execute_single_branch_push(&self, _plan: &PushPlan) -> TransportPushResult {
            if let Ok(mut w) = self.writes.lock() {
                *w += 1;
            }
            if let Some(flag) = &self.stop_after_send {
                flag.store(true, Ordering::Relaxed);
            }
            self.result.clone()
        }
        fn read_remote_ref_oid(&self, _u: &str, _r: &str) -> Result<Option<String>, PortError> {
            Ok(self.post_oid.clone())
        }
    }

    fn item(id: &str, repo_id: u64, eligible: bool) -> BulkPushItem {
        let url = format!("https://github.com/acme/repo-{repo_id}.git");
        let plan = eligible.then(|| PushPlan {
            preview_id: format!("pv-{id}"),
            connection_id: "gh-1".to_owned(),
            account_login: "dev".to_owned(),
            repo: RepoIdentity::github_com(repo_id),
            checkout_id: CheckoutId(id.to_owned()),
            source_ref: "refs/heads/main".to_owned(),
            proposed_commit_oid: format!("new-{id}"),
            destination_url: url.clone(),
            destination_ref: "refs/heads/main".to_owned(),
            expected_old_remote_oid: format!("old-{id}"),
            outgoing_commit_count: 1,
            excluded_dirty_files: 0,
            created_at: Timestamp::now(),
        });
        BulkPushItem {
            checkout_id: id.to_owned(),
            repo_full_name: format!("acme/repo-{repo_id}"),
            destination_url: url,
            destination_ref: "refs/heads/main".to_owned(),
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
    fn t15_bulk_five_repo_acceptance_example() {
        // PRD section 8 acceptance example:
        // 5 checkouts: 2 succeed, 1 diverged (blocked/skipped pre-send), 1 rejected by policy,
        // 1 changed after review (skipped pre-send) -> exactly 3 write attempts contact the server.
        let now = Timestamp::now();
        let writes = Arc::new(Mutex::new(0));
        let mut coord = BulkPushCoordinator::new();
        coord.register_batch(BulkBatchRecord {
            batch_id: "batch-5".to_owned(),
            created_at: now,
            updated_at: now,
            status: BulkBatchStatus::Previewed,
            items: vec![
                item("ok1", 1, true),
                item("ok2", 2, true),
                item("div", 3, false),
                item("rej", 4, true),
                item("drift", 5, true),
            ],
        });

        let stop = AtomicBool::new(false);
        let result = coord
            .execute_sequential(
                "batch-5",
                &stop,
                |plan| {
                    let id = plan.checkout_id.0.as_str();
                    let (live_remote, res, post) = match id {
                        "ok1" | "ok2" => (
                            plan.expected_old_remote_oid.clone(),
                            TransportPushResult::ServerAccepted,
                            Some(plan.proposed_commit_oid.clone()),
                        ),
                        "rej" => (
                            plan.expected_old_remote_oid.clone(),
                            TransportPushResult::ServerRejected {
                                sanitized_reason: "branch protection required PR".to_owned(),
                            },
                            None,
                        ),
                        _ => (
                            "moved-remote".to_owned(),
                            TransportPushResult::ServerAccepted,
                            None,
                        ),
                    };
                    Some(ItemTransport {
                        live_remote_oid: live_remote,
                        result: res,
                        post_oid: post,
                        writes: writes.clone(),
                        stop_after_send: None,
                    })
                },
                &MemStore,
                &FixedClock(now),
                |_| {},
            )
            .unwrap_or_else(|| panic!("expected batch result"));

        let summary = result.summary();
        assert_eq!(result.status, BulkBatchStatus::Completed);
        assert_eq!(summary.verified, 2);
        assert_eq!(summary.rejected, 1);
        assert_eq!(summary.skipped, 1);
        assert_eq!(summary.blocked, 1);
        assert_eq!(writes.lock().map(|g| *g).unwrap_or(99), 3);
    }

    #[test]
    fn t16_bulk_duplicate_stop_and_pause_on_unknown() {
        let now = Timestamp::now();
        let writes = Arc::new(Mutex::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let mut coord = BulkPushCoordinator::new();
        coord.register_batch(BulkBatchRecord {
            batch_id: "batch-stop".to_owned(),
            created_at: now,
            updated_at: now,
            status: BulkBatchStatus::Previewed,
            items: vec![item("a", 1, true), item("b", 2, true)],
        });
        let stop_clone = stop.clone();
        let stopped = coord
            .execute_sequential(
                "batch-stop",
                &stop,
                |plan| {
                    Some(ItemTransport {
                        live_remote_oid: plan.expected_old_remote_oid.clone(),
                        result: TransportPushResult::ServerAccepted,
                        post_oid: Some(plan.proposed_commit_oid.clone()),
                        writes: writes.clone(),
                        stop_after_send: Some(stop_clone.clone()),
                    })
                },
                &MemStore,
                &FixedClock(now),
                |_| {},
            )
            .unwrap_or_else(|| panic!("expected stopped batch"));
        assert_eq!(stopped.status, BulkBatchStatus::Stopped);
        assert_eq!(stopped.summary().verified, 1);
        assert_eq!(stopped.summary().canceled, 1);

        // Pause on OutcomeUnknown leaves remaining eligible item untouched.
        let mut coord2 = BulkPushCoordinator::new();
        coord2.register_batch(BulkBatchRecord {
            batch_id: "batch-unk".to_owned(),
            created_at: now,
            updated_at: now,
            status: BulkBatchStatus::Previewed,
            items: vec![item("u1", 10, true), item("u2", 11, true)],
        });
        let stop2 = AtomicBool::new(false);
        let paused = coord2
            .execute_sequential(
                "batch-unk",
                &stop2,
                |plan| {
                    Some(ItemTransport {
                        live_remote_oid: plan.expected_old_remote_oid.clone(),
                        result: TransportPushResult::ConnectionLostAfterSend {
                            reason: "socket closed".to_owned(),
                        },
                        post_oid: None,
                        writes: writes.clone(),
                        stop_after_send: None,
                    })
                },
                &MemStore,
                &FixedClock(now),
                |_| {},
            )
            .unwrap_or_else(|| panic!("expected paused batch"));
        assert!(matches!(paused.status, BulkBatchStatus::Paused { .. }));
        assert_eq!(paused.summary().unknown, 1);
        assert_eq!(paused.items[1].status, BulkItemStatus::Eligible);
    }
}
