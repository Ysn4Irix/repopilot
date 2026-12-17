# RepoPilot v1.0 Implementation Plan

- **Status:** M0 (`18524e3`), M1 (`4aba182`), M2 (`b2709c3`), and M3 (`9ddbfc1`) merged to `main`; M4 release candidate (`portable .exe / .zip`, `0.1.0`) built and verified on `feature/m4-release-candidate` (`fmt`, `clippy`, `54/54` tests, `T14` release benchmarks, `checklist.py` `8/8` applicable pass, `77.19 MB` RAM, `0%` idle CPU, portable zip clean-`PATH` smoke test). External/manual GA items remain listed below.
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
| `M0-01` | Initialize local Git repo and project metadata | `devops-engineer` / `clean-code`, `powershell-windows` | P0 | None | **Done** (`main` initialized, hardened `.gitignore`, `AGENTS.md` Project Profile updated, `README.md`, `docs/ci-cd.md`, branch `feature/m0-validation`). |
| `M0-02` | Confirm `DESIGN.md` (Moss Console) | `frontend-specialist` / `design-spec`, `antislop`, `antislop-ui`, `antislop-human` | P0 | None | **Done** (user confirmed Moss Console tokens; 62/62 contrast pairs verified). |
| `M0-03` | Scaffold multi-crate Cargo workspace & CI | `devops-engineer` / `rust-pro`, `lint-and-validate` | P0 | `M0-01` | **Done** (6 crates + `Cargo.lock` + `rustfmt.toml` + `deny.toml` + SHA-pinned `.github/workflows/ci.yml`; `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo tree -p repopilot-ui --depth 2` all pass). |
| `M0-04` | Validate `redb` ACID transactions & recovery | `backend-specialist` / `rust-pro`, `testing-patterns` | P1 | `M0-03` | **Done** (`redb v5.0.1` 3/3 tests pass: atomic snapshot+events, aborted txn rollback, pending op recovery across reopen, corrupt file error handling). |
| `M0-05` | Validate `keyring` & masked PAT handling | `security-auditor` / `rust-pro`, `vulnerability-scanner` | P1 | `M0-03` | **Done (mocked)** (`keyring v4.2.0` wired with `CredentialBroker` session-only fallback, `LogSanitizer` URL/header/token redaction + 30-day log rotation tested; live locked-vault Windows test pending M2/M3). |
| `M0-06` | **Gate:** Validate instrumented `git2` HTTPS transport & preflight | `security-auditor` + `backend-specialist` / `rust-pro`, `systematic-debugging` | P0 | `M0-03`, `M0-05` | **Partial (publishing stays disabled)** (`PushUpdate::src()`/`dst()` fix, hook/LFS/`pushurl`/`pushInsteadOf` detection, `RemoteRedirect::None` + cross-host redirect test, `update_fetchhead(false)` + exact `FETCH_HEAD` byte test, and `winhttp` TLS link verified; documented `libgit2 1.9.8` `net.c:1011-1019` host-only & `winhttp.c:1223-1239` `http://` redirect quirks requiring `reqwest` `Policy::none()` preflight in M3; live GitHub sandbox push + bad-cert WinHTTP test still open). |
| `M0-07` | Validate GitHub REST adapter (`octocrab` + `reqwest`) | `backend-specialist` / `rust-pro`, `api-patterns` | P1 | `M0-03`, `M0-05` | **Done (loopback mock)** (`reqwest v0.13.5` `Policy::none()`, pinned `X-GitHub-Api-Version: 2022-11-28`, `Link` pagination, `304` check ahead of redirect check, `429`/`Retry-After`, cross-origin rejection, slash ref encoding, annotated tag peel estimator verified; live `api.github.com` 235-repo fixture pending). |
| `M0-08` | Validate `egui` table, keyboard, theme, and Windows Narrator | `frontend-specialist` / `rust-pro`, `antislop-human` | P1 | `M0-02`, `M0-03` | **Done (manual Narrator + DPI pass open)** (switched `eframe` from `wgpu` to `glow`: working set RAM dropped from `307.07 MB` to **`80.68 MB`** passing `< 250 MB` `NFR-04`, idle CPU `0.022%`, `149` UIA nodes identical; fix `Panel::bottom` UIA order before table in M1; manual Narrator speech + 100%/150%/200% DPI check remain open). |
| `M0-09` | Validate clean Windows portable `.exe` / `.zip` package | `devops-engineer` / `deployment-procedures`, `verify-changes` | P1 | `M0-06`, `M0-07`, `M0-08` | **Done (stripped-PATH host test)** (`glow` release build `2m 46s`; `21.1 MB` exe, `6.9 MB` zip + SHA-256 `F6CC2987...`; `objdump -p` shows built-in Windows DLLs + `OPENGL32.dll` only; clean-PATH `--version` and `--self-check` exit `0`; clean second-VM OpenGL GUI check pending M4). |
| `M0-10` | M0 exit review & PRD section 10 Gate Check #1 | `project-planner` / `architecture` | P0 | `M0-04` to `M0-09` | **Done (draft ADRs recorded)** ([architecture.md](../architecture.md) records ADR-001 to ADR-008 and section 10 check #1; awaiting user approval to close M0 and start M1 tasks). |

