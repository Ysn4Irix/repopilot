use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{TimeZone, Utc};
use git2::{
    AutotagOption, Cred, DiffFormat, DiffOptions, Direction, FetchOptions, FetchPrune, Oid,
    PushOptions, RemoteCallbacks, RemoteRedirect, Repository, RepositoryState, Sort, StatusOptions,
};
use repopilot_app::ports::{PortError, TransportPushResult};
use repopilot_domain::identity::{RemoteTransport, normalize_github_remote};
use repopilot_domain::push::{OutgoingCommit, PushChangedFile, PushFileDiff};
use repopilot_domain::sync::WorkingTreeCounts;
use reqwest::header::AUTHORIZATION;
use reqwest::redirect;
use sha2::{Digest, Sha256};

const MAX_DIFF_BYTES: usize = 65_536;
const MAX_DIFF_LINES: usize = 400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalInspection {
    pub is_bare: bool,
    pub is_unborn: bool,
    pub is_detached: bool,
    pub head_branch: Option<String>,
    pub head_oid: Option<String>,
    pub upstream_ref: Option<String>,
    pub upstream_oid: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub active_operation: bool,
    pub working_tree: WorkingTreeCounts,
    pub fetch_urls: Vec<String>,
    pub is_shallow: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushPreflight {
    pub remote_name: String,
    pub effective_push_urls: Vec<String>,
    pub has_push_url_override: bool,
    pub has_url_rewrite_rule: bool,
    pub has_pre_push_hook: bool,
    pub hook_path: Option<PathBuf>,
    pub requires_lfs: bool,
    pub transport: RemoteTransport,
    pub has_embedded_credentials: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedPushUpdate {
    pub src_refname: String,
    pub dst_refname: String,
    pub expected_old_oid: Oid,
    pub proposed_new_oid: Oid,
}

/// Validates a GitHub HTTPS endpoint without embedded credentials (SEC-03).
pub fn validate_github_https_url(raw: &str) -> Result<url::Url, PortError> {
    let parsed = url::Url::parse(raw)
        .map_err(|e| PortError::Rejected(format!("invalid remote URL: {e}")))?;
    if parsed.scheme() != "https" {
        return Err(PortError::Rejected(format!(
            "unsupported remote scheme '{}'; HTTPS is required",
            parsed.scheme()
        )));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(PortError::Rejected(
            "embedded credentials in remote URL are forbidden".to_owned(),
        ));
    }
    let host = parsed
        .host_str()
        .map(|h| h.to_ascii_lowercase())
        .unwrap_or_default();
    if host != "github.com" {
        return Err(PortError::Rejected(format!(
            "untrusted destination host '{host}'; expected github.com"
        )));
    }
    Ok(parsed)
}

/// Reads local checkout state without invoking external Git filters, converters, or hooks.
pub fn inspect_local_checkout(path: &Path) -> Result<LocalInspection, PortError> {
    let repo = Repository::open(path).map_err(|e| PortError::Git(e.message().to_owned()))?;
    if repo.is_bare() {
        return Ok(LocalInspection {
            is_bare: true,
            is_unborn: false,
            is_detached: false,
            head_branch: None,
            head_oid: None,
            upstream_ref: None,
            upstream_oid: None,
            ahead: 0,
            behind: 0,
            active_operation: repo.state() != RepositoryState::Clean,
            working_tree: WorkingTreeCounts::default(),
            fetch_urls: collect_origin_urls(&repo),
            is_shallow: repo.is_shallow(),
        });
    }

    let is_unborn = matches!(repo.head(), Err(ref e) if e.code() == git2::ErrorCode::UnbornBranch);
    let is_detached = !is_unborn && repo.head_detached().unwrap_or(false);
    let mut head_branch = None;
    let mut head_oid = None;
    let mut upstream_ref = None;
    let mut upstream_oid = None;
    let mut ahead = 0;
    let mut behind = 0;

    if !is_unborn {
        let head = repo
            .head()
            .map_err(|e| PortError::Git(e.message().to_owned()))?;
        head_oid = head.target().map(|o| o.to_string());
        if !is_detached && head.is_branch() {
            head_branch = head.shorthand().ok().map(str::to_owned);
            if let Ok(name) = head.shorthand()
                && let Ok(local_branch) = repo.find_branch(name, git2::BranchType::Local)
                && let Ok(up) = local_branch.upstream()
            {
                upstream_ref = up.get().name().ok().map(str::to_owned);
                upstream_oid = up.get().target().map(|o| o.to_string());
                if let (Some(l_oid), Some(u_oid)) = (head.target(), up.get().target())
                    && let Ok((a, b)) = repo.graph_ahead_behind(l_oid, u_oid)
                {
                    ahead = a;
                    behind = b;
                }
            }
        }
    }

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

    Ok(LocalInspection {
        is_bare: false,
        is_unborn,
        is_detached,
        head_branch,
        head_oid,
        upstream_ref,
        upstream_oid,
        ahead,
        behind,
        active_operation: repo.state() != RepositoryState::Clean,
        working_tree: counts,
        fetch_urls: collect_origin_urls(&repo),
        is_shallow: repo.is_shallow(),
    })
}

fn collect_origin_urls(repo: &Repository) -> Vec<String> {
    repo.find_remote("origin")
        .ok()
        .and_then(|r| r.url().ok().map(str::to_owned))
        .into_iter()
        .collect()
}

/// Inspects effective push target, rewrite rules, hooks, and LFS requirements without running commands.
pub fn inspect_push_preflight(path: &Path, branch_name: &str) -> Result<PushPreflight, PortError> {
    let repo = Repository::open(path).map_err(|e| PortError::Git(e.message().to_owned()))?;
    let cfg = repo
        .config()
        .map_err(|e| PortError::Git(e.message().to_owned()))?;

    let remote_name = cfg
        .get_string(&format!("branch.{branch_name}.pushRemote"))
        .or_else(|_| cfg.get_string("remote.pushDefault"))
        .or_else(|_| cfg.get_string(&format!("branch.{branch_name}.remote")))
        .unwrap_or_else(|_| "origin".to_owned());

    let mut push_urls = Vec::new();
    let pushurl_key = format!("remote.{remote_name}.pushurl");
    if let Ok(entries) = cfg.multivar(&pushurl_key, None) {
        let _ = entries.for_each(|entry| {
            if let Ok(val) = entry.value() {
                push_urls.push(val.to_owned());
            }
        });
    }
    let has_push_url_override = !push_urls.is_empty();

    if push_urls.is_empty()
        && let Ok(remote) = repo.find_remote(&remote_name)
        && let Some(url) = remote
            .pushurl()
            .ok()
            .flatten()
            .or_else(|| remote.url().ok())
    {
        push_urls.push(url.to_owned());
    }

    let mut has_url_rewrite_rule = false;
    if let Ok(entries) = cfg.entries(None) {
        let _ = entries.for_each(|entry| {
            if let Ok(name) = entry.name() {
                let lower = name.to_ascii_lowercase();
                if lower.starts_with("url.")
                    && (lower.ends_with(".insteadof") || lower.ends_with(".pushinsteadof"))
                {
                    has_url_rewrite_rule = true;
                }
            }
        });
    }

    let (transport, has_embedded_credentials) = push_urls
        .first()
        .and_then(|u| normalize_github_remote(u))
        .map_or((RemoteTransport::Unsupported, false), |r| {
            (r.transport, r.has_embedded_credentials)
        });

    let hook_path = detect_pre_push_hook(&repo, &cfg);
    let requires_lfs = detect_lfs_requirement(path, &cfg);

    Ok(PushPreflight {
        remote_name,
        effective_push_urls: push_urls,
        has_push_url_override,
        has_url_rewrite_rule,
        has_pre_push_hook: hook_path.is_some(),
        hook_path,
        requires_lfs,
        transport,
        has_embedded_credentials,
    })
}

fn detect_pre_push_hook(repo: &Repository, cfg: &git2::Config) -> Option<PathBuf> {
    let hooks_dir = if let Ok(custom) = cfg.get_string("core.hooksPath") {
        let custom_path = PathBuf::from(custom);
        if custom_path.is_absolute() {
            custom_path
        } else {
            repo.workdir()
                .unwrap_or_else(|| repo.path())
                .join(custom_path)
        }
    } else {
        // Common dir covers linked worktrees sharing hooks with the main repo.
        repo.commondir().join("hooks")
    };

    // Windows lacks POSIX +x bits, so any non-.sample pre-push file blocks automated push.
    let candidate = hooks_dir.join("pre-push");
    if candidate.is_file() {
        return Some(candidate);
    }
    None
}

fn detect_lfs_requirement(workdir: &Path, cfg: &git2::Config) -> bool {
    let attrs_path = workdir.join(".gitattributes");
    if let Ok(content) = fs::read_to_string(&attrs_path)
        && content.lines().any(|line| {
            let trimmed = line.trim();
            !trimmed.starts_with('#') && trimmed.contains("filter=lfs")
        })
    {
        return true;
    }
    if workdir.join(".lfsconfig").is_file() {
        return true;
    }
    // Check only repository-local lfs.* config so global Git for Windows defaults
    // do not falsely block non-LFS repositories.
    if let Ok(local) = cfg.open_level(git2::ConfigLevel::Local)
        && let Ok(mut entries) = local.entries(Some("lfs.*"))
    {
        return entries.next().is_some();
    }
    false
}

/// Evaluates libgit2 push negotiation updates before any pack bytes are transmitted.
pub fn verify_negotiated_updates(
    updates: &[(&str, &str, Oid, Oid)],
    expected: &ExpectedPushUpdate,
) -> Result<(), String> {
    if updates.len() != 1 {
        return Err(format!(
            "expected exactly 1 push update, got {}",
            updates.len()
        ));
    }
    // libgit2 PushUpdate::src() is the current remote target OID and dst() is the proposed new OID.
    let (src_ref, dst_ref, current_remote_oid, proposed_new_oid) = updates[0];
    if src_ref != expected.src_refname || dst_ref != expected.dst_refname {
        return Err(format!(
            "unexpected ref negotiation: {src_ref} -> {dst_ref} (expected {} -> {})",
            expected.src_refname, expected.dst_refname
        ));
    }
    if proposed_new_oid != expected.proposed_new_oid {
        return Err(format!(
            "local commit changed during negotiation: got {proposed_new_oid}, expected {}",
            expected.proposed_new_oid
        ));
    }
    if current_remote_oid != expected.expected_old_oid {
        return Err(format!(
            "remote tip changed during negotiation: got {current_remote_oid}, expected {}",
            expected.expected_old_oid
        ));
    }
    Ok(())
}

/// Performs a single-branch non-forced push with negotiation guard and per-ref status capture.
pub fn push_single_branch_guarded(
    repo_path: &Path,
    remote_url: &str,
    expected: &ExpectedPushUpdate,
    https_token: Option<&str>,
) -> TransportPushResult {
    let repo = match Repository::open(repo_path) {
        Ok(r) => r,
        Err(e) => {
            return TransportPushResult::NegotiationAborted {
                reason: e.message().to_owned(),
            };
        }
    };
    let mut remote = match repo.remote_anonymous(remote_url) {
        Ok(r) => r,
        Err(e) => {
            return TransportPushResult::NegotiationAborted {
                reason: e.message().to_owned(),
            };
        }
    };

    type RefStatusSlot = Arc<Mutex<Option<(String, Option<String>)>>>;
    let negotiation_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let ref_status: RefStatusSlot = Arc::new(Mutex::new(None));
    let expected_clone = expected.clone();
    let neg_err_cb = negotiation_error.clone();
    let status_cb = ref_status.clone();
    let token_owned = https_token.map(str::to_owned);

    let mut callbacks = RemoteCallbacks::new();
    callbacks.credentials(move |_url, _username, allowed| {
        if allowed.is_user_pass_plaintext()
            && let Some(token) = &token_owned
        {
            return Cred::userpass_plaintext("x-access-token", token);
        }
        Err(git2::Error::from_str("credentials required for HTTPS push"))
    });
    callbacks.push_negotiation(move |updates| {
        let tuples: Vec<(&str, &str, Oid, Oid)> = updates
            .iter()
            .map(|u| {
                (
                    u.src_refname().unwrap_or_default(),
                    u.dst_refname().unwrap_or_default(),
                    u.src(),
                    u.dst(),
                )
            })
            .collect();
        if let Err(reason) = verify_negotiated_updates(&tuples, &expected_clone) {
            if let Ok(mut guard) = neg_err_cb.lock() {
                *guard = Some(reason.clone());
            }
            return Err(git2::Error::from_str(&reason));
        }
        Ok(())
    });
    callbacks.push_update_reference(move |refname, status| {
        if let Ok(mut guard) = status_cb.lock() {
            *guard = Some((refname.to_owned(), status.map(str::to_owned)));
        }
        Ok(())
    });

    let mut push_opts = PushOptions::new();
    // Reject server redirects so credentials and updates never leave the approved origin (SEC-03).
    push_opts
        .remote_callbacks(callbacks)
        .follow_redirects(RemoteRedirect::None);
    // Explicit single non-forced refspec (never prefixed with '+').
    let refspec = format!("{}:{}", expected.src_refname, expected.dst_refname);
    match remote.push(&[refspec.as_str()], Some(&mut push_opts)) {
        Ok(()) => {
            if let Ok(guard) = ref_status.lock()
                && let Some((_, Some(msg))) = guard.as_ref()
            {
                return TransportPushResult::ServerRejected {
                    sanitized_reason: msg.clone(),
                };
            }
            TransportPushResult::ServerAccepted
        }
        Err(err) => {
            if let Ok(guard) = negotiation_error.lock()
                && let Some(reason) = guard.as_ref()
            {
                return TransportPushResult::NegotiationAborted {
                    reason: reason.clone(),
                };
            }
            if let Ok(guard) = ref_status.lock()
                && let Some((_, Some(msg))) = guard.as_ref()
            {
                return TransportPushResult::ServerRejected {
                    sanitized_reason: msg.clone(),
                };
            }
            TransportPushResult::ConnectionLostAfterSend {
                reason: err.message().to_owned(),
            }
        }
    }
}

/// Option A read-only comparison fetch targeting a specific remote-tracking ref with no tag downloads or prune.
pub fn fetch_comparison_ref(
    repo_path: &Path,
    remote_url: &str,
    upstream_branch: &str,
    tracking_remote_name: &str,
    https_token: Option<&str>,
) -> Result<Option<String>, PortError> {
    let repo = Repository::open(repo_path).map_err(|e| PortError::Git(e.message().to_owned()))?;
    let mut remote = repo
        .remote_anonymous(remote_url)
        .map_err(|e| PortError::Git(e.message().to_owned()))?;

    let token_owned = https_token.map(str::to_owned);
    let mut callbacks = RemoteCallbacks::new();
    callbacks.credentials(move |_url, _username, allowed| {
        if allowed.is_user_pass_plaintext()
            && let Some(token) = &token_owned
        {
            return Cred::userpass_plaintext("x-access-token", token);
        }
        Err(git2::Error::from_str(
            "credentials required for HTTPS fetch",
        ))
    });

    let mut opts = FetchOptions::new();
    // Disable FETCH_HEAD writes, tag downloads, pruning, and redirects for read-only comparison fetches (GIT-03, SEC-03).
    opts.remote_callbacks(callbacks)
        .download_tags(AutotagOption::None)
        .prune(FetchPrune::Off)
        .update_fetchhead(false)
        .follow_redirects(RemoteRedirect::None);

    let tracking_ref = format!("refs/remotes/{tracking_remote_name}/{upstream_branch}");
    let refspec = format!("refs/heads/{upstream_branch}:{tracking_ref}");
    remote
        .fetch(&[refspec.as_str()], Some(&mut opts), None)
        .map_err(|e| PortError::Git(e.message().to_owned()))?;

    Ok(repo
        .find_reference(&tracking_ref)
        .ok()
        .and_then(|r| r.target().map(|o| o.to_string())))
}

/// Preflights the smart-HTTP receive-pack endpoint with redirects disabled to close libgit2's
/// same-host and http:// downgrade redirect gaps before any push bytes are sent (SEC-03, M0-06).
pub async fn preflight_no_redirect(
    remote_url: &str,
    https_token: Option<&str>,
) -> Result<(), PortError> {
    let trimmed = remote_url.trim_end_matches('/');
    let probe_url = format!("{trimmed}/info/refs?service=git-receive-pack");
    let client = reqwest::Client::builder()
        .redirect(redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| PortError::Network(e.to_string()))?;
    let mut req = client.get(&probe_url);
    if let Some(tok) = https_token
        && !tok.trim().is_empty()
    {
        req = req.header(AUTHORIZATION, format!("Bearer {}", tok.trim()));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| PortError::Network(e.to_string()))?;
    let status = resp.status();
    if status.is_redirection() {
        return Err(PortError::Rejected(format!(
            "unexpected redirect ({status}) rejected by preflight before push"
        )));
    }
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(PortError::Rejected(
            "authentication failed (401) during push preflight".to_owned(),
        ));
    }
    if status == reqwest::StatusCode::FORBIDDEN {
        return Err(PortError::Rejected(
            "permission denied (403) during push preflight".to_owned(),
        ));
    }
    if !status.is_success() {
        return Err(PortError::Network(format!(
            "push preflight returned unexpected status {status}"
        )));
    }
    Ok(())
}

/// Reads the live remote OID for an exact ref via libgit2 `ls-remote` (read-only).
pub fn read_remote_ref_oid_via_ls_remote(
    repo_path: &Path,
    remote_url: &str,
    dst_ref: &str,
    https_token: Option<&str>,
) -> Result<Option<String>, PortError> {
    let repo = Repository::open(repo_path).map_err(|e| PortError::Git(e.message().to_owned()))?;
    let mut remote = repo
        .remote_anonymous(remote_url)
        .map_err(|e| PortError::Git(e.message().to_owned()))?;
    let token_owned = https_token.map(str::to_owned);
    let mut callbacks = RemoteCallbacks::new();
    callbacks.credentials(move |_url, _username, allowed| {
        if allowed.is_user_pass_plaintext()
            && let Some(token) = &token_owned
        {
            return Cred::userpass_plaintext("x-access-token", token);
        }
        Err(git2::Error::from_str(
            "credentials required for remote ref check",
        ))
    });
    let conn = remote
        .connect_auth(Direction::Fetch, Some(callbacks), None)
        .map_err(|e| PortError::Git(e.message().to_owned()))?;
    let heads = conn
        .list()
        .map_err(|e| PortError::Git(e.message().to_owned()))?;
    Ok(heads
        .iter()
        .find(|h| h.name() == dst_ref)
        .map(|h| h.oid().to_string()))
}

/// Collects outgoing commits and changed-file summary for an immutable push preview (PUSH-03).
pub fn collect_push_preview_details(
    repo_path: &Path,
    old_oid_hex: &str,
    new_oid_hex: &str,
) -> Result<(Vec<OutgoingCommit>, Vec<PushChangedFile>), PortError> {
    let repo = Repository::open(repo_path).map_err(|e| PortError::Git(e.message().to_owned()))?;
    let old_oid = Oid::from_str(old_oid_hex).map_err(|e| PortError::Git(e.message().to_owned()))?;
    let new_oid = Oid::from_str(new_oid_hex).map_err(|e| PortError::Git(e.message().to_owned()))?;

    let mut walk = repo
        .revwalk()
        .map_err(|e| PortError::Git(e.message().to_owned()))?;
    walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)
        .map_err(|e| PortError::Git(e.message().to_owned()))?;
    walk.push(new_oid)
        .map_err(|e| PortError::Git(e.message().to_owned()))?;
    walk.hide(old_oid)
        .map_err(|e| PortError::Git(e.message().to_owned()))?;

    let mut commits = Vec::new();
    for item in walk {
        let oid = item.map_err(|e| PortError::Git(e.message().to_owned()))?;
        let commit = repo
            .find_commit(oid)
            .map_err(|e| PortError::Git(e.message().to_owned()))?;
        let oid_str = oid.to_string();
        let short_oid = oid_str.chars().take(7).collect();
        let subject = commit.summary().ok().flatten().unwrap_or("").to_owned();
        let author = commit.author().name().unwrap_or("unknown").to_owned();
        let committed_at = Utc
            .timestamp_opt(commit.time().seconds(), 0)
            .single()
            .unwrap_or_else(Utc::now);
        commits.push(OutgoingCommit {
            oid: oid_str,
            short_oid,
            subject,
            author,
            committed_at,
        });
    }

    let old_tree = repo
        .find_commit(old_oid)
        .and_then(|c| c.tree())
        .map_err(|e| PortError::Git(e.message().to_owned()))?;
    let new_tree = repo
        .find_commit(new_oid)
        .and_then(|c| c.tree())
        .map_err(|e| PortError::Git(e.message().to_owned()))?;
    let diff = repo
        .diff_tree_to_tree(Some(&old_tree), Some(&new_tree), None)
        .map_err(|e| PortError::Git(e.message().to_owned()))?;

    let mut files_by_idx = Vec::with_capacity(diff.deltas().len());
    for delta in diff.deltas() {
        let path = delta
            .new_file()
            .path()
            .or_else(|| delta.old_file().path())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let status = format!("{:?}", delta.status());
        let is_binary = delta.new_file().is_binary() || delta.old_file().is_binary();
        files_by_idx.push(PushChangedFile {
            path,
            status,
            additions: 0,
            deletions: 0,
            is_binary,
        });
    }

    let mut path_index: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, file) in files_by_idx.iter().enumerate() {
        path_index.insert(file.path.clone(), idx);
    }

    let files_cell = std::cell::RefCell::new(files_by_idx);
    let _ = diff.foreach(
        &mut |_delta, _progress| true,
        Some(&mut |delta, _binary| {
            let p = delta
                .new_file()
                .path()
                .or_else(|| delta.old_file().path())
                .map(|v| v.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if let Some(&idx) = path_index.get(&p) {
                files_cell.borrow_mut()[idx].is_binary = true;
            }
            true
        }),
        None,
        Some(&mut |delta, _hunk, line| {
            let p = delta
                .new_file()
                .path()
                .or_else(|| delta.old_file().path())
                .map(|v| v.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if let Some(&idx) = path_index.get(&p) {
                let mut files = files_cell.borrow_mut();
                match line.origin() {
                    '+' => files[idx].additions += 1,
                    '-' => files[idx].deletions += 1,
                    _ => {}
                }
            }
            true
        }),
    );

    Ok((commits, files_cell.into_inner()))
}

/// Computes an on-demand bounded diff for one file between the reviewed remote and local tips.
pub fn read_push_file_diff(
    repo_path: &Path,
    old_oid_hex: &str,
    new_oid_hex: &str,
    file_path: &str,
) -> Result<PushFileDiff, PortError> {
    let repo = Repository::open(repo_path).map_err(|e| PortError::Git(e.message().to_owned()))?;
    let old_oid = Oid::from_str(old_oid_hex).map_err(|e| PortError::Git(e.message().to_owned()))?;
    let new_oid = Oid::from_str(new_oid_hex).map_err(|e| PortError::Git(e.message().to_owned()))?;
    let old_tree = repo
        .find_commit(old_oid)
        .and_then(|c| c.tree())
        .map_err(|e| PortError::Git(e.message().to_owned()))?;
    let new_tree = repo
        .find_commit(new_oid)
        .and_then(|c| c.tree())
        .map_err(|e| PortError::Git(e.message().to_owned()))?;

    let mut opts = DiffOptions::new();
    opts.pathspec(file_path);
    let diff = repo
        .diff_tree_to_tree(Some(&old_tree), Some(&new_tree), Some(&mut opts))
        .map_err(|e| PortError::Git(e.message().to_owned()))?;

    let is_binary = diff
        .deltas()
        .any(|d| d.new_file().is_binary() || d.old_file().is_binary());
    if is_binary {
        return Ok(PushFileDiff {
            path: file_path.to_owned(),
            text: String::new(),
            is_binary: true,
            truncated: false,
        });
    }

    let mut out = String::new();
    let mut lines = 0usize;
    let mut truncated = false;
    let _ = diff.print(DiffFormat::Patch, |_delta, _hunk, line| {
        if truncated {
            return false;
        }
        let chunk = String::from_utf8_lossy(line.content());
        if out.len() + chunk.len() + 1 > MAX_DIFF_BYTES || lines >= MAX_DIFF_LINES {
            truncated = true;
            return false;
        }
        let origin = line.origin();
        if matches!(origin, '+' | '-' | ' ') {
            out.push(origin);
        }
        out.push_str(&chunk);
        lines += 1;
        true
    });

    Ok(PushFileDiff {
        path: file_path.to_owned(),
        text: out,
        is_binary: false,
        truncated,
    })
}

/// Checks whether `ancestor_hex` is an ancestor of (or equal to) `descendant_hex` locally.
pub fn is_fast_forward_ancestor(
    repo_path: &Path,
    ancestor_hex: &str,
    descendant_hex: &str,
) -> Result<bool, PortError> {
    if ancestor_hex == descendant_hex {
        return Ok(true);
    }
    let repo = Repository::open(repo_path).map_err(|e| PortError::Git(e.message().to_owned()))?;
    let anc = Oid::from_str(ancestor_hex).map_err(|e| PortError::Git(e.message().to_owned()))?;
    let desc = Oid::from_str(descendant_hex).map_err(|e| PortError::Git(e.message().to_owned()))?;
    repo.graph_descendant_of(desc, anc)
        .map_err(|e| PortError::Git(e.message().to_owned()))
}

/// Hashes refs (excluding remote tracking refs) and working-tree files for invariant checks.
pub fn snapshot_repo_invariants(path: &Path) -> Result<BTreeMap<String, String>, PortError> {
    let repo = Repository::open(path).map_err(|e| PortError::Git(e.message().to_owned()))?;
    let mut map = BTreeMap::new();
    for reference in repo
        .references()
        .map_err(|e| PortError::Git(e.message().to_owned()))?
    {
        let r = reference.map_err(|e| PortError::Git(e.message().to_owned()))?;
        let name = r.name().unwrap_or_default();
        if name.starts_with("refs/heads/") || name.starts_with("refs/tags/") {
            let val = r.target().map(|o| o.to_string()).unwrap_or_else(|| {
                r.symbolic_target()
                    .ok()
                    .flatten()
                    .unwrap_or_default()
                    .to_owned()
            });
            map.insert(format!("ref:{name}"), val);
        }
    }
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let entry_path = entry.path();
            if entry.file_name() == ".git" || !entry_path.is_file() {
                continue;
            }
            if let Ok(bytes) = fs::read(&entry_path) {
                let mut hasher = Sha256::new();
                hasher.update(&bytes);
                let digest = hex::encode(hasher.finalize());
                map.insert(
                    format!("wt:{}", entry.file_name().to_string_lossy()),
                    digest,
                );
            }
        }
    }
    Ok(map)
}

