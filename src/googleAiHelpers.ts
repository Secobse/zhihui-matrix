import { formatLocalIsoDate, parseIsoDate } from "./dateUtils";
import type {
  GoogleAiAgyBucketItem,
  GoogleAiBillingCycle,
  GoogleAiPlanTier,
  GoogleAiQuotaBucketStatus,
  GoogleAiQuotaBucketView,
} from "./types";

export function formatPlanTierLabel(tier: GoogleAiPlanTier): string {
  switch (tier) {
    case "ultra":
      return "AI Ultra";
    case "pro":
      return "AI Pro";
    case "plus":
      return "AI Plus";
    default:
      return "自定义订阅";
  }
}

export function formatBillingCycleLabel(cycle: GoogleAiBillingCycle): string {
  switch (cycle) {
    case "yearly":
      return "年付";
    case "trial":
      return "体验/优惠期";
    case "custom":
      return "自定义周期";
    default:
      return "月付";
  }
}

export function defaultPriceForTier(
  tier: GoogleAiPlanTier,
  cycle: GoogleAiBillingCycle
): number {
  if (cycle === "trial") return 0;
  const monthly =
    tier === "ultra" ? 249.99 : tier === "pro" ? 19.99 : tier === "plus" ? 9.99 : 19.99;
  return cycle === "yearly" ? Number((monthly * 10).toFixed(2)) : monthly;
}

export function defaultCreditsForTier(tier: GoogleAiPlanTier): number | null {
  if (tier === "ultra") return 25000;
  if (tier === "pro") return 1000;
  if (tier === "plus") return 200;
  return null;
}

/**
 * Computes the next local renewal date (`YYYY-MM-DD`) from `subscribedAt` without UTC drift.
 */
export function computeNextRenewalLocalIso(
  subscribedAtIso: string,
  billingCycle: GoogleAiBillingCycle,
  todayDate: Date = new Date()
): string {
  const start = parseIsoDate(subscribedAtIso);
  if (!start) return formatLocalIsoDate(todayDate);
  const todayIso = formatLocalIsoDate(todayDate);

  const addStep = (y: number, m: number, d: number, stepCount: number): Date => {
    if (billingCycle === "yearly") {
      const targetYear = y + stepCount;
      const maxDay = new Date(targetYear, m, 0).getDate();
      return new Date(targetYear, m - 1, Math.min(d, maxDay));
    }
    if (billingCycle === "trial" || billingCycle === "custom") {
      return new Date(y, m - 1, d + 30 * stepCount);
    }
    const totalMonths = m - 1 + stepCount;
    const targetYear = y + Math.floor(totalMonths / 12);
    const targetMonth0 = ((totalMonths % 12) + 12) % 12;
    const maxDay = new Date(targetYear, targetMonth0 + 1, 0).getDate();
    return new Date(targetYear, targetMonth0, Math.min(d, maxDay));
  };

  let step = 1;
  let candidate = formatLocalIsoDate(addStep(start.year, start.month, start.day, step));
  while (candidate < todayIso && step < 240) {
    step += 1;
    candidate = formatLocalIsoDate(addStep(start.year, start.month, start.day, step));
  }
  return candidate;
}

export function computeBillingProgressPct(
  cycleStartIso: string,
  renewsAtIso: string,
  todayDate: Date = new Date()
): number {
  const s = parseIsoDate(cycleStartIso);
  const e = parseIsoDate(renewsAtIso);
  if (!s || !e) return 0;
  const startMs = new Date(s.year, s.month - 1, s.day).getTime();
  const endMs = new Date(e.year, e.month - 1, e.day).getTime();
  const nowDayMs = new Date(
    todayDate.getFullYear(),
    todayDate.getMonth(),
    todayDate.getDate()
  ).getTime();
  if (endMs <= startMs) return 100;
  const ratio = ((nowDayMs - startMs) / (endMs - startMs)) * 100;
  return Math.max(0, Math.min(100, Math.round(ratio)));
}

