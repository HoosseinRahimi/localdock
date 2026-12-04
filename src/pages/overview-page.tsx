import {
  Activity,
  AlertTriangle,
  ArrowRight,
  Boxes,
  Cable,
  CircleDot,
  Cpu,
  Globe2,
  Play,
  RefreshCw,
  Server,
  ShieldCheck,
  Sparkles,
} from "lucide-react";
import { PageHeader } from "@/components/layout/page-header";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState, Skeleton } from "@/components/ui/misc";
import { ServiceCard } from "@/components/services/service-card";
import { ProviderCard } from "@/components/providers/provider-card";
import {
  formatBytes,
  formatRelativeTime,
  healthMeta,
  serviceTitle,
} from "@/lib/format";
import { cn } from "@/lib/utils";
import {
  useDiscovery,
  useManagedServices,
  useProviders,
  useSettings,
} from "@/hooks/use-data";
import { useOpenDashboard } from "@/hooks/use-service-actions";
import { useUiStore } from "@/stores/ui-store";
import { api, errorMessage } from "@/lib/ipc";
import { toast } from "@/stores/toast-store";
import type { DiscoveredService } from "@/lib/types";
import { useQueryClient } from "@tanstack/react-query";
import { queryKeys } from "@/lib/query-client";
import { useMutation } from "@tanstack/react-query";