#[cfg(test)]
mod tests {
    use git2::Signature;
    use tempfile::tempdir;

    use super::*;

    fn init_repo_with_commit(dir: &Path, filename: &str, content: &str) -> (Repository, Oid) {
        let Ok(repo) = Repository::init(dir) else {
            panic!("git init failed");
        };
        assert!(fs::write(dir.join(filename), content).is_ok());
        let Ok(mut index) = repo.index() else {
            panic!("index failed");
        };
        assert!(index.add_path(Path::new(filename)).is_ok());
        assert!(index.write().is_ok());
        let Ok(tree_id) = index.write_tree() else {
            panic!("write_tree failed");
        };
        let oid = {
            let Ok(tree) = repo.find_tree(tree_id) else {
                panic!("find_tree failed");
            };
            let Ok(sig) = Signature::now("Test", "test@example.com") else {
                panic!("sig failed");
            };
            let Ok(oid) = repo.commit(Some("refs/heads/main"), &sig, &sig, "initial", &tree, &[])
            else {
                panic!("commit failed");
            };
            oid
        };
        assert!(repo.set_head("refs/heads/main").is_ok());
        (repo, oid)
    }

    fn add_commit(
        repo: &Repository,
        workdir: &Path,
        filename: &str,
        content: &str,
        msg: &str,
    ) -> Oid {
        assert!(fs::write(workdir.join(filename), content).is_ok());
        let Ok(mut index) = repo.index() else {
            panic!("index failed");
        };
        assert!(index.add_path(Path::new(filename)).is_ok());
        assert!(index.write().is_ok());
        let Ok(tree_id) = index.write_tree() else {
            panic!("write_tree failed");
        };
        let Ok(tree) = repo.find_tree(tree_id) else {
            panic!("find_tree failed");
        };
        let Ok(head_oid) = repo
            .head()
            .and_then(|h| h.target().ok_or_else(|| git2::Error::from_str("no head")))
        else {
            panic!("head failed");
        };
        let Ok(parent) = repo.find_commit(head_oid) else {
            panic!("parent failed");
        };
        let Ok(sig) = Signature::now("Test", "test@example.com") else {
            panic!("sig failed");
        };
        let Ok(oid) = repo.commit(Some("HEAD"), &sig, &sig, msg, &tree, &[&parent]) else {
            panic!("commit failed");
        };
        oid
    }

