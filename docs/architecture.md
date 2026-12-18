# RepoPilot Architecture & M0 ADRs

Recorded at Milestone M0 exit review on branch `feature/m0-validation` (2026-12-17).

## Workspace Dependency Graph (ADR-001)

The six-crate Cargo workspace enforces PRD section 5.1 boundaries at compile time:

- `repopilot-domain` (no internal deps): pure models and rules (`identity`, `sync`, `activity`, `push`, `freshness`).
- `repopilot-strings` (no internal deps): centralized UI text catalog (`AGENTS.md` UI Text Management).
- `repopilot-app` -> `repopilot-domain`: port traits, `PushCoordinator` (one-shot preview consumption + pre-send drift check + post-push verification), and `GenerationGate`.
- `repopilot-adapters` -> `repopilot-domain`, `repopilot-app`: `redb`, `keyring`, `git2`, `reqwest`, `notify`, sanitized rotating logs, and test doubles.
- `repopilot-ui` -> `repopilot-domain`, `repopilot-app`, `repopilot-strings`: `eframe`/`egui`/`egui_extras` implementing [DESIGN.md](../DESIGN.md) (Moss Console).
- `repopilot-desktop` -> `repopilot-app`, `repopilot-adapters`, `repopilot-ui`, `repopilot-strings`.

**Verified:** `cargo tree -p repopilot-ui --depth 2` confirms zero dependency on `git2`, `octocrab`, `reqwest`, `redb`, or `keyring`.

## TLS Backends & Windows Build Toolchain (ADR-002)

- **Native TLS confirmed:** `libgit2-sys v0.18.9+1.9.8` build log emits `cargo:rustc-link-lib=winhttp`, confirming Windows native WinHTTP TLS with zero OpenSSL DLL dependency. `reqwest v0.13.5` is configured with `native-tls` (`schannel`).
- **Consolidated (post-M4):** Removed unused `octocrab v0.55.5` from `Cargo.toml` and `crates/repopilot-adapters/Cargo.toml`, dropping `aws-lc-sys` / `aws-lc-rs` and trimming `cargo metadata --filter-platform x86_64-pc-windows-gnu` from `321` to `274` crates (`-47`). `cargo tree -i rustls` and `cargo tree -i ring` both return empty on the active Windows graph; all GitHub REST calls use `reqwest` (`native-tls`/`schannel`).
- **Windows GNU linker trap:** On machines where both LLVM-MinGW (`clang` / `compiler-rt`) and WinLibs GCC (`libgcc` / `libgcc_eh`) are installed, `x86_64-pc-windows-gnu` requires WinLibs GCC `mingw64\bin` ahead of LLVM-MinGW in `PATH`. CI runs on `windows-latest` MSVC.

## `libgit2` Push Negotiation OID Ordering (ADR-003)

In `git2 v0.21.0` (`src/push_update.rs`), `PushUpdate` fields are counter-intuitive:

- `src()` returns the **current target OID on the remote** (`Oid::ZERO_SHA1` if the remote branch does not exist).
- `dst()` returns the **proposed new target OID** from the local branch.

Our M0 bare-repo integration test (`guarded_push_cancels_on_stale_remote_and_succeeds_on_exact_match`) caught the swapped interpretation immediately. Both stale-remote abort (`NegotiationAborted`) and exact-match fast-forward (`ServerAccepted`) now pass against a real local bare repository.

## HTTP 304 vs Redirect Policy (ADR-004)

`reqwest::StatusCode::is_redirection()` returns `true` for the entire `3xx` range, including `304 Not Modified`. `GitHubRestAdapter::fetch_repos_page` must check `StatusCode::NOT_MODIFIED` **before** rejecting redirects (`301`/`302`/`303`/`307`/`308`). Caught and fixed during M0 mock-server verification (`handles_pagination_304_redirect_and_rate_limit`).

## Publishing Stop-Condition Gate (ADR-005)

