# Verification report

Date: 2026-12-04
Host: Windows 11 x64 (interactive desktop session)
Build: LocalDock 0.1.0, release profile

This report records what was actually executed in the development environment. It separates
automated checks from a manual end-to-end run of the packaged desktop binary. Everything listed as
verified below was observed from the running application, its logs, or its IPC responses — not
inferred from source code.

## Environment

| Component | Version |
| --- | --- |
| Windows | Windows 11 x64 |
| Node.js | 24.16.0 |
| pnpm | 11.21.0 |
| Rust / Cargo | 1.100.1 |
| Visual Studio Build Tools | 2022 (MSVC, Windows SDK 10.0.26100.0) |
| WebView2 Runtime | 158.0.4370.45 |
| Python (fixtures only) | 3.13.14, FastAPI 0.162.0, Uvicorn 0.48.0 |
| Docker CLI | 29.8.0, daemon **not** running |
| WSL | 2 distributions registered |

`CARGO_TARGET_DIR=D:\localdock-target` was used because the system drive did not have enough free
space for a release build. The commands are otherwise the standard repository commands.

## Automated checks

| Check | Command | Result |
| --- | --- | --- |
| TypeScript | `pnpm typecheck` | Pass, no diagnostics |
| Frontend tests | `pnpm test` | **17 passed**, 3 files |
| Frontend production build | `pnpm build` | Pass, 1,766 modules |
| Rust tests | `cargo test --lib -j 2` | **57 passed**, 0 failed |
| Rust all targets | `cargo check --all-targets` | Pass, no warnings |
| Release packaging | `pnpm tauri build` | Pass, MSI + NSIS generated |

The only frontend build warning is Vite's advisory that the main chunk is larger than 500 kB
(612.59 kB, 180.86 kB gzip). This is a warning, not a failure; the app is a local desktop bundle and
loads from disk.

## Installer artifacts

Produced by the final `pnpm tauri build`:

| Artifact | Path | Size | SHA-256 |
| --- | --- | --- | --- |
| MSI | `D:\localdock-target\release\bundle\msi\LocalDock_0.1.0_x64_en-US.msi` | 4.32 MiB | `F6062393FBE9BCF507C7A42A11F14AE754CBA07B0902B291CD1312364F33DAD4` |
| NSIS | `D:\localdock-target\release\bundle\nsis\LocalDock_0.1.0_x64-setup.exe` | 3.20 MiB | `3ADAE5B19769682925198ADDB4EB22ED73046BD1EEAFE412452802C8AF4BA198` |

When no custom target directory is configured, the same files appear under
`src-tauri/target/release/bundle/`. The installers were built and their existence/size checked;
they were **not** installed on the host as part of this run. The build is unsigned, so SmartScreen
may warn on first launch.

## Manual end-to-end run

The packaged `D:\localdock-target\release\localdock.exe` was started and inspected through the
WebView2 DevTools protocol and the application log. Fixtures used:

- Vite 6 dev server (the LocalDock frontend itself) bound to `[::1]:1420`.
- `tests/fixtures/fastapi_app.py`, served by Uvicorn on `127.0.0.1:8123`.
- `tests/fixtures/managed_server.cjs`, a Node HTTP server for managed lifecycle tests.

### Discovery

Observed in the running UI and log:

- The Vite server was discovered on `:1420`, attributed to `node.exe` PID **19132**, classified as
  **Vite** with **99%** confidence and **Healthy** health.
- The FastAPI fixture was discovered on `:8123` as **LocalDock Fixture API**, attributed to
  `python3.13.exe` PID **9580**, classified as **FastAPI** with **99%** confidence and **Healthy**
  health.
- One snapshot contained **28 services** across **40 listeners**. Both an IPv6-only listener
  (`[::1]:1420`) and an IPv4 listener (`127.0.0.1:8123`) were handled correctly.
- Non-HTTP listeners appeared as TCP services with the `Inspect` action and were not offered as web
  dashboards. HTTP listeners with a 5xx response were reported as unhealthy web dashboards, which is
  consistent with the classification rules.
- Provider status correctly reported Docker as unavailable because the daemon was not running, while
  the rest of the application remained fully functional.

### Dashboard isolation

- Opening the Vite service created a separate native WebView2 surface whose debug target was
  `http://[::1]:1420/`, while the LocalDock shell remained at `http://tauri.localhost/`.
