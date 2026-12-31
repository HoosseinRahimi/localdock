import { useState } from "react";
import {
  AlertTriangle,
  Copy,
  ExternalLink,
  Gauge,
  Globe2,
  Info,
  LockKeyhole,
  Network,
  Play,
  ShieldAlert,
  Star,
  Terminal,
  X,
} from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import {
  ConfidenceBar,
  HistoryTimeline,
  ServiceKindIcon,
  Sparkline,
} from "@/components/services/service-visuals";
import {
  StopProcessDialog,
  processTargetFromService,
  type StopTarget,
} from "@/components/processes/stop-process-dialog";
import {
  buildAddress,
  formatBytes,
  formatClock,
  formatPercent,
  formatRelativeTime,
  formatUptime,
  frameworkLabel,
  healthMeta,
  providerLabel,
  serviceKinds,
  serviceTitle,
} from "@/lib/format";
import { cn } from "@/lib/utils";
import {
  openExternalUrl,
  useCopyText,
  useOpenDashboard,
  useToggleFavorite,
} from "@/hooks/use-service-actions";
import { useHealthHistory, useProcessDetails } from "@/hooks/use-data";
import { useUiStore } from "@/stores/ui-store";
import type { DiscoveredService, EvidenceKind } from "@/lib/types";

const evidenceIcons: Partial<Record<EvidenceKind, typeof Info>> = {
  "process-name": Terminal,
  "command-line": Terminal,
  "executable-path": Terminal,
  "http-header": Globe2,
  "http-content": Globe2,
  "endpoint-signature": Gauge,
  "project-metadata": Info,
  "port-convention": Network,
  provider: Network,
};

