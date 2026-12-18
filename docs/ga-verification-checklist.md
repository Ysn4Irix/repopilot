# v0.1.0 GA Verification Checklist

Tracks every external, OS-specific, and manual check before tagging `v0.1.0` and starting v1.1 implementation. Never mark an item checked without running it and recording evidence.

## Verified Locally (this workstation)

- [x] **Real NTFS junction-cycle test (`T02`):** `scanner::tests::t02_skips_real_ntfs_junction_cycle_without_looping` created a real `mklink /J` junction pointing to the parent scan root, verified `checkouts.len() == 1` and `skipped_cycles >= 1`, and cleaned up the junction before temp dir removal.
- [x] **Live invalid TLS certificate rejection (`SEC-03`):** `git2_adapter::tests::sec03_winhttp_and_reqwest_reject_invalid_tls_cert` ran against `https://self-signed.badssl.com` without modifying Windows certificate stores:
  - `reqwest` (`schannel`): `Err(Network("error sending request for url (https://self-signed.badssl.com/info/refs?service=git-receive-pack)"))`
  - `libgit2` (`WinHTTP`): `Err(Git("unknown certificate check failure"))`
- [x] **Redirect preflight & cross-host redirect rejection (`SEC-03`):** `preflight_rejects_same_host_and_http_downgrade_redirects` and `libgit2_rejects_cross_origin_redirect_without_following` pass.
- [x] **`cargo deny check` updates (`656f600`):** `advisories ok, licenses ok, sources ok` observed in GitHub Actions after migrating `chrono` -> `jiff 1.1.1` (`RUSTSEC-2026-0543`); `bans` wildcard errors resolved locally by pinning `version = "0.1.0"` on internal workspace path dependencies in `Cargo.toml` (`656f600`). Confirm `supply-chain` is green on `656f600` in the GitHub Actions tab before tagging.
- [x] **10-minute idle RAM/CPU soak (`NFR-04`):** Ran `target/release/repopilot-desktop.exe` (with isolated `%LOCALAPPDATA%`) for `600.2 s` on 12 cores (`2026-12-18T19:07:08Z`): `RAM_M0_MB=80.06`, min `78 MB`, max `80.82 MB`, final `78 MB` (`RAM_GROWTH_MB=-2.06`), `FINAL_AVG_CPU_PCT=0.0497%`, `CLOSED_CLEAN=True`.
- [x] **Multi-sample `1,000`-file checkout watcher timing (`NFR-05`):** `bench_t14::nfr05_thousand_file_watcher_multisample` (`1,000` tracked files, `10` timed edit -> debounced watcher -> `inspect_checkout_path` cycles): `p50=811.29 ms`, `p95=824.95 ms`, `max=824.95 ms` (budget `<= 3,000 ms`). Concurrent `t14_benchmark_profile_and_integrity` on `jiff 1.1.1` passed (`NFR-01` `p50=151.27 ms` / `p95=183.86 ms`, `NFR-02` `p50=0.019 ms` / `p95=0.136 ms`, `NFR-05` single-file `760.27 ms`, `NFR-07` `True`).
- [x] **Code, tests, license metadata, and portable package:** `fmt`, `clippy -D warnings`, `62/62` active tests (after v1.1 + `jiff 1.1.1`), `bench_t14`, `checklist.py` (`8/8` applicable pass at M4), stripped-`PATH` zip extraction (`--version` & `--self-check` exit `0` for `v0.1.0` RC), `268` third-party Win64 crate licenses in `THIRD_PARTY_LICENSES.txt` (`274` total workspace packages), and `octocrab` / `chrono` / `tracing-subscriber` removed.

## External & Manual Checks (Explicitly Waived for This Release)

> Recorded as **waived by user on 2026-12-18** (not executed; not marked passed). Re-open before enterprise or wider public rollout if risk tolerance changes.