- The child webview was deliberately omitted from `src-tauri/capabilities/default.json`. From inside
  the dashboard, the Tauri bootstrap object is present (WebView2 initialization behavior), but an
  IPC attempt returned:
  `Command get_settings not allowed by ACL`.
  **No LocalDock command was reachable from the dashboard.**
- Navigating the dashboard to `https://example.com/` was blocked; the child target remained on
  `http://[::1]:1420/`.
- Closing the dashboard tab destroyed the child target; only the main shell target remained.

### Managed lifecycle

A managed service was registered through the same IPC surface the UI uses:

- Executable: `C:\Program Files\nodejs\node.exe`
- Arguments: `tests/fixtures/managed_server.cjs`
- Expected port: `8137`, health URL: `http://127.0.0.1:8137/api/health`
- Shutdown strategy: `window-close`

Observed:

- `start_managed_service` moved the service to **running** with PID **35068**; the health endpoint
  returned `{"status":"ok"}` and the runtime health was **healthy**.
- Captured logs included the launch record, stdout (`managed fixture listening on ...`), readiness,
  and shutdown records.
- Graceful stop logged `Sent WM_CLOSE to 0 top-level window(s).` and did not terminate the
  console-only fixture, as expected for `window-close`.
- Force stop with `confirm: false` was rejected.
- Force stop with `confirm: true` succeeded; the service became **stopped**, the process exited, and
  port 8137 stopped responding.
- No force escalation happened automatically at any point.

### Process safety

- Force-stopping PID 4 (`System`) was rejected with
  `'System' (PID 4) is a protected Windows process and cannot be managed by LocalDock.`
- A stale PID returned a recoverable `not_found` error.
- The confirmation dialog component has a unit test covering the acknowledgement and exact-text
  requirements (`src/components/ui/confirm-dialog.test.tsx`).

### Automatic refresh

The timer loop scanned repeatedly without user input. With a 6 s configured interval and roughly
4.5 s scans, observed scan starts were about 10.5 s apart; the interval is the sleep between scans,
not an end-to-end deadline. Discovery events updated the UI each time.

## Acceptance criteria

| Criterion | Status | Evidence |
| --- | --- | --- |
| Vite service auto-discovered | Pass | Vite on `:1420`, 99% confidence |
| FastAPI service auto-discovered | Pass | FastAPI on `:8123`, 99% confidence |
| Correct PIDs, ports, addresses | Pass | Node PID 19132 / Python PID 9580 observed in UI and log |
| Separate embedded dashboard tabs | Pass | Child WebView2 target at `:1420`, independent of shell |
| Managed start/stop | Pass | Start, health, captured logs, confirmed force stop |
| Explicit confirmation for termination | Pass | ACL/API rejection of uncontrolled force stop; dialog test |
| Automatic status updates | Pass | Repeated timer scans and UI snapshot updates |
| Non-HTTP listeners not shown as web dashboards | Pass | Unknown TCP services rendered with `Inspect`, not `Open` |
| Works without Docker/WSL | Pass for Docker | Daemon unavailable; discovery and UI unaffected |
| MSI and NSIS build | Pass | Both artifacts listed above |
| Automated tests pass | Pass | 57 Rust + 17 frontend |

## Limitations and unverified areas

- **Docker actions were not exercised.** The Docker CLI is installed, but the engine/pipe was not
  available, so container discovery, actions, and container logs are implemented but untested on
  this host.
- **WSL service discovery was not exercised end-to-end.** The provider reported two registered
  distributions and its parsers have unit tests, but no WSL-hosted fixture was created for this run.
- **Installers were not installed.** They were generated successfully, but no install/uninstall
  cycle was performed. The bundle is unsigned.
- **Graceful application-exit shutdown of managed services** (tray → Quit with services running) was
  not automated in this run. The code path is compiled and reviewed, but the observable test used
  explicit managed stop/force stop instead.
- **Windows notifications** were not visually confirmed. Notification code paths are present and
  gated by settings, but Windows Focus Assist/notification policy can suppress them.
- **Standard-user vs. elevated processes.** The host allowed normal process metadata reads. Behavior
  for processes owned by other users or protected by Windows is intentionally limited and was only
  exercised for the protected `System` process.
- **WebView2 child surfaces always paint above HTML.** The UI hides them for modals, the command
  palette, and page changes. This is a composition constraint, not a defect.