export function ServiceDetailDialog({
  service,
  open,
  onOpenChange,
}: {
  service: DiscoveredService | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const detailId = useUiStore((state) => state.serviceDetailId);
  const { data: processDetails } = useProcessDetails(open && detailId ? (service?.pid ?? null) : null);
  const [historyHours, setHistoryHours] = useState(24);
  const { data: healthHistory } = useHealthHistory(
    open ? (service?.fingerprint ?? null) : null,
    historyHours,
  );
  const [stopMode, setStopMode] = useState<"graceful" | "force">("graceful");
  const [stopOpen, setStopOpen] = useState(false);
  const [stopTarget, setStopTarget] = useState<StopTarget | null>(null);
  const copy = useCopyText();
  const toggleFavorite = useToggleFavorite();
  const openDashboard = useOpenDashboard();
  const setPage = useUiStore((state) => state.setPage);

  if (!service) return null;
  const kind = serviceKinds[service.kind];
  const health = healthMeta[service.health.status];
  const framework = frameworkLabel(service.framework);
  const target = processTargetFromService(service);
  const isManaged = Boolean(service.managedServiceId);

  const openStop = (mode: "graceful" | "force") => {
    if (!target) return;
    setStopTarget(target);
    setStopMode(mode);
    setStopOpen(true);
  };

  return (
    <>
      <Dialog open={open} onOpenChange={onOpenChange}>
        <DialogContent className="max-w-3xl gap-0 overflow-hidden p-0" hideClose>
          <DialogHeader className="relative border-b border-border/70 bg-gradient-to-r from-primary/[0.07] via-transparent to-cyan-400/[0.04] p-5">
            <div className="flex items-start gap-3">
              <div
                className={cn(
                  "flex h-10 w-10 shrink-0 items-center justify-center rounded-lg border",
                  kind.className,
                )}
              >
                <ServiceKindIcon kind={service.kind} className="h-5 w-5" />
              </div>
              <div className="min-w-0 flex-1 pr-8">
                <div className="flex flex-wrap items-center gap-2">
                  <DialogTitle className="truncate text-[16px]">{serviceTitle(service)}</DialogTitle>
                  {service.favorite ? (
                    <Star className="h-3 w-3 fill-amber-300 text-amber-300" />
                  ) : null}
                  {isManaged ? (
                    <Badge variant="success" className="gap-1">
                      <Play className="h-2 w-2 fill-current" /> Managed
                    </Badge>
                  ) : null}
                  {service.isCritical ? (
                    <Badge variant="destructive" className="gap-1">
                      <LockKeyhole className="h-2.5 w-2.5" /> Protected
                    </Badge>
                  ) : null}
                </div>
                <DialogDescription className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-[11px]">
                  <span>{kind.label}</span>
                  <span className="text-border">·</span>
                  <span>{providerLabel(service.provider)}</span>
                  <span className="text-border">·</span>
                  <span className="mono">PID {service.pid ?? "unknown"}</span>
                  <span className="text-border">·</span>
                  <span>{service.processName ?? "unknown process"}</span>
                </DialogDescription>
              </div>
              <button
                type="button"
                aria-label="Close"
                onClick={() => onOpenChange(false)}
                className="absolute right-3.5 top-3.5 rounded p-1 text-muted-foreground hover:bg-accent hover:text-foreground"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="mt-3 flex flex-wrap items-center gap-1.5">
              {service.url ? (
                <>
                  <Button
                    size="sm"
                    onClick={() => {
                      openDashboard(service);
                      onOpenChange(false);
                    }}
                  >
                    <Play className="h-3 w-3 fill-current" /> Open dashboard
                  </Button>
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => void openExternalUrl(service.url as string)}
                  >
                    <ExternalLink className="h-3 w-3" /> Browser
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => copy(service.url as string, "URL copied")}
                  >
                    <Copy className="h-3 w-3" /> Copy
                  </Button>
                </>
              ) : (
                <Badge variant="muted" className="gap-1">
                  <AlertTriangle className="h-2.5 w-2.5" /> No HTTP interface detected
                </Badge>
              )}
              <Button
                size="sm"
                variant="ghost"
                className="ml-auto"
                onClick={() => toggleFavorite(service)}
              >
                <Star className={cn("h-3 w-3", service.favorite && "fill-current text-amber-300")} />
                {service.favorite ? "Favorited" : "Favorite"}
              </Button>
              {isManaged ? (
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => {
                    onOpenChange(false);
                    setPage("managed");
                  }}
                >
                  Manage
                </Button>
              ) : null}
            </div>
          </DialogHeader>

          <div className="grid min-h-0 grid-cols-[1.55fr_1fr]">
            <div className="min-w-0 border-r border-border/60 p-4">
              <Tabs defaultValue="overview">
                <TabsList>
                  <TabsTrigger value="overview">Overview</TabsTrigger>
                  <TabsTrigger value="evidence">
                    Evidence <span className="font-mono text-[9px]">{service.evidence.length}</span>
                  </TabsTrigger>
                  <TabsTrigger value="listeners">
                    Listeners <span className="font-mono text-[9px]">{service.listeners.length}</span>
                  </TabsTrigger>
                  <TabsTrigger value="process">Process</TabsTrigger>
                </TabsList>

                <TabsContent value="overview" className="space-y-3">
                  <div className="grid grid-cols-2 gap-2">
                    <InfoTile label="Port" value={`:${service.primaryPort}`} mono />
                    <InfoTile label="Protocol" value={service.protocol?.toUpperCase() ?? "TCP"} mono />
                    <InfoTile
                      label="First seen"
                      value={formatRelativeTime(new Date(service.firstSeen * 1000).toISOString())}
                    />
                    <InfoTile
                      label="Last seen"
                      value={formatRelativeTime(new Date(service.lastSeen * 1000).toISOString())}
                    />
                    <InfoTile label="CPU" value={formatPercent(service.resources?.cpuPercent)} mono />
                    <InfoTile label="Memory" value={formatBytes(service.resources?.memoryBytes)} mono />
                  </div>

                  {service.warnings.length ? (
                    <div className="space-y-1.5 rounded-lg border border-amber-400/20 bg-amber-400/[0.05] p-2.5">
                      <div className="flex items-center gap-1.5 text-[10px] font-medium text-amber-300">
                        <AlertTriangle className="h-3 w-3" /> Attention
                      </div>
                      {service.warnings.map((warning) => (
                        <p key={warning} className="text-[10.5px] leading-relaxed text-amber-100/75">
                          {warning}
                        </p>
                      ))}
                    </div>
                  ) : null}

                  <div className="rounded-lg border border-border/70 bg-background/30 p-3">
                    <div className="flex items-center justify-between">
                      <span className="text-[10px] font-medium uppercase tracking-wider text-muted-foreground">
                        Command line
                      </span>
                      {service.commandLine ? (
                        <button
                          type="button"
                          className="text-[9.5px] text-muted-foreground hover:text-foreground"
                          onClick={() => copy(service.commandLine!, "Command line copied")}
                        >
                          Copy
                        </button>
                      ) : null}
                    </div>
                    <p className="mono mt-1.5 max-h-20 overflow-auto break-all text-[10px] leading-relaxed text-foreground/75">
                      {service.commandLine ?? "Command line unavailable for this process."}
                    </p>
                  </div>

                  {processDetails ? (
                    <div className="rounded-lg border border-border/70 bg-background/30 p-3">
                      <div className="mb-1.5 flex items-center justify-between text-[10px]">
                        <span className="font-medium uppercase tracking-wider text-muted-foreground">
                          Live process
                        </span>
                        <span className="mono text-muted-foreground">
                          {formatPercent(processDetails.process.cpuPercent)} ·{" "}
                          {formatBytes(processDetails.process.memoryBytes)}
                        </span>
                      </div>
                      <p className="mono break-all text-[10px] text-foreground/70">
                        {processDetails.process.exePath ?? "Executable path unavailable"}
                      </p>
                      <p className="mt-1 text-[9.5px] text-muted-foreground">
                        {processDetails.children.length} child process
                        {processDetails.children.length === 1 ? "" : "es"} ·{" "}
                        {processDetails.listeners.length} listener
                        {processDetails.listeners.length === 1 ? "" : "s"} · access{" "}
                        {processDetails.process.access}
                      </p>
                    </div>
                  ) : null}
                </TabsContent>

                <TabsContent value="evidence" className="space-y-1.5">
                  {service.evidence.length === 0 ? (
                    <p className="py-6 text-center text-xs text-muted-foreground">
                      No classification evidence was retained for this listener.
                    </p>
                  ) : (
                    service.evidence.map((evidence, index) => {
                      const Icon = evidenceIcons[evidence.kind] ?? Info;
                      return (
                        <div
                          key={`${evidence.kind}-${index}`}
                          className="flex items-start gap-2.5 rounded-lg border border-border/60 bg-background/25 p-2.5"
                        >
                          <div className="mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded border border-border bg-muted/50 text-muted-foreground">
                            <Icon className="h-3 w-3" />
                          </div>
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center justify-between gap-2">
                              <span className="text-[11px] font-medium">{evidence.label}</span>
                              <span className="mono shrink-0 text-[9px] text-muted-foreground">
                                {Math.round(evidence.weight * 100)}%
                              </span>
                            </div>
                            <p className="mt-0.5 break-words text-[10px] leading-relaxed text-muted-foreground">
                              {evidence.detail}
                            </p>
                          </div>
                        </div>
                      );
                    })
                  )}
                </TabsContent>

                <TabsContent value="listeners">
                  <div className="overflow-hidden rounded-lg border border-border/70">
                    <table className="w-full text-left text-[10px]">
                      <thead className="bg-muted/30 text-[9px] uppercase tracking-wider text-muted-foreground">
                        <tr>
                          <th className="px-2.5 py-1.5 font-medium">Address</th>
                          <th className="px-2.5 py-1.5 font-medium">Family</th>
                          <th className="px-2.5 py-1.5 font-medium">Scope</th>
                          <th className="px-2.5 py-1.5 font-medium">Protocol</th>
                        </tr>
                      </thead>
                      <tbody>
                        {service.listeners.map((listener) => (
                          <tr
                            key={`${listener.address}:${listener.port}:${listener.family}`}
                            className="border-t border-border/40"
                          >
                            <td className="mono px-2.5 py-1.5">
                              {buildAddress(listener.address, listener.port)}
                            </td>
                            <td className="px-2.5 py-1.5 uppercase text-muted-foreground">
                              {listener.family}
                            </td>
                            <td className="px-2.5 py-1.5">
                              <Badge
                                variant={listener.scope === "loopback" ? "outline" : "warning"}
                                className="px-1.5 py-0 text-[9px]"
                              >
                                {listener.scope === "loopback"
                                  ? "loopback"
                                  : listener.scope === "any-interface"
                                    ? "all interfaces"
                                    : "interface"}
                              </Badge>
                            </td>
                            <td className="mono px-2.5 py-1.5 uppercase text-muted-foreground">
                              {listener.protocol}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                  <p className="mt-2 flex items-center gap-1.5 text-[9.5px] text-muted-foreground">
                    <ShieldAlert className="h-3 w-3" />
                    Bindings on all interfaces are reachable from other devices on your network.
                  </p>
                </TabsContent>

                <TabsContent value="process" className="space-y-2">
                  {processDetails ? (
                    <>
                      <InfoTile
                        label="Executable"
                        value={processDetails.process.exePath ?? "Unavailable"}
                        mono
                      />
                      <InfoTile
                        label="Working directory"
                        value={processDetails.process.workingDir ?? "Unavailable"}
                        mono
                      />
                      <InfoTile
                        label="Started"
                        value={
                          processDetails.process.startTime
                            ? new Date(processDetails.process.startTime * 1000).toLocaleString()
                            : "Unknown"
                        }
                      />
                      <InfoTile
                        label="Parent PID"
                        value={processDetails.process.parentPid?.toString() ?? "Unknown"}
                        mono
                      />
                      {processDetails.children.length ? (
                        <div className="rounded-lg border border-border/60 bg-background/25 p-2.5">
                          <div className="mb-1 text-[9px] uppercase tracking-wider text-muted-foreground">
                            Children
                          </div>
                          {processDetails.children.map((child) => (
                            <div key={child.pid} className="flex justify-between py-0.5 text-[10px]">
                              <span className="mono truncate">
                                {child.name} <span className="text-muted-foreground">#{child.pid}</span>
                              </span>
                              <span className="mono text-muted-foreground">
                                {formatBytes(child.memoryBytes)}
                              </span>
                            </div>
                          ))}
                        </div>
                      ) : null}
                    </>
                  ) : (
                    <p className="py-6 text-center text-xs text-muted-foreground">
                      Process details are unavailable. The process may have exited or access is
                      restricted.
                    </p>
                  )}
                </TabsContent>
              </Tabs>
            </div>

            <div className="flex flex-col gap-3 p-4">
              <div className="rounded-lg border border-border/70 bg-background/30 p-3">
                <div className="flex items-center justify-between">
                  <span className="text-[9px] font-semibold uppercase tracking-wider text-muted-foreground">
                    Health
                  </span>
                  <span className={cn("flex items-center gap-1 text-[10px]", health.text)}>
                    <span className={cn("h-1.5 w-1.5 rounded-full", health.dot)} />
                    {health.label}
                  </span>
                </div>
                <div className="mt-2 grid grid-cols-2 gap-2 text-[10px]">
                  <div>
                    <div className="text-[9px] text-muted-foreground">HTTP</div>
                    <div className="mono">{service.httpStatus ?? "—"}</div>
                  </div>
                  <div>
                    <div className="text-[9px] text-muted-foreground">Latency</div>
                    <div className="mono">
                      {service.health.latencyMs != null ? `${service.health.latencyMs}ms` : "—"}
                    </div>
                  </div>
                  <div>
                    <div className="text-[9px] text-muted-foreground">Checked</div>
                    <div>{formatClock(service.health.checkedAt)}</div>
                  </div>
                  <div>
                    <div className="text-[9px] text-muted-foreground">Uptime</div>
                    <div className="mono">
                      {formatUptime(
                        service.startTime ? Date.now() / 1000 - service.startTime : null,
                      )}
                    </div>
                  </div>
                </div>
                {service.history.length > 2 ? (
                  <div className="mt-2 flex items-center justify-between border-t border-border/50 pt-2">
                    <span className="text-[9px] text-muted-foreground">
                      Recent {service.history.length} probes
                    </span>
                    <Sparkline history={service.history} className="w-28" />
                  </div>
                ) : null}
                {service.health.detail ? (
                  <p className="mt-2 border-t border-border/50 pt-2 text-[9.5px] leading-relaxed text-muted-foreground">
                    {service.health.detail}
                  </p>
                ) : null}
              </div>

              <div className="rounded-lg border border-border/70 bg-background/30 p-3">
                <div className="flex items-center justify-between">
                  <span className="text-[9px] font-semibold uppercase tracking-wider text-muted-foreground">
                    History
                  </span>
                  <div className="flex gap-1">
                    {[1, 6, 24].map((hours) => (
                      <button
                        key={hours}
                        type="button"
                        onClick={() => setHistoryHours(hours)}
                        className={cn(
                          "rounded px-1.5 py-0.5 text-[9px] transition-colors",
                          historyHours === hours
                            ? "bg-primary/15 text-primary"
                            : "text-muted-foreground hover:text-foreground",
                        )}
                      >
                        {hours}h
                      </button>
                    ))}
                  </div>
                </div>
                <div className="mt-2">
                  <HistoryTimeline points={healthHistory?.points ?? []} hours={historyHours} />
                </div>
              </div>

              <div className="rounded-lg border border-border/70 bg-background/30 p-3">
                <span className="text-[9px] font-semibold uppercase tracking-wider text-muted-foreground">
                  Classification
                </span>
                <div className="mt-2 flex items-center justify-between">
                  <Badge className={kind.className}>{kind.label}</Badge>
                  <span className="text-[10px] text-muted-foreground">{framework ?? "Unknown"}</span>
                </div>
                <div className="mt-2 flex items-center justify-between">
                  <span className="text-[9px] text-muted-foreground">Confidence</span>
                  <ConfidenceBar value={service.confidence} />
                </div>
              </div>

              <div className="mt-auto rounded-lg border border-border/70 bg-background/30 p-3">
                <span className="text-[9px] font-semibold uppercase tracking-wider text-muted-foreground">
                  Process control
                </span>
                {service.isCritical ? (
                  <p className="mt-2 flex items-start gap-1.5 text-[9.5px] leading-relaxed text-rose-300/90">
                    <LockKeyhole className="mt-0.5 h-3 w-3 shrink-0" />
                    Critical Windows process. LocalDock never terminates it.
                  </p>
                ) : target ? (
                  <>
                    <p className="mt-1.5 text-[9.5px] leading-relaxed text-muted-foreground">
                      Stop is explicit and confirmed. Force termination is never automatic.
                    </p>
                    <div className="mt-2 flex gap-1.5">
                      <Button
                        variant="outline"
                        size="sm"
                        className="flex-1"
                        onClick={() => openStop("graceful")}
                      >
                        Stop…
                      </Button>
                      <Button
                        variant="destructive"
                        size="sm"
                        className="flex-1"
                        onClick={() => openStop("force")}
                      >
                        Force…
                      </Button>
                    </div>
                  </>
                ) : (
                  <p className="mt-2 text-[9.5px] text-muted-foreground">
                    Process control is unavailable because the PID is not exposed.
                  </p>
                )}
              </div>
            </div>
          </div>
        </DialogContent>
      </Dialog>

      <StopProcessDialog
        target={stopTarget}
        mode={stopMode}
        open={stopOpen}
        onOpenChange={setStopOpen}
        onStopped={() => onOpenChange(false)}
      />
    </>
  );
}

function InfoTile({
  label,
  value,
  mono,
}: {
  label: string;
  value: string;
  mono?: boolean;
}) {
  return (
    <div className="rounded-md border border-border/50 bg-background/30 px-2.5 py-1.5">
      <div className="text-[8.5px] uppercase tracking-wider text-muted-foreground/70">{label}</div>
      <div className={cn("mt-0.5 truncate text-[11px] text-foreground/90", mono && "mono")} title={value}>
        {value}
      </div>
    </div>
  );
}
