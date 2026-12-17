use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::identity::{CheckoutId, RemoteTransport, RepoIdentity};
use crate::sync::SyncState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PushBlocker {
    ReadOnlyConnection,
    ArchivedRepository,
    UnsupportedTransport(RemoteTransport),
    EmbeddedCredentialsInUrl,
    MismatchedPushDestination,
    MultiplePushTargets,
    RepositoryInActiveOperation,
    HasConflicts,
    PrePushHookDetected,
    LfsRequired,
    NotEligibleSyncState,
    UnsupportedRepositoryKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushEligibilityInput {
    pub sync_state: SyncState,
    pub connection_can_write: bool,
    pub repo_archived: bool,
    pub transport: RemoteTransport,
    pub has_embedded_credentials: bool,
    pub destination_matches_linked_repo: bool,
    pub push_target_count: usize,
    pub active_git_operation: bool,
    pub has_conflicts: bool,
    pub has_pre_push_hook: bool,
    pub requires_lfs: bool,
    pub is_bare_or_submodule: bool,
}

pub fn check_push_eligibility(input: &PushEligibilityInput) -> Result<(), Vec<PushBlocker>> {
    let mut blockers = Vec::new();
    if input.is_bare_or_submodule {
        blockers.push(PushBlocker::UnsupportedRepositoryKind);
    }
    if !input.connection_can_write {
        blockers.push(PushBlocker::ReadOnlyConnection);
    }
    if input.repo_archived {
        blockers.push(PushBlocker::ArchivedRepository);
    }
    if input.transport != RemoteTransport::Https {
        blockers.push(PushBlocker::UnsupportedTransport(input.transport));
    }
    if input.has_embedded_credentials {
        blockers.push(PushBlocker::EmbeddedCredentialsInUrl);
    }
    if !input.destination_matches_linked_repo {
        blockers.push(PushBlocker::MismatchedPushDestination);
    }
    if input.push_target_count != 1 {
        blockers.push(PushBlocker::MultiplePushTargets);
    }
    if input.active_git_operation {
        blockers.push(PushBlocker::RepositoryInActiveOperation);
    }
    if input.has_conflicts {
        blockers.push(PushBlocker::HasConflicts);
    }
    if input.has_pre_push_hook {
        blockers.push(PushBlocker::PrePushHookDetected);
    }
    if input.requires_lfs {
        blockers.push(PushBlocker::LfsRequired);
    }
    if !matches!(input.sync_state, SyncState::Ahead { ahead } if ahead > 0) {
        blockers.push(PushBlocker::NotEligibleSyncState);
    }

    if blockers.is_empty() {
        Ok(())
    } else {
        Err(blockers)
    }
}

/// Immutable preview created before confirmation and consumed once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushPlan {
    pub preview_id: String,
    pub connection_id: String,
    pub account_login: String,
    pub repo: RepoIdentity,
    pub checkout_id: CheckoutId,
    pub source_ref: String,
    pub proposed_commit_oid: String,
    pub destination_url: String,
    pub destination_ref: String,
    pub expected_old_remote_oid: String,
    pub outgoing_commit_count: usize,
    pub excluded_dirty_files: usize,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OperationPhase {
    Previewed,
    InFlightPersisted,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PushOutcome {
    Verified { verified_oid: String },
    Rejected { sanitized_reason: String },
    ChangedSinceReview { reason: String },
    OutcomeUnknown { reason: String },
    Canceled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationRecord {
    pub operation_id: String,
    pub checkout_id: CheckoutId,
    pub sanitized_destination: String,
    pub destination_ref: String,
    pub expected_old_oid: String,
    pub proposed_new_oid: String,
    pub phase: OperationPhase,
    pub outcome: Option<PushOutcome>,
    pub updated_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eligible_input() -> PushEligibilityInput {
        PushEligibilityInput {
            sync_state: SyncState::Ahead { ahead: 3 },
            connection_can_write: true,
            repo_archived: false,
            transport: RemoteTransport::Https,
            has_embedded_credentials: false,
            destination_matches_linked_repo: true,
            push_target_count: 1,
            active_git_operation: false,
            has_conflicts: false,
            has_pre_push_hook: false,
            requires_lfs: false,
            is_bare_or_submodule: false,
        }
    }

    #[test]
    fn permits_single_clean_https_ahead_branch() {
        assert_eq!(check_push_eligibility(&eligible_input()), Ok(()));
    }

    #[test]
    fn blocks_ssh_hooks_lfs_and_mismatched_urls() {
        let mut inp = eligible_input();
        inp.transport = RemoteTransport::Ssh;
        inp.has_pre_push_hook = true;
        inp.requires_lfs = true;
        inp.destination_matches_linked_repo = false;
        let Err(blockers) = check_push_eligibility(&inp) else {
            panic!("expected blockers");
        };
        assert!(blockers.contains(&PushBlocker::UnsupportedTransport(RemoteTransport::Ssh)));
        assert!(blockers.contains(&PushBlocker::PrePushHookDetected));
        assert!(blockers.contains(&PushBlocker::LfsRequired));
        assert!(blockers.contains(&PushBlocker::MismatchedPushDestination));
    }
}
