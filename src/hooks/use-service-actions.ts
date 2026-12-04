import { useCallback } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { api, errorMessage } from "@/lib/ipc";
import { queryKeys } from "@/lib/query-client";
import { copiesText, serviceTitle } from "@/lib/format";
import { useSettings } from "@/hooks/use-data";
import { useUiStore } from "@/stores/ui-store";
import { toast } from "@/stores/toast-store";
import type { DiscoveredService } from "@/lib/types";

export function useOpenDashboard(): (service: DiscoveredService) => void {
  const { data: settings } = useSettings();
  const openDashboard = useUiStore((state) => state.openDashboard);

  return useCallback(
    (service: DiscoveredService) => {
      if (!service.url) {
        toast({
          title: "No web dashboard",
          description: `${serviceTitle(service)} is a ${service.kind.replace("-", " ")} and has no HTTP interface.`,
          tone: "warning",
        });
        return;
      }
      const maxTabs = settings?.dashboardMaxTabs ?? 10;
      const id = openDashboard({
        url: service.url,
        serviceId: service.id,
        title: service.customLabel || service.title || service.name,
        maxTabs,
      });
      if (!id) {
        toast({
          title: "Dashboard tab limit reached",
          description: `Close a dashboard tab or raise the limit in Settings (currently ${maxTabs}).`,
          tone: "warning",
        });
      }
    },
    [openDashboard, settings?.dashboardMaxTabs],
  );
}

export function useCopyText(): (value: string, label?: string) => void {
  return useCallback((value: string, label = "Copied to clipboard") => {
    void copiesText(value)
      .then(() => toast({ title: label, description: value, tone: "success" }))
      .catch(() => toast({ title: "Clipboard unavailable", tone: "error" }));
  }, []);
}

export function useToggleFavorite(): (service: DiscoveredService) => void {
  const queryClient = useQueryClient();
  return useCallback(
    (service: DiscoveredService) => {
      void api
        .setMetadata({
          fingerprint: service.fingerprint,
          favorite: !service.favorite,
          customLabel: service.customLabel,
        })
        .then(() => {
          void queryClient.invalidateQueries({ queryKey: queryKeys.discovery });
        })
        .catch((error: unknown) => {
          toast({
            title: "Could not update favorite",
            description: errorMessage(error),
            tone: "error",
          });
        });
    },
    [queryClient],
  );
}

export async function openExternalUrl(url: string): Promise<void> {
  try {
    await api.openExternal(url);
  } catch (error) {
    toast({ title: "Could not open browser", description: errorMessage(error), tone: "error" });
  }
}
