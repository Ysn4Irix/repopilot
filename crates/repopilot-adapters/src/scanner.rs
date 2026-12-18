use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use git2::{BranchType, Repository, RepositoryState, StatusOptions};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use repopilot_app::ports::{LocalScannerPort, PortError};
use repopilot_domain::checkout::{
    ChangedFile, ChangedFileStatus, CheckoutKind, CheckoutRecord, ScanError, ScanResult,
    canonical_checkout_key,
};
use repopilot_domain::identity::{CheckoutId, SharedGitDirId, normalize_github_remote};
use repopilot_domain::sync::{SyncState, UnknownAncestryReason, WorkingTreeCounts};
use url::Url;

const MAX_SCAN_DEPTH: usize = 12;

#[derive(Debug, Default, Clone)]
pub struct Git2LocalScanner;

impl Git2LocalScanner {
    pub fn new() -> Self {
        Self
    }
}

impl LocalScannerPort for Git2LocalScanner {
    fn scan_roots(
        &self,
        roots: &[String],
        exclusions: &[String],
        cancel: &AtomicBool,
    ) -> ScanResult {
        let excluded: HashSet<String> = exclusions
            .iter()
            .map(|e| e.trim().to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        let mut visited_dirs: HashSet<String> = HashSet::new();
        let mut found: BTreeMap<String, CheckoutRecord> = BTreeMap::new();
        let mut errors: Vec<ScanError> = Vec::new();
        let mut skipped_cycles = 0usize;
        let mut canceled = false;

        for root_str in roots {
            if cancel.load(Ordering::Relaxed) {
                canceled = true;
                break;
            }
            let root = PathBuf::from(root_str.trim());
            if root_str.trim().is_empty() {
                continue;
            }
            if !root.exists() {
                errors.push(ScanError {
                    path: root_str.clone(),
                    reason: "Folder does not exist.".to_owned(),
                });
                continue;
            }
            if !root.is_dir() {
                errors.push(ScanError {
                    path: root_str.clone(),
                    reason: "Path is not a directory.".to_owned(),
                });
                continue;
            }
            let ctx = ScanContext {
                excluded: &excluded,
                visited_dirs: &mut visited_dirs,
                found: &mut found,
                errors: &mut errors,
                skipped_cycles: &mut skipped_cycles,
                cancel,
            };
            scan_dir_recursive(root, 0, ctx);
            if cancel.load(Ordering::Relaxed) {
                canceled = true;
                break;
            }
        }

        ScanResult {
            checkouts: found.into_values().collect(),
            errors,
            skipped_cycles,
            canceled,
            scanned_at: Timestamp::now(),
        }
    }

    fn inspect_checkout(&self, path: &Path) -> Result<CheckoutRecord, PortError> {
        inspect_checkout_path(path)
    }

    fn list_changed_files(&self, path: &Path) -> Result<Vec<ChangedFile>, PortError> {
        let repo = Repository::open(path).map_err(|e| PortError::Git(e.message().to_owned()))?;
        if repo.is_bare() {
            return Ok(Vec::new());
        }
        let mut opts = StatusOptions::new();
        opts.include_untracked(true)
            .recurse_untracked_dirs(true)
            .include_ignored(false)
            .include_unmodified(false);
        let statuses = repo
            .statuses(Some(&mut opts))
            .map_err(|e| PortError::Git(e.message().to_owned()))?;

        let mut files = Vec::new();
        for entry in statuses.iter() {
            let Ok(rel_path) = entry.path().map(str::to_owned) else {
                continue;
            };
            let st = entry.status();
            let status = if st.is_conflicted() {
                ChangedFileStatus::Conflicted
            } else {
                let staged = st.is_index_new()
                    || st.is_index_modified()
                    || st.is_index_deleted()
                    || st.is_index_renamed()
                    || st.is_index_typechange();
                let unstaged = st.is_wt_modified()
                    || st.is_wt_deleted()
                    || st.is_wt_renamed()
                    || st.is_wt_typechange();
                match (staged, unstaged, st.is_wt_new()) {
                    (true, true, _) => ChangedFileStatus::StagedAndUnstaged,
                    (true, false, _) => ChangedFileStatus::Staged,
                    (false, true, _) => ChangedFileStatus::Unstaged,
                    (false, false, true) => ChangedFileStatus::Untracked,
                    _ => continue,
                }
            };
            files.push(ChangedFile {
                path: rel_path,
                status,
            });
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(files)
    }
}

struct ScanContext<'a> {
    excluded: &'a HashSet<String>,
    visited_dirs: &'a mut HashSet<String>,
    found: &'a mut BTreeMap<String, CheckoutRecord>,
    errors: &'a mut Vec<ScanError>,
    skipped_cycles: &'a mut usize,
    cancel: &'a AtomicBool,
}

fn scan_dir_recursive(dir: PathBuf, depth: usize, mut ctx: ScanContext<'_>) {
    scan_dir_inner(&dir, depth, &mut ctx);
}

fn scan_dir_inner(dir: &Path, depth: usize, ctx: &mut ScanContext<'_>) {
    if ctx.cancel.load(Ordering::Relaxed) || depth > MAX_SCAN_DEPTH {
        return;
    }

    let meta = match fs::symlink_metadata(dir) {
        Ok(m) => m,
        Err(err) => {
            ctx.errors.push(ScanError {
                path: dir.display().to_string(),
                reason: err.to_string(),
            });
            return;
        }
    };
    if is_reparse_or_symlink(&meta) {
        *ctx.skipped_cycles += 1;
        return;
    }
    if !meta.is_dir() {
        return;
    }

    let canonical = match fs::canonicalize(dir) {
        Ok(p) => p,
        Err(err) => {
            ctx.errors.push(ScanError {
                path: dir.display().to_string(),
                reason: err.to_string(),
            });
            return;
        }
    };
    let key = canonical_checkout_key(&canonical.to_string_lossy());
    if !ctx.visited_dirs.insert(key.clone()) {
        *ctx.skipped_cycles += 1;
        return;
    }

    // Check for standard repo (.git dir), linked worktree (.git file), or bare repo.
    let dot_git = canonical.join(".git");
    if dot_git.exists() {
        if !ctx.found.contains_key(&key) {
            match inspect_checkout_path(&canonical) {
                Ok(rec) => {
                    ctx.found.insert(rec.checkout_id.0.clone(), rec);
                }
                Err(err) => {
                    // Check if directory contains an uninitialized submodule pointer.
                    if dot_git.is_file() {
                        let rec = make_unsupported_record(
                            &canonical,
                            CheckoutKind::UninitializedSubmodule,
                            err.to_string(),
                        );
                        ctx.found.insert(rec.checkout_id.0.clone(), rec);
                    } else {
                        ctx.errors.push(ScanError {
                            path: canonical.display().to_string(),
                            reason: err.to_string(),
                        });
                    }
                }
            }
        }
        return;
    }

    if looks_like_bare_repo(&canonical) {
        if !ctx.found.contains_key(&key) {
            match inspect_checkout_path(&canonical) {
                Ok(rec) => {
                    ctx.found.insert(rec.checkout_id.0.clone(), rec);
                }
                Err(err) => {
                    ctx.errors.push(ScanError {
                        path: canonical.display().to_string(),
                        reason: err.to_string(),
                    });
                }
            }
        }
        return;
    }

    let entries = match fs::read_dir(&canonical) {
        Ok(rd) => rd,
        Err(err) => {
            ctx.errors.push(ScanError {
                path: canonical.display().to_string(),
                reason: err.to_string(),
            });
            return;
        }
    };

    for entry_res in entries {
        if ctx.cancel.load(Ordering::Relaxed) {
            return;
        }
        let entry = match entry_res {
            Ok(e) => e,
            Err(err) => {
                ctx.errors.push(ScanError {
                    path: canonical.display().to_string(),
                    reason: err.to_string(),
                });
                continue;
            }
        };
        let child_path = entry.path();
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name == ".git" || ctx.excluded.contains(&name) {
            continue;
        }
        let Ok(child_meta) = fs::symlink_metadata(&child_path) else {
            ctx.errors.push(ScanError {
                path: child_path.display().to_string(),
                reason: "Unable to read entry metadata.".to_owned(),
            });
            continue;
        };
        if is_reparse_or_symlink(&child_meta) {
            *ctx.skipped_cycles += 1;
            continue;
        }
        if child_meta.is_dir() {
            scan_dir_inner(&child_path, depth + 1, ctx);
        }
    }
}

fn is_reparse_or_symlink(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT catches NTFS directory junctions on Windows.
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn looks_like_bare_repo(dir: &Path) -> bool {
    dir.join("HEAD").is_file() && dir.join("objects").is_dir() && dir.join("refs").is_dir()
}

fn make_unsupported_record(path: &Path, kind: CheckoutKind, reason: String) -> CheckoutRecord {
    let display_path = clean_display_path(path);
    let key = canonical_checkout_key(&display_path);
    let repo_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| display_path.clone());
    CheckoutRecord {
        checkout_id: CheckoutId(key.clone()),
        shared_git_dir_id: SharedGitDirId(key),
        kind,
        owner: String::new(),
        repo_name,
        canonical_path: display_path.clone(),
        git_dir_path: display_path,
        remote_slug: None,
        remote_url: None,
        remote_transport: None,
        head_branch: None,
        head_oid: None,
        latest_commit_subject: None,
        latest_commit_time: None,
        upstream_ref: None,
        upstream_oid: None,
        active_operation: None,
        working_tree: WorkingTreeCounts::default(),
        sync_state: SyncState::NoUpstream,
        is_shallow: false,
        is_missing: false,
        is_favorite: false,
        is_hidden: false,
        last_inspected_at: Timestamp::now(),
        unsupported_reason: Some(reason),
        linked_repo_id: None,
        last_remote_check_at: None,
        upstream_missing: false,
        remote_sync_label: None,
    }
}

/// Inspects a single checkout or bare repo without invoking external filters or Git commands.
pub fn inspect_checkout_path(path: &Path) -> Result<CheckoutRecord, PortError> {
    let canonical = fs::canonicalize(path).map_err(|e| PortError::Git(e.to_string()))?;
    let display_path = clean_display_path(&canonical);
    let checkout_id = CheckoutId(canonical_checkout_key(&display_path));

    let repo = Repository::open(&canonical).map_err(|e| PortError::Git(e.message().to_owned()))?;
    let common_dir_display = clean_display_path(
        &fs::canonicalize(repo.commondir()).unwrap_or_else(|_| repo.commondir().to_path_buf()),
    );
    let shared_git_dir_id = SharedGitDirId(canonical_checkout_key(&common_dir_display));
    let git_dir_path = clean_display_path(repo.path());

    let (remote_url, remote_slug, remote_transport, owner, repo_name) =
        extract_remote_identity(&repo, &canonical);

    if repo.is_bare() {
        return Ok(CheckoutRecord {
            checkout_id,
            shared_git_dir_id,
            kind: CheckoutKind::BareRepository,
            owner,
            repo_name,
            canonical_path: display_path,
            git_dir_path,
            remote_slug,
            remote_url,
            remote_transport,
            head_branch: None,
            head_oid: None,
            latest_commit_subject: None,
            latest_commit_time: None,
            upstream_ref: None,
            upstream_oid: None,
            active_operation: map_repository_state(repo.state()),
            working_tree: WorkingTreeCounts::default(),
            sync_state: SyncState::NoUpstream,
            is_shallow: repo.is_shallow(),
            is_missing: false,
            is_favorite: false,
            is_hidden: false,
            last_inspected_at: Timestamp::now(),
            unsupported_reason: Some(
                "Bare repositories cannot be inspected for working-tree changes or published locally."
                    .to_owned(),
            ),
            linked_repo_id: None,
            last_remote_check_at: None,
            upstream_missing: false,
            remote_sync_label: None,
        });
    }

    let kind = if canonical.join(".git").is_file() {
        CheckoutKind::LinkedWorktree
    } else {
        CheckoutKind::WorkingTree
    };
    let is_shallow = repo.is_shallow();
    let active_operation = map_repository_state(repo.state());

    let is_unborn = matches!(repo.head(), Err(ref e) if e.code() == git2::ErrorCode::UnbornBranch);
    let mut head_branch = None;
    let mut head_oid = None;
    let mut latest_commit_subject = None;
    let mut latest_commit_time = None;
    let mut upstream_ref = None;
    let mut upstream_oid = None;
    let sync_state;

    if is_unborn {
        sync_state = SyncState::UnbornBranch;
    } else {
        let head = repo
            .head()
            .map_err(|e| PortError::Git(e.message().to_owned()))?;
        let target_oid = head.target();
        head_oid = target_oid.map(|o| o.to_string());
        if let Ok(commit) = head.peel_to_commit() {
            latest_commit_subject = commit.summary().ok().flatten().map(str::to_owned);
            let secs = commit.time().seconds();
            latest_commit_time = Timestamp::from_second(secs).ok();
        }
        let is_detached = repo.head_detached().unwrap_or(false);
        if is_detached {
            sync_state = SyncState::DetachedHead;
        } else if let Ok(branch_name) = head.shorthand() {
            head_branch = Some(branch_name.to_owned());
            if let Ok(local_branch) = repo.find_branch(branch_name, BranchType::Local)
                && let Ok(up) = local_branch.upstream()
            {
                upstream_ref = up.get().name().ok().map(str::to_owned);
                let up_target = up.get().target();
                upstream_oid = up_target.map(|o| o.to_string());
                sync_state = match (target_oid, up_target) {
                    (Some(l_oid), Some(u_oid)) => match repo.graph_ahead_behind(l_oid, u_oid) {
                        Ok((ahead, behind)) => {
                            if is_shallow && ahead == 0 && behind == 0 && l_oid != u_oid {
                                SyncState::UnknownAncestry {
                                    reason: UnknownAncestryReason::ShallowBoundary,
                                }
                            } else {
                                match (ahead, behind) {
                                    (0, 0) => SyncState::Synced,
                                    (a, 0) => SyncState::Ahead { ahead: a },
                                    (0, b) => SyncState::Behind { behind: b },
                                    (a, b) => SyncState::Diverged {
                                        ahead: a,
                                        behind: b,
                                    },
                                }
                            }
                        }
                        Err(_) => SyncState::UnknownAncestry {
                            reason: if is_shallow {
                                UnknownAncestryReason::ShallowBoundary
                            } else {
                                UnknownAncestryReason::NoCommonHistory
                            },
                        },
                    },
                    _ => SyncState::UnknownAncestry {
                        reason: UnknownAncestryReason::MissingObjects,
                    },
                };
            } else {
                sync_state = SyncState::NoUpstream;
            }
        } else {
            sync_state = SyncState::DetachedHead;
        }
    }

    let working_tree = read_working_tree_counts(&repo)?;

    Ok(CheckoutRecord {
        checkout_id,
        shared_git_dir_id,
        kind,
        owner,
        repo_name,
        canonical_path: display_path,
        git_dir_path,
        remote_slug,
        remote_url,
        remote_transport,
        head_branch,
        head_oid,
        latest_commit_subject,
        latest_commit_time,
        upstream_ref,
        upstream_oid,
        active_operation,
        working_tree,
        sync_state,
        is_shallow,
        is_missing: false,
        is_favorite: false,
        is_hidden: false,
        last_inspected_at: Timestamp::now(),
        unsupported_reason: None,
        linked_repo_id: None,
        last_remote_check_at: None,
        upstream_missing: false,
        remote_sync_label: None,
    })
}

fn read_working_tree_counts(repo: &Repository) -> Result<WorkingTreeCounts, PortError> {
    let mut status_opts = StatusOptions::new();
    status_opts
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false)
        .include_unmodified(false);
    let statuses = repo
        .statuses(Some(&mut status_opts))
        .map_err(|e| PortError::Git(e.message().to_owned()))?;

