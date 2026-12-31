import { useEffect, useMemo, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  Activity,
  ArrowRight,
  Boxes,
  Cable,
  Container,
  FileText,
  Globe2,
  LayoutDashboard,
  Play,
  RefreshCw,
  Search,
  Settings2,
  Square,
  Star,
  Terminal,
} from "lucide-react";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { api, errorMessage } from "@/lib/ipc";
import { queryKeys } from "@/lib/query-client";
import { serviceTitle } from "@/lib/format";
import { cn } from "@/lib/utils";
import { useDiscovery, useManagedServices, useSettings } from "@/hooks/use-data";
import { useOpenDashboard } from "@/hooks/use-service-actions";
import { useUiStore, type Page } from "@/stores/ui-store";
import { toast } from "@/stores/toast-store";
import type { DiscoveredService, ManagedService } from "@/lib/types";

interface Command {
  id: string;
  group: string;
  label: string;
  hint?: string;
  icon: typeof Search;
  keywords?: string;
  perform: () => void;
}

const pages: Array<{ page: Page; label: string; icon: typeof Search }> = [
  { page: "overview", label: "Go to Overview", icon: LayoutDashboard },
  { page: "services", label: "Go to Services", icon: Boxes },
  { page: "ports", label: "Go to Ports", icon: Cable },
  { page: "processes", label: "Go to Processes", icon: Activity },
  { page: "managed", label: "Go to Managed services", icon: Play },
  { page: "runtimes", label: "Go to Runtimes", icon: Container },
  { page: "logs", label: "Go to Logs", icon: FileText },
  { page: "settings", label: "Go to Settings", icon: Settings2 },
];

