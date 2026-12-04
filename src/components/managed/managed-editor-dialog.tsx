import { useEffect, useMemo, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Eye, EyeOff, KeyRound, Plus, ShieldCheck, Trash2 } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input, Select, Textarea } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { api, errorMessage } from "@/lib/ipc";
import { queryKeys } from "@/lib/query-client";
import { cn } from "@/lib/utils";
import { toast } from "@/stores/toast-store";
import type {
  EnvVarInput,
  ManagedService,
  ManagedServiceInput,
  RestartPolicy,
  ShutdownStrategy,
} from "@/lib/types";

interface EnvRow {
  key: string;
  value: string;
  isSecret: boolean;
  hasStoredValue: boolean;
  visible: boolean;
}

const shutdownLabels: Record<ShutdownStrategy, string> = {
  "window-close": "Window close (WM_CLOSE)",
  "stdin-eof": "Close stdin",
  "console-break": "Console break (CTRL_BREAK)",
  taskkill: "taskkill (graceful)",
  none: "No graceful strategy",
};

export function ManagedEditorDialog({
  open,
  onOpenChange,
  service,
  allServices,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  service: ManagedService | null;
  allServices: ManagedService[];
}) {
  const [name, setName] = useState("");
  const [executable, setExecutable] = useState("");
  const [argumentsText, setArgumentsText] = useState("");
  const [workingDirectory, setWorkingDirectory] = useState("");
  const [projectDirectory, setProjectDirectory] = useState("");
  const [expectedPort, setExpectedPort] = useState("");
  const [healthUrl, setHealthUrl] = useState("");
  const [dependencies, setDependencies] = useState<string[]>([]);
  const [startupTimeout, setStartupTimeout] = useState("30");
  const [shutdownStrategy, setShutdownStrategy] =
    useState<ShutdownStrategy>("window-close");
  const [autoStart, setAutoStart] = useState(false);
  const [group, setGroup] = useState("");
  const [restartPolicy, setRestartPolicy] = useState<RestartPolicy>("never");
  const [maxRestartAttempts, setMaxRestartAttempts] = useState("3");
  const [environment, setEnvironment] = useState<EnvRow[]>([]);
  const queryClient = useQueryClient();

  useEffect(() => {
    if (!open) return;
    const definition = service?.definition;
    setName(definition?.name ?? "");
    setExecutable(definition?.executable ?? "");
    setArgumentsText(definition?.arguments.join("\n") ?? "");
    setWorkingDirectory(definition?.workingDirectory ?? "");
    setProjectDirectory(definition?.projectDirectory ?? "");
    setExpectedPort(definition?.expectedPort ? String(definition.expectedPort) : "");
    setHealthUrl(definition?.healthCheckUrl ?? "");
    setDependencies(definition?.startupDependencies ?? []);
    setStartupTimeout(String(definition?.startupTimeoutSecs ?? 30));
    setShutdownStrategy(definition?.shutdownStrategy ?? "window-close");
    setAutoStart(definition?.autoStart ?? false);
    setGroup(definition?.group ?? "");
    setRestartPolicy(definition?.restartPolicy ?? "never");
    setMaxRestartAttempts(String(definition?.maxRestartAttempts ?? 3));
    setEnvironment(
      definition?.environment.map((variable) => ({
        key: variable.key,
        value: variable.value ?? "",
        isSecret: variable.isSecret,
        hasStoredValue: variable.isSecret && variable.hasValue,
        visible: false,
      })) ?? [],
    );
  }, [open, service]);

  const dependenciesOptions = useMemo(
    () =>
      allServices
        .filter((entry) => entry.definition.id !== service?.definition.id)
        .sort((a, b) => a.definition.name.localeCompare(b.definition.name)),
    [allServices, service?.definition.id],
  );

  const mutation = useMutation({
    mutationFn: async (input: ManagedServiceInput) => {
      if (service) return api.updateManaged(service.definition.id, input);
      return api.createManaged(input);
    },
    onSuccess: (saved) => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.managed });
      void queryClient.invalidateQueries({ queryKey: queryKeys.discovery });
      toast({
        title: service ? "Managed service updated" : "Managed service registered",
        description: saved.definition.name,
        tone: "success",
      });
      onOpenChange(false);
    },
    onError: (error) => {
      toast({
        title: "Could not save managed service",
        description: errorMessage(error),
        tone: "error",
      });
    },
  });

  const canSave =
    name.trim().length > 0 &&
    executable.trim().length > 0 &&
    Number(startupTimeout) >= 1 &&
    mutation.status !== "pending";

  const submit = () => {
    const envInput: EnvVarInput[] = environment
      .filter((row) => row.key.trim())
      .map((row) => ({
        key: row.key.trim(),
        value: row.isSecret && !row.value ? null : row.value,
        isSecret: row.isSecret,
      }));
    const portValue = expectedPort.trim();
    const input: ManagedServiceInput = {
      name: name.trim(),
      executable: executable.trim(),
      arguments: argumentsText
        .split("\n")
        .map((line) => line.trim())
        .filter(Boolean),
      environment: envInput,
      workingDirectory: workingDirectory.trim() || null,
      projectDirectory: projectDirectory.trim() || null,
      expectedPort: portValue ? Number(portValue) : null,
      healthCheckUrl: healthUrl.trim() || null,
      startupDependencies: dependencies,
      startupTimeoutSecs: Math.min(600, Math.max(1, Number(startupTimeout) || 30)),
      shutdownStrategy,
      autoStart,
      group: group.trim() || null,
      restartPolicy,
      maxRestartAttempts: Math.min(10, Math.max(0, Number(maxRestartAttempts) || 0)),
    };
    mutation.mutate(input);
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[88vh] max-w-2xl overflow-hidden p-0">
        <div className="border-b border-border/70 p-5 pb-4">
          <DialogHeader>
            <DialogTitle>
              {service ? `Edit ${service.definition.name}` : "Register a managed service"}
            </DialogTitle>
            <DialogDescription>
              LocalDock launches the executable directly — no shell, no elevation, no generated
              scripts. Secrets are stored in Windows Credential Manager.
            </DialogDescription>
          </DialogHeader>
        </div>

        <div className="max-h-[62vh] space-y-4 overflow-y-auto p-5 scrollbar-thin">
          <section className="space-y-2">
            <h3 className="text-[9.5px] font-semibold uppercase tracking-[0.14em] text-muted-foreground">
              Identity
            </h3>
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label="Display name" required>
                <Input
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                  placeholder="Vite dev server"
                  maxLength={80}
                />
              </Field>
              <Field
                label="Expected port"
                hint="Optional; used for readiness and conflicts"
              >
                <Input
                  value={expectedPort}
                  onChange={(event) => setExpectedPort(event.target.value.replace(/\D/g, ""))}
                  placeholder="5173"
                  inputMode="numeric"
                />
              </Field>
            </div>
          </section>

          <section className="space-y-2">
            <h3 className="text-[9.5px] font-semibold uppercase tracking-[0.14em] text-muted-foreground">
              Launch
            </h3>
            <Field
              label="Executable"
              required
              hint="Absolute path or a program resolvable from PATH"
            >
              <Input
                value={executable}
                onChange={(event) => setExecutable(event.target.value)}
                placeholder="C:\Program Files\nodejs\node.exe"
                spellCheck={false}
                className="mono"
              />
            </Field>
            <Field label="Arguments" hint="One argument per line. Quoting is preserved literally.">
              <Textarea
                value={argumentsText}
                onChange={(event) => setArgumentsText(event.target.value)}
                placeholder={"C:\\dev\\my-app\\node_modules\\vite\\bin\\vite.js\n--port\n5173"}
                spellCheck={false}
                className="mono min-h-[84px] text-[11px]"
              />
            </Field>
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label="Working directory">
                <Input
                  value={workingDirectory}
                  onChange={(event) => setWorkingDirectory(event.target.value)}
                  placeholder="C:\dev\my-app"
                  spellCheck={false}
                  className="mono"
                />
              </Field>
              <Field label="Project directory" hint="Shown in the UI; not used as cwd">
                <Input
                  value={projectDirectory}
                  onChange={(event) => setProjectDirectory(event.target.value)}
                  placeholder="C:\dev\my-app"
                  spellCheck={false}
                  className="mono"
                />
              </Field>
            </div>
            <Field
              label="Health check URL"
              hint="Optional HTTP endpoint; must be local by default"
            >
              <Input
                value={healthUrl}
                onChange={(event) => setHealthUrl(event.target.value)}
                placeholder="http://127.0.0.1:5173/"
                spellCheck={false}
                className="mono"
              />
            </Field>
          </section>

          <section className="space-y-2">
            <h3 className="text-[9.5px] font-semibold uppercase tracking-[0.14em] text-muted-foreground">
              Lifecycle
            </h3>
            <div className="grid gap-3 sm:grid-cols-2">
              <Field
                label="Shutdown strategy"
                hint="Console apps launched without a window may need Force Stop"
              >
                <Select
                  value={shutdownStrategy}
                  onChange={(event) =>
                    setShutdownStrategy(event.target.value as ShutdownStrategy)
                  }
                >
                  {(Object.keys(shutdownLabels) as ShutdownStrategy[]).map((strategy) => (
                    <option key={strategy} value={strategy}>
                      {shutdownLabels[strategy]}
                    </option>
                  ))}
                </Select>
              </Field>
              <Field label="Startup timeout (seconds)">
                <Input
                  value={startupTimeout}
                  onChange={(event) => setStartupTimeout(event.target.value.replace(/\D/g, ""))}
                  inputMode="numeric"
                />
              </Field>
            </div>

            <div className="flex items-center justify-between rounded-md border border-border/60 bg-background/30 px-3 py-2">
              <div>
                <div className="text-[11px] font-medium">Start with LocalDock</div>
                <div className="text-[9.5px] text-muted-foreground">
                  Launch automatically after startup discovery.
                </div>
              </div>
              <Switch checked={autoStart} onCheckedChange={setAutoStart} />
            </div>

            <div className="grid gap-3 sm:grid-cols-3">
              <Field label="Group / project" hint="Start and stop related services together">
                <Input
                  value={group}
                  onChange={(event) => setGroup(event.target.value)}
                  placeholder="my-shop"
                  maxLength={48}
                  spellCheck={false}
                />
              </Field>
              <Field label="Restart policy">
                <Select
                  value={restartPolicy}
                  onChange={(event) => setRestartPolicy(event.target.value as RestartPolicy)}
                >
                  <option value="never">Never restart</option>
                  <option value="on-failure">Restart on failure</option>
                </Select>
              </Field>
              <Field label="Max restarts" hint="1s, 2s, 4s backoff">
                <Input
                  value={maxRestartAttempts}
                  onChange={(event) =>
                    setMaxRestartAttempts(event.target.value.replace(/\D/g, ""))
                  }
                  inputMode="numeric"
                  disabled={restartPolicy !== "on-failure"}
                />
              </Field>
            </div>

            {dependenciesOptions.length ? (
              <Field
                label="Startup dependencies"
                hint="Dependencies start first; cycles are rejected by the backend"
              >
                <div className="grid max-h-28 gap-1 overflow-y-auto rounded-md border border-border/60 bg-background/30 p-2 scrollbar-thin sm:grid-cols-2">
                  {dependenciesOptions.map((entry) => (
                    <label
                      key={entry.definition.id}
                      className="flex cursor-pointer items-center gap-2 rounded px-1 py-0.5 text-[10.5px] hover:bg-accent/40"
                    >
                      <input
                        type="checkbox"
                        checked={dependencies.includes(entry.definition.id)}
                        onChange={(event) =>
                          setDependencies((current) =>
                            event.target.checked
                              ? [...current, entry.definition.id]
                              : current.filter((id) => id !== entry.definition.id),
                          )
                        }
                        className="h-3 w-3 accent-[hsl(var(--primary))]"
                      />
                      <span className="truncate">{entry.definition.name}</span>
                    </label>
                  ))}
                </div>
              </Field>
            ) : null}
          </section>

          <section className="space-y-2">
            <div className="flex items-center justify-between">
              <h3 className="text-[9.5px] font-semibold uppercase tracking-[0.14em] text-muted-foreground">
                Environment
              </h3>
              <Button
                variant="ghost"
                size="sm"
                onClick={() =>
                  setEnvironment((current) => [
                    ...current,
                    { key: "", value: "", isSecret: false, hasStoredValue: false, visible: false },
                  ])
                }
              >
                <Plus className="h-3 w-3" /> Add variable
              </Button>
            </div>
            {environment.length === 0 ? (
              <p className="rounded-md border border-dashed border-border/60 px-3 py-3 text-center text-[10px] text-muted-foreground">
                No environment overrides. The service inherits the LocalDock process environment.
              </p>
            ) : (
              <div className="space-y-1.5">
                {environment.map((row, index) => (
                  <div key={index} className="flex items-start gap-1.5">
                    <Input
                      value={row.key}
                      onChange={(event) =>
                        setEnvironment((current) =>
                          current.map((entry, i) =>
                            i === index ? { ...entry, key: event.target.value } : entry,
                          ),
                        )
                      }
                      placeholder="KEY"
                      className="mono w-[34%] text-[10.5px]"
                      spellCheck={false}
                    />
                    <div className="relative flex-1">
                      <Input
                        type={row.isSecret && !row.visible ? "password" : "text"}
                        value={row.value}
                        onChange={(event) =>
                          setEnvironment((current) =>
                            current.map((entry, i) =>
                              i === index ? { ...entry, value: event.target.value } : entry,
                            ),
                          )
                        }
                        placeholder={
                          row.hasStoredValue && !row.value
                            ? "Stored secret — leave blank to keep"
                            : "Value"
                        }
                        className="mono pr-8 text-[10.5px]"
                        spellCheck={false}
                        autoComplete="off"
                      />
                      {row.isSecret ? (
                        <button
                          type="button"
                          aria-label="Reveal secret value"
                          onClick={() =>
                            setEnvironment((current) =>
                              current.map((entry, i) =>
                                i === index ? { ...entry, visible: !entry.visible } : entry,
                              ),
                            )
                          }
                          className="absolute right-2 top-1/2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
                        >
                          {row.visible ? (
                            <EyeOff className="h-3 w-3" />
                          ) : (
                            <Eye className="h-3 w-3" />
                          )}
                        </button>
                      ) : null}
                    </div>
                    <button
                      type="button"
                      title={row.isSecret ? "Stored as a secret" : "Mark as secret"}
                      onClick={() =>
                        setEnvironment((current) =>
                          current.map((entry, i) =>
                            i === index ? { ...entry, isSecret: !entry.isSecret } : entry,
                          ),
                        )
                      }
                      className={cn(
                        "mt-0.5 rounded border p-1.5 transition-colors",
                        row.isSecret
                          ? "border-amber-400/25 bg-amber-400/10 text-amber-300"
                          : "border-border text-muted-foreground hover:text-foreground",
                      )}
                    >
                      <KeyRound className="h-3 w-3" />
                    </button>
                    <button
                      type="button"
                      aria-label="Remove variable"
                      onClick={() =>
                        setEnvironment((current) => current.filter((_, i) => i !== index))
                      }
                      className="mt-0.5 rounded border border-border p-1.5 text-muted-foreground hover:border-rose-400/30 hover:text-rose-300"
                    >
                      <Trash2 className="h-3 w-3" />
                    </button>
                  </div>
                ))}
              </div>
            )}
            <p className="flex items-center gap-1 text-[9px] text-muted-foreground">
              <ShieldCheck className="h-2.5 w-2.5 text-emerald-400/70" />
              Secret values are never returned to the interface, logs, or exports.
            </p>
          </section>
        </div>

        <DialogFooter className="border-t border-border/70 bg-card/40 p-4">
          <Button variant="ghost" onClick={() => onOpenChange(false)} disabled={mutation.isPending}>
            Cancel
          </Button>
          <Button onClick={submit} disabled={!canSave}>
            {mutation.isPending
              ? "Saving…"
              : service
                ? "Save changes"
                : "Register service"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function Field({
  label,
  hint,
  required,
  children,
}: {
  label: string;
  hint?: string;
  required?: boolean;
  children: React.ReactNode;
}) {
  return (
    <label className="block space-y-1">
      <span className="flex items-center justify-between text-[10px] font-medium text-muted-foreground">
        <span>
          {label}
          {required ? <span className="ml-0.5 text-rose-400">*</span> : null}
        </span>
        {hint ? <span className="max-w-[65%] truncate font-normal opacity-60">{hint}</span> : null}
      </span>
      {children}
    </label>
  );
}
