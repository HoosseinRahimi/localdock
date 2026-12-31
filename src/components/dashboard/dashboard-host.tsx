import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  ExternalLink,
  Globe2,
  Copy,
  Loader2,
  Minus,
  Plus,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { api, errorMessage } from "@/lib/ipc";
import { copiesText } from "@/lib/format";
import { cn } from "@/lib/utils";
import { dashboardBoundsFromElement, useUiStore } from "@/stores/ui-store";
import { toast } from "@/stores/toast-store";
import { openExternalUrl } from "@/hooks/use-service-actions";
import { useSettings } from "@/hooks/use-data";

export function DashboardHost() {
  const {
    tabs,
    activeTabId,
    paletteOpen,
    serviceDetailId,
    activateTab,
    closeTab,
    closeAllTabs,
    updateTab,
  } = useUiStore();
  const { data: settings } = useSettings();
  const activeTab = tabs.find((tab) => tab.id === activeTabId) ?? null;
  const targetRef = useRef<HTMLDivElement>(null);
  const createdRef = useRef<Set<string>>(new Set());
  const visibleRef = useRef<string | null>(null);
  const rafRef = useRef<number | null>(null);
  const [address, setAddress] = useState(activeTab?.url ?? "");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [zoom, setZoom] = useState(1);

  // Each child webview keeps its own zoom; normalize on tab switch so the
  // toolbar percentage and the rendered page always agree.
  useEffect(() => {
    setZoom(1);
    if (activeTabId) {
      void api.setDashboardZoom(activeTabId, 1).catch(() => undefined);
    }
  }, [activeTabId]);

  const hide = useCallback((label: string | null) => {
    if (!label) return;
    void api.setDashboardVisible(label, false).catch(() => undefined);
    if (visibleRef.current === label) visibleRef.current = null;
  }, []);

  const applyBounds = useCallback((label: string) => {
    const element = targetRef.current;
    if (!element) return;
    const bounds = dashboardBoundsFromElement(element);
    if (bounds.width < 2 || bounds.height < 2) return;
    void api.setDashboardBounds(label, bounds).catch(() => undefined);
  }, []);

  const createSession = useCallback(
    async (tabId: string) => {
      const tab = useUiStore.getState().tabs.find((entry) => entry.id === tabId);
      if (!tab) return;
      const element = targetRef.current;
      if (!element) return;
      const bounds = dashboardBoundsFromElement(element);
      if (bounds.width < 2 || bounds.height < 2) return;
      setError(null);
      setBusy(true);
      updateTab(tabId, { loading: true });
      try {
        await api.openDashboard(tab.label, tab.url, bounds);
        createdRef.current.add(tabId);
        updateTab(tabId, { loading: false, title: tab.title ?? new URL(tab.url).hostname });
        if (useUiStore.getState().activeTabId === tabId && !useUiStore.getState().paletteOpen) {
          visibleRef.current = tabId;
        }
      } catch (openError) {
        setError(errorMessage(openError));
        updateTab(tabId, { loading: false });
      } finally {
        setBusy(false);
      }
    },
    [updateTab],
  );

  // Close sessions that are not represented in the persisted tab set. This
  // prevents orphaned native webviews from covering the shell after a reload.
  useEffect(() => {
    const valid = new Set(useUiStore.getState().tabs.map((tab) => tab.label));
    void api
      .dashboardSessions()
      .then((sessions) => {
        for (const session of sessions) {
          if (!valid.has(session.label)) {
            void api.closeDashboard(session.label).catch(() => undefined);
          } else {
            createdRef.current.add(session.label);
          }
        }
      })
      .catch(() => undefined);
    return () => {
      for (const label of createdRef.current) {
        hide(label);
      }
    };
  }, [hide]);

  // Keep the address bar in sync with the active tab.
  useEffect(() => {
    setAddress(activeTab?.url ?? "");
    setError(null);
  }, [activeTab?.id, activeTab?.url]);

  // Show exactly one native surface. Child webviews always paint above HTML, so
  // hiding on page change is mandatory rather than cosmetic.
  useEffect(() => {
    const previous = visibleRef.current;
    if (previous && previous !== activeTabId) hide(previous);
    if (!activeTabId) return;
    if (paletteOpen || serviceDetailId) {
      hide(activeTabId);
      return;
    }
    if (createdRef.current.has(activeTabId)) {
      const element = targetRef.current;
      if (!element) return;
      const bounds = dashboardBoundsFromElement(element);
      if (bounds.width < 2 || bounds.height < 2) return;
      void api
        .setDashboardBounds(activeTabId, bounds)
        .then(() => api.setDashboardVisible(activeTabId, true))
        .then(() => {
          visibleRef.current = activeTabId;
        })
        .catch((showError) => setError(errorMessage(showError)));
    } else {
      void createSession(activeTabId);
    }
    return () => {
      if (visibleRef.current === activeTabId) hide(activeTabId);
    };
  }, [activeTabId, paletteOpen, serviceDetailId, createSession, hide]);

  // Native bounds must track layout continuously. ResizeObserver covers the
  // window, sidebar drag, status bar, and page chrome changes at once.
  useLayoutEffect(() => {
    const element = targetRef.current;
    if (!element) return;
    const update = () => {
      if (rafRef.current) cancelAnimationFrame(rafRef.current);
      rafRef.current = requestAnimationFrame(() => {
        rafRef.current = null;
        const tabId = useUiStore.getState().activeTabId;
        const state = useUiStore.getState();
        if (!tabId || !createdRef.current.has(tabId) || state.paletteOpen || state.serviceDetailId) {
          return;
        }
        applyBounds(tabId);
      });
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    window.addEventListener("resize", update);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", update);
      if (rafRef.current) cancelAnimationFrame(rafRef.current);
    };
  }, [applyBounds, activeTabId, paletteOpen]);

  const reload = async () => {
    if (!activeTab) return;
    try {
      await api.reloadDashboard(activeTab.label);
    } catch (reloadError) {
      toast({ title: "Reload failed", description: errorMessage(reloadError), tone: "error" });
    }
  };

  const navigate = async () => {
    if (!activeTab) return;
    try {
      const session = await api.navigateDashboard(activeTab.label, address.trim());
      updateTab(activeTab.id, { url: session.url, title: null, loading: false });
      toast({ title: "Dashboard navigated", description: session.url, tone: "success" });
    } catch (navigationError) {
      toast({
        title: "Navigation blocked",
        description: errorMessage(navigationError),
        tone: "error",
      });
      setAddress(activeTab.url);
    }
  };

  const history = async (direction: "back" | "forward") => {
    if (!activeTab) return;
    try {
      await api.dashboardHistory(activeTab.label, direction);
    } catch (historyError) {
      toast({ title: "History unavailable", description: errorMessage(historyError), tone: "warning" });
    }
  };

  const changeZoom = async (delta: number) => {
    if (!activeTab) return;
    const next = Math.min(3, Math.max(0.5, Math.round((zoom + delta) * 10) / 10));
    if (next === zoom) return;
    try {
      await api.setDashboardZoom(activeTab.label, next);
      setZoom(next);
    } catch (zoomError) {
      toast({ title: "Zoom failed", description: errorMessage(zoomError), tone: "error" });
    }
  };

  const close = async (id: string) => {
    const tab = tabs.find((entry) => entry.id === id);
    if (tab) {
      try {
        await api.closeDashboard(tab.label);
      } catch {
        /* tab may never have been created */
      }
      createdRef.current.delete(id);
      if (visibleRef.current === id) visibleRef.current = null;
    }
    closeTab(id);
  };

  const closeAll = async () => {
    await Promise.all(
      tabs.map((tab) => api.closeDashboard(tab.label).catch(() => undefined)),
    );
    createdRef.current.clear();
    visibleRef.current = null;
    closeAllTabs();
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col bg-background">
      <div className="flex h-9 shrink-0 items-stretch border-b border-border/60 bg-card/40">
        <div className="flex min-w-0 flex-1 items-stretch overflow-x-auto scrollbar-thin">
          {tabs.map((tab) => (
            <div
              key={tab.id}
              className={cn(
                "group flex max-w-[230px] min-w-[140px] items-center gap-1.5 border-r border-border/50 px-2.5 text-[11px] transition-colors",
                activeTabId === tab.id
                  ? "bg-background text-foreground shadow-[inset_0_1px_0_0_hsl(var(--primary)/0.45)]"
                  : "text-muted-foreground hover:bg-accent/40",
              )}
            >
              <button
                type="button"
                onClick={() => activateTab(tab.id)}
                className="flex min-w-0 flex-1 items-center gap-1.5 text-left"
                title={tab.url}
              >
                {tab.loading ? (
                  <Loader2 className="h-3 w-3 shrink-0 animate-spin text-primary" />
                ) : (
                  <Globe2 className="h-3 w-3 shrink-0 opacity-60" />
                )}
                <span className="truncate">{tab.title || tab.url}</span>
              </button>
              <button
                type="button"
                aria-label="Close dashboard tab"
                onClick={() => void close(tab.id)}
                className="rounded p-0.5 opacity-0 hover:bg-accent hover:text-foreground group-hover:opacity-100"
              >
                <X className="h-3 w-3" />
              </button>
            </div>
          ))}
          <div className="flex items-center px-2">
            <Tooltip>
              <TooltipTrigger asChild>
                <Button variant="ghost" size="icon-sm" onClick={() => void closeAll()}>
                  <X className="h-3 w-3" />
                </Button>
              </TooltipTrigger>
              <TooltipContent>Close all dashboard tabs</TooltipContent>
            </Tooltip>
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-1 border-l border-border/60 px-2">
          <ShieldCheck className="h-3 w-3 text-emerald-400/70" />
          <span className="text-[9px] text-muted-foreground">isolated session</span>
        </div>
      </div>

      <div className="flex h-10 shrink-0 items-center gap-1 border-b border-border/60 bg-background/60 px-2">
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Back"
          onClick={() => void history("back")}
        >
          <ArrowLeft className="h-3.5 w-3.5" />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Forward"
          onClick={() => void history("forward")}
        >
          <ArrowRight className="h-3.5 w-3.5" />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Reload dashboard"
          onClick={() => void reload()}
        >
          <RefreshCw className={cn("h-3.5 w-3.5", busy && "animate-spin")} />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Zoom out"
          onClick={() => void changeZoom(-0.1)}
        >
          <Minus className="h-3.5 w-3.5" />
        </Button>
        <span className="w-9 shrink-0 text-center font-mono text-[9.5px] text-muted-foreground">
          {Math.round(zoom * 100)}%
        </span>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Zoom in"
          onClick={() => void changeZoom(0.1)}
        >
          <Plus className="h-3.5 w-3.5" />
        </Button>
        <form
          className="min-w-0 flex-1"
          onSubmit={(event) => {
            event.preventDefault();
            void navigate();
          }}
        >
          <div className="relative">
            <Globe2 className="pointer-events-none absolute left-2 top-1/2 h-3 w-3 -translate-y-1/2 text-muted-foreground/60" />
            <Input
              value={address}
              onChange={(event) => setAddress(event.target.value)}
              spellCheck={false}
              className="mono h-7 pl-7 text-[11px]"
              aria-label="Dashboard URL"
            />
          </div>
        </form>
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Go"
              onClick={() => void navigate()}
            >
              <RotateCcw className="h-3 w-3 -rotate-90" />
            </Button>
          </TooltipTrigger>
          <TooltipContent>Navigate within the origin policy</TooltipContent>
        </Tooltip>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Copy URL"
          onClick={() => {
            if (!activeTab) return;
            void copiesText(activeTab.url)
              .then(() => toast({ title: "Dashboard URL copied", tone: "success" }))
              .catch(() => toast({ title: "Clipboard unavailable", tone: "error" }));
          }}
        >
          <Copy className="h-3 w-3" />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Open in external browser"
          onClick={() => activeTab && void openExternalUrl(activeTab.url)}
        >
          <ExternalLink className="h-3.5 w-3.5" />
        </Button>
      </div>

      <div className="relative min-h-0 flex-1 bg-[#0b0b0e]">
        <div ref={targetRef} className="absolute inset-0" />
        {error ? (
          <div className="absolute inset-0 z-10 flex flex-col items-center justify-center gap-3 bg-background p-8 text-center">
            <div className="flex h-10 w-10 items-center justify-center rounded-full border border-rose-400/25 bg-rose-400/10 text-rose-300">
              <ShieldCheck className="h-4 w-4" />
            </div>
            <div className="max-w-md space-y-1">
              <p className="text-sm font-medium">Dashboard could not be embedded</p>
              <p className="text-xs leading-relaxed text-muted-foreground">{error}</p>
            </div>
            <div className="flex gap-2">
              <Button size="sm" onClick={() => activeTab && void createSession(activeTab.id)}>
                Retry
              </Button>
              <Button
                size="sm"
                variant="secondary"
                onClick={() => activeTab && void openExternalUrl(activeTab.url)}
              >
                Open externally
              </Button>
            </div>
          </div>
        ) : null}
        {!error && activeTab?.loading ? (
          <div className="pointer-events-none absolute inset-0 flex items-center justify-center bg-background/40">
            <div className="flex items-center gap-2 rounded-md border border-border bg-card px-3 py-1.5 text-[11px] text-muted-foreground shadow-lg">
              <Loader2 className="h-3 w-3 animate-spin" />
              Starting isolated WebView2 session…
            </div>
          </div>
        ) : null}
      </div>

      <div className="flex h-6 shrink-0 items-center justify-between border-t border-border/60 bg-card/40 px-3 text-[9px] text-muted-foreground">
        <span className="truncate">{activeTab?.url}</span>
        <span className="flex items-center gap-1">
          <ShieldCheck className="h-2.5 w-2.5 text-emerald-400/60" />
          no LocalDock capabilities granted
          {settings ? ` · max ${settings.dashboardMaxTabs} tabs` : ""}
        </span>
      </div>
    </div>
  );
}