export function CommandPalette() {
  const open = useUiStore((state) => state.paletteOpen);
  const setOpen = useUiStore((state) => state.setPaletteOpen);
  const setPage = useUiStore((state) => state.setPage);
  const setServiceDetail = useUiStore((state) => state.setServiceDetail);
  const setLogsService = useUiStore((state) => state.setLogsService);
  const openDashboard = useOpenDashboard();
  const tabs = useUiStore((state) => state.tabs);
  const activateTab = useUiStore((state) => state.activateTab);
  const activeTabId = useUiStore((state) => state.activeTabId);
  const closeTab = useUiStore((state) => state.closeTab);
  const { data: discovery } = useDiscovery();
  const { data: managed } = useManagedServices();
  const { data: settings } = useSettings();
  const queryClient = useQueryClient();
  const [query, setQuery] = useState("");
  const [activeIndex, setActiveIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (open) {
      setQuery("");
      setActiveIndex(0);
      requestAnimationFrame(() => inputRef.current?.focus());
    }
  }, [open]);

  const refresh = () => {
    void api
      .refreshDiscovery()
      .then((snapshot) => {
        queryClient.setQueryData(queryKeys.discovery, snapshot);
        queryClient.setQueryData(queryKeys.providers, snapshot.providers);
        toast({
          title: "Discovery refreshed",
          description: `${snapshot.services.length} services`,
          tone: "success",
        });
      })
      .catch((error) =>
        toast({ title: "Refresh failed", description: errorMessage(error), tone: "error" }),
      );
  };

  const managedAction = async (service: ManagedService, kind: "start" | "stop") => {
    try {
      if (kind === "start") await api.startManaged(service.definition.id);
      else await api.stopManaged(service.definition.id, false, false);
      void queryClient.invalidateQueries({ queryKey: queryKeys.managed });
      toast({
        title: `${kind === "start" ? "Started" : "Stopped"} ${service.definition.name}`,
        tone: "success",
      });
    } catch (error) {
      toast({
        title: `${kind === "start" ? "Start" : "Stop"} failed`,
        description: errorMessage(error),
        tone: "error",
      });
    }
  };

  const groupAction = async (group: string, kind: "start" | "stop") => {
    try {
      const results =
        kind === "start"
          ? await api.startManagedGroup(group)
          : await api.stopManagedGroup(group);
      const failures = results.filter((result) => !result.ok).length;
      void queryClient.invalidateQueries({ queryKey: queryKeys.managed });
      toast({
        title: `${kind === "start" ? "Started" : "Stopped"} ${
          results.length - failures
        } of ${results.length} in ${group}`,
        tone: failures ? "warning" : "success",
      });
    } catch (error) {
      toast({ title: "Group action failed", description: errorMessage(error), tone: "error" });
    }
  };

  const commands = useMemo<Command[]>(() => {
    const navigation: Command[] = pages.map((entry) => ({
      id: `page-${entry.page}`,
      group: "Navigate",
      label: entry.label,
      icon: entry.icon,
      keywords: `go open ${entry.page}`,
      perform: () => setPage(entry.page),
    }));

    const actions: Command[] = [
      {
        id: "action-refresh",
        group: "Actions",
        label: "Refresh discovery now",
        icon: RefreshCw,
        keywords: "scan reload update",
        perform: refresh,
      },
    ];
    if (activeTabId) {
      const tab = tabs.find((entry) => entry.id === activeTabId);
      actions.push({
        id: "action-close-tab",
        group: "Actions",
        label: `Close dashboard ${tab?.title ?? "tab"}`,
        icon: Square,
        perform: () => {
          if (tab) {
            void api.closeDashboard(tab.label).catch(() => undefined);
            closeTab(tab.id);
          }
        },
      });
    }

    const serviceCommands: Command[] = (discovery?.services ?? []).map(
      (service: DiscoveredService) => ({
        id: `service-${service.id}`,
        group: "Services",
        label: serviceTitle(service),
        hint: `${service.url ? "open dashboard" : "inspect"} · :${service.primaryPort} · ${
          service.processName ?? "unknown"
        }`,
        icon: service.url ? Globe2 : Terminal,
        keywords: [
          service.name,
          service.title ?? "",
          service.processName ?? "",
          service.framework ?? "",
          ...service.ports.map(String),
        ].join(" "),
        perform: () =>
          service.url
            ? openDashboard(service)
            : setServiceDetail(service.id),
      }),
    );

    const managedCommands: Command[] = (managed ?? []).flatMap((service) => {
      const running = service.runtime.state === "running";
      const commandsForService: Command[] = [
        {
          id: `managed-${service.definition.id}`,
          group: "Managed",
          label: `${running ? "Open" : "Start"} ${service.definition.name}`,
          hint: running ? "view lifecycle" : "launch service",
          icon: Play,
          keywords: `${service.definition.name} ${running ? "open" : "start"} managed`,
          perform: () => {
            if (running) {
              setPage("managed");
            } else {
              void managedAction(service, "start");
            }
          },
        },
      ];
      if (running) {
        commandsForService.push({
          id: `managed-stop-${service.definition.id}`,
          group: "Managed",
          label: `Stop ${service.definition.name}`,
          hint: "graceful stop",
          icon: Square,
          keywords: `stop ${service.definition.name} managed`,
          perform: () => void managedAction(service, "stop"),
        });
      }
      commandsForService.push({
        id: `managed-logs-${service.definition.id}`,
        group: "Managed",
        label: `Logs for ${service.definition.name}`,
        icon: FileText,
        keywords: `logs ${service.definition.name} output`,
        perform: () => {
          setLogsService(service.definition.id);
          setPage("logs");
        },
      });
      return commandsForService;
    });

    const groupNames = Array.from(
      new Set(
        (managed ?? [])
          .map((service) => service.definition.group)
          .filter((group): group is string => Boolean(group)),
      ),
    ).sort((a, b) => a.localeCompare(b));

    const groupCommands: Command[] = groupNames.flatMap((group) => [
      {
        id: `group-start-${group}`,
        group: "Groups",
        label: `Start group ${group}`,
        icon: Play,
        keywords: `group start ${group} managed`,
        perform: () => void groupAction(group, "start"),
      },
      {
        id: `group-stop-${group}`,
        group: "Groups",
        label: `Stop group ${group}`,
        icon: Square,
        keywords: `group stop ${group} managed`,
        perform: () => void groupAction(group, "stop"),
      },
    ]);

    const tabCommands: Command[] = tabs.map((tab) => ({
      id: `tab-${tab.id}`,
      group: "Dashboards",
      label: `Switch to ${tab.title || tab.url}`,
      hint: tab.url,
      icon: Globe2,
      keywords: `dashboard ${tab.url}`,
      perform: () => activateTab(tab.id),
    }));

    const extras: Command[] = [
      {
        id: "action-settings",
        group: "Actions",
        label: `Settings · ${settings?.refreshIntervalSeconds ?? 6}s refresh`,
        icon: Settings2,
        keywords: "preferences config",
        perform: () => setPage("settings"),
      },
      {
        id: "action-logs",
        group: "Actions",
        label: "Open all managed logs",
        icon: FileText,
        keywords: "output stdout stderr",
        perform: () => {
          setLogsService("all");
          setPage("logs");
        },
      },
    ];

    return [
      ...navigation,
      ...actions,
      ...serviceCommands,
      ...groupCommands,
      ...managedCommands,
      ...tabCommands,
      ...extras,
    ];
  }, [activeTabId, activateTab, closeTab, discovery, managed, openDashboard, setLogsService, setPage, settings, tabs]);

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) {
      const priority = ["Navigate", "Actions", "Services", "Groups", "Managed", "Dashboards"];
      return [...commands].sort(
        (a, b) => priority.indexOf(a.group) - priority.indexOf(b.group),
      );
    }
    return commands
      .map((command) => {
        const text = `${command.label} ${command.hint ?? ""} ${command.keywords ?? ""}`.toLowerCase();
        const score = text.startsWith(needle) ? 2 : text.includes(needle) ? 1 : 0;
        return { command, score };
      })
      .filter((entry) => entry.score > 0)
      .sort((a, b) => b.score - a.score)
      .map((entry) => entry.command);
  }, [commands, query]);

  const limited = useMemo(() => {
    const counts = new Map<string, number>();
    return filtered.filter((command) => {
      const count = counts.get(command.group) ?? 0;
      const limit = command.group === "Services" ? 8 : command.group === "Managed" ? 8 : 20;
      if (count >= limit) return false;
      counts.set(command.group, count + 1);
      return true;
    });
  }, [filtered]);

  useEffect(() => {
    setActiveIndex(0);
  }, [query]);

  useEffect(() => {
    const element = listRef.current?.querySelector<HTMLElement>(
      `[data-command-index="${activeIndex}"]`,
    );
    element?.scrollIntoView({ block: "nearest" });
  }, [activeIndex]);

  const run = (command: Command) => {
    setOpen(false);
    command.perform();
  };

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setActiveIndex((index) => Math.min(limited.length - 1, index + 1));
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setActiveIndex((index) => Math.max(0, index - 1));
    } else if (event.key === "Enter") {
      event.preventDefault();
      const command = limited[activeIndex];
      if (command) run(command);
    }
  };

  let lastGroup = "";

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent className="max-w-xl gap-0 overflow-hidden p-0" hideClose>
        <DialogTitle className="sr-only">Command palette</DialogTitle>
        <div className="flex items-center gap-2 border-b border-border/70 px-3 py-2.5">
          <Search className="h-4 w-4 shrink-0 text-muted-foreground" />
          <Input
            ref={inputRef}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={onKeyDown}
            placeholder="Search services, dashboards, actions…"
            className="h-7 border-0 bg-transparent px-0 text-[13px] shadow-none focus-visible:ring-0"
            autoComplete="off"
            spellCheck={false}
          />
          <span className="kbd">Esc</span>
        </div>

        <div ref={listRef} className="max-h-[380px] overflow-y-auto p-1.5 scrollbar-thin">
          {limited.length === 0 ? (
            <div className="px-3 py-10 text-center text-xs text-muted-foreground">
              No commands match “{query}”.
            </div>
          ) : (
            limited.map((command, index) => {
              const Icon = command.icon;
              const showGroup = command.group !== lastGroup;
              lastGroup = command.group;
              return (
                <div key={command.id}>
                  {showGroup ? (
                    <div className="px-2 pb-1 pt-2 text-[9px] font-semibold uppercase tracking-[0.14em] text-muted-foreground/60">
                      {command.group}
                    </div>
                  ) : null}
                  <button
                    type="button"
                    data-command-index={index}
                    onMouseEnter={() => setActiveIndex(index)}
                    onClick={() => run(command)}
                    className={cn(
                      "flex w-full items-center gap-2.5 rounded-md px-2 py-1.5 text-left transition-colors",
                      activeIndex === index
                        ? "bg-accent text-foreground"
                        : "text-muted-foreground hover:bg-accent/50",
                    )}
                  >
                    <Icon className="h-3.5 w-3.5 shrink-0 opacity-70" />
                    <span className="min-w-0 flex-1">
                      <span className="block truncate text-[11.5px] font-medium">
                        {command.label}
                      </span>
                      {command.hint ? (
                        <span className="block truncate text-[9px] text-muted-foreground/70">
                          {command.hint}
                        </span>
                      ) : null}
                    </span>
                    {activeIndex === index ? (
                      <ArrowRight className="h-3 w-3 shrink-0 opacity-50" />
                    ) : null}
                  </button>
                </div>
              );
            })
          )}
        </div>

        <div className="flex items-center gap-3 border-t border-border/70 bg-card/40 px-3 py-1.5 text-[9px] text-muted-foreground">
          <span className="flex items-center gap-1">
            <span className="kbd">↑</span>
            <span className="kbd">↓</span> navigate
          </span>
          <span className="flex items-center gap-1">
            <span className="kbd">↵</span> run
          </span>
          <span className="ml-auto flex items-center gap-1">
            <Star className="h-2.5 w-2.5" />
            {discovery?.stats.totalServices ?? 0} services · {managed?.length ?? 0} managed
          </span>
        </div>
      </DialogContent>
    </Dialog>
  );
}
