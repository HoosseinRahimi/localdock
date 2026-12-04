import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Command, RefreshCw, Search, Settings2, ShieldCheck, WifiOff } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useDiscovery, useSettings } from "@/hooks/use-data";
import { api, errorMessage } from "@/lib/ipc";
import { queryKeys } from "@/lib/query-client";
import { formatRelativeTime } from "@/lib/format";
import { cn } from "@/lib/utils";
import { useUiStore, type Page } from "@/stores/ui-store";
import { toast } from "@/stores/toast-store";
import type { DiscoverySnapshot } from "@/lib/types";

const pageTitles: Record<Page, { title: string; eyebrow: string }> = {
  overview: { title: "Overview", eyebrow: "Local runtime" },
  services: { title: "Services", eyebrow: "Discovered listeners" },
  ports: { title: "Ports", eyebrow: "Bindings & conflicts" },
  processes: { title: "Processes", eyebrow: "Process explorer" },
  managed: { title: "Managed services", eyebrow: "Lifecycle control" },
  runtimes: { title: "Runtimes", eyebrow: "Docker & WSL" },
  logs: { title: "Logs", eyebrow: "Live output" },
  settings: { title: "Settings", eyebrow: "Preferences" },
};

export function TopBar() {
  const { page, activeTabId, setPage, setPaletteOpen } = useUiStore();
  const { data: discovery, isError, isFetching } = useDiscovery();
  const { data: settings } = useSettings();
  const queryClient = useQueryClient();

  const refresh = useMutation({
    mutationFn: api.refreshDiscovery,
    onSuccess: (snapshot: DiscoverySnapshot) => {
      queryClient.setQueryData(queryKeys.discovery, snapshot);
      queryClient.setQueryData(queryKeys.providers, snapshot.providers);
      toast({
        title: "Discovery refreshed",
        description: `${snapshot.services.length} services across ${snapshot.stats.listenerCount} listeners.`,
        tone: "success",
      });
    },
    onError: (error) => {
      toast({ title: "Refresh failed", description: errorMessage(error), tone: "error" });
    },
  });

  const current = pageTitles[page];
  const title = activeTabId ? "Embedded dashboard" : current.title;
  const eyebrow = activeTabId ? "Isolated WebView2 session" : current.eyebrow;
  const interval = settings?.refreshIntervalSeconds ?? 6;

  return (
    <header className="relative z-20 flex h-14 shrink-0 items-center justify-between gap-4 border-b border-border/60 bg-background/50 px-5 backdrop-blur-xl">
      <div className="min-w-0">
        <div className="flex items-center gap-2">
          <span className="text-[9px] font-semibold uppercase tracking-[0.16em] text-muted-foreground/70">
            {eyebrow}
          </span>
          <span
            className={cn(
              "inline-flex items-center gap-1 rounded-full border px-1.5 py-px text-[9px] font-medium",
              isError
                ? "border-amber-400/20 bg-amber-400/10 text-amber-300"
                : "border-emerald-400/15 bg-emerald-400/[0.07] text-emerald-300/90",
            )}
          >
            <span
              className={cn(
                "h-1 w-1 rounded-full",
                isError ? "bg-amber-400" : "animate-pulse bg-emerald-400",
              )}
            />
            {isError ? "offline" : "live"}
          </span>
        </div>
        <h2 className="truncate text-[14px] font-semibold tracking-tight">{title}</h2>
      </div>

      <div className="flex items-center gap-1.5">
        <button
          type="button"
          onClick={() => setPaletteOpen(true)}
          className="group flex h-8 w-[230px] items-center gap-2 rounded-md border border-border/70 bg-card/50 px-2.5 text-left text-xs text-muted-foreground/80 transition-colors hover:border-border hover:bg-accent/50"
        >
          <Search className="h-3.5 w-3.5" />
          <span className="flex-1">Search services and actions…</span>
          <span className="kbd gap-0.5">
            <Command className="h-2.5 w-2.5" />K
          </span>
        </button>

        <div className="mx-1 h-5 w-px bg-border/60" />

        <Tooltip>
          <TooltipTrigger asChild>
            <div className="hidden items-center gap-1.5 rounded-md px-1.5 py-1 text-[10px] text-muted-foreground lg:flex">
              <ShieldCheck className="h-3 w-3 text-emerald-400/80" />
              local-only
            </div>
          </TooltipTrigger>
          <TooltipContent>
            Listeners are discovered locally. The UI never sends service data off-device.
          </TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              variant="ghost"
              size="icon"
              aria-label="Refresh discovery"
              disabled={refresh.isPending}
              onClick={() => refresh.mutate()}
            >
              <RefreshCw className={cn("h-3.5 w-3.5", (refresh.isPending || isFetching) && "animate-spin")} />
            </Button>
          </TooltipTrigger>
          <TooltipContent>
            Refresh now · every {interval}s
            {discovery ? ` · ${formatRelativeTime(discovery.generatedAt)}` : ""}
          </TooltipContent>
        </Tooltip>

        <Button
          variant="ghost"
          size="icon"
          aria-label="Open settings"
          onClick={() => setPage("settings")}
        >
          <Settings2 className="h-3.5 w-3.5" />
        </Button>
      </div>
    </header>
  );
}

export function OfflineBanner() {
  return (
    <div className="flex items-center gap-2 border-b border-amber-400/20 bg-amber-400/[0.06] px-4 py-1.5 text-[11px] text-amber-200/90">
      <WifiOff className="h-3 w-3" />
      Native backend is not reachable. This browser preview cannot enumerate listeners — run the
      LocalDock desktop app for live data.
    </div>
  );
}
