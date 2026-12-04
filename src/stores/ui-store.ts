import { create } from "zustand";
import { persist } from "zustand/middleware";
import { defaultFilters, type ServiceFilters } from "@/lib/format";
import type { DashboardBounds } from "@/lib/types";

export type Page =
  | "overview"
  | "services"
  | "ports"
  | "processes"
  | "managed"
  | "runtimes"
  | "logs"
  | "settings";

export interface DashboardTab {
  id: string;
  label: string;
  url: string;
  serviceId: string | null;
  title: string | null;
  loading: boolean;
}

interface UiState {
  page: Page;
  sidebarCollapsed: boolean;
  sidebarWidth: number;
  paletteOpen: boolean;
  tabs: DashboardTab[];
  activeTabId: string | null;
  serviceDetailId: string | null;
  filters: ServiceFilters;
  viewMode: "cards" | "list";
  logsServiceId: "all" | string;
  logsPaused: boolean;
  setPage: (page: Page) => void;
  setSidebarCollapsed: (collapsed: boolean) => void;
  setSidebarWidth: (width: number) => void;
  setPaletteOpen: (open: boolean) => void;
  setServiceDetail: (id: string | null) => void;
  setFilters: (patch: Partial<ServiceFilters>) => void;
  resetFilters: (showUnknown: boolean) => void;
  setViewMode: (mode: "cards" | "list") => void;
  setLogsService: (id: "all" | string) => void;
  setLogsPaused: (paused: boolean) => void;
  openDashboard: (input: {
    url: string;
    serviceId: string | null;
    title: string | null;
    maxTabs: number;
  }) => string | null;
  activateTab: (id: string) => void;
  closeTab: (id: string) => void;
  updateTab: (id: string, patch: Partial<DashboardTab>) => void;
  closeAllTabs: () => void;
  clearTabs: () => void;
}

function tabId(): string {
  const random = Math.random().toString(36).slice(2, 9);
  return `dash-${random}`;
}

export const useUiStore = create<UiState>()(
  persist(
    (set, get) => ({
      page: "overview",
      sidebarCollapsed: false,
      sidebarWidth: 232,
      paletteOpen: false,
      tabs: [],
      activeTabId: null,
      serviceDetailId: null,
      filters: defaultFilters(true),
      viewMode: "cards",
      logsServiceId: "all",
      logsPaused: false,
      setPage: (page) => set({ page, activeTabId: null, serviceDetailId: null }),
      setSidebarCollapsed: (sidebarCollapsed) => set({ sidebarCollapsed }),
      setSidebarWidth: (sidebarWidth) => set({ sidebarWidth }),
      setPaletteOpen: (paletteOpen) => set({ paletteOpen }),
      setServiceDetail: (serviceDetailId) => set({ serviceDetailId }),
      setFilters: (patch) => set({ filters: { ...get().filters, ...patch } }),
      resetFilters: (showUnknown) => set({ filters: defaultFilters(showUnknown) }),
      setViewMode: (viewMode) => set({ viewMode }),
      setLogsService: (logsServiceId) => set({ logsServiceId }),
      setLogsPaused: (logsPaused) => set({ logsPaused }),
      openDashboard: ({ url, serviceId, title, maxTabs }) => {
        const state = get();
        const existing = state.tabs.find(
          (tab) => tab.url === url || (serviceId && tab.serviceId === serviceId),
        );
        if (existing) {
          set({ activeTabId: existing.id, paletteOpen: false });
          return existing.id;
        }
        if (state.tabs.length >= maxTabs) {
          return null;
        }
        const id = tabId();
        const tab: DashboardTab = {
          id,
          label: id,
          url,
          serviceId,
          title,
          loading: true,
        };
        set({ tabs: [...state.tabs, tab], activeTabId: id, paletteOpen: false });
        return id;
      },
      activateTab: (activeTabId) => set({ activeTabId }),
      closeTab: (id) => {
        const state = get();
        const index = state.tabs.findIndex((tab) => tab.id === id);
        const tabs = state.tabs.filter((tab) => tab.id !== id);
        let activeTabId = state.activeTabId;
        if (activeTabId === id) {
          const next = tabs[index] ?? tabs[index - 1] ?? null;
          activeTabId = next?.id ?? null;
        }
        set({ tabs, activeTabId });
      },
      updateTab: (id, patch) =>
        set({
          tabs: get().tabs.map((tab) => (tab.id === id ? { ...tab, ...patch } : tab)),
        }),
      closeAllTabs: () => set({ tabs: [], activeTabId: null }),
      clearTabs: () => set({ tabs: [], activeTabId: null }),
    }),
    {
      name: "localdock.ui.v1",
      partialize: (state) => ({
        sidebarCollapsed: state.sidebarCollapsed,
        sidebarWidth: state.sidebarWidth,
        tabs: state.tabs.map((tab) => ({ ...tab, loading: true })),
        // The active tab must survive a shell reload: without it the dashboard
        // host never mounts, so leftover native WebView2 surfaces are never
        // reconciled and keep painting above the HTML shell.
        activeTabId: state.activeTabId,
        viewMode: state.viewMode,
      }),
    },
  ),
);

export function dashboardBoundsFromElement(element: HTMLElement): DashboardBounds {
  const rect = element.getBoundingClientRect();
  return {
    x: Math.round(rect.left),
    y: Math.round(rect.top),
    width: Math.max(1, Math.round(rect.width)),
    height: Math.max(1, Math.round(rect.height)),
  };
}
