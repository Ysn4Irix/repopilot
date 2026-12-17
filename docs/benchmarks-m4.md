# M4 Benchmark Report (`T14`)

Measured on Windows 11 x64 (`12` logical CPU cores, SSD, `rustc 1.99.0` `x86_64-pc-windows-gnu`, release profile) using [bench_t14.rs](../crates/repopilot-adapters/tests/bench_t14.rs).

## Command

```powershell
cargo test -p repopilot-adapters --release --locked --test bench_t14 -- --ignored --nocapture
```

## Measured Results

| Requirement | Metric | Measured | PRD Target | Status |
| --- | --- | ---: | ---: | --- |
| Fixture seed | 500 repos + 100 checkouts + 20,000 events + 1 pending op written to `redb` | `104.75 ms` (`8,916,992` B) | Reference | Recorded |
| `NFR-01` | Cold `redb` reopen & load of all 500 repos, 100 checkouts, 20,000 events, and unresolved ops (5 runs) | `p50 39.66 ms` / `p95 43.00 ms` | `<= 2,000 ms` p95 | PASS (headless storage load) |
| `NFR-02` | Combinable filter + sort across 100 checkouts (`35` runs) | `p50 0.009 ms` / `p95 0.066 ms` | `<= 150 ms` p95 | PASS (headless domain query) |
| `NFR-04` | Desktop idle working set RAM (M4 live release probe) | `77.19 MB` (t=0 s & t=6 s) | `< 250 MB` | PASS |
| `NFR-04` | Desktop idle CPU (6 s, 12 cores, M4 live release probe) | `0%` | `< 2%` | PASS |
| `NFR-05` | Real file edit -> `notify` 750 ms debounce -> `git2` `inspect_checkout_path` | `765.50 ms` | `<= 3,000 ms` p95 | PASS (single repo sample) |
| `NFR-07` | `InFlightPersisted` operation recovered intact across `redb` reopen with 20,000 events | `True` | Zero lost pending op | PASS |

## Scope Disclosures

- The `T14` storage/query fixture uses `100` `CheckoutRecord` entries in `redb` and one real temporary Git checkout for `NFR-05`, rather than `100` physical checkouts of `1,000` tracked files each on disk.
- `NFR-01` measures `redb` cold load time without `eframe` window creation; `NFR-02` measures domain filtering and sorting without `egui` layout/paint frame time; `NFR-04` covers a 6 s idle window rather than a 10-minute soak.
- Manual/external checks not covered by this automated run: live `api.github.com` 235-repo/org PAT onboarding, live disposable GitHub sandbox push, live WinHTTP invalid-certificate test, live locked Windows Credential Manager vault test, interactive Windows Narrator speech pass, 100%/150%/200% DPI visual inspection, real NTFS junction-cycle fixture, `NFR-05` multi-sample 1,000-file p95 timing, and clean second-VM OpenGL launch.
