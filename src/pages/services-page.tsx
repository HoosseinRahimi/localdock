import { useMemo } from "react";
import {
  ArrowDownWideNarrow,
  Boxes,
  Filter,
  LayoutGrid,
  List,
  RefreshCw,
  Search,
  Star,
  X,
} from "lucide-react";
import { PageHeader } from "@/components/layout/page-header";
import { Button } from "@/components/ui/button";
import { Input, Select } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import { EmptyState, Skeleton } from "@/components/ui/misc";
import { ServiceCard } from "@/components/services/service-card";
import { ServiceList } from "@/components/services/service-list";
import {
  filterAndSortServices,
  providerLabel,
  serviceKinds,
} from "@/lib/format";
import { useDiscovery, useSettings } from "@/hooks/use-data";
import { useOpenDashboard } from "@/hooks/use-service-actions";
import { useUiStore } from "@/stores/ui-store";
import { cn } from "@/lib/utils";
import type { DiscoveredService, ServiceKind } from "@/lib/types";

export function ServicesPage() {
  const { data: discovery, isLoading } = useDiscovery();
  const { data: settings } = useSettings();
  const filters = useUiStore((state) => state.filters);
  const setFilters = useUiStore((state) => state.setFilters);
  const resetFilters = useUiStore((state) => state.resetFilters);
  const viewMode = useUiStore((state) => state.viewMode);
  const setViewMode = useUiStore((state) => state.setViewMode);
  const setServiceDetail = useUiStore((state) => state.setServiceDetail);
  const openDashboard = useOpenDashboard();
  const showUnknown = settings?.showUnknownTcp ?? filters.showUnknown;

  const services = discovery?.services ?? [];
  const filtered = useMemo(
    () => filterAndSortServices(services, { ...filters, showUnknown }),
    [services, filters, showUnknown],
  );

  const kinds = Array.from(new Set(services.map((service) => service.provider)));
  const knownUnknown = services.filter((service) => service.kind === "unknown-tcp").length;
  const hasFilters =
    filters.query !== "" ||
    filters.kind !== "all" ||
    filters.provider !== "all" ||
    filters.favoritesOnly ||
    filters.exposedOnly ||
    filters.sort !== "port";

  const inspect = (service: DiscoveredService) => setServiceDetail(service.id);

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        title="Services"
        description={`${services.length} discovered · ${filtered.length} shown`}
        actions={
          <>
            <div className="flex h-8 items-center rounded-md border border-border/70 bg-muted/30 p-0.5">
              <button
                type="button"
                aria-label="Card view"
                onClick={() => setViewMode("cards")}
                className={cn(
                  "flex h-6 w-7 items-center justify-center rounded",
                  viewMode === "cards"
                    ? "bg-background text-foreground shadow-sm"
                    : "text-muted-foreground",
                )}
              >
                <LayoutGrid className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                aria-label="List view"
                onClick={() => setViewMode("list")}
                className={cn(
                  "flex h-6 w-7 items-center justify-center rounded",
                  viewMode === "list"
                    ? "bg-background text-foreground shadow-sm"
                    : "text-muted-foreground",
                )}
              >
                <List className="h-3.5 w-3.5" />
              </button>
            </div>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                setFilters({ kind: "all", favoritesOnly: false, exposedOnly: false });
              }}
            >
              <Filter className="h-3.5 w-3.5" />
              Reset
            </Button>
          </>
        }
      />

      <div className="border-b border-border/60 bg-card/20 px-5 py-2.5">
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative min-w-[220px] max-w-sm flex-1">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground/60" />
            <Input
              value={filters.query}
              onChange={(event) => setFilters({ query: event.target.value })}
              placeholder="Filter by name, port, process, framework…"
              className="pl-8 pr-8"
              autoComplete="off"
              spellCheck={false}
            />
            {filters.query ? (
              <button
                type="button"
                aria-label="Clear search"
                onClick={() => setFilters({ query: "" })}
                className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-muted-foreground hover:text-foreground"
              >
                <X className="h-3 w-3" />
              </button>
            ) : null}
          </div>

          <Select
            value={filters.kind}
            onChange={(event) =>
              setFilters({ kind: event.target.value as "all" | ServiceKind })
            }
            className="w-[150px]"
            aria-label="Filter by kind"
          >
            <option value="all">All kinds</option>
            {(Object.entries(serviceKinds) as Array<[ServiceKind, { short: string }]>).map(
              ([value, meta]) => (
                <option key={value} value={value}>
                  {meta.short}
                </option>
              ),
            )}
          </Select>

          <Select
            value={filters.provider}
            onChange={(event) => setFilters({ provider: event.target.value })}
            className="w-[130px]"
            aria-label="Filter by provider"
          >
            <option value="all">All providers</option>
            {kinds.map((provider) => (
              <option key={provider} value={provider}>
                {providerLabel(provider)}
              </option>
            ))}
          </Select>

          <Select
            value={filters.sort}
            onChange={(event) =>
              setFilters({ sort: event.target.value as typeof filters.sort })
            }
            className="w-[120px]"
            aria-label="Sort services"
          >
            <option value="port">Port</option>
            <option value="name">Name</option>
            <option value="cpu">CPU</option>
            <option value="memory">Memory</option>
          </Select>

          <div className="flex items-center gap-1">
            <Button
              size="sm"
              variant={filters.favoritesOnly ? "default" : "outline"}
              onClick={() => setFilters({ favoritesOnly: !filters.favoritesOnly })}
              className="gap-1.5"
            >
              <Star className={cn("h-3 w-3", filters.favoritesOnly && "fill-current")} />
              Favorites
            </Button>
            <Button
              size="sm"
              variant={filters.exposedOnly ? "warning" : "outline"}
              onClick={() => setFilters({ exposedOnly: !filters.exposedOnly })}
            >
              Exposed
            </Button>
          </div>

          {hasFilters ? (
            <Button variant="ghost" size="sm" onClick={() => resetFilters(showUnknown)}>
              Clear
            </Button>
          ) : null}

          <div className="ml-auto flex items-center gap-2 text-[10px] text-muted-foreground">
            {knownUnknown > 0 && !showUnknown ? (
              <Badge variant="muted">{knownUnknown} TCP hidden</Badge>
            ) : null}
            <ArrowDownWideNarrow className="h-3 w-3" />
            {filtered.length} shown
          </div>
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto scrollbar-thin">
        <div className="p-5">
          {isLoading ? (
            <div className="grid gap-2.5 sm:grid-cols-2 xl:grid-cols-3">
              {Array.from({ length: 6 }).map((_, index) => (
                <Skeleton key={index} className="h-[160px] rounded-xl" />
              ))}
            </div>
          ) : filtered.length === 0 ? (
            <EmptyState
              icon={<Boxes />}
              title="No services match this view"
              description={
                services.length === 0
                  ? "Nothing is listening on localhost right now. Start a development server and refresh."
                  : "Adjust the filters, or clear them to see every discovered listener."
              }
              action={
                hasFilters ? (
                  <Button variant="secondary" size="sm" onClick={() => resetFilters(showUnknown)}>
                    Clear filters
                  </Button>
                ) : (
                  <Button variant="secondary" size="sm" onClick={() => window.location.reload()}>
                    <RefreshCw className="h-3.5 w-3.5" /> Reload
                  </Button>
                )
              }
            />
          ) : viewMode === "cards" ? (
            <div className="grid gap-2.5 sm:grid-cols-2 xl:grid-cols-3">
              {filtered.map((service) => (
                <ServiceCard
                  key={service.id}
                  service={service}
                  compact={settings?.compactCards ?? false}
                  onInspect={inspect}
                  onOpen={openDashboard}
                />
              ))}
            </div>
          ) : (
            <ServiceList services={filtered} onInspect={inspect} onOpen={openDashboard} />
          )}
        </div>
      </div>
    </div>
  );
}
