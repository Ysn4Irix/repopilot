use repopilot_domain::sync::SyncState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Dashboard,
    Activity,
    Operations,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKey {
    All,
    Ahead,
    Diverged,
    Modified,
    Stale,
    Attention,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockTab {
    Detail,
    Activity,
    Operations,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewDataState {
    Normal,
    Empty,
    Loading,
    Offline,
}

#[derive(Debug, Clone)]
pub struct DashboardRow {
    pub id: String,
    pub owner: String,
    pub repo: String,
    pub branch: String,
    pub upstream: String,
    pub path: String,
    pub remote_url: String,
    pub working_tree_label: String,
    pub is_modified: bool,
    pub sync_state: SyncState,
    pub sync_label: String,
    pub latest_commit: String,
    pub recent_tag: String,
    pub has_new_tag: bool,
    pub last_checked: String,
    pub action_label: String,
    pub can_review_push: bool,
    pub old_oid: String,
    pub new_oid: String,
    pub outgoing_subjects: Vec<String>,
    pub detail_note: String,
}

#[derive(Debug, Clone)]
pub struct ActivityRow {
    pub kind: String,
    pub repo: String,
    pub ref_line: String,
    pub observed_at: String,
    pub unread: bool,
}

#[derive(Debug, Clone)]
pub struct OperationRow {
    pub repo: String,
    pub dest: String,
    pub summary: String,
    pub status: String,
    pub time: String,
}

/// Generates 500 synthetic rows for M0 virtualized table scrolling and Narrator checks.
pub fn sample_rows_for_m0(count: usize) -> Vec<DashboardRow> {
    let mut rows = vec![
        DashboardRow {
            id: "api-main".to_owned(),
            owner: "acme".to_owned(),
            repo: "api".to_owned(),
            branch: "main".to_owned(),
            upstream: "origin/main".to_owned(),
            path: "C:\\dev\\acme\\api".to_owned(),
            remote_url: "https://github.com/acme/api.git".to_owned(),
            working_tree_label: "2 modified files".to_owned(),
            is_modified: true,
            sync_state: SyncState::Ahead { ahead: 3 },
            sync_label: "3 ahead, 0 behind".to_owned(),
            latest_commit: "a91c4e2 Validate webhook signature length".to_owned(),
            recent_tag: "No new tags".to_owned(),
            has_new_tag: false,
            last_checked: "2 min ago".to_owned(),
            action_label: "Review 3 commits".to_owned(),
            can_review_push: true,
            old_oid: "7f41d0a883c2".to_owned(),
            new_oid: "a91c4e2d54b8".to_owned(),
            outgoing_subjects: vec![
                "a91c4e2 Validate webhook signature length".to_owned(),
                "51be809 Return typed error on missing header".to_owned(),
                "2c9f114 Add boundary test for empty payload".to_owned(),
            ],
            detail_note: "Modified files remain local and are excluded from this push.".to_owned(),
        },
        DashboardRow {
            id: "docs-release".to_owned(),
            owner: "acme".to_owned(),
            repo: "docs".to_owned(),
            branch: "release".to_owned(),
            upstream: "origin/release".to_owned(),
            path: "C:\\dev\\acme\\docs".to_owned(),
            remote_url: "https://github.com/acme/docs.git".to_owned(),
            working_tree_label: "Clean".to_owned(),
            is_modified: false,
            sync_state: SyncState::Diverged {
                ahead: 1,
                behind: 2,
            },
            sync_label: "1 ahead, 2 behind".to_owned(),
            latest_commit: "d4e0b19 Clarify token scopes".to_owned(),
            recent_tag: "No new tags".to_owned(),
            has_new_tag: false,
            last_checked: "5 min ago".to_owned(),
            action_label: "Compare histories".to_owned(),
            can_review_push: false,
            old_oid: "881b0c41e2f1".to_owned(),
            new_oid: "d4e0b192a00c".to_owned(),
            outgoing_subjects: Vec::new(),
            detail_note: "Publishing blocked: branch has diverged from origin/release.".to_owned(),
        },
        DashboardRow {
            id: "tools-main".to_owned(),
            owner: "acme".to_owned(),
            repo: "tools".to_owned(),
            branch: "main".to_owned(),
            upstream: "origin/main".to_owned(),
            path: "C:\\dev\\acme\\tools".to_owned(),
            remote_url: "https://github.com/acme/tools.git".to_owned(),
            working_tree_label: "Clean".to_owned(),
            is_modified: false,
            sync_state: SyncState::Stale,
            sync_label: "Stale check".to_owned(),
            latest_commit: "11f8a2c Pin archive checksum helper".to_owned(),
            recent_tag: "No new tags".to_owned(),
            has_new_tag: false,
            last_checked: "Yesterday".to_owned(),
            action_label: "Refresh first".to_owned(),
            can_review_push: false,
            old_oid: "unknown".to_owned(),
            new_oid: "11f8a2c44e90".to_owned(),
            outgoing_subjects: Vec::new(),
            detail_note: "Refresh remote state before reviewing a push.".to_owned(),
        },
        DashboardRow {
            id: "library-default".to_owned(),
            owner: "oss-org".to_owned(),
            repo: "library".to_owned(),
            branch: "default branch".to_owned(),
            upstream: "No local checkout".to_owned(),
            path: "Remote only".to_owned(),
            remote_url: "https://github.com/oss-org/library.git".to_owned(),
            working_tree_label: "Remote only".to_owned(),
            is_modified: false,
            sync_state: SyncState::Synced,
            sync_label: "Monitoring remote".to_owned(),
            latest_commit: "c3a7d10 Fix slice boundary check".to_owned(),
            recent_tag: "v2.4.0 detected today".to_owned(),
            has_new_tag: true,
            last_checked: "4 min ago".to_owned(),
            action_label: "Inspect tag".to_owned(),
            can_review_push: false,
            old_oid: "n/a".to_owned(),
            new_oid: "c3a7d10ff12a".to_owned(),
            outgoing_subjects: Vec::new(),
            detail_note: "Tag v2.4.0 detected after baseline without a local checkout.".to_owned(),
        },
        DashboardRow {
            id: "client-detached".to_owned(),
            owner: "acme".to_owned(),
            repo: "client".to_owned(),
            branch: "detached HEAD".to_owned(),
            upstream: "No upstream".to_owned(),
            path: "C:\\dev\\acme\\client".to_owned(),
            remote_url: "https://github.com/acme/client.git".to_owned(),
            working_tree_label: "Clean".to_owned(),
            is_modified: false,
            sync_state: SyncState::DetachedHead,
            sync_label: "No branch selected".to_owned(),
            latest_commit: "9e2b004 Check DPI font scaling".to_owned(),
            recent_tag: "No new tags".to_owned(),
            has_new_tag: false,
            last_checked: "9 min ago".to_owned(),
            action_label: "Open checkout".to_owned(),
            can_review_push: false,
            old_oid: "n/a".to_owned(),
            new_oid: "9e2b004bc3d1".to_owned(),
            outgoing_subjects: Vec::new(),
            detail_note: "Publishing blocked: checkout is on a detached HEAD.".to_owned(),
        },
    ];

    for idx in rows.len()..count {
        rows.push(DashboardRow {
            id: format!("fixture-{idx}"),
            owner: "sample-org".to_owned(),
            repo: format!("service-{idx:03}"),
            branch: "main".to_owned(),
            upstream: "origin/main".to_owned(),
            path: format!("C:\\dev\\sample-org\\service-{idx:03}"),
            remote_url: format!("https://github.com/sample-org/service-{idx:03}.git"),
            working_tree_label: "Clean".to_owned(),
            is_modified: false,
            sync_state: SyncState::Synced,
            sync_label: "Synced".to_owned(),
            latest_commit: format!("{idx:07x} Sample baseline commit"),
            recent_tag: "No new tags".to_owned(),
            has_new_tag: false,
            last_checked: "10 min ago".to_owned(),
            action_label: "Inspect".to_owned(),
            can_review_push: false,
            old_oid: format!("{idx:012x}"),
            new_oid: format!("{idx:012x}"),
            outgoing_subjects: Vec::new(),
            detail_note: "Synthetic row for M0 virtualized table benchmarking.".to_owned(),
        });
    }
    rows
}

pub fn sample_activity() -> Vec<ActivityRow> {
    vec![
        ActivityRow {
            kind: "Tag added".to_owned(),
            repo: "oss-org/library".to_owned(),
            ref_line: "refs/tags/v2.4.0 -> c3a7d10".to_owned(),
            observed_at: "Today 16:45 UTC".to_owned(),
            unread: true,
        },
        ActivityRow {
            kind: "Commit observed".to_owned(),
            repo: "acme/docs".to_owned(),
            ref_line: "refs/heads/release -> e8f1a04".to_owned(),
            observed_at: "Today 15:10 UTC".to_owned(),
            unread: true,
        },
    ]
}

pub fn sample_operations() -> Vec<OperationRow> {
    vec![OperationRow {
        repo: "sample-org/service-005".to_owned(),
        dest: "origin/main".to_owned(),
        summary: "M0 baseline check complete".to_owned(),
        status: "Verified".to_owned(),
        time: "1 min ago".to_owned(),
    }]
}