**Decision:** Live publishing remains **disabled** in M0 (confirm button rendered disabled in `repopilot-ui`) until all remaining `PUSH-04`/`SEC-03` checks pass in M3:

1. Live HTTPS push and per-ref rejection test against a disposable GitHub sandbox repository with a fine-grained PAT.
2. Verified invalid-certificate rejection under `libgit2`'s Windows WinHTTP transport (not only `reqwest`).
3. **Mandatory redirect preflight (`reqwest` `Policy::none()`):** Source inspection of `libgit2 v1.9.8` revealed two upstream redirect limitations even when `RemoteRedirect::None` is explicitly set (both `FetchOptions` and `PushOptions` now set it, overriding the `RemoteRedirect::Initial` default):
   - `src/util/net.c:1011-1019` (`git_net_url_apply_redirect`) checks only hostname (`git__strcasecmp(original->host, tmp.host)`), ignoring **port** and allowing same-host redirects (for example `github.com/a` to `github.com/b`).
   - `src/libgit2/transports/winhttp.c:1223-1239` skips `git_net_url_apply_redirect` when a `302` `Location:` starts with `http://` and replays the original URL instead of returning a redirect error.
   - Cross-hostname `https://` redirect rejection (`127.0.0.1` -> `localhost`) **is** verified by `libgit2_rejects_cross_origin_redirect_without_following`. Before M3 enables live publishing, preflight the target URL with `reqwest` (`Policy::none()`) to reject any `3xx` response (including same-host redirects).

## Option A SSH Comparison Fetches (ADR-006)

- Local checkouts using SSH remotes are normalized for display matching (`normalize_github_remote`) and read-only comparison refs are fetched over the verified GitHub HTTPS URL using the connection credential (`fetch_comparison_ref`), with `AutotagOption::None`, `FetchPrune::Off`, `update_fetchhead(false)`, and `RemoteRedirect::None`.
- `comparison_fetch_preserves_local_tags_branches_and_worktree` verified via SHA-256 snapshot hashing and exact byte comparison that local branches, local tags, working-tree files, and `.git/FETCH_HEAD` are unchanged during comparison fetches.
- Publishing remains strictly HTTPS-only in v1.0.

## Portable Packaging & DLL Audit (ADR-007)

Measured from `cargo build --release --locked` on `x86_64-pc-windows-gnu` (after switching `eframe` from `wgpu` to `glow` and enabling `RemoteRedirect::None` + `update_fetchhead(false)`):

- `target/release/repopilot-desktop.exe`: `22,128,801` bytes (~21.1 MB, default unstripped release profile).
- `dist/repopilot-win64-m0.zip`: `7,256,451` bytes (~6.9 MB), SHA-256 `F6CC2987F2A7C7259C74DF9C7532D8A90725A99028277A1511D6C685AEA5FC76`.
- `objdump -p` confirmed **only built-in Windows system DLLs** are imported (no `libgcc_s_seh-1.dll`, `libwinpthread-1.dll`, `libstdc++-6.dll`, OpenSSL DLLs, or VC++ redistributable). Includes `OPENGL32.dll`, `uiautomationcore.dll` (AccessKit for Windows Narrator), and `dwrite.dll` (system fonts via `egui_system_font_provider`, avoiding redistribution of proprietary Windows font files).
- Clean-`PATH` smoke test (`PATH=C:\Windows\System32;C:\Windows`) exited `0` for both `--version` (`repopilot 0.1.0`) and `--self-check` (`repopilot self-check ok (theme=moss-console, preview_rows=500, ui_ready=true)`).

### Renderer Backend Benchmark: `wgpu` vs `glow` (`NFR-04`, `NFR-06`)

Measured on Windows 11 x64 (`12` logical cores) running `target/release/repopilot-desktop.exe` with the identical 500-row Moss Console UI shell:

