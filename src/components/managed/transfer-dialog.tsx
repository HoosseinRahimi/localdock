import { useEffect, useState } from "react";
import { Copy, Upload } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Textarea } from "@/components/ui/input";
import { copiesText } from "@/lib/format";
import { api, errorMessage } from "@/lib/ipc";
import { toast } from "@/stores/toast-store";

/**
 * Transfer managed-service definitions as JSON. Both directions use a textarea
 * rather than the async clipboard read API, which WebView2 may refuse without a
 * permission handler: the user can always paste or select the text by hand.
 */
export function TransferDialog({
  mode,
  open,
  onOpenChange,
  onImported,
}: {
  mode: "export" | "import" | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onImported: () => void;
}) {
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setError(null);
    setBusy(false);
    if (mode !== "export") {
      setText("");
      return;
    }
    let cancelled = false;
    setBusy(true);
    api
      .exportManaged()
      .then((json) => {
        if (!cancelled) setText(json);
      })
      .catch((exportError) => {
        if (!cancelled) setError(errorMessage(exportError));
      })
      .finally(() => {
        if (!cancelled) setBusy(false);
      });
    return () => {
      cancelled = true;
    };
  }, [open, mode]);

  const copy = async () => {
    try {
      await copiesText(text);
      toast({ title: "Export copied to the clipboard", tone: "success" });
    } catch {
      toast({
        title: "Clipboard is unavailable",
        description: "Select the text below and copy it manually.",
        tone: "warning",
      });
    }
  };

  const runImport = async () => {
    if (!text.trim()) {
      setError("Paste a LocalDock export first.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const report = await api.importManaged(text);
      const parts = [
        `${report.created.length} imported`,
        `${report.skipped.length} skipped`,
      ];
      if (report.errors.length) parts.push(`${report.errors.length} failed`);
      toast({
        title: "Import finished",
        description: parts.join(" · "),
        tone: report.errors.length ? "warning" : "success",
      });
      onImported();
      const followUps = [...report.errors];
      if (report.needsSecrets.length) {
        followUps.push(
          `Secret values are never exported. Re-enter them for: ${report.needsSecrets.join(", ")}.`,
        );
      }
      if (followUps.length) {
        setError(followUps.join("\n"));
        return;
      }
      onOpenChange(false);
    } catch (importError) {
      setError(errorMessage(importError));
    } finally {
      setBusy(false);
    }
  };

  const exporting = mode === "export";
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>{exporting ? "Export managed services" : "Import managed services"}</DialogTitle>
          <DialogDescription>
            {exporting
              ? "Copy this JSON to move your registrations to another machine. Secret values are never included; re-enter them there."
              : "Paste a LocalDock export below. Services whose name already exists are skipped and startup dependencies are relinked."}
          </DialogDescription>
        </DialogHeader>

        <Textarea
          value={text}
          onChange={(event) => {
            if (!exporting) setText(event.target.value);
          }}
          readOnly={exporting}
          spellCheck={false}
          placeholder={
            exporting
              ? "Preparing the export…"
              : '{ "version": 1, "exportedAt": "…", "services": [] }'
          }
          className="h-56 resize-none font-mono text-[11px] leading-relaxed"
          aria-label={exporting ? "Exported definitions JSON" : "Definitions JSON to import"}
        />

        {error ? (
          <pre className="max-h-28 overflow-auto whitespace-pre-wrap rounded-md border border-rose-400/25 bg-rose-500/[0.06] px-2.5 py-2 font-mono text-[10px] text-rose-200/90">
            {error}
          </pre>
        ) : null}

        <DialogFooter>
          <Button variant="ghost" size="sm" onClick={() => onOpenChange(false)} disabled={busy}>
            Close
          </Button>
          {exporting ? (
            <Button size="sm" onClick={() => void copy()} disabled={busy || !text}>
              <Copy className="h-3.5 w-3.5" /> Copy to clipboard
            </Button>
          ) : (
            <Button size="sm" onClick={() => void runImport()} disabled={busy || !text.trim()}>
              <Upload className="h-3.5 w-3.5" /> Import
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
