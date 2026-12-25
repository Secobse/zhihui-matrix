import { useState } from "react";
import { ArrowUpCircle, CheckCircle2, Cpu, RefreshCw } from "lucide-react";
import {
  checkConcordCoreUpdate,
  upgradeConcordCoreOnline,
  type ConcordCoreUpdateStatus,
} from "../../proxyApi";
import type { ProxyEngineSnapshot } from "../../types";
import { ConfirmButton } from "../ui/ConfirmButton";

export interface CoreMaintenancePanelProps {
  readonly snapshot: ProxyEngineSnapshot;
  readonly busy: boolean;
  readonly onSnapshotChange: (next?: ProxyEngineSnapshot) => void;
  readonly onUninstallDaemon: () => Promise<void>;
  readonly onToast: (message: string, type?: "success" | "error" | "info") => void;
}

/** Core version / online upgrade and daemon removal — rarely used, kept at the drawer bottom. */
export function CoreMaintenancePanel({
  snapshot,
  busy,
  onSnapshotChange,
  onUninstallDaemon,
  onToast,
}: CoreMaintenancePanelProps) {
  const [checking, setChecking] = useState(false);
  const [upgrading, setUpgrading] = useState(false);
  const [status, setStatus] = useState<ConcordCoreUpdateStatus | null>(null);
  const locked = busy || checking || upgrading;
  const version = status?.installedVersion || snapshot.binary.version || "—";

  const handleCheck = async () => {
    setChecking(true);
    try {
      const s = await checkConcordCoreUpdate();
      setStatus(s);
      onToast(
        s.updateAvailable ? `发现新版本 ${s.latestVersion}` : `已是最新版本 ${s.latestVersion}`,
        s.updateAvailable ? "info" : "success"
      );
    } catch (e) {
      onToast(String(e), "error");
    } finally {
      setChecking(false);
    }
  };

  const handleUpgrade = async () => {
    setUpgrading(true);
    try {
      const out = await upgradeConcordCoreOnline();
      setStatus((prev) =>
        prev ? { ...prev, installedVersion: out.currentVersion, updateAvailable: false } : null
      );
      onSnapshotChange();
      onToast(out.message || `已升级至 ${out.currentVersion}`, "success");
    } catch (e) {
      onToast(String(e), "error");
    } finally {
      setUpgrading(false);
    }
  };

  return (
    <section className="space-y-2.5">
      <header className="flex items-center justify-between gap-2">
        <h4
          className="flex items-center gap-1.5 text-xs font-semibold"
          style={{ color: "var(--text-primary)" }}
        >
          <Cpu aria-hidden="true" className="h-3.5 w-3.5" style={{ color: "var(--accent)" }} />
          内核
        </h4>
        <span className="font-mono text-[10.5px]" style={{ color: "var(--text-faint)" }}>
          Concord {version}
        </span>
      </header>
      <div className="flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          disabled={locked}
          onClick={handleCheck}
          className="vb-btn-secondary inline-flex h-7 items-center gap-1.5 rounded-lg px-2.5 text-[11px] font-medium disabled:opacity-50"
        >
          <RefreshCw aria-hidden="true" className={`h-3 w-3 ${checking ? "prism-busy-pulse" : ""}`} />
          {checking ? "检查中…" : "检查更新"}
        </button>
        {status?.updateAvailable && (
          <button
            type="button"
            disabled={locked}
            onClick={handleUpgrade}
            className="vb-btn-primary inline-flex h-7 items-center gap-1.5 rounded-lg px-2.5 text-[11px] font-semibold disabled:opacity-50"
          >
            <ArrowUpCircle aria-hidden="true" className="h-3.5 w-3.5" />
            {upgrading ? "升级中…" : `升级到 ${status.latestVersion}`}
          </button>
        )}
        {status && !status.updateAvailable && (
          <span
            className="inline-flex items-center gap-1 text-[11px]"
            style={{ color: "var(--ok-text)" }}
          >
            <CheckCircle2 aria-hidden="true" className="h-3.5 w-3.5" />
            已是最新
          </span>
        )}
        {snapshot.binary.tunDaemonInstalled && (
          <ConfirmButton
            size="sm"
            disabled={locked}
            ariaLabel="卸载守护服务"
            confirmLabel="确认卸载"
            onConfirm={onUninstallDaemon}
            className="ml-auto"
          >
            卸载守护服务
          </ConfirmButton>
        )}
      </div>
    </section>
  );
}
