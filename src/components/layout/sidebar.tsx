import { useCallback, useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  Activity,
  Boxes,
  Cable,
  ChevronLeft,
  ChevronRight,
  CircleDot,
  Container,
  LayoutDashboard,
  Play,
  ScrollText,
  Settings2,
  X,
} from "lucide-react";
import { Brand } from "@/components/brand";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useAppInfo, useDiscovery, useManagedServices, useProviders } from "@/hooks/use-data";
import { api } from "@/lib/ipc";
import { queryKeys } from "@/lib/query-client";
import { cn } from "@/lib/utils";
import { useUiStore, type Page } from "@/stores/ui-store";
import { toast } from "@/stores/toast-store";

const navigation: Array<{
  page: Page;
  label: string;
  icon: typeof LayoutDashboard;
  shortcut?: string;
}> = [
  { page: "overview", label: "Overview", icon: LayoutDashboard, shortcut: "1" },
  { page: "services", label: "Services", icon: Boxes, shortcut: "2" },
  { page: "ports", label: "Ports", icon: Cable, shortcut: "3" },
  { page: "processes", label: "Processes", icon: Activity, shortcut: "4" },
  { page: "managed", label: "Managed", icon: Play, shortcut: "5" },
  { page: "runtimes", label: "Runtimes", icon: Container, shortcut: "6" },
  { page: "logs", label: "Logs", icon: ScrollText, shortcut: "7" },
];

function NavButton({
  active,
  collapsed,
  label,
  shortcut,
  count,
  alert,
  onClick,
  children,
}: {
  active: boolean;
  collapsed: boolean;
  label: string;
  shortcut?: string;
  count?: number;
  alert?: boolean;
  onClick: () => void;
  children: React.ReactNode;
}) {
  const button = (
    <button
      type="button"
      onClick={onClick}
      aria-current={active ? "page" : undefined}
      className={cn(
        "group relative flex h-8 w-full items-center gap-2.5 rounded-md px-2.5 text-[12.5px] font-medium transition-colors",
        active
          ? "bg-accent text-foreground"
          : "text-muted-foreground hover:bg-accent/50 hover:text-foreground",
        collapsed && "justify-center px-0",
      )}
    >
      {active ? (
        <span className="absolute left-0 top-1/2 h-3.5 w-[2px] -translate-y-1/2 rounded-full bg-primary" />
      ) : null}
      <span className={cn("shrink-0 [&_svg]:size-[15px]", active && "text-primary")}>
        {children}
      </span>
      {!collapsed ? (
        <>
          <span className="truncate">{label}</span>
          <span className="ml-auto flex items-center gap-1">
            {alert ? (
              <span className="h-1.5 w-1.5 rounded-full bg-amber-400" aria-label="attention" />
            ) : null}
            {count != null && count > 0 ? (
              <span className="rounded bg-background/60 px-1.5 py-0.5 font-mono text-[9.5px] text-muted-foreground">
                {count}
              </span>
            ) : null}
            {shortcut ? (
              <span className="hidden font-mono text-[9px] text-muted-foreground/40 group-hover:inline">
                {shortcut}
              </span>
            ) : null}
          </span>
        </>
      ) : null}
    </button>
  );

  if (!collapsed) return button;
  return (
    <Tooltip>
      <TooltipTrigger asChild>{button}</TooltipTrigger>
      <TooltipContent side="right">
        {label}
        {shortcut ? <span className="ml-1.5 text-muted-foreground">Ctrl+{shortcut}</span> : null}
      </TooltipContent>
    </Tooltip>
  );
}

