import { useMemo, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  ArrowRight,
  Clock,
  Download,
  FileText,
  FolderGit2,
  MoreHorizontal,
  Pause,
  Pencil,
  Play,
  Plus,
  RotateCw,
  ShieldCheck,
  Square,
  Trash2,
  Upload,
  Zap,
} from "lucide-react";
import { PageHeader } from "@/components/layout/page-header";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState, Skeleton } from "@/components/ui/misc";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { ManagedEditorDialog } from "@/components/managed/managed-editor-dialog";
import { useManagedServices } from "@/hooks/use-data";
import { api, errorMessage } from "@/lib/ipc";
import { queryKeys } from "@/lib/query-client";
import {
  copiesText,
  readClipboardText,
  formatRelativeTime,
  formatUptime,
  healthMeta,
} from "@/lib/format";
import { cn } from "@/lib/utils";
import { useUiStore } from "@/stores/ui-store";
import { toast } from "@/stores/toast-store";
import type {
  ActionResult,
  ManagedRuntime,
  ManagedService,
  ManagedState,
} from "@/lib/types";

const stateMeta: Record<
  ManagedState,
  { label: string; badge: "success" | "warning" | "muted" | "destructive"; dot: string }
> = {
  stopped: { label: "Stopped", badge: "muted", dot: "bg-zinc-500" },
  starting: { label: "Starting", badge: "warning", dot: "bg-amber-400 animate-pulse" },
  running: { label: "Running", badge: "success", dot: "bg-emerald-400" },
  stopping: { label: "Stopping", badge: "warning", dot: "bg-amber-400 animate-pulse" },
  failed: { label: "Failed", badge: "destructive", dot: "bg-rose-400" },
  unknown: { label: "Unknown", badge: "muted", dot: "bg-zinc-500" },
};