const EPOCH_ZERO_GUARD_MS = 86_400_000;

function deriveQuotaStatus(
  effectiveRemainingPct: number | null,
  resetPassed: boolean
): GoogleAiQuotaBucketStatus {
  if (resetPassed) return "reset_ready";
  if (effectiveRemainingPct === null) return "uncalibrated";
  if (effectiveRemainingPct <= 0.5) return "exhausted";
  if (effectiveRemainingPct < 20) return "low";
  if (effectiveRemainingPct < 50) return "moderate";
  return "ready";
}

/**
 * Re-evaluates a quota bucket against live client `nowMs` so reset countdowns
 * and automatic 100% recovery update immediately on the UI clock.
 */
export function evaluateLiveQuotaBucket(
  bucket: GoogleAiQuotaBucketView,
  nowMs: number = Date.now()
): GoogleAiQuotaBucketView {
  const resetMs = bucket.resetsAt ? Date.parse(bucket.resetsAt) : Number.NaN;
  const hasValidReset =
    Number.isFinite(resetMs) && resetMs > EPOCH_ZERO_GUARD_MS;
  const resetPassed = hasValidReset ? resetMs <= nowMs : bucket.resetPassed;
  const secondsUntilReset =
    hasValidReset && resetMs > nowMs
      ? Math.max(1, Math.floor((resetMs - nowMs) / 1000))
      : null;

  const effectiveRemainingPct = resetPassed
    ? 100
    : bucket.recordedRemainingPct !== null
      ? Math.max(0, Math.min(100, bucket.recordedRemainingPct))
      : bucket.effectiveRemainingPct;

  return {
    ...bucket,
    resetsAt: hasValidReset ? bucket.resetsAt : null,
    effectiveRemainingPct,
    resetPassed,
    secondsUntilReset,
    status: deriveQuotaStatus(effectiveRemainingPct, resetPassed),
  };
}

export interface LiveAgyBucketView extends GoogleAiAgyBucketItem {
  effectiveRemainingPct: number;
  resetPassed: boolean;
  secondsUntilReset: number | null;
  status: GoogleAiQuotaBucketStatus;
}

/**
 * Evaluates a granular `agy usage --json` model bucket (`Gemini 5h`, `Gemini 7d`,
 * `Claude/GPT 5h`, `Claude/GPT 7d`) against live client `nowMs` with epoch-zero guard.
 */
export function evaluateLiveAgyBucket(
  item: GoogleAiAgyBucketItem,
  nowMs: number = Date.now()
): LiveAgyBucketView {
  const resetMs = item.resetsAt ? Date.parse(item.resetsAt) : Number.NaN;
  const hasValidReset =
    Number.isFinite(resetMs) && resetMs > EPOCH_ZERO_GUARD_MS;
  const resetPassed = hasValidReset && resetMs <= nowMs;
  const secondsUntilReset =
    hasValidReset && resetMs > nowMs
      ? Math.max(1, Math.floor((resetMs - nowMs) / 1000))
      : null;
  const clampedRecorded = Math.max(0, Math.min(100, item.remainingPct));
  const effectiveRemainingPct = resetPassed ? 100 : clampedRecorded;

  return {
    ...item,
    resetsAt: hasValidReset ? item.resetsAt : null,
    effectiveRemainingPct,
    resetPassed,
    secondsUntilReset,
    status: deriveQuotaStatus(effectiveRemainingPct, resetPassed),
  };
}

export function formatCountdownSeconds(seconds: number | null): string {
  if (seconds === null || seconds <= 0) return "已重置";
  const days = Math.floor(seconds / 86400);
  const hours = Math.floor((seconds % 86400) / 3600);
  const mins = Math.max(1, Math.ceil((seconds % 3600) / 60));
  if (days > 0) {
    return hours > 0 ? `${days}天 ${hours}h` : `${days}天`;
  }
  if (hours > 0) {
    const remMins = Math.floor((seconds % 3600) / 60);
    return remMins > 0 ? `${hours}h ${remMins}m` : `${hours}h`;
  }
  return `${mins}m`;
}

