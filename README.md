# RepoPilot

Local-first Windows 11 desktop dashboard for managing many GitHub repositories and local Git checkouts. Built in Rust with `eframe`/`egui`, `git2` (vendored `libgit2`), `octocrab`, `reqwest`, `tokio`, `redb`, `notify`, and `keyring`.

> **Current status:** Milestone M3 (safe single-branch HTTPS publishing, `reqwest` `Policy::none()` redirect preflight, `libgit2` negotiation OID guard, immutable Push Review modal with Cancel default focus, Operations screen with crash reconciliation, and sanitized diagnostics) implemented on `feature/m3-safe-publishing` ([docs/plans/repopilot-v1.md](docs/plans/repopilot-v1.md)). Live GitHub sandbox push and WinHTTP bad-certificate tests remain pending external verification before M4 release candidate sign-off.

## Requirements (for building from source)

- Rust stable (`rustc` 1.99+ verified on `x86_64-pc-windows-gnu`; MSVC CI target configured)
- C compiler for vendored `libgit2` (on Windows GNU, ensure WinLibs GCC `mingw64\bin` precedes LLVM-MinGW in `PATH` because `x86_64-pc-windows-gnu` links `libgcc`/`libgcc_eh`; MSVC Build Tools on Windows MSVC)
- End users of the packaged portable `.zip` do **not** need Git, Node.js, Python, or a database server installed (verified against built-in Windows DLL imports only).

## Workspace layout

- `crates/repopilot-domain`: Pure domain types, identity rules, commit-graph classification, activity transitions, freshness, and push state machine (no I/O).
- `crates/repopilot-strings`: Centralized user-facing text catalog.
- `crates/repopilot-app`: Application services and port traits (`GitPort`, `GitHubPort`, `StorePort`, `KeyringPort`, `ClockPort`).
- `crates/repopilot-adapters`: Real adapters (`git2`, `octocrab`/`reqwest`, `redb`, `keyring`, `notify`, sanitized `tracing`) plus test doubles.
- `crates/repopilot-ui`: `eframe`/`egui`/`egui_extras` presentation layer consuming [DESIGN.md](DESIGN.md) tokens and `repopilot-strings`.
- `crates/repopilot-desktop`: Desktop binary composition root and portable packaging target.

## Common commands

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --locked
```

## Documentation

- Product requirements: [docs/RepoPilot-PRD.md](docs/RepoPilot-PRD.md)
- Visual design tokens: [DESIGN.md](DESIGN.md)
- v1.0 implementation plan: [docs/plans/repopilot-v1.md](docs/plans/repopilot-v1.md)
- CI/CD workflow: [docs/ci-cd.md](docs/ci-cd.md)
- Architecture & ADRs: [docs/architecture.md](docs/architecture.md)
