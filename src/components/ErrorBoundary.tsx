import { Component, type ErrorInfo, type ReactNode } from "react";
import { AlertTriangle, RotateCcw } from "lucide-react";

interface ErrorBoundaryProps {
  children: ReactNode;
  moduleName?: string;
}

interface ErrorBoundaryState {
  hasError: boolean;
  errorMessage: string;
}

export class ErrorBoundary extends Component<
  ErrorBoundaryProps,
  ErrorBoundaryState
> {
  state: ErrorBoundaryState = {
    hasError: false,
    errorMessage: "",
  };

  static getDerivedStateFromError(error: unknown): ErrorBoundaryState {
    return {
      hasError: true,
      errorMessage: error instanceof Error ? error.message : String(error),
    };
  }

  componentDidCatch(error: unknown, info: ErrorInfo) {
    console.error("[智绘矩阵 ErrorBoundary]", error, info);
  }

  private handleReset = () => {
    this.setState({ hasError: false, errorMessage: "" });
  };

  render() {
    if (this.state.hasError) {
      return (
        <div className="vb-card mx-auto my-8 max-w-lg rounded-2xl p-5 text-center">
          <div
            className="mx-auto mb-3 flex h-10 w-10 items-center justify-center rounded-xl"
            style={{
              backgroundColor: "var(--err-bg)",
              color: "var(--err-icon)",
            }}
          >
            <AlertTriangle className="h-5 w-5" />
          </div>
          <h3
            className="text-sm font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            {this.props.moduleName ?? "当前模块"}渲染发生异常
          </h3>
          <p
            className="mt-1.5 font-mono text-xs break-all"
            style={{ color: "var(--text-muted)" }}
          >
            {this.state.errorMessage || "未知错误"}
          </p>
          <button
            type="button"
            onClick={this.handleReset}
            className="vb-btn-primary mt-4 inline-flex h-8 items-center gap-1.5 rounded-lg px-4 text-xs font-semibold"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            重新加载模块
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}
