import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "@/lib/ipc";
import { queryKeys } from "@/lib/query-client";

export function useDiscovery() {
  return useQuery({
    queryKey: queryKeys.discovery,
    queryFn: api.discovery,
    refetchInterval: 12_000,
    refetchIntervalInBackground: false,
  });
}

export function useSettings() {
  return useQuery({
    queryKey: queryKeys.settings,
    queryFn: api.settings,
    staleTime: 15_000,
  });
}

export function useProviders() {
  return useQuery({
    queryKey: queryKeys.providers,
    queryFn: api.providers,
    staleTime: 30_000,
    refetchInterval: 60_000,
  });
}

export function useHealthHistory(fingerprint: string | null, hours: number) {
  return useQuery({
    queryKey: queryKeys.healthHistory(fingerprint ?? "", hours),
    queryFn: () => api.healthHistory(fingerprint as string, hours),
    enabled: fingerprint != null,
    refetchInterval: 30_000,
  });
}

export function useManagedServices() {
  return useQuery({
    queryKey: queryKeys.managed,
    queryFn: api.managed,
    refetchInterval: 8_000,
  });
}

export function useProcesses(enabled = true) {
  return useQuery({
    queryKey: queryKeys.processes,
    queryFn: api.processes,
    enabled,
    refetchInterval: enabled ? 5_000 : false,
  });
}

export function useProcessDetails(pid: number | null) {
  return useQuery({
    queryKey: queryKeys.processDetails(pid ?? 0),
    queryFn: () => api.processDetails(pid as number),
    enabled: pid != null,
    refetchInterval: pid != null ? 6_000 : false,
  });
}

export function useDockerContainers(enabled = true) {
  return useQuery({
    queryKey: queryKeys.docker,
    queryFn: api.dockerContainers,
    enabled,
    refetchInterval: enabled ? 12_000 : false,
  });
}

export function useWslDistributions(enabled = true) {
  return useQuery({
    queryKey: queryKeys.wsl,
    queryFn: api.wslDistributions,
    enabled,
    refetchInterval: enabled ? 30_000 : false,
  });
}

export function useAppInfo() {
  return useQuery({
    queryKey: queryKeys.bootstrap,
    queryFn: api.bootstrap,
    staleTime: 60_000,
    select: (state) => state.app,
  });
}

export function useInvalidateRuntime() {
  const client = useQueryClient();
  return () => {
    void client.invalidateQueries({ queryKey: queryKeys.discovery });
    void client.invalidateQueries({ queryKey: queryKeys.processes });
    void client.invalidateQueries({ queryKey: queryKeys.managed });
    void client.invalidateQueries({ queryKey: queryKeys.providers });
  };
}
