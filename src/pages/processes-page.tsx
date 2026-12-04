import { useMemo, useState } from "react";
import {
  Activity,
  ChevronDown,
  Cpu,
  FolderOpen,
  LockKeyhole,
  Play,
  Search,
  Server,
  ShieldAlert,
  X,
} from "lucide-react";
import { PageHeader } from "@/components/layout/page-header";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input, Select } from "@/components/ui/input";
import { EmptyState, Skeleton } from "@/components/ui/misc";
import { ProcessDetailDialog } from "@/components/processes/process-detail-dialog";
import { useProcesses } from "@/hooks/use-data";
import { formatBytes, formatPercent } from "@/lib/format";
import { api, errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { useUiStore } from "@/stores/ui-store";
import { toast } from "@/stores/toast-store";
import type { DiscoveredService, ProcessInfo } from "@/lib/types";

type SortKey = "cpu" | "memory" | "name" | "pid" | "ports";

export function ProcessesPage() {
  const { data: processes, isLoading, error } = useProcesses();
  const [query, setQuery] = useState("");
  const [listeningOnly, setListeningOnly] = useState(false);
  const [managedOnly, setManagedOnly] = useState(false);
  const [sort, setSort] = useState<SortKey>("cpu");
  const [selectedPid, setSelectedPid] = useState<number | null>(null);
  const setServiceDetail = useUiStore((state) => state.setServiceDetail);

  const all = processes ?? [];
  const listeningCount = all.filter((process) => process.listeningPorts.length > 0).length;
  const managedCount = all.filter((process) => process.managedServiceId).length;
  const restricted = all.filter((process) => process.access !== "full").length;

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return all
      .filter((process) => {
        if (listeningOnly && process.listeningPorts.length === 0) return false;
        if (managedOnly && !process.managedServiceId) return false;
        if (!needle) return true;
        return [
          process.name,
          String(process.pid),
          process.exePath ?? "",
          process.commandLine ?? "",
          process.listeningPorts.join(" "),
        ]
          .join(" ")
          .toLowerCase()
          .includes(needle);
      })
      .sort((a, b) => {
        switch (sort) {
          case "name":
            return a.name.localeCompare(b.name);
          case "pid":
            return a.pid - b.pid;
          case "ports":
            return b.listeningPorts.length - a.listeningPorts.length;
          case "memory":
            return b.memoryBytes - a.memoryBytes;
          case "cpu":
          default:
            return b.cpuPercent - a.cpuPercent;
        }
      });
  }, [all, query, listeningOnly, managedOnly, sort]);

  const reveal = async (process: ProcessInfo) => {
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

  const inspectService = (service: DiscoveredService) => setServiceDetail(service.id);

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        title="Process explorer"
        description={`${all.length} processes sampled · ${listeningCount} own TCP listeners · ${managedCount} managed`}
        actions={
          <>
            <Badge variant="outline" className="h-6 gap-1">
              <Cpu className="h-2.5 w-2.5" /> {formatPercent(
                all.reduce((sum, process) => sum + process.cpuPercent, 0),
              )}{" "}
              total
            </Badge>
            <Badge variant={restricted ? "warning" : "success"} className="h-6 gap-1">
              <ShieldAlert className="h-2.5 w-2.5" />
              {restricted} restricted
            </Badge>
          </>
        }
      />

      <div className="flex flex-wrap items-center gap-2 border-b border-border/60 bg-card/20 px-5 py-2.5">
        <div className="relative min-w-[220px] max-w-sm flex-1">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground/60" />
          <Input
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="Search process, PID, path, port…"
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

        <Button
          size="sm"
          variant={listeningOnly ? "default" : "outline"}
          onClick={() => setListeningOnly((current) => !current)}
        >
          <Server className="h-3 w-3" /> Listening
        </Button>
        <Button
          size="sm"
          variant={managedOnly ? "default" : "outline"}
          onClick={() => setManagedOnly((current) => !current)}
        >
          <Play className="h-3 w-3" /> Managed
        </Button>

        <Select
          value={sort}
          onChange={(event) => setSort(event.target.value as SortKey)}
          className="w-[130px]"
          aria-label="Sort processes"
        >
          <option value="cpu">Top CPU</option>
          <option value="memory">Top memory</option>
          <option value="ports">Most listeners</option>
          <option value="name">Name</option>
          <option value="pid">PID</option>
        </Select>

        <span className="ml-auto text-[10px] text-muted-foreground">{filtered.length} shown</span>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto scrollbar-thin">
        <div className="p-5">
          {isLoading ? (
            <Skeleton className="h-[380px] rounded-xl" />
          ) : error ? (
            <EmptyState
              icon={<ShieldAlert />}
              title="Process snapshot unavailable"
              description={errorMessage(error)}
            />
          ) : filtered.length === 0 ? (
            <EmptyState
              icon={<Activity />}
              title="No matching processes"
              description="Adjust the filters to see more of the sampled process universe."
            />
          ) : (
            <div className="overflow-hidden rounded-xl border border-border/80 bg-card/60">
              <table className="w-full text-left">
                <thead>
                  <tr className="border-b border-border/70 text-[9px] uppercase tracking-[0.12em] text-muted-foreground/70">
                    <th className="px-3 py-2 font-medium">Process</th>
                    <th className="px-3 py-2 font-medium">PID</th>
                    <th className="px-3 py-2 font-medium">CPU</th>
                    <th className="px-3 py-2 font-medium">Memory</th>
                    <th className="px-3 py-2 font-medium">Listeners</th>
                    <th className="px-3 py-2 font-medium">Access</th>
                    <th className="px-3 py-2 font-medium">Flags</th>
                    <th className="w-16 px-3 py-2 font-medium" />
                  </tr>
                </thead>
                <tbody>
                  {filtered.map((process) => (
                    <tr
                      key={process.pid}
                      onClick={() => setSelectedPid(process.pid)}
                      className="group cursor-pointer border-b border-border/40 last:border-b-0 hover:bg-accent/35"
                    >
                      <td className="max-w-[320px] px-3 py-2">
                        <div className="flex items-center gap-2">
                          <div
                            className={cn(
                              "flex h-6 w-6 shrink-0 items-center justify-center rounded border",
                              process.listeningPorts.length
                                ? "border-sky-400/20 bg-sky-400/10 text-sky-300"
                                : "border-border bg-muted/40 text-muted-foreground",
                            )}
                          >
                            <Activity className="h-3 w-3" />
                          </div>
                          <div className="min-w-0">
                            <div className="truncate text-[11.5px] font-medium">{process.name}</div>
                            <div className="mono truncate text-[9px] text-muted-foreground">
                              {process.exePath ?? "path unavailable"}
                            </div>
                          </div>
                        </div>
                      </td>
                      <td className="mono px-3 py-2 text-[10.5px] text-muted-foreground">
                        {process.pid}
                      </td>
                      <td className="px-3 py-2">
                        <div className="flex items-center gap-1.5">
                          <span className="mono w-9 text-[10px]">
                            {process.cpuPercent.toFixed(1)}%
                          </span>
                          <div className="h-1 w-10 overflow-hidden rounded-full bg-muted">
                            <div
                              className="h-full rounded-full bg-emerald-400/70"
                              style={{ width: `${Math.min(100, process.cpuPercent)}%` }}
                            />
                          </div>
                        </div>
                      </td>
                      <td className="px-3 py-2">
                        <div className="mono text-[10px]">{formatBytes(process.memoryBytes)}</div>
                        <div className="h-1 w-16 overflow-hidden rounded-full bg-muted">
                          <div
                            className="h-full rounded-full bg-violet-400/60"
                            style={{
                              width: `${Math.min(100, (process.memoryBytes / (1024 * 1024 * 1024)) * 40)}%`,
                            }}
                          />
                        </div>
                      </td>
                      <td className="px-3 py-2">
                        {process.listeningPorts.length ? (
                          <div className="flex max-w-[140px] flex-wrap gap-0.5">
                            {process.listeningPorts.slice(0, 4).map((port) => (
                              <span
                                key={port}
                                className="mono rounded border border-border/60 bg-background/40 px-1 text-[9px]"
                              >
                                :{port}
                              </span>
                            ))}
                            {process.listeningPorts.length > 4 ? (
                              <span className="text-[9px] text-muted-foreground">
                                +{process.listeningPorts.length - 4}
                              </span>
                            ) : null}
                          </div>
                        ) : (
                          <span className="text-[9.5px] text-muted-foreground/50">—</span>
                        )}
                      </td>
                      <td className="px-3 py-2">
                        <span
                          className={cn(
                            "text-[9.5px]",
                            process.access === "full"
                              ? "text-emerald-300/80"
                              : process.access === "limited"
                                ? "text-amber-300/80"
                                : "text-rose-300/80",
                          )}
                        >
                          {process.access}
                        </span>
                      </td>
                      <td className="px-3 py-2">
                        <div className="flex items-center gap-1">
                          {process.managedServiceId ? (
                            <Badge variant="success" className="px-1.5 py-0 text-[8.5px]">
                              managed
                            </Badge>
                          ) : null}
                          {process.isCritical ? (
                            <LockKeyhole className="h-3 w-3 text-rose-400/80" />
                          ) : null}
                        </div>
                      </td>
                      <td className="px-3 py-2">
                        <div className="flex items-center justify-end gap-0.5 opacity-0 group-hover:opacity-100">
                          <Button
                            variant="ghost"
                            size="icon-sm"
                            aria-label="Show in Explorer"
                            onClick={(event) => {
                              event.stopPropagation();
                              void reveal(process);
                            }}
                          >
                            <FolderOpen className="h-3 w-3" />
                          </Button>
                          <ChevronDown className="h-3 w-3 text-muted-foreground" />
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          <p className="mt-3 text-[9.5px] text-muted-foreground">
            Resource sampling uses sysinfo. Processes with restricted access expose less metadata,
            but LocalDock never requests elevation.
          </p>
        </div>
      </div>

      <ProcessDetailDialog
        pid={selectedPid}
        onOpenChange={(open) => {
          if (!open) setSelectedPid(null);
        }}
        onInspectService={inspectService}
      />
    </div>
  );
}
