import { useEffect, useState } from "react";
import { Save } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { api, errorMessage } from "@/lib/ipc";
import { toast } from "@/stores/toast-store";

export function RenameGroupDialog({
  group,
  open,
  onOpenChange,
  onRenamed,
}: {
  group: string | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onRenamed: () => void;
}) {
  const [value, setValue] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (open) {
      setValue(group ?? "");
      setBusy(false);
    }
  }, [open, group]);

  const submit = async () => {
    if (!group) return;
    const next = value.trim();
    setBusy(true);
    try {
      const updated = await api.renameManagedGroup(group, next);
      toast({
        title: next ? `Group renamed to ${next}` : "Group removed",
        description: `${updated} service${updated === 1 ? "" : "s"} updated`,
        tone: "success",
      });
      onRenamed();
      onOpenChange(false);
    } catch (error) {
      toast({ title: "Rename failed", description: errorMessage(error), tone: "error" });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Rename group</DialogTitle>
          <DialogDescription>
            Leave the field empty to move every “{group}” service back to Ungrouped. Running
            services keep running; only the label changes.
          </DialogDescription>
        </DialogHeader>
        <Input
          value={value}
          onChange={(event) => setValue(event.target.value)}
          placeholder="Ungrouped"
          maxLength={48}
          spellCheck={false}
          aria-label="New group name"
        />
        <DialogFooter>
          <Button variant="ghost" size="sm" onClick={() => onOpenChange(false)} disabled={busy}>
            Cancel
          </Button>
          <Button
            size="sm"
            onClick={() => void submit()}
            disabled={busy || value.trim() === (group ?? "")}
          >
            <Save className="h-3.5 w-3.5" /> Save group
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
