import type {
  ProxyEngineSnapshot,
  RestoreTransactionReport,
  ProxyDeployProgress,
} from "../../types";
import { DaemonHealthAlert } from "./DaemonHealthAlert";
import { EngineConflictBanner } from "./EngineConflictBanner";

export interface ProxyAlertsStackProps {
  readonly snapshot: ProxyEngineSnapshot;
  readonly deployingLabel: string | null;
  readonly deployProgress: ProxyDeployProgress | null;
  readonly dnsConfirm: RestoreTransactionReport | null;
  readonly busy: boolean;
  readonly onConfirmForceResetDns: () => void;
  readonly onDismissDnsConfirm: () => void;
  readonly onResolveConflict: (keep: "native" | "verge") => void;
}

export function ProxyAlertsStack({
  snapshot,
  deployingLabel,
  deployProgress,
  dnsConfirm,
  busy,
  onConfirmForceResetDns,
  onDismissDnsConfirm,
  onResolveConflict,
}: ProxyAlertsStackProps) {
  const showError =
    Boolean(snapshot.lastError) &&
    !(snapshot.conflict && snapshot.lastError?.includes("Clash Verge"));

  return (
    <>
      <DaemonHealthAlert
        binary={snapshot.binary}
        runningLabel={deployingLabel}
        progress={deployProgress}
      />

      {showError && (
        <div
          role="alert"
          className="rounded-2xl px-4 py-2.5 text-xs font-medium"
          style={{
            backgroundColor: "var(--err-bg)",
            color: "var(--err-text)",
          }}
        >
          {snapshot.lastError}
        </div>
      )}

      {dnsConfirm && (
        <div
          role="alert"
          className="flex flex-wrap items-center justify-between gap-3 rounded-2xl px-4 py-3 text-xs"
          style={{
            backgroundColor: "var(--warn-bg)",
            color: "var(--warn-text)",
          }}
        >
          <span>{dnsConfirm.dnsDiffSummary ?? dnsConfirm.message}</span>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={onConfirmForceResetDns}
              className="vb-btn-primary h-8 rounded-full px-3.5 text-xs font-semibold"
            >
              重置为自动获取 DNS
            </button>
            <button
              type="button"
              onClick={onDismissDnsConfirm}
              className="vb-btn-secondary h-8 rounded-full px-3 text-xs"
            >
              保留当前 DNS
            </button>
          </div>
        </div>
      )}

      <EngineConflictBanner
        phase={snapshot.phase}
        conflict={snapshot.conflict}
        busy={busy}
        onResolve={onResolveConflict}
      />
    </>
  );
}
