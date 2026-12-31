import { useState } from "react";
import {
  ExternalLink,
  FolderOpen,
  Loader2,
  LockKeyhole,
  ShieldAlert,
  Terminal,
} from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import {
  StopProcessDialog,
  type StopTarget,
} from "@/components/processes/stop-process-dialog";
import { useProcessDetails } from "@/hooks/use-data";
import { api, errorMessage } from "@/lib/ipc";
import { formatBytes, formatPercent, formatUptime } from "@/lib/format";
import { cn } from "@/lib/utils";
import { toast } from "@/stores/toast-store";
import type { DiscoveredService } from "@/lib/types";

export function ProcessDetailDialog({
  pid,
  onOpenChange,
  onInspectService,
}: {
  pid: number | null;
  onOpenChange: (open: boolean) => void;
  onInspectService: (service: DiscoveredService) => void;
}) {
  const { data: details, isLoading, error } = useProcessDetails(pid);
  const [stopTarget, setStopTarget] = useState<StopTarget | null>(null);
  const [stopMode, setStopMode] = useState<"graceful" | "force">("graceful");
  const [stopOpen, setStopOpen] = useState(false);

  const process = details?.process;
  const target: StopTarget | null = process
    ? {
        pid: process.pid,
        processName: process.name,
        startTime: process.startTime,
        isCritical: process.isCritical,
        access: process.access,
        serviceName: process.name,
        childCount: details?.children.length ?? 0,
      }
    : null;

  const reveal = async () => {
    if (!process) return;
    try {
      await api.openProcessLocation(process.pid);
    } catch (revealError) {
      toast({
        title: "Could not open file location",
        description: errorMessage(revealError),
        tone: "error",
      });
    }
  };

  return (
    <>
      <Dialog open={pid != null} onOpenChange={onOpenChange}>
        <DialogContent className="max-w-2xl">
          <DialogHeader>
            <DialogTitle className="flex items-center gap-2">
              <Terminal className="h-4 w-4 text-primary" />
              {process ? process.name : "Process details"}
              {process ? (
                <span className="mono text-[10px] font-normal text-muted-foreground">
                  PID {process.pid}
                </span>
              ) : null}
            </DialogTitle>
            <DialogDescription>
              Live process metadata from the Windows process snapshot. Sampling refreshes every
              few seconds.
            </DialogDescription>
          </DialogHeader>

          {isLoading ? (
            <div className="flex items-center justify-center gap-2 py-10 text-xs text-muted-foreground">
              <Loader2 className="h-3.5 w-3.5 animate-spin" /> Reading process details…
            </div>
          ) : error || !process ? (
            <div className="rounded-lg border border-amber-400/20 bg-amber-400/[0.05] p-3 text-xs text-amber-200">
              Process details are unavailable. The process may have exited, or Windows denied
              access.
              {error ? <p className="mt-1 opacity-70">{errorMessage(error)}</p> : null}
            </div>
          ) : (
            <div className="space-y-3">
              <div className="grid grid-cols-3 gap-2">
                <Stat label="CPU" value={formatPercent(process.cpuPercent)} />
                <Stat label="Memory" value={formatBytes(process.memoryBytes)} />
                <Stat
                  label="Uptime"
                  value={formatUptime(
                    process.startTime ? Date.now() / 1000 - process.startTime : null,
                  )}
                />
              </div>

              <div className="space-y-1.5 rounded-lg border border-border/70 bg-background/30 p-3 text-[10.5px]">
                <Row label="Executable" value={process.exePath ?? "Unavailable"} mono />
                <Row label="Command line" value={process.commandLine ?? "Unavailable"} mono />
                <Row label="Working directory" value={process.workingDir ?? "Unavailable"} mono />
                <Row label="Parent PID" value={process.parentPid?.toString() ?? "Unknown"} mono />
                <Row label="Status" value={process.status} />
                <Row
                  label="Access"
                  value={
                    <span
                      className={cn(
                        "inline-flex items-center gap-1",
                        process.access === "full"
                          ? "text-emerald-300"
                          : process.access === "limited"
                            ? "text-amber-300"
                            : "text-rose-300",
                      )}
                    >
                      {process.access === "full" ? null : <ShieldAlert className="h-2.5 w-2.5" />}
                      {process.access}
                    </span>
                  }
                />
                <Row
                  label="Listening ports"
                  value={
                    process.listeningPorts.length
                      ? process.listeningPorts.map((port) => `:${port}`).join(", ")
                      : "None"
                  }
                  mono
                />
              </div>

              {details?.services.length ? (
                <div>
                  <div className="mb-1.5 text-[9px] font-semibold uppercase tracking-wider text-muted-foreground">
                    Exposed services
                  </div>
                  <div className="space-y-1">
                    {details.services.map((service) => (
                      <button
                        key={service.id}
                        type="button"
                        onClick={() => {
                          onOpenChange(false);
                          onInspectService(service);
                        }}
                        className="flex w-full items-center justify-between rounded-md border border-border/60 bg-card/60 px-2.5 py-1.5 text-left text-[11px] hover:bg-accent/40"
                      >
                        <span className="truncate">{service.name}</span>
                        <span className="mono flex items-center gap-1 text-[9px] text-muted-foreground">
                          :{service.primaryPort}
                          <ExternalLink className="h-2.5 w-2.5" />
                        </span>
                      </button>
                    ))}
                  </div>
                </div>
              ) : null}

              {details?.children.length ? (
                <div>
                  <div className="mb-1.5 text-[9px] font-semibold uppercase tracking-wider text-muted-foreground">
                    Child processes ({details.children.length})
                  </div>
                  <div className="max-h-32 space-y-0.5 overflow-y-auto rounded-md border border-border/60 p-1 scrollbar-thin">
                    {details.children.map((child) => (
                      <div
                        key={child.pid}
                        className="flex items-center justify-between rounded px-1.5 py-1 text-[10px] hover:bg-accent/40"
                      >
                        <span className="mono truncate">
                          {child.name} <span className="text-muted-foreground">#{child.pid}</span>
                        </span>
                        <span className="mono text-muted-foreground">
                          {formatBytes(child.memoryBytes)}
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              ) : null}

              {process.isCritical ? (
                <div className="flex items-start gap-2 rounded-lg border border-rose-400/20 bg-rose-400/[0.06] p-2.5 text-[10.5px] text-rose-200/80">
                  <LockKeyhole className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                  Protected critical Windows process. Lifecycle actions are disabled.
                </div>
              ) : null}
            </div>
          )}

          <div className="flex items-center justify-between gap-2">
            <Button
              variant="ghost"
              size="sm"
              onClick={() => void reveal()}
              disabled={!process}
            >
              <FolderOpen className="h-3.5 w-3.5" /> Show in Explorer
            </Button>
            <div className="flex gap-1.5">
              <Button
                variant="outline"
                size="sm"
                disabled={!target || process?.isCritical || process?.access === "denied"}
                onClick={() => {
                  if (!target) return;
                  setStopTarget(target);
                  setStopMode("graceful");
                  setStopOpen(true);
                }}
              >
                Stop…
              </Button>
              <Button
                variant="destructive"
                size="sm"
                disabled={!target || process?.isCritical || process?.access === "denied"}
                onClick={() => {
                  if (!target) return;
                  setStopTarget(target);
                  setStopMode("force");
                  setStopOpen(true);
                }}
              >
                Force…
              </Button>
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

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-md border border-border/60 bg-background/30 px-2.5 py-1.5">
      <div className="text-[8.5px] uppercase tracking-wider text-muted-foreground">{label}</div>
      <div className="mono mt-0.5 text-[13px]">{value}</div>
    </div>
  );
}

function Row({
  label,
  value,
  mono,
}: {
  label: string;
  value: React.ReactNode;
  mono?: boolean;
}) {
  return (
    <div className="flex items-start gap-3">
      <span className="w-24 shrink-0 text-[9.5px] text-muted-foreground">{label}</span>
      <span className={cn("min-w-0 flex-1 break-all text-[10px] text-foreground/85", mono && "mono")}>
        {value}
      </span>
    </div>
  );
}
