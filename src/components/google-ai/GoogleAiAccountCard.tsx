import {
  AlertTriangle, CalendarClock, CheckCircle2, Chrome, ClipboardPaste,
  ExternalLink, Pencil, RefreshCw, SlidersHorizontal, Sparkles, Terminal, Trash2,
} from "lucide-react";
import {
  computeBillingProgressPct, evaluateLiveQuotaBucket, formatBillingCycleLabel,
  formatPlanTierLabel, formatRelativeTimestamp,
} from "../../googleAiHelpers";
import type { GoogleAiAccountView, GoogleAiAgyAuthStatus, GoogleAiPortalTarget } from "../../types";
import { ConfirmButton } from "../ui/ConfirmButton";
import { GoogleAiQuotaBucketsGrid } from "./GoogleAiQuotaBucketsGrid";

export interface GoogleAiAccountCardProps {
  readonly isDesktop: boolean;
  readonly account: GoogleAiAccountView;
  readonly isRecommended: boolean;
  readonly refreshing: boolean;
  readonly nowMs: number;
  readonly formatTokens: (n: number) => string;
  readonly formatCost: (usd: number) => string;
  readonly onRefreshSingle: (accountId: string) => void;
  readonly onSetActive: (accountId: string) => void;
  readonly onOpenAgyAuth: (account: GoogleAiAccountView) => void;
  readonly onQuickClipboardCalibrate: (account: GoogleAiAccountView) => void;
  readonly onOpenCalibrate: (account: GoogleAiAccountView) => void;
  readonly onOpenEdit: (account: GoogleAiAccountView) => void;
  readonly onDelete: (accountId: string) => Promise<void>;
  readonly onOpenPortal: (target: GoogleAiPortalTarget, chromeProfileDir: string) => void;
}

const AGY_BADGE_MAP: Record<
  GoogleAiAgyAuthStatus,
  { label: string; buttonLabel: string; style: React.CSSProperties }
> = {
  authorized: {
    label: "agy 实时同步",
    buttonLabel: "agy 授权",
    style: { backgroundColor: "var(--ok-bg)", color: "var(--ok-text)" },
  },
  expired: {
    label: "agy 需重登",
    buttonLabel: "重登 agy",
    style: { backgroundColor: "var(--warn-bg)", color: "var(--warn-text)" },
  },
  error: {
    label: "agy 需重登",
    buttonLabel: "重登 agy",
    style: { backgroundColor: "var(--err-bg)", color: "var(--err-text)" },
  },
  pending: {
    label: "agy 授权中",
    buttonLabel: "agy 授权",
    style: { backgroundColor: "var(--accent-soft)", color: "var(--accent-text)" },
  },
  unbound: {
    label: "未绑定 agy",
    buttonLabel: "绑定 agy",
    style: { backgroundColor: "var(--prism-inset)", color: "var(--text-muted)" },
  },
};

