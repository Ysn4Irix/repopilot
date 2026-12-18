# Changelog

All notable changes to RepoPilot are documented in this file. Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versioning follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - Unreleased (Release Candidate on `feature/m4-release-candidate`)

### Added
- **Local inventory (M1):** Folder-root scanner supporting linked worktrees, bare repository detection, exclusion rules, symlink/reparse-point cycle guards, permission-error isolation, `notify` file watcher (750 ms debounce) with 30 s active / 5 min inactive fallback checks, `GIT-01`/`GIT-02` graph comparison (synced, ahead, behind, diverged, unborn, detached, no upstream, shallow/unknown), on-demand changed-file listing, Favorite/Hide/Relocate/Forget/Open folder actions, and persisted `redb` cache/preferences.
- **GitHub monitoring (M2):** Fine-grained PAT connections stored via Windows Credential Manager (`keyring` with explicit opt-in session-only memory fallback), paginated `/user/repos` discovery preserving partial scans, normalized host/owner/repo remote matching and manual Link/Unlink, Option A HTTPS read-only comparison fetches for linked SSH checkouts (`AutotagOption::None`, `FetchPrune::Off`, `update_fetchhead(false)`, `RemoteRedirect::None`), commit and tag baseline/diff engine (fast-forward, history-rewrite detection, partial-page gap guard, annotated tag peeling cache, incomplete-scan protection), 20% interactive rate-budget reserve, backoff, sleep-once overdue checks, offline mode, background pause, live Activity feed with filters and mark-read actions, and private-data disconnect purge (`SEC-06`).
- **Safe single-branch HTTPS publishing (M3):** Mandatory `reqwest` `Policy::none()` redirect preflight (rejecting all `3xx` including same-host and `http://` downgrade redirects), `libgit2` `push_negotiation` OID verification (`PushUpdate::src()` = current remote target, `dst()` = proposed new OID), preflight blocking for read-only connections, archived repos, SSH remotes, embedded URL credentials, URL rewrite rules (`insteadOf`/`pushInsteadOf`), multiple/mismatched push targets, conflicts, active merge/rebase/cherry-pick, `pre-push` hooks, and repository-local Git LFS configs. Added immutable Push Review modal (Cancel focused by default, paged outgoing commits, changed-file summary, bounded on-demand diffs), per-`shared_git_dir_id` locking, `InFlightPersisted` crash recovery, and Operations screen with `Check remote` reconciliation.
- **Release candidate tooling (M4):** Sanitized rotating diagnostic log viewer (`Load recent logs` + review-before-copy preview), `T14` release benchmark fixture (`500` repos, `100` checkouts, `20,000` events, `35` filter/sort runs, watcher edit-to-inspect latency, `redb` crash-reopen integrity), complete end-user documentation, and portable Windows x64 `.zip` packaging with `THIRD_PARTY_LICENSES.txt` and SHA-256 checksum.

### Fixed
- Swapped `libgit2` `PushUpdate::src()`/`dst()` interpretation caught by M0 bare-repository testing.
- Checked HTTP `304 Not Modified` ahead of `StatusCode::is_redirection()` in `GitHubRestAdapter`.
- Handled key-value URL prefixes (such as `url=https://user:pw@host`) in `LogSanitizer::redact_url_userinfo`.
- Fixed UIA/Narrator focus order by rendering the Context Dock inline after the table inside `CentralPanel`.
- Scoped `detect_lfs_requirement` to repository-local `lfs.*` config so global Git for Windows defaults do not falsely block non-LFS repositories.
- Switched `eframe` rendering backend from `wgpu` to `glow`, reducing idle working-set RAM from `307.07 MB` to `~80 MB` (`NFR-04`).
- Added missing AccessKit labels for `Owner scope`, `Fine-grained personal access token`, and `Excluded directory names`.

### Removed
- Removed unused `octocrab` dependency (`Cargo.toml` and `crates/repopilot-adapters/Cargo.toml`), consolidating GitHub REST onto `reqwest` (`native-tls`/`schannel`) and dropping `aws-lc-sys`, `aws-lc-rs`, and `47` Windows x64 crates from `cargo metadata` (`321` -> `274`).

### Known Limitations
- Publishing supports a single existing tracked branch over `https://github.com/` only. SSH pushes, bulk pushes (v1.1), tag creation/publishing (v1.2+), and new branch publishing are not included in v0.1.0.
- External/manual acceptance items still open before public GA sign-off are tracked in [docs/plans/repopilot-v1.md](docs/plans/repopilot-v1.md) and [docs/benchmarks-m4.md](docs/benchmarks-m4.md).