    #[test]
    fn validates_github_https_urls_strictly() {
        assert!(validate_github_https_url("https://github.com/acme/api.git").is_ok());
        assert!(validate_github_https_url("http://github.com/acme/api.git").is_err());
        assert!(validate_github_https_url("https://token@github.com/acme/api.git").is_err());
        assert!(validate_github_https_url("https://evil.example/acme/api.git").is_err());
    }

    #[test]
    fn detects_hooks_lfs_pushurl_and_rewrite_rules() {
        let Ok(tmp) = tempdir() else {
            panic!("tempdir failed");
        };
        let (repo, _) = init_repo_with_commit(tmp.path(), "README.md", "hello");
        assert!(
            fs::write(
                tmp.path().join(".gitattributes"),
                "*.bin filter=lfs diff=lfs merge=lfs -text\n"
            )
            .is_ok()
        );
        let hooks_dir = repo.commondir().join("hooks");
        assert!(fs::create_dir_all(&hooks_dir).is_ok());
        assert!(fs::write(hooks_dir.join("pre-push"), "#!/bin/sh\nexit 1\n").is_ok());

        if let Ok(mut cfg) = repo.config() {
            let _ = cfg.set_str("remote.origin.url", "https://github.com/acme/api.git");
            let _ = cfg.set_str("remote.origin.pushurl", "https://github.com/other/api.git");
            let _ = cfg.set_str(
                "url.https://mirror.example/.pushInsteadOf",
                "https://github.com/",
            );
        }

        let Ok(pre) = inspect_push_preflight(tmp.path(), "main") else {
            panic!("preflight failed");
        };
        assert!(pre.has_pre_push_hook);
        assert!(pre.requires_lfs);
        assert!(pre.has_push_url_override);
        assert!(pre.has_url_rewrite_rule);
        assert_eq!(
            pre.effective_push_urls,
            vec!["https://github.com/other/api.git".to_owned()]
        );
    }