| Metric | `wgpu` (default) | `glow` (selected) | Target |
| --- | ---: | ---: | --- |
| Working set RAM (t=0 s) | `308.50 MB` | `80.68 MB` | `< 250 MB` |
| Working set RAM (t=6 s) | `307.07 MB` | `80.68 MB` | `< 250 MB` |
| Idle CPU (6 s, 12 cores) | `0.065%` | `0.022%` | `< 2%` |
| Release `.exe` size | `32,818,654` B (~31.3 MB) | `22,128,801` B (~21.1 MB) | Smaller portable |
| Portable `.zip` size | `10,617,846` B (~10.1 MB) | `7,256,451` B (~6.9 MB) | Smaller portable |
| Cold release build time | `8m 30s` | `2m 46s` | Faster CI |
| UIA descendants | `149` | `149` | AccessKit parity |

**Decision:** Adopt `eframe`'s `glow` (OpenGL) backend as the default for v1.0 (`-73.7%` working set RAM, `~169 MB` headroom under the `< 250 MB` budget, `3.1x` faster clean release builds, identical `149`-node UIA tree). Note: OpenGL driver availability on minimal/virtual Windows VMs must be verified during M4 clean-VM testing.

- **UIA focus-order follow-up (resolved in M1):** Moved the Context Dock inline after the table inside `CentralPanel` (no `Panel::bottom` before `CentralPanel`) so AccessKit/Narrator traverses Title -> Nav -> Filters/Search -> Table -> Context Dock.
- **M1 runtime measurement (live `redb` + `notify` + `git2` worker wired):** `79.18 MB` working set RAM (t=0 s and t=6 s), `0.043%` idle CPU (6 s, 12 cores), `cache.redb` created cleanly under isolated `%LOCALAPPDATA%\RepoPilot\`, `26` clean UIA nodes on first-launch empty onboarding, `CLOSED_CLEAN: True`. Binary grew from `22.1 MB` (M0 UI shell, adapters dead-code-stripped) to `36.3 MB` (`dist/repopilot-win64-m1.zip`: `12,021,425` B, SHA-256 `D318B805D70AE5280FD33E19EF8128020D4C7A6D6C1D8B4186D1C64CEDEEED18`) now that `git2`, `redb`, and `notify` are actively linked.
- **M2 runtime measurement (GitHub REST monitoring + Tokio runtime + Activity/Settings wired):** `79.76 MB` working set RAM (t=0 s and t=6 s), `0%` idle CPU (6 s, 12 cores), `cache.redb` created cleanly under isolated `%LOCALAPPDATA%\RepoPilot\`, `CLOSED_CLEAN: True`. UIA trees verified across Dashboard (`27`), Activity (`21`), Operations (`13`), and Settings (`46`) including AccessKit labels for `Owner scope`, `Fine-grained personal access token`, and `Excluded directory names`. `target/release/repopilot-desktop.exe`: `37,633,316` B (~35.9 MB); `dist/repopilot-win64-m2.zip`: `12,458,479` B (~11.9 MB), SHA-256 `87F74207067CF374C51A0AC9EF5322144002ED388C321C1E544C78E799E23A0C`; `objdump -p` imports built-in Windows DLLs only (`WINHTTP.dll`, `OPENGL32.dll`, `uiautomationcore.dll`, etc.).
- **M3 runtime measurement (Safe publishing + Push Review modal + Operations/diagnostics wired):** `79.43 MB` working set RAM (t=0 s) and `80.23 MB` (t=6 s), `0.5193%` idle CPU (6 s, 12 cores), `cache.redb` created cleanly under isolated `%LOCALAPPDATA%\RepoPilot\`, `CLOSED_CLEAN: True`. UIA trees verified across Dashboard (`27`), Activity (`21`), Operations (`18`, including `Copy sanitized diagnostic` confirmed live via `Sanitized diagnostic copied`), and Settings (`48`, including `Allow publishing with this token` toggle). `target/release/repopilot-desktop.exe`: `37,864,877` B (~36.1 MB); `dist/repopilot-win64-m3.zip`: `12,540,337` B (~12.0 MB), SHA-256 `FA1362AEAEF1CDAFD9732339466A2FC095443184F2C10F6FB36039D6C3BA6F31`.
- **M4 release candidate package (`portable .exe / .zip`, confirmed by user):** `77.19 MB` working set RAM (t=0 s and t=6 s), `0%` idle CPU (6 s, 12 cores), UIA trees verified across Dashboard (`27`), Activity (`21`), Operations (`20`, including `Load recent logs` and `Copy sanitized diagnostic`), and Settings (`48`). Package `dist/repopilot-v0.1.0-win64-portable.zip` (rebuilt after removing unused `octocrab`: `12,485,826` B vs `12,561,984` B, `-76,158` B; SHA-256 `D350D2BCC16C3099E762E041CDB5AE411F89E3B2210CFAC26C0F4134787C9172`) bundles `RepoPilot.exe` (`37,638,837` B vs `37,889,339` B, `-250,502` B), `README.md`, `CHANGELOG.md`, and `THIRD_PARTY_LICENSES.txt` (`274` Windows x64 crates; `deny.toml` updated for `0BSD`, `MIT-0`, `Unlicense`, `BSL-1.0`, `OFL-1.1`, `Ubuntu-font-1.0`). Extracted clean-`PATH` smoke test exited `0` for `--version` and `--self-check`.
- **GA checks verified on this workstation (post-M4):** Real NTFS junction-cycle test (`t02_skips_real_ntfs_junction_cycle_without_looping`) passed via `mklink /J` (`checkouts.len() == 1`, `skipped_cycles >= 1`). Live `SEC-03` invalid TLS certificate rejection (`sec03_winhttp_and_reqwest_reject_invalid_tls_cert`) passed against `https://self-signed.badssl.com` without altering OS cert stores (`reqwest` Schannel error and `libgit2` WinHTTP `"unknown certificate check failure"`).
- **Remaining manual/external checks (tracked in [ga-verification-checklist.md](ga-verification-checklist.md)):** Live GitHub disposable sandbox push (per-ref rejection and fast-forward), live `api.github.com` 235-repo/org PAT onboarding and pending-approval check, live Windows Credential Manager locked-vault check, interactive Narrator speech pass, 100%/150%/200% DPI visual check, `NFR-05` multi-sample 1,000-file p95 timing, 10-minute idle soak, `cargo deny check`, and clean second-VM OpenGL GUI launch.

