import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import {
  HistoryTimeline,
  Sparkline,
  summarizeHistory,
} from "@/components/services/service-visuals";
import type { HealthSample } from "@/lib/types";

function sample(overrides: Partial<HealthSample> = {}): HealthSample {
  return {
    at: 1_700_000_000,
    status: "healthy",
    latencyMs: 12,
    cpuPercent: 2,
    ...overrides,
  };
}

describe("sparkline", () => {
  it("renders nothing until there are enough samples", () => {
    const { container } = render(<Sparkline history={[sample(), sample()]} />);
    expect(container.querySelector("svg")).toBeNull();
  });

  it("draws a probe latency line with the latest value in its label", () => {
    const { container } = render(
      <Sparkline
        history={[sample({ latencyMs: 20 }), sample({ latencyMs: 14 }), sample({ latencyMs: 9 })]}
      />,
    );
    const line = container.querySelector("polyline");
    expect(line).not.toBeNull();
    expect(line?.getAttribute("points")?.split(" ")).toHaveLength(3);
    expect(container.querySelector("svg")?.getAttribute("aria-label")).toBe(
      "Recent probe latency, latest 9 milliseconds",
    );
    expect(line?.getAttribute("class")).toContain("emerald");
  });

  it("falls back to CPU when the endpoint is never probed", () => {
    const { container } = render(
      <Sparkline
        history={[
          sample({ latencyMs: null, status: "unknown", cpuPercent: 1 }),
          sample({ latencyMs: null, status: "unknown", cpuPercent: 5 }),
          sample({ latencyMs: null, status: "unknown", cpuPercent: 3 }),
        ]}
      />,
    );
    expect(container.querySelector("svg")?.getAttribute("aria-label")).toBe(
      "Recent CPU usage, latest 3 percent",
    );
  });

  it("marks the line red when the newest sample is unhealthy", () => {
    const { container } = render(
      <Sparkline
        history={[
          sample(),
          sample(),
          sample({ status: "unhealthy", latencyMs: null }),
        ]}
      />,
    );
    expect(container.querySelector("polyline")?.getAttribute("class")).toContain("rose");
  });
});

describe("history summary", () => {
  it("counts statuses and computes the healthy share of known samples", () => {
    const summary = summarizeHistory([
      sample({ status: "healthy" }),
      sample({ status: "healthy" }),
      sample({ status: "degraded" }),
      sample({ status: "unhealthy" }),
      sample({ status: "unknown", latencyMs: null }),
    ]);
    expect(summary).toMatchObject({ healthy: 2, degraded: 1, unhealthy: 1, unknown: 1 });
    expect(summary.uptimePercent).toBeCloseTo(50);
    expect(summary.peakLatencyMs).toBe(12);
  });

  it("reports no uptime when nothing was ever probed", () => {
    const summary = summarizeHistory([
      sample({ status: "unknown", latencyMs: null }),
      sample({ status: "unknown", latencyMs: null }),
    ]);
    expect(summary.uptimePercent).toBeNull();
    expect(summary.peakLatencyMs).toBeNull();
  });

  it("handles an empty window", () => {
    expect(summarizeHistory([]).uptimePercent).toBeNull();
  });
});

describe("history timeline", () => {
  it("explains itself until two persisted samples exist", () => {
    const { container, getByText } = render(<HistoryTimeline points={[sample()]} hours={24} />);
    expect(container.querySelector("svg")).toBeNull();
    expect(getByText(/Not enough history yet/)).toBeTruthy();
  });

  it("draws one band per sample and labels the window", () => {
    const { container } = render(
      <HistoryTimeline
        points={[
          sample({ at: 1_700_000_000, status: "healthy", latencyMs: 10 }),
          sample({ at: 1_700_000_020, status: "healthy", latencyMs: 12 }),
          sample({ at: 1_700_000_040, status: "unhealthy", latencyMs: null }),
          sample({ at: 1_700_000_060, status: "healthy", latencyMs: 30 }),
        ]}
        hours={1}
      />,
    );
    expect(container.querySelectorAll("svg rect")).toHaveLength(4);
    // A sample without a latency splits the line, so only the first two samples
    // form a segment long enough to draw.
    expect(container.querySelectorAll("polyline")).toHaveLength(1);
    expect(container.querySelector("svg")?.getAttribute("aria-label")).toContain("last 1 hour");
  });
});
