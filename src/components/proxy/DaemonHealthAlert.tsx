import { AlertTriangle, Info, RefreshCw } from "lucide-react";
import type { ConcordBinaryStatus, ProxyDeployProgress } from "../../types";

export interface DaemonHealthAlertProps {
  readonly binary: ConcordBinaryStatus;
  /** Non-null while a deploy-capable action is running. */
  readonly runningLabel: string | null;
  readonly progress: ProxyDeployProgress | null;
}

const DEFAULT_RUNNING_HINT =
  "如弹出 macOS 系统授权窗口请输入密码；授权窗口可能被主窗口遮挡，可在程序坞或 ⌘+Tab 中找到。";

/**
 * One-line status strip under the header:
 * - while deploying: staged progress so the greyed-out page never looks frozen
 * - crashing: daemon installed but not online + last daemon log line
 * - helper_missing: passwordless network helper absent / outdated
 */
export function DaemonHealthAlert({ binary, runningLabel, progress }: DaemonHealthAlertProps) {
  if (runningLabel) {
    return (
      <div
        role="status"
        aria-live="polite"
        className="flex items-start gap-2 rounded-2xl px-4 py-2.5 text-xs"
        style={{
          backgroundColor: "var(--accent-soft)",
          color: "var(--accent-text)",
        }}
      >
        <RefreshCw className="mt-0.5 h-3.5 w-3.5 shrink-0 prism-busy-pulse" />
        <span>
          <span className="font-semibold">{runningLabel}</span>
          {" · "}
          {progress?.message ?? DEFAULT_RUNNING_HINT}
        </span>
      </div>
    );
  }

  if (binary.daemonHealth === "crashing") {
    return (
      <div
        role="alert"
        className="space-y-1 rounded-2xl px-4 py-2.5 text-xs"
        style={{
          backgroundColor: "var(--err-bg)",
          color: "var(--err-text)",
        }}
      >
        <div className="flex items-start gap-2 font-medium">
          <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
          <span>
            Concord 守护进程已安装但未在线（系统正在反复重启它）。请点击右上角「修复守护进程」重新部署，需要一次系统授权。
          </span>
        </div>
        {binary.daemonLastError && (
          <div className="truncate pl-5.5 font-mono text-[11px]" title={binary.daemonLastError}>
            最近日志：{binary.daemonLastError}
          </div>
        )}
      </div>
    );
  }

  if (binary.daemonHealth === "helper_missing") {
    return (
      <div
        role="alert"
        className="flex items-start gap-2 rounded-2xl px-4 py-2.5 text-xs font-medium"
        style={{
          backgroundColor: "var(--warn-bg)",
          color: "var(--warn-text)",
        }}
      >
        <Info className="mt-0.5 h-3.5 w-3.5 shrink-0" />
        <span>
          Concord 内核在线，但免密网络助手未就绪或版本过旧，切换模式时会再次请求系统授权。点击右上角「修复守护进程」可一次性修复。
        </span>
      </div>
    );
  }

  return null;
}
