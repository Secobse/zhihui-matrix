import { AlertTriangle, Download, RefreshCw, ShieldCheck, Wrench } from "lucide-react";
import type { ConcordBinaryStatus, ProxyDeployProgress } from "../../types";

export interface DaemonStatusControlProps {
  readonly binary: ConcordBinaryStatus;
  readonly sleepingZeroMb?: boolean;
  /** True while a deploy (or a mode switch that may deploy) is running. */
  readonly deploying: boolean;
  readonly progress: ProxyDeployProgress | null;
  readonly disabled: boolean;
  readonly onDeploy: () => void;
}

const STAGE_SHORT_LABEL: Record<ProxyDeployProgress["stage"], string> = {
  download: "下载内核中…",
  authorize: "等待系统授权…",
  wait_online: "等待守护上线…",
};

/**
 * Header control for the Concord LaunchDaemon:
 * - online → non-clickable status badge (no repeated download / verification)
 * - crashing / helper_missing → warning-colored "修复守护进程"
 * - not_installed → "部署 Concord 守护引擎"
 * - running → staged progress label
 */
export function DaemonStatusControl({
  binary,
  sleepingZeroMb = false,
  deploying,
  progress,
  disabled,
  onDeploy,
}: DaemonStatusControlProps) {
  const health = binary.daemonHealth;

  if (deploying && progress) {
    return (
      <span
        role="status"
        className="inline-flex h-8.5 items-center gap-1.5 rounded-full px-3.5 text-xs font-semibold"
        style={{
          backgroundColor: "var(--accent-soft)",
          color: "var(--accent-text)",
        }}
      >
        <RefreshCw className="h-3.5 w-3.5 prism-busy-pulse" />
        {STAGE_SHORT_LABEL[progress.stage] ?? "正在部署…"}
      </span>
    );
  }

  if (health === "online") {
    return (
      <span
        role="status"
        title={
          sleepingZeroMb
            ? "内核已零内存休眠，开启代理时通过网络助手免密秒级唤醒"
            : "守护在线，无需重复部署"
        }
        className="inline-flex h-8.5 items-center gap-1.5 rounded-full px-3.5 text-xs font-semibold"
        style={{
          backgroundColor: "var(--ok-bg)",
          color: "var(--ok-text)",
        }}
      >
        <ShieldCheck className="h-3.5 w-3.5" style={{ color: "var(--ok-icon)" }} />
        {sleepingZeroMb
          ? `Concord ${binary.version} · 已休眠 0 MB`
          : `Concord ${binary.version} 守护在线`}
      </span>
    );
  }

  const needsRepair = health === "crashing" || health === "helper_missing";
  const isCrashing = health === "crashing";

  return (
    <button
      type="button"
      disabled={disabled}
      onClick={onDeploy}
      title={
        needsRepair
          ? "重新部署 Concord 守护与免密网络助手（需要一次系统授权）"
          : "下载并校验 Concord 内核，安装常驻守护（需要一次系统授权）"
      }
      className={`inline-flex h-8.5 items-center gap-1.5 rounded-full px-3.5 text-xs font-semibold disabled:opacity-50 ${
        needsRepair ? "vb-elastic" : "vb-top-pill"
      }`}
      style={
        needsRepair
          ? {
              backgroundColor: isCrashing ? "var(--err-bg)" : "var(--warn-bg)",
              color: isCrashing ? "var(--err-text)" : "var(--warn-text)",
            }
          : undefined
      }
    >
      {deploying ? (
        <RefreshCw className="h-3.5 w-3.5 prism-busy-pulse" />
      ) : isCrashing ? (
        <AlertTriangle className="h-3.5 w-3.5" style={{ color: "var(--err-icon)" }} />
      ) : needsRepair ? (
        <Wrench className="h-3.5 w-3.5" style={{ color: "var(--warn-icon)" }} />
      ) : (
        <Download className="h-3.5 w-3.5" style={{ color: "var(--accent)" }} />
      )}
      {deploying ? "正在部署…" : needsRepair ? "修复守护进程" : "部署 Concord 守护引擎"}
    </button>
  );
}
