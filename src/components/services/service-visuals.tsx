import {
  Boxes,
  Code2,
  Database,
  Globe2,
  Network,
  Server,
  TerminalSquare,
} from "lucide-react";
import type { HealthSample, HealthStatus, ServiceKind } from "@/lib/types";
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

export interface HistorySummary {
  healthy: number;
  degraded: number;
  unhealthy: number;
  unknown: number;
  /** Healthy share of the samples with a known status, or null without any. */
  uptimePercent: number | null;
  peakLatencyMs: number | null;
}

export function summarizeHistory(points: HealthSample[]): HistorySummary {
  const summary: HistorySummary = {
    healthy: 0,
    degraded: 0,
    unhealthy: 0,
    unknown: 0,
    uptimePercent: null,
    peakLatencyMs: null,
  };
  for (const sample of points) {
    switch (sample.status) {
      case "healthy":
        summary.healthy += 1;
        break;
      case "degraded":
        summary.degraded += 1;
        break;
      case "unhealthy":
        summary.unhealthy += 1;
        break;
      default:
        summary.unknown += 1;
    }
    if (sample.latencyMs != null) {
      summary.peakLatencyMs = Math.max(summary.peakLatencyMs ?? 0, sample.latencyMs);
    }
  }
  const known = summary.healthy + summary.degraded + summary.unhealthy;
  summary.uptimePercent = known > 0 ? (summary.healthy / known) * 100 : null;
  return summary;
}

const historyBands: Record<HealthStatus, string> = {
  healthy: "bg-emerald-400/70",
  degraded: "bg-amber-400/70",
  unhealthy: "bg-rose-400/70",
  unknown: "bg-zinc-600/60",
};

/**
 * Persisted health history for the detail view: one band per sample shows the
 * status over time, the line on top traces probe latency. Sample spacing is
 * uniform (samples are downsampled to a fixed interval), not wall-clock exact.
 */
export function HistoryTimeline({
  points,
  hours,
  className,
}: {
  points: HealthSample[];
  hours: number;
  className?: string;
}) {
  if (points.length < 2) {
    return (
      <p
        className={cn(
          "rounded-md border border-dashed border-border/60 px-2.5 py-2 text-[10px] leading-relaxed text-muted-foreground",
          className,
        )}
      >
        Not enough history yet. LocalDock stores one sample every 20 seconds while it runs, for
        up to {hours} hour{hours === 1 ? "" : "s"}.
      </p>
    );
  }
  const summary = summarizeHistory(points);
  const slice = 100 / points.length;
  const maxLatency = Math.max(1, ...points.map((sample) => sample.latencyMs ?? 0));
  const segments: string[][] = [];
  let current: string[] = [];
  points.forEach((sample, index) => {
    if (sample.latencyMs == null) {
      if (current.length) segments.push(current);
      current = [];
      return;
    }
    const x = (index + 0.5) * slice;
    const y = 24 - (sample.latencyMs / maxLatency) * 20;
    current.push(`${x.toFixed(2)},${y.toFixed(2)}`);
  });
  if (current.length) segments.push(current);

  return (
    <div className={cn("space-y-1.5", className)}>
      <svg
        viewBox="0 0 100 24"
        preserveAspectRatio="none"
        className="h-10 w-full rounded border border-border/50 bg-background/40"
        role="img"
        aria-label={`Health history for the last ${hours} hour${hours === 1 ? "" : "s"}, ${summary.healthy} healthy and ${summary.unhealthy} unhealthy samples`}
      >
        {points.map((sample, index) => (
          <rect
            key={`${sample.at}-${index}`}
            x={index * slice}
            y={0}
            width={slice}
            height={24}
            className={historyBands[sample.status]}
          />
        ))}
        {segments
          .filter((segment) => segment.length >= 2)
          .map((segment) => (
            <polyline
              key={segment[0]}
              points={segment.join(" ")}
              fill="none"
              strokeWidth="1.25"
              vectorEffect="non-scaling-stroke"
              className="stroke-cyan-200/80"
            />
          ))}
      </svg>
      <div className="flex items-center justify-between text-[9px] text-muted-foreground">
        <span>
          {new Date(points[0].at * 1000).toLocaleTimeString(undefined, {
            hour: "2-digit",
            minute: "2-digit",
          })}
        </span>
        <span>
          {summary.uptimePercent != null ? `${summary.uptimePercent.toFixed(1)}% healthy` : "no probes"}
          {summary.peakLatencyMs != null ? ` · peak ${Math.round(summary.peakLatencyMs)}ms` : ""}
        </span>
        <span>
          {new Date(points[points.length - 1].at * 1000).toLocaleTimeString(undefined, {
            hour: "2-digit",
            minute: "2-digit",
          })}
        </span>
      </div>
    </div>
  );
}