    #[test]
    fn guarded_push_cancels_on_stale_remote_and_succeeds_on_exact_match() {
        let Ok(bare_dir) = tempdir() else {
            panic!("bare tempdir failed");
        };
        let Ok(work_dir) = tempdir() else {
            panic!("work tempdir failed");
        };
        let Ok(bare_repo) = Repository::init_bare(bare_dir.path()) else {
            panic!("bare init failed");
        };
        let (local_repo, base_oid) = init_repo_with_commit(work_dir.path(), "a.txt", "v1");
        let bare_url = bare_dir.path().to_string_lossy().to_string();

        // Seed bare remote with initial commit.
        let seed_plan = ExpectedPushUpdate {
            src_refname: "refs/heads/main".to_owned(),
            dst_refname: "refs/heads/main".to_owned(),
            expected_old_oid: Oid::ZERO_SHA1,
            proposed_new_oid: base_oid,
        };
        assert_eq!(
            push_single_branch_guarded(work_dir.path(), &bare_url, &seed_plan, None),
            TransportPushResult::ServerAccepted
        );

        let new_oid = add_commit(&local_repo, work_dir.path(), "a.txt", "v2", "second");
        let stale_plan = ExpectedPushUpdate {
            src_refname: "refs/heads/main".to_owned(),
            dst_refname: "refs/heads/main".to_owned(),
            expected_old_oid: Oid::ZERO_SHA1,
            proposed_new_oid: new_oid,
        };
        assert!(matches!(
            push_single_branch_guarded(work_dir.path(), &bare_url, &stale_plan, None),
            TransportPushResult::NegotiationAborted { .. }
        ));
        assert_eq!(
            bare_repo
                .find_reference("refs/heads/main")
                .ok()
                .and_then(|r| r.target()),
            Some(base_oid)
        );

        let good_plan = ExpectedPushUpdate {
            expected_old_oid: base_oid,
            ..stale_plan
        };
        assert_eq!(
            push_single_branch_guarded(work_dir.path(), &bare_url, &good_plan, None),
            TransportPushResult::ServerAccepted
        );
        assert_eq!(
            bare_repo
                .find_reference("refs/heads/main")
                .ok()
                .and_then(|r| r.target()),
            Some(new_oid)
        );
    }

