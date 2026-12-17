# RepoPilot v1.0 Implementation Plan

- **Status:** Draft plan (Concept 6 Moss Console selected; `DESIGN.md` drafted awaiting final token confirmation and M0 kickoff)
- **Source PRD:** [RepoPilot-PRD.md](../RepoPilot-PRD.md) (v1.0, 17 December 2026)
- **Project Type:** Desktop application (Windows 11 x64, Rust, `eframe` / `egui`)
- **Mode:** Planning only (no source code written yet)

## 1. Overview & Confirmed Decisions

RepoPilot is a local-first Windows desktop dashboard that lets a maintainer managing dozens to hundreds of GitHub repositories answer three questions from one screen: what changed on GitHub (commits and tags), what is waiting locally (uncommitted files, unpublished commits, missing upstreams, divergence), and what can be pushed safely with an immutable preview and post-push verification.

Confirmed decisions from intake (2026-12-17):

| Decision | Choice | Rationale |
| --- | --- | --- |
| Plan scope | Full v1.0 roadmap (M0 to M4) with granular executable M0 tasks | Preserves full traceability while avoiding premature M2 to M4 rework before M0 validates `git2`, `octocrab`, and AccessKit |
| UI design direction | Concept 6: Moss Console (`ENERGY 2 / RHYTHM 2 / MOTION 1`), full-width no-sidebar table + tabbed bottom Context Dock, light & dark themes | Selected by user on 2026-12-17; tokens drafted in [DESIGN.md](../../DESIGN.md) |
| Crate architecture | Multi-crate Cargo workspace (`domain`, `strings`, `app`, `adapters`, `ui`, `desktop`) | Enforces PRD section 5.1 dependency boundaries at compile time |
| SSH comparison fetches | Option A: fetch read-only comparison ref via linked HTTPS GitHub URL using connection token | Avoids requiring preinstalled Git/OpenSSH while keeping `git2` graph reachability; publishing remains blocked for SSH-only push destinations in v1.0 |
| Windows packaging | Portable `.exe` / `.zip` for M0 to M3; re-confirm installer format before M4 | Fastest clean-machine validation without premature MSI/Inno toolchain overhead |
| Repository & CI setup | Include `git init` (`main`), `.gitignore` hardening, `AGENTS.md` Project Profile update, and GitHub Actions CI in M0 | Establishes reproducible checks and branch workflow from day one (no remote/push without explicit approval) |
| PRD section 10 assumptions | Keep all 5 working decisions as-is; validate explicitly at M0 and M3 gates | Aligns scope with PRD baseline (500 repos / 100 checkouts, fine-grained PATs per owner, HTTPS-only push, single-repo push before v1.1 bulk, active-window monitoring) |

## 2. Success Criteria

Mapped directly to PRD sections 1, 7, and 9:

- **Find work fast:** >= 4 of 5 testers locate every ahead and diverged checkout in a 50-row sample within 60 seconds.
- **Understand a push:** 5 of 5 testers name destination repo, branch, and outgoing commit count before confirming a push with mismatched local/upstream branch names.
- **Observe reliably:** Every seeded tip or tag change persisting through a complete successful scan appears once (zero duplicates across replays/restarts).
- **Zero unintended writes:** No unapproved remote updates or modifications to working files, index, local branches, or local tags during MVP tests.
- **Visible uncertainty:** Every incomplete, stale, offline, partial, or access-lost source displays its state and last successful check timestamp.
- **Performance & accessibility (NFR-01 to NFR-07):** Startup interactive <= 2 s p95, filter/sort <= 150 ms p95, no UI stall > 250 ms, idle RAM < 250 MB and CPU < 2%, active checkout edit visible <= 3 s p95, full keyboard and Windows Narrator support at 100% / 150% / 200% scaling (1280x720+), crash-safe persistent writes.
- **Release gate:** M0 to M4 exit conditions and tests T01 to T14 pass on Windows without preinstalled Git, Node.js, Python, or a database server.

## 3. Tech Stack & Rationale