export function GoogleAiAccountCard({
  isDesktop,
  account,
  isRecommended,
  refreshing,
  nowMs,
  formatTokens,
  formatCost,
  onRefreshSingle,
  onSetActive,
  onOpenAgyAuth,
  onQuickClipboardCalibrate,
  onOpenCalibrate,
  onOpenEdit,
  onDelete,
  onOpenPortal,
}: GoogleAiAccountCardProps) {
  const nowDate = new Date(nowMs);
  const livePrimary = evaluateLiveQuotaBucket(account.primaryQuota, nowMs);
  const liveSecondary = evaluateLiveQuotaBucket(account.secondaryQuota, nowMs);
  const billingProgressPct = computeBillingProgressPct(account.cycleStartDate, account.renewsAt, nowDate);

  const isCooling = livePrimary.status === "exhausted" || liveSecondary.status === "exhausted";
  const isDefaultHostAgy = account.agyProfileEnabled && account.agyProfileMode === "default";
  const isExternalIsolatedDir =
    account.agyProfileEnabled && account.agyProfileMode === "isolated" && !account.id.startsWith("gai_");
  const planBadgeText =
    account.planTier === "custom" && account.agyDetectedPlan
      ? account.agyDetectedPlan.replace(/^Antigravity\s+/i, "")
      : formatPlanTierLabel(account.planTier);
  const baseAgyBadge = AGY_BADGE_MAP[account.agyAuthStatus] ?? AGY_BADGE_MAP.unbound;
  const agyBadge =
    account.agyAuthStatus === "authorized"
      ? {
          ...baseAgyBadge,
          label: isDefaultHostAgy ? "本机默认 agy" : "agy 隔离同步",
          buttonLabel: isDefaultHostAgy ? "agy 源设置" : "agy 授权",
        }
      : baseAgyBadge;
  const needsAgyReauth = account.agyAuthStatus === "expired" || account.agyAuthStatus === "error";

  const renewalBadgeStyle: React.CSSProperties = account.renewalExpired
    ? { backgroundColor: "var(--err-bg)", color: "var(--err-text)" }
    : account.renewalUrgent
      ? { backgroundColor: "var(--warn-bg)", color: "var(--warn-text)" }
      : { backgroundColor: "var(--prism-inset)", color: "var(--text-secondary)" };

  return (
    <div
      className="vb-card flex flex-col justify-between gap-3.5 p-5"
      style={account.isActiveLocal ? { boxShadow: "0 0 0 1.5px var(--accent-border), var(--shadow-card)" } : undefined}
    >
      {/* Header Row */}
      <div className="flex flex-wrap items-start justify-between gap-2.5">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-1.5">
            <h4 className="truncate text-sm font-bold" style={{ color: "var(--text-primary)" }}>
              {account.alias}
            </h4>
            <span
              className="rounded-full px-2 py-0.5 text-[10px] font-bold tracking-wide uppercase"
              style={
                account.planTier === "ultra"
                  ? { backgroundColor: "var(--accent)", color: "var(--accent-on)" }
                  : { backgroundColor: "var(--accent-soft)", color: "var(--accent-text)" }
              }
            >
              {planBadgeText}
            </span>
            <span className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold" style={agyBadge.style}>
              <Terminal className="h-2.5 w-2.5" />
              {agyBadge.label}
            </span>
            {account.isActiveLocal && (
              <span
                className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold"
                style={{ backgroundColor: "var(--ok-bg)", color: "var(--ok-text)" }}
              >
                <CheckCircle2 className="h-2.5 w-2.5" />本机活跃
              </span>
            )}
            {isRecommended && !isCooling && (
              <span
                className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold"
                style={{ backgroundColor: "var(--accent-soft)", color: "var(--accent-text)" }}
              >
                <Sparkles className="h-2.5 w-2.5" />优选调度
              </span>
            )}
          </div>
          <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
            <span>{account.emailHint || "未填写邮箱标识"}</span>
            {isDefaultHostAgy && (
              <span className="font-mono">· ~/.gemini/antigravity-cli</span>
            )}
            {isExternalIsolatedDir && (
              <span className="font-mono">· ~/.zhihui-matrix/agy-profiles/{account.id}</span>
            )}
            {account.chromeProfileDir && (
              <span className="inline-flex items-center gap-1">
                <span>·</span><Chrome className="h-3 w-3" /><span>{account.chromeProfileDir}</span>
              </span>
            )}
            {account.notes && <span className="truncate">· {account.notes}</span>}
          </div>
        </div>

        {/* Action Toolbar */}
        {isDesktop && (
          <div className="flex flex-wrap items-center gap-1.5">
            {!account.isActiveLocal && (
              <button type="button" onClick={() => onSetActive(account.id)} className="vb-btn-secondary inline-flex h-7 items-center gap-1 px-2.5 text-[11px] font-medium">
                设为活跃
              </button>
            )}
            <button
              type="button"
              onClick={() => onOpenAgyAuth(account)}
              className={`${
                needsAgyReauth || account.agyAuthStatus === "unbound" ? "vb-btn-accent font-semibold" : "vb-btn-secondary font-medium"
              } inline-flex h-7 items-center gap-1 px-2.5 text-[11px]`}
            >
              <Terminal className="h-3 w-3" />{agyBadge.buttonLabel}
            </button>
            <button
              type="button"
              onClick={() => onQuickClipboardCalibrate(account)}
              aria-label={`剪贴板速贴校准 ${account.alias}`}
              className="vb-btn-secondary inline-flex h-7 items-center gap-1 px-2.5 text-[11px] font-medium"
            >
              <ClipboardPaste className="h-3 w-3" />剪贴板速贴
            </button>
            <button
              type="button"
              onClick={() => onRefreshSingle(account.id)}
              disabled={refreshing}
              aria-label={`手动刷新 ${account.alias} 额度状态`}
              className="vb-btn-secondary inline-flex h-7 items-center gap-1 px-2.5 text-[11px] font-medium disabled:opacity-50"
            >
              <RefreshCw className={`h-3 w-3 ${refreshing ? "prism-busy-pulse" : ""}`} />刷新
            </button>
            <button type="button" onClick={() => onOpenCalibrate(account)} className="vb-btn-secondary inline-flex h-7 items-center gap-1 px-2.5 text-[11px] font-medium">
              <SlidersHorizontal className="h-3 w-3" />校准
            </button>
            <button
              type="button"
              onClick={() => onOpenPortal("google_one", account.chromeProfileDir)}
              aria-label={`打开 ${account.alias} 官方订阅页`}
              className="vb-btn-secondary inline-flex h-7 items-center gap-1 px-2.5 text-[11px] font-medium"
            >
              <ExternalLink className="h-3 w-3" />官方页
            </button>
            <button
              type="button"
              onClick={() => onOpenEdit(account)}
              aria-label={`编辑 ${account.alias}`}
              className="vb-btn-secondary inline-flex h-7 w-7 items-center justify-center"
            >
              <Pencil className="h-3 w-3" />
            </button>
            <ConfirmButton size="sm" ariaLabel={`删除 ${account.alias}`} onConfirm={() => onDelete(account.id)}>
              <Trash2 className="h-3 w-3" />
            </ConfirmButton>
          </div>
        )}
      </div>

      {/* Subscription Timeline Strip */}
      <div className="rounded-[18px] px-3.5 py-2.5" style={{ backgroundColor: "var(--prism-block)" }}>
        <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] tabular-nums">
          <div className="inline-flex flex-wrap items-center gap-1.5" style={{ color: "var(--text-secondary)" }}>
            <CalendarClock className="h-3.5 w-3.5 shrink-0" style={{ color: "var(--accent)" }} />
            <span>开通 {account.subscribedAt}</span>
            <span style={{ color: "var(--text-faint)" }}>|</span>
            <span>本周期 {account.cycleStartDate} → <strong style={{ color: "var(--text-primary)" }}>{account.renewsAt}</strong></span>
            <span style={{ color: "var(--text-muted)" }}>({formatBillingCycleLabel(account.billingCycle)} · {formatCost(account.cyclePriceUsd)})</span>
          </div>
          <span className="rounded-full px-2 py-0.5 font-mono text-[10px] font-semibold tabular-nums" style={renewalBadgeStyle}>
            {account.renewalExpired
              ? `已逾期 ${Math.abs(account.daysUntilRenewal)} 天`
              : account.daysUntilRenewal === 0
                ? "今日续费/到期"
                : `${account.daysUntilRenewal} 天后${account.autoRenew ? "续费" : "到期"}`}
          </span>
        </div>
        <div className="mt-2 h-1 w-full overflow-hidden rounded-full" style={{ backgroundColor: "var(--prism-inset)" }}>
          <div
            className="h-full rounded-full"
            style={{ width: `${billingProgressPct}%`, backgroundColor: account.renewalUrgent ? "var(--warn-text)" : "var(--text-faint)" }}
          />
        </div>
      </div>

      {/* Dual Quota Buckets + 4-Chip agy Granular Strip */}
      <GoogleAiQuotaBucketsGrid
        livePrimary={livePrimary}
        liveSecondary={liveSecondary}
        agyBuckets={account.agyBuckets}
        agyDetectedPlan={account.agyDetectedPlan}
        nowMs={nowMs}
      />

      {/* Optional agy Error Hint + Footer Telemetry & Last Sync */}
      <div className="space-y-2 pt-0.5">
        {account.lastAgyError && (
          <div
            className="flex flex-wrap items-center justify-between gap-2 rounded-xl px-3 py-1.5 text-[11px]"
            style={{ backgroundColor: "var(--warn-bg)", color: "var(--warn-text)" }}
          >
            <span className="inline-flex min-w-0 flex-1 items-center gap-1.5 truncate">
              <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
              <span className="truncate">{account.lastAgyError}</span>
            </span>
            {isDesktop && (
              <button type="button" onClick={() => onOpenAgyAuth(account)} className="shrink-0 font-semibold underline">
                重新授权
              </button>
            )}
          </div>
        )}

        <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] tabular-nums" style={{ color: "var(--text-muted)" }}>
          <div className="flex flex-wrap items-center gap-2">
            {account.creditsTotal !== null && account.creditsTotal > 0 ? (
              <span
                className="rounded-full px-2.5 py-0.5 font-mono font-medium tabular-nums"
                style={{ backgroundColor: "var(--prism-block)", color: "var(--text-secondary)" }}
              >
                AI Credits: {(account.creditsRemaining ?? account.creditsTotal).toLocaleString()} / {account.creditsTotal.toLocaleString()}
              </span>
            ) : account.creditsRemaining !== null ? (
              <span
                className="rounded-full px-2.5 py-0.5 font-mono font-medium tabular-nums"
                style={{ backgroundColor: "var(--prism-block)", color: "var(--text-secondary)" }}
              >
                AI Credits 剩余: {account.creditsRemaining.toLocaleString()}
              </span>
            ) : null}
            <span>
              5h 实测 <strong style={{ color: "var(--text-secondary)" }}>{formatTokens(account.telemetry.window5hTokens)}</strong> · 周期累计{" "}
              <strong style={{ color: "var(--text-secondary)" }}>{formatTokens(account.telemetry.billingCycleTokens)}</strong>
              {account.telemetry.billingCycleEquivalentUsd > 0.01 ? ` (≈ ${formatCost(account.telemetry.billingCycleEquivalentUsd)})` : ""}
            </span>
          </div>
          <span>
            {account.lastAgySyncedAt ? "agy 同步于 " : "更新于 "}
            {formatRelativeTimestamp(account.lastAgySyncedAt ?? account.lastRefreshedAt ?? account.lastCalibratedAt, nowMs)}
          </span>
        </div>
      </div>
    </div>
  );
}
