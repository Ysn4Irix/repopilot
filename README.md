<img src="assets/repopilot-icon.svg" alt="RepoPilot icon" width="64" height="64">

# RepoPilot

Local-first Windows 11 x64 desktop dashboard for monitoring GitHub repositories (commits and tags), inspecting local Git checkouts, and publishing existing tracked HTTPS branches with explicit review before anything leaves your machine. Built in Rust with `eframe`/`egui` (`glow`), `git2` (vendored `libgit2` over WinHTTP), `reqwest` (`native-tls`/Schannel), `tokio`, `redb`, `notify`, `keyring`, and `jiff`.

> **Current release:** `v1.3.0` (prepared and tagged locally on `main`, not yet pushed; portable Windows 11 x64 `.exe`/`.zip` package). Local automated checks, the 10-minute idle soak (`NFR-04`), and the 1,000-file watcher benchmark (`NFR-05`) pass. External/manual checks 1-5 were explicitly waived by the project owner on 2026-12-18 and are recorded as waived in [docs/ga-verification-checklist.md](docs/ga-verification-checklist.md).

## Capabilities

- **Local checkout inventory:** Scans overlapping folder roots, linked worktrees, and bare repositories with exclusion lists, NTFS junction/symlink cycle guards, and isolated permission errors. Watches checkouts with `notify` (750 ms debounce, 30 s active and 5 min inactive fallbacks) and classifies working trees and branch graphs (`Synced`, `Ahead`, `Behind`, `Diverged`, `Unborn`, `Detached`, `Upstream missing`, shallow/unknown). Supports Favorite, Hide, Relocate, Forget, Open folder, and on-demand changed-file inspection.
- **GitHub monitoring:** Connects via fine-grained personal access tokens scoped per owner, runs paginated `/user/repos` discovery while preserving partial scans, matches renamed/HTTPS/SSH remotes to canonical GitHub repository IDs with manual Link/Unlink, and runs read-only Option A HTTPS comparison fetches for linked SSH checkouts. Tracks commits, annotated tag peels, history rewrites, and partial-page gaps with a 20% interactive rate-limit reserve, bounded backoff, offline mode, and pause controls.
- **Safe single-branch HTTPS publishing:** Enforces a mandatory `reqwest` `Policy::none()` redirect preflight (rejecting all `3xx` responses, including same-host and `http://` downgrade redirects) and `libgit2` `push_negotiation` OID verification. Opens an immutable **Review push plan** modal (Cancel focused by default, paged outgoing commits, bounded 64 KiB/400-line file diffs), persists `InFlightPersisted` intent before sending, locks per `shared_git_dir_id`, and reconciles uncertain outcomes via **Operations > Check remote** without ever auto-retrying a push.
- **Selective sequential bulk pushes (`BULK-01` to `BULK-04`):** Uses explicit Dashboard selection checkboxes, `Select visible` / `Clear selection` controls, and a hidden-selection count whenever filters hide selected rows. Blocks duplicate normalized `(url, ref)` destinations before confirm, runs approved pushes one at a time through `PushCoordinator`, pauses automatically on `OutcomeUnknown` or auth failure, supports `Stop remaining` (leaving already-pushed repos intact), and offers `Review failed selection` for retryable items.
- **Saved groups and opt-in in-app alerts (`BULK-05`):** Stores saved groups and bulk batch history in `redb` schema v2 with automatic `.v{n}.redb.bak` backups before migration. Includes opt-in coalesced **in-app** activity alerts (`enabled: false`, `hide_private_subjects: true` by default) for commits, tags, and history rewrites. Native Windows tray and toast bindings remain deferred until a compatible crate is vetted.
- **Diagnostics and accessibility:** Light and Dark themes (`Moss Console`, defined in [DESIGN.md](DESIGN.md)), inline Context Dock matching UIA/Narrator reading order, sanitized rotating daily log viewer (`Load recent logs`, review before copy), and zero telemetry.

## Quick start

### Portable Windows package

1. Download or build the portable zip (`repopilot-win64.zip` from a release, or `target\release\repopilot-desktop.exe` when building from source).
2. Extract to any folder on Windows 11 x64 with OpenGL support. No preinstalled Git, Node.js, Python, VC++ redistributable, or database server is required.
3. Run `repopilot.exe` (or `repopilot-desktop.exe`). Optional CLI flags:
   - `--version`: prints `repopilot 1.3.0` and exits (in release GUI-subsystem builds, redirect stdout such as `Start-Process -Wait -RedirectStandardOutput` to capture it).
   - `--self-check`: initializes the detached UI shell, prints theme, renderer, and cache path, and exits `0`.