export function formatExactResetLocalTime(
  resetsAtIso: string | null,
  nowDate: Date = new Date()
): string {
  if (!resetsAtIso) return "未设重置点";
  const ms = Date.parse(resetsAtIso);
  if (!Number.isFinite(ms)) return "未设重置点";
  const dt = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  const hhmm = `${pad(dt.getHours())}:${pad(dt.getMinutes())}`;
  const todayIso = formatLocalIsoDate(nowDate);
  const targetIso = formatLocalIsoDate(dt);
  if (targetIso === todayIso) {
    return `今日 ${hhmm}`;
  }
  const tomorrow = new Date(
    nowDate.getFullYear(),
    nowDate.getMonth(),
    nowDate.getDate() + 1
  );
  if (targetIso === formatLocalIsoDate(tomorrow)) {
    return `明日 ${hhmm}`;
  }
  return `${pad(dt.getMonth() + 1)}-${pad(dt.getDate())} ${hhmm}`;
}

export function formatRelativeTimestamp(
  iso: string | null,
  nowMs: number = Date.now()
): string {
  if (!iso) return "尚未校准";
  const ms = Date.parse(iso);
  if (!Number.isFinite(ms)) return "尚未校准";
  const diffSecs = Math.max(0, Math.floor((nowMs - ms) / 1000));
  if (diffSecs < 60) return "刚刚";
  if (diffSecs < 3600) return `${Math.floor(diffSecs / 60)} 分钟前`;
  if (diffSecs < 86400) return `${Math.floor(diffSecs / 3600)} 小时前`;
  return `${Math.floor(diffSecs / 86400)} 天前`;
}

export function splitRfc3339ToLocalDateAndTime(
  iso: string | null
): { dateIso: string; timeHm: string } {
  if (!iso) return { dateIso: "", timeHm: "" };
  const ms = Date.parse(iso);
  if (!Number.isFinite(ms)) return { dateIso: "", timeHm: "" };
  const dt = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return {
    dateIso: formatLocalIsoDate(dt),
    timeHm: `${pad(dt.getHours())}:${pad(dt.getMinutes())}`,
  };
}

export function combineLocalDateAndTimeToRfc3339(
  dateIso: string,
  timeHm: string
): string | null {
  const d = parseIsoDate(dateIso);
  if (!d) return null;
  const tm = /^(\d{1,2}):(\d{2})$/.exec(timeHm.trim() || "00:00");
  if (!tm) return null;
  const hh = Number(tm[1]);
  const mm = Number(tm[2]);
  if (hh < 0 || hh > 23 || mm < 0 || mm > 59) return null;
  return new Date(d.year, d.month - 1, d.day, hh, mm, 0, 0).toISOString();
}

export interface ParsedQuotaLineResult {
  remainingPct: number | null;
  resetsAtIso: string | null;
}

export interface ParsedQuotaPasteResult {
  primary: ParsedQuotaLineResult | null;
  secondary: ParsedQuotaLineResult | null;
}

