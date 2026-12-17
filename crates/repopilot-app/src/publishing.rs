use std::collections::HashMap;

use repopilot_domain::push::{OperationPhase, OperationRecord, PushOutcome, PushPlan};

use crate::ports::{ClockPort, OperationStorePort, PushTransportPort};

/// Manages immutable push previews so each approved plan can be consumed at most once.
#[derive(Debug, Default)]
pub struct PushCoordinator {
    pending_previews: HashMap<String, PushPlan>,
}

impl PushCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_preview(&mut self, plan: PushPlan) {
        self.pending_previews.insert(plan.preview_id.clone(), plan);
    }

    pub fn get_preview(&self, preview_id: &str) -> Option<&PushPlan> {
        self.pending_previews.get(preview_id)
    }

    pub fn cancel_preview(&mut self, preview_id: &str) -> Option<PushOutcome> {
        self.pending_previews
            .remove(preview_id)
            .map(|_| PushOutcome::Canceled)
    }

    /// Consumes the preview once, persists in-flight intent before sending, and verifies the remote ref.
    pub fn confirm_and_execute(
        &mut self,
        preview_id: &str,
        transport: &dyn PushTransportPort,
        store: &dyn OperationStorePort,
        clock: &dyn ClockPort,
    ) -> PushOutcome {
        let Some(plan) = self.pending_previews.remove(preview_id) else {
            return PushOutcome::ChangedSinceReview {
                reason: "Preview was already consumed or canceled.".to_owned(),
            };
        };

        let live = match transport.inspect_live_state(&plan) {
            Ok(state) => state,
            Err(err) => {
                return PushOutcome::ChangedSinceReview {
                    reason: format!("Unable to verify live state before sending: {err}"),
                };
            }
        };

        if let Some(mismatch) = detect_plan_drift(&plan, &live) {
            return PushOutcome::ChangedSinceReview { reason: mismatch };
        }

        let op_id = format!("op-{}", plan.preview_id);
        let in_flight = OperationRecord {
            operation_id: op_id.clone(),
            checkout_id: plan.checkout_id.clone(),
            sanitized_destination: plan.destination_url.clone(),
            destination_ref: plan.destination_ref.clone(),
            expected_old_oid: plan.expected_old_remote_oid.clone(),
            proposed_new_oid: plan.proposed_commit_oid.clone(),
            phase: OperationPhase::InFlightPersisted,
            outcome: None,
            updated_at: clock.now_utc(),
        };
        if let Err(err) = store.save_operation(&in_flight) {
            return PushOutcome::ChangedSinceReview {
                reason: format!("Could not persist push intent prior to transmission: {err}"),
            };
        }

        let outcome = match transport.execute_single_branch_push(&plan) {
            crate::ports::TransportPushResult::ServerRejected { sanitized_reason } => {
                PushOutcome::Rejected { sanitized_reason }
            }
            crate::ports::TransportPushResult::NegotiationAborted { reason } => {
                PushOutcome::ChangedSinceReview { reason }
            }
            crate::ports::TransportPushResult::ConnectionLostAfterSend { reason } => {
                PushOutcome::OutcomeUnknown { reason }
            }
            crate::ports::TransportPushResult::ServerAccepted => {
                match transport.read_remote_ref_oid(&plan.destination_url, &plan.destination_ref) {
                    Ok(Some(remote_oid)) if remote_oid == plan.proposed_commit_oid => {
                        PushOutcome::Verified {
                            verified_oid: remote_oid,
                        }
                    }
                    Ok(Some(other_oid)) => PushOutcome::OutcomeUnknown {
                        reason: format!(
                            "Remote ref moved to {other_oid} instead of reviewed commit {}; refresh to verify.",
                            plan.proposed_commit_oid
                        ),
                    },
                    Ok(None) => PushOutcome::OutcomeUnknown {
                        reason: "Destination ref was missing during post-push verification."
                            .to_owned(),
                    },
                    Err(err) => PushOutcome::OutcomeUnknown {
                        reason: format!("Post-push verification failed: {err}"),
                    },
                }
            }
        };

        let completed = OperationRecord {
            phase: OperationPhase::Completed,
            outcome: Some(outcome.clone()),
            updated_at: clock.now_utc(),
            ..in_flight
        };
        let _ = store.save_operation(&completed);
        outcome
    }
}