4. Add a local folder root from the Dashboard to work offline, or open **Settings** to connect a fine-grained GitHub PAT.

### Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+K` | Switch to Dashboard and focus repository search |
| `F5` | Refresh local checkouts (and GitHub when connected and online) |
| `Escape` | Cancel/close the active Push Review, Bulk Push Review, Push Blocked, or Relocate dialog |

## Measured profile (release build, this workstation)

| Metric | Result | Target / Note |
| --- | --- | --- |
| `NFR-01` cold cache load (`500` repos, `100` checkouts, `20,000` events) | `p50=151.27 ms`, `p95=183.86 ms` | `<= 2,000 ms` (`bench_t14` on `jiff 1.1.1`) |
| `NFR-02` filter + sort (`35` repeated runs) | `p50=0.019 ms`, `p95=0.136 ms` | `<= 150 ms` |
| `NFR-04` 10-minute idle soak (`12` cores, isolated `%LOCALAPPDATA%`) | `78`-`80.82 MB` RAM (`-2.06 MB` net), `0.0497%` avg CPU | `< 250 MB` RAM, `< 2%` CPU, `CLOSED_CLEAN=True` |
| `NFR-05` 1,000-file checkout watcher (`10` samples) | `p50=811.29 ms`, `p95=824.95 ms`, `max=824.95 ms` | `<= 3,000 ms` (includes 750 ms debounce) |
| `NFR-07` crash-reopen pending operation recovery | `True` | Unresolved `InFlightPersisted` op restored |
| Automated test suite | `62/62` active tests pass | `1` live TLS test and `2` release benchmarks `#[ignore]` |

Full benchmark methodology and historical runs live in [docs/benchmarks-m4.md](docs/benchmarks-m4.md) and [docs/ga-verification-checklist.md](docs/ga-verification-checklist.md).

## Fine-grained GitHub token permissions

Configure tokens in **Settings > GitHub connections (fine-grained PAT)**:

| Purpose | Required repository permissions | Notes |
| --- | --- | --- |
| Monitoring (default) | `Metadata: Read-only`, `Contents: Read-only` | No write access requested. |
| Publishing (opt-in) | `Metadata: Read-only`, `Contents: Read and write` | Also requires checking **Allow publishing with this token** in Settings. GitHub branch protection remains authoritative. |

RepoPilot never requests organization administration privileges.

## Publishing rules: supported vs blocked

| Supported for publishing | Blocked (use **Open folder** with your Git client) |
| --- | --- |
| Single existing tracked branch on `https://github.com/` strictly ahead of its remote tip | SSH-only push destinations, bare repositories, uninitialized submodules, and archived repositories |
| Clean of conflicts and active merge, rebase, or cherry-pick state | Read-only connections, dirty conflicts, active merge/rebase/cherry-pick |
| Single canonical HTTPS push URL matching the linked GitHub repo | Multiple or mismatched push URLs, embedded URL credentials, `url.*.insteadOf` / `pushInsteadOf` rewrites |
| No repository-local `pre-push` hook or local Git LFS config | Repository-local `pre-push` hooks or Git LFS configs (`.gitattributes`, `.lfsconfig`, local `lfs.*`) |
| Bulk batches with unique normalized `(url, ref)` targets | Duplicate `(url, ref)` destinations inside a bulk batch |

## Security, credentials, and privacy

