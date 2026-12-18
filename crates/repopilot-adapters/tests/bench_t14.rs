use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use git2::{Repository, Signature};
use jiff::{SignedDuration, Timestamp};
use repopilot_adapters::redb_store::RedbStore;
use repopilot_adapters::scanner::inspect_checkout_path;
use repopilot_adapters::watcher::LocalCheckoutWatcher;
use repopilot_app::ports::{OperationStorePort, PreferencesStorePort};
use repopilot_domain::activity::{ActivityEvent, ActivityKind};
use repopilot_domain::checkout::{
    CheckoutKind, CheckoutRecord, FilterPreferences, SortDir, SortKey, compare_checkouts,
    matches_filters,
};
use repopilot_domain::identity::{CheckoutId, RemoteTransport, RepoIdentity, SharedGitDirId};
use repopilot_domain::monitoring::GitHubRepoRecord;
use repopilot_domain::push::{OperationPhase, OperationRecord};
use repopilot_domain::sync::{SyncState, WorkingTreeCounts};
use tempfile::tempdir;

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() as f64) * p).ceil() as usize;
    sorted[idx.saturating_sub(1).min(sorted.len() - 1)]
}

/// Reproducible T14 benchmark suite: 500 repos, 100 checkouts, 20,000 events, 30 interactive filter/sort runs.
/// Run with: `cargo test -p repopilot-adapters --release --test bench_t14 -- --ignored --nocapture`
#[test]
#[ignore = "T14 benchmark fixture; run explicitly in release mode"]
fn t14_benchmark_profile_and_integrity() {
    let tmp = tempdir().unwrap_or_else(|e| panic!("tempdir failed: {e}"));
    let db_path = tmp.path().join("t14-cache.redb");
    let now = Timestamp::now();

    let repos: Vec<GitHubRepoRecord> = (0..500u64)
        .map(|i| GitHubRepoRecord {
            identity: RepoIdentity::github_com(i + 1),
            connection_id: "gh-1".to_owned(),
            full_name: format!("acme/service-{i:03}"),
            owner: "acme".to_owned(),
            name: format!("service-{i:03}"),
            default_branch: "main".to_owned(),
            is_private: i % 3 == 0,
            is_archived: i % 25 == 0,
            is_fork: i % 10 == 0,
            monitored: true,
            is_favorite: i % 7 == 0,
            last_checked_at: Some(now),
            last_error: None,
            last_etag: Some(format!("\"etag-{i}\"")),
            latest_commit_oid: Some(format!("{i:040x}")),
            latest_commit_subject: Some(format!("chore: update service {i}")),
            latest_commit_time: Some(now - SignedDuration::from_mins(i as i64)),
            latest_tag_name: if i % 5 == 0 {
                Some(format!("v1.{}.0", i % 20))
            } else {
                None
            },
            latest_tag_observed_at: None,
            tag_scan_incomplete: false,
        })
        .collect();

    let checkouts: Vec<CheckoutRecord> = (0..100u64)
        .map(|i| {
            let sync_state = match i % 5 {
                0 => SyncState::Synced,
                1 => SyncState::Ahead {
                    ahead: ((i % 7) + 1) as usize,
                },
                2 => SyncState::Behind { behind: 2 },
                3 => SyncState::Diverged {
                    ahead: 2,
                    behind: 1,
                },
                _ => SyncState::NoUpstream,
            };
            CheckoutRecord {
                checkout_id: CheckoutId(format!("c:\\dev\\service-{i:03}")),
                shared_git_dir_id: SharedGitDirId(format!("c:\\dev\\service-{i:03}\\.git")),
                kind: CheckoutKind::WorkingTree,
                owner: "acme".to_owned(),
                repo_name: format!("service-{i:03}"),
                canonical_path: format!("C:\\dev\\service-{i:03}"),
                git_dir_path: format!("C:\\dev\\service-{i:03}\\.git"),
                remote_slug: Some(format!("github.com/acme/service-{i:03}")),
                remote_url: Some(format!("https://github.com/acme/service-{i:03}.git")),
                remote_transport: Some(RemoteTransport::Https),
                head_branch: Some("main".to_owned()),
                head_oid: Some(format!("{i:040x}")),
                latest_commit_subject: Some(format!("feat: work on {i}")),
                latest_commit_time: Some(now - SignedDuration::from_mins(i as i64)),
                upstream_ref: Some("refs/remotes/origin/main".to_owned()),
                upstream_oid: Some(format!("{:040x}", i + 1000)),
                active_operation: None,
                working_tree: WorkingTreeCounts {
                    staged: (i % 3) as usize,
                    unstaged: (i % 4) as usize,
                    untracked: (i % 2) as usize,
                    conflicted: 0,
                },
                sync_state,
                is_shallow: false,
                is_missing: false,
                is_favorite: i % 4 == 0,
                is_hidden: i % 20 == 0,
                last_inspected_at: now - SignedDuration::from_secs((i * 10) as i64),
                unsupported_reason: None,
                linked_repo_id: Some(RepoIdentity::github_com(i + 1)),
                last_remote_check_at: Some(now),
                upstream_missing: false,
                remote_sync_label: Some(format!("acme/service-{i:03}")),
            }
        })
        .collect();

    let events: Vec<ActivityEvent> = (0..20_000u64)
        .map(|i| ActivityEvent {
            id: format!("ev-{i:05}"),
            repo: RepoIdentity::github_com((i % 500) + 1),
            ref_name: if i % 4 == 0 {
                format!("refs/tags/v1.{}", i % 50)
            } else {
                "refs/heads/main".to_owned()
            },
            kind: if i % 4 == 0 {
                ActivityKind::TagAdded
            } else {
                ActivityKind::CommitObserved
            },
            prior_target: Some(format!("{i:040x}")),
            current_target: Some(format!("{:040x}", i + 1)),
            observed_at: now - SignedDuration::from_secs(i as i64),
            read: i % 3 == 0,
        })
        .collect();

    let pending_op = OperationRecord {
        operation_id: "op-t14-crash".to_owned(),
        checkout_id: CheckoutId("c:\\dev\\service-001".to_owned()),
        sanitized_destination: "https://github.com/acme/service-001.git".to_owned(),
        destination_ref: "refs/heads/main".to_owned(),
        expected_old_oid: "1111111".to_owned(),
        proposed_new_oid: "2222222".to_owned(),
        phase: OperationPhase::InFlightPersisted,
        outcome: None,
        updated_at: now,
    };

    // Seed redb store.
    let seed_start = Instant::now();
    {
        let store = RedbStore::open(&db_path).unwrap_or_else(|e| panic!("open failed: {e}"));
        assert!(store.save_github_repos(&repos).is_ok());
        assert!(store.save_checkouts(&checkouts).is_ok());
        assert!(store.save_activity_events(&events).is_ok());
        assert!(store.save_operation(&pending_op).is_ok());
    }
    let seed_ms = seed_start.elapsed().as_secs_f64() * 1000.0;
    let db_bytes = std::fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);

    // NFR-01 + NFR-07: cold reopen & load all cached tables + unresolved pending op.
    let mut load_samples_ms = Vec::with_capacity(5);
    let mut loaded_checkouts = Vec::new();
    for _ in 0..5 {
        let t0 = Instant::now();
        let store = RedbStore::open(&db_path).unwrap_or_else(|e| panic!("reopen failed: {e}"));
        let r = store.load_github_repos().unwrap_or_default();
        let c = store.load_checkouts().unwrap_or_default();
        let e = store.load_activity_events().unwrap_or_default();
        let unresolved = store.load_unresolved_operations().unwrap_or_default();
        load_samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(r.len(), 500);
        assert_eq!(c.len(), 100);
        assert_eq!(e.len(), 20_000);
        assert_eq!(unresolved.len(), 1);
        assert_eq!(unresolved[0].operation_id, "op-t14-crash");
        loaded_checkouts = c;
    }
    load_samples_ms.sort_by(f64::total_cmp);

    // NFR-02: 35 repeated combinable filter + sort passes.
    let queries = [
        ("", false, false),
        ("service-0", true, true),
        ("main", false, true),
        ("04", true, false),
        ("acme", false, false),
    ];
    let mut filter_samples_ms = Vec::with_capacity(35);
    for run in 0..35 {
        let (q, fav_only, ahead_only) = queries[run % queries.len()];
        let filters = FilterPreferences {
            only_favorites: fav_only,
            only_ahead: ahead_only,
            search_query: q.to_owned(),
            ..FilterPreferences::default()
        };
        let t0 = Instant::now();
        let mut idx: Vec<usize> = loaded_checkouts
            .iter()
            .enumerate()
            .filter(|(_, r)| matches_filters(r, &filters))
            .map(|(i, _)| i)
            .collect();
        let key = if run % 2 == 0 {
            SortKey::Ahead
        } else {
            SortKey::WorkingTree
        };
        let dir = if run % 3 == 0 {
            SortDir::Desc
        } else {
            SortDir::Asc
        };
        idx.sort_by(|&a, &b| {
            compare_checkouts(&loaded_checkouts[a], &loaded_checkouts[b], key, dir)
        });
        let _ = std::hint::black_box(idx.len());
        filter_samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    filter_samples_ms.sort_by(f64::total_cmp);

    // NFR-05: real watcher edit -> debounced event -> inspect_checkout latency.
    let watch_dir = tmp.path().join("watch-repo");
    let repo = Repository::init(&watch_dir).unwrap_or_else(|e| panic!("init failed: {e}"));
    let _ = std::fs::write(watch_dir.join("tracked.txt"), "v0");
    let mut index = repo.index().unwrap_or_else(|e| panic!("index failed: {e}"));
    let _ = index.add_path(Path::new("tracked.txt"));
    let _ = index.write();
    let tree_id = index
        .write_tree()
        .unwrap_or_else(|e| panic!("tree failed: {e}"));
    let tree = repo
        .find_tree(tree_id)
        .unwrap_or_else(|e| panic!("find tree: {e}"));
    let sig = Signature::now("Dev", "dev@example.com").unwrap_or_else(|e| panic!("sig: {e}"));
    let _ = repo.commit(Some("refs/heads/main"), &sig, &sig, "init", &tree, &[]);
    let _ = repo.set_head("refs/heads/main");

    let (tx, rx) = mpsc::channel();
    let mut watcher =
        LocalCheckoutWatcher::start(tx).unwrap_or_else(|e| panic!("watcher failed: {e}"));
    watcher.sync_paths(std::slice::from_ref(&watch_dir));
    std::thread::sleep(Duration::from_millis(250));
    let edit_start = Instant::now();
    let _ = std::fs::write(watch_dir.join("tracked.txt"), "v1-modified");
    let watch_latency_ms = match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(_) => {
            let rec =
                inspect_checkout_path(&watch_dir).unwrap_or_else(|e| panic!("inspect failed: {e}"));
            assert_eq!(rec.working_tree.unstaged, 1);
            edit_start.elapsed().as_secs_f64() * 1000.0
        }
        Err(e) => panic!("watcher did not emit event within 5s: {e}"),
    };

    let load_p50 = percentile(&load_samples_ms, 0.50);
    let load_p95 = percentile(&load_samples_ms, 0.95);
    let filter_p50 = percentile(&filter_samples_ms, 0.50);
    let filter_p95 = percentile(&filter_samples_ms, 0.95);

    println!("T14_SEED_MS={seed_ms:.2}");
    println!("T14_DB_BYTES={db_bytes}");
    println!("T14_NFR01_LOAD_P50_MS={load_p50:.2}");
    println!("T14_NFR01_LOAD_P95_MS={load_p95:.2}");
    println!("T14_NFR02_FILTER_P50_MS={filter_p50:.3}");
    println!("T14_NFR02_FILTER_P95_MS={filter_p95:.3}");
    println!("T14_NFR05_WATCH_INSPECT_MS={watch_latency_ms:.2}");
    println!("T14_NFR07_PENDING_OP_RECOVERED=True");

    assert!(
        load_p95 <= 2000.0,
        "NFR-01 load p95 exceeded 2000 ms: {load_p95}"
    );
    assert!(
        filter_p95 <= 150.0,
        "NFR-02 filter p95 exceeded 150 ms: {filter_p95}"
    );
    assert!(
        watch_latency_ms <= 3000.0,
        "NFR-05 watch latency exceeded 3000 ms: {watch_latency_ms}"
    );
}

