import { Clock, Layers } from "lucide-react";
import {
  evaluateLiveAgyBucket,
  formatCountdownSeconds,
  formatExactResetLocalTime,
} from "../../googleAiHelpers";
import type {
  GoogleAiAgyBucketItem,
  GoogleAiQuotaBucketStatus,
  GoogleAiQuotaBucketView,
} from "../../types";

export interface GoogleAiQuotaBucketsGridProps {
  readonly livePrimary: GoogleAiQuotaBucketView;
  readonly liveSecondary: GoogleAiQuotaBucketView;
  readonly agyBuckets: readonly GoogleAiAgyBucketItem[];
  readonly agyDetectedPlan: string | null;
  readonly nowMs: number;
}

function resolveQuotaTone(status: GoogleAiQuotaBucketStatus): {
  barColor: string;
  textColor: string;
  badgeText: string;
} {
  switch (status) {
    case "reset_ready":
      return {
        barColor: "var(--ok-text)",
        textColor: "var(--ok-text)",
        badgeText: "窗口已重置 · 满额就绪",
      };
    case "ready":
      return {
        barColor: "var(--accent)",
        textColor: "var(--accent-text)",
        badgeText: "余量充沛",
      };
    case "moderate":
      return {
        barColor: "var(--warn-text)",
        textColor: "var(--warn-text)",
        badgeText: "中度消耗",
      };
    case "low":
      return {
        barColor: "var(--warn-text)",
        textColor: "var(--warn-text)",
        badgeText: "余量偏低",
      };
    case "exhausted":
      return {
        barColor: "var(--err-text)",
        textColor: "var(--err-text)",
        badgeText: "冷却等待重置",
      };
    default:
      return {
        barColor: "var(--text-faint)",
        textColor: "var(--text-muted)",
        badgeText: "待首次校准",
      };
  }
}

function formatPctDisplay(pct: number | null): string {
  if (pct === null) return "--%";
  return `${pct.toFixed(pct % 1 === 0 ? 0 : 1)}%`;
}

function QuotaBucketRow({
  bucket,
  nowDate,
}: {
  readonly bucket: GoogleAiQuotaBucketView;
  readonly nowDate: Date;
}) {
  const tone = resolveQuotaTone(bucket.status);
  const pct = bucket.effectiveRemainingPct;
  const barWidth = pct === null ? 0 : Math.max(0, Math.min(100, pct));

  return (
    <div
      className="rounded-[18px] px-3.5 py-3"
      style={{ backgroundColor: "var(--prism-block)" }}
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2">
          <span
            className="truncate text-xs font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            {bucket.label}
          </span>
          <span
            className="shrink-0 rounded-full px-2 py-0.5 text-[10px] font-medium"
            style={{
              backgroundColor: "var(--prism-inset)",
              color: tone.textColor,
            }}
          >
            {tone.badgeText}
          </span>
        </div>
        <span
          className="shrink-0 font-mono text-sm font-bold tabular-nums"
          style={{ color: tone.textColor }}
        >
          {formatPctDisplay(pct)}
        </span>
      </div>

      <div
        className="mt-2 h-2 w-full overflow-hidden rounded-full"
        style={{ backgroundColor: "var(--prism-inset)" }}
      >
        <div
          className="h-full rounded-full transition-all duration-300"
          style={{
            width: `${barWidth}%`,
            backgroundColor: tone.barColor,
          }}
        />
      </div>

      <div
        className="mt-2 flex flex-wrap items-center justify-between gap-2 text-[11px] tabular-nums"
        style={{ color: "var(--text-muted)" }}
      >
        <span className="inline-flex items-center gap-1">
          <Clock className="h-3 w-3 shrink-0" />
          {bucket.resetPassed ? (
            <span style={{ color: "var(--ok-text)" }}>
              原重置点 {formatExactResetLocalTime(bucket.resetsAt, nowDate)} 已过线恢复
            </span>
          ) : bucket.resetsAt ? (
            <span>
              重置时间{" "}
              <strong style={{ color: "var(--text-secondary)" }}>
                {formatExactResetLocalTime(bucket.resetsAt, nowDate)}
              </strong>
            </span>
          ) : (
            <span>尚未记录重置时间</span>
          )}
        </span>
        {bucket.secondsUntilReset !== null && bucket.secondsUntilReset > 0 && (
          <span
            className="font-mono font-semibold tabular-nums"
            style={{ color: "var(--text-secondary)" }}
          >
            {formatCountdownSeconds(bucket.secondsUntilReset)} 后重置
          </span>
        )}
      </div>
    </div>
  );
}