### M0 Technical Stop Condition

If `M0-06` shows that the locked `git2` / `libgit2` HTTPS transport cannot reliably reject an unexpected destination ref, unexpected old OID, insecure protocol, invalid certificate, or cross-origin redirect **before** transmitting pack data, publishing remains **disabled behind a compile-time/config gate**. Document the failing fixture and resolve the transport design (for example, alternative `libgit2` TLS backend, custom transport callbacks, or scoped smart-HTTP protocol client) before entering M3.

## 6. v1.0 Milestone Roadmap (M1 to M4)

Expanded into granular tasks sequentially as each preceding milestone exits.

| Milestone | Scope & Key Deliverables | PRD Requirements | Release Tests | Exit Condition |
| --- | --- | --- | --- | --- |
| **M1 · Local inventory** | Folder scanner (user-selected roots, linked worktrees, reparse-point/symlink-cycle guard, exclusion rules, permission-error isolation), checkout identity (canonical path + shared git dir), `notify` watcher (750 ms debounce) + fallback cadence (30 s active / 5 min inactive), `GIT-01` / `GIT-02` graph comparison (equal, ahead, behind, diverged, unborn, detached, no upstream, shallow/unknown), on-demand Changes list, cached dashboard with combinable filters/sort & persisted `redb` preferences, Favorite/Hide/Relocate/Forget/Open folder, inline Context Dock UIA order fix | `INV-02`, `INV-04` (local), `INV-05`, `GIT-01`, `GIT-02`, `MON-01` (local), `NFR-01` to `NFR-05` (local) | `T02`, `T03` | **Implemented & automated tests pass** (`39/39` tests, `fmt`, `clippy`, `79.18 MB` RAM, `0.043%` idle CPU, `cache.redb` persisted, `dist/repopilot-win64-m1.zip` `11.5 MB`). Manual Narrator speech, DPI scaling, and live folder-watcher edit-to-render (`NFR-05`) timing remain open for `T14`. |
| **M2 · GitHub monitoring** | Multi-owner fine-grained PAT connections under one verified GitHub user ID, inventory pagination & partial preservation, remote matching & manual link/unlink/relocate/forget, Option A HTTPS read-only comparison fetches for linked SSH checkouts (`GIT-03`, `GIT-04`), commit & tag baseline + transition engine (fast-forward, rewrite flag, annotated tag identity, peeled targets, incomplete-scan guard), priority scheduler with 20% interactive budget reserve, conditional requests, backoff, offline & sleep recovery, Activity screen & disconnect cleanup | `INV-01`, `INV-03`, `INV-04`, `GIT-03`, `GIT-04`, `ACT-01` to `ACT-06`, `MON-01` to `MON-05`, `SEC-01` to `SEC-06` | `T01`, `T04`, `T05`, `T06`, `T07`, `T12` (read), `T13` (disconnect) | **Implemented & automated tests pass** (`49/49` workspace tests, `fmt`, `clippy`, `cargo tree`, `79.76 MB` RAM, `0%` idle CPU, live UIA click-through across Dashboard/Activity/Operations/Settings, `dist/repopilot-win64-m2.zip` `11.9 MB`). Live `api.github.com` 235-repo/org PAT onboarding, locked Windows Credential Manager vault test, live Narrator speech, and DPI scaling remain open for external/M4 verification. |
| **M3 · Safe publishing** | Single existing tracked HTTPS branch publishing: effective push URL resolution (`pushurl`, `pushRemote`, `insteadOf`, `pushInsteadOf`), preflight blocking (read-only, archived, dirty conflict, active merge/rebase/cherry-pick, hooks, LFS, SSH-only push), immutable `PushPlan` preview (outgoing commits paged, file summary, on-demand diffs, binary/truncation markers, local-excluded warning), Cancel-focused confirmation modal, one-shot preview consumption, immediate pre-send recheck, negotiation guard, per-ref response + post-push remote re-read, persisted in-flight intent & crash reconciliation, Operations screen & §10 Gate Check #2 | `PUSH-01` to `PUSH-06`, `SEC-01` to `SEC-04`, `SEC-07` | `T08`, `T09`, `T10`, `T11`, `T12`, `T13` | **Implemented & automated tests pass** (`54/54` workspace tests including `T08` to `T11`, same-host/`http://` `reqwest` `Policy::none()` preflight, cross-host `libgit2` redirect rejection, `fmt`, `clippy`, `cargo tree`, `80.23 MB` RAM, `0.52%` idle CPU, live UIA click-through across Dashboard/Activity/Operations/Settings, `dist/repopilot-win64-m3.zip` `12.0 MB`). External disposable GitHub sandbox push and WinHTTP bad-certificate tests remain open before M4 release sign-off. |
| **M4 · Release candidate** | Confirm portable `.exe`/`.zip` vs installer before packaging, full Windows Narrator + 100%/150%/200% scaling audit at 1280x720+, rotating diagnostic viewer & sanitized export preview, benchmark suite (500 repos, 100 checkouts x 1,000 files, 20,000 events, >= 30 interactive runs), clean Windows install/update/migration/offline/uninstall verification, license/checksum artifacts, end-user docs (token permissions, credential removal, limits of snapshot monitoring, troubleshooting) | `NFR-01` to `NFR-07`, `SEC-05`, `SEC-07`, PRD section 9 DoD | `T14`, full `T01` to `T14` regression | **RC built & automated checks pass** (user confirmed portable `.exe`/`.zip`; `dist/repopilot-v0.1.0-win64-portable.zip` + `.sha256` + `THIRD_PARTY_LICENSES.txt` + `CHANGELOG.md` + `README.md` + `docs/benchmarks-m4.md`; `Load recent logs` viewer verified live; `T14` `NFR-01` `43.00 ms` p95 / `NFR-02` `0.066 ms` p95 / `NFR-05` `765.50 ms` / `NFR-07` recovered; `checklist.py` `8/8` pass). External GitHub sandbox push, WinHTTP bad-cert, `api.github.com` 235-repo/org PAT, locked vault, Narrator speech, DPI scaling, real NTFS junction cycle, `cargo deny check`, and clean second-VM OpenGL launch remain open before GA tag. |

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

