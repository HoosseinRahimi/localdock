import {
  Boxes,
  Code2,
  Database,
  Globe2,
  Network,
  Server,
  TerminalSquare,
} from "lucide-react";
import type { HealthSample, ServiceKind } from "@/lib/types";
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

/**
 * In-memory health history rendered as a tiny line. Probe latency is used when
 * the endpoint answers HTTP; otherwise the process CPU percentage keeps a flat
 * line meaningful.
 */
export function Sparkline({
  history,
  className,
}: {
  history: HealthSample[];
  className?: string;
}) {
  const samples = history.slice(-24);
  if (samples.length < 3) return null;
  const useCpu = samples.every((sample) => sample.latencyMs == null);
  const values = samples.map((sample) =>
    useCpu ? sample.cpuPercent : (sample.latencyMs ?? 0),
  );
  const max = Math.max(1, ...values);
  const step = values.length > 1 ? 100 / (values.length - 1) : 100;
  const points = values
    .map((value, index) => `${(index * step).toFixed(1)},${(20 - (value / max) * 18).toFixed(1)}`)
    .join(" ");
  const last = samples[samples.length - 1];
  const stroke =
    last.status === "unhealthy"
      ? "stroke-rose-400/80"
      : last.status === "degraded"
        ? "stroke-amber-400/80"
        : last.status === "healthy"
          ? "stroke-emerald-400/80"
          : "stroke-zinc-500/70";
  return (
    <svg
      viewBox="0 0 100 20"
      preserveAspectRatio="none"
      className={cn("h-3 w-16 shrink-0", className)}
      role="img"
      aria-label={
        useCpu
          ? `Recent CPU usage, latest ${Math.round(values[values.length - 1])} percent`
          : `Recent probe latency, latest ${Math.round(values[values.length - 1])} milliseconds`
      }
    >
      <polyline
        points={points}
        fill="none"
        strokeWidth="1.5"
        strokeLinejoin="round"
        strokeLinecap="round"
        vectorEffect="non-scaling-stroke"
        className={stroke}
      />
    </svg>
  );
}
