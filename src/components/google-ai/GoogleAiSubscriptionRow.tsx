import type { CSSProperties } from "react";
import {
  AlertTriangle,
  CalendarClock,
  CheckCircle2,
  Chrome,
  ClipboardPaste,
  Coins,
  ExternalLink,
  FolderGit2,
  Pencil,
  RefreshCw,
  SlidersHorizontal,
  Sparkles,
  Terminal,
  Trash2,
} from "lucide-react";
import type { GoogleAiAccountView, GoogleAiPortalTarget } from "../../types";
import { ConfirmButton } from "../ui/ConfirmButton";
import {
  isAccountCoolingLive,
  resolveAccountPlanBadge,
  resolveAccountRenewalSummary,
  resolveAgySyncDescriptor,
  resolveTableQuotaPools,
} from "./googleAiTableHelpers";

export interface GoogleAiSubscriptionRowProps {
  readonly isDesktop: boolean;
  readonly account: GoogleAiAccountView;
  readonly recommendedAccountId: string | null;
  readonly isRefreshing: boolean;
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
  readonly onOpenPortal: (
    target: GoogleAiPortalTarget,
    chromeProfileDir: string
  ) => void;
}

const ACTIVE_ROW_CELL_STYLE: CSSProperties = {
  backgroundColor: "color-mix(in srgb, var(--accent-soft) 52%, var(--prism-card))",
};

