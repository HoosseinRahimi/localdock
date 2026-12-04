import {
  Boxes,
  Code2,
  Database,
  Globe2,
  Network,
  Server,
  TerminalSquare,
} from "lucide-react";
import type { ServiceKind } from "@/lib/types";
import { cn } from "@/lib/utils";

export const kindIcons: Record<ServiceKind, typeof Globe2> = {
  "web-dashboard": Globe2,
  "http-api": Code2,
  "dev-server": TerminalSquare,
  database: Database,
  infrastructure: Server,
  "unknown-tcp": Network,
};

export function ServiceKindIcon({
  kind,
  className,
}: {
  kind: ServiceKind;
  className?: string;
}) {
  const Icon = kindIcons[kind] ?? Boxes;
  return <Icon className={cn("h-4 w-4", className)} />;
}

export function ConfidenceBar({ value }: { value: number }) {
  const percent = Math.round(Math.min(1, Math.max(0, value)) * 100);
  return (
    <div className="flex items-center gap-1.5">
      <div className="h-1 w-14 overflow-hidden rounded-full bg-muted">
        <div
          className={cn(
            "h-full rounded-full",
            percent >= 75 ? "bg-emerald-400" : percent >= 50 ? "bg-amber-400" : "bg-zinc-500",
          )}
          style={{ width: `${percent}%` }}
        />
      </div>
      <span className="font-mono text-[9px] text-muted-foreground">{percent}%</span>
    </div>
  );
}
