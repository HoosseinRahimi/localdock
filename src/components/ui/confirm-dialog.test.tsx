import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";

describe("ConfirmDialog", () => {
  it("requires acknowledgement and exact text before confirming", async () => {
    const user = userEvent.setup();
    const onConfirm = vi.fn();
    render(
      <ConfirmDialog
        open
        onOpenChange={() => undefined}
        title="Stop process"
        description="Force termination is irreversible."
        confirmLabel="Stop now"
        requireText="node.exe"
        requireAcknowledge
        onConfirm={onConfirm}
      />,
    );

    const confirm = screen.getByRole("button", { name: "Stop now" });
    expect(confirm).toBeDisabled();

    await user.click(screen.getByRole("checkbox"));
    expect(confirm).toBeDisabled();

    await user.type(screen.getByLabelText(/Type/i), "node.exe");
    expect(confirm).toBeEnabled();

    await user.click(confirm);
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it("does not require a phrase when none is configured", async () => {
    const user = userEvent.setup();
    const onConfirm = vi.fn();
    render(
      <ConfirmDialog
        open
        onOpenChange={() => undefined}
        title="Restart container"
        description="Brief interruption."
        confirmLabel="Restart"
        onConfirm={onConfirm}
      />,
    );
    const confirm = screen.getByRole("button", { name: "Restart" });
    expect(confirm).toBeEnabled();
    await user.click(confirm);
    expect(onConfirm).toHaveBeenCalled();
  });
});