## Log Sanitization & Credential Storage (ADR-008)

- `LogSanitizer` redacts registered PAT values, `Bearer`/`token`/`Basic` header values, and embedded URL credentials including key-value prefixes such as `url=https://user:pw@host` (caught by M0 unit test).
- `CredentialBroker` stores secrets via `keyring v4.2.0` (Windows Credential Manager) with explicit opt-in fallback to `Zeroizing<String>` session-only memory; manual `Debug` impl never prints secret contents.
- `redb v5.0.1` commits snapshots and derived events in a single write transaction, records `schema_version`, creates a backup before version mismatches, and rejects corrupt files without panicking.

## M2 Disconnect Purge & Retention (ADR-009)

- Disconnecting a GitHub connection removes its stored credential via `CredentialBroker::clear`, drops its `ConnectionRecord` and `GitHubRepoRecord` rows, deletes private-repo `ActivityEvent` rows unique to that connection, removes matching `branch_snapshots`, `tag_snapshots`, and `sync_states` entries in `redb` (`purge_repo_snapshots_and_sync`), and clears `linked_repo_id` / `remote_sync_label` on affected checkouts without modifying local files or Git config (`SEC-06`).
- `ClearLocalData` clears all cached `redb` tables (preserving `meta.schema_version`) and removes credentials from `CredentialBroker` while leaving local checkout directories untouched (`SEC-05`).
- Activity events expire after 90 days and cached commit summaries cap at 500 per repository (`enforce_retention`).
- `AppCommand::connect_github` moves the UI's plaintext token buffer directly into `Zeroizing<String>` via `std::mem::take`, and `AppCommand`'s manual `Debug` implementation prints `"[REDACTED]"`.
- `AppPreferences` persists `offline_mode` and `background_paused` with `#[serde(default)]` for M1 `cache.redb` backward compatibility.

