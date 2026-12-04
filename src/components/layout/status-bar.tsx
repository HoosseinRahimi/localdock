import { AlertTriangle, CircleDot, Cpu, HardDrive, ShieldCheck } from "lucide-react";
import { useDiscovery, useManagedServices, useProviders } from "@/hooks/use-data";
import { formatBytes, formatPercent } from "@/lib/format";
import { cn } from "@/lib/utils";

export function StatusBar() {
  const { data: discovery } = useDiscovery();
  const { data: managed } = useManagedServices();
  const { data: providers } = useProviders();
  const stats = discovery?.stats;
  const running = managed?.filter((service) => service.runtime.state === "running").length ?? 0;
  const unavailable = providers?.filter((provider) => !provider.available) ?? [];

  return (
    <footer className="relative z-20 flex h-6 shrink-0 items-center gap-3 border-t border-border/60 bg-card/40 px-3 text-[9.5px] text-muted-foreground">
      <span className="flex items-center gap-1.5">
        <CircleDot className="h-2.5 w-2.5 text-emerald-400" />
        <span className="font-mono">{discovery?.stats.listenerCount ?? 0}</span> listeners
      </span>
      <span className="text-border">/</span>
      <span className="font-mono">{discovery?.stats.totalServices ?? 0}</span> services
      <span className="text-border">/</span>
      <span>
        <span className="font-mono">{running}</span> managed running
      </span>
      {discovery?.conflicts.length ? (
        <span className="flex items-center gap-1 text-amber-300">
          <AlertTriangle className="h-2.5 w-2.5" />
          {discovery.conflicts.length} port conflict
          {discovery.conflicts.length === 1 ? "" : "s"}
        </span>
      ) : null}

      <span className="ml-auto hidden items-center gap-3 lg:flex">
        <span className="flex items-center gap-1">
          <Cpu className="h-2.5 w-2.5" />
          <span className="font-mono">{formatPercent(stats?.servicesCpuPercent)}</span> svc cpu
        </span>
        <span className="flex items-center gap-1">
          <HardDrive className="h-2.5 w-2.5" />
          <span className="font-mono">{formatBytes(stats?.servicesMemoryBytes)}</span> svc ram
        </span>
        <span className="flex items-center gap-1">
          <ShieldCheck className="h-2.5 w-2.5 text-emerald-400/70" />
          scan <span className="font-mono">{discovery?.scanDurationMs ?? 0}ms</span>
        </span>
        {unavailable.length ? (
          <span className="text-muted-foreground/60">
            {unavailable.map((provider) => provider.name).join(", ")} unavailable
          </span>
        ) : (
          <span className="flex items-center gap-1">
            {providers?.map((provider) => (
              <span
                key={provider.id}
                title={`${provider.name}: ${provider.available ? "available" : "unavailable"}`}
                className={cn(
                  "h-1 w-1 rounded-full",
                  provider.available ? "bg-emerald-400/80" : "bg-zinc-600",
                )}
              />
            ))}
          </span>
        )}
      </span>
    </footer>
  );
}
