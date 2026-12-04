import type { DiscoveredService } from "@/lib/types";

export function makeService(
  overrides: Partial<DiscoveredService> & Pick<DiscoveredService, "id" | "primaryPort">,
): DiscoveredService {
  return {
    id: overrides.id,
    fingerprint: `fp-${overrides.id}`,
    name: `service-${overrides.id}`,
    kind: "dev-server",
    framework: "vite",
    confidence: 0.86,
    evidence: [
      {
        kind: "process-name",
        label: "Process",
        detail: "node.exe",
        weight: 0.6,
      },
    ],
    provider: "windows",
    sourceDetails: {},
    pid: 4242,
    processName: "node.exe",
    processPath: "C:\\Program Files\\nodejs\\node.exe",
    commandLine: "node vite.js --port 5173",
    workingDir: "C:\\dev\\app",
    listeners: [
      {
        address: "127.0.0.1",
        port: overrides.primaryPort,
        family: "ipv4",
        scope: "loopback",
        protocol: "tcp",
      },
    ],
    ports: [overrides.primaryPort],
    primaryPort: overrides.primaryPort,
    url: `http://127.0.0.1:${overrides.primaryPort}/`,
    protocol: "http",
    title: "Vite App",
    httpStatus: 200,
    health: {
      status: "healthy",
      httpStatus: 200,
      latencyMs: 12,
      checkedAt: new Date().toISOString(),
      detail: null,
      url: `http://127.0.0.1:${overrides.primaryPort}/`,
    },
    history: [
      { at: Math.floor(Date.now() / 1000) - 60, status: "unknown", latencyMs: null, cpuPercent: 0 },
      { at: Math.floor(Date.now() / 1000) - 30, status: "healthy", latencyMs: 18, cpuPercent: 1.2 },
      { at: Math.floor(Date.now() / 1000), status: "healthy", latencyMs: 12, cpuPercent: 1.5 },
    ],
    resources: { cpuPercent: 1.5, memoryBytes: 100 * 1024 * 1024 },
    startTime: Math.floor(Date.now() / 1000) - 300,
    access: "full",
    isCritical: false,
    managedServiceId: null,
    favorite: false,
    customLabel: null,
    warnings: [],
    firstSeen: Math.floor(Date.now() / 1000) - 600,
    lastSeen: Math.floor(Date.now() / 1000),
    ...overrides,
  };
}