    let mut counts = WorkingTreeCounts::default();
    for entry in statuses.iter() {
        let st = entry.status();
        if st.is_conflicted() {
            counts.conflicted += 1;
            continue;
        }
        if st.is_index_new()
            || st.is_index_modified()
            || st.is_index_deleted()
            || st.is_index_renamed()
            || st.is_index_typechange()
        {
            counts.staged += 1;
        }
        if st.is_wt_modified() || st.is_wt_deleted() || st.is_wt_renamed() || st.is_wt_typechange()
        {
            counts.unstaged += 1;
        }
        if st.is_wt_new() {
            counts.untracked += 1;
        }
    }
    Ok(counts)
}

fn extract_remote_identity(
    repo: &Repository,
    canonical: &Path,
) -> (
    Option<String>,
    Option<String>,
    Option<repopilot_domain::identity::RemoteTransport>,
    String,
    String,
) {
    let folder_name = canonical
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| canonical.display().to_string());

    let raw_url = repo
        .find_remote("origin")
        .ok()
        .and_then(|r| r.url().ok().map(str::to_owned));

    let Some(url_str) = raw_url else {
        return (None, None, None, String::new(), folder_name);
    };

    let sanitized_url = strip_url_credentials(&url_str);
    if let Some(norm) = normalize_github_remote(&url_str) {
        let slug = format!("{}/{}/{}", norm.host, norm.owner, norm.repo);
        return (
            Some(sanitized_url),
            Some(slug),
            Some(norm.transport),
            norm.owner,
            norm.repo,
        );
    }

    (Some(sanitized_url), None, None, String::new(), folder_name)
}

