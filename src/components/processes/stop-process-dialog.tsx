import { useEffect, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, OctagonAlert, ShieldAlert } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api, errorMessage } from "@/lib/ipc";
import { queryKeys } from "@/lib/query-client";
import { formatBytes } from "@/lib/format";
import { cn } from "@/lib/utils";
import { toast } from "@/stores/toast-store";

export interface StopTarget {
  pid: number;
  processName: string;
  startTime: number | null;
  isCritical: boolean;
  access: "full" | "limited" | "denied";
  serviceName?: string;
  /** Known number of direct children, used to describe the tree option. */
  childCount?: number;
}

export function StopProcessDialog({
  target,
  mode,
  open,
  onOpenChange,
  onStopped,
}: {
  target: StopTarget | null;
  mode: "graceful" | "force";
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onStopped?: () => void;
}) {
  const [acknowledged, setAcknowledged] = useState(false);
  const [typedName, setTypedName] = useState("");
  const [includeChildren, setIncludeChildren] = useState(false);
  const queryClient = useQueryClient();

  useEffect(() => {
    if (open) {
      setAcknowledged(false);
      setTypedName("");
      setIncludeChildren(false);
    }
  }, [open, target?.pid, mode]);

  const mutation = useMutation({
    mutationFn: async () => {
      if (!target) throw new Error("No process selected");
      if (mode === "force") {
        return api.forceStopProcess({
          pid: target.pid,
          expectedName: target.processName,
          expectedStartTime: target.startTime,
          includeChildren,
          confirm: true,
        });
      }
      return api.stopProcess({
        pid: target.pid,
        expectedName: target.processName,
        expectedStartTime: target.startTime,
      });
    },
    onSuccess: (result) => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.discovery });
      void queryClient.invalidateQueries({ queryKey: queryKeys.processes });
      void queryClient.invalidateQueries({ queryKey: queryKeys.managed });
      toast({
        title: result.ok ? "Stop request sent" : "Stop did not complete",
        description: result.message,
        tone: result.ok ? "success" : "warning",
      });
      onOpenChange(false);
      onStopped?.();
    },
    onError: (error) => {
      toast({
        title: mode === "force" ? "Force stop failed" : "Graceful stop was refused",
        description: errorMessage(error),
        tone: "error",
      });
    },
  });

  if (!target) return null;
  const nameMatches =
    typedName.trim().toLowerCase() === target.processName.trim().toLowerCase();
  const canSubmit =
    !target.isCritical && acknowledged && (mode === "graceful" || nameMatches);

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-md">
        <DialogHeader>
          <div className="mb-1 flex items-center gap-2">
            {mode === "force" ? (
              <OctagonAlert className="h-4 w-4 text-rose-400" />
            ) : (
              <ShieldAlert className="h-4 w-4 text-amber-400" />
            )}
            <DialogTitle>
              {mode === "force" ? "Force terminate process" : "Gracefully stop process"}
            </DialogTitle>
          </div>
          <DialogDescription>
            {mode === "force"
              ? "The process is terminated immediately by the operating system. Unsaved work is lost and open connections are dropped."
              : "LocalDock will ask the process to close using its supported Windows shutdown mechanism. No data is forcibly discarded."}
          </DialogDescription>
        </DialogHeader>

        <div className="rounded-lg border border-border/80 bg-background/40 p-3 text-xs">
          <div className="flex items-center justify-between gap-2">
            <span className="font-medium text-foreground">
              {target.serviceName ?? target.processName}
            </span>
            <span className="mono rounded bg-muted px-1.5 py-0.5 text-[10px] text-muted-foreground">
              PID {target.pid}
            </span>
          </div>
          <dl className="mt-2 grid grid-cols-2 gap-x-3 gap-y-1 text-[10.5px] text-muted-foreground">
            <dt>Process</dt>
            <dd className="mono truncate text-foreground/90">{target.processName}</dd>
            <dt>Started</dt>
            <dd className="mono text-foreground/90">
              {target.startTime
                ? new Date(target.startTime * 1000).toLocaleString()
                : "unknown"}
            </dd>
          </dl>
        </div>

        {target.isCritical ? (
          <div className="flex gap-2 rounded-lg border border-rose-400/25 bg-rose-400/[0.07] p-3 text-[11px] text-rose-200">
            <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
            This is a protected critical Windows process. LocalDock will not terminate it under
            any circumstances.
          </div>
        ) : null}

        {target.access !== "full" && !target.isCritical ? (
          <p className="text-[11px] text-amber-300/90">
            Process access is {target.access}. Windows may reject this request; run LocalDock at
            the same integrity level as the process, or use the app that started it.
          </p>
        ) : null}

        {!target.isCritical ? (
          <div className="space-y-2.5">
            <label className="flex cursor-pointer items-start gap-2 text-[11px] leading-relaxed text-muted-foreground">
              <input
                type="checkbox"
                checked={acknowledged}
                onChange={(event) => setAcknowledged(event.target.checked)}
                className="mt-0.5 h-3.5 w-3.5 shrink-0 accent-[hsl(var(--primary))]"
              />
              <span>
                I understand this stops the process and every listener it owns. LocalDock will
                never terminate critical system processes.
              </span>
            </label>
            {mode === "force" ? (
              <div className="space-y-1.5">
                <label className="flex cursor-pointer items-start gap-2 text-[11px] leading-relaxed text-muted-foreground">
                  <input
                    type="checkbox"
                    checked={includeChildren}
                    onChange={(event) => setIncludeChildren(event.target.checked)}
                    className="mt-0.5 h-3.5 w-3.5 shrink-0 accent-[hsl(var(--primary))]"
                  />
                  <span>
                    Also stop{" "}
                    {target.childCount
                      ? `${target.childCount} child process${target.childCount === 1 ? "" : "es"}`
                      : "every child process"}{" "}
                    it started. LocalDock refuses the whole request if any child is protected or
                    cannot be inspected.
                  </span>
                </label>
                <label htmlFor="confirm-process-name" className="text-[10.5px] text-muted-foreground">
                  Type <span className="mono text-foreground">{target.processName}</span> to confirm
                </label>
                <Input
                  id="confirm-process-name"
                  value={typedName}
                  onChange={(event) => setTypedName(event.target.value)}
                  placeholder={target.processName}
                  autoComplete="off"
                  spellCheck={false}
                  className={cn(
                    "mono",
                    typedName.length > 0 && !nameMatches && "border-rose-400/50",
                  )}
                />
              </div>
            ) : null}
          </div>
        ) : null}

        <DialogFooter>
          <Button variant="ghost" onClick={() => onOpenChange(false)}>
            Cancel
          </Button>
          <Button
            variant="destructive"
            disabled={!canSubmit || mutation.isPending}
            onClick={() => mutation.mutate()}
          >
            {mutation.isPending
              ? "Stopping…"
              : mode === "force"
                ? "Force terminate"
                : "Stop process"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function processTargetFromService(service: {
  pid: number | null;
  processName: string | null;
  startTime: number | null;
  isCritical: boolean;
  access: "full" | "limited" | "denied";
  name: string;
}): StopTarget | null {
  if (service.pid == null || !service.processName) return null;
  return {
    pid: service.pid,
    processName: service.processName,
    startTime: service.startTime,
    isCritical: service.isCritical,
    access: service.access,
    serviceName: service.name,
  };
}

export function ProcessFootprint({
  memoryBytes,
  cpuPercent,
}: {
  memoryBytes: number;
  cpuPercent: number;
}) {
  return (
    <span className="text-[10px] text-muted-foreground">
      {formatBytes(memoryBytes)} · {cpuPercent.toFixed(1)}% cpu
    </span>
  );
}
