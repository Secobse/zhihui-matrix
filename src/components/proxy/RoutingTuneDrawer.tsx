import { useEffect, useId, useRef, useState } from "react";
import {
  RotateCcw,
  ShieldAlert,
  SlidersHorizontal,
  X,
} from "lucide-react";
import type { ProxyEngineSnapshot, ProxyUserRule } from "../../types";
import { CoreMaintenancePanel } from "./CoreMaintenancePanel";
import { IntranetSuffixEditor } from "./IntranetSuffixEditor";
import { UserRulesEditor } from "./UserRulesEditor";

export interface RoutingTuneDrawerProps {
  readonly open: boolean;
  readonly snapshot: ProxyEngineSnapshot;
  readonly busy: boolean;
  readonly onClose: () => void;
  readonly onSaveRules: (next: ProxyUserRule[]) => Promise<void>;
  readonly onSaveIntranet: (next: string[]) => Promise<void>;
  readonly onUndo: () => Promise<void>;
  readonly onRestoreDefault: () => void;
  readonly onUninstallDaemon: () => Promise<void>;
  readonly onSnapshotChange: (next?: ProxyEngineSnapshot) => void;
  readonly onToast: (message: string, type?: "success" | "error" | "info") => void;
}

/** Floating Prism 26px right slide-over「分流微调」drawer. */
export function RoutingTuneDrawer({
  open,
  snapshot,
  busy,
  onClose,
  onSaveRules,
  onSaveIntranet,
  onUndo,
  onRestoreDefault,
  onUninstallDaemon,
  onSnapshotChange,
  onToast,
}: RoutingTuneDrawerProps) {
  const dialogRef = useRef<HTMLDialogElement | null>(null);
  const titleId = useId();
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    const el = dialogRef.current;
    if (!el) return;
    if (open && !el.open) el.showModal();
    else if (!open && el.open) el.close();
  }, [open]);

  const wrap =
    <T,>(fn: (arg: T) => Promise<void>) =>
    async (arg: T) => {
      setSaving(true);
      try {
        await fn(arg);
      } finally {
        setSaving(false);
      }
    };

  const groupNames = snapshot.groups.map((g) => g.name);
  const locked = busy || saving;

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby={titleId}
      onClose={onClose}
      onClick={(e) => {
        if (e.target === dialogRef.current) onClose();
      }}
      className="vb-drawer m-0 ml-auto h-dvh max-h-none w-full max-w-[476px] border-0 bg-transparent p-3"
    >
      {open && (
        <div
          className="vb-drawer-panel flex h-full w-full flex-col overflow-hidden rounded-[26px]"
          style={{
            backgroundColor: "var(--prism-card)",
            boxShadow: "var(--shadow-popover)",
          }}
        >
          <div
            className="flex items-center justify-between px-5 py-4"
            style={{ }}
          >
            <div className="flex items-center gap-2.5">
              <span
                className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px]"
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent-text)",
                }}
              >
                <SlidersHorizontal aria-hidden="true" className="h-4 w-4" />
              </span>
              <div>
                <h3
                  id={titleId}
                  className="text-sm font-semibold"
                  style={{ color: "var(--text-primary)" }}
                >
                  分流微调
                </h3>
                <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
                  修改即刻热生效 · 不冲 Fake-IP 不断无关连接
                </p>
              </div>
            </div>
            <div className="flex items-center gap-1.5">
              {snapshot.guard.canUndoRuleChange && (
                <button
                  type="button"
                  disabled={locked}
                  onClick={() => void wrap(onUndo)(undefined)}
                  className="vb-elastic inline-flex h-7 items-center gap-1 rounded-full px-3 text-[11px] font-semibold disabled:opacity-50"
                  style={{
                    backgroundColor: "var(--accent-soft)",
                    color: "var(--accent-text)",
                  }}
                >
                  <RotateCcw aria-hidden="true" className="h-3 w-3" />
                  撤销上次
                </button>
              )}
              <button
                type="button"
                onClick={onClose}
                aria-label="关闭分流微调"
                className="vb-elastic vb-prism-block inline-flex h-7 w-7 items-center justify-center rounded-full"
                style={{ color: "var(--text-secondary)" }}
              >
                <X aria-hidden="true" className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          <div className="flex-1 space-y-5 overflow-y-auto px-5 py-4">
            <div className="vb-prism-block p-4">
              <IntranetSuffixEditor
                suffixes={snapshot.guard.intranetSuffixes}
                intranetDns={snapshot.guard.intranetDns}
                busy={locked}
                onSave={wrap(onSaveIntranet)}
              />
            </div>

            <div className="vb-prism-block p-4">
              <UserRulesEditor
                rules={snapshot.userRules}
                groupNames={groupNames}
                busy={locked}
                onSaveRules={wrap(onSaveRules)}
              />
            </div>

            <div className="vb-prism-block space-y-3 p-4">
              <CoreMaintenancePanel
                snapshot={snapshot}
                busy={locked}
                onSnapshotChange={onSnapshotChange}
                onUninstallDaemon={onUninstallDaemon}
                onToast={onToast}
              />
              <div
                className="flex items-center justify-between border-t pt-3"
                style={{ borderColor: "var(--border-subtle)" }}
              >
                <span className="flex items-center gap-1.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
                  <ShieldAlert aria-hidden="true" className="h-3.5 w-3.5" />
                  清理系统代理与残留 DNS
                </span>
                <button
                  type="button"
                  disabled={locked}
                  onClick={onRestoreDefault}
                  className="vb-elastic rounded-full px-3 py-1 text-[11px] font-semibold disabled:opacity-50"
                  style={{
                    backgroundColor: "var(--prism-inset)",
                    color: "var(--text-primary)",
                  }}
                >
                  一键恢复系统默认
                </button>
              </div>
            </div>
          </div>
        </div>
      )}
    </dialog>
  );
}
