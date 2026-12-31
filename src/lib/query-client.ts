import { QueryClient } from "@tanstack/react-query";

export const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 3_000,
      gcTime: 5 * 60_000,
      retry: (failureCount, error) => {
        const code =
          error && typeof error === "object" && "code" in error
            ? String((error as { code: unknown }).code)
            : "";
        if (code === "backend_unavailable" || code === "validation_error") return false;
        return failureCount < 2;
      },
      refetchOnWindowFocus: true,
    },
    mutations: {
      retry: false,
    },
  },
});

export const queryKeys = {
  bootstrap: ["bootstrap"] as const,
  discovery: ["discovery"] as const,
  providers: ["providers"] as const,
  processes: ["processes"] as const,
  processDetails: (pid: number) => ["process-details", pid] as const,
  settings: ["settings"] as const,
  healthHistory: (fingerprint: string, hours: number) =>
    ["health-history", fingerprint, hours] as const,
  managed: ["managed"] as const,
  managedLogs: (id: string) => ["managed-logs", id] as const,
  allManagedLogs: ["managed-logs", "all"] as const,
  docker: ["docker-containers"] as const,
  wsl: ["wsl-distributions"] as const,
  dashboardSessions: ["dashboard-sessions"] as const,
};
