# LocalDock

LocalDock is a native Windows control center for the services running on your own machine. It
enumerates TCP listeners, resolves the owning process, probes HTTP endpoints, classifies what it
finds, and gives every local dashboard a proper tab — without a terminal spreadsheet.

Built with Tauri 2, Rust, React 19, TypeScript, and WebView2. Local-only by design: no telemetry, no
cloud sync, no shell execution, no elevation requests.

## What it does

- **Live listener discovery** using the Windows IP Helper API (`GetExtendedTcpTable` and
  `GetExtendedUdpTable`). No port scanning, no 65,535-port sweeps.
- **Process attribution** from the same native snapshot: PID, executable path, command line, parent,
  working directory, CPU, memory, and uptime where Windows permits access.
- **IPv4/IPv6 de-duplication** — `127.0.0.1:5173` and `[::1]:5173` owned by one process become one
  service instead of two.
- **Bounded HTTP/HTTPS probing** with strict timeouts, TLS validation always enabled, and body-size
  caps. Probes never disable certificate checks and never submit credentials.
- **Framework and service classification** with confidence scores and inspectable evidence.
- **Isolated dashboard tabs** hosted in child WebView2 surfaces that receive **no Tauri
  capabilities**. Remote dashboards cannot call LocalDock commands.
- **Safe process control** with explicit confirmation. Critical Windows processes are protected;
  force termination requires acknowledgement and the exact process name. An optional tree mode
  terminates the children a process spawned, and is refused outright if any descendant is protected
  or cannot be inspected.
- **Managed services** — register executables (with arguments, environment, working directory,
  health URL, startup dependencies, group, and restart policy) and start/stop/restart them with
  captured logs. Unexpected exits restart with exponential backoff up to a per-service budget.
- **Groups and transfer** — label registrations with a group to start/stop them together from the
  managed page, the command palette, or the tray icon, and move definitions between machines as
  JSON in a dialog (secret values never leave the machine).
- **Health history** — every service keeps a small in-memory ring buffer of probe latency and CPU,
  drawn as a sparkline in the service card, plus a downsampled copy in SQLite so the detail dialog
  can chart 1, 6, or 24 hours across application restarts (retained for 48 hours).
- **Secrets in Windows Credential Manager** via `keyring`; values are never returned to the UI or
  logs, and log output is redacted.
- **Optional providers** for Docker Desktop and WSL2. Both degrade gracefully and never block
  native discovery. TCP and UDP bindings are enumerated; only TCP endpoints are probed over HTTP.
- **Desktop integration**: tray icon with per-group start/stop actions, close-to-tray, native
  notifications, single-instance enforcement, window-state persistence.
- **State-change notifications** when a service turns unhealthy or starts listening beyond loopback.
- **Update check** against the project's GitHub releases: startup notification plus an on-demand
  check in Settings. Nothing is downloaded or installed by LocalDock itself.
- **Persistent local state** in SQLite, including settings, managed definitions, favorites,
  custom labels, and health history.

## Requirements

| Component | Requirement |
| --- | --- |
| OS | Windows 10 1809+ or Windows 11, x64 |
| WebView2 | Evergreen runtime (included with Windows 11; installer bootstraps it on Windows 10) |
| Node.js (build) | 20+ (development used 24.x) |
| pnpm (build) | 10+ (development used 11.x) |
| Rust (build) | Stable toolchain with the MSVC target |
| Docker | Optional — Docker Desktop with the `docker` CLI on `PATH` |
| WSL | Optional — Windows Subsystem for Linux with `wsl.exe` |

## Install