    #[test]
    fn comparison_fetch_preserves_local_tags_branches_and_worktree() {
        let Ok(remote_dir) = tempdir() else {
            panic!("remote tempdir failed");
        };
        let Ok(local_dir) = tempdir() else {
            panic!("local tempdir failed");
        };
        let (remote_repo, base_oid) = init_repo_with_commit(remote_dir.path(), "file.txt", "v1");
        let _ = remote_repo.tag_lightweight(
            "v1.0.0",
            &remote_repo
                .find_object(base_oid, None)
                .unwrap_or_else(|_| panic!("obj")),
            false,
        );
        let remote_url = remote_dir.path().to_string_lossy().to_string();
        let Ok(local_repo) = Repository::clone(&remote_url, local_dir.path()) else {
            panic!("clone failed");
        };
        assert!(fs::write(local_dir.path().join("dirty.txt"), "local-edit").is_ok());

        let new_remote_oid = add_commit(
            &remote_repo,
            remote_dir.path(),
            "file.txt",
            "v2",
            "remote-advance",
        );
        let _ = remote_repo.tag_lightweight(
            "v2.0.0",
            &remote_repo
                .find_object(new_remote_oid, None)
                .unwrap_or_else(|_| panic!("obj2")),
            false,
        );

        let Ok(before) = snapshot_repo_invariants(local_dir.path()) else {
            panic!("before snapshot failed");
        };
        let fetch_head_path = local_repo.path().join("FETCH_HEAD");
        let fetch_head_before = fs::read(&fetch_head_path).ok();
        let fetched = fetch_comparison_ref(local_dir.path(), &remote_url, "main", "origin", None);
        assert_eq!(fetched.ok().flatten(), Some(new_remote_oid.to_string()));
        assert_eq!(
            fs::read(&fetch_head_path).ok(),
            fetch_head_before,
            "comparison fetch must not create or modify FETCH_HEAD"
        );
        let Ok(after) = snapshot_repo_invariants(local_dir.path()) else {
            panic!("after snapshot failed");
        };
        assert_eq!(before, after);
        assert!(local_repo.find_reference("refs/tags/v2.0.0").is_err());

        let Ok(status) = inspect_local_checkout(local_dir.path()) else {
            panic!("status failed");
        };
        assert_eq!(status.working_tree.untracked, 1);
        assert_eq!(status.behind, 1);
    }

