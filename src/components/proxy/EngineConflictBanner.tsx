import { AlertTriangle, ArrowRightLeft, ShieldAlert, ShieldCheck } from "lucide-react";
import type { ArbiterConflictInfo, ArbiterPhase } from "../../types";

export interface EngineConflictBannerProps {
  readonly phase: ArbiterPhase;
  readonly conflict: ArbiterConflictInfo | null;
  readonly busy: boolean;
  readonly onResolve: (keep: "native" | "verge") => void;
}

export function EngineConflictBanner({
  phase,
  conflict,
  busy,
  onResolve,
}: EngineConflictBannerProps) {
  if (!conflict && phase !== "conflict" && phase !== "verge_active") {
    return null;
  }

  const isHardConflict = phase === "conflict";

  return (
    <section
      role="alert"
      className="vb-card p-5"
      style={{
        backgroundColor: isHardConflict ? "var(--warn-bg)" : "var(--prism-card)",
      }}
    >
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="flex min-w-0 flex-1 items-start gap-3">
          <div
            className="mt-0.5 flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px]"
            style={{
              backgroundColor: isHardConflict
                ? "var(--prism-card)"
                : "var(--accent-soft)",
              color: isHardConflict ? "var(--warn-icon)" : "var(--accent)",
            }}
          >
            {isHardConflict ? (
              <ShieldAlert className="h-4.5 w-4.5" />
            ) : (
              <AlertTriangle className="h-4.5 w-4.5" />
            )}
          </div>

          <div className="min-w-0 space-y-1.5">
            <div className="flex flex-wrap items-center gap-2">
              <h3
                className="text-sm font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                {isHardConflict
                  ? "双引擎互斥保护：检测到 Clash Verge 同时运行，请选择保留哪一方"
                  : "当前由外部 Clash Verge 接管（点选上方模式可自动退出并移交 Concord）"}
              </h3>
              <span
                className="rounded-md px-2 py-0.5 text-[10px] font-semibold"
                style={{
                  backgroundColor: "var(--bg-surface-solid)",
                  color: isHardConflict ? "var(--warn-text)" : "var(--accent-text)",
                }}
              >
                {isHardConflict ? "已暂停 · 待选择" : "外部接管中"}
              </span>
            </div>

            <p
              className="text-xs leading-relaxed"
              style={{ color: "var(--text-secondary)" }}
            >
              为防止两个代理软件同时抢写系统代理、路由表或 DNS 造成闪断，智绘矩阵 严格遵循单引擎互斥且绝不篡改外部 verge.yaml 配置。直接点选上方「系统代理」或「TUN」将自动优雅退出 Clash Verge 并切换，您也可在此手动选择保留哪一方。
            </p>

            {conflict && conflict.reasons.length > 0 && (
              <ul
                className="space-y-0.5 font-mono text-[11px]"
                style={{ color: "var(--text-muted)" }}
              >
                {conflict.reasons.map((reason) => (
                  <li key={reason}>• {reason}</li>
                ))}
              </ul>
            )}

            {conflict?.vergeAutoLaunchEnabled && (
              <p
                className="text-[11px]"
                style={{ color: "var(--text-muted)" }}
              >
                提示：检测到 Clash Verge 开启了开机自启；如需长期以 智绘矩阵 Concord 为主力引擎，可在 Clash Verge 设置内手动关闭其开机自启。
              </p>
            )}
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={busy}
            onClick={() => onResolve("native")}
            className="vb-btn-primary inline-flex h-8 items-center gap-1.5 rounded-lg px-3.5 text-xs font-semibold disabled:opacity-50"
          >
            <ShieldCheck className="h-3.5 w-3.5" />
            切换到 智绘矩阵 Concord
          </button>

          {isHardConflict && (
            <button
              type="button"
              disabled={busy}
              onClick={() => onResolve("verge")}
              className="vb-btn-secondary inline-flex h-8 items-center gap-1.5 rounded-lg px-3 text-xs font-medium disabled:opacity-50"
            >
              <ArrowRightLeft className="h-3.5 w-3.5" />
              保留 Clash Verge
            </button>
          )}
        </div>
      </div>
    </section>
  );
}
