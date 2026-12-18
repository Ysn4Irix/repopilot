# Changelog

All notable changes to RepoPilot are documented in this file. Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versioning follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.3.0] - 2026-12-18

### Added
- **Windows executable icon resource:** Added `crates/repopilot-desktop/repopilot.rc` and zero-dependency `build.rs` to embed `assets/repopilot-icon.ico` into the PE `.rsrc` section on Windows (`windres` on GNU, `rc.exe` via `PATH` or Windows Kits 10 on MSVC).

## [1.2.0] - 2026-12-18

### Added
- **Brand icon (Branch Compass):** Added Moss Console vector/raster icon assets (`assets/repopilot-icon.svg`, `.png`, multi-size `.ico`, and `64x64` `.rgba`), wired the embedded desktop window and taskbar icon via `ViewportBuilder::with_icon` (zero new dependencies), and displayed the icon in `README.md`.

### Fixed
- **Release console popup:** Enabled `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` in `repopilot-desktop` so Windows release builds compile as `Windows GUI` and no longer open a `cmd` console window on launch (debug builds keep console output).
- **Smooth button hover:** Set `animation_time = 0.18`, `expansion = 0.0`, and constant `1.0 px` hover borders in `repopilot-ui::theme` (keeping keyboard focus rings intact), and routed buttons through smooth `cubic_out` background-fade helpers with `0%` idle CPU overhead.

### Changed
- Polished `README.md` with verified capabilities, quick start/CLI flags, keyboard shortcuts, measured release benchmarks, publishing support matrix, security/privacy details, troubleshooting, and workspace layout.

## [1.1.0] - 2026-12-18

Initial portable Windows 11 x64 release combining the M0-M4 baseline and v1.1 selective bulk pushes, saved groups, and opt-in coalesced in-app alerts.

### Added
- **Selective sequential bulk pushes (`BULK-01` to `BULK-04`):** Explicit Dashboard `Sel` checkboxes, `Select visible` / `Clear selection` controls, hidden-selection disclosure when filters hide selected checkouts, duplicate-destination blocking across normalized `(url, ref)` pairs, **Bulk Push Review modal** (Cancel default focus, `Escape` cancels, confirm disabled when zero eligible), `BulkPushCoordinator` sequential execution via `PushCoordinator` with pause on `OutcomeUnknown` or auth failure, and **Operations** batch progress/summary cards with `Stop remaining` and `Review failed selection`.
- **Saved groups and opt-in coalesced in-app alerts (`BULK-05`):** Persisted `saved_groups` and `bulk_batches` tables in `redb` schema v2, Dashboard group filter buttons, Settings saved-group editor, and opt-in coalesced in-app activity alerts (`enabled: false`, `hide_private_subjects: true` by default) hooked into both commit and tag observation diffs. Native Windows tray/toast bindings remain deferred pending crate vetting.
- **1,000-file watcher benchmark (`NFR-05`):** Added `bench_t14::nfr05_thousand_file_watcher_multisample` (`10` samples: `p50=811.29 ms`, `p95=824.95 ms`, `max=824.95 ms`), plus 10-minute idle soak verification (`78`-`80.82 MB` RAM, `0.0497%` avg CPU, `CLOSED_CLEAN=True`).

### Fixed
- Simplified `should_ignore_watch_path` in `repopilot-adapters` to resolve Rust 1.100 `clippy::needless_bool`.
- Pinned explicit versions on internal workspace path dependencies in `Cargo.toml` to satisfy `cargo-deny` `wildcards = "deny"`.
- Released the `redb` database handle in `RedbStore::open` before copying `.v{n}.redb.bak` backups so Windows mandatory file locks (OS error 33) do not break schema v1 -> v2 upgrades.
- Preserved `prefs.notifications` in worker `SavePreferences` handling so UI preference saves cannot clobber concurrent notification toggle updates.

### Changed
- Replaced unmaintained `chrono` (`RUSTSEC-2026-0543`) across all crates with `jiff 1.1.1` (`std` + `serde`, `Unlicense OR MIT`, zero tzdb bloat; RFC 3339 wire-compatible with existing `cache.redb` timestamps).

### Removed
- Removed unused dependencies flagged by Rust 1.100 (`tracing-subscriber` workspace-wide, `tracing` from `repopilot-app`, and `thiserror` from `repopilot-domain`).

### Known Limitations & Waivers
- Native Windows tray/toast bindings remain deferred pending crate vetting; alerts stay in-app.
- External/manual checks 1-5 in [docs/ga-verification-checklist.md](docs/ga-verification-checklist.md) (live disposable GitHub sandbox push, live `api.github.com` 235-repo/org PAT test, locked Credential Manager vault test, interactive Narrator/DPI pass, and clean second-VM OpenGL launch) were explicitly waived by the owner on 2026-12-18 for this release.

## [0.1.0] - Pre-release baseline (not tagged separately)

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