    #[test]
    fn libgit2_rejects_cross_origin_redirect_without_following() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::Duration;

        let Ok(target_listener) = TcpListener::bind("127.0.0.1:0") else {
            panic!("target bind failed");
        };
        let Ok(target_addr) = target_listener.local_addr() else {
            panic!("target addr failed");
        };
        let _ = target_listener.set_nonblocking(true);
        let target_hit = Arc::new(AtomicBool::new(false));
        let target_hit_thread = target_hit.clone();
        let target_thread = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_millis(800);
            while std::time::Instant::now() < deadline {
                if let Ok((mut s, _)) = target_listener.accept() {
                    target_hit_thread.store(true, Ordering::SeqCst);
                    let _ = s.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });

        let Ok(redir_listener) = TcpListener::bind("127.0.0.1:0") else {
            panic!("redir bind failed");
        };
        let Ok(redir_addr) = redir_listener.local_addr() else {
            panic!("redir addr failed");
        };
        let _ = redir_listener.set_nonblocking(true);
        let redir_hit = Arc::new(AtomicBool::new(false));
        let redir_hit_thread = redir_hit.clone();
        let redir_thread = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            while std::time::Instant::now() < deadline {
                if let Ok((mut s, _)) = redir_listener.accept() {
                    redir_hit_thread.store(true, Ordering::SeqCst);
                    let _ = s.set_nonblocking(false);
                    let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
                    let mut buf = [0u8; 2048];
                    let _ = s.read(&mut buf);
                    // Use a different hostname (`localhost` vs `127.0.0.1`) because libgit2's
                    // git_net_url_apply_redirect compares host without port.
                    let resp = format!(
                        "HTTP/1.1 302 Found\r\nLocation: https://localhost:{}/evil.git/info/refs?service=git-upload-pack\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        target_addr.port()
                    );
                    let _ = s.write_all(resp.as_bytes());
                    let _ = s.flush();
                    let _ = s.shutdown(std::net::Shutdown::Write);
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });

