import { beforeEach, describe, expect, it } from "vitest";
import { useUiStore } from "@/stores/ui-store";

function resetStore() {
  useUiStore.setState({
    page: "overview",
    sidebarCollapsed: false,
    sidebarWidth: 232,
    paletteOpen: false,
    tabs: [],
    activeTabId: null,
    serviceDetailId: null,
    viewMode: "cards",
    logsServiceId: "all",
    logsPaused: false,
  });
}

describe("dashboard tab store", () => {
  beforeEach(resetStore);

  it("opens a dashboard and activates it", () => {
    const id = useUiStore.getState().openDashboard({
      url: "http://127.0.0.1:5173/",
      serviceId: "service-1",
      title: "Vite",
      maxTabs: 5,
    });
    expect(id).toBeTruthy();
    expect(useUiStore.getState().tabs).toHaveLength(1);
    expect(useUiStore.getState().activeTabId).toBe(id);
    expect(useUiStore.getState().paletteOpen).toBe(false);
  });

  it("reuses an existing tab for the same URL", () => {
    const first = useUiStore.getState().openDashboard({
      url: "http://127.0.0.1:5173/",
      serviceId: "service-1",
      title: "Vite",
      maxTabs: 5,
    });
    const second = useUiStore.getState().openDashboard({
      url: "http://127.0.0.1:5173/",
      serviceId: "service-1",
      title: "Vite again",
      maxTabs: 5,
    });
    expect(second).toBe(first);
    expect(useUiStore.getState().tabs).toHaveLength(1);
  });

  it("refuses tabs beyond the configured limit", () => {
    const first = useUiStore.getState().openDashboard({
      url: "http://127.0.0.1:3000/",
      serviceId: "a",
      title: "A",
      maxTabs: 1,
    });
    expect(first).toBeTruthy();
    const second = useUiStore.getState().openDashboard({
      url: "http://127.0.0.1:3001/",
      serviceId: "b",
      title: "B",
      maxTabs: 1,
    });
    expect(second).toBeNull();
    expect(useUiStore.getState().tabs).toHaveLength(1);
  });

  it("moves activation to a neighbour after closing a tab", () => {
    const first = useUiStore
      .getState()
      .openDashboard({ url: "http://127.0.0.1:1/", serviceId: "a", title: "A", maxTabs: 5 });
    const second = useUiStore
      .getState()
      .openDashboard({ url: "http://127.0.0.1:2/", serviceId: "b", title: "B", maxTabs: 5 });
    useUiStore.getState().activateTab(second as string);
    useUiStore.getState().closeTab(second as string);
    expect(useUiStore.getState().activeTabId).toBe(first);
  });

  it("clears dashboard focus when changing page", () => {
    useUiStore
      .getState()
      .openDashboard({ url: "http://127.0.0.1:1/", serviceId: "a", title: "A", maxTabs: 5 });
    useUiStore.getState().setServiceDetail("service-1");
    useUiStore.getState().setPage("settings");
    expect(useUiStore.getState().activeTabId).toBeNull();
    expect(useUiStore.getState().serviceDetailId).toBeNull();
    expect(useUiStore.getState().page).toBe("settings");
  });

  it("restores the active dashboard tab after a shell reload", async () => {
    const id = useUiStore.getState().openDashboard({
      url: "http://127.0.0.1:9/",
      serviceId: "a",
      title: "A",
      maxTabs: 5,
    });
    await useUiStore.persist.rehydrate();
    const persisted = useUiStore.getState();
    expect(persisted.tabs.map((tab) => tab.id)).toContain(id);
    // Without a persisted active tab, DashboardHost never mounts and leftover
    // native surfaces keep painting above the shell.
    expect(persisted.activeTabId).toBe(id);
  });

  it("closes every dashboard tab", () => {
    useUiStore
      .getState()
      .openDashboard({ url: "http://127.0.0.1:1/", serviceId: "a", title: "A", maxTabs: 5 });
    useUiStore.getState().closeAllTabs();
    expect(useUiStore.getState().tabs).toHaveLength(0);
    expect(useUiStore.getState().activeTabId).toBeNull();
  });
});
