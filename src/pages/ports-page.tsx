import { useMemo, useState } from "react";
import {
  AlertTriangle,
  Cable,
  CheckCircle2,
  Globe2,
  Lock,
  Power,
  Search,
  ShieldAlert,
  X,
} from "lucide-react";
import { PageHeader } from "@/components/layout/page-header";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input, Select } from "@/components/ui/input";
import { EmptyState, Skeleton } from "@/components/ui/misc";
import { ServiceKindIcon } from "@/components/services/service-visuals";
import {
  StopProcessDialog,
  processTargetFromService,
  type StopTarget,
} from "@/components/processes/stop-process-dialog";
import {
  buildAddress,
  frameworkLabel,
  providerLabel,
  serviceKinds,
  serviceTitle,
} from "@/lib/format";
import { useDiscovery } from "@/hooks/use-data";
import { useUiStore } from "@/stores/ui-store";
import { toast } from "@/stores/toast-store";
import { cn } from "@/lib/utils";
import type { BindScope, DiscoveredService } from "@/lib/types";

type ScopeFilter = "all" | "loopback" | "exposed";

export function PortsPage() {
  const { data: discovery, isLoading } = useDiscovery();
  const setServiceDetail = useUiStore((state) => state.setServiceDetail);
  const [query, setQuery] = useState("");
  const [scope, setScope] = useState<ScopeFilter>("all");
  const [stopTarget, setStopTarget] = useState<StopTarget | null>(null);
  const [stopOpen, setStopOpen] = useState(false);

  const requestKill = (service: DiscoveredService) => {
    const target = processTargetFromService(service);
    if (!target) {
      toast({
        title: "Owning process not available",
        description: "LocalDock cannot attribute this endpoint to a process it may stop.",
        tone: "warning",
      });
      return;
    }
    setStopTarget(target);
    setStopOpen(true);
  };

  const services = discovery?.services ?? [];
  const conflicts = discovery?.conflicts ?? [];

  const listeners = useMemo(() => {
    return services.flatMap((service) =>
      service.listeners.map((listener) => ({
        key: `${service.id}:${listener.address}:${listener.port}:${listener.family}:${listener.protocol}`,
        service,
        listener,
      })),
    );
  }, [services]);

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return listeners
      .filter(({ service, listener }) => {
        if (scope === "loopback" && listener.scope !== "loopback") return false;
        if (scope === "exposed" && listener.scope === "loopback") return false;
        if (!needle) return true;
        return [
          String(listener.port),
          listener.address,
          listener.protocol,
          serviceTitle(service),
          service.processName ?? "",
          service.framework ? frameworkLabel(service.framework) ?? "" : "",
        ]
          .join(" ")
          .toLowerCase()
          .includes(needle);
      })
      .sort((a, b) => a.listener.port - b.listener.port || a.listener.protocol.localeCompare(b.listener.protocol));
  }, [listeners, query, scope]);

  const exposedCount = listeners.filter((entry) => entry.listener.scope !== "loopback").length;

  const scopeVariant = (value: BindScope) =>
    value === "loopback" ? "outline" : value === "any-interface" ? "warning" : "info";

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        title="Ports"
        description={`${listeners.length} socket bindings · ${exposedCount} reachable off loopback`}
        actions={
          <>
            <Badge variant={conflicts.length ? "warning" : "success"} className="h-6 gap-1">
              {conflicts.length ? (
                <AlertTriangle className="h-2.5 w-2.5" />
              ) : (
                <CheckCircle2 className="h-2.5 w-2.5" />
              )}
              {conflicts.length ? `${conflicts.length} conflicts` : "no conflicts"}
            </Badge>
            <Badge variant="outline" className="h-6 gap-1">
              <Cable className="h-2.5 w-2.5" /> GetExtendedTcpTable + UdpTable
            </Badge>
          </>
        }
      />

      <div className="min-h-0 flex-1 overflow-y-auto scrollbar-thin">
        <div className="space-y-4 p-5">
          {conflicts.length ? (
            <section className="space-y-2">
              <h3 className="flex items-center gap-1.5 text-[12px] font-semibold text-amber-200">
                <AlertTriangle className="h-3.5 w-3.5" /> Port conflicts
              </h3>
              <div className="grid gap-2 md:grid-cols-2">
                {conflicts.map((conflict) => (
                  <div
                    key={conflict.id}
                    className="rounded-lg border border-amber-400/20 bg-amber-400/[0.04] p-3"
                  >
                    <div className="flex items-center justify-between">
                      <span className="mono text-[13px] font-medium text-amber-200">
                        :{conflict.port}
                      </span>
                      <Badge variant="warning" className="text-[9px]">
                        {conflict.severity}
                      </Badge>
                    </div>
                    <p className="mt-1 text-[10.5px] leading-relaxed text-amber-100/70">
                      {conflict.message}
                    </p>
                    <div className="mt-2 space-y-1">
                      {conflict.holders.map((holder) => (
                        <div
                          key={`${holder.pid}-${holder.provider}`}
                          className="flex items-center justify-between rounded border border-border/50 bg-background/30 px-2 py-1 text-[10px]"
                        >
                          <span className="truncate">
                            {holder.processName ?? "unknown process"}{" "}
                            <span className="text-muted-foreground">PID {holder.pid ?? "—"}</span>
                          </span>
                          <span className="text-[9px] text-muted-foreground">
                            {providerLabel(holder.provider)}
                          </span>
                        </div>
                      ))}
                    </div>
                  </div>
                ))}
              </div>
            </section>
          ) : (
            <div className="flex items-center gap-2 rounded-lg border border-emerald-400/15 bg-emerald-400/[0.04] px-3 py-2 text-[10.5px] text-emerald-200/80">
              <CheckCircle2 className="h-3.5 w-3.5" />
              No two process groups own the same TCP port. Bind conflicts would appear here.
            </div>
          )}

          {exposedCount ? (
            <div className="flex items-start gap-2 rounded-lg border border-amber-400/20 bg-amber-400/[0.04] p-2.5 text-[10.5px] leading-relaxed text-amber-100/70">
              <ShieldAlert className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-300" />
              {exposedCount} listener{exposedCount === 1 ? " is" : "s are"} bound beyond loopback.
              Windows Firewall may expose these services to your local network. LocalDock never
              changes firewall rules.
            </div>
          ) : null}

          <div className="flex flex-wrap items-center gap-2">
            <div className="relative min-w-[220px] max-w-sm flex-1">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground/60" />
              <Input
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="Filter by port, address, or process…"
                className="pl-8 pr-8"
              />
              {query ? (
                <button
                  type="button"
                  aria-label="Clear"
                  onClick={() => setQuery("")}
                  className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-muted-foreground hover:text-foreground"
                >
                  <X className="h-3 w-3" />
                </button>
              ) : null}
            </div>
            <Select
              value={scope}
              onChange={(event) => setScope(event.target.value as ScopeFilter)}
              className="w-[180px]"
              aria-label="Filter bind scope"
            >
              <option value="all">All bindings</option>
              <option value="loopback">Loopback only</option>
              <option value="exposed">Reachable on network</option>
            </Select>
            <div className="ml-auto flex gap-1.5 text-[10px] text-muted-foreground">
              <Badge variant="outline" className="gap-1">
                <Lock className="h-2.5 w-2.5" /> loopback
              </Badge>
              <Badge variant="warning" className="gap-1">
                <Globe2 className="h-2.5 w-2.5" /> exposed
              </Badge>
            </div>
          </div>

          {isLoading ? (
            <Skeleton className="h-[320px] rounded-xl" />
          ) : filtered.length === 0 ? (
            <EmptyState
              icon={<Cable />}
              title="No matching socket bindings"
              description="Change the filter or refresh discovery after starting a service."
            />
          ) : (
            <div className="overflow-hidden rounded-xl border border-border/80 bg-card/60">
              <table className="w-full text-left">
                <thead>
                  <tr className="border-b border-border/70 text-[9px] uppercase tracking-[0.12em] text-muted-foreground/70">
                    <th className="px-3 py-2 font-medium">Port</th>
                    <th className="px-3 py-2 font-medium">Bind address</th>
                    <th className="px-3 py-2 font-medium">Family</th>
                    <th className="px-3 py-2 font-medium">Scope</th>
                    <th className="px-3 py-2 font-medium">Service</th>
                    <th className="px-3 py-2 font-medium">Process</th>
                    <th className="px-3 py-2 font-medium">Provider</th>
                    <th className="w-10 px-3 py-2 font-medium" />
                  </tr>
                </thead>
                <tbody>
                  {filtered.map(({ key, service, listener }) => {
                    const kind = serviceKinds[service.kind];
                    return (
                      <tr
                        key={key}
                        className="group cursor-pointer border-b border-border/40 last:border-b-0 hover:bg-accent/35"
                        onClick={() => setServiceDetail(service.id)}
                      >
                        <td className="px-3 py-2">
                          <span className="mono text-[12px] font-medium text-foreground/90">
                            {listener.port}
                          </span>
                          <span className="ml-1 text-[8.5px] uppercase text-muted-foreground/70">
                            {listener.protocol}
                          </span>
                        </td>
                        <td className="mono px-3 py-2 text-[10.5px] text-muted-foreground">
                          {buildAddress(listener.address, listener.port)}
                        </td>
                        <td className="px-3 py-2 text-[10px] uppercase text-muted-foreground">
                          {listener.family.replace("ipv", "IPv")}
                        </td>
                        <td className="px-3 py-2">
                          <Badge
                            variant={scopeVariant(listener.scope)}
                            className="gap-1 px-1.5 py-0 text-[9px]"
                          >
                            {listener.scope === "loopback" ? (
                              <Lock className="h-2 w-2" />
                            ) : (
                              <Globe2 className="h-2 w-2" />
                            )}
                            {listener.scope === "loopback"
                              ? "loopback"
                              : listener.scope === "any-interface"
                                ? "all interfaces"
                                : "interface"}
                          </Badge>
                        </td>
                        <td className="max-w-[260px] px-3 py-2">
                          <div className="flex items-center gap-1.5">
                            <span
                              className={cn(
                                "flex h-5 w-5 shrink-0 items-center justify-center rounded border",
                                kind.className,
                              )}
                            >
                              <ServiceKindIcon kind={service.kind} className="h-2.5 w-2.5" />
                            </span>
                            <span className="truncate text-[11px] font-medium">
                              {serviceTitle(service)}
                            </span>
                            {service.url ? (
                              <Globe2 className="h-2.5 w-2.5 shrink-0 text-sky-400/70" />
                            ) : null}
                          </div>
                        </td>
                        <td className="max-w-[160px] px-3 py-2">
                          <div className="mono truncate text-[10px] text-foreground/75">
                            {service.processName ?? "unknown"}
                          </div>
                          <div className="mono text-[9px] text-muted-foreground">
                            PID {service.pid ?? "—"}
                          </div>
                        </td>
                        <td className="px-3 py-2 text-[10px] text-muted-foreground">
                          {providerLabel(service.provider)}
                        </td>
                        <td className="px-3 py-2">
                          <Button
                            variant="ghost"
                            size="icon-sm"
                            aria-label={`Stop the process listening on port ${listener.port}`}
                            title="Free this port by stopping its owning process"
                            disabled={!service.pid || service.isCritical}
                            onClick={(event) => {
                              event.stopPropagation();
                              requestKill(service);
                            }}
                          >
                            <Power className="h-3 w-3" />
                          </Button>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}

          <p className="text-[9.5px] leading-relaxed text-muted-foreground">
            Listener data comes from the Windows IP Helper API (TCP and UDP) and is refreshed every{" "}
            {discovery ? `${Math.round(discovery.scanDurationMs)}ms scan` : "few seconds"}. A
            listener that is not shown here cannot be reached by LocalDock.
          </p>
        </div>
      </div>

      <StopProcessDialog
        target={stopTarget}
        mode="force"
        open={stopOpen}
        onOpenChange={setStopOpen}
      />
    </div>
  );
}