- **Token storage:** Tokens are entered through a masked password field and stored in Windows Credential Manager via `keyring` (`service = repopilot.desktop`). If the vault is unavailable, RepoPilot refuses to store tokens unless you explicitly opt into **session-only memory fallback** (cleared on exit).
- **No token leakage:** Tokens are never written to `redb`, config files, URLs, `Debug` output, or rotating diagnostic logs. `LogSanitizer` redacts registered tokens, auth headers, and embedded URL credentials (including key-value prefixes such as `url=`).
- **Transport safety:** Option A comparison fetches use `AutotagOption::None`, `FetchPrune::Off`, `update_fetchhead(false)`, and `RemoteRedirect::None`. HTTPS pushes run a `reqwest` `Policy::none()` preflight before invoking `libgit2`, and live tests confirmed both Schannel and WinHTTP reject self-signed certificates (`https://self-signed.badssl.com`).
- **Disconnect and clear data:** Disconnecting removes the local credential, purges private cached metadata, events, snapshots, and sync state unique to that connection, and clears repo links without touching local checkout files. Disconnecting does not revoke the token on GitHub; revoke unused tokens at `https://github.com/settings/tokens`. **Clear local data** wipes cached tables and stored credentials while leaving local repositories and Git config untouched.
- **Local cache encryption and retention:** Cached metadata lives in `%LOCALAPPDATA%\RepoPilot\cache.redb` and is **unencrypted**, scoped to your Windows OS account permissions. Do not share `cache.redb`. Schema upgrades write a backup (`.v{n}.redb.bak`) while the database handle is closed. Activity events expire after **90 days**, cached commit summaries cap at **500 per repository**, and sanitized logs in `%LOCALAPPDATA%\RepoPilot\logs\` rotate daily and prune after **30 days**.
- **Snapshot monitoring limit:** Polling reads point-in-time snapshots. A tag created and deleted between two successful checks can go unseen. Marking events read never changes synchronization baselines.
- **Telemetry:** Off. Diagnostics are only copied when you click **Load recent logs**, review the sanitized preview, and click **Copy sanitized diagnostic**.

## Troubleshooting

- **"Push blocked: Git LFS / pre-push hook / URL rewrite":** RepoPilot does not bypass hooks, LFS, or rewritten push targets. Click **Open folder** to push with your regular Git client.
- **"Outcome unknown (check remote)":** The connection dropped or the app exited after transmission. RepoPilot never auto-retries a push. Open **Operations** and click **Check remote** to reconcile against the live remote tip.
- **"Access lost" or HTTP 401/403:** Your fine-grained PAT may be expired, revoked, or pending organization approval. Reconnect in **Settings** or review permissions on GitHub.
- **Window fails to open on a minimal VM:** RepoPilot renders via OpenGL (`glow`). Confirm the VM exposes OpenGL drivers (such as Mesa or virtualized GPU support).
- **Local cache corruption:** RepoPilot refuses to panic and preserves backups before schema upgrades. Move or delete `%LOCALAPPDATA%\RepoPilot\cache.redb` to rebuild the cache without affecting any local Git repositories.
- **Linker fails on Windows GNU (`-lgcc` / `-lgcc_eh` not found):** Place WinLibs GCC `mingw64\bin` ahead of LLVM-MinGW in `PATH` before running `cargo`.

## Building from source

**Prerequisites:** Rust stable (`rustc` 1.99+ verified on `x86_64-pc-windows-gnu`; MSVC CI target configured in `.github/workflows/ci.yml`) and a C compiler for vendored `libgit2`.

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo test -p repopilot-adapters --release --locked --test bench_t14 -- --ignored --nocapture
cargo build --release --locked
```

### Workspace layout

| Crate | Responsibility |
| --- | --- |
| `crates/repopilot-domain` | Pure domain models, identity rules, commit-graph classification, activity diffs, freshness, bulk rules, saved groups, and alert coalescing (no I/O). |
| `crates/repopilot-strings` | Centralized user-facing UI text catalog. |
| `crates/repopilot-app` | Application services (`PushCoordinator`, `BulkPushCoordinator`, scheduler, inventory) and port traits. |
| `crates/repopilot-adapters` | Real adapters (`git2`, `reqwest`, `redb`, `keyring`, `notify`, sanitized rotating logs), test doubles, and `bench_t14`. |
| `crates/repopilot-ui` | `eframe`/`egui`/`egui_extras` presentation layer consuming [DESIGN.md](DESIGN.md) tokens and `repopilot-strings` (zero adapter dependencies). |
| `crates/repopilot-desktop` | Desktop binary composition root (`--version`, `--self-check`, window launch). |

## Documentation

- Product requirements: [docs/RepoPilot-PRD.md](docs/RepoPilot-PRD.md)
- Visual design tokens: [DESIGN.md](DESIGN.md)
- Architecture & ADRs: [docs/architecture.md](docs/architecture.md)
- v1.0 implementation plan: [docs/plans/repopilot-v1.md](docs/plans/repopilot-v1.md)
- v1.1 implementation plan: [docs/plans/repopilot-v1.1.md](docs/plans/repopilot-v1.1.md)
- GA verification checklist & waivers: [docs/ga-verification-checklist.md](docs/ga-verification-checklist.md)
- Benchmarks (M4): [docs/benchmarks-m4.md](docs/benchmarks-m4.md)
- CI/CD & release packaging: [docs/ci-cd.md](docs/ci-cd.md)
- Changelog: [CHANGELOG.md](CHANGELOG.md)
- Third-party crate licenses: [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt)