export function OverviewPage() {
  const { data: discovery, isLoading, isError, error } = useDiscovery();
  const { data: providers } = useProviders();
  const { data: managed } = useManagedServices();
  const { data: settings } = useSettings();
  const queryClient = useQueryClient();
  const setPage = useUiStore((state) => state.setPage);
  const setServiceDetail = useUiStore((state) => state.setServiceDetail);
  const openDashboard = useOpenDashboard();

  const refresh = useMutation({
    mutationFn: api.refreshDiscovery,
    onSuccess: (snapshot) => {
      queryClient.setQueryData(queryKeys.discovery, snapshot);
      queryClient.setQueryData(queryKeys.providers, snapshot.providers);
    },
    onError: (refreshError) =>
      toast({
        title: "Refresh failed",
        description: errorMessage(refreshError),
        tone: "error",
      }),
  });

  const stats = discovery?.stats;
  const services = discovery?.services ?? [];
  const runningCustom = managed?.filter((entry) => entry.runtime.state === "running") ?? [];
  const unavailableProviders = providers?.filter((provider) => !provider.available) ?? [];

  const featured = [...services]
    .sort((a, b) => {
      if (a.favorite !== b.favorite) return a.favorite ? -1 : 1;
      const webA = a.url ? 1 : 0;
      const webB = b.url ? 1 : 0;
      if (webA !== webB) return webB - webA;
      return a.primaryPort - b.primaryPort;
    })
    .slice(0, 6);

  const unhealthy = services
    .filter((service) => service.health.status === "unhealthy" || service.health.status === "degraded")
    .slice(0, 4);

  const open = (service: DiscoveredService) => openDashboard(service);

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        title="Local runtime"
        description={
          discovery
            ? `Snapshot ${formatRelativeTime(discovery.generatedAt)} · scanned in ${discovery.scanDurationMs}ms`
            : "Discovering localhost listeners…"
        }
        actions={
          <>
            <Button variant="secondary" size="sm" onClick={() => setPage("services")}>
              <Boxes className="h-3.5 w-3.5" />
              All services
            </Button>
            <Button
              size="sm"
              variant="outline"
              onClick={() => refresh.mutate()}
              disabled={refresh.isPending}
            >
              <RefreshCw
                className={cn("h-3.5 w-3.5", refresh.isPending && "animate-spin")}
              />
              Refresh
            </Button>
          </>
        }
      />

      <div className="min-h-0 flex-1 overflow-y-auto scrollbar-thin">
        <div className="mx-auto max-w-[1180px] space-y-4 p-5">
          {isError ? (
            <div className="rounded-xl border border-amber-400/20 bg-amber-400/[0.05] p-4">
              <div className="flex items-center gap-2 text-[13px] font-medium text-amber-200">
                <AlertTriangle className="h-4 w-4" /> Discovery is offline
              </div>
              <p className="mt-1 text-xs text-amber-100/60">
                {errorMessage(error)}. Launch the native LocalDock desktop app to enumerate
                Windows listeners.
              </p>
            </div>
          ) : null}

          <section className="relative overflow-hidden rounded-xl border border-border/80 bg-card/60">
            <div className="pointer-events-none absolute inset-0 subtle-grid opacity-[0.35]" />
            <div className="pointer-events-none absolute -right-20 -top-24 h-64 w-64 rounded-full bg-primary/15 blur-3xl" />
            <div className="pointer-events-none absolute -bottom-24 left-1/3 h-52 w-52 rounded-full bg-cyan-400/[0.07] blur-3xl" />
            <div className="relative flex flex-wrap items-center justify-between gap-6 p-5">
              <div className="min-w-[280px] flex-1">
                <div className="flex items-center gap-1.5 text-[9.5px] font-semibold uppercase tracking-[0.16em] text-primary/90">
                  <Sparkles className="h-3 w-3" />
                  Localhost, under control
                </div>
                <h2 className="mt-2 max-w-xl text-[22px] font-semibold leading-tight tracking-tight">
                  Everything you are running,{" "}
                  <span className="text-gradient">in one dock.</span>
                </h2>
                <p className="mt-2 max-w-lg text-xs leading-relaxed text-muted-foreground">
                  {stats
                    ? `${stats.totalServices} services across ${stats.listenerCount} TCP listeners. ${stats.webDashboards} web dashboards can open in isolated embedded tabs.`
                    : "LocalDock enumerates TCP listeners directly from Windows — no port scanning, no external traffic."}
                </p>
                <div className="mt-3 flex flex-wrap items-center gap-1.5">
                  <Badge variant="outline" className="gap-1">
                    <ShieldCheck className="h-2.5 w-2.5 text-emerald-400" />
                    least privilege
                  </Badge>
                  <Badge variant="outline" className="gap-1">
                    <Globe2 className="h-2.5 w-2.5 text-sky-400" />
                    loopback first
                  </Badge>
                  {settings ? (
                    <Badge variant="outline">
                      refresh {settings.refreshIntervalSeconds}s
                    </Badge>
                  ) : null}
                  {stats?.portConflicts ? (
                    <Badge variant="warning" className="gap-1">
                      <AlertTriangle className="h-2.5 w-2.5" />
                      {stats.portConflicts} conflict{stats.portConflicts === 1 ? "" : "s"}
                    </Badge>
                  ) : null}
                </div>
              </div>

              <div className="grid grid-cols-2 gap-2">
                <HeroMetric
                  label="Services"
                  value={isLoading ? "—" : String(stats?.totalServices ?? 0)}
                  hint={`${stats?.webDashboards ?? 0} web`}
                  icon={Boxes}
                />
                <HeroMetric
                  label="Listeners"
                  value={isLoading ? "—" : String(stats?.listenerCount ?? 0)}
                  hint="TCP endpoints"
                  icon={Cable}
                />
                <HeroMetric
                  label="Memory"
                  value={formatBytes(stats?.servicesMemoryBytes ?? 0)}
                  hint="sampled processes"
                  icon={Cpu}
                />
                <HeroMetric
                  label="Managed"
                  value={`${runningCustom.length}/${managed?.length ?? 0}`}
                  hint="running"
                  icon={Play}
                />
              </div>
            </div>
          </section>

          <section className="grid grid-cols-2 gap-3 lg:grid-cols-4">
            <MetricCard
              label="Web dashboards"
              value={stats?.webDashboards ?? 0}
              detail={`${stats?.httpApis ?? 0} HTTP APIs`}
              icon={Globe2}
              accent="text-sky-300"
            />
            <MetricCard
              label="Dev servers"
              value={stats?.devServers ?? 0}
              detail={`${stats?.databases ?? 0} databases`}
              icon={Activity}
              accent="text-emerald-300"
            />
            <MetricCard
              label="Managed running"
              value={runningCustom.length}
              detail={`${managed?.length ?? 0} registered`}
              icon={Play}
              accent="text-violet-300"
            />
            <MetricCard
              label="Port conflicts"
              value={discovery?.conflicts.length ?? 0}
              detail={`${unhealthy.length} unhealthy services`}
              icon={AlertTriangle}
              accent={(discovery?.conflicts.length ?? 0) > 0 ? "text-amber-300" : "text-zinc-400"}
            />
          </section>

          {discovery?.conflicts.length ? (
            <section className="rounded-xl border border-amber-400/20 bg-amber-400/[0.04] p-3.5">
              <div className="flex items-center justify-between">
                <h3 className="flex items-center gap-1.5 text-[12px] font-semibold text-amber-200">
                  <AlertTriangle className="h-3.5 w-3.5" /> Port conflicts need attention
                </h3>
                <Button variant="ghost" size="sm" onClick={() => setPage("ports")}>
                  Inspect <ArrowRight className="h-3 w-3" />
                </Button>
              </div>
              <div className="mt-2 grid gap-1.5 md:grid-cols-2">
                {discovery.conflicts.slice(0, 4).map((conflict) => (
                  <div
                    key={conflict.id}
                    className="rounded-md border border-amber-400/15 bg-background/30 px-2.5 py-1.5 text-[10.5px]"
                  >
                    <span className="mono font-medium text-amber-200">:{conflict.port}</span>
                    <span className="ml-2 text-muted-foreground">{conflict.message}</span>
                  </div>
                ))}
              </div>
            </section>
          ) : null}

          <div className="grid gap-4 xl:grid-cols-[1.65fr_1fr]">
            <section>
              <SectionTitle
                title="Featured services"
                subtitle="Favorites and web interfaces first"
                action={
                  <Button variant="ghost" size="sm" onClick={() => setPage("services")}>
                    View all <ArrowRight className="h-3 w-3" />
                  </Button>
                }
              />
              {isLoading ? (
                <div className="grid gap-2.5 sm:grid-cols-2">
                  {Array.from({ length: 4 }).map((_, index) => (
                    <Skeleton key={index} className="h-[152px] rounded-xl" />
                  ))}
                </div>
              ) : featured.length ? (
                <div className="grid gap-2.5 sm:grid-cols-2">
                  {featured.map((service) => (
                    <ServiceCard
                      key={service.id}
                      service={service}
                      compact
                      onInspect={(entry) => setServiceDetail(entry.id)}
                      onOpen={open}
                    />
                  ))}
                </div>
              ) : (
                <EmptyState
                  icon={<Server />}
                  title="No localhost services detected"
                  description="Start a dev server, database, or container that listens on TCP and LocalDock will surface it automatically."
                  action={
                    <Button size="sm" variant="secondary" onClick={() => refresh.mutate()}>
                      Scan again
                    </Button>
                  }
                />
              )}
            </section>

            <div className="space-y-4">
              <section>
                <SectionTitle
                  title="Runtimes"
                  subtitle="Optional providers"
                  action={
                    <Button variant="ghost" size="sm" onClick={() => setPage("runtimes")}>
                      Details <ArrowRight className="h-3 w-3" />
                    </Button>
                  }
                />
                <div className="space-y-2">
                  {(providers ?? []).map((provider) => (
                    <ProviderCard key={provider.id} provider={provider} />
                  ))}
                  {!providers ? <Skeleton className="h-[104px] rounded-lg" /> : null}
                </div>
              </section>

              <section>
                <SectionTitle
                  title="Managed activity"
                  subtitle={`${runningCustom.length} running`}
                  action={
                    <Button variant="ghost" size="sm" onClick={() => setPage("managed")}>
                      Manage <ArrowRight className="h-3 w-3" />
                    </Button>
                  }
                />
                <div className="rounded-xl border border-border/70 bg-card/60">
                  {(managed ?? []).length === 0 ? (
                    <div className="px-3 py-6 text-center text-[11px] text-muted-foreground">
                      No managed services yet. Register an executable to control its lifecycle.
                    </div>
                  ) : (
                    (managed ?? []).slice(0, 4).map((entry) => {
                      const health = healthMeta[entry.runtime.health.status];
                      return (
                        <div
                          key={entry.definition.id}
                          className="flex items-center gap-2 border-b border-border/40 px-3 py-2 last:border-b-0"
                        >
                          <span className={cn("h-1.5 w-1.5 rounded-full", health.dot)} />
                          <div className="min-w-0 flex-1">
                            <div className="truncate text-[11px] font-medium">
                              {entry.definition.name}
                            </div>
                            <div className="text-[9px] text-muted-foreground">
                              {entry.runtime.state}
                              {entry.runtime.pid ? ` · PID ${entry.runtime.pid}` : ""}
                            </div>
                          </div>
                          <span className="mono text-[9px] text-muted-foreground">
                            {entry.definition.expectedPort ? `:${entry.definition.expectedPort}` : ""}
                          </span>
                        </div>
                      );
                    })
                  )}
                </div>
              </section>

              {unhealthy.length ? (
                <section>
                  <SectionTitle title="Needs attention" subtitle="Health probes" />
                  <div className="space-y-1.5">
                    {unhealthy.map((service) => {
                      const health = healthMeta[service.health.status];
                      return (
                        <button
                          key={service.id}
                          type="button"
                          onClick={() => setServiceDetail(service.id)}
                          className="flex w-full items-center gap-2 rounded-lg border border-border/60 bg-card/50 px-2.5 py-1.5 text-left hover:bg-accent/40"
                        >
                          <CircleDot className={cn("h-3 w-3", health.text)} />
                          <span className="min-w-0 flex-1 truncate text-[11px]">
                            {serviceTitle(service)}
                          </span>
                          <span className={cn("text-[9px]", health.text)}>{health.label}</span>
                        </button>
                      );
                    })}
                  </div>
                </section>
              ) : null}

              {unavailableProviders.length ? (
                <p className="text-[10px] leading-relaxed text-muted-foreground">
                  Optional providers:{" "}
                  {unavailableProviders.map((provider) => provider.name).join(", ")} unavailable.
                  LocalDock works fully without them.
                </p>
              ) : null}
            </div>
          </div>

          <footer className="flex items-center justify-between border-t border-border/50 pt-3 text-[9.5px] text-muted-foreground">
            <span>
              {stats ? `${stats.unknown} unclassified listeners · ` : ""}
              health probes every {settings?.refreshIntervalSeconds ?? 6}s
            </span>
            <span className="flex items-center gap-1">
              <ShieldCheck className="h-2.5 w-2.5 text-emerald-400/60" />
              No telemetry · no privilege escalation
            </span>
          </footer>
        </div>
      </div>
    </div>
  );
}

