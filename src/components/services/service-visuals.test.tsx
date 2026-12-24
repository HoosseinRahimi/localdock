import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { Sparkline } from "@/components/services/service-visuals";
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
