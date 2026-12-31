# Development guide

## Toolchain

Verified with:

| Tool | Version used |
| --- | --- |
| Windows | Windows 11 x64 (build 26100) |
| Node.js | 24.16.0 |
| pnpm | 11.21.0 |
| Rust | 1.100.1 (stable, MSVC) |
| Visual Studio Build Tools | 2022, Desktop development with C++ |
| Windows SDK | 10.0.26100.0 |
| WebView2 Runtime | 158.0.4370.45 |
| Tauri CLI | 2.13.0 |

Node 20+, pnpm 10+, and a current stable Rust MSVC toolchain should work. The WebView2 runtime is
required at runtime; Windows 11 includes it.

## Setup

```powershell
pnpm install
pnpm tauri dev
```

`pnpm dev` alone serves the React shell in a browser for layout work. There is no native backend in
that mode; the UI shows an explicit offline banner rather than fake data.

## Common commands

| Command | Purpose |
| --- | --- |
| `pnpm dev` | Vite dev server on port 1420 |
| `pnpm tauri dev` | Full desktop app with HMR |
| `pnpm typecheck` | Strict TypeScript build check |
| `pnpm test` | Vitest + Testing Library |
| `pnpm build` | Production frontend bundle in `dist/` |
| `pnpm tauri build` | Release binary + MSI + NSIS |
| `cargo test --lib` | Rust unit tests |
| `cargo check --all-targets` | Full Rust type check |
| `cargo clippy --all-targets -- -D warnings` | Rust lints (warnings are errors in CI) |
| `cargo fmt --check` | Formatting check |

## Disk-space strategy

Tauri release builds are large. On a machine with limited space on `C:`, redirect Cargo output to
another drive *before* building:

```powershell
$env:CARGO_TARGET_DIR = 'D:\localdock-target'
pnpm tauri build
```

Installer artifacts then appear under
`D:\localdock-target\release\bundle\{msi,nsis}\`. The frontend `dist/` still lives in the repository.

## Project conventions

- Backend commands are `snake_case`; TypeScript wrappers in `src/lib/ipc.ts` use camelCase. Serde
  serializes models as camelCase.
- Errors cross IPC as `{ code, message, details, recoverable }`; never throw raw strings from a
  command.
- All Rust commands return `ApiResult<T>`.
- Frontend server state belongs in TanStack Query; UI state belongs in Zustand. Do not duplicate
  discovery data in Zustand.
- New UI controls must remain keyboard reachable and use the shared primitives in
  `src/components/ui`.
- No production mock services. Test fixtures live only under `src/test/`, `tests/fixtures/`, or
  `#[cfg(test)]`.

## Adding a discovery signal

1. Add evidence in `discovery/classify.rs` with a stable label and conservative weight.
2. Add a unit test proving both detection and non-detection.
3. If the signal requires I/O, keep it inside the existing bounded probe options rather than
   issuing unbounded requests.
4. Confirm the evidence appears in the service detail dialog (it renders automatically).

## Adding a managed-service capability

1. Extend `ManagedServiceInput`/validation in `services/mod.rs`.
2. Persist any new field in `storage/mod.rs` with a migration.
3. Update the TypeScript types and editor dialog.
4. Ensure secrets are never echoed back through `EnvVarInfo`.

Restart policy, group, and the clipboard transfer format follow this path: a new field is added to
both `ManagedServiceInput` and `ManagedServiceDefinition` with a `#[serde(default)]`, so definitions
written by an older build still load. Never put a secret value into the export bundle; `export()`
emits the key and `has_value` only.

## Automatic restarts

`schedule_restart` in `services/mod.rs` only runs for `RestartPolicy::OnFailure`, only after an
unexpected non-zero exit, and only while `runtime.restart_attempts` is below
`max_restart_attempts` (capped at 10). The delay is 1, 2, 4, 8, 16, then 30 seconds. The budget is
refilled after the service has stayed running for a minute. A manual start, a manual stop, or a
restart clears the counter through the intentional-stop path.

## Health history

The discovery scan appends one sample per service to an in-memory ring buffer (32 points, used by
the card sparkline) and queues a downsampled copy for SQLite. `record_health` only persists a sample
when the service's last write is at least 20 seconds old, so a 6-second scan loop does not flood the
database. `flush_pending_health` writes the whole batch once per scan and prunes rows older than
`HEALTH_RETENTION_HOURS` (48) at most once an hour. History is keyed by fingerprint, not service id,
so it survives a restart of the process that owns the port. `get_health_history` clamps the
requested window and returns at most 3000 points.

