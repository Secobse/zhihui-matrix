import { useId } from "react";
import {
  ArrowDownLeft,
  ArrowUpRight,
  Bot,
  Clock,
  Pause,
  Play,
  ShieldCheck,
  Terminal,
} from "lucide-react";
import { formatBinaryBytes } from "../../proxyHelpers";
import type { ProxyAccessMode, ProxyEngineSnapshot } from "../../types";
import {
  BACKDROP_COOKIE_12_PATH,
  buildSmoothSparklinePaths,
  CIRCLE_FAB_PATH,
  COOKIE_12_FAB_PATH,
  formatRatePerSec,
} from "./prismSvgUtils";
import type { PrismTelemetryState } from "./usePrismTelemetry";

export interface PrismHeroAndSpeedRowProps {
  readonly snapshot: ProxyEngineSnapshot;
  readonly telemetry: PrismTelemetryState;
  readonly busy: boolean;
  readonly onChangeAccessMode: (mode: ProxyAccessMode) => void;
  readonly onJumpToGroup: (groupName: string) => void;
}

function resolveGroupLeafSummary(
  snapshot: ProxyEngineSnapshot,
  groupName: string
): { label: string; delayText: string | null } {
  const grp = snapshot.groups.find((g) => g.name === groupName);
  if (!grp) return { label: "待选择", delayText: null };
  const now = grp.now ?? grp.members[0]?.name ?? "待选择";
  const subGrp = snapshot.groups.find((g) => g.name === now);
  const leafName = subGrp?.now ? `${now} · ${subGrp.now}` : now;
  const member =
    subGrp?.members.find((m) => m.name === subGrp.now) ??
    grp.members.find((m) => m.name === now);
  const delayText =
    member?.delayMs && member.delayMs > 0 ? `${member.delayMs} ms` : null;
  return { label: leafName, delayText };
}

