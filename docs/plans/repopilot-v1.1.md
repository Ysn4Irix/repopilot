# RepoPilot v1.1 Implementation Plan

- **Status:** Implemented locally on `feat/v1.1-bulk-and-groups` (native Windows tray/toast crate deferred pending vetting; in-app coalesced alerts implemented)
- **Baseline:** v0.1.0 RC on `main` (`3774a14`, remote `origin` set to `https://github.com/Ysn4Irix/repopilot.git`, not pushed)
- **Source PRD:** [RepoPilot-PRD.md](../RepoPilot-PRD.md) (section 8, `BULK-01` to `BULK-05`)
- **Prerequisite Gate:** Complete remaining v0.1.0 external/manual GA checks in [ga-verification-checklist.md](../ga-verification-checklist.md) before tagging `v0.1.0` / `v1.1.0`.

## 1. Scope & Non-Goals

v1.1 extends the verified single-branch HTTPS push pipeline into **selective sequential bulk pushes**, **saved repository/checkout groups**, and **opt-in Windows system tray & notification support**.

**In scope:**
- `BULK-01`: Explicit multi-row checkout selection with visible selection count and hidden-selection disclosure (never silently expanded after refresh).
- `BULK-02`: Per-checkout eligibility/preflight reuse (`check_push_eligibility`), eligible/skipped/blocked breakdown with reasons, duplicate-destination rejection within a batch, confirm disabled when zero eligible rows remain.
- `BULK-03`: Immutable batch preview (`BulkPushPlan`), sequential one-at-a-time execution using `PushCoordinator`, immediate pre-send revalidation per item, skip drifted items, automatic pause on `OutcomeUnknown` or shared credential failure (`401`/`403`).
- `BULK-04`: Summary totals (verified, rejected, skipped, canceled, unknown), `Stop` canceling only unsent items, no cross-repository rollback promises, explicit retry of selected failures only after fresh review.
- `BULK-05`: Saved groups (persisted in `redb`), opt-in system tray mode, and opt-in Windows notifications (event deduplication, burst grouping, private commit subjects hidden on lock screen by default).

**Out of scope (deferred to v1.2+):**
- Tag creation or tag publishing (explicit single-tag flow only).
- Release monitoring as a separate entity type.
- New branch publishing, SSH pushes, multi-identity accounts, enterprise hosts, pull request links, CI status checks, and destructive Git operations.

## 2. Architecture & Crate Changes (Preserving Strict DAG)

No crate dependency rule changes: `repopilot-ui` continues to have zero dependency on `git2`, `reqwest`, `redb`, `keyring`, or `notify`.

| Crate | Planned Changes |
| --- | --- |
| `repopilot-domain` | New `bulk.rs` (`BulkSelection`, `BulkPushItem`, `BulkItemState`, `BulkPushPlan`, `BulkPushSummary`, `dedup_destinations`), new `groups.rs` (`SavedGroup`, validation rules), notification policy helpers (`NotificationPreferences`, burst coalescing key, lock-screen redaction). |
| `repopilot-strings` | Centralized labels for bulk selection bar, hidden-selection disclosure, duplicate-destination blocker, batch review modal, `Stop` button, outcome totals, saved group editor, tray menu, and notification privacy copy (zero em dashes). |
| `repopilot-app` | New `bulk.rs` (`BulkPushCoordinator` wrapping existing `PushCoordinator` sequentially, pause-on-unknown/auth-failure state machine, stop token), `groups.rs` CRUD helpers, extended `AppCommand` / `AppEvent` variants for bulk review/confirm/stop/retry and group management. |
| `repopilot-adapters` | New `redb` tables (`saved_groups`, `bulk_batches`) with schema version bump (`CURRENT_SCHEMA_VERSION = 2`) and mandatory pre-migration backup (`backup_before_migration`); worker integration for sequential batch loop; evaluate minimal Windows tray/toast crates (`tray-icon`, `notify-rust` or native WinRT toast) for license, maintenance, size, and `x86_64-pc-windows-gnu` compatibility before adding. |
| `repopilot-ui` | Dashboard explicit selection checkboxes + bulk action bar (showing selected count & hidden count, `Select visible` warning without hidden auto-expansion); **Bulk Push Review modal** (Cancel focused by default, eligible/skipped/blocked sections, duplicate destination alert, immutable per-item counts); **Operations** batch progress & summary panel (`Stop`, `Review failed selection`); **Settings** saved groups editor + opt-in tray/notification controls with private-subject redaction enabled by default. |

