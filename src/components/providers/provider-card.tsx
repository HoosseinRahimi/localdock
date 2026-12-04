import { Box, Cable, Play, ScrollText } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { cn } from "@/lib/utils";
import type { ProviderStatus } from "@/lib/types";

function Capability({
  enabled,
  icon: Icon,
  label,
}: {
  enabled: boolean;
  icon: typeof Box;
  label: string;
}) {
  return (
    <span
      title={label}
      className={cn(
        "inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[8.5px]",
        enabled
          ? "border-border/60 bg-muted/40 text-muted-foreground"
          : "border-border/30 text-muted-foreground/30",
      )}
    >
      <Icon className="h-2.5 w-2.5" />
      {label}
    </span>
  );
}

export function ProviderCard({ provider }: { provider: ProviderStatus }) {
  return (
    <div className="rounded-lg border border-border/70 bg-card/60 p-3">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="flex items-center gap-1.5">
            <span
              className={cn(
                "h-1.5 w-1.5 rounded-full",
                provider.available ? "bg-emerald-400" : "bg-zinc-600",
              )}
            />
            <span className="truncate text-[12px] font-medium">{provider.name}</span>
            {provider.version ? (
              <span className="mono text-[9px] text-muted-foreground">{provider.version}</span>
            ) : null}
          </div>
          <p className="mt-1 line-clamp-2 text-[10px] leading-relaxed text-muted-foreground">
            {provider.detail ?? provider.description}
          </p>
        </div>
        <Badge variant={provider.available ? "success" : "muted"} className="shrink-0">
          {provider.available ? "ready" : "unavailable"}
        </Badge>
      </div>
      <div className="mt-2 flex flex-wrap gap-1">
        <Capability enabled={provider.capabilities.discovery} icon={Cable} label="discovery" />
        <Capability enabled={provider.capabilities.lifecycle} icon={Play} label="lifecycle" />
        <Capability enabled={provider.capabilities.logs} icon={ScrollText} label="logs" />
        <Capability enabled={provider.capabilities.managed} icon={Box} label="managed" />
      </div>
    </div>
  );
}