export function GoogleAiQuotaBucketsGrid({
  livePrimary,
  liveSecondary,
  agyBuckets,
  agyDetectedPlan,
  nowMs,
}: GoogleAiQuotaBucketsGridProps) {
  const nowDate = new Date(nowMs);
  const singlePoolOnly =
    agyBuckets.length === 1 && liveSecondary.effectiveRemainingPct === null;

  return (
    <div className="space-y-2.5">
      <div className={`grid grid-cols-1 gap-2.5 ${singlePoolOnly ? "" : "sm:grid-cols-2"}`}>
        <QuotaBucketRow bucket={livePrimary} nowDate={nowDate} />
        {!singlePoolOnly && <QuotaBucketRow bucket={liveSecondary} nowDate={nowDate} />}
      </div>

      {agyBuckets.length > 0 && (
        <div
          className="space-y-2 rounded-[18px] px-3.5 py-2.5"
          style={{ backgroundColor: "var(--prism-block)" }}
        >
          <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
            <span
              className="inline-flex items-center gap-1.5 font-semibold"
              style={{ color: "var(--text-secondary)" }}
            >
              <Layers
                className="h-3 w-3 shrink-0"
                style={{ color: "var(--accent)" }}
              />
              {agyBuckets.length === 1 ? "agy 实时单池余量" : `agy 实时${agyBuckets.length === 4 ? "四" : "多"}池细分余量`}
            </span>
            {agyDetectedPlan && (
              <span
                className="rounded-full px-2 py-0.5 text-[10px] font-medium"
                style={{
                  backgroundColor: "var(--prism-inset)",
                  color: "var(--text-muted)",
                }}
              >
                官方识别：{agyDetectedPlan}
              </span>
            )}
          </div>

          <div className={`grid gap-2 ${agyBuckets.length === 1 ? "grid-cols-1" : "grid-cols-2 sm:grid-cols-4"}`}>
            {agyBuckets.map((raw) => {
              const live = evaluateLiveAgyBucket(raw, nowMs);
              const tone = resolveQuotaTone(live.status);
              const width = Math.max(0, Math.min(100, live.effectiveRemainingPct));

              return (
                <div
                  key={`${raw.id}-${raw.window}`}
                  className="rounded-xl px-2.5 py-2"
                  style={{
                    backgroundColor: "var(--prism-card)",
                  }}
                >
                  <div className="flex items-center justify-between gap-1">
                    <span
                      className="truncate text-[11px] font-semibold"
                      style={{ color: "var(--text-primary)" }}
                    >
                      {live.label}
                    </span>
                    <span
                      className="shrink-0 font-mono text-[11px] font-bold tabular-nums"
                      style={{ color: tone.textColor }}
                    >
                      {formatPctDisplay(live.effectiveRemainingPct)}
                    </span>
                  </div>

                  <div
                    className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full"
                    style={{ backgroundColor: "var(--prism-inset)" }}
                  >
                    <div
                      className="h-full rounded-full transition-all duration-300"
                      style={{
                        width: `${width}%`,
                        backgroundColor: tone.barColor,
                      }}
                    />
                  </div>

                  <div
                    className="mt-1.5 truncate text-[10px] tabular-nums"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {live.resetPassed ? (
                      <span style={{ color: "var(--ok-text)" }}>已过线满额</span>
                    ) : live.secondsUntilReset !== null &&
                      live.secondsUntilReset > 0 ? (
                      <span>
                        {formatCountdownSeconds(live.secondsUntilReset)} 后 ·{" "}
                        {formatExactResetLocalTime(live.resetsAt, nowDate)}
                      </span>
                    ) : (
                      <span>满额待启用 ({live.window})</span>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}
