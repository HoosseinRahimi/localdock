import { lazy, Suspense, useEffect } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { TooltipProvider } from "@/components/ui/tooltip";
import { ErrorBoundary } from "@/components/error-boundary";
import { Sidebar } from "@/components/layout/sidebar";
import { OfflineBanner, TopBar } from "@/components/layout/top-bar";
import { StatusBar } from "@/components/layout/status-bar";
import { Toaster } from "@/components/layout/toaster";
import { CommandPalette } from "@/components/command-palette";
import { DashboardHost } from "@/components/dashboard/dashboard-host";
import { ServiceDetailDialog } from "@/components/services/service-detail-dialog";
import { OverviewPage } from "@/pages/overview-page";
import { useDiscovery } from "@/hooks/use-data";
import { useRuntimeBridge, useThemeSync } from "@/hooks/use-runtime-bridge";
import { api, isTauriRuntime } from "@/lib/ipc";
import { queryClient } from "@/lib/query-client";
import { useUiStore } from "@/stores/ui-store";
import type { Page } from "@/stores/ui-store";

const ServicesPage = lazy(() => import("@/pages/services-page").then((m) => ({ default: m.ServicesPage })));
const PortsPage = lazy(() => import("@/pages/ports-page").then((m) => ({ default: m.PortsPage })));
const ProcessesPage = lazy(() => import("@/pages/processes-page").then((m) => ({ default: m.ProcessesPage })));
const ManagedPage = lazy(() => import("@/pages/managed-page").then((m) => ({ default: m.ManagedPage })));
const RuntimesPage = lazy(() => import("@/pages/runtimes-page").then((m) => ({ default: m.RuntimesPage })));
const LogsPage = lazy(() => import("@/pages/logs-page").then((m) => ({ default: m.LogsPage })));
const SettingsPage = lazy(() => import("@/pages/settings-page").then((m) => ({ default: m.SettingsPage })));

const pages: Record<Page, React.ComponentType> = {
  overview: OverviewPage,
  services: ServicesPage,
  ports: PortsPage,
  processes: ProcessesPage,
  managed: ManagedPage,
  runtimes: RuntimesPage,
  logs: LogsPage,
  settings: SettingsPage,
};

const shortcutPages: Page[] = [
  "overview",
  "services",
  "ports",
  "processes",
  "managed",
  "runtimes",
  "logs",
  "settings",
];

function Shell() {
  const page = useUiStore((state) => state.page);
  const activeTabId = useUiStore((state) => state.activeTabId);
  const serviceDetailId = useUiStore((state) => state.serviceDetailId);
  const setPage = useUiStore((state) => state.setPage);
  const setServiceDetail = useUiStore((state) => state.setServiceDetail);
  const { data: discovery } = useDiscovery();
  useRuntimeBridge();
  useThemeSync();

  // Keep the native preview hidden while a modal is open; child WebView2
  // surfaces always paint above HTML and cannot be z-ordered.
  useEffect(() => {
    if (!serviceDetailId) return;
    const label = useUiStore.getState().tabs.find(
      (tab) => tab.id === useUiStore.getState().activeTabId,
    )?.label;
    if (label) void api.setDashboardVisible(label, false).catch(() => undefined);
  }, [serviceDetailId]);

  // Close a detail dialog whose service disappeared between refreshes.
  useEffect(() => {
    if (!serviceDetailId || !discovery) return;
    if (!discovery.services.some((service) => service.id === serviceDetailId)) {
      setServiceDetail(null);
    }
  }, [discovery, serviceDetailId, setServiceDetail]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      const editing =
        target?.tagName === "INPUT" ||
        target?.tagName === "TEXTAREA" ||
        target?.isContentEditable === true;

      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        const store = useUiStore.getState();
        store.setPaletteOpen(!store.paletteOpen);
        return;
      }

      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "w") {
        const store = useUiStore.getState();
        const tab = store.tabs.find((entry) => entry.id === store.activeTabId);
        if (tab) {
          event.preventDefault();
          void api.closeDashboard(tab.label).catch(() => undefined);
          store.closeTab(tab.id);
        }
        return;
      }

      if (editing) return;

      if (event.ctrlKey || event.metaKey || event.altKey) {
        const digit = Number(event.key);
        if (digit >= 1 && digit <= shortcutPages.length) {
          event.preventDefault();
          setPage(shortcutPages[digit - 1]);
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [setPage]);

  const CurrentPage = pages[page];
  const detailService =
    discovery?.services.find((service) => service.id === serviceDetailId) ?? null;
  const backendMissing = !isTauriRuntime();

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-background text-foreground">
      <Sidebar />
      <div className="flex min-w-0 flex-1 flex-col">
        <TopBar />
        {backendMissing ? <OfflineBanner /> : null}
        <main className="relative flex min-h-0 flex-1 flex-col">
          {activeTabId ? (
            <DashboardHost />
          ) : (
            <Suspense fallback={<div role="status" className="p-6 text-sm text-muted-foreground">Loading…</div>}>
              <CurrentPage />
            </Suspense>
          )}
        </main>
        <StatusBar />
      </div>

      <ServiceDetailDialog
        service={detailService}
        open={Boolean(detailService)}
        onOpenChange={(open) => {
          if (!open) setServiceDetail(null);
        }}
      />
      <CommandPalette />
      <Toaster />
    </div>
  );
}

export default function App() {
  return (
    <ErrorBoundary>
      <QueryClientProvider client={queryClient}>
        <TooltipProvider delayDuration={180} skipDelayDuration={80}>
          <Shell />
        </TooltipProvider>
      </QueryClientProvider>
    </ErrorBoundary>
  );
}
