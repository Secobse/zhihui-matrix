import { describe, expect, it } from "vitest";
import { createEmptyGoogleAiOverview } from "./googleAiApi";
import {
  combineLocalDateAndTimeToRfc3339,
  computeBillingProgressPct,
  computeNextRenewalLocalIso,
  evaluateLiveAgyBucket,
  evaluateLiveQuotaBucket,
  formatCountdownSeconds,
  parseGoogleAiQuotaPaste,
  splitRfc3339ToLocalDateAndTime,
} from "./googleAiHelpers";
import {
  MAX_GOOGLE_AI_ACCOUNTS,
  type GoogleAiAgyBucketItem,
  type GoogleAiQuotaBucketView,
} from "./types";

describe("Google AI Subscription & Quota Helpers", () => {
  it("enforces MAX_GOOGLE_AI_ACCOUNTS === 10 and matches default overview state", () => {
    expect(MAX_GOOGLE_AI_ACCOUNTS).toBe(10);
    const empty = createEmptyGoogleAiOverview();
    expect(empty.maxAccounts).toBe(10);
    expect(empty.syncSettings.autoSyncEnabled).toBe(true);
    expect(empty.syncSettings.syncOnPageOpen).toBe(true);
    expect(empty.syncSettings.intervalMinutes).toBe(30);
    expect(empty.agyCli.installed).toBe(false);
    expect(empty.agyCli.defaultLoggedIn).toBe(false);
    expect(empty.agyCli.defaultEmailHint).toBeNull();
  });

  it("computes next monthly/yearly renewal dates locally without UTC drift", () => {
    const fakeToday = new Date(2026, 11, 24, 15, 0, 0); // 2026-12-24 local
    expect(computeNextRenewalLocalIso("2026-09-15", "monthly", fakeToday)).toBe(
      "2027-01-15"
    );
    // End-of-month clamping: Jan 31 -> Feb 28 in non-leap year 2027
    const febToday = new Date(2027, 1, 10, 12, 0, 0); // 2027-02-10
    expect(computeNextRenewalLocalIso("2027-01-31", "monthly", febToday)).toBe(
      "2027-02-28"
    );
    expect(computeNextRenewalLocalIso("2026-05-20", "yearly", fakeToday)).toBe(
      "2027-05-20"
    );
  });

  it("evaluates live quota bucket countdowns and rolls over expired reset windows to 100%", () => {
    const nowMs = Date.parse("2026-12-24T10:00:00Z");
    const coolingBucket: GoogleAiQuotaBucketView = {
      label: "Gemini 主池 (5h 窗口)",
      windowHours: 5,
      recordedRemainingPct: 0,
      effectiveRemainingPct: 0,
      resetsAt: "2026-12-24T12:30:00Z",
      resetPassed: false,
      secondsUntilReset: null,
      status: "exhausted",
    };

    const activeView = evaluateLiveQuotaBucket(coolingBucket, nowMs);
    expect(activeView.status).toBe("exhausted");
    expect(activeView.effectiveRemainingPct).toBe(0);
    expect(activeView.secondsUntilReset).toBe(2.5 * 3600);
    expect(formatCountdownSeconds(activeView.secondsUntilReset)).toBe("2h 30m");

    // Once client clock passes 12:30:00Z, bucket automatically recovers to 100% reset_ready
    const afterResetMs = Date.parse("2026-12-24T12:31:00Z");
    const rolledView = evaluateLiveQuotaBucket(coolingBucket, afterResetMs);
    expect(rolledView.resetPassed).toBe(true);
    expect(rolledView.effectiveRemainingPct).toBe(100);
    expect(rolledView.status).toBe("reset_ready");
    expect(rolledView.secondsUntilReset).toBeNull();
  });

  it("evaluates live agy 4-bucket items with rollover and 1970 epoch-zero guard", () => {
    const nowMs = Date.parse("2026-12-24T10:00:00Z");
    const claudeWeekly: GoogleAiAgyBucketItem = {
      id: "3p-weekly",
      groupName: "Claude & GPT",
      label: "Claude/GPT 7d",
      window: "7d",
      remainingPct: 14.5,
      resetsAt: "2026-12-26T10:00:00Z",
    };

    const liveLow = evaluateLiveAgyBucket(claudeWeekly, nowMs);
    expect(liveLow.status).toBe("low");
    expect(liveLow.effectiveRemainingPct).toBe(14.5);
    expect(liveLow.resetPassed).toBe(false);
    expect(liveLow.secondsUntilReset).toBe(2 * 86400);

    const rolled = evaluateLiveAgyBucket(
      claudeWeekly,
      Date.parse("2026-12-26T10:05:00Z")
    );
    expect(rolled.resetPassed).toBe(true);
    expect(rolled.effectiveRemainingPct).toBe(100);
    expect(rolled.status).toBe("reset_ready");
    expect(rolled.secondsUntilReset).toBeNull();

    // Unused agy bucket returning 1970-01-01T00:00:00Z must NOT be treated as resetPassed
    const unusedBucket: GoogleAiAgyBucketItem = {
      id: "gemini-weekly",
      groupName: "Gemini Models",
      label: "Gemini 7d",
      window: "7d",
      remainingPct: 100,
      resetsAt: "1970-01-01T00:00:00Z",
    };
    const liveUnused = evaluateLiveAgyBucket(unusedBucket, nowMs);
    expect(liveUnused.resetsAt).toBeNull();
    expect(liveUnused.resetPassed).toBe(false);
    expect(liveUnused.effectiveRemainingPct).toBe(100);
    expect(liveUnused.status).toBe("ready");
    expect(liveUnused.secondsUntilReset).toBeNull();
  });

  it("parses English and Chinese official quota paste snippets including multi-pool text", () => {
    const baseMs = new Date(2026, 11, 24, 10, 0, 0).getTime();

    const en = parseGoogleAiQuotaPaste(
      "Gemini: 64% remaining, resets in 3h 25m\nClaude & 3P weekly: 82% remaining, resets in 4d 6h",
      baseMs
    );
    expect(en.primary?.remainingPct).toBe(64);
    expect(en.primary?.resetsAtIso).toBe(
      new Date(baseMs + (3 * 3600 + 25 * 60) * 1000).toISOString()
    );
    expect(en.secondary?.remainingPct).toBe(82);
    expect(en.secondary?.resetsAtIso).toBe(
      new Date(baseMs + (4 * 86400 + 6 * 3600) * 1000).toISOString()
    );

    // "已用 72%" converts automatically to remaining 28%
    const zh = parseGoogleAiQuotaPaste("已用 72% · 2小时15分钟后重置", baseMs);
    expect(zh.primary?.remainingPct).toBe(28);
    expect(zh.primary?.resetsAtIso).toBe(
      new Date(baseMs + (2 * 3600 + 15 * 60) * 1000).toISOString()
    );

    // Exhausted snippet + explicit tomorrow HH:MM
    const exhausted = parseGoogleAiQuotaPaste(
      "Claude/GPT 7d: Limit reached, 明日 09:30 重置",
      baseMs
    );
    expect(exhausted.secondary?.remainingPct).toBe(0);
    expect(exhausted.secondary?.resetsAtIso).toBe(
      new Date(2026, 11, 25, 9, 30, 0, 0).toISOString()
    );
  });

  it("round-trips local date and HH:MM to RFC3339 and computes billing progress", () => {
    const iso = combineLocalDateAndTimeToRfc3339("2026-12-28", "14:35");
    expect(iso).not.toBeNull();
    const split = splitRfc3339ToLocalDateAndTime(iso);
    expect(split).toEqual({ dateIso: "2026-12-28", timeHm: "14:35" });

    const mid = new Date(2026, 11, 16, 9, 0, 0);
    expect(computeBillingProgressPct("2026-12-01", "2026-12-31", mid)).toBe(50);
  });
});