fn strip_url_credentials(raw: &str) -> String {
    if let Ok(mut parsed) = Url::parse(raw)
        && (!parsed.username().is_empty() || parsed.password().is_some())
    {
        let _ = parsed.set_username("");
        let _ = parsed.set_password(None);
        return parsed.to_string();
    }
    raw.to_owned()
}

fn map_repository_state(state: RepositoryState) -> Option<String> {
    let label = match state {
        RepositoryState::Clean => return None,
        RepositoryState::Merge => "merge",
        RepositoryState::Revert | RepositoryState::RevertSequence => "revert",
        RepositoryState::CherryPick | RepositoryState::CherryPickSequence => "cherry-pick",
        RepositoryState::Bisect => "bisect",
        RepositoryState::Rebase
        | RepositoryState::RebaseInteractive
        | RepositoryState::RebaseMerge => "rebase",
        RepositoryState::ApplyMailbox | RepositoryState::ApplyMailboxOrRebase => "apply-mailbox",
    };
    Some(label.to_owned())
}

fn clean_display_path(path: &Path) -> String {
    let s = path.display().to_string();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned()
}

pub fn format_commit_time_utc(dt: Option<Timestamp>) -> String {
    dt.map_or_else(
        || "unknown".to_owned(),
        |t| {
            let civil = TimeZone::UTC.to_datetime(t);
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02} UTC",
                civil.year(),
                civil.month(),
                civil.day(),
                civil.hour(),
                civil.minute()
            )
        },
    )
}

