import { Component, StrictMode, type ErrorInfo, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "./styles/tokens.css";

interface ErrorBoundaryState {
  error: Error | null;
}

class ErrorBoundary extends Component<{ children: ReactNode }, ErrorBoundaryState> {
  state: ErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: unknown): ErrorBoundaryState {
    return { error: error instanceof Error ? error : new Error(String(error)) };
  }

  componentDidCatch(error: unknown, info: ErrorInfo): void {
    console.error("[aether] erreur runtime React:", error, info.componentStack);
  }

  render() {
    if (this.state.error) {
      return (
        <div
          role="alert"
          className="flex h-full flex-col gap-3 overflow-auto bg-(--solid-bg) p-6 text-(--text) select-text"
        >
          <h1 className="text-sm font-semibold text-red-400">
            Aether — Erreur d&apos;affichage
          </h1>
          <p className="text-xs text-(--text-muted)">
            Une erreur inattendue a empêché le rendu de l&apos;interface :
          </p>
          <pre className="num overflow-auto rounded-lg border border-red-500/40 bg-black/30 p-3 text-[11px] whitespace-pre-wrap text-red-300">
            {this.state.error.message}
            {this.state.error.stack ? `\n\n${this.state.error.stack}` : ""}
          </pre>
          <div>
            <button
              type="button"
              onClick={() => window.location.reload()}
              className="rounded-md border border-(--card-border) bg-(--pill-bg) px-3 py-1.5 text-xs font-medium hover:bg-(--pill-active)"
            >
              Recharger l&apos;interface
            </button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}

const container = document.getElementById("root");
if (container) {
  createRoot(container).render(
    <StrictMode>
      <ErrorBoundary>
        <App />
      </ErrorBoundary>
    </StrictMode>,
  );
}
