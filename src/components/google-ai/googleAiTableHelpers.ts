import type { CSSProperties } from "react";
import {
  computeBillingProgressPct,
  evaluateLiveAgyBucket,
  evaluateLiveQuotaBucket,
  formatBillingCycleLabel,
  formatCountdownSeconds,
  formatExactResetLocalTime,
  formatPlanTierLabel,
  formatRelativeTimestamp,
} from "../../googleAiHelpers";
import type {
  GoogleAiAccountView,
  GoogleAiQuotaBucketStatus,
} from "../../types";

export interface PlanBadgeDescriptor {
  readonly text: string;
  readonly uppercase: boolean;
  readonly style: CSSProperties;
}

export interface AgySyncDescriptor {
  readonly pillLabel: string;
  readonly buttonLabel: string;
  readonly emphasizeAction: boolean;
  readonly envPath: string | null;
  readonly pillStyle: CSSProperties;
}

export interface TableQuotaPoolRow {
  readonly key: string;
  readonly label: string;
  readonly remainingPct: number | null;
  readonly pctText: string;
  readonly barWidthPct: number;
  readonly status: GoogleAiQuotaBucketStatus;
  readonly barColor: string;
  readonly pctColor: string;
  readonly countdownText: string | null;
  readonly resetTimeText: string;
  readonly resetToneColor: string;
}

export interface AccountRenewalSummary {
  readonly pillText: string;
  readonly pillStyle: CSSProperties;
  readonly cycleLabel: string;
  readonly billingProgressPct: number;
  readonly progressBarColor: string;
  readonly creditsText: string | null;
  readonly lastSyncPrefix: string;
  readonly lastSyncRelative: string;
}

export interface LiveAccountsAggregate {
  readonly liveReadyCount: number;
  readonly liveCoolingCount: number;
  readonly liveNearestReset: {
    readonly secs: number;
    readonly iso: string;
    readonly alias: string;
  } | null;
}

export function resolveQuotaStatusColors(status: GoogleAiQuotaBucketStatus): {
  readonly barColor: string;
  readonly textColor: string;
} {
  switch (status) {
    case "reset_ready":
      return { barColor: "var(--ok-icon)", textColor: "var(--ok-text)" };
    case "ready":
      return { barColor: "var(--accent)", textColor: "var(--accent-text)" };
    case "moderate":
    case "low":
      return { barColor: "var(--warn-icon)", textColor: "var(--warn-text)" };
    case "exhausted":
      return { barColor: "var(--err-icon)", textColor: "var(--err-text)" };
    default:
      return { barColor: "var(--text-faint)", textColor: "var(--text-muted)" };
  }
}

export function formatQuotaPct(pct: number | null): string {
  if (pct === null) return "--%";
  return `${pct.toFixed(pct % 1 === 0 ? 0 : 1)}%`;
}

export function resolveAccountPlanBadge(
  account: GoogleAiAccountView
): PlanBadgeDescriptor {
  if (account.planTier === "custom" && account.agyDetectedPlan) {
    const cleaned = account.agyDetectedPlan
      .replace(/^Antigravity\s+/i, "")
      .trim();
    return {
      text: cleaned || "Starter Quota",
      uppercase: false,
      style: {
        backgroundColor: "var(--prism-inset)",
        color: "var(--text-secondary)",
      },
    };
  }

  if (account.planTier === "ultra") {
    return {
      text: formatPlanTierLabel("ultra"),
      uppercase: true,
      style: {
        backgroundColor: "var(--accent)",
        color: "var(--accent-on)",
      },
    };
  }

  if (account.planTier === "pro" || account.planTier === "plus") {
    return {
      text: formatPlanTierLabel(account.planTier),
      uppercase: true,
      style: {
        backgroundColor: "var(--accent-soft)",
        color: "var(--accent-text)",
      },
    };
  }

  return {
    text: formatPlanTierLabel(account.planTier),
    uppercase: false,
    style: {
      backgroundColor: "var(--prism-inset)",
      color: "var(--text-secondary)",
    },
  };
}

