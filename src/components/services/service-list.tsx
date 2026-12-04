import { ArrowUpRight, ExternalLink, MoreHorizontal, Star } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { ServiceKindIcon } from "@/components/services/service-visuals";
import {
  frameworkLabel,
  healthMeta,
  providerLabel,
  serviceKinds,
  serviceTitle,
} from "@/lib/format";
import { useToggleFavorite, openExternalUrl } from "@/hooks/use-service-actions";
import { cn } from "@/lib/utils";
import type { DiscoveredService } from "@/lib/types";

export function ServiceList({
  services,
  onInspect,
  onOpen,
}: {
  services: DiscoveredService[];
  onInspect: (service: DiscoveredService) => void;
  onOpen: (service: DiscoveredService) => void;
}) {
  const toggleFavorite = useToggleFavorite();

  return (
    <div className="overflow-hidden rounded-xl border border-border/80 bg-card/60">
      <table className="w-full border-collapse text-left">
        <thead>
          <tr className="border-b border-border/70 text-[9.5px] uppercase tracking-[0.12em] text-muted-foreground/70">
            <th className="w-8 px-3 py-2 font-medium" />
            <th className="px-2 py-2 font-medium">Service</th>
            <th className="px-2 py-2 font-medium">Port</th>
            <th className="px-2 py-2 font-medium">Process</th>
            <th className="px-2 py-2 font-medium">Health</th>
            <th className="px-2 py-2 font-medium">Provider</th>
            <th className="px-2 py-2 font-medium">Confidence</th>
            <th className="w-24 px-3 py-2 text-right font-medium">Actions</th>
          </tr>
        </thead>
        <tbody>
          {services.map((service) => {
            const kind = serviceKinds[service.kind];
            const health = healthMeta[service.health.status];
            const framework = frameworkLabel(service.framework);
            return (
              <tr
                key={service.id}
                className="group border-b border-border/40 transition-colors last:border-b-0 hover:bg-accent/35"
              >
                <td className="px-3 py-2">
                  <button
                    type="button"
                    onClick={() => toggleFavorite(service)}
                    aria-label="Toggle favorite"
                    className={cn(
                      "rounded p-0.5 hover:bg-background/60",
                      service.favorite
                        ? "text-amber-300"
                        : "text-muted-foreground/25 hover:text-muted-foreground",
                    )}
                  >
                    <Star className={cn("h-3 w-3", service.favorite && "fill-current")} />
                  </button>
                </td>
                <td className="max-w-[300px] px-2 py-2">
                  <button
                    type="button"
                    onClick={() => onInspect(service)}
                    className="flex min-w-0 items-center gap-2 text-left"
                  >
                    <span
                      className={cn(
                        "flex h-6 w-6 shrink-0 items-center justify-center rounded border",
                        kind.className,
                      )}
                    >
                      <ServiceKindIcon kind={service.kind} className="h-3 w-3" />
                    </span>
                    <span className="min-w-0">
                      <span className="flex items-center gap-1.5">
                        <span className="truncate text-[12px] font-medium">
                          {serviceTitle(service)}
                        </span>
                        {service.warnings.length ? (
                          <span className="h-1 w-1 rounded-full bg-amber-400" />
                        ) : null}
                      </span>
                      <span className="flex items-center gap-1 text-[9.5px] text-muted-foreground">
                        <span className="truncate">{framework ?? kind.label}</span>
                        {service.title && framework ? (
                          <span className="truncate opacity-60">· {service.title}</span>
                        ) : null}
                      </span>
                    </span>
                  </button>
                </td>
                <td className="px-2 py-2">
                  <Badge variant="outline" className="mono border-border/60 text-[9.5px]">
                    :{service.primaryPort}
                  </Badge>
                </td>
                <td className="max-w-[180px] px-2 py-2">
                  <div className="mono truncate text-[10px] text-foreground/80">
                    {service.processName ?? "unknown"}
                  </div>
                  <div className="mono text-[9px] text-muted-foreground">
                    PID {service.pid ?? "—"}
                  </div>
                </td>
                <td className="px-2 py-2">
                  <span className={cn("flex items-center gap-1 text-[10px]", health.text)}>
                    <span className={cn("h-1.5 w-1.5 rounded-full", health.dot)} />
                    {health.label}
                  </span>
                  {service.health.latencyMs != null ? (
                    <span className="mono text-[8.5px] text-muted-foreground/60">
                      {service.health.latencyMs}ms
                    </span>
                  ) : null}
                </td>
                <td className="px-2 py-2 text-[10px] text-muted-foreground">
                  {providerLabel(service.provider)}
                </td>
                <td className="px-2 py-2">
                  <div className="flex items-center gap-1">
                    <div className="h-1 w-10 overflow-hidden rounded-full bg-muted">
                      <div
                        className={cn(
                          "h-full",
                          service.confidence >= 0.75
                            ? "bg-emerald-400"
                            : service.confidence >= 0.5
                              ? "bg-amber-400"
                              : "bg-zinc-500",
                        )}
                        style={{ width: `${Math.round(service.confidence * 100)}%` }}
                      />
                    </div>
                    <span className="mono text-[8.5px] text-muted-foreground">
                      {Math.round(service.confidence * 100)}%
                    </span>
                  </div>
                </td>
                <td className="px-3 py-2">
                  <div className="flex items-center justify-end gap-0.5">
                    {service.url ? (
                      <Button
                        variant="ghost"
                        size="icon-sm"
                        aria-label="Open embedded dashboard"
                        onClick={() => onOpen(service)}
                      >
                        <ArrowUpRight className="h-3 w-3" />
                      </Button>
                    ) : (
                      <Button
                        variant="ghost"
                        size="icon-sm"
                        aria-label="Open URL in browser"
                        disabled
                      >
                        <ExternalLink className="h-3 w-3 opacity-30" />
                      </Button>
                    )}
                    <DropdownMenu>
                      <DropdownMenuTrigger asChild>
                        <Button variant="ghost" size="icon-sm" aria-label="More actions">
                          <MoreHorizontal className="h-3 w-3" />
                        </Button>
                      </DropdownMenuTrigger>
                      <DropdownMenuContent align="end">
                        <DropdownMenuItem onSelect={() => onInspect(service)}>
                          Inspect service
                        </DropdownMenuItem>
                        {service.url ? (
                          <DropdownMenuItem onSelect={() => void openExternalUrl(service.url!)}>
                            Open in browser
                          </DropdownMenuItem>
                        ) : null}
                      </DropdownMenuContent>
                    </DropdownMenu>
                  </div>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
