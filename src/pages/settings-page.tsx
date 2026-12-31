import { useEffect, useMemo, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  ArrowUpRight,
  Check,
  Database,
  FolderOpen,
  Globe2,
  HardDrive,
  Info,
  Lock,
  Monitor,
  RefreshCw,
  Save,
  Settings2,
  ShieldCheck,
  Sparkles,
  Trash2,
} from "lucide-react";
import { PageHeader } from "@/components/layout/page-header";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input, Select, Textarea } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";
import { useAppInfo, useProviders, useSettings } from "@/hooks/use-data";
import { openExternalUrl } from "@/hooks/use-service-actions";
import { api, errorMessage } from "@/lib/ipc";
import { queryKeys } from "@/lib/query-client";
import { copiesText, formatDateTime, privacyNote } from "@/lib/format";
import { cn } from "@/lib/utils";
import { toast } from "@/stores/toast-store";
import type { OriginPolicy, Settings, Theme, UpdateInfo } from "@/lib/types";

export function SettingsPage() {
  const { data: settings, isLoading } = useSettings();
  const { data: appInfo } = useAppInfo();
  const { data: providers } = useProviders();
  const queryClient = useQueryClient();
  const [draft, setDraft] = useState<Settings | null>(null);
  const [clearMetadataOpen, setClearMetadataOpen] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);

  useEffect(() => {
    if (settings) setDraft(settings);
  }, [settings]);

  const dirty = useMemo(
    () => Boolean(draft && settings && JSON.stringify(draft) !== JSON.stringify(settings)),
    [draft, settings],
  );

  const update = (patch: Partial<Settings>) =>
    setDraft((current) => (current ? { ...current, ...patch } : current));

  const save = useMutation({
    mutationFn: (next: Settings) => api.updateSettings(next),
    onSuccess: (next) => {
      queryClient.setQueryData(queryKeys.settings, next);
      setDraft(next);
      toast({ title: "Settings saved", tone: "success" });
    },
    onError: (error) =>
      toast({ title: "Could not save settings", description: errorMessage(error), tone: "error" }),
  });

  const clearMetadata = useMutation({
    mutationFn: api.clearMetadata,
    onSuccess: () => {
      setClearMetadataOpen(false);
      void queryClient.invalidateQueries({ queryKey: queryKeys.discovery });
      toast({ title: "Service metadata cleared", tone: "success" });
    },
    onError: (error) =>
      toast({ title: "Clear failed", description: errorMessage(error), tone: "error" }),
  });

  const checkUpdate = useMutation({
    mutationFn: api.checkForUpdates,
    onSuccess: (result) => {
      setUpdateInfo(result);
      if (result.newer && result.latestVersion) {
        toast({
          title: `Version ${result.latestVersion} is available`,
          description: "Nothing is installed automatically; the release page has the installers.",
          tone: "success",
        });
      } else {
        toast({
          title: "LocalDock is up to date",
          description: result.detail ?? `Current version ${result.currentVersion}.`,
          tone: "success",
        });
      }
    },
    onError: (error) =>
      toast({ title: "Update check failed", description: errorMessage(error), tone: "error" }),
  });

  const copy = (value: string) => {
    void copiesText(value)
      .then(() => toast({ title: "Copied", description: value, tone: "success" }))
      .catch(() => toast({ title: "Clipboard unavailable", tone: "error" }));
  };

  if (isLoading || !draft) {
    return (
      <div className="flex h-full flex-col">
        <PageHeader title="Settings" description="Loading preferences…" />
        <div className="flex flex-1 items-center justify-center text-xs text-muted-foreground">
          Reading settings from SQLite…
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        title="Settings"
        description="Preferences persist locally in SQLite. Secrets never leave Windows Credential Manager."
        actions={
          <>
            {dirty ? <Badge variant="warning">unsaved changes</Badge> : null}
            <Button
              variant="ghost"
              size="sm"
              disabled={!dirty || save.isPending}
              onClick={() => settings && setDraft(settings)}
            >
              Reset
            </Button>
            <Button
              size="sm"
              disabled={!dirty || save.isPending}
              onClick={() => draft && save.mutate(draft)}
            >
              <Save className="h-3.5 w-3.5" /> Save changes
            </Button>
          </>
        }
      />

      <div className="min-h-0 flex-1 overflow-y-auto scrollbar-thin">
        <div className="mx-auto max-w-[880px] space-y-4 p-5 pb-20">
          <SettingsSection
            icon={Sparkles}
            title="Appearance"
            description="LocalDock is dark-first; light mode keeps the same information density."
          >
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label="Theme">
                <div className="flex gap-1.5">
                  {(
                    [
                      ["dark", "Dark"],
                      ["light", "Light"],
                      ["system", "System"],
                    ] as Array<[Theme, string]>
                  ).map(([value, label]) => (
                    <button
                      key={value}
                      type="button"
                      onClick={() => update({ theme: value })}
                      className={cn(
                        "flex-1 rounded-md border px-2 py-1.5 text-[10.5px] transition-colors",
                        draft.theme === value
                          ? "border-primary/50 bg-primary/10 text-primary"
                          : "border-border text-muted-foreground hover:text-foreground",
                      )}
                    >
                      {label}
                    </button>
                  ))}
                </div>
              </Field>
              <Toggle
                label="Compact service cards"
                description="Reduce padding in card grids."
                checked={draft.compactCards}
                onChange={(checked) => update({ compactCards: checked })}
              />
            </div>
          </SettingsSection>

          <SettingsSection
            icon={Globe2}
            title="Discovery & probing"
            description="Listener enumeration is native and always on. HTTP probing is bounded and never disables TLS validation."
          >
            <div className="grid gap-3 sm:grid-cols-3">
              <Field label="Refresh interval (seconds)">
                <Input
                  type="number"
                  min={2}
                  max={120}
                  value={draft.refreshIntervalSeconds}
                  onChange={(event) =>
                    update({
                      refreshIntervalSeconds: Math.min(
                        120,
                        Math.max(2, Number(event.target.value) || 6),
                      ),
                    })
                  }
                />
              </Field>
              <Field label="Probe timeout (ms)">
                <Input
                  type="number"
                  min={100}
                  max={10000}
                  step={50}
                  value={draft.probeTimeoutMs}
                  onChange={(event) =>
                    update({
                      probeTimeoutMs: Math.min(
                        10000,
                        Math.max(100, Number(event.target.value) || 1100),
                      ),
                    })
                  }
                />
              </Field>
              <Field label="Probe concurrency">
                <Input
                  type="number"
                  min={1}
                  max={64}
                  value={draft.probeConcurrency}
                  onChange={(event) =>
                    update({
                      probeConcurrency: Math.min(
                        64,
                        Math.max(1, Number(event.target.value) || 16),
                      ),
                    })
                  }
                />
              </Field>
            </div>
            <div className="grid gap-2 sm:grid-cols-2">
              <Toggle
                label="HTTP probing"
                description="Probe listener HTTP endpoints to identify dashboards."
                checked={draft.probeHttp}
                onChange={(checked) => update({ probeHttp: checked })}
              />
              <Toggle
                label="HTTPS probing"
                description="Probe TLS endpoints with normal certificate validation."
                checked={draft.probeHttps}
                onChange={(checked) => update({ probeHttps: checked })}
              />
              <Toggle
                label="Show unknown TCP listeners"
                description="Include listeners with no reliable service identity."
                checked={draft.showUnknownTcp}
                onChange={(checked) => update({ showUnknownTcp: checked })}
              />
            </div>
          </SettingsSection>

          <SettingsSection
            icon={Monitor}
            title="Desktop behaviour"
            description="Tray and notification integration uses the native Windows shell."
          >
            <div className="grid gap-2 sm:grid-cols-2">
              <Toggle
                label="Start minimized"
                description="Launch into the tray instead of showing the main window."
                checked={draft.startMinimized}
                onChange={(checked) => update({ startMinimized: checked })}
              />
              <Toggle
                label="Close to tray"
                description="Closing the window keeps discovery and managed services alive."
                checked={draft.closeToTray}
                onChange={(checked) => update({ closeToTray: checked })}
              />
              <Toggle
                label="Notifications"
                description="Notify when managed services become ready, fail, or exit."
                checked={draft.notificationsEnabled}
                onChange={(checked) => update({ notificationsEnabled: checked })}
              />
              <Toggle
                label="Require force-stop confirmation"
                description="Always show an explicit confirmation for force termination."
                checked={draft.confirmForceStop}
                onChange={(checked) => update({ confirmForceStop: checked })}
              />
              <Toggle
                label="Check for updates on launch"
                description="One request to the GitHub releases API at startup. Nothing is downloaded or installed."
                checked={draft.checkForUpdates}
                onChange={(checked) => update({ checkForUpdates: checked })}
              />
            </div>
          </SettingsSection>

          <SettingsSection
            icon={ShieldCheck}
            title="Embedded dashboard security"
            description={privacyNote(draft)}
          >
            <div className="grid gap-3 sm:grid-cols-2">
              <Field
                label="Origin policy"
                hint="Remote dashboards receive no LocalDock capabilities"
              >
                <Select
                  value={draft.trustedOriginPolicy}
                  onChange={(event) =>
                    update({ trustedOriginPolicy: event.target.value as OriginPolicy })
                  }
                >
                  <option value="local-only">Local and private network only</option>
                  <option value="allowlist">Local plus explicit allowlist</option>
                </Select>
              </Field>
              <Field label="Maximum dashboard tabs">
                <Input
                  type="number"
                  min={1}
                  max={20}
                  value={draft.dashboardMaxTabs}
                  onChange={(event) =>
                    update({
                      dashboardMaxTabs: Math.min(
                        20,
                        Math.max(1, Number(event.target.value) || 10),
                      ),
                    })
                  }
                />
              </Field>
            </div>
            <Field
              label="Trusted origins"
              hint="One exact origin per line, e.g. https://admin.example.com"
            >
              <Textarea
                value={draft.trustedOrigins.join("\n")}
                onChange={(event) =>
                  update({
                    trustedOrigins: event.target.value
                      .split("\n")
                      .map((line) => line.trim())
                      .filter(Boolean),
                  })
                }
                placeholder={"https://admin.example.com\nhttp://192.168.1.20:8080"}
                spellCheck={false}
                className="mono min-h-[72px] text-[10.5px]"
                disabled={draft.trustedOriginPolicy !== "allowlist"}
              />
            </Field>
            <div className="flex items-start gap-2 rounded-md border border-border/60 bg-background/30 px-2.5 py-1.5 text-[9.5px] leading-relaxed text-muted-foreground">
              <Lock className="mt-0.5 h-3 w-3 shrink-0 text-emerald-400/70" />
              Embedded dashboards are isolated child WebView2 surfaces. They are intentionally
              absent from the Tauri capability list, so a dashboard page cannot invoke LocalDock
              commands even if it is malicious.
            </div>
          </SettingsSection>

          <SettingsSection
            icon={Settings2}
            title="Managed services"
            description="Lifecycle policies for executables registered with LocalDock."
          >
            <Toggle
              label="Start auto-start services on launch"
              description="After startup discovery, launch services marked as auto-start."
              checked={draft.autoStartManaged}
              onChange={(checked) => update({ autoStartManaged: checked })}
            />
          </SettingsSection>

          <SettingsSection
            icon={Database}
            title="Data & storage"
            description="All local. No cloud sync, analytics, or remote logging."
          >
            <div className="space-y-1.5">
              <DataRow
                icon={Database}
                label="SQLite database"
                value={appInfo?.databasePath ?? "—"}
                onCopy={copy}
              />
              <DataRow
                icon={FolderOpen}
                label="Data directory"
                value={appInfo?.dataDir ?? "—"}
                onCopy={copy}
              />
              <DataRow
                icon={HardDrive}
                label="Log directory"
                value={appInfo?.logDir ?? "—"}
                onCopy={copy}
              />
            </div>
            <div className="flex items-center justify-between border-t border-border/60 pt-2">
              <div>
                <div className="text-[11px] font-medium">Service metadata</div>
                <div className="text-[9.5px] text-muted-foreground">
                  Remove favorites and custom labels. Managed definitions are kept.
                </div>
              </div>
              <Button
                variant="outline"
                size="sm"
                onClick={() => setClearMetadataOpen(true)}
                className="text-rose-300 hover:text-rose-200"
              >
                <Trash2 className="h-3 w-3" /> Clear
              </Button>
            </div>
          </SettingsSection>

          <SettingsSection
            icon={Info}
            title="About"
            description="Open-source localhost service manager."
          >
            <div className="grid gap-2 sm:grid-cols-3">
              <InfoTile label="Version" value={appInfo?.version ?? "0.1.0"} />
              <InfoTile label="Build" value={appInfo?.buildProfile ?? "release"} />
              <InfoTile label="Platform" value={`${appInfo?.platform ?? "windows"} ${appInfo?.arch ?? "x86_64"}`} />
            </div>
            <div className="flex flex-wrap items-center gap-2 rounded-md border border-border/60 bg-background/30 px-2.5 py-2">
              <div className="min-w-0 flex-1">
                <div className="text-[11px] font-medium">
                  {updateInfo
                    ? updateInfo.newer
                      ? `Version ${updateInfo.latestVersion} is available`
                      : (updateInfo.detail ?? "You are running the latest published release.")
                    : "Update check"}
                </div>
                <div className="text-[9.5px] leading-relaxed text-muted-foreground">
                  {updateInfo?.checkedAt
                    ? `Checked ${formatDateTime(updateInfo.checkedAt)}. `
                    : ""}
                  LocalDock only reads the release feed; installers stay a manual download.
                </div>
              </div>
              {updateInfo?.newer && updateInfo.url ? (
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => void openExternalUrl(updateInfo.url as string)}
                >
                  <ArrowUpRight className="h-3 w-3" /> Release page
                </Button>
              ) : null}
              <Button
                size="sm"
                variant="ghost"
                disabled={checkUpdate.isPending}
                onClick={() => checkUpdate.mutate()}
              >
                <RefreshCw className={cn("h-3 w-3", checkUpdate.isPending && "animate-spin")} />
                {checkUpdate.isPending ? "Checking…" : "Check now"}
              </Button>
            </div>
            <div className="flex flex-wrap gap-1.5">
              {(providers ?? []).map((provider) => (
                <Badge
                  key={provider.id}
                  variant={provider.available ? "success" : "muted"}
                  className="gap-1"
                >
                  {provider.available ? <Check className="h-2.5 w-2.5" /> : null}
                  {provider.name}
                  {provider.version ? ` ${provider.version}` : ""}
                </Badge>
              ))}
            </div>
            <p className="text-[9.5px] leading-relaxed text-muted-foreground">
              LocalDock never proxies service traffic, disables TLS verification, requests
              elevation, or terminates processes without explicit confirmation.
            </p>
          </SettingsSection>

          {dirty ? (
            <div className="sticky bottom-0 flex items-center justify-between gap-2 rounded-lg border border-primary/25 bg-card/95 p-2.5 shadow-2xl backdrop-blur">
              <span className="text-[10.5px] text-muted-foreground">
                You have unsaved preference changes.
              </span>
              <div className="flex gap-1.5">
                <Button variant="ghost" size="sm" onClick={() => setDraft(settings ?? null)}>
                  Discard
                </Button>
                <Button size="sm" onClick={() => save.mutate(draft)} disabled={save.isPending}>
                  <Save className="h-3 w-3" /> {save.isPending ? "Saving…" : "Save"}
                </Button>
              </div>
            </div>
          ) : null}
        </div>
      </div>

      <ConfirmDialog
        open={clearMetadataOpen}
        onOpenChange={setClearMetadataOpen}
        title="Clear service metadata"
        description="Favorites and custom labels will be removed. This cannot be undone, but it does not stop any service."
        confirmLabel="Clear metadata"
        requireAcknowledge
        busy={clearMetadata.isPending}
        onConfirm={() => clearMetadata.mutate()}
      />
    </div>
  );
}