export function Sidebar() {
  const {
    page,
    sidebarCollapsed,
    sidebarWidth,
    activeTabId,
    tabs,
    setPage,
    setSidebarCollapsed,
    setSidebarWidth,
    activateTab,
    closeTab,
  } = useUiStore();
  const { data: discovery } = useDiscovery();
  const { data: managed } = useManagedServices();
  const { data: providers } = useProviders();
  const { data: appInfo } = useAppInfo();
  const queryClient = useQueryClient();
  const [dragging, setDragging] = useState(false);
  const saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const persistWidth = useCallback(
    (width: number) => {
      const settings = queryClient.getQueryData(queryKeys.settings);
      if (!settings || typeof settings !== "object") return;
      const updated = { ...(settings as object), sidebarWidth: width };
      void api
        .updateSettings(updated as never)
        .then((next) => queryClient.setQueryData(queryKeys.settings, next))
        .catch((error: unknown) => {
          toast({
            title: "Sidebar width not saved",
            description: error instanceof Error ? error.message : undefined,
            tone: "error",
          });
        });
    },
    [queryClient],
  );

  const startResize = (event: React.PointerEvent<HTMLDivElement>) => {
    if (sidebarCollapsed) return;
    event.preventDefault();
    const startX = event.clientX;
    const startWidth = sidebarWidth;
    setDragging(true);
    const onMove = (moveEvent: PointerEvent) => {
      const next = Math.min(330, Math.max(208, startWidth + moveEvent.clientX - startX));
      setSidebarWidth(next);
    };
    const onUp = (upEvent: PointerEvent) => {
      setDragging(false);
      const next = Math.min(330, Math.max(208, startWidth + upEvent.clientX - startX));
      setSidebarWidth(next);
      if (saveTimer.current) clearTimeout(saveTimer.current);
      saveTimer.current = setTimeout(() => persistWidth(next), 250);
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  useEffect(
    () => () => {
      if (saveTimer.current) clearTimeout(saveTimer.current);
    },
    [],
  );

  const stats = discovery?.stats;
  const runningManaged = managed?.filter((item) => item.runtime.state === "running").length ?? 0;
  const conflicts = discovery?.conflicts.length ?? 0;
  const width = sidebarCollapsed ? 64 : sidebarWidth;
  const availableProviders = providers?.filter((provider) => provider.available) ?? [];

  return (
    <aside
      className="relative z-20 flex shrink-0 flex-col border-r border-border/70 bg-card/35 backdrop-blur-xl"
      style={{ width }}
    >
      <div
        className={cn(
          "flex h-14 items-center border-b border-border/60",
          sidebarCollapsed ? "justify-center px-2" : "justify-between pl-4 pr-3",
        )}
      >
        <Brand collapsed={sidebarCollapsed} />
        {!sidebarCollapsed ? (
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Collapse sidebar"
            onClick={() => setSidebarCollapsed(true)}
          >
            <ChevronLeft className="h-3.5 w-3.5" />
          </Button>
        ) : null}
      </div>

      <div className="flex-1 overflow-y-auto overflow-x-hidden px-2 py-3 scrollbar-thin">
        {!sidebarCollapsed ? (
          <div className="px-2 pb-1.5 text-[9.5px] font-semibold uppercase tracking-[0.14em] text-muted-foreground/70">
            Workspace
          </div>
        ) : null}
        <nav className="flex flex-col gap-0.5" aria-label="Primary">
          {navigation.map((item) => {
            const Icon = item.icon;
            const active = !activeTabId && page === item.page;
            return (
              <NavButton
                key={item.page}
                active={active}
                collapsed={sidebarCollapsed}
                label={item.label}
                shortcut={item.shortcut}
                count={
                  item.page === "services"
                    ? stats?.totalServices
                    : item.page === "managed"
                      ? runningManaged
                      : undefined
                }
                alert={item.page === "ports" && conflicts > 0}
                onClick={() => setPage(item.page)}
              >
                <Icon />
              </NavButton>
            );
          })}
        </nav>

        {tabs.length > 0 && !sidebarCollapsed ? (
          <div className="mt-5">
            <div className="flex items-center justify-between px-2 pb-1.5">
              <span className="text-[9.5px] font-semibold uppercase tracking-[0.14em] text-muted-foreground/70">
                Dashboards
              </span>
              <span className="font-mono text-[9px] text-muted-foreground/50">{tabs.length}</span>
            </div>
            <div className="flex flex-col gap-0.5">
              {tabs.map((tab) => (
                <div
                  key={tab.id}
                  className={cn(
                    "group flex h-7 items-center gap-1 rounded-md pr-1 transition-colors",
                    activeTabId === tab.id
                      ? "bg-accent text-foreground"
                      : "text-muted-foreground hover:bg-accent/50",
                  )}
                >
                  <button
                    type="button"
                    onClick={() => activateTab(tab.id)}
                    className="flex min-w-0 flex-1 items-center gap-2 px-2 text-left text-xs"
                    title={tab.url}
                  >
                    <CircleDot className="h-2.5 w-2.5 shrink-0 text-emerald-400/80" />
                    <span className="truncate">{tab.title || tab.url}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      void api.closeDashboard(tab.label).catch(() => undefined);
                      closeTab(tab.id);
                    }}
                    aria-label={`Close ${tab.title || tab.url}`}
                    className="rounded p-0.5 text-muted-foreground/40 opacity-0 hover:bg-background/60 hover:text-foreground group-hover:opacity-100"
                  >
                    <X className="h-3 w-3" />
                  </button>
                </div>
              ))}
            </div>
          </div>
        ) : null}
      </div>

      <div className="border-t border-border/60 p-2">
        <div className={cn("mb-1", sidebarCollapsed && "flex justify-center")}>
          {!sidebarCollapsed ? (
            <div className="rounded-md border border-border/60 bg-background/30 px-2 py-1.5">
              <div className="flex items-center justify-between text-[10px] text-muted-foreground">
                <span>Providers</span>
                <span className="font-mono">
                  {availableProviders.length}/{providers?.length ?? 0}
                </span>
              </div>
              <div className="mt-1 flex flex-wrap gap-1">
                {(providers ?? []).map((provider) => (
                  <span
                    key={provider.id}
                    title={`${provider.name}: ${provider.detail ?? (provider.available ? "ready" : "unavailable")}`}
                    className="inline-flex items-center gap-1 rounded bg-muted/60 px-1.5 py-0.5 text-[9px] text-muted-foreground"
                  >
                    <span
                      className={cn(
                        "h-1 w-1 rounded-full",
                        provider.available ? "bg-emerald-400" : "bg-zinc-600",
                      )}
                    />
                    {provider.name}
                  </span>
                ))}
              </div>
            </div>
          ) : (
            <span
              title={`${availableProviders.length} providers available`}
              className="flex h-6 w-6 items-center justify-center rounded-full border border-border/60 text-emerald-400"
            >
              <span className="h-1.5 w-1.5 rounded-full bg-emerald-400" />
            </span>
          )}
        </div>
        <div className={cn("flex items-center", sidebarCollapsed ? "justify-center" : "gap-1")}>
          {sidebarCollapsed ? (
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Expand sidebar"
              onClick={() => setSidebarCollapsed(false)}
            >
              <ChevronRight className="h-3.5 w-3.5" />
            </Button>
          ) : (
            <>
              <button
                type="button"
                onClick={() => setPage("settings")}
                className="flex min-w-0 flex-1 items-center gap-2 rounded px-2 py-1 text-left text-[10px] text-muted-foreground hover:text-foreground"
              >
                <Settings2 className="h-3 w-3" />
                <span className="truncate">v{appInfo?.version ?? "0.1.0"}</span>
                <span className="ml-auto rounded border border-border/60 px-1 py-px font-mono text-[8.5px] uppercase tracking-wide">
                  {appInfo?.buildProfile ?? "release"}
                </span>
              </button>
            </>
          )}
        </div>
      </div>

      {!sidebarCollapsed ? (
        <div
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize sidebar"
          onPointerDown={startResize}
          className={cn(
            "absolute -right-1 top-0 z-30 h-full w-2 cursor-col-resize transition-colors hover:bg-primary/20",
            dragging && "bg-primary/30",
          )}
        />
      ) : null}
    </aside>
  );
}
