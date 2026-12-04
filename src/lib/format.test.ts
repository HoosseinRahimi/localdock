import { describe, expect, it } from "vitest";
import {
  buildAddress,
  defaultFilters,
  filterAndSortServices,
  formatBytes,
  formatPercent,
  formatUptime,
  frameworkAccent,
  frameworkLabel,
  serviceTitle,
} from "@/lib/format";
import { makeService } from "@/test/fixtures";

describe("formatting helpers", () => {
  it("formats byte values across units", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(5 * 1024 * 1024)).toBe("5.0 MB");
    expect(formatBytes(null)).toBe("—");
  });

  it("formats percentages and uptime", () => {
    expect(formatPercent(null)).toBe("—");
    expect(formatPercent(0.04)).toBe("<0.1%");
    expect(formatPercent(12.34)).toBe("12.3%");
    expect(formatUptime(59)).toBe("59s");
    expect(formatUptime(3661)).toBe("1h 1m");
    expect(formatUptime(null)).toBe("—");
  });

  it("brackets IPv6 listener addresses", () => {
    expect(buildAddress("127.0.0.1", 5173)).toBe("127.0.0.1:5173");
    expect(buildAddress("::1", 5173)).toBe("[::1]:5173");
  });

  it("maps framework labels and accents", () => {
    expect(frameworkLabel("fast-api")).toBe("FastAPI");
    expect(frameworkLabel(null)).toBeNull();
    expect(frameworkAccent("grafana")).toContain("orange");
  });

  it("prefers a custom service label", () => {
    const service = makeService({ id: "a", primaryPort: 3000, customLabel: "My API" });
    expect(serviceTitle(service)).toBe("My API");
  });
});

describe("service filtering", () => {
  const vite = makeService({ id: "vite", primaryPort: 5173, name: "Vite dev server" });
  const api = makeService({
    id: "api",
    primaryPort: 8000,
    name: "FastAPI docs",
    framework: "fast-api",
    kind: "http-api",
    title: "FastAPI",
  });
  const unknown = makeService({
    id: "unknown",
    primaryPort: 9999,
    name: "Mystery listener",
    kind: "unknown-tcp",
    framework: null,
    url: null,
    title: null,
    listeners: [
      {
        address: "0.0.0.0",
        port: 9999,
        family: "ipv4",
        scope: "any-interface",
        protocol: "tcp",
      },
    ],
    ports: [9999],
  });

  it("sorts by port by default", () => {
    const result = filterAndSortServices([vite, api, unknown], defaultFilters(true));
    expect(result.map((service) => service.id)).toEqual(["vite", "api", "unknown"]);
  });

  it("hides unknown TCP listeners when requested", () => {
    const filters = { ...defaultFilters(true), showUnknown: false };
    const result = filterAndSortServices([vite, unknown], filters);
    expect(result.map((service) => service.id)).toEqual(["vite"]);
  });

  it("filters by kind, query, and exposure", () => {
    expect(
      filterAndSortServices([vite, api], { ...defaultFilters(), kind: "http-api" }).map(
        (service) => service.id,
      ),
    ).toEqual(["api"]);

    expect(
      filterAndSortServices([vite, api], { ...defaultFilters(), query: "fastapi" }).map(
        (service) => service.id,
      ),
    ).toEqual(["api"]);

    expect(
      filterAndSortServices([vite, api, unknown], {
        ...defaultFilters(),
        exposedOnly: true,
      }).map((service) => service.id),
    ).toEqual(["unknown"]);
  });

  it("sorts by memory and name", () => {
    const heavy = makeService({
      id: "heavy",
      primaryPort: 6000,
      name: "Zeta",
      resources: { cpuPercent: 0, memoryBytes: 900 * 1024 * 1024 },
    });
    const light = makeService({
      id: "light",
      primaryPort: 6001,
      name: "Alpha",
      resources: { cpuPercent: 0, memoryBytes: 20 * 1024 * 1024 },
    });
    expect(
      filterAndSortServices([heavy, light], { ...defaultFilters(), sort: "memory" }).map(
        (service) => service.id,
      ),
    ).toEqual(["heavy", "light"]);
    expect(
      filterAndSortServices([heavy, light], { ...defaultFilters(), sort: "name" }).map(
        (service) => service.id,
      ),
    ).toEqual(["light", "heavy"]);
  });
});