## 3. Granular Task Breakdown

| Task ID | Deliverable | Deps | Acceptance Check |
| --- | --- | --- | --- |
| `V11-01` | Domain models: `BulkPushPlan`, duplicate-destination detector, `SavedGroup`, notification policy | v0.1.0 GA | Pure unit tests cover duplicate HTTPS destinations (case-insensitive host/owner/repo + ref), empty/all-blocked batches, and private-subject redaction. |
| `V11-02` | `redb` schema v2 migration (`saved_groups`, `bulk_batches`) + pre-migration backup | `V11-01` | Reopening a v1 `cache.redb` creates `.v1.redb.bak`, migrates intact checkouts/connections/repos/events/ops, and recovers interrupted batch state cleanly. |
| `V11-03` | `BulkPushCoordinator` sequential executor + pause/stop/retry state machine | `V11-01`, `V11-02` | PRD acceptance test passes: 5 checkouts (2 verified, 1 diverged skipped before send, 1 rejected by branch policy, 1 changed after review skipped) -> only 3 approved attempts contact server. |
| `V11-04` | Worker wiring: serialize per `shared_git_dir_id` and per credential, stop unsent items, pause on `OutcomeUnknown` or `401`/`403` | `V11-03` | Double-confirm ignored; `Stop` leaves already-published repos verified and marks remaining unsent items `Canceled`; auth failure pauses remaining items without burning retries. |
| `V11-05` | UI: Dashboard selection column, hidden-selection banner, Saved Groups filter & CRUD | `V11-01`, `V11-02` | Refreshing never adds newly discovered rows to selection; hidden selected rows are counted explicitly; UIA/Narrator announces checkbox state and group names. |
| `V11-06` | UI: Bulk Push Review modal + Operations batch summary & selective retry | `V11-04`, `V11-05` | Cancel focused by default, `Escape` cancels before send, confirm disabled if 0 eligible, confirm button names count (e.g. `Push 3 approved repos sequentially`). |
| `V11-07` | Opt-in Windows tray mode & coalesced notifications (`BULK-05`) | `V11-02` | Off by default (`NFR-04` unchanged when disabled); exit closes worker cleanly; bursts coalesce into one summary; private commit subjects hidden when lock-screen redaction is on. |
| `V11-08` | v1.1 regression & portable package gate | `V11-01` to `V11-07` | `fmt`, `clippy -D warnings`, `cargo test --workspace --locked`, `bench_t14`, `checklist.py`, `cargo deny check`, stripped-`PATH` portable `.zip` test, and live UIA probe pass. |

## 4. Key Risks & Mitigations

| Risk | Mitigation |
| --- | --- |
| Silent selection growth on background refresh or filter change | Store explicit `HashSet<CheckoutId>`; never compute selection from current filter predicate. Display hidden-selected count whenever a filter hides selected rows. |
| Two linked worktrees pushing the same remote branch in one batch | Normalize `(canonical_https_url.to_ascii_lowercase(), destination_ref)` in `dedup_destinations` and block the entire duplicate pair before confirming. |
| Schema v2 upgrade risks losing v0.1.0 cache or pending ops | Keep `backup_before_migration` mandatory before altering tables; write a migration fixture test seeded from a real v1 `cache.redb` snapshot. |
| Tray/toast crate pulls non-Windows or GNU-incompatible deps | Run an isolated compatibility check on `x86_64-pc-windows-gnu` and MSVC CI plus `objdump -p` DLL verification before adopting any new crate (`AGENTS.md` section 10). |
| Notification spam or private repo leakage on lock screen | Default notifications to off, coalesce bursts within a sliding window, and redact private repo commit subjects by default. |