        let Ok(tmp) = tempdir() else {
            panic!("tempdir failed");
        };
        let _ = Repository::init(tmp.path());
        let redir_url = format!("http://{redir_addr}/repo.git");
        let res = fetch_comparison_ref(tmp.path(), &redir_url, "main", "origin", None);
        let _ = redir_thread.join();
        let _ = target_thread.join();

        let Err(err) = res else {
            panic!("expected redirect rejection, got {res:?}");
        };
        assert!(
            !target_hit.load(Ordering::SeqCst),
            "libgit2 must not contact redirect target when RemoteRedirect::None is set"
        );
        let got_redir_hit = redir_hit.load(Ordering::SeqCst);
        let msg = err.to_string().to_ascii_lowercase();
        assert!(
            got_redir_hit,
            "initial redirect server was never reached; err={msg}"
        );
        assert!(
            msg.contains("redirect") || msg.contains("302"),
            "expected redirect error after hitting 302 server, got: {msg}"
        );
    }

    #[tokio::test]
    async fn preflight_rejects_same_host_and_http_downgrade_redirects() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let Ok(listener) = TcpListener::bind("127.0.0.1:0").await else {
            panic!("bind failed");
        };
        let Ok(addr) = listener.local_addr() else {
            panic!("addr failed");
        };
        let same_host_target =
            format!("http://{addr}/other.git/info/refs?service=git-receive-pack");
        let downgrade_target =
            "http://github.com/acme/api.git/info/refs?service=git-receive-pack".to_owned();
        tokio::spawn(async move {
            for loc in [same_host_target, downgrade_target] {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let raw = format!(
                    "HTTP/1.1 302 Found\r\nLocation: {loc}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(raw.as_bytes()).await;
            }
        });

        let url = format!("http://{addr}/repo.git");
        let same_host = preflight_no_redirect(&url, Some("tok")).await;
        assert!(
            matches!(same_host, Err(PortError::Rejected(ref msg)) if msg.contains("redirect")),
            "same_host={same_host:?}"
        );
        let downgrade = preflight_no_redirect(&url, Some("tok")).await;
        assert!(
            matches!(downgrade, Err(PortError::Rejected(ref msg)) if msg.contains("redirect")),
            "downgrade={downgrade:?}"
        );
    }

    #[test]
    fn collects_outgoing_commits_and_bounded_file_diff() {
        let Ok(tmp) = tempdir() else {
            panic!("tempdir failed");
        };
        let (repo, base_oid) = init_repo_with_commit(tmp.path(), "app.txt", "line1\n");
        let tip_oid = add_commit(&repo, tmp.path(), "app.txt", "line1\nline2\n", "add line2");

        let Ok((commits, files)) =
            collect_push_preview_details(tmp.path(), &base_oid.to_string(), &tip_oid.to_string())
        else {
            panic!("preview details failed");
        };
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].subject, "add line2");
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "app.txt");
        assert_eq!(files[0].additions, 1);

        let Ok(diff) = read_push_file_diff(
            tmp.path(),
            &base_oid.to_string(),
            &tip_oid.to_string(),
            "app.txt",
        ) else {
            panic!("diff failed");
        };
        assert!(!diff.is_binary);
        assert!(!diff.truncated);
        assert!(diff.text.contains("+line2"));
    }

    #[tokio::test]
    #[ignore = "requires outbound internet access to self-signed.badssl.com"]
    async fn sec03_winhttp_and_reqwest_reject_invalid_tls_cert() {
        let reqwest_res = preflight_no_redirect("https://self-signed.badssl.com", None).await;
        println!("REQWEST_BADSSL={reqwest_res:?}");
        assert!(
            reqwest_res.is_err(),
            "reqwest must reject self-signed TLS certificate"
        );

        let Ok(tmp) = tempdir() else {
            panic!("tempdir failed");
        };
        let _ = Repository::init(tmp.path());
        let winhttp_res = fetch_comparison_ref(
            tmp.path(),
            "https://self-signed.badssl.com/repo.git",
            "main",
            "origin",
            None,
        );
        println!("WINHTTP_BADSSL={winhttp_res:?}");
        assert!(
            winhttp_res.is_err(),
            "libgit2 WinHTTP must reject self-signed TLS certificate"
        );
    }
}