function HeroMetric({
  label,
  value,
  hint,
  icon: Icon,
}: {
  label: string;
  value: string;
  hint: string;
  icon: typeof Boxes;
}) {
  return (
    <div className="min-w-[124px] rounded-lg border border-border/60 bg-background/40 px-3 py-2 backdrop-blur-sm">
      <div className="flex items-center justify-between text-[8.5px] uppercase tracking-[0.12em] text-muted-foreground">
        {label}
        <Icon className="h-3 w-3 opacity-50" />
      </div>
      <div className="mt-1 font-mono text-[18px] font-medium leading-none text-foreground">
        {value}
      </div>
      <div className="mt-1 text-[9px] text-muted-foreground/80">{hint}</div>
    </div>
  );
}

function MetricCard({
  label,
  value,
  detail,
  icon: Icon,
  accent,
}: {
  label: string;
  value: number;
  detail: string;
  icon: typeof Activity;
  accent: string;
}) {
  return (
    <div className="rounded-xl border border-border/70 bg-card/60 p-3">
      <div className="flex items-center justify-between">
        <span className="text-[9px] font-medium uppercase tracking-[0.12em] text-muted-foreground">
          {label}
        </span>
        <Icon className={cn("h-3.5 w-3.5", accent)} />
      </div>
      <div className="mt-1 font-mono text-[22px] font-medium leading-none">{value}</div>
      <div className="mt-1 text-[9.5px] text-muted-foreground">{detail}</div>
    </div>
  );
}

function SectionTitle({
  title,
  subtitle,
  action,
}: {
  title: string;
  subtitle?: string;
  action?: React.ReactNode;
}) {
  return (
    <div className="mb-2 flex items-end justify-between gap-2">
      <div>
        <h3 className="text-[12px] font-semibold tracking-tight">{title}</h3>
        {subtitle ? <p className="text-[9.5px] text-muted-foreground">{subtitle}</p> : null}
      </div>
      {action}
    </div>
  );
}