#[cfg(test)]
mod tests {
    use git2::{Oid, Signature};
    use tempfile::tempdir;

    use super::*;

    fn init_and_commit(dir: &Path, file: &str, content: &str, msg: &str) -> (Repository, Oid) {
        let Ok(repo) = Repository::init(dir) else {
            panic!("init failed");
        };
        let oid = commit_file(&repo, dir, file, content, msg, &[]);
        let _ = repo.set_head("refs/heads/main");
        (repo, oid)
    }

    fn commit_file(
        repo: &Repository,
        workdir: &Path,
        file: &str,
        content: &str,
        msg: &str,
        parents: &[Oid],
    ) -> Oid {
        assert!(fs::write(workdir.join(file), content).is_ok());
        let Ok(mut index) = repo.index() else {
            panic!("index failed");
        };
        assert!(index.add_path(Path::new(file)).is_ok());
        assert!(index.write().is_ok());
        let Ok(tree_id) = index.write_tree() else {
            panic!("write_tree failed");
        };
        let Ok(tree) = repo.find_tree(tree_id) else {
            panic!("find_tree failed");
        };
        let Ok(sig) = Signature::now("Test", "test@example.com") else {
            panic!("sig failed");
        };
        let parent_commits: Vec<git2::Commit<'_>> = parents
            .iter()
            .filter_map(|p| repo.find_commit(*p).ok())
            .collect();
        let parent_refs: Vec<&git2::Commit<'_>> = parent_commits.iter().collect();
        let Ok(oid) = repo.commit(
            Some("refs/heads/main"),
            &sig,
            &sig,
            msg,
            &tree,
            &parent_refs,
        ) else {
            panic!("commit failed");
        };
        oid
    }