| Layer | Crate / Tool | Rationale |
| --- | --- | --- |
| UI shell & virtualized tables | `eframe`, `egui`, `egui_extras` | Pure Rust native rendering, event-driven repaint for low idle CPU, AccessKit support for Windows Narrator |
| Git adapter | `git2` (vendored `libgit2`) | Native commit-graph reachability, local status without external commands, instrumented smart HTTPS push callbacks (`push_negotiation`, `push_update_reference`); bundle native components in portable zip |
| GitHub REST adapter | `octocrab` + thin `reqwest` layer | `octocrab` for typed endpoints/pagination; thin `reqwest` wrapper where raw `ETag`/`If-None-Match` (304), `Link`, `x-ratelimit-*`, and `Retry-After` headers are required |
| Async & scheduling | `tokio` | Priority queue, per-credential REST limit (1 in-flight), up to 4 background local workers, blocking `git2` off UI thread, generation numbers |
| Storage | `redb`, `serde` | Pure Rust embedded ACID KV store; atomic snapshot + event commits; versioned schemas with pre-migration backup |
| OS integration | `notify`, `keyring` | Debounced local file watching (750 ms); Windows Credential Manager storage with session-only fallback |
| Diagnostics & errors | `tracing`, `thiserror`, `anyhow` | Typed domain errors, rotating sanitized local logs (30-day retention, no tokens or raw credential URLs) |
| Quality & supply chain | Cargo, `rustfmt`, Clippy, `cargo-deny`, `cargo-about` | Committed `Cargo.lock`, license bundling, advisory scanning, reproducible release builds |

## 4. Workspace & File Structure

Compile-time dependency rules enforce PRD section 5.1: `ui` never imports `git2`, `octocrab`, `reqwest`, `redb`, or `keyring`.

```text
repopilot/
├── Cargo.toml                       # Workspace manifest & shared lints/dependencies
├── Cargo.lock                       # Committed lockfile for reproducible builds
├── rustfmt.toml                     # Formatting configuration
├── deny.toml                        # cargo-deny license, ban, and advisory policy
├── AGENTS.md                        # Updated Project Profile once workspace exists
├── DESIGN.md                        # Approved design tokens & rationale (after concept choice)
├── README.md                        # Setup, permissions, build, troubleshooting
├── CHANGELOG.md                     # Keep a Changelog history
├── .gitignore                       # Backups, .env, target/, dist/, local logs
├── .github/
│   └── workflows/
│       └── ci.yml                   # SHA-pinned CI: fmt, clippy, test, deny, release build
├── docs/
│   ├── RepoPilot-PRD.md             # Approved PRD baseline
│   ├── ci-cd.md                     # CI/CD documentation linked from README
│   ├── architecture.md              # Module boundaries, ADRs (TLS, FETCH_HEAD, SSH fetch)
│   └── plans/
│       └── repopilot-v1.md          # This plan
└── crates/
    ├── repopilot-domain/            # Pure domain types, invariants, push state machine (no I/O)
    │   └── src/
    │       ├── lib.rs
    │       ├── identity.rs          # Host + repo ID, checkout ID, shared git dir ID
    │       ├── sync.rs              # Ahead/behind/diverged/unknown classification
    │       ├── activity.rs          # Baseline transitions, tag diffs, stable event IDs
    │       ├── push.rs              # Immutable PushPlan, eligibility rules, outcome states
    │       └── freshness.rs         # Stale thresholds, backoff math, budget reservation
    ├── repopilot-strings/           # Centralized UI text catalog (AGENTS.md UI Text Management)
    │   └── src/
    │       └── lib.rs               # Keys for labels, dialogs, error recovery copy, a11y names
    ├── repopilot-app/               # Application services & port traits (no concrete adapters)
    │   └── src/
    │       ├── lib.rs
    │       ├── ports.rs             # GitPort, GitHubPort, StorePort, KeyringPort, ClockPort, FsPort
    │       ├── scheduler.rs         # Priority queue, generation filtering, dedup, sleep resume
    │       ├── inventory.rs         # Discovery, matching, link/unlink/relocate/forget
    │       ├── monitor.rs           # Branch/tag snapshot orchestration & Option A SSH fetch policy
    │       └── publishing.rs        # PreparePush, ConfirmPush (one-shot), Verify, Reconcile
    ├── repopilot-adapters/          # Real I/O adapters + feature-gated deterministic fakes
    │   └── src/
    │       ├── lib.rs
    │       ├── git2_adapter.rs      # Status, graph counts, hook/LFS/URL inspection, push/fetch
    │       ├── github_adapter.rs    # octocrab + reqwest conditional/rate-limit/pagination layer
    │       ├── redb_store.rs        # Tables, transactions, schema migrations, backup, recovery
    │       ├── keyring_store.rs     # OS Credential Manager + session-only fallback
    │       ├── watcher.rs           # notify + 750 ms coalescing, skip .git object internals
    │       ├── diagnostics.rs       # Rotating tracing writer with secret/URL redaction
    │       └── fakes/               # Deterministic test doubles for T01 to T14 fixtures
    ├── repopilot-ui/                # eframe/egui/egui_extras presentation layer
    │   └── src/
    │       ├── lib.rs
    │       ├── theme.rs             # Light/dark tokens derived from DESIGN.md
    │       ├── shortcuts.rs         # Ctrl+K, F5, Escape, focus management
    │       ├── dashboard.rs         # Filter strip, virtualized table, state views
    │       ├── repo_detail.rs       # Overview, Commits, Tags, Changes tabs
    │       ├── activity.rs          # Unified commit & tag feed
    │       ├── push_review.rs       # Immutable manifest modal (Cancel focused by default)
    │       ├── operations.rs        # Pending, verified, blocked, sanitized diagnostic copy
    │       └── settings.rs          # Connections, roots, exclusions, cadence, clear data
    └── repopilot-desktop/           # Binary crate: composition root & portable packaging
        └── src/
            └── main.rs
```