function SettingsSection({
  icon: Icon,
  title,
  description,
  children,
}: {
  icon: typeof Info;
  title: string;
  description: string;
  children: React.ReactNode;
}) {
  return (
    <section className="rounded-xl border border-border/80 bg-card/60">
      <div className="flex items-start gap-2.5 border-b border-border/60 px-4 py-3">
        <div className="mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded border border-border bg-muted/40 text-muted-foreground">
          <Icon className="h-3 w-3" />
        </div>
        <div>
          <h2 className="text-[12px] font-semibold">{title}</h2>
          <p className="mt-0.5 text-[9.5px] leading-relaxed text-muted-foreground">{description}</p>
        </div>
      </div>
      <div className="space-y-3 p-4">{children}</div>
    </section>
  );
}

function Field({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: string;
  children: React.ReactNode;
}) {
  return (
    <label className="block space-y-1">
      <span className="flex items-center justify-between text-[10px] font-medium text-muted-foreground">
        <span>{label}</span>
        {hint ? <span className="max-w-[60%] truncate font-normal opacity-60">{hint}</span> : null}
      </span>
      {children}
    </label>
  );
}

function Toggle({
  label,
  description,
  checked,
  onChange,
}: {
  label: string;
  description: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <div className="flex items-center justify-between gap-3 rounded-md border border-border/60 bg-background/30 px-2.5 py-2">
      <div>
        <div className="text-[11px] font-medium">{label}</div>
        <div className="text-[9.5px] leading-relaxed text-muted-foreground">{description}</div>
      </div>
      <Switch checked={checked} onCheckedChange={onChange} />
    </div>
  );
}

function InfoTile({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-md border border-border/60 bg-background/30 px-2.5 py-1.5">
      <div className="text-[8.5px] uppercase tracking-wider text-muted-foreground">{label}</div>
      <div className="mono mt-0.5 truncate text-[10.5px]">{value}</div>
    </div>
  );
}

function DataRow({
  icon: Icon,
  label,
  value,
  onCopy,
}: {
  icon: typeof Info;
  label: string;
  value: string;
  onCopy: (value: string) => void;
}) {
  return (
    <div className="flex items-center gap-2 rounded-md border border-border/50 bg-background/30 px-2.5 py-1.5">
      <Icon className="h-3 w-3 shrink-0 text-muted-foreground" />
      <span className="w-24 shrink-0 text-[9.5px] text-muted-foreground">{label}</span>
      <span className="mono min-w-0 flex-1 truncate text-[10px]" title={value}>
        {value}
      </span>
      <Button variant="ghost" size="sm" onClick={() => onCopy(value)} className="h-6 px-1.5">
        Copy
      </Button>
    </div>
  );
}