#[test]
#[ignore = "NFR-05 1,000-file watcher multi-sample benchmark; run explicitly in release mode"]
fn nfr05_thousand_file_watcher_multisample() {
    let tmp = tempdir().unwrap_or_else(|e| panic!("tempdir failed: {e}"));
    let watch_dir = tmp.path().join("thousand-file-repo");
    let repo = Repository::init(&watch_dir).unwrap_or_else(|e| panic!("init failed: {e}"));

    for i in 0..1000usize {
        let dir = watch_dir.join(format!("pkg-{:02}", i % 20));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("mkdir failed: {e}"));
        std::fs::write(dir.join(format!("file-{i:04}.txt")), format!("seed-{i}\n"))
            .unwrap_or_else(|e| panic!("write failed: {e}"));
    }

    let mut index = repo.index().unwrap_or_else(|e| panic!("index failed: {e}"));
    index
        .add_all(["*"].iter(), git2::IndexAddOption::DEFAULT, None)
        .unwrap_or_else(|e| panic!("add_all failed: {e}"));
    index.write().unwrap_or_else(|e| panic!("index write: {e}"));
    let tree_id = index
        .write_tree()
        .unwrap_or_else(|e| panic!("write_tree failed: {e}"));
    let tree = repo
        .find_tree(tree_id)
        .unwrap_or_else(|e| panic!("find_tree failed: {e}"));
    let sig = Signature::now("Dev", "dev@example.com").unwrap_or_else(|e| panic!("sig: {e}"));
    repo.commit(Some("refs/heads/main"), &sig, &sig, "init 1k", &tree, &[])
        .unwrap_or_else(|e| panic!("commit failed: {e}"));
    let _ = repo.set_head("refs/heads/main");

    let (tx, rx) = mpsc::channel();
    let mut watcher =
        LocalCheckoutWatcher::start(tx).unwrap_or_else(|e| panic!("watcher failed: {e}"));
    watcher.sync_paths(std::slice::from_ref(&watch_dir));
    std::thread::sleep(Duration::from_millis(300));
    while rx.try_recv().is_ok() {}

    let mut samples_ms = Vec::with_capacity(10);
    for round in 0..10usize {
        let target = watch_dir
            .join(format!("pkg-{:02}", round % 20))
            .join(format!("file-{round:04}.txt"));
        let edit_start = Instant::now();
        std::fs::write(&target, format!("modified-round-{round}\n"))
            .unwrap_or_else(|e| panic!("modify failed: {e}"));
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(_) => {
                let rec = inspect_checkout_path(&watch_dir)
                    .unwrap_or_else(|e| panic!("inspect failed: {e}"));
                assert_eq!(rec.working_tree.unstaged, round + 1);
                samples_ms.push(edit_start.elapsed().as_secs_f64() * 1000.0);
            }
            Err(e) => panic!("watcher did not emit event on round {round}: {e}"),
        }
        std::thread::sleep(Duration::from_millis(100));
        while rx.try_recv().is_ok() {}
    }

    samples_ms.sort_by(f64::total_cmp);
    let p50 = percentile(&samples_ms, 0.50);
    let p95 = percentile(&samples_ms, 0.95);
    let max_ms = samples_ms.last().copied().unwrap_or(0.0);
    println!("NFR05_1K_FILES=1000");
    println!("NFR05_1K_SAMPLES={}", samples_ms.len());
    println!("NFR05_1K_P50_MS={p50:.2}");
    println!("NFR05_1K_P95_MS={p95:.2}");
    println!("NFR05_1K_MAX_MS={max_ms:.2}");

    assert!(
        p95 <= 3000.0,
        "NFR-05 1,000-file watcher p95 exceeded 3000 ms: {p95}"
    );
}