## M3 Safe Publishing Preflight & Local LFS Scoping (ADR-010)

- Every live HTTPS push in `Git2PushTransport` runs `preflight_no_redirect` (`reqwest` `Policy::none()`, 10 s timeout) against `{url}/info/refs?service=git-receive-pack` before invoking `libgit2`, closing `libgit2 v1.9.8`'s host-only `net.c:1011-1019` and `http://` downgrade `winhttp.c:1223-1239` redirect gaps. Verified by `preflight_rejects_same_host_and_http_downgrade_redirects` and `libgit2_rejects_cross_origin_redirect_without_following` (with non-blocking accept socket race fixed).
- Connections default to `allow_push: false` (`#[serde(default)]` for M2 `cache.redb` compatibility); users explicitly opt in per connection in Settings, while GitHub server-side permission and branch-protection checks remain authoritative (`PUSH-01`).
- **Real bug caught in M3:** `detect_lfs_requirement` originally called `repo.config().entries(Some("lfs.*"))`, which reads global/system Git for Windows configuration and falsely blocked non-LFS repositories. Fixed to check `.gitattributes` (`filter=lfs`), `.lfsconfig`, and `ConfigLevel::Local` `lfs.*` entries only.
- `PushCoordinator` persists `InFlightPersisted` before sending, consumes each `preview_id` once, locks per `shared_git_dir_id`, verifies post-push OID via live remote read, and never auto-retries uncertain outcomes (`ReconcileOperation` updates to `"Commit found on remote (author not inferred)"` when matched).

## v1.1 Bulk Pushes, Schema v2 Migration & In-App Alerts (ADR-011)

- `redb` `CURRENT_SCHEMA_VERSION` is bumped from `1` to `2` with `saved_groups` and `bulk_batches` tables. Because Windows locks open database files (OS error 33), `RedbStore::open` reads `KEY_SCHEMA_VERSION` via `peek_schema_version` and drops the handle before copying `.v{n}.redb.bak` prior to migrating (`t17_schema_v1_to_v2_migration_creates_backup_and_preserves_data`).
- `BulkPushCoordinator` (`repopilot-app::bulk`) executes approved items strictly one at a time through `PushCoordinator`, reusing `build_push_preview` and blocking duplicate normalized `(destination_url, destination_ref)` pairs before confirm. `Stop remaining` cancels only unsent items; `OutcomeUnknown` and auth errors pause the batch automatically.
- `NotificationPreferences` defaults to `enabled: false` and `hide_private_subjects: true`, coalescing burst events inside RepoPilot with `coalesce_alerts`. Native Windows tray/toast crates are intentionally deferred until vetted (`AGENTS.md` section 10), keeping the active dependency graph unchanged with zero dead controls.
- **v1.1 `T14` release check (schema v2):** `NFR-01` cold load `p50=69.55 ms` / `p95=87.46 ms`, `NFR-02` filter+sort `p50=0.009 ms` / `p95=0.079 ms`, `NFR-05` watcher edit-to-inspect `771.35 ms`, `NFR-07` pending op recovered `True`.

## PRD Section 10 Gate Check #1

| Assumption | Status after M0 | Follow-up gate |
| --- | --- | --- |
| 500 repos / 100 checkouts scale | 500-row virtualized `egui_extras` table fixture built; interactive latency benchmark pending M4 (`T14`) | M1 / M4 |
| Fine-grained PATs per owner | `CredentialBroker` + `keyring` verified; live org/pending-approval onboarding test pending disposable sandbox | M2 |
| HTTPS-only push (SSH matched) | Option A fetch & URL validation implemented; live WinHTTP redirect/cert test pending | M3 |
| Single-repo push before v1.1 bulk | `PushCoordinator` enforces single-ref, one-shot preview consumption | M3 |
| Active-window monitoring only | No tray/service dependencies added | v1.1 |