## 5. Verification Strategy

- **Unit & integration tests:** Add `t15_bulk_five_repo_acceptance_example` mirroring PRD section 8 verbatim (2 verified, 1 rejected, 2 skipped, exactly 3 write attempts), `t16_bulk_duplicate_destination_and_stop_pause`, `t17_schema_v1_to_v2_migration_backup`, and `t18_notification_coalescing_and_privacy`.
- **No unapproved remote operations:** Keep all publishing tests against local bare repositories and disposable sandboxes; never run bulk push tests against working maintainer repositories.
- **Release gate:** Run full v0.1.0 regression (`T01` to `T14`) alongside `T15` to `T18`, confirm idle RAM stays `< 250 MB` and idle CPU `< 2%` with tray mode disabled, and update `CHANGELOG.md` + `README.md` + `docs/architecture.md` before tagging `v1.1.0`.

## 6. Implementation & Verification Status (feat/v1.1-bulk-and-groups)

- `V11-01` **Done:** Added `repopilot-domain::{bulk, groups, notifications}` with `mark_duplicate_destinations`, `hidden_selection_count`, `SavedGroup`, `NotificationPreferences` (defaults `enabled: false`, `hide_private_subjects: true`), and `coalesce_alerts`.
- `V11-02` **Done:** Bumped `redb` `CURRENT_SCHEMA_VERSION` from `1` to `2` with `saved_groups` and `bulk_batches` tables. Caught and fixed a real Windows file-lock bug (`os error 33`) in `RedbStore::open`: schema version is now peeked and the handle released before copying `.v1.redb.bak` (`t17_schema_v1_to_v2_migration_creates_backup_and_preserves_data`).
- `V11-03` & `V11-04` **Done:** Added `repopilot-app::bulk::BulkPushCoordinator` executing sequentially via `PushCoordinator`, pausing on `OutcomeUnknown` or auth failures (`401`/`authentication`/`unauthorized`), and wired worker commands/events (reusing `build_push_preview` and preserving `prefs.notifications` across `SavePreferences`).
- `V11-05` & `V11-06` **Done:** Added Dashboard `Sel` column, explicit `Select visible` / `Clear selection` / hidden-selection indicator / `Review bulk push`, saved group filter strip, **Bulk Push Review modal** (Cancel default focus, `Escape` cancels), **Operations** bulk batch progress/summary (`Stop remaining`, `Review failed selection`), and **Settings** saved groups CRUD.
- `V11-07` **Scoped (in-app):** Implemented opt-in coalesced **in-app alerts** with private commit detail redaction on by default and zero dead controls. Native Windows tray/toast bindings remain deferred until a crate is vetted for license, maintenance, size, and `x86_64-pc-windows-gnu` compatibility (`AGENTS.md` section 10).
- `V11-08` **Partial (local checks pass):** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --locked` (`62/62` active tests passed; `1` live TLS test and `1` release benchmark ignored), `cargo tree -p repopilot-ui --depth 2` (zero adapter deps), `cargo build --release --locked`, `bench_t14` (`NFR-01` `p50=69.55 ms` / `p95=87.46 ms`, `NFR-02` `p50=0.009 ms` / `p95=0.079 ms`, `NFR-05` `771.35 ms`, `NFR-07` `True`), and live UIA click-through probe (`probe_v11.ps1`, `RAM_T0_MB=79.78`, `CLOSED_CLEAN=True`). `cargo deny check` and external/manual GA checks in [ga-verification-checklist.md](../ga-verification-checklist.md) remain open.
