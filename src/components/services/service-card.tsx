import {
  AlertTriangle,
  ArrowUpRight,
  Copy,
  ExternalLink,
  MoreHorizontal,
  Play,
  Star,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { ConfidenceBar, ServiceKindIcon, Sparkline } from "@/components/services/service-visuals";
import {
  frameworkLabel,
  healthMeta,
  providerLabel,
  serviceKinds,
  serviceTitle,
} from "@/lib/format";
import { cn } from "@/lib/utils";
import { useCopyText, useToggleFavorite, openExternalUrl } from "@/hooks/use-service-actions";
import type { DiscoveredService } from "@/lib/types";

export function ServiceCard({
  service,
  compact,
  onInspect,
  onOpen,
}: {
  service: DiscoveredService;
  compact?: boolean;
  onInspect: (service: DiscoveredService) => void;
  onOpen: (service: DiscoveredService) => void;
}) {
  const kind = serviceKinds[service.kind];
  const health = healthMeta[service.health.status];
  const copy = useCopyText();
  const toggleFavorite = useToggleFavorite();
  const framework = frameworkLabel(service.framework);
  const canOpen = Boolean(service.url);

  return (
    <article
      className={cn(
        "group relative flex flex-col overflow-hidden rounded-xl border border-border/80 bg-card/70 transition-all duration-200 hover:border-border hover:bg-card/90 hover:shadow-[0_8px_30px_-12px_rgba(0,0,0,0.55)]",
        compact ? "p-3" : "p-3.5",
      )}
    >
      <div className="absolute inset-x-0 top-0 h-px bg-gradient-to-r from-transparent via-white/[0.06] to-transparent" />
      <div className="flex items-start gap-2.5">
        <div
          className={cn(
            "flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border",
            kind.className,
          )}
        >
          <ServiceKindIcon kind={service.kind} />
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5">
            <h3 className="truncate text-[13px] font-semibold tracking-tight">
              {serviceTitle(service)}
            </h3>
            {service.managedServiceId ? (
              <span title="Managed by LocalDock">
                <Play className="h-2.5 w-2.5 shrink-0 fill-current text-emerald-400/70" />
              </span>
            ) : null}
            {service.warnings.length ? (
              <span title={service.warnings.join("\n")}>
                <AlertTriangle className="h-3 w-3 shrink-0 text-amber-400/90" />
              </span>
            ) : null}
          </div>
          <div className="mt-0.5 flex min-w-0 items-center gap-1.5 text-[10px] text-muted-foreground">
            <span className="truncate">{framework ?? kind.label}</span>
            <span className="text-border">·</span>
            <span className="shrink-0">{providerLabel(service.provider)}</span>
            {service.title && framework ? (
              <>
                <span className="text-border">·</span>
                <span className="truncate text-muted-foreground/70">{service.title}</span>
              </>
            ) : null}
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-0.5">
          <button
            type="button"
            aria-label={service.favorite ? "Remove favorite" : "Add favorite"}
            onClick={() => toggleFavorite(service)}
            className={cn(
              "rounded p-1 transition-colors hover:bg-accent",
              service.favorite
                ? "text-amber-300"
                : "text-muted-foreground/30 opacity-0 group-hover:opacity-100",
            )}
          >
            <Star className={cn("h-3.5 w-3.5", service.favorite && "fill-current")} />
          </button>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button
                variant="ghost"
                size="icon-sm"
                aria-label={`More actions for ${serviceTitle(service)}`}
                className="opacity-60 group-hover:opacity-100"
              >
                <MoreHorizontal className="h-3.5 w-3.5" />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem onSelect={() => onInspect(service)}>Inspect service</DropdownMenuItem>
              {service.url ? (
                <>
                  <DropdownMenuItem onSelect={() => onOpen(service)}>
                    <Play /> Open embedded dashboard
                  </DropdownMenuItem>
                  <DropdownMenuItem onSelect={() => void openExternalUrl(service.url!)}>
                    <ExternalLink /> Open in browser
                  </DropdownMenuItem>
                  <DropdownMenuItem onSelect={() => copy(service.url!, "URL copied")}>
                    <Copy /> Copy URL
                  </DropdownMenuItem>
                </>
              ) : null}
              <DropdownMenuSeparator />
              <DropdownMenuItem
                onSelect={() =>
                  copy(
                    service.pid
                      ? `PID ${service.pid} · ${service.processName ?? "unknown"}`
                      : service.processName ?? "unknown",
                    "Process copied",
                  )
                }
              >
                <Copy /> Copy process info
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </div>

      <button
        type="button"
        onClick={() => onInspect(service)}
        className="mt-2.5 flex min-w-0 items-center gap-1.5 rounded-md border border-border/50 bg-background/30 px-2 py-1 text-left transition-colors hover:border-border hover:bg-background/60"
      >
        <span
          className={cn("h-1.5 w-1.5 shrink-0 rounded-full", health.dot)}
          title={health.label}
        />
        <span className="mono truncate text-[10.5px] text-foreground/85">
          {service.url ?? `localhost:${service.primaryPort}`}
        </span>
        <span className="ml-auto flex shrink-0 items-center gap-1.5">
          {service.health.latencyMs != null ? (
            <span className="mono text-[9px] text-muted-foreground">
              {service.health.latencyMs}ms
            </span>
          ) : null}
          <Badge variant="outline" className="border-border/50 px-1.5 py-0 text-[9px]">
            :{service.primaryPort}
          </Badge>
        </span>
      </button>

      <div className="mt-2.5 flex items-end justify-between gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 text-[9.5px] text-muted-foreground">
          <span className="mono" title="Process ID">
            PID {service.pid ?? "—"}
          </span>
          <span className="truncate" title={service.processName ?? ""}>
            {service.processName ?? "unknown process"}
          </span>
          {service.resources ? (
            <span className="mono">
              {service.resources.cpuPercent.toFixed(1)}% ·{" "}
              {(service.resources.memoryBytes / 1024 / 1024).toFixed(0)}MB
            </span>
          ) : null}
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {canOpen ? (
            <Button
              size="sm"
              variant="secondary"
              className="h-6 gap-1 px-2 text-[10.5px]"
              onClick={() => onOpen(service)}
            >
              Open
              <ArrowUpRight className="h-3 w-3" />
            </Button>
          ) : (
            <Button
              size="sm"
              variant="outline"
              className="h-6 px-2 text-[10.5px]"
              onClick={() => onInspect(service)}
            >
              Inspect
            </Button>
          )}
        </div>
      </div>

      <div className="mt-2 flex items-center justify-between gap-2 border-t border-border/40 pt-2">
        <ConfidenceBar value={service.confidence} />
        <div className="flex items-center gap-2">
          <Sparkline history={service.history} />
          <span className={cn("flex items-center gap-1 text-[9px]", health.text)}>
            <span className={cn("h-1 w-1 rounded-full", health.dot)} />
            {health.label}
          </span>
        </div>
      </div>
    </article>
  );
}
