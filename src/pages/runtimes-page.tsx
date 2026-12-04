import { useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  Box,
  Container,
  FileText,
  HardDrive,
  Loader2,
  Play,
  RefreshCw,
  RotateCw,
  Square,
  Terminal,
} from "lucide-react";
import { PageHeader } from "@/components/layout/page-header";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState, Skeleton } from "@/components/ui/misc";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";
import { ProviderCard } from "@/components/providers/provider-card";
import { useDiscovery, useDockerContainers, useProviders, useWslDistributions } from "@/hooks/use-data";
import { api, errorMessage } from "@/lib/ipc";
import { queryKeys } from "@/lib/query-client";
import { formatClock } from "@/lib/format";
import { cn } from "@/lib/utils";
import { toast } from "@/stores/toast-store";
import type { ContainerActionRequest, DockerContainer, ManagedLogs } from "@/lib/types";

type PendingAction = {
  container: DockerContainer;
  action: ContainerActionRequest["action"];
};

export function RuntimesPage() {
  const queryClient = useQueryClient();
  const { data: providers } = useProviders();
  const docker = providers?.find((provider) => provider.id === "docker");
  const wsl = providers?.find((provider) => provider.id === "wsl");
  const containers = useDockerContainers(Boolean(docker?.available));
  const distributions = useWslDistributions(Boolean(wsl?.available));
  const { data: discovery } = useDiscovery();
  const [logs, setLogs] = useState<{ name: string; data: ManagedLogs } | null>(null);
  const [logsLoading, setLogsLoading] = useState<string | null>(null);
  const [pending, setPending] = useState<PendingAction | null>(null);

  const action = useMutation({
    mutationFn: (request: ContainerActionRequest) => api.dockerAction(request),
    onSuccess: (result) => {
      toast({
        title: result.ok ? "Container action completed" : "Container action reported an issue",
        description: result.message,
        tone: result.ok ? "success" : "warning",
      });
      setPending(null);
      void queryClient.invalidateQueries({ queryKey: queryKeys.docker });
      void queryClient.invalidateQueries({ queryKey: queryKeys.discovery });
    },
    onError: (error) => {
      toast({
        title: "Docker action failed",
        description: errorMessage(error),
        tone: "error",
      });
    },
  });

  const openLogs = async (container: DockerContainer) => {
    setLogsLoading(container.id);
    try {
      const data = await api.dockerLogs(container.id, 400);
      setLogs({ name: container.name, data });
    } catch (error) {
      toast({ title: "Could not read container logs", description: errorMessage(error), tone: "error" });
    } finally {
      setLogsLoading(null);
    }
  };

  const requestAction = (container: DockerContainer, kind: ContainerActionRequest["action"]) => {
    if (kind === "start") {
      action.mutate({ containerId: container.id, action: kind, confirm: true });
    } else {
      setPending({ container, action: kind });
    }
  };

  const wslServices =
    discovery?.services.filter((service) => service.provider === "wsl").length ?? 0;
  const dockerServices =
    discovery?.services.filter((service) => service.provider === "docker").length ?? 0;

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        title="Runtimes"
        description="Optional Docker Desktop and WSL2 providers — LocalDock works without them"
        actions={
          <Button
            variant="secondary"
            size="sm"
            onClick={() => {
              void queryClient.invalidateQueries({ queryKey: queryKeys.providers });
              void queryClient.invalidateQueries({ queryKey: queryKeys.docker });
              void queryClient.invalidateQueries({ queryKey: queryKeys.wsl });
            }}
          >
            <RefreshCw className="h-3.5 w-3.5" /> Recheck
          </Button>
        }
      />

      <div className="min-h-0 flex-1 overflow-y-auto scrollbar-thin">
        <div className="mx-auto max-w-[1180px] space-y-4 p-5">
          <div className="grid gap-2.5 md:grid-cols-3">
            {(providers ?? []).map((provider) => (
              <ProviderCard key={provider.id} provider={provider} />
            ))}
            {!providers
              ? Array.from({ length: 3 }).map((_, index) => (
                  <Skeleton key={index} className="h-[110px] rounded-lg" />
                ))
              : null}
          </div>

          <section className="rounded-xl border border-border/80 bg-card/60">
            <div className="flex items-center justify-between border-b border-border/60 px-4 py-3">
              <div className="flex items-center gap-2">
                <Container className="h-4 w-4 text-sky-300" />
                <div>
                  <h2 className="text-[12px] font-semibold">Docker containers</h2>
                  <p className="text-[9.5px] text-muted-foreground">
                    Published TCP ports appear as services · {dockerServices} discovered
                  </p>
                </div>
              </div>
              <Badge variant={docker?.available ? "success" : "muted"}>
                {docker?.available ? `${containers.data?.length ?? 0} containers` : "unavailable"}
              </Badge>
            </div>

            <div className="p-3">
              {!docker?.available ? (
                <EmptyState
                  icon={<Container />}
                  title="Docker CLI is not available"
                  description="LocalDock did not find a working docker executable. Install Docker Desktop or add docker to PATH to manage containers. Discovery and managed services are unaffected."
                />
              ) : containers.isLoading ? (
                <Skeleton className="h-[160px] rounded-lg" />
              ) : containers.isError ? (
                <EmptyState
                  icon={<Container />}
                  title="Docker daemon is not responding"
                  description={errorMessage(containers.error)}
                />
              ) : !containers.data?.length ? (
                <EmptyState
                  icon={<Container />}
                  title="No containers"
                  description="Docker is installed but no containers exist for the current context."
                />
              ) : (
                <div className="overflow-hidden rounded-lg border border-border/70">
                  <table className="w-full text-left">
                    <thead>
                      <tr className="border-b border-border/60 bg-muted/20 text-[9px] uppercase tracking-wider text-muted-foreground">
                        <th className="px-3 py-2 font-medium">Container</th>
                        <th className="px-3 py-2 font-medium">Image</th>
                        <th className="px-3 py-2 font-medium">State</th>
                        <th className="px-3 py-2 font-medium">Published ports</th>
                        <th className="px-3 py-2 font-medium">Compose</th>
                        <th className="w-28 px-3 py-2 text-right font-medium">Actions</th>
                      </tr>
                    </thead>
                    <tbody>
                      {containers.data.map((container) => {
                        const running = container.state.toLowerCase() === "running";
                        return (
                          <tr
                            key={container.id}
                            className="border-b border-border/40 last:border-b-0 hover:bg-accent/25"
                          >
                            <td className="px-3 py-2">
                              <div className="max-w-[220px] truncate text-[11px] font-medium">
                                {container.name}
                              </div>
                              <div className="mono text-[8.5px] text-muted-foreground">
                                {container.id.slice(0, 12)}
                              </div>
                            </td>
                            <td className="mono max-w-[200px] truncate px-3 py-2 text-[9.5px] text-muted-foreground">
                              {container.image}
                            </td>
                            <td className="px-3 py-2">
                              <span
                                className={cn(
                                  "flex items-center gap-1 text-[10px]",
                                  running ? "text-emerald-300" : "text-zinc-400",
                                )}
                              >
                                <span
                                  className={cn(
                                    "h-1.5 w-1.5 rounded-full",
                                    running ? "bg-emerald-400" : "bg-zinc-500",
                                  )}
                                />
                                {container.state}
                              </span>
                              <div className="text-[8.5px] text-muted-foreground">
                                {container.status}
                              </div>
                            </td>
                            <td className="px-3 py-2">
                              <div className="flex max-w-[180px] flex-wrap gap-0.5">
                                {container.ports.length ? (
                                  container.ports.map((port) => (
                                    <span
                                      key={`${port.hostIp}:${port.hostPort}:${port.protocol}`}
                                      className="mono rounded border border-border/60 bg-background/40 px-1 text-[8.5px]"
                                    >
                                      {port.hostPort}→{port.containerPort}/{port.protocol}
                                    </span>
                                  ))
                                ) : (
                                  <span className="text-[9px] text-muted-foreground">—</span>
                                )}
                              </div>
                            </td>
                            <td className="px-3 py-2 text-[9px] text-muted-foreground">
                              {container.composeProject ? (
                                <div className="truncate">
                                  {container.composeProject}
                                  {container.composeService ? `/${container.composeService}` : ""}
                                </div>
                              ) : (
                                "—"
                              )}
                            </td>
                            <td className="px-3 py-2">
                              <div className="flex items-center justify-end gap-0.5">
                                <Button
                                  variant="ghost"
                                  size="icon-sm"
                                  aria-label="Container logs"
                                  onClick={() => void openLogs(container)}
                                  disabled={logsLoading === container.id}
                                >
                                  {logsLoading === container.id ? (
                                    <Loader2 className="h-3 w-3 animate-spin" />
                                  ) : (
                                    <FileText className="h-3 w-3" />
                                  )}
                                </Button>
                                {running ? (
                                  <>
                                    <Button
                                      variant="ghost"
                                      size="icon-sm"
                                      aria-label="Stop container"
                                      onClick={() => requestAction(container, "stop")}
                                    >
                                      <Square className="h-3 w-3" />
                                    </Button>
                                    <Button
                                      variant="ghost"
                                      size="icon-sm"
                                      aria-label="Restart container"
                                      onClick={() => requestAction(container, "restart")}
                                    >
                                      <RotateCw className="h-3 w-3" />
                                    </Button>
                                  </>
                                ) : (
                                  <Button
                                    variant="ghost"
                                    size="icon-sm"
                                    aria-label="Start container"
                                    onClick={() => requestAction(container, "start")}
                                  >
                                    <Play className="h-3 w-3" />
                                  </Button>
                                )}
                              </div>
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
              )}
              <p className="mt-2 flex items-center gap-1 text-[9px] text-muted-foreground">
                <Box className="h-2.5 w-2.5" />
                Container lifecycle uses the Docker CLI. LocalDock never executes arbitrary docker
                arguments.
              </p>
            </div>
          </section>

          <section className="rounded-xl border border-border/80 bg-card/60">
            <div className="flex items-center justify-between border-b border-border/60 px-4 py-3">
              <div className="flex items-center gap-2">
                <HardDrive className="h-4 w-4 text-violet-300" />
                <div>
                  <h2 className="text-[12px] font-semibold">WSL2 distributions</h2>
                  <p className="text-[9.5px] text-muted-foreground">
                    Linux listeners forwarded to Windows localhost · {wslServices} discovered
                  </p>
                </div>
              </div>
              <Badge variant={wsl?.available ? "success" : "muted"}>
                {wsl?.available ? `${distributions.data?.length ?? 0} distros` : "unavailable"}
              </Badge>
            </div>
            <div className="p-3">
              {!wsl?.available ? (
                <EmptyState
                  icon={<Terminal />}
                  title="WSL2 is not available"
                  description="No WSL distribution was detected. Windows-native discovery is fully functional without WSL."
                />
              ) : distributions.isLoading ? (
                <Skeleton className="h-[100px] rounded-lg" />
              ) : distributions.isError ? (
                <EmptyState
                  icon={<Terminal />}
                  title="Could not enumerate WSL"
                  description={errorMessage(distributions.error)}
                />
              ) : !distributions.data?.length ? (
                <EmptyState
                  icon={<Terminal />}
                  title="No WSL distributions installed"
                  description="Install a distribution with wsl --install to inspect forwarded Linux services."
                />
              ) : (
                <div className="grid gap-1.5 sm:grid-cols-2">
                  {distributions.data.map((distribution) => (
                    <div
                      key={distribution.name}
                      className="flex items-center justify-between rounded-lg border border-border/60 bg-background/30 px-3 py-2"
                    >
                      <div className="flex items-center gap-2">
                        <Terminal className="h-3.5 w-3.5 text-violet-300/80" />
                        <div>
                          <div className="text-[11px] font-medium">
                            {distribution.name}
                            {distribution.isDefault ? (
                              <Badge variant="outline" className="ml-1.5 px-1 py-0 text-[8px]">
                                default
                              </Badge>
                            ) : null}
                          </div>
                          <div className="text-[9px] text-muted-foreground">
                            WSL {distribution.version}
                          </div>
                        </div>
                      </div>
                      <Badge
                        variant={distribution.state.toLowerCase() === "running" ? "success" : "muted"}
                      >
                        {distribution.state}
                      </Badge>
                    </div>
                  ))}
                </div>
              )}
              <p className="mt-2 text-[9px] text-muted-foreground">
                WSL discovery is read-only. LocalDock runs fixed, validated commands inside a named
                distribution — never arbitrary user commands.
              </p>
            </div>
          </section>
        </div>
      </div>

      <ConfirmDialog
        open={Boolean(pending)}
        onOpenChange={(open) => {
          if (!open) setPending(null);
        }}
        title={pending?.action === "restart" ? "Restart container" : "Stop container"}
        description={`${
          pending?.container.name ?? "This container"
        } will be ${pending?.action === "restart" ? "restarted" : "stopped"} through the Docker daemon. Work inside the container may be interrupted.`}
        confirmLabel={pending?.action === "restart" ? "Restart" : "Stop"}
        requireAcknowledge
        busy={action.isPending}
        onConfirm={() => {
          if (pending) {
            action.mutate({
              containerId: pending.container.id,
              action: pending.action,
              confirm: true,
            });
          }
        }}
      />

      <Dialog open={Boolean(logs)} onOpenChange={(open) => !open && setLogs(null)}>
        <DialogContent className="max-w-3xl p-0">
          <div className="border-b border-border/70 p-4">
            <DialogHeader>
              <DialogTitle className="flex items-center gap-2">
                <FileText className="h-4 w-4 text-sky-300" />
                {logs?.name ?? "Container"} logs
              </DialogTitle>
            </DialogHeader>
          </div>
          <div className="max-h-[62vh] overflow-y-auto bg-[#08080b] p-3 font-mono text-[10px] leading-relaxed scrollbar-thin">
            {logs?.data.entries.length ? (
              logs.data.entries.map((entry) => (
                <div key={entry.seq} className="flex gap-2 py-px">
                  <span className="shrink-0 text-zinc-600">{formatClock(entry.timestamp)}</span>
                  <span
                    className={cn(
                      "shrink-0 uppercase",
                      entry.stream === "stderr" ? "text-rose-400/80" : "text-zinc-500",
                    )}
                  >
                    {entry.stream}
                  </span>
                  <span className="whitespace-pre-wrap break-words text-zinc-300">{entry.text}</span>
                </div>
              ))
            ) : (
              <div className="py-12 text-center text-muted-foreground">No log output.</div>
            )}
          </div>
        </DialogContent>
      </Dialog>
    </div>
  );
}