function parseSingleQuotaSegment(
  segment: string,
  nowMs: number
): ParsedQuotaLineResult | null {
  const text = segment.trim();
  if (!text) return null;

  let remainingPct: number | null = null;
  const pctMatch = /(\d{1,3}(?:\.\d+)?)\s*%/.exec(text);
  if (pctMatch) {
    const rawVal = Math.max(0, Math.min(100, Number(pctMatch[1])));
    const isUsed = /(?:已用|已消耗|\bused\b|\bconsumed\b)/i.test(text) &&
      !/(?:剩余|\bremaining\b|\bleft\b)/i.test(text);
    remainingPct = isUsed ? Number((100 - rawVal).toFixed(1)) : rawVal;
  } else if (/(?:已耗尽|额度用尽|\bexhausted\b|\blimit reached\b)/i.test(text)) {
    remainingPct = 0;
  }

  let resetsAtIso: string | null = null;
  // 1. Explicit full date + time: YYYY-MM-DD HH:MM
  const explicitDt = /(\d{4})-(\d{1,2})-(\d{1,2})[T\s]+(\d{1,2}):(\d{2})/.exec(text);
  if (explicitDt) {
    const dt = new Date(
      Number(explicitDt[1]),
      Number(explicitDt[2]) - 1,
      Number(explicitDt[3]),
      Number(explicitDt[4]),
      Number(explicitDt[5]),
      0
    );
    resetsAtIso = dt.toISOString();
  } else {
    // 2. Today / Tomorrow + HH:MM (e.g. "今日 23:30", "明日 09:30", or bare "23:40")
    const hmMatch = /(明日|明天|今日|今天)?\s*\b(\d{1,2}):(\d{2})\b/.exec(text);
    if (hmMatch) {
      const hh = Number(hmMatch[2]);
      const mm = Number(hmMatch[3]);
      if (hh >= 0 && hh <= 23 && mm >= 0 && mm <= 59) {
        const base = new Date(nowMs);
        const candidate = new Date(
          base.getFullYear(),
          base.getMonth(),
          base.getDate(),
          hh,
          mm,
          0,
          0
        );
        if (
          hmMatch[1] === "明日" ||
          hmMatch[1] === "明天" ||
          candidate.getTime() <= nowMs
        ) {
          candidate.setDate(candidate.getDate() + 1);
        }
        resetsAtIso = candidate.toISOString();
      }
    } else {
      // 3. Relative duration: strip leading pool title (e.g. "Gemini 5h:" / "Claude/GPT 7d:") first
      const durationClause = text.replace(
        /^[^:：]*?\b\d+\s*(?:h|d|天|小时)\b[^:：]*[:：]\s*/i,
        ""
      );
      let offsetSecs = 0;
      let matchedRel = false;
      const dMatch = /(\d+)\s*(?:d|days?|天)/i.exec(durationClause);
      const hMatch = /(\d+)\s*(?:h|hrs?|hours?|小时|时)/i.exec(durationClause);
      const mMatch = /(\d+)\s*(?:m|mins?|minutes?|分钟|分)/i.exec(durationClause);
      if (dMatch) {
        offsetSecs += Number(dMatch[1]) * 86400;
        matchedRel = true;
      }
      if (hMatch) {
        offsetSecs += Number(hMatch[1]) * 3600;
        matchedRel = true;
      }
      if (mMatch) {
        offsetSecs += Number(mMatch[1]) * 60;
        matchedRel = true;
      }
      if (matchedRel && offsetSecs > 0) {
        resetsAtIso = new Date(nowMs + offsetSecs * 1000).toISOString();
      }
    }
  }

  if (remainingPct === null && resetsAtIso === null) {
    return null;
  }
  return { remainingPct, resetsAtIso };
}

/**
 * Parses single- or multi-line quota snippets pasted from Antigravity / Gemini / Google One.
 */
export function parseGoogleAiQuotaPaste(
  rawText: string,
  nowMs: number = Date.now()
): ParsedQuotaPasteResult {
  const lines = rawText
    .split(/[\r\n;；]+/)
    .map((l) => l.trim())
    .filter(Boolean);
  if (lines.length === 0) {
    return { primary: null, secondary: null };
  }

  let primary: ParsedQuotaLineResult | null = null;
  let secondary: ParsedQuotaLineResult | null = null;

  for (const line of lines) {
    const parsed = parseSingleQuotaSegment(line, nowMs);
    if (!parsed) continue;
    const isSecondaryHint = /(?:claude|gpt|3p|weekly|周度|周额度|7d|7\s*天)/i.test(line);
    if (isSecondaryHint && !secondary) {
      secondary = parsed;
    } else if (!primary) {
      primary = parsed;
    } else if (!secondary) {
      secondary = parsed;
    }
  }

  return { primary, secondary };
}
