import { AlertTriangle, CheckCircle2, Info, X, XCircle } from "lucide-react";
import { cn } from "@/lib/utils";
import { useToastStore, type ToastTone } from "@/stores/toast-store";

const toneMeta: Record<ToastTone, { icon: typeof Info; className: string }> = {
  default: { icon: Info, className: "border-border bg-card text-foreground" },
  success: {
    icon: CheckCircle2,
    className: "border-emerald-400/25 bg-[#0d1915] text-emerald-100",
  },
  warning: { icon: AlertTriangle, className: "border-amber-400/25 bg-[#1a150a] text-amber-100" },
  error: { icon: XCircle, className: "border-rose-400/30 bg-[#1b0e12] text-rose-100" },
};

export function Toaster() {
  const toasts = useToastStore((state) => state.toasts);
  const dismiss = useToastStore((state) => state.dismiss);

  return (
    <div className="pointer-events-none fixed bottom-9 right-4 z-[120] flex w-[340px] flex-col gap-2">
      {toasts.map((toast) => {
        const meta = toneMeta[toast.tone];
        const Icon = meta.icon;
        return (
          <div
            key={toast.id}
            role="status"
            className={cn(
              "pointer-events-auto flex items-start gap-2.5 rounded-lg border p-3 shadow-2xl animate-in-fast",
              meta.className,
            )}
          >
            <Icon className="mt-0.5 h-3.5 w-3.5 shrink-0 opacity-80" />
            <div className="min-w-0 flex-1">
              <p className="text-[12px] font-medium leading-5">{toast.title}</p>
              {toast.description ? (
                <p className="mt-0.5 break-words text-[10.5px] leading-relaxed opacity-70">
                  {toast.description}
                </p>
              ) : null}
            </div>
            <button
              type="button"
              onClick={() => dismiss(toast.id)}
              aria-label="Dismiss notification"
              className="rounded p-0.5 opacity-50 hover:bg-white/10 hover:opacity-100"
            >
              <X className="h-3 w-3" />
            </button>
          </div>
        );
      })}
    </div>
  );
}