    #[test]
    fn t02_scans_overlapping_roots_worktree_bare_and_exclusions_without_duplicates() {
        let Ok(root) = tempdir() else {
            panic!("tempdir failed");
        };
        let nested = root.path().join("group");
        let main_dir = nested.join("alpha");
        let wt_dir = nested.join("alpha-wt");
        let excluded_dir = root.path().join("node_modules").join("skip-me");
        let bare_dir = root.path().join("mirror.git");
        let missing_root = root.path().join("does-not-exist");

        assert!(fs::create_dir_all(&main_dir).is_ok());
        assert!(fs::create_dir_all(&excluded_dir).is_ok());
        let (repo, base_oid) = init_and_commit(&main_dir, "a.txt", "1", "init");
        let _ = init_and_commit(&excluded_dir, "b.txt", "2", "ignored");
        assert!(Repository::init_bare(&bare_dir).is_ok());

        // Create a real linked worktree pointing back to alpha's shared .git dir.
        let Ok(wt_branch) = repo.branch(
            "feature",
            &repo
                .find_commit(base_oid)
                .unwrap_or_else(|_| panic!("commit")),
            false,
        ) else {
            panic!("branch failed");
        };
        let mut wt_opts = git2::WorktreeAddOptions::new();
        wt_opts.reference(Some(wt_branch.get()));
        assert!(repo.worktree("alpha-wt", &wt_dir, Some(&wt_opts)).is_ok());

        let scanner = Git2LocalScanner::new();
        let cancel = AtomicBool::new(false);
        let result = scanner.scan_roots(
            &[
                root.path().to_string_lossy().to_string(),
                nested.to_string_lossy().to_string(),
                missing_root.to_string_lossy().to_string(),
            ],
            &["node_modules".to_owned()],
            &cancel,
        );

        assert!(!result.canceled);
        assert_eq!(result.errors.len(), 1);
        assert_eq!(result.checkouts.len(), 3, "got: {:?}", result.checkouts);

        let wt = result
            .checkouts
            .iter()
            .find(|c| c.kind == CheckoutKind::LinkedWorktree);
        let main = result
            .checkouts
            .iter()
            .find(|c| c.kind == CheckoutKind::WorkingTree);
        let bare = result
            .checkouts
            .iter()
            .find(|c| c.kind == CheckoutKind::BareRepository);
        assert!(wt.is_some());
        assert!(main.is_some());
        assert!(bare.is_some());
        if let (Some(w), Some(m)) = (wt, main) {
            assert_eq!(w.shared_git_dir_id, m.shared_git_dir_id);
            assert_ne!(w.checkout_id, m.checkout_id);
        }
        assert!(
            result
                .checkouts
                .iter()
                .all(|c| !c.canonical_path.contains("skip-me"))
        );
    }