### 1. Live disposable GitHub sandbox push (`PUSH-01` to `PUSH-05`, `T08`, `T09`, `T11`)
- **Status:** Waived by user on 2026-12-18 (covered locally by bare-repo and mock tests `t08`–`t11` plus live bad-TLS test; not tested against `github.com`).
- [ ] Create a **disposable** GitHub repository and a fine-grained PAT with `Metadata: Read-only` and `Contents: Read and write` scoped only to that sandbox repo.
- [ ] Clone it locally over HTTPS, add 1-3 test commits, connect the PAT in **Settings** with **Allow publishing with this token** checked, and link the checkout in **Selected detail**.
- [ ] Click **Review push** -> verify exact destination URL, refs, and outgoing commits -> click **Cancel** -> confirm remote branch tip did not move.
- [ ] Click **Review push** -> click **Push N commits to owner/repo -> branch** -> verify **Verified on remote** and confirm only the named branch moved on GitHub.
- [ ] Enable branch protection on the disposable repo (require PR) -> add 1 commit -> push -> confirm sanitized rejection reason appears and local commits remain intact.

### 2. Live `api.github.com` 235-repo / organization PAT onboarding (`INV-01`, `SEC-01`, `T01`)
- **Status:** Waived by user on 2026-12-18 (covered locally by loopback mock test `t01`).
- [ ] Connect a read-only fine-grained PAT covering personal + org repositories (including an org requiring pending admin approval if applicable).
- [ ] Verify paginated discovery preserves earlier pages if interrupted, shows `Access lost` / pending-approval errors clearly, and never merges distinct GitHub repo IDs.

### 3. Locked Windows Credential Manager vault (`SEC-02`, `T12`)
- **Status:** Waived by user on 2026-12-18 (covered locally by mock fallback test `falls_back_to_session_only_when_keyring_unavailable`).
- [ ] Simulate/test when Credential Manager is unavailable or denies writes: confirm connecting with session-only fallback unchecked refuses to save, and connecting with fallback checked reports `Session-only memory` and clears on exit.

### 4. Interactive Windows Narrator & DPI scaling (`NFR-06`, `T14`)
- **Status:** Waived by user on 2026-12-18 (automated UIA tree and click-through probes pass; interactive Narrator audio and 150%/200% DPI visual check not run).
- [ ] Launch `RepoPilot.exe` with populated local checkouts, linked remote repos, and an open **Push Review** modal.
- [ ] Step through Dashboard, Activity, Operations, Settings, and Push Review modal with **Windows Narrator** (`Win+Ctrl+Enter`): verify table row labels, selection state, `Cancel` default focus on Push Review, and accessible names on all inputs/buttons.
- [ ] Verify layout readability and zero clipped controls at **100%**, **150%**, and **200%** Windows scaling at `1280x720`.

### 5. Clean second-VM Windows OpenGL launch (`NFR-04`, packaging)
- **Status:** Waived by user on 2026-12-18 (stripped-`PATH` `--version`/`--self-check` and `objdump -p` DLL audit passed on this workstation; clean VM GUI launch not run).
- [ ] Extract `dist/repopilot-v0.1.0-win64-portable.zip` on a clean Windows 11 x64 VM without Git, Node.js, Python, or VC++ redistributable installed.
- [ ] Launch `RepoPilot.exe` visually, verify OpenGL (`glow`) window renders cleanly, verify offline startup, and verify exit leaves zero background processes.

### 6. `cargo deny check` & full soak (`T14`)
- [ ] Confirm `cargo deny check` (`supply-chain`) shows green on `656f600` in GitHub Actions (note: GitHub evaluates job `if:` before `needs`, so `release` being skipped alone does not prove `supply-chain` passed).
- [x] Run a 10-minute idle RAM/CPU soak (`NFR-04`: `78`–`80.82 MB`, `0.0497%` avg CPU, `CLOSED_CLEAN=True`) and multi-sample `1,000`-file checkout watcher timing (`NFR-05`: `p50=811.29 ms`, `p95=824.95 ms`, `max=824.95 ms`).

## Remote Configuration (No Push Performed)

- Remote configured: `origin` -> `https://github.com/Ysn4Irix/repopilot.git`
- Commands to review **only when you authorize pushing** (and after desired GA checks above pass):

```powershell
# Merge this local branch into main first (review locally):
git checkout main
git merge --ff-only feat/ga-checks-and-v1.1-plan

# Push main and optional v0.1.0 tag only when explicitly authorized:
git tag -a v0.1.0 -m "RepoPilot v0.1.0"
git push -u origin main --follow-tags
```