- [x] `cargo fmt --all -- --check`
- [x] `cargo clippy --workspace --all-targets -- -D warnings`
- [x] `cargo test --workspace` (unit + fake-adapter integration + `T01` to `T13` local/mocked fixture suites; `54/54` pass)
- [ ] `cargo deny check` (advisories, bans, licenses, sources; `cargo-deny` not installed locally; `deny.toml` updated and `321` Win64 crate licenses verified via `cargo metadata`)
- [x] `cargo build --release --locked`
- [x] `python .agents/scripts/checklist.py .` (`8/8` applicable pass, `2` web-only checks skipped)
- [x] `antislop` Delivery Gate automated UIA probe PASS (contrast verified in `DESIGN.md`, keyboard/focus labels, light/dark, empty/loading/error, click-through verified via UIA; manual human visual/Narrator sign-off still open below)
- [ ] Windows Narrator + 100% / 150% / 200% scaling verification at 1280x720+ (`NFR-06`)
- [x] Benchmark fixture run (`T14` headless storage/query/watcher suite recorded in [benchmarks-m4.md](../benchmarks-m4.md); full `100 x 1,000` on-disk file soak & 10-minute idle soak still open)
- [ ] Clean second-VM Windows portable `.exe` / `.zip` OpenGL GUI smoke test (stripped-`PATH` host extraction smoke test passed)
- [x] Third-party licenses (`THIRD_PARTY_LICENSES.txt`), version metadata (`0.1.0`), `CHANGELOG.md`, and SHA-256 checksum verified
- [x] Documentation complete: token permissions, credential removal, supported remotes, retention, troubleshooting, snapshot monitoring limits