export function resolveAgySyncDescriptor(
  account: GoogleAiAccountView
): AgySyncDescriptor {
  const isDefaultHost =
    account.agyProfileEnabled && account.agyProfileMode === "default";
  const isIsolatedProfile =
    account.agyProfileEnabled && account.agyProfileMode === "isolated";

  const envPath = isDefaultHost
    ? "~/.gemini/antigravity-cli"
    : isIsolatedProfile
      ? `~/.zhihui-matrix/agy-profiles/${account.id}`
      : null;

  switch (account.agyAuthStatus) {
    case "authorized":
      return {
        pillLabel: isDefaultHost ? "本机默认 agy" : "agy 隔离同步",
        buttonLabel: isDefaultHost ? "agy 源设置" : "agy 授权",
        emphasizeAction: false,
        envPath,
        pillStyle: {
          backgroundColor: "var(--ok-bg)",
          color: "var(--ok-text)",
        },
      };
    case "expired":
      return {
        pillLabel: "agy 需重登",
        buttonLabel: "重登 agy",
        emphasizeAction: true,
        envPath,
        pillStyle: {
          backgroundColor: "var(--warn-bg)",
          color: "var(--warn-text)",
        },
      };
    case "error":
      return {
        pillLabel: "agy 需重登",
        buttonLabel: "重登 agy",
        emphasizeAction: true,
        envPath,
        pillStyle: {
          backgroundColor: "var(--err-bg)",
          color: "var(--err-text)",
        },
      };
    case "pending":
      return {
        pillLabel: "agy 授权中",
        buttonLabel: "agy 授权",
        emphasizeAction: false,
        envPath,
        pillStyle: {
          backgroundColor: "var(--accent-soft)",
          color: "var(--accent-text)",
        },
      };
    default:
      return {
        pillLabel: "未绑定 agy",
        buttonLabel: "绑定 agy",
        emphasizeAction: true,
        envPath,
        pillStyle: {
          backgroundColor: "var(--prism-inset)",
          color: "var(--text-muted)",
        },
      };
  }
}

export function isSingleStarterWeeklyAccount(
  account: GoogleAiAccountView
): boolean {
  if (account.agyBuckets.length !== 1) return false;
  const only = account.agyBuckets[0];
  if (only.window !== "7d") return false;
  return (
    account.planTier === "custom" ||
    Boolean(account.agyDetectedPlan && /starter/i.test(account.agyDetectedPlan))
  );
}

export function resolveTableQuotaPools(
  account: GoogleAiAccountView,
  nowMs: number
): readonly TableQuotaPoolRow[] {
  const nowDate = new Date(nowMs);

  if (account.agyBuckets.length > 0) {
    const starterSingle = isSingleStarterWeeklyAccount(account);
    return account.agyBuckets.map((raw, idx) => {
      const live = evaluateLiveAgyBucket(raw, nowMs);
      const colors = resolveQuotaStatusColors(live.status);
      const displayLabel =
        starterSingle && /^Gemini\s+7d$/i.test(live.label.trim())
          ? "Gemini 周度总池 (7d)"
          : live.label;

      let countdownText: string | null = null;
      let resetTimeText: string;
      let resetToneColor = "var(--text-muted)";

      if (live.resetPassed) {
        resetTimeText = live.resetsAt
          ? `已过线满额 · ${formatExactResetLocalTime(live.resetsAt, nowDate)}`
          : "已过线满额";
        resetToneColor = "var(--ok-text)";
      } else if (live.secondsUntilReset !== null && live.secondsUntilReset > 0) {
        countdownText = `${formatCountdownSeconds(live.secondsUntilReset)} 后`;
        resetTimeText = formatExactResetLocalTime(live.resetsAt, nowDate);
      } else {
        resetTimeText = `满额待启用 (${live.window})`;
      }

      return {
        key: `${raw.id}-${raw.window}-${idx}`,
        label: displayLabel,
        remainingPct: live.effectiveRemainingPct,
        pctText: formatQuotaPct(live.effectiveRemainingPct),
        barWidthPct: Math.max(0, Math.min(100, live.effectiveRemainingPct)),
        status: live.status,
        barColor: colors.barColor,
        pctColor: colors.textColor,
        countdownText,
        resetTimeText,
        resetToneColor,
      };
    });
  }

  const livePrimary = evaluateLiveQuotaBucket(account.primaryQuota, nowMs);
  const liveSecondary = evaluateLiveQuotaBucket(account.secondaryQuota, nowMs);
  const omitSecondary =
    account.planTier === "custom" &&
    livePrimary.windowHours >= 168 &&
    liveSecondary.effectiveRemainingPct === null &&
    liveSecondary.resetsAt === null;

  const fallbackBuckets = omitSecondary
    ? [livePrimary]
    : [livePrimary, liveSecondary];

  return fallbackBuckets.map((bucket, idx) => {
    const colors = resolveQuotaStatusColors(bucket.status);
    const pct = bucket.effectiveRemainingPct;
    let countdownText: string | null = null;
    let resetTimeText: string;
    let resetToneColor = "var(--text-muted)";

    if (bucket.resetPassed) {
      resetTimeText = bucket.resetsAt
        ? `已过线满额 · ${formatExactResetLocalTime(bucket.resetsAt, nowDate)}`
        : "已过线满额";
      resetToneColor = "var(--ok-text)";
    } else if (
      bucket.secondsUntilReset !== null &&
      bucket.secondsUntilReset > 0
    ) {
      countdownText = `${formatCountdownSeconds(bucket.secondsUntilReset)} 后`;
      resetTimeText = formatExactResetLocalTime(bucket.resetsAt, nowDate);
    } else if (bucket.resetsAt) {
      resetTimeText = formatExactResetLocalTime(bucket.resetsAt, nowDate);
    } else {
      resetTimeText = pct === null ? "待首次校准" : "未设重置点";
    }

    return {
      key: `fallback-${idx}-${bucket.windowHours}`,
      label: bucket.label,
      remainingPct: pct,
      pctText: formatQuotaPct(pct),
      barWidthPct: pct === null ? 0 : Math.max(0, Math.min(100, pct)),
      status: bucket.status,
      barColor: colors.barColor,
      pctColor: colors.textColor,
      countdownText,
      resetTimeText,
      resetToneColor,
    };
  });
}

