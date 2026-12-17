use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkingTreeCounts {
    pub staged: usize,
    pub unstaged: usize,
    pub untracked: usize,
    pub conflicted: usize,
}

impl WorkingTreeCounts {
    pub fn total_dirty(&self) -> usize {
        self.staged + self.unstaged + self.untracked + self.conflicted
    }

    pub fn is_clean(&self) -> bool {
        self.total_dirty() == 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncState {
    Synced,
    Ahead { ahead: usize },
    Behind { behind: usize },
    Diverged { ahead: usize, behind: usize },
    UnbornBranch,
    DetachedHead,
    NoUpstream,
    UpstreamMissing,
    UnknownAncestry { reason: UnknownAncestryReason },
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnknownAncestryReason {
    ShallowBoundary,
    NoCommonHistory,
    MissingObjects,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphComparisonInput {
    pub is_unborn: bool,
    pub is_detached: bool,
    pub has_upstream: bool,
    pub upstream_exists_on_remote: bool,
    pub ancestry_known: bool,
    pub unknown_reason: Option<UnknownAncestryReason>,
    pub ahead: usize,
    pub behind: usize,
    pub remote_check_fresh: bool,
}

/// Classifies local-vs-upstream synchronization strictly from commit-graph reachability.
pub fn classify_sync(input: &GraphComparisonInput) -> SyncState {
    if input.is_unborn {
        return SyncState::UnbornBranch;
    }
    if input.is_detached {
        return SyncState::DetachedHead;
    }
    if !input.has_upstream {
        return SyncState::NoUpstream;
    }
    if !input.remote_check_fresh {
        return SyncState::Stale;
    }
    if !input.upstream_exists_on_remote {
        return SyncState::UpstreamMissing;
    }
    if !input.ancestry_known {
        return SyncState::UnknownAncestry {
            reason: input
                .unknown_reason
                .unwrap_or(UnknownAncestryReason::NoCommonHistory),
        };
    }

    match (input.ahead, input.behind) {
        (0, 0) => SyncState::Synced,
        (a, 0) => SyncState::Ahead { ahead: a },
        (0, b) => SyncState::Behind { behind: b },
        (a, b) => SyncState::Diverged {
            ahead: a,
            behind: b,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input() -> GraphComparisonInput {
        GraphComparisonInput {
            is_unborn: false,
            is_detached: false,
            has_upstream: true,
            upstream_exists_on_remote: true,
            ancestry_known: true,
            unknown_reason: None,
            ahead: 0,
            behind: 0,
            remote_check_fresh: true,
        }
    }

    #[test]
    fn classifies_graph_states() {
        assert_eq!(classify_sync(&base_input()), SyncState::Synced);

        let mut ahead = base_input();
        ahead.ahead = 3;
        assert_eq!(classify_sync(&ahead), SyncState::Ahead { ahead: 3 });

        let mut behind = base_input();
        behind.behind = 2;
        assert_eq!(classify_sync(&behind), SyncState::Behind { behind: 2 });

        let mut diverged = base_input();
        diverged.ahead = 1;
        diverged.behind = 2;
        assert_eq!(
            classify_sync(&diverged),
            SyncState::Diverged {
                ahead: 1,
                behind: 2
            }
        );

        let mut missing = base_input();
        missing.upstream_exists_on_remote = false;
        assert_eq!(classify_sync(&missing), SyncState::UpstreamMissing);

        let mut detached = base_input();
        detached.is_detached = true;
        assert_eq!(classify_sync(&detached), SyncState::DetachedHead);

        let mut shallow = base_input();
        shallow.ancestry_known = false;
        shallow.unknown_reason = Some(UnknownAncestryReason::ShallowBoundary);
        assert_eq!(
            classify_sync(&shallow),
            SyncState::UnknownAncestry {
                reason: UnknownAncestryReason::ShallowBoundary
            }
        );
    }

    #[test]
    fn stale_check_blocks_assuming_synced() {
        let mut stale = base_input();
        stale.remote_check_fresh = false;
        assert_eq!(classify_sync(&stale), SyncState::Stale);
    }
}
