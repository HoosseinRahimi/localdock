import { useEffect, useMemo, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  ArrowDownToLine,
  Copy,
  FileText,
  Pause,
  Play,
  Search,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react";
import { PageHeader } from "@/components/layout/page-header";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input, Select } from "@/components/ui/input";
import { EmptyState } from "@/components/ui/misc";
import { api, errorMessage, onManagedLog } from "@/lib/ipc";
import { queryKeys } from "@/lib/query-client";
import { copiesText, formatClock } from "@/lib/format";
import { cn } from "@/lib/utils";
import { useManagedServices } from "@/hooks/use-data";
import { useUiStore } from "@/stores/ui-store";
import { toast } from "@/stores/toast-store";
import type { ManagedLogEvent } from "@/lib/types";

const MAX_ENTRIES = 2000;

export function LogsPage() {
  const { data: services } = useManagedServices();
  const selected = useUiStore((state) => state.logsServiceId);
  const setSelected = useUiStore((state) => state.setLogsService);
  const paused = useUiStore((state) => state.logsPaused);
  const setPaused = useUiStore((state) => state.setLogsPaused);
  const setPage = useUiStore((state) => state.setPage);
  const queryClient = useQueryClient();
  const [entries, setEntries] = useState<ManagedLogEvent[]>([]);
  const [query, setQuery] = useState("");
  const [stream, setStream] = useState("all");
  const [autoScroll, setAutoScroll] = useState(true);
  const [loading, setLoading] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);
  const pausedRef = useRef(paused);
  const pendingRef = useRef<ManagedLogEvent[]>([]);
  pausedRef.current = paused;

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    const load = async () => {
      try {
        if (selected === "all") {
          const all = await api.allManagedLogs(300);
          if (!cancelled) setEntries(all.slice(-MAX_ENTRIES));
        } else {
          const logs = await api.managedLogs(selected, 800);
          const service = services?.find((entry) => entry.definition.id === selected);
          if (!cancelled) {
            setEntries(
              logs.entries.map((entry) => ({
                serviceId: selected,
                serviceName: service?.definition.name ?? selected,
                entry,
              })),
            );
          }
        }
      } catch (error) {
        if (!cancelled) {
          toast({ title: "Could not load logs", description: errorMessage(error), tone: "error" });
        }
      } finally {
        if (!cancelled) setLoading(false);
      }
    };
    void load();
    return () => {
      cancelled = true;
    };
  }, [selected, services]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void onManagedLog((event) => {
      if (disposed) return;
      if (selected !== "all" && event.serviceId !== selected) return;
      if (pausedRef.current) {
        pendingRef.current.push(event);
        return;
      }
      setEntries((current) => [...current, event].slice(-MAX_ENTRIES));
    })
      .then((dispose) => {
        if (disposed) dispose();
        else unlisten = dispose;
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [selected]);

  useEffect(() => {
    if (!paused && pendingRef.current.length) {
      const pending = pendingRef.current;
      pendingRef.current = [];
      setEntries((current) => [...current, ...pending].slice(-MAX_ENTRIES));
    }
  }, [paused]);

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return entries.filter((event) => {
      if (stream !== "all" && event.entry.stream !== stream) return false;
      if (!needle) return true;
      return event.entry.text.toLowerCase().includes(needle);
    });
  }, [entries, query, stream]);

  useEffect(() => {
    if (!autoScroll || paused) return;
    const element = scrollRef.current;
    if (element) element.scrollTop = element.scrollHeight;
  }, [filtered.length, autoScroll, paused]);

  const clear = async () => {
    try {
      if (selected === "all") {
        await Promise.all(
          (services ?? []).map((entry) =>
            api.clearManagedLogs(entry.definition.id).catch(() => undefined),
          ),
        );
      } else {
        await api.clearManagedLogs(selected);
      }
      setEntries([]);
      pendingRef.current = [];
      toast({ title: "Log buffer cleared", tone: "success" });
      void queryClient.invalidateQueries({ queryKey: queryKeys.managed });
    } catch (error) {
      toast({ title: "Clear failed", description: errorMessage(error), tone: "error" });
    }
  };

  const exportLogs = async () => {
    try {
      if (selected === "all") {
        const chunks = await Promise.all(
          (services ?? []).map(async (entry) => {
            const text = await api.exportManagedLogs(entry.definition.id);
            return `===== ${entry.definition.name} =====\n${text}`;
          }),
        );
        await copiesText(chunks.join("\n\n"));
      } else {
        await copiesText(await api.exportManagedLogs(selected));
      }
      toast({
        title: "Logs copied to the clipboard",
        description: "Persisted log files, including lines older than the visible buffer.",
        tone: "success",
      });
    } catch (error) {
      toast({ title: "Export failed", description: errorMessage(error), tone: "error" });
    }
  };

  const streams = Array.from(new Set(entries.map((event) => event.entry.stream)));
  const currentService = services?.find((entry) => entry.definition.id === selected);
  const hasServices = (services?.length ?? 0) > 0;

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        title="Logs"
        description={
          selected === "all"
            ? `${filtered.length} buffered lines · all managed services`
            : `${filtered.length} lines · ${currentService?.definition.name ?? "service"}`
        }
        actions={
          <>
            <Badge variant="outline" className="h-6 gap-1">
              <ShieldCheck className="h-2.5 w-2.5 text-emerald-400" /> secrets redacted
            </Badge>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => setPaused(!paused)}
              className={cn(paused && "border-amber-400/30 text-amber-300")}
            >
              {paused ? <Play className="h-3.5 w-3.5" /> : <Pause className="h-3.5 w-3.5" />}
              {paused ? "Resume" : "Pause"}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => void exportLogs()}
              disabled={(services?.length ?? 0) === 0}
            >
              <Copy className="h-3.5 w-3.5" /> Export
            </Button>
            <Button variant="ghost" size="sm" onClick={() => void clear()}>
              <Trash2 className="h-3.5 w-3.5" /> Clear
            </Button>
          </>
        }
      />

      <div className="flex flex-wrap items-center gap-2 border-b border-border/60 bg-card/20 px-5 py-2.5">
        <Select
          value={selected}
          onChange={(event) => setSelected(event.target.value)}
          className="w-[220px]"
          aria-label="Select managed service"
        >
          <option value="all">All managed services</option>
          {(services ?? []).map((service) => (
            <option key={service.definition.id} value={service.definition.id}>
              {service.definition.name}
            </option>
          ))}
        </Select>

        <div className="relative min-w-[200px] max-w-sm flex-1">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground/60" />
          <Input
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="Filter log output…"
            className="pl-8 pr-8"
          />
          {query ? (
            <button
              type="button"
              aria-label="Clear filter"
              onClick={() => setQuery("")}
              className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-muted-foreground hover:text-foreground"
            >
              <X className="h-3 w-3" />
            </button>
          ) : null}
        </div>

        <Select
          value={stream}
          onChange={(event) => setStream(event.target.value)}
          className="w-[120px]"
          aria-label="Filter stream"
        >
          <option value="all">All streams</option>
          {streams.map((entry) => (
            <option key={entry} value={entry}>
              {entry}
            </option>
          ))}
        </Select>

        <Button
          size="sm"
          variant={autoScroll ? "secondary" : "ghost"}
          onClick={() => setAutoScroll((current) => !current)}
        >
          <ArrowDownToLine className="h-3 w-3" /> Auto-scroll
        </Button>

        <span className="ml-auto flex items-center gap-1.5 text-[9.5px] text-muted-foreground">
          <span
            className={cn(
              "h-1.5 w-1.5 rounded-full",
              paused ? "bg-amber-400" : "animate-pulse bg-emerald-400",
            )}
          />
          {paused ? "paused" : "live"}
          {paused && pendingRef.current.length ? ` · ${pendingRef.current.length} buffered` : ""}
        </span>
      </div>

      <div className="min-h-0 flex-1 p-3">
        {!hasServices ? (
          <EmptyState
            icon={<FileText />}
            title="No managed services to log"
            description="Register a managed service to capture its stdout, stderr, and LocalDock lifecycle messages here."
            action={<Button size="sm" onClick={() => setPage("managed")}>Open managed services</Button>}
          />
        ) : loading ? (
          <div className="flex h-full items-center justify-center rounded-xl border border-border/70 bg-[#09090c] text-xs text-muted-foreground">
            Loading log buffer…
          </div>
        ) : (
          <div className="flex h-full flex-col overflow-hidden rounded-xl border border-border/70 bg-[#08080b]">
            <div
              ref={scrollRef}
              className="min-h-0 flex-1 overflow-y-auto p-2 font-mono text-[10.5px] leading-[1.65] scrollbar-thin"
            >
              {filtered.length === 0 ? (
                <div className="flex h-full flex-col items-center justify-center gap-1 text-center text-[11px] text-muted-foreground/60">
                  <FileText className="h-4 w-4" />
                  {entries.length === 0
                    ? "No output yet. Start a managed service to stream logs."
                    : "No lines match this filter."}
                </div>
              ) : (
                filtered.map((event) => (
                  <div
                    key={`${event.serviceId}-${event.entry.seq}`}
                    className="group flex gap-2 rounded px-1.5 py-px hover:bg-white/[0.03]"
                  >
                    <span className="w-[58px] shrink-0 text-right text-[9px] text-zinc-600">
                      {formatClock(event.entry.timestamp)}
                    </span>
                    <span
                      className={cn(
                        "w-[74px] shrink-0 truncate text-[9px]",
                        event.entry.stream === "stderr"
                          ? "text-rose-400/80"
                          : event.entry.stream === "system"
                            ? "text-violet-400/80"
                            : "text-zinc-500",
                      )}
                      title={event.entry.stream}
                    >
                      {event.serviceName}
                    </span>
                    <span
                      className={cn(
                        "w-[42px] shrink-0 uppercase text-[8.5px]",
                        event.entry.stream === "stderr"
                          ? "text-rose-500/70"
                          : event.entry.stream === "system"
                            ? "text-violet-500/70"
                            : "text-zinc-600",
                      )}
                    >
                      {event.entry.stream}
                    </span>
                    <span
                      className={cn(
                        "min-w-0 flex-1 whitespace-pre-wrap break-words",
                        event.entry.stream === "stderr" ? "text-rose-100/80" : "text-zinc-300",
                      )}
                    >
                      {event.entry.text}
                    </span>
                  </div>
                ))
              )}
            </div>
            <div className="flex h-6 shrink-0 items-center justify-between border-t border-white/[0.06] bg-black/30 px-2.5 text-[9px] text-zinc-600">
              <span>
                {filtered.length} / {entries.length} lines · buffer limit {MAX_ENTRIES}
              </span>
              <span>stdout · stderr · system</span>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