fn detect_plan_drift(plan: &PushPlan, live: &crate::ports::PushPrecheckSnapshot) -> Option<String> {
    if plan.connection_id != live.connection_id {
        return Some("Selected account connection changed since review.".to_owned());
    }
    if plan.source_ref != live.source_ref || plan.proposed_commit_oid != live.local_tip_oid {
        return Some("Local branch or commit tip changed since review.".to_owned());
    }
    if plan.destination_url != live.destination_url || plan.destination_ref != live.destination_ref
    {
        return Some("Push destination URL or target ref changed since review.".to_owned());
    }
    if plan.expected_old_remote_oid != live.remote_tip_oid {
        return Some("Remote branch tip changed since review.".to_owned());
    }
    None
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use chrono::{DateTime, Utc};
    use repopilot_domain::activity::ActivityEvent;
    use repopilot_domain::identity::{CheckoutId, RepoIdentity};

    use super::*;
    use crate::ports::{PortError, PushPrecheckSnapshot, TransportPushResult};

    struct FixedClock(DateTime<Utc>);
    impl ClockPort for FixedClock {
        fn now_utc(&self) -> DateTime<Utc> {
            self.0
        }
    }

    struct MemStore(Arc<Mutex<Vec<OperationRecord>>>);
    impl OperationStorePort for MemStore {
        fn save_operation(&self, record: &OperationRecord) -> Result<(), PortError> {
            if let Ok(mut guard) = self.0.lock() {
                guard.push(record.clone());
            }
            Ok(())
        }
        fn commit_snapshot_and_events(
            &self,
            _key: &str,
            _bytes: &[u8],
            _events: &[ActivityEvent],
        ) -> Result<(), PortError> {
            Ok(())
        }
    }

    struct StubTransport {
        live: PushPrecheckSnapshot,
        result: TransportPushResult,
        post_oid: Option<String>,
        send_count: Arc<Mutex<usize>>,
    }
    impl PushTransportPort for StubTransport {
        fn inspect_live_state(&self, _plan: &PushPlan) -> Result<PushPrecheckSnapshot, PortError> {
            Ok(self.live.clone())
        }
        fn execute_single_branch_push(&self, _plan: &PushPlan) -> TransportPushResult {
            if let Ok(mut c) = self.send_count.lock() {
                *c += 1;
            }
            self.result.clone()
        }
        fn read_remote_ref_oid(&self, _url: &str, _ref: &str) -> Result<Option<String>, PortError> {
            Ok(self.post_oid.clone())
        }
    }

    fn sample_plan(now: DateTime<Utc>) -> PushPlan {
        PushPlan {
            preview_id: "prev-1".to_owned(),
            connection_id: "conn-1".to_owned(),
            account_login: "maintainer".to_owned(),
            repo: RepoIdentity::github_com(1),
            checkout_id: CheckoutId("chk-1".to_owned()),
            source_ref: "refs/heads/main".to_owned(),
            proposed_commit_oid: "new-oid".to_owned(),
            destination_url: "https://github.com/acme/api.git".to_owned(),
            destination_ref: "refs/heads/main".to_owned(),
            expected_old_remote_oid: "old-oid".to_owned(),
            outgoing_commit_count: 3,
            excluded_dirty_files: 2,
            created_at: now,
        }
    }

    #[test]
    fn consumes_preview_once_and_verifies_remote() {
        let now = Utc::now();
        let mut coord = PushCoordinator::new();
        coord.register_preview(sample_plan(now));
        let ops = Arc::new(Mutex::new(Vec::new()));
        let sends = Arc::new(Mutex::new(0));
        let transport = StubTransport {
            live: PushPrecheckSnapshot {
                connection_id: "conn-1".to_owned(),
                source_ref: "refs/heads/main".to_owned(),
                local_tip_oid: "new-oid".to_owned(),
                destination_url: "https://github.com/acme/api.git".to_owned(),
                destination_ref: "refs/heads/main".to_owned(),
                remote_tip_oid: "old-oid".to_owned(),
            },
            result: TransportPushResult::ServerAccepted,
            post_oid: Some("new-oid".to_owned()),
            send_count: sends.clone(),
        };

        let first = coord.confirm_and_execute(
            "prev-1",
            &transport,
            &MemStore(ops.clone()),
            &FixedClock(now),
        );
        assert_eq!(
            first,
            PushOutcome::Verified {
                verified_oid: "new-oid".to_owned()
            }
        );
        let second = coord.confirm_and_execute(
            "prev-1",
            &transport,
            &MemStore(ops.clone()),
            &FixedClock(now),
        );
        assert!(matches!(second, PushOutcome::ChangedSinceReview { .. }));
        assert_eq!(sends.lock().map(|g| *g).unwrap_or(99), 1);
        assert_eq!(ops.lock().map(|g| g.len()).unwrap_or(0), 2);
        assert_eq!(
            ops.lock()
                .ok()
                .and_then(|g| g.first().map(|r| r.phase.clone())),
            Some(OperationPhase::InFlightPersisted)
        );
    }

    #[test]
    fn drift_blocks_sending() {
        let now = Utc::now();
        let mut coord = PushCoordinator::new();
        coord.register_preview(sample_plan(now));
        let sends = Arc::new(Mutex::new(0));
        let transport = StubTransport {
            live: PushPrecheckSnapshot {
                connection_id: "conn-1".to_owned(),
                source_ref: "refs/heads/main".to_owned(),
                local_tip_oid: "new-oid".to_owned(),
                destination_url: "https://github.com/acme/api.git".to_owned(),
                destination_ref: "refs/heads/main".to_owned(),
                remote_tip_oid: "remote-moved".to_owned(),
            },
            result: TransportPushResult::ServerAccepted,
            post_oid: Some("new-oid".to_owned()),
            send_count: sends.clone(),
        };
        let outcome = coord.confirm_and_execute(
            "prev-1",
            &transport,
            &MemStore(Arc::new(Mutex::new(Vec::new()))),
            &FixedClock(now),
        );
        assert!(matches!(outcome, PushOutcome::ChangedSinceReview { .. }));
        assert_eq!(sends.lock().map(|g| *g).unwrap_or(99), 0);
    }
}