export function GoogleAiSubscriptionRow({
  isDesktop,
  account,
  recommendedAccountId,
  isRefreshing,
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
}: GoogleAiSubscriptionRowProps) {
  const planBadge = resolveAccountPlanBadge(account);
  const agySync = resolveAgySyncDescriptor(account);
  const pools = resolveTableQuotaPools(account, nowMs);
  const renewal = resolveAccountRenewalSummary(account, nowMs);
  const isCooling = isAccountCoolingLive(account, nowMs);
  const isRecommended = account.id === recommendedAccountId && !isCooling;
  const cellStyle = account.isActiveLocal ? ACTIVE_ROW_CELL_STYLE : undefined;
  const poolRowBg = account.isActiveLocal
    ? "color-mix(in srgb, var(--prism-card) 80%, var(--prism-block))"
    : "color-mix(in srgb, var(--prism-inset) 48%, var(--prism-block))";

  return (
    <tr
      data-active-local={account.isActiveLocal ? "true" : undefined}
      className="align-top transition-colors"
    >
      {/* Column 1: 订阅账号与隔离环境 */}
      <td className="relative py-2.5 pr-2.5 pl-3 align-top" style={cellStyle}>
        {account.isActiveLocal && (
          <span
            aria-hidden="true"
            className="absolute top-2.5 bottom-2.5 left-1 w-1 rounded-full"
            style={{ backgroundColor: "var(--accent)" }}
          />
        )}
        <div className="space-y-1.5">
          <div className="flex flex-wrap items-center gap-1.5">
            <span
              className="text-[13px] leading-snug font-bold break-words"
              style={{ color: "var(--text-primary)" }}
            >
              {account.alias}
            </span>
            <span
              className={`inline-flex shrink-0 items-center rounded-full px-2 py-0.5 text-[10px] font-bold tracking-wide whitespace-nowrap ${
                planBadge.uppercase ? "uppercase" : ""
              }`}
              style={planBadge.style}
            >
              {planBadge.text}
            </span>
          </div>

          <div className="flex flex-wrap items-center gap-1">
            <span
              className="inline-flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold whitespace-nowrap"
              style={agySync.pillStyle}
            >
              <Terminal className="h-2.5 w-2.5 shrink-0" />
              {agySync.pillLabel}
            </span>
            {account.isActiveLocal && (
              <span
                className="inline-flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold whitespace-nowrap"
                style={{ backgroundColor: "var(--ok-bg)", color: "var(--ok-text)" }}
              >
                <CheckCircle2 className="h-2.5 w-2.5 shrink-0" />
                本机活跃
              </span>
            )}
            {isRecommended && (
              <span
                className="inline-flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold whitespace-nowrap"
                style={{ backgroundColor: "var(--accent-soft)", color: "var(--accent-text)" }}
              >
                <Sparkles className="h-2.5 w-2.5 shrink-0" />
                优选调度
              </span>
            )}
          </div>

          <div className="space-y-0.5 text-[11px] leading-relaxed" style={{ color: "var(--text-muted)" }}>
            <div className="font-mono break-all tabular-nums" style={{ color: "var(--text-secondary)" }}>
              {account.emailHint || "未填写邮箱标识"}
            </div>
            {agySync.envPath && (
              <div className="flex items-start gap-1 font-mono text-[10.5px] break-all">
                <FolderGit2 className="mt-0.5 h-3 w-3 shrink-0" />
                <span>{agySync.envPath}</span>
              </div>
            )}
            {account.chromeProfileDir && (
              <div className="flex items-start gap-1 text-[10.5px] break-words">
                <Chrome className="mt-0.5 h-3 w-3 shrink-0" />
                <span>{account.chromeProfileDir}</span>
              </div>
            )}
            {account.notes && (
              <div className="text-[10.5px] leading-snug break-words" style={{ color: "var(--text-muted)" }}>
                备注：{account.notes}
              </div>
            )}
          </div>

          {account.lastAgyError && (
            <div
              className="flex flex-wrap items-start justify-between gap-1.5 rounded-[12px] px-2.5 py-1.5 text-[10.5px] leading-snug"
              style={{ backgroundColor: "var(--warn-bg)", color: "var(--warn-text)" }}
            >
              <span className="inline-flex min-w-0 flex-1 items-start gap-1 break-words">
                <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
                <span className="break-words">{account.lastAgyError}</span>
              </span>
              {isDesktop && (
                <button
                  type="button"
                  onClick={() => onOpenAgyAuth(account)}
                  className="shrink-0 font-semibold whitespace-nowrap underline"
                >
                  重新授权
                </button>
              )}
            </div>
          )}
        </div>
      </td>

      {/* Column 2: 实时配额池与重置倒计时 */}
      <td className="px-2 py-2.5 align-top" style={cellStyle}>
        <div className="space-y-1.5">
          {pools.map((pool) => (
            <div
              key={pool.key}
              className="grid grid-cols-[minmax(82px,auto)_minmax(44px,1fr)_38px_minmax(116px,auto)] items-center gap-1.5 rounded-[10px] px-2 py-1.5"
              style={{ backgroundColor: poolRowBg }}
            >
              <span
                className="text-[11px] font-semibold whitespace-nowrap"
                style={{ color: "var(--text-primary)" }}
              >
                {pool.label}
              </span>

              <div
                className="h-1.5 w-full min-w-[44px] overflow-hidden rounded-full"
                style={{ backgroundColor: "var(--prism-inset)" }}
              >
                <div
                  className="h-full rounded-full transition-all duration-300"
                  style={{ width: `${pool.barWidthPct}%`, backgroundColor: pool.barColor }}
                />
              </div>

              <span
                className="text-right font-mono text-[11px] font-bold whitespace-nowrap tabular-nums"
                style={{ color: pool.pctColor }}
              >
                {pool.pctText}
              </span>

              <span className="text-right font-mono text-[10.5px] whitespace-nowrap tabular-nums">
                {pool.countdownText ? (
                  <>
                    <strong className="font-semibold" style={{ color: "var(--text-secondary)" }}>
                      {pool.countdownText}
                    </strong>
                    <span style={{ color: "var(--text-faint)" }}> · </span>
                    <span style={{ color: "var(--text-muted)" }}>{pool.resetTimeText}</span>
                  </>
                ) : (
                  <span style={{ color: pool.resetToneColor }}>{pool.resetTimeText}</span>
                )}
              </span>
            </div>
          ))}
        </div>
      </td>

      {/* Column 3: 续费周期与实测产出 */}
      <td className="px-2 py-2.5 align-top" style={cellStyle}>
        <div className="space-y-1.5 text-[11px] tabular-nums">
          <div className="flex flex-wrap items-center gap-1.5">
            <span
              className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-mono text-[10px] font-semibold whitespace-nowrap tabular-nums"
              style={renewal.pillStyle}
            >
              <CalendarClock className="h-2.5 w-2.5 shrink-0" />
              {renewal.pillText}
            </span>
            <span
              className="font-mono text-[11px] font-semibold whitespace-nowrap tabular-nums"
              style={{ color: "var(--text-primary)" }}
            >
              {account.renewsAt}
            </span>
          </div>

          <div className="space-y-1">
            <div className="font-mono text-[10.5px] whitespace-nowrap tabular-nums" style={{ color: "var(--text-secondary)" }}>
              {renewal.cycleLabel} · {formatCost(account.cyclePriceUsd)}
            </div>
            <div
              className="h-1 w-full max-w-[148px] overflow-hidden rounded-full"
              style={{ backgroundColor: "var(--prism-inset)" }}
            >
              <div
                className="h-full rounded-full"
                style={{ width: `${renewal.billingProgressPct}%`, backgroundColor: renewal.progressBarColor }}
              />
            </div>
          </div>

          {renewal.creditsText && (
            <div className="pt-0.5">
              <span
                className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-mono text-[10.5px] font-medium whitespace-nowrap tabular-nums"
                style={{ backgroundColor: "var(--prism-inset)", color: "var(--text-primary)" }}
              >
                <Coins className="h-2.5 w-2.5 shrink-0" style={{ color: "var(--accent)" }} />
                AI Credits {renewal.creditsText}
              </span>
            </div>
          )}

          <div className="space-y-0.5 font-mono text-[10.5px] leading-snug tabular-nums" style={{ color: "var(--text-muted)" }}>
            <div className="whitespace-nowrap">
              5h 实测 <strong style={{ color: "var(--text-secondary)" }}>{formatTokens(account.telemetry.window5hTokens)}</strong>
            </div>
            <div className="whitespace-nowrap">
              周期 <strong style={{ color: "var(--text-secondary)" }}>{formatTokens(account.telemetry.billingCycleTokens)}</strong>
              <span> (≈ {formatCost(account.telemetry.billingCycleEquivalentUsd)})</span>
            </div>
          </div>

          <div className="text-[10.5px] whitespace-nowrap tabular-nums" style={{ color: "var(--text-faint)" }}>
            {renewal.lastSyncPrefix}
            {renewal.lastSyncRelative}
          </div>
        </div>
      </td>

      {/* Column 4: 快捷操作 */}
      {isDesktop && (
        <td className="py-2.5 pr-3 pl-2 text-right align-top" style={cellStyle}>
          <div className="flex flex-col items-end gap-1.5">
            <div className="flex flex-wrap justify-end gap-1">
              {!account.isActiveLocal && (
                <button
                  type="button"
                  onClick={() => onSetActive(account.id)}
                  className="vb-btn-secondary inline-flex h-6 items-center gap-1 px-2 text-[11px] font-medium whitespace-nowrap"
                >
                  设为活跃
                </button>
              )}
              <button
                type="button"
                onClick={() => onOpenAgyAuth(account)}
                className={`${
                  agySync.emphasizeAction ? "vb-btn-accent font-semibold" : "vb-btn-secondary font-medium"
                } inline-flex h-6 items-center gap-1 px-2 text-[11px] whitespace-nowrap`}
              >
                <Terminal className="h-3 w-3 shrink-0" />
                {agySync.buttonLabel}
              </button>
            </div>

            <div className="flex flex-wrap justify-end gap-1">
              <button
                type="button"
                onClick={() => onRefreshSingle(account.id)}
                disabled={isRefreshing}
                aria-label={`手动刷新 ${account.alias} 额度状态`}
                className="vb-btn-secondary inline-flex h-6 items-center gap-1 px-1.5 text-[11px] font-medium whitespace-nowrap disabled:opacity-55"
              >
                <RefreshCw className="h-3 w-3 shrink-0" />
                {isRefreshing ? "刷新中" : "刷新"}
              </button>
              <button
                type="button"
                onClick={() => onQuickClipboardCalibrate(account)}
                aria-label={`剪贴板速贴校准 ${account.alias}`}
                className="vb-btn-secondary inline-flex h-6 items-center gap-1 px-1.5 text-[11px] font-medium whitespace-nowrap"
              >
                <ClipboardPaste className="h-3 w-3 shrink-0" />
                速贴
              </button>
              <button
                type="button"
                onClick={() => onOpenCalibrate(account)}
                aria-label={`校准 ${account.alias} 额度与重置时间`}
                className="vb-btn-secondary inline-flex h-6 items-center gap-1 px-1.5 text-[11px] font-medium whitespace-nowrap"
              >
                <SlidersHorizontal className="h-3 w-3 shrink-0" />
                校准
              </button>
            </div>

            <div className="flex flex-wrap justify-end gap-1">
              <button
                type="button"
                onClick={() => onOpenPortal("google_one", account.chromeProfileDir)}
                aria-label={`打开 ${account.alias} 官方订阅页`}
                className="vb-btn-secondary inline-flex h-6 items-center gap-1 px-1.5 text-[11px] font-medium whitespace-nowrap"
              >
                <ExternalLink className="h-3 w-3 shrink-0" />
                官方页
              </button>
              <button
                type="button"
                onClick={() => onOpenEdit(account)}
                aria-label={`编辑 ${account.alias}`}
                className="vb-btn-secondary inline-flex h-6 items-center gap-1 px-1.5 text-[11px] font-medium whitespace-nowrap"
              >
                <Pencil className="h-3 w-3 shrink-0" />
                编辑
              </button>
              <ConfirmButton
                size="xs"
                confirmLabel="确认删除"
                ariaLabel={`删除 ${account.alias}`}
                onConfirm={() => onDelete(account.id)}
              >
                <Trash2 className="h-3 w-3 shrink-0" />
                <span>删除</span>
              </ConfirmButton>
            </div>
          </div>
        </td>
      )}
    </tr>
  );
}
