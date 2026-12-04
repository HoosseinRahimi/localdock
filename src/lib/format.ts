import type {
  DiscoveredService,
  Framework,
  HealthStatus,
  ServiceKind,
  Settings,
} from "./types";

export const serviceKinds: Record<
  ServiceKind,
  { label: string; short: string; className: string; dot: string }
> = {
  "web-dashboard": {
    label: "Web dashboard",
    short: "Web",
    className: "border-sky-400/25 bg-sky-400/10 text-sky-300",
    dot: "bg-sky-400",
  },
  "http-api": {
    label: "HTTP API",
    short: "API",
    className: "border-violet-400/25 bg-violet-400/10 text-violet-300",
    dot: "bg-violet-400",
  },
  "dev-server": {
    label: "Dev server",
    short: "Dev",
    className: "border-emerald-400/25 bg-emerald-400/10 text-emerald-300",
    dot: "bg-emerald-400",
  },
  database: {
    label: "Database",
    short: "Database",
    className: "border-amber-400/25 bg-amber-400/10 text-amber-300",
    dot: "bg-amber-400",
  },
  infrastructure: {
    label: "Infrastructure",
    short: "Infra",
    className: "border-zinc-400/20 bg-zinc-400/10 text-zinc-300",
    dot: "bg-zinc-400",
  },
  "unknown-tcp": {
    label: "TCP service",
    short: "TCP",
    className: "border-zinc-500/20 bg-zinc-500/10 text-zinc-400",
    dot: "bg-zinc-500",
  },
};

export const frameworkLabels: Record<Framework, string> = {
  react: "React",
  vite: "Vite",
  "next-js": "Next.js",
  angular: "Angular",
  vue: "Vue",
  "fast-api": "FastAPI",
  flask: "Flask",
  django: "Django",
  express: "Express",
  "nest-js": "NestJS",
  "spring-boot": "Spring Boot",
  "asp-net-core": "ASP.NET Core",
  "jupyter-lab": "JupyterLab",
  streamlit: "Streamlit",
  gradio: "Gradio",
  grafana: "Grafana",
  prometheus: "Prometheus",
  ollama: "Ollama",
  "open-web-ui": "Open WebUI",
  "postgre-sql": "PostgreSQL",
  "my-sql": "MySQL",
  redis: "Redis",
  "mongo-db": "MongoDB",
  nginx: "nginx",
  caddy: "Caddy",
  docker: "Docker",
};

const providerLabels: Record<string, string> = {
  windows: "Windows",
  docker: "Docker",
  wsl: "WSL",
};

export const healthMeta: Record<
  HealthStatus,
  { label: string; dot: string; text: string; ring: string }
> = {
  healthy: {
    label: "Healthy",
    dot: "bg-emerald-400",
    text: "text-emerald-300",
    ring: "shadow-[0_0_0_3px_rgba(52,211,153,0.10)]",
  },
  degraded: {
    label: "Degraded",
    dot: "bg-amber-400",
    text: "text-amber-300",
    ring: "shadow-[0_0_0_3px_rgba(251,191,36,0.10)]",
  },
  unhealthy: {
    label: "Unhealthy",
    dot: "bg-rose-400",
    text: "text-rose-300",
    ring: "shadow-[0_0_0_3px_rgba(251,113,133,0.10)]",
  },
  unknown: {
    label: "Unknown",
    dot: "bg-zinc-500",
    text: "text-zinc-400",
    ring: "",
  },
};

export function frameworkLabel(framework: Framework | null): string | null {
  return framework ? frameworkLabels[framework] : null;
}

export function providerLabel(provider: string): string {
  return providerLabels[provider] ?? provider;
}

export function serviceTitle(service: DiscoveredService): string {
  return service.customLabel?.trim() || service.name;
}

export function buildAddress(address: string, port: number): string {
  return address.includes(":") ? `[${address}]:${port}` : `${address}:${port}`;
}

export function primaryAddress(service: DiscoveredService): string {
  const listener =
    service.listeners.find((entry) => entry.address === "127.0.0.1") ?? service.listeners[0];
  return listener ? buildAddress(listener.address, listener.port) : `:${service.primaryPort}`;
}

export function formatPort(port: number): string {
  return `:${port}`;
}

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null || Number.isNaN(bytes)) return "—";
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1024;
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index += 1;
  }
  return `${value >= 100 ? Math.round(value) : value.toFixed(1)} ${units[index]}`;
}

export function formatPercent(value: number | null | undefined): string {
  if (value == null || Number.isNaN(value)) return "—";
  if (value < 0.1 && value > 0) return "<0.1%";
  return `${value.toFixed(1)}%`;
}

