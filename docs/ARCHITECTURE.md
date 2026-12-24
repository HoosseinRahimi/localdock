# Architecture

LocalDock is a Tauri 2 application with a Rust backend and a React 19 + TypeScript frontend. The
backend owns all privileged operations; the frontend is a typed consumer of a narrow IPC surface.

## Process and threading model

- Tauri runs a Tokio runtime for async work.
- `DiscoveryEngine::scan` is serialized by an async mutex so concurrent timer/manual scans do not
  overlap. The tray, UI commands, and the periodic loop all feed the same engine.
- The first scan runs ~250 ms after startup; subsequent scans use the configured interval read live
  from settings on every loop iteration.
- Process sampling uses `sysinfo` behind a `Mutex<ProcessSampler>`; it refreshes CPU deltas between
  scans so percentages are meaningful rather than zero.
- Managed services own asynchronous supervisor tasks and a process handle guarded by a mutex.
- The dashboard manager keeps a map of child webviews keyed by validated tab labels.

## Backend modules

### `winapi.rs`

Windows-specific bindings:

- `GetExtendedTcpTable` with `TCP_TABLE_OWNER_PID_LISTENER` for IPv4 and the IPv6 table.
- Listener rows are converted to typed `ListenerEndpoint` values with IPv4/IPv6 family and scope
  (`loopback`, `any-interface`, `interface`).
- PID liveness and process termination use Win32 process APIs.
- No WMI, no `netstat` parsing for native discovery, no port scans.

### `discovery/`

The pipeline is explicit and testable:

1. **Snapshot listeners** (`winapi`).
2. **Sample processes** (`processes::ProcessSampler`).
3. **Group endpoints** (`group.rs`): endpoints are grouped by `(pid, port)`. Address families are
   merged for the same owner, while separate PIDs on one port remain separate holders. Stable
   fingerprints survive PID changes by hashing the executable identity, primary port, and provider.
4. **Probe** (`http_probe.rs`): only endpoints likely to speak HTTP are probed. Requests are
   bounded by timeout, redirect limit, and body-size cap. A semaphore enforces concurrency. TLS
   verification is never disabled. `HEAD` is tried first with a bounded `GET` fallback.
5. **Classify** (`classify.rs`): weighted evidence from process names, command lines, executable
   paths, response headers/body, endpoint signatures, project metadata, and port conventions.
   Produces `ServiceKind`, optional `Framework`, confidence, and human-readable evidence entries.
   Non-HTTP listeners are never marketed as web dashboards.
6. **Enrich** (`mod.rs`): applies persisted metadata (favorites/labels), managed-service links,
   health status, resource usage, warnings, and conflict detection.
7. **Emit**: the snapshot is cached, sent as `discovery://updated`, and served on demand by
   `get_discovery_snapshot`.

Provider services (Docker/WSL) are merged through `ProviderManager`, which keeps availability and
version state. Provider failures are collected as warnings, not fatal errors.

### `processes/`

- `ProcessSampler` wraps `sysinfo` and caches per-PID metadata.
- `ProcessInfo` includes access level (`full`, `limited`, `denied`) so restricted processes are
  represented honestly rather than dropped or fabricated.
- `control.rs` validates stop requests: PID existence, name and start-time matching for PID reuse,
  critical-process protection, access checks, and explicit confirmation for force termination.
- `open_process_location` reveals a file in Explorer through the opener plugin, never executes it.

### `services/`

`ManagedManager` implements user-registered services:

- Definitions are persisted in SQLite; runtime state lives in memory.
- Launch resolves and validates an executable, rejects shells/script hosts, sets environment
  variables (secrets loaded from Credential Manager), sets the working directory, and spawns via
  `std::process::Command` with `CREATE_NO_WINDOW` on Windows.
- Startup dependencies are topologically sorted with cycle detection. A service starts only after
  its dependencies report ready.
- Readiness uses the expected port and optional health URL with a timeout.
- stdout/stderr are read on background tasks, redacted, assigned monotonically increasing sequence
  numbers, and fanned out as `managed://log` events plus an in-memory ring buffer.
- Shutdown strategies: window close (`WM_CLOSE`, falling back to `CTRL_BREAK` for console tools
  launched without a window), stdin EOF, console break, `taskkill` without `/F`, or none. Force stop
  uses a guarded termination path and is never automatic.
- `RestartPolicy::OnFailure` re-launches an unexpectedly exited service with 1s→30s backoff, up to
  `max_restart_attempts`; the budget refills after a minute of healthy running. A manual stop or
  start clears the counter through the intentional-stop flag.
