import { cn } from "@/lib/utils";

export function BrandMark({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 32 32"
      fill="none"
      aria-hidden="true"
      className={cn("h-7 w-7", className)}
    >
      <defs>
        <linearGradient id="localdock-mark" x1="4" y1="4" x2="28" y2="28">
          <stop stopColor="#A78BFA" />
          <stop offset="0.55" stopColor="#7C5CFC" />
          <stop offset="1" stopColor="#22D3EE" />
        </linearGradient>
      </defs>
      <rect x="3" y="3" width="26" height="26" rx="8" fill="url(#localdock-mark)" opacity="0.16" />
      <rect
        x="3.75"
        y="3.75"
        width="24.5"
        height="24.5"
        rx="7.25"
        stroke="url(#localdock-mark)"
        strokeWidth="1.5"
      />
      <path
        d="M11 20.5V11.5h4.1c3.2 0 5.4 1.75 5.4 4.5s-2.2 4.5-5.4 4.5H11Z"
        stroke="url(#localdock-mark)"
        strokeWidth="1.9"
        strokeLinejoin="round"
      />
      <circle cx="23" cy="22.5" r="2.5" fill="#22D3EE" />
    </svg>
  );
}

export function Brand({ collapsed = false }: { collapsed?: boolean }) {
  return (
    <div className="flex items-center gap-2.5 overflow-hidden">
      <BrandMark className="shrink-0" />
      {!collapsed ? (
        <div className="min-w-0 leading-none">
          <div className="text-[14px] font-semibold tracking-tight text-foreground">
            Local<span className="text-primary">Dock</span>
          </div>
          <div className="mt-1 text-[9.5px] font-medium uppercase tracking-[0.16em] text-muted-foreground">
            localhost control
          </div>
        </div>
      ) : null}
    </div>
  );
}