    #[test]
    fn t03_classifies_unborn_detached_ahead_diverged_and_dirty_files() {
        let Ok(tmp) = tempdir() else {
            panic!("tempdir failed");
        };
        let scanner = Git2LocalScanner::new();

        // Unborn branch
        let unborn_dir = tmp.path().join("unborn");
        assert!(Repository::init(&unborn_dir).is_ok());
        let Ok(unborn) = scanner.inspect_checkout(&unborn_dir) else {
            panic!("unborn inspect failed");
        };
        assert_eq!(unborn.sync_state, SyncState::UnbornBranch);

        // Remote + clone for synced / ahead / diverged / detached + dirty files
        let remote_dir = tmp.path().join("remote");
        let clone_dir = tmp.path().join("clone");
        let (remote_repo, base_oid) = init_and_commit(&remote_dir, "f.txt", "v1", "base");
        let Ok(local_repo) = Repository::clone(&remote_dir.to_string_lossy(), &clone_dir) else {
            panic!("clone failed");
        };
        let Ok(synced) = scanner.inspect_checkout(&clone_dir) else {
            panic!("synced inspect failed");
        };
        assert_eq!(synced.sync_state, SyncState::Synced);

        // Advance local (ahead 1) + add unstaged and untracked files
        let local_oid = commit_file(
            &local_repo,
            &clone_dir,
            "f.txt",
            "v2",
            "local1",
            &[base_oid],
        );
        assert!(fs::write(clone_dir.join("f.txt"), "v2-dirty").is_ok());
        assert!(fs::write(clone_dir.join("new.txt"), "untracked").is_ok());
        let Ok(ahead) = scanner.inspect_checkout(&clone_dir) else {
            panic!("ahead inspect failed");
        };
        assert_eq!(ahead.sync_state, SyncState::Ahead { ahead: 1 });
        assert_eq!(ahead.working_tree.unstaged, 1);
        assert_eq!(ahead.working_tree.untracked, 1);

        let Ok(files) = scanner.list_changed_files(&clone_dir) else {
            panic!("list_changed_files failed");
        };
        assert_eq!(files.len(), 2);

        // Advance remote tracking ref independently to create divergence
        let remote_oid = commit_file(
            &remote_repo,
            &remote_dir,
            "r.txt",
            "rv2",
            "remote1",
            &[base_oid],
        );
        if let Ok(mut remote) = local_repo.find_remote("origin") {
            let _ = remote.fetch(&["refs/heads/main:refs/remotes/origin/main"], None, None);
        }
        let Ok(diverged) = scanner.inspect_checkout(&clone_dir) else {
            panic!("diverged inspect failed");
        };
        assert_eq!(
            diverged.sync_state,
            SyncState::Diverged {
                ahead: 1,
                behind: 1
            }
        );
        assert_ne!(local_oid, remote_oid);

        // Detached HEAD
        assert!(local_repo.set_head_detached(local_oid).is_ok());
        let Ok(detached) = scanner.inspect_checkout(&clone_dir) else {
            panic!("detached inspect failed");
        };
        assert_eq!(detached.sync_state, SyncState::DetachedHead);
    }