export function PrismHeroAndSpeedRow({
  snapshot,
  telemetry,
  busy,
  onChangeAccessMode,
  onJumpToGroup,
}: PrismHeroAndSpeedRowProps) {
  const gradUid = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const isRunning = snapshot.accessMode !== "off" && snapshot.coreRunning;

  const mainExit = resolveGroupLeafSummary(snapshot, snapshot.mainGroupName);
  const aiExit = resolveGroupLeafSummary(snapshot, snapshot.aiGroupName);

  const statusText =
    snapshot.accessMode === "hybrid"
      ? "状态 · 系统代理 + TUN 运行中"
      : snapshot.accessMode === "tun"
        ? "状态 · 仅 TUN 增强运行中"
        : snapshot.accessMode === "sysproxy"
          ? "状态 · 仅系统代理运行中"
          : snapshot.guard.standbyPortListening
            ? `状态 · 待命 (:${snapshot.mixedPort} 保活)`
            : "状态 · 系统默认直连";

  const upFmt = formatRatePerSec(telemetry.upRateBps);
  const downFmt = formatRatePerSec(telemetry.downRateBps);
  const peakUpFmt = formatRatePerSec(telemetry.peakUpBps);
  const peakDownFmt = formatRatePerSec(telemetry.peakDownBps);
  const upSpark = buildSmoothSparklinePaths(telemetry.upSeries, 280, 56);
  const downSpark = buildSmoothSparklinePaths(telemetry.downSeries, 280, 56);

  const handleFabToggle = () => {
    if (busy) return;
    if (snapshot.accessMode !== "off") {
      onChangeAccessMode("off");
    } else {
      const target: ProxyAccessMode =
        snapshot.desiredAccessMode !== "off" ? snapshot.desiredAccessMode : "sysproxy";
      onChangeAccessMode(target);
    }
  };

  return (
    <section className="vb-stagger-1 grid grid-cols-1 items-stretch gap-3.5 @compact:grid-cols-12 @bento:gap-4">
      {/* Hero Status & Polar-Harmonic 12-Petal Start/Stop FAB (7 cols in compact, 6 cols in full Bento) */}
      <div className="vb-prism-card relative flex min-h-[184px] items-center justify-between gap-4 overflow-hidden px-5 py-4 @compact:col-span-7 @bento:col-span-6 @bento:min-h-[192px] @bento:gap-5 @bento:px-6 @bento:py-5">
        <div
          aria-hidden="true"
          className="pointer-events-none absolute -top-10 -right-8 h-68 w-68 rounded-full transition-opacity duration-500"
          style={{
            background: "radial-gradient(circle, var(--banner-glow) 0%, transparent 70%)",
            opacity: isRunning ? 1 : 0.25,
          }}
        />
        <svg
          aria-hidden="true"
          viewBox="0 0 200 200"
          fill="none"
          data-paused={!isRunning}
          className="vb-petal-ambient pointer-events-none absolute -top-12 -right-11 h-64 w-64"
          style={{ opacity: isRunning ? 0.16 : 0.05 }}
        >
          <path d={BACKDROP_COOKIE_12_PATH} fill="var(--accent)" />
        </svg>

        <div className="relative z-10 flex h-full min-w-0 flex-1 flex-col justify-between gap-3">
          <div className="flex flex-wrap items-center gap-2">
            <span
              className="inline-flex items-center gap-2 rounded-full px-3 py-1 text-xs font-semibold"
              style={{
                backgroundColor: isRunning ? "var(--ok-bg)" : "var(--prism-block)",
                color: isRunning ? "var(--ok-text)" : "var(--text-secondary)",
              }}
            >
              <span
                className={`inline-block h-2 w-2 rounded-full ${isRunning ? "vb-live-dot" : ""}`}
                style={{
                  backgroundColor: isRunning ? "var(--ok-icon)" : "var(--text-faint)",
                }}
              />
              {statusText}
            </span>

            {snapshot.aiGroupName && (
              <button
                type="button"
                onClick={() => onJumpToGroup(snapshot.aiGroupName)}
                className="vb-elastic vb-prism-block inline-flex max-w-full items-center gap-1.5 rounded-full px-3 py-1 text-xs"
                style={{ color: "var(--text-secondary)" }}
              >
                <Bot aria-hidden="true" className="h-3.5 w-3.5 shrink-0" style={{ color: "var(--accent)" }} />
                <span className="truncate tabular-nums">
                  {snapshot.aiGroupName} → {aiExit.label}
                  {aiExit.delayText ? ` · ${aiExit.delayText}` : ""}
                </span>
              </button>
            )}
          </div>

          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => snapshot.mainGroupName && onJumpToGroup(snapshot.mainGroupName)}
              className="vb-elastic inline-flex max-w-full min-w-0 items-center gap-2 text-left"
            >
              <span
                className="shrink-0 rounded-[10px] px-2.5 py-1 font-mono text-xs font-bold tabular-nums"
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent-text)",
                }}
              >
                {snapshot.mainGroupName || "默认出口"}
              </span>
              <span
                className="truncate font-mono text-[18px] leading-[24px] font-bold tracking-[-0.02em] tabular-nums @bento:text-[21px] @bento:leading-[27px]"
                style={{ color: "var(--text-primary)" }}
              >
                {mainExit.label}
              </span>
            </button>

            <span
              className="inline-flex shrink-0 items-center gap-1 rounded-full px-2.5 py-0.5 text-[11.5px] font-medium"
              style={{
                backgroundColor: "var(--ok-bg)",
                color: "var(--ok-text)",
              }}
            >
              <ShieldCheck aria-hidden="true" className="h-3.5 w-3.5" />
              {mainExit.delayText ? `${mainExit.delayText} · 防抖容灾` : "原生规则透传"}
            </span>
          </div>

          <div
            className="flex flex-wrap items-center gap-4 text-xs"
            style={{ color: "var(--text-muted)" }}
          >
            <span className="inline-flex items-center gap-1.5 tabular-nums">
              <Terminal aria-hidden="true" className="h-3.5 w-3.5" />
              Concord {snapshot.binary.version || "v0.1.1"} · 127.0.0.1:{snapshot.mixedPort}
            </span>
            <span className="inline-flex items-center gap-1.5 font-mono tabular-nums">
              <Clock aria-hidden="true" className="h-3.5 w-3.5" />
              {telemetry.uptimeText}
            </span>
          </div>
        </div>

        <button
          type="button"
          disabled={busy}
          onClick={handleFabToggle}
          aria-label={isRunning ? "暂停代理接管" : "开启代理接管"}
          className="vb-scallop-fab relative z-10 flex shrink-0 cursor-pointer items-center justify-center disabled:opacity-50"
        >
          <svg viewBox="0 0 100 100" className="h-full w-full" aria-hidden="true">
            <path
              d={isRunning ? COOKIE_12_FAB_PATH : CIRCLE_FAB_PATH}
              fill={isRunning ? "var(--accent)" : "var(--prism-inset)"}
              style={{
                transform: isRunning ? "rotate(0deg) scale(1)" : "rotate(-30deg) scale(0.94)",
              }}
            />
          </svg>
          {isRunning ? (
            <Pause
              aria-hidden="true"
              className="absolute h-7 w-7"
              style={{ color: "var(--accent-on)", fill: "currentColor" }}
            />
          ) : (
            <Play
              aria-hidden="true"
              className="absolute ml-0.5 h-7 w-7"
              style={{ color: "var(--text-primary)", fill: "currentColor" }}
            />
          )}
        </button>
      </div>

      {/* Adaptive Speed Cards: 2-row height-matched stack in @compact (5 cols), 2 side-by-side tall cards in @bento (6 cols) */}
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 @compact:col-span-5 @compact:grid-cols-1 @compact:grid-rows-2 @bento:col-span-6 @bento:grid-cols-2 @bento:grid-rows-1 @bento:gap-4">
        {/* Upload Live Cubic Sparkline Card */}
        <div className="vb-prism-card relative flex min-h-[86px] flex-col justify-between overflow-hidden @bento:min-h-[192px]">
          <div className="relative z-10 flex flex-col gap-1 px-4 pt-3 @bento:gap-1.5 @bento:px-5 @bento:pt-5">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <span
                  className="vb-prism-well flex h-6.5 w-6.5 shrink-0 items-center justify-center @bento:h-7.5 @bento:w-7.5"
                  style={{ color: "var(--text-secondary)" }}
                >
                  <ArrowUpRight aria-hidden="true" className="h-3.5 w-3.5 @bento:h-4 @bento:w-4" />
                </span>
                <span className="text-xs font-semibold @bento:text-[13px]" style={{ color: "var(--text-secondary)" }}>
                  上行速率
                </span>
              </div>
              <span className="truncate text-[11px] tabular-nums @bento:text-[11.5px]" style={{ color: "var(--text-muted)" }}>
                峰值 {peakUpFmt.value} {peakUpFmt.unit}
              </span>
            </div>
            <div className="flex items-baseline justify-between gap-2 @bento:block @bento:pt-0.5">
              <div className="flex items-baseline gap-1.5">
                <span
                  className="font-mono text-[22px] leading-[26px] font-bold tracking-[-0.025em] tabular-nums @bento:text-[28px] @bento:leading-[33px]"
                  style={{ color: "var(--text-primary)" }}
                >
                  {upFmt.value}
                </span>
                <span className="text-xs font-semibold @bento:text-[13px]" style={{ color: "var(--text-muted)" }}>
                  {upFmt.unit}
                </span>
              </div>
              <span className="text-[11px] tabular-nums @bento:mt-1 @bento:block @bento:text-xs" style={{ color: "var(--text-muted)" }}>
                累计 {formatBinaryBytes(telemetry.overview?.uploadTotalBytes ?? 0)}
              </span>
            </div>
          </div>

          <svg
            viewBox="0 0 280 56"
            preserveAspectRatio="none"
            className="block h-7 w-full @bento:h-14"
            aria-hidden="true"
          >
            <defs>
              <linearGradient id={`upGrad-${gradUid}`} x1="0" y1="0" x2="0" y2="1">
                <stop offset="0%" stopColor="var(--series-muted)" stopOpacity="0.34" />
                <stop offset="100%" stopColor="var(--series-muted)" stopOpacity="0.02" />
              </linearGradient>
            </defs>
            <path d={upSpark.area} fill={`url(#upGrad-${gradUid})`} />
            <path
              d={upSpark.line}
              fill="none"
              stroke="var(--series-muted)"
              strokeWidth="2.2"
              strokeLinecap="round"
            />
          </svg>
        </div>

        {/* Download Live Cubic Sparkline Card */}
        <div className="vb-prism-card relative flex min-h-[86px] flex-col justify-between overflow-hidden @bento:min-h-[192px]">
          <div className="relative z-10 flex flex-col gap-1 px-4 pt-3 @bento:gap-1.5 @bento:px-5 @bento:pt-5">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <span
                  className="flex h-6.5 w-6.5 shrink-0 items-center justify-center rounded-[9px] @bento:h-7.5 @bento:w-7.5 @bento:rounded-[10px]"
                  style={{
                    backgroundColor: "var(--accent-soft)",
                    color: "var(--accent-text)",
                  }}
                >
                  <ArrowDownLeft aria-hidden="true" className="h-3.5 w-3.5 @bento:h-4 @bento:w-4" />
                </span>
                <span className="text-xs font-semibold @bento:text-[13px]" style={{ color: "var(--text-secondary)" }}>
                  下行速率
                </span>
              </div>
              <span className="truncate text-[11px] tabular-nums @bento:text-[11.5px]" style={{ color: "var(--text-muted)" }}>
                峰值 {peakDownFmt.value} {peakDownFmt.unit}
              </span>
            </div>
            <div className="flex items-baseline justify-between gap-2 @bento:block @bento:pt-0.5">
              <div className="flex items-baseline gap-1.5">
                <span
                  className="font-mono text-[22px] leading-[26px] font-bold tracking-[-0.025em] tabular-nums @bento:text-[28px] @bento:leading-[33px]"
                  style={{ color: "var(--text-primary)" }}
                >
                  {downFmt.value}
                </span>
                <span className="text-xs font-semibold @bento:text-[13px]" style={{ color: "var(--text-muted)" }}>
                  {downFmt.unit}
                </span>
              </div>
              <span className="text-[11px] tabular-nums @bento:mt-1 @bento:block @bento:text-xs" style={{ color: "var(--text-muted)" }}>
                累计 {formatBinaryBytes(telemetry.overview?.downloadTotalBytes ?? 0)}
              </span>
            </div>
          </div>

          <svg
            viewBox="0 0 280 56"
            preserveAspectRatio="none"
            className="block h-7 w-full @bento:h-14"
            aria-hidden="true"
          >
            <defs>
              <linearGradient id={`downGrad-${gradUid}`} x1="0" y1="0" x2="0" y2="1">
                <stop offset="0%" stopColor="var(--accent)" stopOpacity="0.32" />
                <stop offset="100%" stopColor="var(--accent)" stopOpacity="0.02" />
              </linearGradient>
            </defs>
            <path d={downSpark.area} fill={`url(#downGrad-${gradUid})`} />
            <path
              d={downSpark.line}
              fill="none"
              stroke="var(--accent)"
              strokeWidth="2.4"
              strokeLinecap="round"
            />
          </svg>
        </div>
      </div>
    </section>
  );
}
