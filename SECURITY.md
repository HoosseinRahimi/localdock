# LocalDock security model

LocalDock is a local developer tool that can observe processes and start user-registered
executables. It is designed around least privilege: it does not elevate, does not execute arbitrary
shell commands, and does not weaken TLS.

## Threat model

### In scope

1. **A malicious or compromised local web dashboard** served from localhost or the LAN, rendered in
   an embedded tab.
2. **Untrusted IPC input** from a compromised renderer of the LocalDock shell.
3. **Log/output injection** — service output attempting to leak secrets or spoof log metadata.
4. **Accidental destructive action** — terminating the wrong process or a critical Windows process.
5. **Credential exposure** through settings export, UI rendering, logs, or crash reports.
6. **Origin-policy bypass** — navigating a dashboard tab to a non-local origin.

### Out of scope

- An attacker with administrator rights or code execution as the current user.
- Kernel-level malware, debugger attachment, or physical access.
- Vulnerabilities in WebView2, Docker Desktop, WSL, or Windows itself.
- Network attacks against the user's development servers; LocalDock does not proxy traffic.

## Boundaries

### Capability separation

The shell window (`label: "main"`) is the only webview granted Tauri capabilities. Embedded
dashboards are created as child webviews with generated labels such as `dash-ab12cd3` and are
intentionally **absent** from `src-tauri/capabilities/default.json`. Tauri's capability matching is
label-based, so those webviews cannot invoke LocalDock commands even if the page is hostile.

The shell capability set is minimal:

- `core:default`
- window state, minimize, maximize, close, start-dragging, fullscreen toggles
- `window-state:default`

No filesystem, shell, process, HTTP, or opener plugin permissions are granted to the webview. All
sensitive work goes through typed commands.

### URL and navigation policy

`security::validate_dashboard_url` and the dashboard navigation handler enforce:

- only `http` and `https` schemes;
- loopback (`localhost`, `127.0.0.0/8`, `::1`) and RFC1918/link-local private addresses by default;
- exact-origin allowlisting when the policy is `allowlist` (scheme + host + port must match);
- rejection of credentials embedded in URLs;
- rejection of `javascript:`, `data:`, `file:`, `tauri:`, and other non-HTTP schemes.

Redirects outside the policy are blocked by the navigation handler. TLS certificate errors are
reported, never suppressed.

### Command execution

LocalDock never invokes a shell to run a managed service. `services::validate_no_shell` rejects
`cmd`, `powershell`, `pwsh`, `wscript`, `cscript`, `mshta`, `bash`, `sh`, `wsl`, and script-host
variants (including `.exe` suffixes and case variations). Executables are resolved to canonical
absolute paths where possible. Arguments are passed as an argv array, not concatenated into a
command line.

Console applications are launched with `CREATE_NO_WINDOW`; no console window flashes and no shell
startup scripts run.

### Process termination

- Discovered services are never terminated automatically.
- Critical Windows processes (System, csrss, wininit, services, lsass, smss, winlogon, etc.) are
  protected in both UI and backend.
- Graceful stop is attempted first. Force stop requires `force: true` **and** `confirm: true`; the
  UI additionally requires an acknowledgement and the exact process name.
- PID reuse is mitigated by comparing process name and start time before termination.
- Access level `denied` processes cannot be targeted.
- Freeing a port from the Ports page is the same explicit stop flow: it requires the same
  acknowledgement, refuses critical and denied processes, and is never automatic.
- Automatic restarts apply only to `RestartPolicy::OnFailure` with a bounded attempt budget, and
  never to a service the user stopped or a critical process.

### Secrets

- Secret environment variables are written to Windows Credential Manager under a per-service key
  namespace using `keyring` (`windows-native` backend).
- Values are never returned by IPC. The UI receives only `{ key, isSecret, hasValue }`.
- Captured logs are redacted against known secret values and common credential patterns
  (`--password`, `Authorization: Bearer`, API-key-like tokens, URL userinfo).
- Secrets are deleted when a variable is marked non-secret, removed, or its service is deleted.
- Exporting managed definitions never includes a secret value: only the key name and a
  `hasValue` marker travel, so a bundle copied to another machine cannot leak a credential.

### IPC validation

Every command validates:

- identifier formats and lengths;
- port ranges and numeric bounds;
- paths (must be absolute/canonical where required);
- URLs against the origin policy;
- environment key syntax and counts;
- dashboard label format and finite, positive bounds.

Failures return a structured `ApiError` (`code`, `message`, `details`, `recoverable`) instead of
panicking. The frontend surfaces these messages; the backend logs them.

### Dashboard composition

Child WebView2 surfaces always render above HTML. LocalDock hides the active child when the command
palette or a modal opens, on page navigation, and on window teardown. Orphan sessions left by a
frontend reload are reconciled against the persisted tab list and closed. This prevents a stale
native surface from obscuring confirmation dialogs.

## Data at rest

- SQLite database: `%APPDATA%\dev.localdock.app\localdock.sqlite3`
- Logs: Tauri app log directory, daily rolling `localdock.log`, tracing format
- Secrets: Windows Credential Manager (not in SQLite or logs)

No analytics, update checks, remote logging, or crash upload exists. There is no network egress
except the HTTP probes to discovered local/private endpoints and explicit "open in browser"
actions.

## Reporting a vulnerability

Open a private security advisory or contact the maintainers rather than filing a public issue.
Include reproduction steps, affected version, and whether elevation or another user context is
required. Do not include real credentials from your machine.