Download the [Windows x64 installers](https://github.com/HoosseinRahimi/localdock/releases/latest). Choose the setup EXE for a per-user installation or the MSI for Windows Installer.

To build from source:

```powershell
pnpm install
pnpm tauri build
```

Artifacts:

- `src-tauri/target/release/bundle/msi/LocalDock_0.2.0_x64_en-US.msi`
- `src-tauri/target/release/bundle/nsis/LocalDock_0.2.0_x64-setup.exe`

When `CARGO_TARGET_DIR` is set, substitute that directory for `src-tauri/target`. The MSI installs
for the current user by default; the NSIS installer is per-user as configured.

Pushing a `v*` tag builds both installers in CI and attaches them to a draft GitHub release for validation
(`.github/workflows/release.yml`). Signing is described in the development guide.

## Development

```powershell
pnpm install
pnpm tauri dev
```

The Vite dev server runs on port 1420. The first Rust compile can take several minutes.

### Verification

```powershell
pnpm typecheck          # TypeScript, strict + noUnusedLocals
pnpm test               # Vitest + Testing Library (jsdom)
cargo test --lib        # Rust unit tests
pnpm build              # production frontend bundle
pnpm tauri build        # MSI + NSIS installers
```

The same checks run in CI on `windows-latest` for every push to `main` and every pull request
(`.github/workflows/ci.yml`).

For low-disk machines, direct Cargo output elsewhere:

```powershell
$env:CARGO_TARGET_DIR = 'D:\localdock-target'
```

## How discovery works

1. `winapi::enumerate_listeners` reads the extended TCP and UDP tables for bound endpoints only.
2. The process sampler maps PIDs to process metadata once per scan.
3. `discovery::group` collapses address families per `(pid, port, transport)`, computes stable
   fingerprints, and reports genuine port conflicts.
4. `http_probe` performs a small bounded request, over TCP only, with a per-scan concurrency limit.
5. `classify` combines process, command-line, path, HTTP, and port evidence into a service kind,
   framework, and confidence score.
6. The snapshot is cached, emitted to the UI, and persisted metadata (favorites/labels) is applied.
7. Health samples are downsampled (one every 20 seconds per service) and written to SQLite in one
   batch per scan; entries older than 48 hours are pruned hourly.

The pipeline is event-driven between scans and falls back to polling in the frontend, so a dropped
native event cannot leave the UI permanently stale.

## Security model

- The trusted shell is the only webview with Tauri capabilities (`capabilities/default.json`).
- Dashboard child webviews are deliberately omitted from the capability list.
- Dashboard navigation is limited to loopback/private-network origins, or an explicit allowlist
  with exact-origin matching.
- IPC inputs are validated and typed; errors are serialized rather than panicking.
- Managed services cannot be `cmd.exe`, PowerShell, WScript, MSHTA, shells, or script hosts.
- Managed processes are launched directly (no shell), with `CREATE_NO_WINDOW` for console tools.
- Process termination is always explicit; no automatic termination of discovered processes.
- Secret values live in Windows Credential Manager and are redacted from captured logs.

See [SECURITY.md](SECURITY.md) for the full threat model.

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Security model](SECURITY.md)
- [Development guide](docs/DEVELOPMENT.md)
- [Verification report](docs/VERIFICATION.md)

## Known limitations

- **Windows-only.** The native listener provider uses the IP Helper API; other platforms are not
  supported.
- **Process metadata is permission-dependent.** Processes owned by other users or protected by the
  OS expose less metadata. LocalDock does not request elevation.
- **WSL2 discovery is best-effort.** It runs fixed, read-only commands inside distributions and
  relies on Windows localhost forwarding. Distros without `ss` or `netstat` contribute nothing.
- **Docker discovery requires the CLI and a running daemon.** Only published TCP ports are
  represented.
- **HTTP classification is heuristic.** Confidence and evidence are shown so a wrong guess is
  visible rather than hidden. Non-HTTP listeners, including every UDP endpoint, are never
  presented as web dashboards.
- **Graceful shutdown does not always work.** Console applications launched without a window may
  need explicit Force Stop; LocalDock never escalates to force automatically.
- **Embedded dashboards inherit WebView2 behavior.** Sites that refuse framing, require
  cross-origin isolation, or depend on browser extensions may only work in an external browser.
  LocalDock offers an "open externally" action for those cases.
- **Not code-signed.** Windows SmartScreen may warn on first launch of locally built installers.
- Child webviews always paint above HTML. LocalDock hides them while modals or the command palette
  are open; this is an architectural constraint of WebView2 composition, not a visual bug.

## Project layout

```text
src/                     React shell, pages, components, stores, IPC bindings
src-tauri/src/
  commands.rs            Typed IPC surface
  discovery/             Listener pipeline, probing, classification, grouping
  processes/             Process sampler and guarded termination
  services/              Managed services, log capture, dependencies, secrets
  dashboards.rs          Child WebView2 session manager and URL policy
  providers/             Docker and WSL2 providers
  storage/               SQLite persistence, including health history
  security.rs            URL policy, validation, capability boundaries
  tray.rs                Tray icon, global actions and per-group start/stop
  updates.rs             Update check against the GitHub releases feed
  winapi.rs              Windows IP Helper API bindings
docs/                    Architecture, development, and verification notes
```

## License

MIT. See [LICENSE](LICENSE).