export function isAccountCoolingLive(
  account: GoogleAiAccountView,
  nowMs: number
): boolean {
  if (account.agyBuckets.length > 0) {
    return account.agyBuckets.some(
      (b) => evaluateLiveAgyBucket(b, nowMs).status === "exhausted"
    );
  }
  const lp = evaluateLiveQuotaBucket(account.primaryQuota, nowMs);
  const ls = evaluateLiveQuotaBucket(account.secondaryQuota, nowMs);
  return lp.status === "exhausted" || ls.status === "exhausted";
}

export function resolveAccountRenewalSummary(
  account: GoogleAiAccountView,
  nowMs: number
): AccountRenewalSummary {
  const nowDate = new Date(nowMs);
  const pillText = account.renewalExpired
    ? Math.abs(account.daysUntilRenewal) > 0
      ? `已逾期 ${Math.abs(account.daysUntilRenewal)} 天`
      : "已逾期"
    : account.daysUntilRenewal === 0
      ? `今日${account.autoRenew ? "续费" : "到期"}`
      : `${account.daysUntilRenewal} 天后${account.autoRenew ? "续费" : "到期"}`;

  const pillStyle: CSSProperties = account.renewalExpired
    ? { backgroundColor: "var(--err-bg)", color: "var(--err-text)" }
    : account.renewalUrgent
      ? { backgroundColor: "var(--warn-bg)", color: "var(--warn-text)" }
      : { backgroundColor: "var(--prism-inset)", color: "var(--text-secondary)" };

  const creditsText =
    account.creditsTotal !== null && account.creditsTotal > 0
      ? `${(account.creditsRemaining ?? account.creditsTotal).toLocaleString()} / ${account.creditsTotal.toLocaleString()}`
      : account.creditsRemaining !== null
        ? `剩余: ${account.creditsRemaining.toLocaleString()}`
        : null;

  const syncIso =
    account.lastAgySyncedAt ??
    account.lastRefreshedAt ??
    account.lastCalibratedAt;

  return {
    pillText,
    pillStyle,
    cycleLabel: formatBillingCycleLabel(account.billingCycle),
    billingProgressPct: computeBillingProgressPct(
      account.cycleStartDate,
      account.renewsAt,
      nowDate
    ),
    progressBarColor: account.renewalExpired
      ? "var(--err-icon)"
      : account.renewalUrgent
        ? "var(--warn-icon)"
        : "var(--accent)",
    creditsText,
    lastSyncPrefix: account.lastAgySyncedAt ? "agy 同步于 " : "更新于 ",
    lastSyncRelative: formatRelativeTimestamp(syncIso, nowMs),
  };
}

export function summarizeLiveGoogleAiAccounts(
  accounts: readonly GoogleAiAccountView[],
  nowMs: number
): LiveAccountsAggregate {
  let liveReadyCount = 0;
  let liveCoolingCount = 0;
  let liveNearestReset: { secs: number; iso: string; alias: string } | null =
    null;

  for (const acc of accounts) {
    const cooling = isAccountCoolingLive(acc, nowMs);
    if (!(acc.renewalExpired && !acc.autoRenew)) {
      if (cooling) liveCoolingCount += 1;
      else liveReadyCount += 1;
    }

    if (acc.agyBuckets.length > 0) {
      for (const raw of acc.agyBuckets) {
        const live = evaluateLiveAgyBucket(raw, nowMs);
        if (live.secondsUntilReset !== null && live.resetsAt) {
          if (!liveNearestReset || live.secondsUntilReset < liveNearestReset.secs) {
            liveNearestReset = {
              secs: live.secondsUntilReset,
              iso: live.resetsAt,
              alias: acc.alias,
            };
          }
        }
      }
    } else {
      const lp = evaluateLiveQuotaBucket(acc.primaryQuota, nowMs);
      const ls = evaluateLiveQuotaBucket(acc.secondaryQuota, nowMs);
      for (const q of [lp, ls]) {
        if (q.secondsUntilReset !== null && q.resetsAt) {
          if (!liveNearestReset || q.secondsUntilReset < liveNearestReset.secs) {
            liveNearestReset = {
              secs: q.secondsUntilReset,
              iso: q.resetsAt,
              alias: acc.alias,
            };
          }
        }
      }
    }
  }

  return { liveReadyCount, liveCoolingCount, liveNearestReset };
}