export function ManagedPage() {
  const { data: services, isLoading } = useManagedServices();
  const queryClient = useQueryClient();
  const setPage = useUiStore((state) => state.setPage);
  const setLogsService = useUiStore((state) => state.setLogsService);
  const [editorOpen, setEditorOpen] = useState(false);
  const [editing, setEditing] = useState<ManagedService | null>(null);
  const [pendingId, setPendingId] = useState<string | null>(null);
  const [groupPending, setGroupPending] = useState<string | null>(null);
  const [forceCandidate, setForceCandidate] = useState<ManagedService | null>(null);
  const [deleteCandidate, setDeleteCandidate] = useState<ManagedService | null>(null);

  const sorted = useMemo(
    () =>
      [...(services ?? [])].sort((a, b) => {
        const rank = (runtime: ManagedRuntime) =>
          runtime.state === "running" ? 0 : runtime.state === "failed" ? 1 : 2;
        const difference = rank(a.runtime) - rank(b.runtime);
        return difference || a.definition.name.localeCompare(b.definition.name);
      }),
    [services],
  );

  const running = sorted.filter((entry) => entry.runtime.state === "running");
  const failed = sorted.filter((entry) => entry.runtime.state === "failed");

  const grouped = useMemo(() => {
    const map = new Map<string, ManagedService[]>();
    for (const service of sorted) {
      const key = service.definition.group ?? "";
      const list = map.get(key);
      if (list) list.push(service);
      else map.set(key, [service]);
    }
    return Array.from(map.entries()).sort(([a], [b]) => {
      if (!a) return 1;
      if (!b) return -1;
      return a.localeCompare(b);
    });
  }, [sorted]);

  const refresh = () => {
    void queryClient.invalidateQueries({ queryKey: queryKeys.managed });
    void queryClient.invalidateQueries({ queryKey: queryKeys.discovery });
  };

  const action = useMutation({
    mutationFn: async ({
      service,
      kind,
    }: {
      service: ManagedService;
      kind: "start" | "stop" | "restart";
    }) => {
      if (kind === "start") return api.startManaged(service.definition.id);
      if (kind === "restart") return api.restartManaged(service.definition.id);
      return api.stopManaged(service.definition.id, false, false);
    },
    onMutate: ({ service }) => setPendingId(service.definition.id),
    onSuccess: (service, variables) => {
      toast({
        title:
          variables.kind === "start"
            ? "Start requested"
            : variables.kind === "restart"
              ? "Restart requested"
              : "Stop requested",
        description: `${service.definition.name} · ${service.runtime.state}`,
        tone: "success",
      });
      refresh();
    },
    onError: (error, variables) => {
      const message = errorMessage(error);
      if (variables.kind === "stop" && /graceful|window|close|exit/i.test(message)) {
        setForceCandidate(variables.service);
      }
      toast({
        title:
          variables.kind === "stop" ? "Graceful stop did not complete" : "Lifecycle action failed",
        description: message,
        tone: "error",
      });
    },
    onSettled: () => setPendingId(null),
  });

  const forceStop = useMutation({
    mutationFn: (service: ManagedService) =>
      api.stopManaged(service.definition.id, true, true),
    onSuccess: (service) => {
      toast({
        title: "Managed service force stopped",
        description: service.definition.name,
        tone: "success",
      });
      setForceCandidate(null);
      refresh();
    },
    onError: (error) =>
      toast({ title: "Force stop failed", description: errorMessage(error), tone: "error" }),
  });

  const remove = useMutation({
    mutationFn: (service: ManagedService) => api.deleteManaged(service.definition.id),
    onSuccess: () => {
      toast({ title: "Managed service removed", tone: "success" });
      setDeleteCandidate(null);
      refresh();
    },
    onError: (error) =>
      toast({ title: "Delete failed", description: errorMessage(error), tone: "error" }),
  });

  const bulk = useMutation({
    mutationFn: (kind: "start" | "stop") =>
      kind === "start" ? api.startAllManaged() : api.stopAllManaged(),
    onSuccess: (results: ActionResult[], kind) => {
      const failures = results.filter((result) => !result.ok).length;
      toast({
        title:
          kind === "start"
            ? `Started ${results.length - failures} of ${results.length}`
            : `Stopped ${results.length - failures} of ${results.length}`,
        description: failures ? `${failures} service(s) reported errors.` : "All requested actions completed.",
        tone: failures ? "warning" : "success",
      });
      refresh();
    },
    onError: (error) =>
      toast({ title: "Bulk action failed", description: errorMessage(error), tone: "error" }),
  });

  const openLogs = (service: ManagedService) => {
    setLogsService(service.definition.id);
    setPage("logs");
  };

  const groupAction = useMutation({
    mutationFn: ({ group, kind }: { group: string; kind: "start" | "stop" }) =>
      kind === "start" ? api.startManagedGroup(group) : api.stopManagedGroup(group),
    onMutate: ({ group }) => setGroupPending(group),
    onSuccess: (results, { group, kind }) => {
      const failures = results.filter((result) => !result.ok).length;
      toast({
        title: `${kind === "start" ? "Started" : "Stopped"} ${
          results.length - failures
        } of ${results.length}`,
        description: `${group}${failures ? ` · ${failures} reported errors` : ""}`,
        tone: failures ? "warning" : "success",
      });
      refresh();
    },
    onError: (error) =>
      toast({ title: "Group action failed", description: errorMessage(error), tone: "error" }),
    onSettled: () => setGroupPending(null),
  });

  const transfer = useMutation({
    mutationFn: async (kind: "export" | "import") => {
      if (kind === "export") {
        const json = await api.exportManaged();
        await copiesText(json);
        return {
          kind,
          message: "The export JSON is on your clipboard. It contains no secret values.",
          tone: "success" as const,
        };
      }
      const text = await readClipboardText();
      const report = await api.importManaged(text);
      const summary = `${report.created.length} imported · ${report.skipped.length} skipped`;
      return {
        kind,
        message: report.errors.length
          ? `${summary} · ${report.errors.length} failed: ${report.errors[0]}`
          : summary,
        tone: (report.errors.length ? "warning" : "success") as "warning" | "success",
      };
    },
    onSuccess: ({ kind, message, tone }) => {
      toast({ title: kind === "export" ? "Export copied" : "Import finished", description: message, tone });
      refresh();
    },
    onError: (error) =>
      toast({ title: "Transfer failed", description: errorMessage(error), tone: "error" }),
  });

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        title="Managed services"
        description={`${sorted.length} registered · ${running.length} running · ${failed.length} failed`}
        actions={
          <>
            <Button
              variant="secondary"
              size="sm"
              disabled={running.length === 0 || bulk.isPending}
              onClick={() => bulk.mutate("stop")}
            >
              <Pause className="h-3.5 w-3.5" /> Stop all
            </Button>
            <Button
              variant="secondary"
              size="sm"
              disabled={sorted.length === 0 || bulk.isPending}
              onClick={() => bulk.mutate("start")}
            >
              <Zap className="h-3.5 w-3.5" /> Start all
            </Button>
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="secondary" size="sm" disabled={transfer.isPending}>
                  <Download className="h-3.5 w-3.5" /> Transfer
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                <DropdownMenuItem
                  onSelect={() => {
                    if (sorted.length > 0) transfer.mutate("export");
                  }}
                >
                  <Download /> Export to clipboard
                </DropdownMenuItem>
                <DropdownMenuItem onSelect={() => transfer.mutate("import")}>
                  <Upload /> Import from clipboard
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
            <Button
              size="sm"
              onClick={() => {
                setEditing(null);
                setEditorOpen(true);
              }}
            >
              <Plus className="h-3.5 w-3.5" /> Register service
            </Button>
          </>
        }
      />

      <div className="min-h-0 flex-1 overflow-y-auto scrollbar-thin">
        <div className="mx-auto max-w-[1180px] space-y-4 p-5">
          <div className="flex items-start gap-2 rounded-lg border border-sky-400/15 bg-sky-400/[0.04] px-3 py-2 text-[10.5px] leading-relaxed text-sky-100/70">
            <ShieldCheck className="mt-0.5 h-3.5 w-3.5 shrink-0 text-sky-300" />
            Managed services are launched directly from a validated executable path with no shell
            and no elevation. LocalDock never force-terminates automatically; stop failures surface
            an explicit confirmation.
          </div>

          {isLoading ? (
            <div className="grid gap-2.5 lg:grid-cols-2">
              {Array.from({ length: 4 }).map((_, index) => (
                <Skeleton key={index} className="h-[190px] rounded-xl" />
              ))}
            </div>
          ) : sorted.length === 0 ? (
            <EmptyState
              icon={<Play />}
              title="No managed services registered"
              description="Register a development server or tool to start, stop, and restart it from LocalDock. Discovery still works without registration."
              action={
                <Button
                  size="sm"
                  onClick={() => {
                    setEditing(null);
                    setEditorOpen(true);
                  }}
                >
                  <Plus className="h-3.5 w-3.5" /> Register your first service
                </Button>
              }
            />
          ) : (
            <div className="space-y-5">
              {grouped.map(([group, services]) => (
                <section key={group || "__ungrouped"}>
                  <div className="mb-2 flex items-center justify-between gap-2">
                    <h3 className="flex items-center gap-1.5 text-[10px] font-semibold uppercase tracking-[0.14em] text-muted-foreground">
                      {group || "Ungrouped"}
                      <span className="font-mono text-[9px] opacity-60">{services.length}</span>
                    </h3>
                    {group ? (
                      <div className="flex items-center gap-1">
                        <Button
                          size="sm"
                          variant="ghost"
                          disabled={groupPending === group}
                          onClick={() => groupAction.mutate({ group, kind: "start" })}
                        >
                          <Zap className="h-3 w-3" /> Start group
                        </Button>
                        <Button
                          size="sm"
                          variant="ghost"
                          disabled={groupPending === group}
                          onClick={() => groupAction.mutate({ group, kind: "stop" })}
                        >
                          <Pause className="h-3 w-3" /> Stop group
                        </Button>
                      </div>
                    ) : null}
                  </div>
                  <div className="grid gap-2.5 lg:grid-cols-2">
                    {services.map((service) => (
                      <ManagedCard
                        key={service.definition.id}
                        service={service}
                        allServices={sorted}
                        pending={pendingId === service.definition.id || bulk.isPending}
                        onStart={() => action.mutate({ service, kind: "start" })}
                        onStop={() => action.mutate({ service, kind: "stop" })}
                        onRestart={() => action.mutate({ service, kind: "restart" })}
                        onEdit={() => {
                          setEditing(service);
                          setEditorOpen(true);
                        }}
                        onLogs={() => openLogs(service)}
                        onDelete={() => setDeleteCandidate(service)}
                      />
                    ))}
                  </div>
                </section>
              ))}
            </div>
          )}

          <p className="text-[9.5px] leading-relaxed text-muted-foreground">
            Readiness checks use the expected port and health URL. Startup dependencies are
            resolved with cycle detection. Services in one group start and stop together, and an
            unexpected exit restarts with 1s→30s backoff up to the configured budget. Limit: 64
            environment variables and 600 second startup timeout per service.
          </p>
        </div>
      </div>

      <ManagedEditorDialog
        open={editorOpen}
        onOpenChange={setEditorOpen}
        service={editing}
        allServices={sorted}
      />

      <ConfirmDialog
        open={Boolean(forceCandidate)}
        onOpenChange={(open) => {
          if (!open) setForceCandidate(null);
        }}
        title="Force stop managed service"
        description={`${
          forceCandidate?.definition.name ?? "This service"
        } did not exit gracefully. Force termination kills its process tree immediately and may lose unsaved work.`}
        confirmLabel="Force stop"
        requireAcknowledge
        requireText={forceCandidate?.definition.name}
        busy={forceStop.isPending}
        onConfirm={() => {
          if (forceCandidate) forceStop.mutate(forceCandidate);
        }}
      />

      <ConfirmDialog
        open={Boolean(deleteCandidate)}
        onOpenChange={(open) => {
          if (!open) setDeleteCandidate(null);
        }}
        title="Remove managed service"
        description={`${
          deleteCandidate?.definition.name ?? "This service"
        } will be removed from LocalDock, including stored secret values. The process itself is not touched unless it is currently running.`}
        confirmLabel="Remove"
        requireAcknowledge
        busy={remove.isPending}
        onConfirm={() => {
          if (deleteCandidate) remove.mutate(deleteCandidate);
        }}
      />
    </div>
  );
}

