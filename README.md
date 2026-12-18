# RepoPilot

Local-first Windows 11 desktop dashboard for monitoring GitHub repositories (commits and tags), inspecting local Git checkouts, and safely pushing a single existing tracked HTTPS branch. Built in Rust with `eframe`/`egui` (`glow` backend), `git2` (vendored `libgit2` over WinHTTP), `reqwest`, `tokio`, `redb`, `notify`, and `keyring`.

> **Current status:** `v1.1.0` prepared locally on `main` (not yet tagged or pushed) as a **portable Windows 11 x64 `.exe`/`.zip` package**, including local inventory, GitHub monitoring, safe single-branch HTTPS publishing, selective sequential bulk pushes, saved groups, `redb` schema v2 migration, and opt-in coalesced in-app alerts (native Windows tray/toast bindings deferred pending crate vetting). Automated checks, 10-minute idle soak (`NFR-04`), and 1,000-file watcher timing (`NFR-05`) pass; waived external/manual checks are recorded honestly in [docs/ga-verification-checklist.md](docs/ga-verification-checklist.md).

## Requirements

- **End users (portable `.zip`):** Windows 11 x64 with OpenGL support. No preinstalled Git, Node.js, Python, VC++ redistributable, or database server required (imports built-in Windows DLLs only).
- **Building from source:** Rust stable (`rustc` 1.99+ verified on `x86_64-pc-windows-gnu`; MSVC CI target configured) and a C compiler for vendored `libgit2` (on Windows GNU, place WinLibs GCC `mingw64\bin` ahead of LLVM-MinGW in `PATH`).

## Fine-grained GitHub Token Permissions

RepoPilot uses fine-grained personal access tokens scoped per owner (`Settings > GitHub connections`):

- **Monitoring (read-only default):** `Metadata: Read-only` and `Contents: Read-only`.
- **Publishing (opt-in per connection):** `Contents: Read and write` (plus the explicit checkbox **Allow publishing with this token** in Settings). Server-side GitHub permissions and branch-protection rules remain authoritative.
- RepoPilot never requests organization administration privileges.

## Credential Storage & Removal

- Tokens are accepted only through a masked password field (`password(true)`) and stored in **Windows Credential Manager** via `keyring` (`service = repopilot.desktop`).
- If the OS vault is locked or unavailable, RepoPilot refuses to persist tokens unless you explicitly opt into **session-only memory fallback** (cleared when RepoPilot exits).
- Tokens are never written to `redb`, config files, URLs, `Debug` output, or rotating diagnostic logs.
- **Disconnecting a connection** removes the stored local credential, purges private cached metadata/events/snapshots unique to that connection, and clears repo links without touching local checkout files. Disconnecting does **not** revoke the token on GitHub; revoke unused tokens at `https://github.com/settings/tokens`.
- **Clear local data** wipes cached inventory, observations, preferences, and stored credentials while leaving local checkout directories and Git configuration untouched.

## Supported & Unsupported Remotes

- **Supported for monitoring:** Local working trees, linked worktrees, GitHub HTTPS and SSH remotes (Option A reads comparison refs over the canonical `https://github.com/<owner>/<repo>.git` URL with `AutotagOption::None`, `FetchPrune::Off`, `update_fetchhead(false)`, and `RemoteRedirect::None`).
- **Supported for publishing (v0.1.0):** A single existing tracked branch on `https://github.com/` strictly ahead of its remote tip, clean of conflicts, active merge/rebase/cherry-pick, `pre-push` hooks, local Git LFS config, embedded URL credentials, multiple push targets, and `url.*.insteadOf` / `pushInsteadOf` rewrite rules.
- **Blocked (use your Git client via Open folder):** SSH-only push destinations, bare repositories, uninitialized submodules, archived repositories, read-only connections, dirty conflicts, `pre-push` hooks, local Git LFS repos, and rewritten/mismatched push URLs.

## Data Retention, Privacy & Snapshot Monitoring Limits

- Cached metadata lives in `%LOCALAPPDATA%\RepoPilot\cache.redb` and is **unencrypted** in v0.1.0 (scoped to your Windows OS account permissions). Do not share `cache.redb`.
- Activity events expire after **90 days**, cached commit summaries cap at **500 per repository**, and sanitized diagnostic logs in `%LOCALAPPDATA%\RepoPilot\logs\` rotate daily and prune after **30 days**.
- Telemetry and automatic external reporting are **off**. Sanitized diagnostics can be inspected and copied manually on the **Operations** screen (`Load recent logs` > review > `Copy sanitized diagnostic`).
- **Snapshot monitoring limitation:** Polling observes point-in-time snapshots. A tag created and deleted entirely between two successful checks can go unseen. Marking observations read never alters synchronization baselines.

## Troubleshooting

- **"Push blocked: Git LFS / pre-push hook / URL rewrite":** RepoPilot will not bypass hooks, LFS, or rewritten push targets. Click **Open folder** to publish with your regular Git client.
- **"Outcome unknown (check remote)":** Connection dropped or the app closed after sending. RepoPilot never auto-retries a push. Open **Operations** and click **Check remote** to reconcile against the live remote branch.
- **"Access lost" or HTTP 401/403:** Your fine-grained PAT may be expired, revoked, or pending org approval. Reconnect in **Settings** or review permissions on GitHub.
- **Window fails to open on a minimal VM:** RepoPilot uses OpenGL (`glow`). Verify the VM provides OpenGL drivers (for example Mesa/virtualized GPU support).
- **Local cache corruption:** RepoPilot refuses to panic and preserves backups before schema upgrades. Move or delete `%LOCALAPPDATA%\RepoPilot\cache.redb` to rebuild the cache without affecting any local Git repositories.

## Workspace layout

- `crates/repopilot-domain`: Pure domain types, identity rules, commit-graph classification, activity transitions, freshness, and push state machine (no I/O).
- `crates/repopilot-strings`: Centralized user-facing text catalog.
- `crates/repopilot-app`: Application services and port traits.
- `crates/repopilot-adapters`: Real adapters (`git2`, `reqwest`, `redb`, `keyring`, `notify`, sanitized rotating logs) plus test doubles and `bench_t14`.
- `crates/repopilot-ui`: `eframe`/`egui`/`egui_extras` presentation layer consuming [DESIGN.md](DESIGN.md) tokens and `repopilot-strings`.
- `crates/repopilot-desktop`: Desktop binary composition root and portable packaging target.

## Common commands

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo test -p repopilot-adapters --release --locked --test bench_t14 -- --ignored --nocapture
cargo build --release --locked
```

## Documentation

- Product requirements: [docs/RepoPilot-PRD.md](docs/RepoPilot-PRD.md)
- Visual design tokens: [DESIGN.md](DESIGN.md)
- v1.0 implementation plan: [docs/plans/repopilot-v1.md](docs/plans/repopilot-v1.md)
- v1.1 implementation plan: [docs/plans/repopilot-v1.1.md](docs/plans/repopilot-v1.1.md)
- GA verification checklist: [docs/ga-verification-checklist.md](docs/ga-verification-checklist.md)
- M4 benchmarks: [docs/benchmarks-m4.md](docs/benchmarks-m4.md)
- CI/CD workflow: [docs/ci-cd.md](docs/ci-cd.md)
- Architecture & ADRs: [docs/architecture.md](docs/architecture.md)
- Changelog: [CHANGELOG.md](CHANGELOG.md)