    #[test]
    fn strips_embedded_credentials_from_displayed_remote_url() {
        assert_eq!(
            strip_url_credentials("https://alice:secret@github.com/acme/api.git"),
            "https://github.com/acme/api.git"
        );
    }

    #[cfg(windows)]
    #[test]
    fn t02_skips_real_ntfs_junction_cycle_without_looping() {
        let Ok(root) = tempdir() else {
            panic!("tempdir failed");
        };
        let repo_dir = root.path().join("alpha");
        let junction_dir = root.path().join("loop-back");
        assert!(fs::create_dir_all(&repo_dir).is_ok());
        let _ = init_and_commit(&repo_dir, "a.txt", "1", "init");

        let status = std::process::Command::new("cmd")
            .args([
                "/c",
                "mklink",
                "/J",
                &junction_dir.to_string_lossy(),
                &root.path().to_string_lossy(),
            ])
            .status();
        let Ok(exit) = status else {
            panic!("mklink /J failed to spawn");
        };
        assert!(exit.success(), "mklink /J exited with {exit}");

        let scanner = Git2LocalScanner::new();
        let cancel = AtomicBool::new(false);
        let result = scanner.scan_roots(&[root.path().to_string_lossy().to_string()], &[], &cancel);

        // Remove junction explicitly before tempdir cleanup runs.
        let _ = std::process::Command::new("cmd")
            .args(["/c", "rmdir", &junction_dir.to_string_lossy()])
            .status();

        assert!(!result.canceled);
        assert_eq!(result.checkouts.len(), 1, "got: {:?}", result.checkouts);
        assert!(
            result.skipped_cycles >= 1,
            "expected junction cycle skip, got {}",
            result.skipped_cycles
        );
    }
}