function ManagedCard({
  service,
  allServices,
  pending,
  onStart,
  onStop,
  onRestart,
  onEdit,
  onLogs,
  onDelete,
}: {
  service: ManagedService;
  allServices: ManagedService[];
  pending: boolean;
  onStart: () => void;
  onStop: () => void;
  onRestart: () => void;
  onEdit: () => void;
  onLogs: () => void;
  onDelete: () => void;
}) {
  const definition = service.definition;
  const runtime = service.runtime;
  const state = stateMeta[runtime.state];
  const health = healthMeta[runtime.health.status];
  const running = runtime.state === "running";
  const failed = runtime.state === "failed";
  const dependencies = definition.startupDependencies
    .map((id) => allServices.find((entry) => entry.definition.id === id)?.definition.name)
    .filter(Boolean);

  return (
    <article className="group flex flex-col rounded-xl border border-border/80 bg-card/70 p-3.5 transition-colors hover:border-border">
      <div className="flex items-start justify-between gap-2">
        <div className="flex min-w-0 items-start gap-2.5">
          <div
            className={cn(
              "flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border",
              running
                ? "border-emerald-400/20 bg-emerald-400/10 text-emerald-300"
                : failed
                  ? "border-rose-400/20 bg-rose-400/10 text-rose-300"
                  : "border-border bg-muted/40 text-muted-foreground",
            )}
          >
            <Zap className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-1.5">
              <h3 className="truncate text-[13px] font-semibold">{definition.name}</h3>
              {definition.autoStart ? (
                <Badge variant="outline" className="px-1.5 py-0 text-[8.5px]">
                  auto
                </Badge>
              ) : null}
              {definition.restartPolicy === "on-failure" ? (
                <Badge variant="outline" className="px-1.5 py-0 text-[8.5px]">
                  restart ×{definition.maxRestartAttempts}
                </Badge>
              ) : null}
            </div>
            <div className="mono mt-0.5 truncate text-[9.5px] text-muted-foreground">
              {definition.executable}
            </div>
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-0.5">
          <Badge variant={state.badge} className="gap-1">
            <span className={cn("h-1 w-1 rounded-full", state.dot)} />
            {state.label}
          </Badge>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="icon-sm" aria-label="Managed service actions">
                <MoreHorizontal className="h-3.5 w-3.5" />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem onSelect={onEdit}>
                <Pencil /> Edit configuration
              </DropdownMenuItem>
              <DropdownMenuItem onSelect={onLogs}>
                <FileText /> View logs
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem
                onSelect={onDelete}
                className="text-rose-300 focus:text-rose-200"
              >
                <Trash2 /> Remove service
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </div>

      <div className="mt-2.5 grid grid-cols-3 gap-1.5 text-[10px]">
        <div className="rounded-md border border-border/50 bg-background/30 px-2 py-1">
          <div className="text-[8.5px] text-muted-foreground">PID</div>
          <div className="mono mt-0.5 text-[11px]">{runtime.pid ?? "—"}</div>
        </div>
        <div className="rounded-md border border-border/50 bg-background/30 px-2 py-1">
          <div className="text-[8.5px] text-muted-foreground">Health</div>
          <div className={cn("mt-0.5 flex items-center gap-1 text-[10px]", health.text)}>
            <span className={cn("h-1 w-1 rounded-full", health.dot)} />
            {health.label}
          </div>
        </div>
        <div className="rounded-md border border-border/50 bg-background/30 px-2 py-1">
          <div className="text-[8.5px] text-muted-foreground">Uptime</div>
          <div className="mono mt-0.5 text-[11px]">{formatUptime(runtime.uptimeSeconds)}</div>
        </div>
      </div>

      <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-[9.5px] text-muted-foreground">
        {definition.expectedPort ? (
          <span className="mono">:{definition.expectedPort}</span>
        ) : null}
        <span className="flex items-center gap-1">
          <Clock className="h-2.5 w-2.5" />
          {runtime.startedAt ? `since ${formatRelativeTime(runtime.startedAt)}` : "not started"}
        </span>
        {definition.shutdownStrategy ? (
          <span className="truncate">{definition.shutdownStrategy}</span>
        ) : null}
        {dependencies.length ? (
          <span className="flex items-center gap-1 truncate" title={dependencies.join(", ")}>
            <ArrowRight className="h-2.5 w-2.5" />
            after {dependencies.join(", ")}
          </span>
        ) : null}
        {definition.projectDirectory ? (
          <span className="flex min-w-0 items-center gap-1 truncate" title={definition.projectDirectory}>
            <FolderGit2 className="h-2.5 w-2.5 shrink-0" />
            {definition.projectDirectory}
          </span>
        ) : null}
      </div>

      {runtime.lastError ? (
        <div className="mt-2 flex items-start gap-1.5 rounded-md border border-rose-400/20 bg-rose-400/[0.06] px-2 py-1.5 text-[9.5px] leading-relaxed text-rose-200/80">
          <AlertTriangle className="mt-0.5 h-2.5 w-2.5 shrink-0" />
          <span className="line-clamp-2">{runtime.lastError}</span>
        </div>
      ) : null}

      <div className="mt-2.5 flex items-center gap-1.5 border-t border-border/50 pt-2.5">
        {running ? (
          <>
            <Button variant="outline" size="sm" disabled={pending} onClick={onStop}>
              <Square className="h-3 w-3 fill-current" /> Stop
            </Button>
            <Button variant="ghost" size="sm" disabled={pending} onClick={onRestart}>
              <RotateCw className={cn("h-3 w-3", pending && "animate-spin")} /> Restart
            </Button>
          </>
        ) : (
          <Button size="sm" disabled={pending} onClick={onStart}>
            <Play className="h-3 w-3 fill-current" /> {failed ? "Retry start" : "Start"}
          </Button>
        )}
        <Button variant="ghost" size="sm" onClick={onLogs}>
          <FileText className="h-3 w-3" /> Logs
        </Button>
        <Button variant="ghost" size="sm" onClick={onEdit}>
          <Pencil className="h-3 w-3" /> Edit
        </Button>
        <span className="mono ml-auto text-[8.5px] text-muted-foreground/60">
          {runtime.exitCode != null ? `exit ${runtime.exitCode}` : ""}
        </span>
        {definition.environment.some((variable) => variable.isSecret) ? (
          <ShieldCheck className="h-3 w-3 text-amber-300/70" />
        ) : null}
      </div>
    </article>
  );
}
