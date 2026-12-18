# v0.1.0 GA Verification Checklist

Tracks every external, OS-specific, and manual check before tagging `v0.1.0` and starting v1.1 implementation. Never mark an item checked without running it and recording evidence.

## Verified Locally (this workstation)

- [x] **Real NTFS junction-cycle test (`T02`):** `scanner::tests::t02_skips_real_ntfs_junction_cycle_without_looping` created a real `mklink /J` junction pointing to the parent scan root, verified `checkouts.len() == 1` and `skipped_cycles >= 1`, and cleaned up the junction before temp dir removal.
- [x] **Live invalid TLS certificate rejection (`SEC-03`):** `git2_adapter::tests::sec03_winhttp_and_reqwest_reject_invalid_tls_cert` ran against `https://self-signed.badssl.com` without modifying Windows certificate stores:
  - `reqwest` (`schannel`): `Err(Network("error sending request for url (https://self-signed.badssl.com/info/refs?service=git-receive-pack)"))`
  - `libgit2` (`WinHTTP`): `Err(Git("unknown certificate check failure"))`
- [x] **Redirect preflight & cross-host redirect rejection (`SEC-03`):** `preflight_rejects_same_host_and_http_downgrade_redirects` and `libgit2_rejects_cross_origin_redirect_without_following` pass.
- [x] **Code, tests, license metadata, and portable package:** `fmt`, `clippy -D warnings`, `55/55` active tests (`30` adapters + `7` app + `16` domain + `1` strings + `1` ui), `bench_t14` (`NFR-01` `43.00 ms` p95, `NFR-02` `0.066 ms` p95, `NFR-05` `765.50 ms`, `NFR-07` recovered), `checklist.py` (`8/8` applicable pass), stripped-`PATH` zip extraction (`--version` & `--self-check` exit `0`), `274` Win64 crate licenses in `THIRD_PARTY_LICENSES.txt`, and `octocrab` removed.

## Remaining External & Manual Checks

### 1. Live disposable GitHub sandbox push (`PUSH-01` to `PUSH-05`, `T08`, `T09`, `T11`)
- [ ] Create a **disposable** GitHub repository and a fine-grained PAT with `Metadata: Read-only` and `Contents: Read and write` scoped only to that sandbox repo.
- [ ] Clone it locally over HTTPS, add 1–3 test commits, connect the PAT in **Settings** with **Allow publishing with this token** checked, and link the checkout in **Selected detail**.
- [ ] Click **Review push** -> verify exact destination URL, refs, and outgoing commits -> click **Cancel** -> confirm remote branch tip did not move.
- [ ] Click **Review push** -> click **Push N commits to owner/repo -> branch** -> verify **Verified on remote** and confirm only the named branch moved on GitHub.
- [ ] Enable branch protection on the disposable repo (require PR) -> add 1 commit -> push -> confirm sanitized rejection reason appears and local commits remain intact.

### 2. Live `api.github.com` 235-repo / organization PAT onboarding (`INV-01`, `SEC-01`, `T01`)
- [ ] Connect a read-only fine-grained PAT covering personal + org repositories (including an org requiring pending admin approval if applicable).
- [ ] Verify paginated discovery preserves earlier pages if interrupted, shows `Access lost` / pending-approval errors clearly, and never merges distinct GitHub repo IDs.

### 3. Locked Windows Credential Manager vault (`SEC-02`, `T12`)
- [ ] Simulate/test when Credential Manager is unavailable or denies writes: confirm connecting with session-only fallback unchecked refuses to save, and connecting with fallback checked reports `Session-only memory` and clears on exit.

### 4. Interactive Windows Narrator & DPI scaling (`NFR-06`, `T14`)
- [ ] Launch `RepoPilot.exe` with populated local checkouts, linked remote repos, and an open **Push Review** modal.
- [ ] Step through Dashboard, Activity, Operations, Settings, and Push Review modal with **Windows Narrator** (`Win+Ctrl+Enter`): verify table row labels, selection state, `Cancel` default focus on Push Review, and accessible names on all inputs/buttons.
- [ ] Verify layout readability and zero clipped controls at **100%**, **150%**, and **200%** Windows scaling at `1280x720`.

### 5. Clean second-VM Windows OpenGL launch (`NFR-04`, packaging)
- [ ] Extract `dist/repopilot-v0.1.0-win64-portable.zip` on a clean Windows 11 x64 VM without Git, Node.js, Python, or VC++ redistributable installed.
- [ ] Launch `RepoPilot.exe` visually, verify OpenGL (`glow`) window renders cleanly, verify offline startup, and verify exit leaves zero background processes.

### 6. `cargo deny check` & full soak (`T14`)
- [ ] Run `cargo deny check` in GitHub Actions (after pushing with explicit authorization) or locally once `cargo-deny` is installed.
- [ ] Run a 10-minute idle RAM/CPU soak (`NFR-04`) and multi-sample `1,000`-file checkout watcher timing (`NFR-05`) on target hardware.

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
