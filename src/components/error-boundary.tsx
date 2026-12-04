import { Component, type ErrorInfo, type ReactNode } from "react";
import { AlertOctagon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { api } from "@/lib/ipc";

interface Props {
  children: ReactNode;
}

interface State {
  error: Error | null;
}

export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    void api
      .reportClientError(`${error.message}\n${info.componentStack ?? ""}`)
      .catch(() => undefined);
  }

  render(): ReactNode {
    if (!this.state.error) return this.props.children;
    return (
      <div className="flex h-full flex-col items-center justify-center gap-4 bg-background p-8 text-center">
        <div className="flex h-12 w-12 items-center justify-center rounded-full border border-rose-400/25 bg-rose-400/10 text-rose-300">
          <AlertOctagon className="h-5 w-5" />
        </div>
        <div className="space-y-1">
          <h1 className="text-base font-semibold">The interface hit an unexpected error</h1>
          <p className="mx-auto max-w-md text-xs leading-relaxed text-muted-foreground">
            LocalDock kept the backend running. Reload the interface to recover; managed services
            are not affected by a UI reload.
          </p>
          {this.state.error.message ? (
            <pre className="mono mx-auto mt-2 max-w-lg overflow-auto rounded border border-border bg-card p-2 text-left text-[10px] text-muted-foreground">
              {this.state.error.message}
            </pre>
          ) : null}
        </div>
        <Button onClick={() => window.location.reload()}>Reload interface</Button>
      </div>
    );
  }
}