export function formatUptime(seconds: number | null | undefined): string {
  if (seconds == null) return "—";
  if (seconds < 60) return `${Math.max(0, Math.round(seconds))}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m ${Math.floor(seconds % 60)}s`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h ${minutes % 60}m`;
  const days = Math.floor(hours / 24);
  return `${days}d ${hours % 24}h`;
}

export function formatRelativeTime(iso: string | null | undefined): string {
  if (!iso) return "—";
  const timestamp = Date.parse(iso);
  if (Number.isNaN(timestamp)) return "—";
  const delta = Math.round((Date.now() - timestamp) / 1000);
  if (delta < 0) return "just now";
  if (delta < 10) return "just now";
  if (delta < 60) return `${delta}s ago`;
  if (delta < 3600) return `${Math.floor(delta / 60)}m ago`;
  if (delta < 86400) return `${Math.floor(delta / 3600)}h ago`;
  return `${Math.floor(delta / 86400)}d ago`;
}

export function formatClock(iso: string | null | undefined): string {
  if (!iso) return "";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return date.toLocaleTimeString(undefined, {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  });
}

export function formatDateTime(iso: string | null | undefined): string {
  if (!iso) return "—";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return date.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

export function copiesText(text: string): Promise<void> {
  if (navigator.clipboard?.writeText) {
    return navigator.clipboard.writeText(text);
  }
  return Promise.reject(new Error("Clipboard access is unavailable"));
}

export function readClipboardText(): Promise<string> {
  if (navigator.clipboard?.readText) {
    return navigator.clipboard.readText();
  }
  return Promise.reject(new Error("Clipboard read access is unavailable"));
}

export interface ServiceFilters {
  query: string;
  kind: "all" | ServiceKind;
  provider: "all" | string;
  favoritesOnly: boolean;
  exposedOnly: boolean;
  showUnknown: boolean;
  sort: "port" | "name" | "cpu" | "memory";
}

export function defaultFilters(showUnknown = true): ServiceFilters {
  return {
    query: "",
    kind: "all",
    provider: "all",
    favoritesOnly: false,
    exposedOnly: false,
    showUnknown,
    sort: "port",
  };
}

export function filterAndSortServices(
  services: DiscoveredService[],
  filters: ServiceFilters,
): DiscoveredService[] {
  const query = filters.query.trim().toLowerCase();
  const filtered = services.filter((service) => {
    if (!filters.showUnknown && service.kind === "unknown-tcp") return false;
    if (filters.favoritesOnly && !service.favorite) return false;
    if (filters.kind !== "all" && service.kind !== filters.kind) return false;
    if (filters.provider !== "all" && service.provider !== filters.provider) return false;
    if (
      filters.exposedOnly &&
      !service.listeners.some(
        (listener) => listener.scope === "any-interface" || listener.scope === "interface",
      )
    ) {
      return false;
    }
    if (query) {
      const haystack = [
        serviceTitle(service),
        service.name,
        service.title ?? "",
        service.processName ?? "",
        service.processPath ?? "",
        service.commandLine ?? "",
        service.framework ? frameworkLabels[service.framework] : "",
        service.provider,
        ...service.ports.map(String),
      ]
        .join(" ")
        .toLowerCase();
      if (!haystack.includes(query)) return false;
    }
    return true;
  });

  return filtered.sort((a, b) => {
    switch (filters.sort) {
      case "name":
        return serviceTitle(a).localeCompare(serviceTitle(b));
      case "cpu":
        return (b.resources?.cpuPercent ?? 0) - (a.resources?.cpuPercent ?? 0);
      case "memory":
        return (b.resources?.memoryBytes ?? 0) - (a.resources?.memoryBytes ?? 0);
      case "port":
      default:
        return a.primaryPort - b.primaryPort;
    }
  });
}

export function privacyNote(settings: Settings): string {
  return settings.trustedOriginPolicy === "allowlist"
    ? "Embedded dashboards may load explicitly trusted origins."
    : "Embedded dashboards are restricted to local and private-network origins.";
}

export function frameworkAccent(framework: Framework | null): string {
  switch (framework) {
    case "vite":
    case "vue":
      return "text-emerald-300";
    case "react":
    case "next-js":
      return "text-cyan-300";
    case "fast-api":
    case "flask":
    case "django":
      return "text-teal-300";
    case "grafana":
      return "text-orange-300";
    case "postgre-sql":
    case "my-sql":
    case "redis":
    case "mongo-db":
      return "text-amber-300";
    default:
      return "text-zinc-300";
  }
}
