import { useEffect } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  onDiscoveryUpdated,
  onManagedUpdated,
  onRefreshRequested,
  onSettingsUpdated,
} from "@/lib/ipc";
import { queryKeys } from "@/lib/query-client";
import { useSettings } from "@/hooks/use-data";
import type { DiscoverySnapshot, ManagedService, Settings } from "@/lib/types";

/**
 * Bridges native events into the React Query cache. Every listener is optional:
 * in browser preview no Tauri runtime exists, so subscriptions fail and the
 * regular polling fallback remains active.
 */
export function useRuntimeBridge(): void {
  const client = useQueryClient();

  useEffect(() => {
    const disposers: Array<() => void> = [];
    let disposed = false;

    void onDiscoveryUpdated((event) => {
      if (disposed) return;
      client.setQueryData<DiscoverySnapshot>(queryKeys.discovery, event.snapshot);
      client.setQueryData(queryKeys.providers, event.snapshot.providers);
      client.setQueryData(queryKeys.processes, (current: unknown) => current);
    })
      .then((unlisten) => {
        if (disposed) unlisten();
        else disposers.push(unlisten);
      })
      .catch(() => undefined);

    void onManagedUpdated((services: ManagedService[]) => {
      if (disposed) return;
      client.setQueryData(queryKeys.managed, services);
      void client.invalidateQueries({ queryKey: queryKeys.discovery });
    })
      .then((unlisten) => {
        if (disposed) unlisten();
        else disposers.push(unlisten);
      })
      .catch(() => undefined);

    void onSettingsUpdated((settings: Settings) => {
      if (disposed) return;
      client.setQueryData(queryKeys.settings, settings);
    })
      .then((unlisten) => {
        if (disposed) unlisten();
        else disposers.push(unlisten);
      })
      .catch(() => undefined);

    void onRefreshRequested(() => {
      void client.invalidateQueries({ queryKey: queryKeys.discovery });
      void client.invalidateQueries({ queryKey: queryKeys.processes });
      void client.invalidateQueries({ queryKey: queryKeys.managed });
    })
      .then((unlisten) => {
        if (disposed) unlisten();
        else disposers.push(unlisten);
      })
      .catch(() => undefined);

    return () => {
      disposed = true;
      disposers.forEach((dispose) => dispose());
    };
  }, [client]);
}

export function useThemeSync(): void {
  const { data: settings } = useSettings();

  useEffect(() => {
    const root = document.documentElement;
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      const mode = settings?.theme ?? "dark";
      const dark = mode === "dark" || (mode === "system" && media.matches);
      root.classList.toggle("dark", dark);
      root.style.colorScheme = dark ? "dark" : "light";
    };
    apply();
    if (settings?.theme === "system" || !settings) {
      media.addEventListener("change", apply);
      return () => media.removeEventListener("change", apply);
    }
    return undefined;
  }, [settings?.theme]);
}