## Tray menu

`tray.rs` owns the tray icon and rebuilds its menu from the managed snapshot. Any change to the
managed set goes through `ManagedHost::emit_updated`, which hops to the main thread with
`run_on_main_thread` before calling `tray::refresh` — menu construction is not thread-safe on every
platform. Group actions are addressed by a stable hash of the group name (not by the raw label) so a
group name can never collide with a global action id such as `quit`. Start/stop items are disabled
when the group is fully running or fully stopped.

## Update check

`updates.rs` reads the repository's latest GitHub release and compares tags numerically with the
running `CARGO_PKG_VERSION`. The repository defaults to `CARGO_PKG_REPOSITORY`; a fork build can
override it at compile time with `LOCALDOC_RELEASES_REPO=owner/repo`. A bare `owner/repo` works too.
Anything else (another host, a deeper path, an empty value) disables the check instead of producing
a wrong request. LocalDock never downloads an installer: a newer release only produces a startup
notification (when `check_for_updates` is on) and a link on the Settings → About card.

## Testing philosophy

- Rust unit tests cover parsing, classification, grouping, URL policy, redaction, process guards,
  storage round-trips, health-history retention, release parsing/version comparison, tray group
  summarisation, and the listener enumeration path.
- Frontend tests cover formatting/filtering, dashboard tab limits and reconciliation-free store
  transitions, and destructive confirmation gating.
- Anything requiring a live UI is verified manually; see `docs/VERIFICATION.md` for the exact
  environment and results.

## Logs and state

- SQLite: `%APPDATA%\dev.localdock.app\localdock.sqlite3`
- Logs: `%LOCALAPPDATA%\dev.localdock.app\logs\localdock.log.YYYY-MM-DD`
- Settings reset: close LocalDock and delete the SQLite file (managed definitions are lost; secrets
  remain in Credential Manager until removed through the UI).
- To inspect the Rust logs in dev, set `RUST_LOG=localdock=debug`.

## Debugging child dashboards

Child WebView2 surfaces paint above HTML by design. If a native surface is visible over a modal:

1. Confirm the modal is represented in `useUiStore` (`paletteOpen` or `serviceDetailId`).
2. Check that `DashboardHost`'s visibility effect ran for the active tab.
3. Use `list_dashboard_sessions` from the developer console to see orphaned labels.
4. Reloading the frontend triggers orphan reconciliation on mount.

## Manual discovery fixtures

Optional local fixtures used by the verification run live under `tests/fixtures/`:

```powershell
# FastAPI HTML/API endpoint for classification
python -m uvicorn tests.fixtures.fastapi_app:app --host 127.0.0.1 --port 8123

# Managed-service executable (register node.exe with this script as its argument)
node tests/fixtures/managed_server.cjs
```

Start the packaged or development app, wait one scan, and confirm both endpoints appear with the
expected PIDs and frameworks. The managed fixture prints one stdout line and exposes
`/api/health`, which makes log capture and health checks observable.

## Packaging notes

- MSI is produced by WiX; NSIS is produced by the NSIS bundler. Tauri CLI downloads tooling on
  first use.
- Installers are not code-signed in this repository.
- The application identifier is `dev.localdock.app`. Changing it changes the data directory and
  breaks upgrades.
- Pushing a `v*` tag runs `.github/workflows/release.yml`, which builds both installers on
  `windows-latest`, uploads them as workflow artifacts, and attaches them to the GitHub release.
  The workflow can also be started by hand from the Actions tab.

## Code signing

Unsigned installers trigger a SmartScreen warning on first launch. To sign them, obtain an
Authenticode certificate and pick one of:

1. Import the certificate into the build user's Windows certificate store and set
   `bundle.windows.certificateThumbprint` (plus `digestAlgorithm` and `timestampUrl`) in
   `src-tauri/tauri.conf.json`; or
2. Set `bundle.windows.signCommand` to a command that signs `%1`, for example a `signtool.exe`
   invocation.

For CI, store the base64-encoded `.pfx` and its password as repository secrets (never in the
repository), import it into the runner's certificate store before `pnpm tauri build`, and read the
thumbprint from the imported certificate.

## Integration tests

`services::tests` starts real child processes when `node` is on `PATH` and skips otherwise. They
cover the managed-service lifecycle (`start` → health → log capture → force stop) and the
on-failure restart budget, using `tests/fixtures/managed_server.cjs`. They run as part of
`cargo test --lib`.
