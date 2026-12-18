# CI/CD

GitHub Actions workflow lives at `.github/workflows/ci.yml` and runs on pull requests and pushes to `main`.

## Checks performed

1. **Formatting:** `cargo fmt --all -- --check`
2. **Linting:** `cargo clippy --workspace --all-targets -- -D warnings`
3. **Tests:** `cargo test --workspace` (unit and deterministic adapter integration tests)
4. **Release build:** `cargo build --release --locked`
5. **Dependency & supply-chain checks:** `cargo deny check` (advisories, bans, licenses, sources) and `actions/dependency-review-action` on pull requests.

## Security conventions

- Least-privilege default token: `permissions: contents: read`.
- Third-party GitHub Actions pinned to full 40-character commit SHAs.
- No secrets committed; future signing or release credentials live in GitHub Secrets.
- Release artifacts are published only when a SemVer version tag (`vMAJOR.MINOR.PATCH`) is pushed. The portable zip bundles `repopilot.exe`, `README.md`, `CHANGELOG.md`, `THIRD_PARTY_LICENSES.txt`, and `LICENSE` (when present).

## Local equivalent

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --locked
```