Dependency graph (strict DAG):
- `repopilot-domain` -> (no internal deps)
- `repopilot-strings` -> (no internal deps)
- `repopilot-app` -> `repopilot-domain`
- `repopilot-adapters` -> `repopilot-domain`, `repopilot-app`
- `repopilot-ui` -> `repopilot-domain`, `repopilot-app`, `repopilot-strings`
- `repopilot-desktop` -> `repopilot-app`, `repopilot-adapters`, `repopilot-ui`, `repopilot-strings`

## 5. Granular Task Breakdown: M0 (Technical Validation)

Note: Agent labels reflect domain roles for this Rust desktop project (`project-planner`, `backend-specialist`, `security-auditor`, `frontend-specialist`, `test-engineer`, `devops-engineer`).

| Task ID | Name | Agent / Skills | Pri | Deps | INPUT -> OUTPUT -> VERIFY |
| --- | --- | --- | --- | --- | --- |
| `M0-01` | Initialize local Git repo and project metadata | `devops-engineer` / `clean-code`, `powershell-windows` | P0 | None | INPUT: Current workspace (`docs/`, `AGENTS.md`, `.gitignore`). OUTPUT: `git init -b main`, hardened `.gitignore` (`.env`, `target/`, `dist/`, `*.log`), updated `AGENTS.md` Project Profile, initial `README.md` & `docs/ci-cd.md` skeleton, local feature branch `feature/m0-validation`. VERIFY: `git status` clean after initial commit on `main`; no remote added; no push performed. |
| `M0-02` | Confirm `DESIGN.md` (Moss Console) | `frontend-specialist` / `design-spec`, `antislop`, `antislop-ui`, `antislop-human` | P0 | None | INPUT: Drafted [DESIGN.md](../../DESIGN.md) from Concept 6 Moss Console (62/62 light/dark contrast pairs verified). OUTPUT: User-confirmed `DESIGN.md` (and `egui` font bundling decision verified before `M0-08`). VERIFY: All light/dark text pairings >= 4.5:1, non-text UI boundaries >= 3.0:1, `AGENTS.md` section 7 badge rule documented, user approves tokens before UI coding. |
| `M0-03` | Scaffold multi-crate Cargo workspace & CI | `devops-engineer` / `rust-pro`, `lint-and-validate` | P0 | `M0-01` | INPUT: Section 4 layout. OUTPUT: `Cargo.toml` workspace, 6 minimal crates compiling cleanly, `rustfmt.toml`, `deny.toml`, `.github/workflows/ci.yml` (least-privilege `permissions: contents: read`, SHA-pinned actions, Cargo cache, fmt, clippy `-D warnings`, test, `cargo deny`, locked release build), committed `Cargo.lock`. VERIFY: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo build --release --locked` succeed locally; `ui` crate has zero dependency on `git2`/`octocrab`/`redb`/`keyring` via `cargo tree -p repopilot-ui`. |
| `M0-04` | Validate `redb` ACID transactions & recovery | `backend-specialist` / `rust-pro`, `testing-patterns` | P1 | `M0-03` | INPUT: Synthetic snapshot + derived event structs. OUTPUT: `redb_store.rs` prototype proving single-transaction commit of snapshot + events, schema version key, backup copy before migration, corrupt-file detection/recovery path, and UTC timestamp storage. VERIFY: Automated test kills/aborts mid-write boundary and reloads without corruption or lost pending-operation record (NFR-07 foundation). |
| `M0-05` | Validate `keyring` & masked PAT handling | `security-auditor` / `rust-pro`, `vulnerability-scanner` | P1 | `M0-03` | INPUT: Synthetic token string. OUTPUT: `keyring_store.rs` prototype covering Windows Credential Manager store/read/delete, locked/unavailable fallback to in-memory session-only credential, and `tracing` redactor stripping secrets/auth headers/embedded-cred URLs. VERIFY: Unit + integration test confirms token never appears in `redb`, logs, or `Debug` formatting (SEC-02, SEC-07 foundation). |
| `M0-06` | **Gate:** Validate instrumented `git2` HTTPS transport & preflight | `security-auditor` + `backend-specialist` / `rust-pro`, `systematic-debugging` | P0 | `M0-03`, `M0-05` | INPUT: Local controllable smart-HTTP Git test server + disposable GitHub sandbox repo + SSH-origin test checkout. OUTPUT: `git2_adapter.rs` spike verifying: *(a)* TLS cert validation & rejection of unexpected/cross-origin redirects and embedded creds (SEC-03), *(b)* `push_negotiation` rejecting mismatched dst ref or old OID before pack upload (PUSH-04), *(c)* `push_update_reference` per-ref rejection capture + post-push ref re-read (PUSH-05), *(d)* Option A HTTPS read-only comparison fetch for SSH-origin checkout without altering working tree, index, local branches, or local tags (document `FETCH_HEAD` side effect and confirm acceptance in `docs/architecture.md`), *(e)* detection of `core.hooksPath` / `<common_dir>/hooks/pre-push` (non-`.sample`, Windows-safe without POSIX `+x`), `.gitattributes` `filter=lfs`, `.lfsconfig`, `remote.<name>.pushurl`, `branch.<name>.pushRemote`, `insteadOf`, `pushInsteadOf`. VERIFY: Automated harness records pre/post ref, index, and file hashes; **Stop Condition:** if negotiation cancellation or redirect/cert enforcement fails, mark publishing feature-disabled and record failing fixture before proceeding. |
| `M0-07` | Validate GitHub REST adapter (`octocrab` + `reqwest`) | `backend-specialist` / `rust-pro`, `api-patterns` | P1 | `M0-03`, `M0-05` | INPUT: Mock HTTP server + optional disposable sandbox token. OUTPUT: `github_adapter.rs` spike proving pinned API version header, `GET /user`, multi-page `GET /user/repos` following `Link` headers, `ETag`/`If-None-Match` returning `304`, `x-ratelimit-*` and `Retry-After` parsing, URL-encoded slash branch/tag names, and annotated tag peeling request-cost benchmark (`matching-refs/tags` + `git/tags/{sha}`). VERIFY: 235-repo 3-page fixture loads once per ID; injected 403/429/timeout/partial-page preserve prior state and return typed errors (INV-01, MON-03, ACT-03). |
| `M0-08` | Validate `egui` table, keyboard, theme, and Windows Narrator | `frontend-specialist` / `rust-pro`, `antislop-human` | P1 | `M0-02`, `M0-03` | INPUT: `DESIGN.md` tokens + 500-row synthetic fixture + `repopilot-strings`. OUTPUT: `repopilot-ui` spike with virtualized `egui_extras::TableBuilder`, light/dark switch, `Ctrl+K` / `F5` / `Escape`, Cancel-focused Push confirmation modal, event-driven repaint (zero idle spin). VERIFY: Check Windows Narrator reads table labels, selected state, warnings, and exact Push confirmation button accessible name (NFR-06); measure idle CPU & RAM spot-check; check 100% / 150% / 200% scaling at 1280x720. |
| `M0-09` | Validate clean Windows portable `.exe` / `.zip` package | `devops-engineer` / `deployment-procedures`, `verify-changes` | P1 | `M0-06`, `M0-07`, `M0-08` | INPUT: Release build artifacts + `cargo-about`/`cargo-deny` output. OUTPUT: Portable zip containing `repopilot.exe`, required native components (check VC++ runtime / `+crt-static` linkage), third-party licenses, version metadata, and SHA-256 checksum. VERIFY: Run zip on clean Windows environment without Git, Node.js, Python, or DB server installed; inspect startup, TLS push test, and uninstall (delete folder + clear local data option). |
| `M0-10` | M0 exit review & PRD section 10 Gate Check #1 | `project-planner` / `architecture` | P0 | `M0-04` to `M0-09` | INPUT: Evidence from `M0-04` to `M0-09`. OUTPUT: ADRs in `docs/architecture.md` (TLS backend, `FETCH_HEAD` behavior, SSH comparison fetch, annotated tag peeling budget, publishing go/no-go), updated `docs/plans/` with granular M1 tasks. VERIFY: User reviews and approves M0 exit report and §10 assumptions check before M1 begins. |

### M0 Technical Stop Condition

If `M0-06` shows that the locked `git2` / `libgit2` HTTPS transport cannot reliably reject an unexpected destination ref, unexpected old OID, insecure protocol, invalid certificate, or cross-origin redirect **before** transmitting pack data, publishing remains **disabled behind a compile-time/config gate**. Document the failing fixture and resolve the transport design (for example, alternative `libgit2` TLS backend, custom transport callbacks, or scoped smart-HTTP protocol client) before entering M3.

## 6. v1.0 Milestone Roadmap (M1 to M4)

Expanded into granular tasks sequentially as each preceding milestone exits.

| Milestone | Scope & Key Deliverables | PRD Requirements | Release Tests | Exit Condition |
| --- | --- | --- | --- | --- |
| **M1 · Local inventory** | Folder scanner (user-selected roots, linked worktrees, junction-cycle guard, exclusion rules, permission-error isolation), checkout identity (canonical path + shared git dir), `notify` watcher (750 ms debounce) + fallback cadence, `GIT-01` / `GIT-02` graph comparison (ahead, behind, diverged, unborn, detached, shallow, unknown), cached dashboard with filters/search/sort & persisted preferences, centralized UI strings, empty/loading/error states | `INV-02`, `INV-04`, `INV-05`, `GIT-01`, `GIT-02`, `MON-01` (local), `NFR-01` to `NFR-05` (local) | `T02`, `T03` | Overlapping roots and linked worktrees import without duplicates or file edits; filter/sort persists across restarts |
| **M2 · GitHub monitoring** | Multi-owner fine-grained PAT connections under one verified GitHub user ID, inventory pagination & partial preservation, remote matching & manual link/unlink/relocate/forget, Option A HTTPS read-only comparison fetches for linked SSH checkouts (`GIT-03`, `GIT-04`), commit & tag baseline + transition engine (fast-forward, rewrite flag, annotated tag identity, peeled targets, incomplete-scan guard), priority scheduler with 20% interactive budget reserve, conditional requests, backoff, offline & sleep recovery, Activity screen & disconnect cleanup | `INV-01`, `INV-03`, `INV-04`, `GIT-03`, `GIT-04`, `ACT-01` to `ACT-06`, `MON-01` to `MON-05`, `SEC-01` to `SEC-06` | `T01`, `T04`, `T05`, `T06`, `T07`, `T12` (read), `T13` (disconnect) | Multi-page fixtures, tag recreate/move/incomplete scans, offline startup, 304s, throttling, and sleep recovery pass with zero duplicate events |
| **M3 · Safe publishing** | Single existing tracked HTTPS branch publishing: effective push URL resolution (`pushurl`, `pushRemote`, `insteadOf`, `pushInsteadOf`), preflight blocking (read-only, archived, dirty conflict, active merge/rebase/cherry-pick, hooks, LFS, SSH-only push), immutable `PushPlan` preview (outgoing commits paged, file summary, on-demand diffs, binary/truncation markers, local-excluded warning), Cancel-focused confirmation modal, one-shot preview consumption, immediate pre-send recheck, negotiation guard, per-ref response + post-push remote re-read, persisted in-flight intent & crash reconciliation, Operations screen & §10 Gate Check #2 | `PUSH-01` to `PUSH-06`, `SEC-01` to `SEC-04`, `SEC-07` | `T08`, `T09`, `T10`, `T11`, `T12`, `T13` | All publishing, staleness, rejection, disconnect, and crash-reconciliation scenarios pass against controlled remotes; zero unapproved writes |
| **M4 · Release candidate** | Confirm portable `.exe`/`.zip` vs installer before packaging, full Windows Narrator + 100%/150%/200% scaling audit at 1280x720+, rotating diagnostic viewer & sanitized export preview, benchmark suite (500 repos, 100 checkouts x 1,000 files, 20,000 events, >= 30 interactive runs), clean Windows install/update/migration/offline/uninstall verification, license/checksum artifacts, end-user docs (token permissions, credential removal, limits of snapshot monitoring, troubleshooting) | `NFR-01` to `NFR-07`, `SEC-05`, `SEC-07`, PRD section 9 DoD | `T14`, full `T01` to `T14` regression | All v1.0 DoD items checked off with recorded benchmark and test evidence |

**Post-v1.0 (out of scope for this plan):** v1.1 selective sequential bulk pushes (`BULK-01` to `BULK-05`), saved groups, opt-in tray & notifications; v1.2+ explicit tag creation/publishing, release monitoring, new branch publishing, multi-identity/enterprise/SSH push evaluation.

## 7. Requirements-to-Verification Traceability

| Requirement Group | Milestone | Acceptance Test |
| --- | --- | --- |
| `INV-01`, `INV-03` | M2 | `T01` |
| `INV-02`, `INV-04`, `INV-05` | M1, M2 | `T02` |
| `GIT-01`, `GIT-02` | M1 | `T03` |
| `GIT-03`, `GIT-04` | M2 | `T04` |
| `ACT-01`, `ACT-02`, `ACT-06` | M2 | `T05` |
| `ACT-03`, `ACT-04`, `ACT-05`, `ACT-06` | M2 | `T06` |
| `MON-01` to `MON-05` | M1 (local), M2 (full) | `T07` |
| `PUSH-01`, `PUSH-02`, `PUSH-03` | M0 (spike), M3 | `T08`, `T10` |
| `PUSH-04`, `PUSH-05` | M0 (spike), M3 | `T09`, `T10`, `T11` |
| `PUSH-06` | M0 (`redb`), M3 | `T11` |
| `SEC-01` to `SEC-04` | M0 (spike), M2, M3 | `T12` |
| `SEC-05` to `SEC-07` | M0 (`tracing`), M2, M3, M4 | `T13` |
| `NFR-01` to `NFR-07` | M0 (spot), M1 to M4 | `T14` |

## 8. Key Risks & Mitigations

| Risk | Impact | Mitigation |
| --- | --- | --- |
| `libgit2` Windows TLS / redirect handling fails SEC-03 | Blocks v1.0 push | Prove in `M0-06` against controlled redirect/bad-cert server; stop condition disables push until resolved |
| `git2` fetch updates `FETCH_HEAD` under `GIT-03` | Potential ambiguity against "zero unintended writes" | Test exact file-hash delta in `M0-06` and record explicit ADR in `docs/architecture.md` (either allowlist `FETCH_HEAD` or verify fetch-without-FETCH_HEAD option) |
| Annotated tag peeling exhausts rate budget on large inventories | Hits MON-04 budget on repos with hundreds of tags | Measure in `M0-07`; peel only newly seen/changed tag SHAs, cache immutable tag objects in `redb`, reserve 20% interactive budget |
| Windows `pre-push` hook detection (no POSIX `+x`) | False negative or false positive blocking valid push | Check `core.hooksPath` and `<common_dir>/hooks/pre-push` (exclude `.sample`, inspect shebang/executable extension) and validate fixtures in `M0-06` |
| `egui_extras` table accessibility gaps under Windows Narrator | Blocks release per NFR-06 | Test early in `M0-08` with Narrator before building full screens; expose explicit row/button AccessKit labels |
| Clean Windows machine missing VC++ runtime for C `libgit2` | App fails to launch without installed tools | Verify binary imports (`dumpbin /dependents`) and test portable zip on clean Windows in `M0-09` |
| Multi-PAT overlap for same GitHub repo ID | Wrong credential chosen for push/read | Store deterministic per-repo connection preference, validate credential scope before push, never fall back silently to a broader token |

## 9. Phase X: Verification Checklist

Run and record before declaring v1.0 complete (never mark checked without running):

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace` (unit + fake-adapter integration + `T01` to `T13` fixture suites)
- [ ] `cargo deny check` (advisories, bans, licenses, sources)
- [ ] `cargo build --release --locked`
- [ ] `python .agents/scripts/checklist.py .` (before release or deploy; note if Python 3.10+ unavailable)
- [ ] `antislop` Delivery Gate PASS (contrast, keyboard, focus, light/dark, empty/loading/error, click-through evidence)
- [ ] Windows Narrator + 100% / 150% / 200% scaling verification at 1280x720+ (`NFR-06`)
- [ ] Benchmark fixture run (`T14`: 500 repos, 100 checkouts x 1,000 files, 20,000 events, >= 30 interactive runs)
- [ ] Clean Windows portable `.exe` / `.zip` smoke test without preinstalled Git, Node.js, Python, or DB server
- [ ] Third-party licenses, version metadata, and SHA-256 checksum verified
- [ ] Documentation complete: token permissions, credential removal, supported remotes, retention, troubleshooting, snapshot monitoring limits