- `group` labels let related services start and stop together from one button.
- `export()`/`import()` move definitions between machines as JSON through a dialog, so WebView2's
  clipboard-read permission is not required. Secret values are never exported; they are re-entered
  per machine, and startup dependencies are remapped to the new ids.
- On explicit application quit, owned managed processes are stopped through the same graceful path
  before exit; a failure is logged rather than escalating to force.

### `dashboards.rs`

- Opens child webviews with `Window::add_child` at logical bounds supplied by the UI.
- Validates labels (`dash-[a-z0-9]`), finite positive bounds, and URLs against the origin policy.
- Hides/shows sessions rather than recreate them, so dashboard state survives tab switches.
- Applies a navigation handler that rejects out-of-policy origins and unsafe schemes.
- Exposes reload, history, navigation, close, list, bounds, and visibility commands.

### `providers/`

- **Windows**: always available; native discovery.
- **Docker**: detects the CLI, lists containers as JSON, parses published TCP ports, and performs
  confirmed start/stop/restart through fixed argument arrays. Compose project/service labels are
  retained as metadata.
- **WSL**: detects distributions, runs fixed read-only listener commands (`ss` with `netstat`
  fallback), decodes UTF-16 output, and maps forwarded ports onto Windows loopback.

UDP endpoints are enumerated with `GetExtendedUdpTable` and attributed to their owning process, but
they are never probed over HTTP: a listener has a transport, and only TCP can carry a request. TCP and
UDP sockets on the same port are separate services and never a port conflict.

Unavailable providers return `available: false` with a reason and never block the rest of the app.

### `storage/`

SQLite (`rusqlite`, bundled) with tables for:

- settings (single row, JSON-encoded where appropriate)
- service metadata keyed by fingerprint (favorite, custom label, first/last seen)
- managed definitions and their environment variable descriptors

Migrations run on startup. Settings are sanitized after load so corrupted or out-of-range values
degrade to safe defaults.

### `security.rs`

Central policy: dashboard URL validation, exact-origin allowlists, private address classification,
environment key validation, and the no-shell executable policy.

### `commands.rs`

The complete IPC surface. Every command is async where it can block, returns `ApiResult<T>`, and
takes typed request structs. Commands never accept free-form shell strings.

## Frontend

### State split

- **TanStack Query** owns server state: discovery snapshot, providers, processes, managed services,
  settings, Docker, WSL, bootstrap info. Native events write directly into the query cache, which
  keeps polling and push updates consistent.
- **Zustand** owns UI state: current page, dashboard tabs and active tab, palette visibility, detail
  dialog, filters, view mode, sidebar geometry, log selection. Only stable preferences and tab
  descriptors persist to `localStorage`.

### Rendering

- `App.tsx` wires the query client, runtime bridge, theme sync, global keyboard shortcuts
  (`Ctrl+K`, `Ctrl+1..8`, `Ctrl+W`), the page router, global service detail dialog, command
  palette, and toaster.
- `DashboardHost` is mounted only while a dashboard tab is active. It reconciles native sessions on
  mount, keeps bounds in sync with a `ResizeObserver`, and hides the native surface whenever a modal
  or the command palette opens.
- Pages are dense, dark-first, and share a compact visual language built on Tailwind tokens and
  shadcn-style primitives.
- Browser preview detects the absence of `__TAURI_INTERNALS__`, shows an explicit offline banner,
  and keeps query calls from pretending to have data. Production UI never mocks listeners.

### Event bridge

`useRuntimeBridge` subscribes to `discovery://updated`, `managed://updated`, `settings://updated`,
and `app://refresh-requested`. Subscriptions are tolerant of a missing native runtime and are
disposed on unmount. Query polling remains the fallback.

## Key design decisions

| Decision | Reason |
| --- | --- |
| Listener table instead of port scan | Fast, complete, no firewall noise, no scanning of unrelated hosts |
| Group by `(pid, port)` before family merge | Correctly deduplicates `127.0.0.1` and `::1` while preserving real conflicts |
| Bounded body reads + bounded concurrency | A hanging or huge dashboard must not stall discovery |
| Child webviews without capabilities | Strongest available isolation from the Tauri command surface |
| Native hiding on modal open | WebView2 children compose above HTML; z-index cannot fix this |
| Explicit force-stop confirmation | Destructive actions should require deliberate intent |
| Secrets in Credential Manager | Avoid plaintext credentials in SQLite, logs, or exports |
| Provider degradation | Docker/WSL are optional; native discovery must never depend on them |
