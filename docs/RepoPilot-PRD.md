# RepoPilot — Product requirements document

**Version 1.0 · 17 December 2026 · Windows-first desktop application**

| Decision | Baseline |
| --- | --- |
| Product | A local dashboard for managing many GitHub repositories |
| Primary user | A developer or maintainer responsible for personal and organization repositories |
| Approved technology | Rust application code, egui/eframe, git2, octocrab, Tokio, redb and Cargo |
| First release | Find repositories, inspect changes, monitor commits and tags, and safely push one existing branch |
| Next release | Selective bulk branch pushes, groups, tray monitoring and notifications |
| Document status | Implementation proposal. The stack is approved. Release boundaries, defaults and performance targets are proposed for validation. |

**Quick navigation** — [Scope](#2-scope-and-boundaries) · [Screens](#3-user-experience) · [Requirements](#4-functional-requirements) · [Push workflow](#44-push-review-and-execution) · [Architecture](#5-technical-design-constraints) · [Security](#6-security-and-privacy) · [Delivery](#8-delivery-plan) · [Tests](#9-verification-and-release-gate)

## 1. Product outcome

A maintainer opening RepoPilot should be able to answer three questions from one screen.

1. **What changed on GitHub?** See new commits and changes to tag names or targets since the last successful observation.
2. **What is waiting on this computer?** Find uncommitted files, unpublished commits, missing upstreams and divergent branches across local checkouts.
3. **What can I publish safely?** Inspect the exact commits and destination, approve a push, and verify the result without switching repositories in a terminal.

A typical morning starts with 80 repositories and 25 local checkouts. The maintainer filters for **Ahead**, sees three branches, opens the outgoing commits for one and pushes it. A fourth checkout has both local and remote commits and stays visible under **Diverged**. An upstream project published a new tag overnight. Its activity entry links to the tagged commit, even though the project has no local checkout.

### Success measures

| Outcome | Proposed release target | Measurement |
| --- | --- | --- |
| Identify work quickly | At least 4 of 5 first-time testers find every ahead and diverged checkout in a 50-row sample within 60 seconds | Moderated task with a known answer key |
| Understand a push | All 5 testers can name the destination repository, branch and outgoing count before confirming | Observe a preview with different local and upstream branch names |
| Observe changes reliably | Every seeded tip or tag change after baseline that persists through a complete successful scan appears once | Replay recorded snapshots, including duplicate deliveries and restarts |
| Avoid unintended writes | Zero unapproved remote updates or edits to working files, the index, local branches or local tags in the MVP test suite | Compare refs, index and file hashes before and after each scenario |
| Make uncertainty visible | Every incomplete, stale or inaccessible data source displays its state and last successful check | Inject timeouts, incomplete pagination, revoked access and offline startup |

The targets above await validation. Evaluate them using test fixtures and voluntary usability sessions. Product telemetry is off by default.

## 2. Scope and boundaries

| Capability | v1.0 · Required | v1.1 · Planned | v1.2 and later |
| --- | --- | --- | --- |
| Inventory | GitHub.com, one signed-in identity, multiple selected owner connections, local folder scan, favorites, search and filters | Saved groups and views | Multiple signed-in identities and enterprise hosts |
| Activity | Unified commit and tag feed, history, unread markers, local changes and remote checks while open | Optional tray mode and system notifications | Release tracking and Actions status |
| Publishing | Preview and push a single existing tracked branch over HTTPS | Selective batch of independently reviewed branch pushes | Create and publish selected tags, publish new branches |
| Local workflow | Inspect status, fetch for comparison, view commit changes, open folder or browser | Editor shortcuts and additional watched branches | Evaluate clone, branch switching, staging and commit creation |
| Delivery | Windows 11 x64, local storage, no hosted service | Additional Windows packaging options | macOS and Linux after platform-specific validation |

**Out of scope for v1.0** — automatic pushes, pull/merge/rebase, force pushes, deleting or replacing remote refs, running repository scripts, modifying Git configuration, resolving conflicts, Git LFS upload, release publication and AI-generated changes. RepoPilot manages independent repositories. It does not combine their histories or copy source code to a central service.

### Stakeholder assumptions

- The maintainer already uses a local editor or Git client to create commits. RepoPilot publishes those commits.
- Monitoring while the window is open or minimized meets the first release need. Exiting ends all scheduled work.
- A GitHub account can span several owners. Each owner can have its own credential with a narrower repository selection. Only resources accessible to the configured credentials appear.
- An internet connection is necessary for discovery on GitHub, refreshing remote information and pushing. Local inspection and previously cached activity remain available offline.
- All application source, including the UI, is Rust. The approved `git2` crate binds to native libgit2 written in C. Packaging must include required native components. Users should not have to install Git, Node.js, Python or a database server.

## 3. User experience

### 3.1 First launch

1. Offer **Connect GitHub**, **Scan folders** and **Continue offline**. Never require a GitHub credential to inspect an existing local repository.
2. For a connection, explain the owner and repository scope. Validate the credential, show the authenticated login, then display the accessible inventory with checkboxes for monitoring.
3. For a scan, show the selected roots, exclusions and a cancellable progress indicator. Preview detected repositories, possible matches and ambiguous remotes before saving.
4. Import the selection, display useful rows immediately and load additional metadata in the background. Establish an initial activity baseline without marking old history as new.
5. Show a summary such as “62 GitHub repositories, 21 linked checkouts, 3 local-only checkouts, 2 matches need review.” Each count opens the corresponding filter.

### 3.2 Main screens

| Screen | Information and actions |
| --- | --- |
| Dashboard | Repository totals, checkouts ahead, diverged, modified, stale and needing attention. Select a count to filter the table. Refresh one, selected, or all. |
| Repository detail | Header with owner/name, path, branch, upstream, destination and timestamps. Tabs for Overview, Commits, Tags and Changes. |
| Activity | Time-ordered observations across monitored repositories. Filter by repository, event type, time range and unread state. Open a commit, tag or repository. |
| Push review | Account, remote URL without credentials, full destination branch, old and proposed object IDs, outgoing commits, changed files and warnings. |
| Operations | Pending work, progress, verified results, blocked items and recovery actions. Allow copying a sanitized diagnostic summary. |
| Settings | Connections, local roots, exclusions, monitoring frequency, cache retention, theme, privacy and data removal. |

### 3.3 Dashboard behavior

Default columns are repository, checkout or monitored branch, working tree, ahead/behind counts, latest observed commit, most recently detected tag, last successful remote check and available action. Expand a repository to see separate checkout rows. Repository totals count unique repositories. Branch and working-tree counts explicitly count checkouts.

| Example row | Local state | Remote comparison | Action |
| --- | --- | --- | --- |
| api · main | 2 modified files | 3 ahead, 0 behind | Review 3 commits, warn that files are excluded |
| docs · release | Clean | 1 ahead, 2 behind | Compare histories |
| tools · main | Clean | Last checked yesterday | Refresh before review |
| library · default branch | No local checkout | New tag detected | Inspect tag |
| client · detached HEAD | Clean | No branch selected | Open checkout |

- Keep working-tree state independent of synchronization. A clean checkout can be behind. A modified checkout can have a synchronized branch.
- Search owner, repository, path and branch. Combine filters across dimensions. Sort counts numerically, put unknown values last, and persist the chosen columns and sort order.
- Distinguish **No repositories**, **No matching results**, **Checking**, **Offline**, **Partial data** and **Access lost**. Each state offers one useful next action. Never show a failed request as an empty history.
- Support keyboard navigation, visible focus, text with status icons, light and dark themes, scalable text and copyable full identifiers. Use Ctrl+K for search, F5 for refresh and Escape to dismiss a dialog. Focus Cancel by default in a push confirmation.

## 4. Functional requirements

All requirements in this section are mandatory for v1.0. Section 9 defines the corresponding release tests.

### 4.1 Repository inventory and identity

| ID | Behavior | Acceptance condition |
| --- | --- | --- |
| INV-01 | Enumerate accessible GitHub repositories across all response pages. Show owner, visibility, archived/fork flags, default branch and connection. | A 235-item fixture spanning three pages loads exactly once per repository. An interrupted page preserves earlier inventory and shows partial status. |
| INV-02 | Scan only user-selected directories. Recognize ordinary checkouts and linked worktrees with a Git metadata file. Skip metadata internals, junction cycles and excluded trees. | Scanning overlapping roots twice creates no duplicate worktree. Permission errors list affected paths without aborting other roots. |
| INV-03 | Match GitHub remotes using normalized host and owner/name, then bind the confirmed GitHub repository ID to a local checkout. | HTTPS and SSH URLs for the same repository match for display. Forks, renamed repositories, multiple remotes and separate worktrees retain the right identities. |
| INV-04 | Let users link, unlink, hide, favorite and stop monitoring an item. Do not infer a push destination from the repository name alone. | Unlinking leaves files, Git configuration and remote repositories untouched. A missing folder offers Relocate or Forget. |
| INV-05 | Provide an indexed, filterable dashboard with persisted preferences. | A combined “favorite + ahead + modified” filter survives restart. Clearing it restores all visible rows. |

Use the GitHub host and stable repository ID for remote identity. Use a separate checkout identifier for each canonical working directory. Track the shared Git directory so linked worktrees cannot start conflicting operations. Treat bare repositories and uninitialized submodules as unsupported for local publishing. Display them with a reason if encountered.

### 4.2 Branch and working-tree status

**GIT-01** — Read HEAD, the checked-out branch, upstream, remote configuration, operation state and counts of staged, unstaged, untracked and conflicted files. Show changes by path on demand. Do not execute external filters, text converters or repository-provided commands.

**GIT-02** — Compare the local tip with the last verified upstream using commit graph reachability. Ahead means commits reachable only from the local tip. Behind means commits reachable only from the upstream tip. Never derive these counts from timestamps, file changes or a GitHub repository's last update time.

| Evidence | Display | Publishing decision |
| --- | --- | --- |
| Both tips known, equal | Synced | No work to push |
| Ahead > 0, behind = 0, verified ancestry | Ahead | Eligible for review if all other checks pass |
| Ahead = 0, behind > 0 | Behind | Block and explain how to update externally |
| Both counts positive | Diverged | Block and offer a comparison |
| Unborn branch, detached HEAD or absent upstream | Specific reason | Block and show the missing setup |
| No common history, shallow boundary prevents proof, or missing objects | Unknown ancestry | Block until a reliable comparison is possible |
| Network check stale or incomplete | Last known result with age | Require fresh remote verification |

**GIT-03** — Distinguish the GitHub default branch from each checkout's upstream. Always label which branch an activity event describes. When a verified upstream tip changes, fetch the specific comparison ref as needed. Limit writes to Git objects and the applicable remote-tracking ref. Disable implicit tag downloads and pruning. Leave the checked-out files, index, local branches and local tags unchanged.

**GIT-04** — A user may refresh a single checkout immediately. If the upstream was deleted, display “Upstream missing” and preserve history. A local tracking ref alone never proves the remote branch still exists.

### 4.3 Commit and tag monitoring

**ACT-01** — Monitor the default branch of each selected GitHub repository and the tracked branches of its linked checkouts. Deduplicate overlapping branch selections. Show commit subject, author, commit time, short ID and source branch. Provide full object ID, parent IDs, full message, file summary and a GitHub link where available. Load historical pages on demand.

**ACT-02** — On first success store a baseline per branch. On a fast-forward, walk the newly reachable commits until the previous history boundary. For rewritten history, record the old and new tips, label the change, and rebuild the affected window. If the history is incomplete, show a gap with **Load more**. Avoid inferring a rewrite solely from a missing page.

**ACT-03** — Track tag names and the exact object IDs referenced by each tag. Where available, also store the peeled target and object type. Preserve annotated tag identity even when two annotations point to the same commit. Show local-only, remote-only, matching and conflicting tags separately. Remote monitoring never overwrites a local tag.

**ACT-04** — Compare complete snapshots to classify tag additions, moves and removals. Show both targets for a moved tag. On a partial scan, keep the previous baseline and display “Tag scan incomplete.” Verify a missing tag by exact reference before recording removal. A release and a Git tag are distinct entities.

**ACT-05** — Record observation time separately from commit or tagger time. The dashboard's recent tag uses first detection time after the baseline. Show “No new tags” until an addition is observed. Do not assign a creation date to a lightweight tag from its target commit. Present all tags in a searchable list.

**ACT-06** — Give each observation a persistent identity tied to its repository, ref and snapshot transition. Repeating a scan, restarting or loading overlapping pages must not duplicate events. A tag removed and later recreated at the same target is a new event. Marking events read never changes the synchronization baseline.

**Monitoring limitation** — Polling observes snapshots. A tag created and removed entirely between successful checks can go unseen. Do not advertise an exhaustive audit trail of GitHub activity.

### 4.4 Push review and execution

**PUSH-01 · Eligibility** — Offer review for an existing local branch with a verified existing upstream on GitHub.com over HTTPS. Resolve the effective push destination, including push URL overrides, separately from the fetch URL. Require a unique, trusted destination matching the linked repository and selected account. Display the exact destination before approval.

Block publishing for a read-only connection, an archived repository, an ambiguous target, a mismatched push URL, multiple push targets, conflicts, an active merge/rebase/cherry-pick, or an unsupported transport. Treat server-side permission and branch policy checks as authoritative. Offer a GitHub link or **Open folder** when the user must act elsewhere.

**PUSH-02 · Preflight** — Under a per-repository operation lock, refresh the remote branch and establish that it is an ancestor of the proposed tip. Detect configured pre-push hooks, Git LFS requirements and unsupported repository behavior. Do not bypass a required hook or attempt an incomplete LFS upload. Where compatibility cannot be established, explain the limitation and direct the user to their existing Git client.

**PUSH-03 · Review** — Build an immutable preview with the account, repository identity, checkout, source ref, proposed commit ID, destination URL, destination ref and expected old remote ID. Show all outgoing commits through a paged list, the total count, a changed-file summary and on-demand diffs. Clearly label binary files, large diffs and truncated previews. Uncommitted files stay local. The confirmation button names the action, for example **Push 3 commits to acme/api → main**.

**PUSH-04 · Confirmation** — Require an explicit user gesture for each v1.0 push. Cancel discards the preview without publishing. Immediately before sending, recheck the source, account, destination and remote tip. If any approved value changed, invalidate the preview and require another review. Reject unexpected updates during push negotiation, including a missing or newly created destination branch. Submit exactly one non-forced branch update. Never send wildcard refspecs, additional tags or a mirror operation.

**PUSH-05 · Verification** — Capture the per-reference server response and re-read the destination ref. An API call returning without an error is insufficient proof of success. If the new remote tip matches the reviewed commit, mark the destination verified. If a later remote update is detected, distinguish that from a rejected push and refresh the comparison.

| Result | Evidence | User experience |
| --- | --- | --- |
| Verified | Destination matches reviewed commit and no rejection was received | Record the verified tip, refresh status and offer **View on GitHub** |
| Rejected | Server explicitly rejects the update | Present the sanitized reason, preserve local commits and offer a relevant next step |
| Changed since review | Local tip, remote tip, account or destination differs before submission | Send nothing and offer **Review again** |
| Outcome unknown | Connection lost after sending, app interrupted, or verification inconclusive | Show **Check remote**. Never retry automatically. |
| Canceled | User canceled before transmission | Record no remote change and dismiss the preview |

**PUSH-06 · Recovery** — Persist in-flight intent before transmission. On restart, reconcile uncertain operations against the remote before allowing another attempt. If the expected tip is already present, show “Commit found on remote” without claiming who pushed it. If absent, require a fresh comparison and user approval. Cancellation after transmission cannot guarantee rollback.

### 4.5 Scheduling and freshness

**MON-01** — Show last attempt, last success and current status per source. Indicate stale data after two missed scheduled intervals or immediately after a failed refresh. A successful check with no changes advances freshness. A failed scan never advances its baseline.

| Work | Proposed default while running | Limits |
| --- | --- | --- |
| Local modifications | Watch selected checkouts and debounce events for 750 ms | Coalesce bursts, skip Git object internals and retain manual refresh |
| Local fallback | Every 30 seconds for the active checkout, every 5 minutes for other watched checkouts | Rotate through inactive checkouts to avoid simultaneous scans |
| Branch tips | Every 5 minutes for favorites and 15 minutes for other monitored repositories | Fetch history only when a tip changes or the user requests it |
| Tag snapshots | Every 15 minutes for favorites and 60 minutes for others | Page to completion before inferring removals |
| Inventory | On connection, at startup and every 60 minutes | Preserve prior links during partial discovery |
| Push verification | Immediately before review, at submission and after sending | Independent of scheduled data freshness |

**MON-02** — Use a priority queue with interactive actions first. Start with one in-flight GitHub REST request per credential and up to four background local workers. Serialize Git writes sharing a Git directory. Combine duplicate refresh requests and use bounded queues. Pausing background work must leave manual actions available.

**MON-03** — Use conditional requests where supported. Follow pagination links, honor server retry instructions and rate reset headers, and apply bounded exponential backoff with jitter to transient read failures. Distinguish expired credentials, policy denial and throttling. Never automatically retry a push.

**MON-04** — Adapt cadence to the available request budget. For example, 100 standard repositories at four branch checks and one tag check per hour require about 500 initial requests per hour before additional branches, pagination or detail calls. Reserve 20% of the observed budget for interactive work. When constrained, defer low-priority scans, show the next estimated check and preserve stale indicators.

**MON-05** — On startup render cached data before scheduling a staggered refresh. After sleep, resume once per overdue job. Do not replay every missed interval. In offline mode, suspend network work and keep local inspections available. Exiting cancels pending reads and preserves uncertain push state.

## 5. Technical design constraints

Use one desktop process with clear Rust module boundaries. Keep the UI independent of network, Git and storage implementations so the most consequential behaviors can be tested with deterministic fixtures.

| Responsibility | Approved or proposed component | Contract |
| --- | --- | --- |
| Desktop shell and tables | `eframe`, `egui`, `egui_extras` | Render visible rows, dispatch typed actions and consume immutable view data |
| Git adapter | `git2` with libgit2 | Read status, inspect history, fetch explicit refs and submit reviewed updates |
| GitHub adapter | `octocrab`, `reqwest` where necessary | Authenticate, paginate, return response metadata and translate errors |
| Orchestration | `tokio` | Schedule jobs, apply concurrency limits and move blocking Git work off the UI thread |
| Local storage | `redb`, `serde` | Transactional snapshots, versioned records and indexed queries |
| Local integration | `notify`, `keyring` | Watch selected paths and access OS-protected credentials |
| Diagnostics | `tracing`, `thiserror`, `anyhow` | Typed domain failures and sanitized support details |
| Packaging and quality | Cargo, rustfmt, Clippy, Rust tests | Commit the lockfile and produce reproducible release instructions |

### 5.1 Module responsibilities

- **UI** owns transient selection, layout and dialogs. It submits commands such as RefreshCheckout, PreparePush and ConfirmPush. It never constructs a remote update or reads secrets.
- **Application services** own repository linking, monitoring, comparison, push policy, approval and recovery. A confirmation refers to one immutable preview ID and is consumed once.
- **Domain** defines repository identity, checkout, ref snapshot, activity transition, freshness, push plan and outcome. Keep comparison and eligibility rules independent of I/O.
- **Adapters** implement Git, GitHub, storage, keyring, clock and filesystem access. Provide fake adapters for integration and failure tests.
- **Scheduler** delivers progress and results through bounded channels. Discard obsolete responses using a generation number per source. A delayed refresh cannot overwrite a newer push result.

### 5.2 GitHub integration

| Purpose | Interface | Required behavior |
| --- | --- | --- |
| Validate identity | `GET /user` | Resolve the authenticated user ID and login before associating a connection |
| Discover inventory | `GET /user/repos` | Follow all pages and deduplicate across authorized connections |
| Resolve repository | `GET /repos/{owner}/{repo}` | Confirm repository ID, current name, default branch and archive status |
| Read commits | `GET /repos/{owner}/{repo}/commits` | Specify the branch or object ID and paginate history as needed |
| Read branch or tag | Git reference endpoints for exact and matching refs | Compare full ref names, handle empty repositories and resolve annotated tag objects as needed |
| Publish | libgit2 smart HTTPS transport | Enforce the approved branch update and inspect per-ref callbacks |

Pin a supported REST API version in one adapter. Encode branch and tag names correctly, including names with slashes. Treat an inaccessible private repository as unavailable until access is confirmed. A 404 alone is insufficient evidence of deletion.

### 5.3 Persistent records

| Record | Key and essential fields |
| --- | --- |
| Connection | Local connection ID, GitHub user ID, owner scope, display login, credential handle and last validation |
| Repository | Host + GitHub ID, canonical owner/name, visibility, default branch, monitored flag and favorite |
| Checkout | Checkout ID, canonical path, shared Git directory ID, optional repository link, selected remote and upstream |
| Ref snapshot | Repository, connection scope, full ref, exact target, optional peeled target, generation and last complete observation |
| Commit summary | Repository + object ID, parent IDs, subject, author and commit time |
| Activity event | Stable event ID, repository, ref, prior and current targets, kind, observation time and read state |
| Operation | Operation ID, checkout, sanitized destination, approved IDs, phase, timestamps and outcome |
| Sync state | Source, validator, last attempt, last success, completeness, retry time and failure category |
| Preferences | Schema version, roots, exclusions, filters, display settings and scheduling choices |

Commit a completed snapshot and its derived events together in a redb transaction. Keep incomplete scans separate. Store timestamps in UTC and render them in the user's timezone with absolute times available on hover.

Default retention is 90 days for activity and completed operations, 30 days for diagnostic logs and up to 500 cached commit summaries per repository. Preserve active baselines, preferences and unresolved operations. Fetch older history on demand. Avoid persisting raw file contents or diff bodies. Before a schema migration, preserve a recoverable database copy. On corruption, offer recovery or an explicit cache rebuild without touching repository files.

## 6. Security and privacy

| ID | Requirement |
| --- | --- |
| SEC-01 | Start with fine-grained personal access tokens for GitHub.com. Support one credential per selected owner under the same verified user identity. Request metadata and contents read access for monitoring. Explain that pushing requires contents write access and may be limited by additional policies. Do not request organization administration privileges. |
| SEC-02 | Accept a token only through a masked field. Save it in the OS credential store through `keyring`. If storage fails, offer session-only use or cancel. Never persist credentials in redb, configuration, diagnostics, URLs or crash reports. |
| SEC-03 | Send credentials only to the verified GitHub API and Git HTTPS origins for the intended connection. Reject unexpected redirects, embedded credentials, insecure protocols and invalid certificates. Never pass an API credential to an arbitrary remote discovered on disk. |
| SEC-04 | Treat repository files, hooks, remote configuration, commit messages, tag names and server output as untrusted input. Display text safely. Do not launch commands from repository metadata. Open only validated paths or GitHub links after a user action. |
| SEC-05 | Store metadata in per-user application storage. Explain that cached private repository names and commit subjects are sensitive and that the database is not independently encrypted in v1.0. Rely on OS account access controls and offer **Clear local data**. |
| SEC-06 | Disconnecting stops scheduled jobs, invalidates previews and removes the stored credential. Purge cached private content unique to that connection and retain only minimal unresolved-operation metadata for recovery. Explain that deleting a local credential does not revoke a token on GitHub. |
| SEC-07 | Provide local, rotating diagnostics with no source contents, tokens, authorization headers or raw credential-bearing URLs. Support export only after showing the sanitized content to the user. Disable automatic external reporting. |

### Failure messages

Use a short reason and one concrete recovery action. Show technical detail on demand.

| Scenario | Example message | Primary action |
| --- | --- | --- |
| Remote advanced during review | “The remote branch changed. Review the new commits before pushing.” | Review again |
| Protected branch | “GitHub rejected this update. The branch may require a pull request.” | View on GitHub |
| Expired credential | “RepoPilot could not authenticate this connection. Your local work is unchanged.” | Reconnect |
| Throttled | “GitHub paused updates. Cached results are shown until the next check.” | View retry time |
| Unconfirmed push | “The connection closed before verification. This commit may already be on GitHub.” | Check remote |
| Hook or LFS dependency | “This checkout needs a Git workflow RepoPilot cannot run safely.” | Open folder |

## 7. Performance and accessibility

Proposed benchmark profile — Windows 11 x64, four logical CPU cores, 8 GB RAM, SSD, release build, 500 cached GitHub repositories, 100 local checkouts with 1,000 tracked files each and 20,000 cached activity events. Use a reproducible fixture. Measure network time separately. Record results for at least 30 repeated interactive runs.

| ID | Target | How to verify |
| --- | --- | --- |
| NFR-01 | Cached dashboard interactive within 2 seconds at the 95th percentile | Start with an existing cache and disconnected network |
| NFR-02 | Filter or sort results within 150 ms at the 95th percentile | Repeat mixed queries while refresh jobs run |
| NFR-03 | No UI freeze longer than 250 ms during normal scanning, refresh or push review | Record main-thread stalls with delayed adapters |
| NFR-04 | Idle working set below 250 MB and average CPU below 2% of total system capacity | Measure 10 minutes after baseline with no repository changes |
| NFR-05 | Active checkout edit visible within 3 seconds at the 95th percentile when watchers operate | Modify tracked files repeatedly and measure event-to-render time |
| NFR-06 | All primary flows operable by keyboard at 100%, 150% and 200% Windows scaling | Test search, inspection, review, cancellation and recovery at 1280 × 720 and above |
| NFR-07 | No corruption or lost pending-push record after interrupted writes | Terminate the fixture app at each persistent operation boundary and restart |

Test Windows Narrator for table labels, selected states, warnings and confirmation actions. A missing accessible name on a publishing action blocks release. Provide a compact layout or scrollable detail pane when the full table cannot fit.

## 8. Delivery plan

### v1.0 implementation order

| Milestone | Deliverable | Exit condition |
| --- | --- | --- |
| M0 · Technical validation | Small Rust prototype with a table, credential storage, redb transaction and instrumented git2 transport | Demonstrate an HTTPS push to a disposable test repository, per-ref rejection handling, negotiation cancellation on an unexpected update, and packaging on a clean Windows machine |
| M1 · Local inventory | Folder scan, checkout identity, local status and cached dashboard | Scan overlapping roots and linked worktrees without duplicates or file changes |
| M2 · GitHub monitoring | Connections, remote linking, activity baseline, commit and tag changes, freshness and rate handling | Multi-page fixtures, partial scans and offline recovery pass |
| M3 · Safe publishing | Immutable preview, confirmation, verification, operation log and crash recovery | All publishing scenarios in section 9 pass against controlled remotes |
| M4 · Release candidate | Installer or portable package, accessibility review, diagnostics, recovery guide and benchmarks | Pass the v1.0 release gate and record known limitations |

**Technical stop condition** — If the chosen git2 transport cannot reliably reject an unexpected destination or object ID before transmission, keep publishing disabled in that build. Document the failing fixture and resolve the transport design before shipping v1.0. A read-only prototype can still validate the dashboard.

### v1.1 selective bulk pushes

- **BULK-01** — Select checkout rows explicitly. When selecting a filtered set, display the count and any hidden selections. Never expand the selection silently after refreshing.
- **BULK-02** — Run the same eligibility and preview checks per checkout. Present eligible, skipped and blocked rows with reasons. Reject duplicate destinations within a batch. A batch containing only blocked rows cannot be confirmed.
- **BULK-03** — Confirm an immutable list of destinations and outgoing commit counts. Execute one push at a time initially. Revalidate each item just before sending and skip any changed plan. Pause on an uncertain outcome or a shared credential failure.
- **BULK-04** — Show verified, rejected, skipped, canceled and unknown totals. Stop cancels unsent items. Successful updates remain published. No cross-repository rollback is promised. Retry only explicitly selected failures after a fresh review.
- **BULK-05** — Add saved groups, opt-in tray mode and notifications for selected events. Deduplicate alerts, group bursts and hide private commit subjects on the lock screen by default.

**Acceptance example** — Select five checkouts. Two succeed, one has diverged, one is rejected by branch policy and one changes after review. The summary shows two verified, one rejected and two skipped, each with a reason. Only the three approved, still-eligible attempts contact the server for a write.

### v1.2 and later

1. Add explicit creation of local lightweight and annotated tags. Preview the exact target and publish only individually selected tags. Refuse an existing remote name with a different target. Never implicitly publish tags during branch pushes.
2. Add release monitoring as a separate activity type. Distinguish draft, prerelease and published states where authorized.
3. Evaluate new branch publishing, additional identities, SSH transport, pull request links, CI status and platform-specific packaging using observed user needs. Keep destructive operations outside the normal push workflow.

## 9. Verification and release gate

Test with generated repositories, mocked GitHub responses, a controllable Git remote and a disposable GitHub sandbox. Never run publishing tests against a maintainer's working repositories. Capture pre- and post-test remote refs, local refs, index and working-tree hashes. Account for intentionally refreshed remote-tracking refs.

| Test | Requirements | Scenario and expected result |
| --- | --- | --- |
| T01 | INV-01, INV-03 | Load 235 repositories, including forks and a renamed repository. Preserve stable links across refreshes and never merge different GitHub IDs. |
| T02 | INV-02, INV-04, INV-05 | Import overlapping paths, a linked worktree, a junction cycle and an unreadable directory. Reimport, filter, relocate and unlink without deleting a checkout. |
| T03 | GIT-01, GIT-02 | Exercise equal, ahead, behind, divergent, unborn, detached and shallow histories. Cross-check independent working-tree flags, counts and eligibility. |
| T04 | GIT-03, GIT-04 | Change the default branch, delete the upstream and refresh a local checkout with conflicting local tags. Preserve local tags and show the correct branch context. |
| T05 | ACT-01, ACT-02, ACT-06 | Baseline, fast-forward by several commits, replay pages, restart and rewrite a branch. Avoid duplicates and flag the history change. |
| T06 | ACT-03, ACT-04, ACT-05, ACT-06 | Create, retarget, delete and recreate a tag. Include an annotated tag that points to the same commit with a new annotation. An incomplete scan produces no false deletion. |
| T07 | MON-01, MON-02, MON-03, MON-04, MON-05 | Inject offline startup, rate exhaustion, sleep, timeout, delayed responses and a 304. Ensure fair resumption, accurate timestamps and responsive manual refresh. |
| T08 | PUSH-01, PUSH-02, PUSH-03 | Review three commits with unstaged changes and a local tag. Verify the exact destination and excluded files. Cancel and confirm no remote update. |
| T09 | PUSH-04, PUSH-05 | Confirm one fast-forward update. Verify only the named branch changes and the destination tip matches the proposal. Double-clicking creates no second push. |
| T10 | PUSH-01, PUSH-02, PUSH-04 | Change HEAD, delete or advance the upstream, swap a push URL, install a required hook or introduce an LFS requirement. Every unsupported or stale plan stops before sending. |
| T11 | PUSH-05, PUSH-06 | Simulate a server rejection, connection loss after acceptance and process termination during transmission. Reconcile results without a blind retry. |
| T12 | SEC-01, SEC-02, SEC-03, SEC-04 | Test read-only access, locked keyring, invalid certificates, malicious redirect and untrusted repository configuration. No credential reaches an unauthorized destination. |
| T13 | SEC-05, SEC-06, SEC-07 | Disconnect a private owner, inspect cache and diagnostics using synthetic secrets, clear local data and verify checkout files remain untouched. |
| T14 | NFR-01 through NFR-07 | Record the performance profile, keyboard and screen reader results, scaling checks and crash recovery evidence on a clean Windows installation. |

### Definition of done for v1.0

- [ ] M0–M4 exit conditions and T01–T14 pass. Attach test results and measured benchmarks to the release record.
- [ ] Formatting, Clippy, unit tests, adapter integration tests and a locked release build pass in CI.
- [ ] Verify installation, first run, update, cache migration, offline use and uninstall on Windows without a preinstalled Git executable.
- [ ] Verify the build contains the required native components, dependency licenses, version metadata and package checksum.
- [ ] Document required token permissions, credential removal, supported remotes, data retention, troubleshooting and the limits of snapshot monitoring.
- [ ] Resolve all known defects that could publish an unintended ref, expose a secret, corrupt data, bypass a required workflow or report a failed operation as successful.
- [ ] Record any remaining lower-severity issues and any approved changes to the proposed targets.

## 10. Decisions to validate before release

| Question | Working decision | Validation point |
| --- | --- | --- |
| How large is the actual inventory? | Design for 500 cached repositories and 100 local checkouts | Compare with a representative anonymized count before performance sign-off |
| Are tokens acceptable for onboarding? | Fine-grained tokens per owner for v1.0 | Test personal and organization onboarding, including pending approval. Revisit GitHub App sign-in if setup is a barrier. |
| Are HTTPS-only pushes sufficient? | SSH remotes can be matched for monitoring. Publishing requires a supported HTTPS destination. | Review the mix of SSH, LFS and custom hooks before M3 |
| Should bulk publishing ship immediately? | Validate the single-repository flow before v1.1 batching | Review the M3 safety results and maintainer feedback |
| How much background activity is acceptable? | Refresh while running, optional tray later | Measure request consumption, CPU and battery use on a representative Windows laptop |

## 11. Engineering references

Use these primary references when pinning dependencies and implementing the adapters. Verify behavior against the locked versions during M0.

- [egui and eframe](https://github.com/emilk/egui) and [egui_extras table rendering](https://docs.rs/egui_extras/latest/egui_extras/struct.TableBody.html)
- [git2 Rust bindings](https://docs.rs/git2/latest/git2/), [remote operations](https://docs.rs/git2/latest/git2/struct.Remote.html), [push callbacks](https://docs.rs/git2/latest/git2/struct.RemoteCallbacks.html) and [negotiated updates](https://docs.rs/git2/latest/git2/struct.PushUpdate.html)
- [Git push semantics](https://git-scm.com/docs/git-push) and [Git status semantics](https://git-scm.com/docs/git-status)
- [GitHub authentication](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/about-authentication-to-github) and [fine-grained token limitations](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens)
- [GitHub repository discovery](https://docs.github.com/en/rest/repos/repos), [commits](https://docs.github.com/en/rest/commits/commits) and [Git references](https://docs.github.com/en/rest/git/refs)
- [GitHub REST API best practices](https://docs.github.com/en/rest/using-the-rest-api/best-practices-for-using-the-rest-api), [octocrab](https://docs.rs/octocrab/latest/octocrab/) and [redb](https://github.com/cberner/redb)
