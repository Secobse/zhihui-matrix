import { useEffect, useState } from "react";
import {
  Cpu,
  CreditCard,
  Laptop,
  LifeBuoy,
  RefreshCw,
  RotateCcw,
  SlidersHorizontal,
  Wrench,
} from "lucide-react";
import { formatExpireCountdown, formatQuotaUsage } from "../../proxyHelpers";
import type { ProxyEngineSnapshot, QuickCheckReport } from "../../types";
import { buildWavyProgressPath } from "./prismSvgUtils";

export interface PrismWidgetsRowProps {
  readonly snapshot: ProxyEngineSnapshot;
  readonly coreMemoryMb: number | null;
  readonly quickReport: QuickCheckReport | null;
  readonly quickFixing: boolean;
  readonly refreshingSub: boolean;
  readonly busy: boolean;
  readonly onRefreshSubscription: (id: string) => void;
  readonly onOpenSubscriptions: () => void;
  readonly onQuickFix: () => void;
  readonly onOpenRescuePopover: () => void;
  readonly onOpenTuneDrawer: () => void;
  readonly onUndoLastChange: () => void;
}

export function PrismWidgetsRow({
  snapshot,
  coreMemoryMb,
  quickReport,
  quickFixing,
  refreshingSub,
  busy,
  onRefreshSubscription,
  onOpenSubscriptions,
  onQuickFix,
  onOpenRescuePopover,
  onOpenTuneDrawer,
  onUndoLastChange,
}: PrismWidgetsRowProps) {
  const activeSub =
    snapshot.subscriptions.find((s) => s.id === snapshot.activeSubscriptionId) ??
    snapshot.subscriptions[0] ??
    null;
  const quota = activeSub
    ? formatQuotaUsage(activeSub.uploadBytes, activeSub.downloadBytes, activeSub.totalBytes)
    : null;
  const expiry = activeSub ? formatExpireCountdown(activeSub.expireUnix) : null;

  // Gentle sinusoidal wave drift while active (respecting prefers-reduced-motion)
  const [wavePhase, setWavePhase] = useState(0);
  useEffect(() => {
    if (!snapshot.coreRunning) return;
    if (
      typeof window !== "undefined" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches
    ) {
      return;
    }
    const timer = window.setInterval(() => {
      setWavePhase((p) => (p - 0.32) % (Math.PI * 2));
    }, 90);
    return () => window.clearInterval(timer);
  }, [snapshot.coreRunning]);

  const share = quota?.hasQuota ? Math.max(0.06, quota.percent / 100) : 0.35;
  const wave = buildWavyProgressPath(236, share, wavePhase);

  const mainGroup = snapshot.groups.find((g) => g.name === snapshot.mainGroupName);
  const aiGroup = snapshot.groups.find((g) => g.name === snapshot.aiGroupName);
  const mainMs =
    mainGroup?.members.find((m) => m.name === mainGroup.now)?.delayMs ?? null;
  const aiMs =
    aiGroup?.members.find((m) => m.name === aiGroup.now)?.delayMs ?? null;

  const probeCells = [
    {
      badge: "核",
      title: "Concord",
      val: snapshot.coreRunning
        ? "在线"
        : snapshot.guard.standbyPortListening
          ? "待命"
          : "离线",
      ok: snapshot.coreRunning || snapshot.guard.standbyPortListening,
    },
    {
      badge: "默",
      title: "默认出口",
      val: mainMs ? `${mainMs} ms` : mainGroup?.now ?? "就绪",
      ok: true,
    },
    {
      badge: "AI",
      title: "AI 出口",
      val: aiMs ? `${aiMs} ms` : aiGroup?.now ?? "就绪",
      ok: true,
    },
    {
      badge: "TS",
      title: snapshot.guard.tailscaleRunning ? "Tailscale" : "国内 DNS",
      val: snapshot.guard.tailscaleRunning ? "直连" : "分流",
      ok: quickReport ? quickReport.healthy : true,
    },
  ];

  const allHealthy = quickReport ? quickReport.healthy : true;
  const ruleCount = snapshot.userRules.length;
  const enabledRuleCount = snapshot.userRules.filter((r) => r.enabled).length;

  return (
    <section className="vb-stagger-3 grid grid-cols-1 gap-3.5 @xl:grid-cols-2 @bento:grid-cols-4 @bento:gap-4">
      {/* Card 1: Current Subscription with Living Sinusoidal Wavy Progress */}
      <div className="vb-prism-card flex min-h-[152px] flex-col justify-between gap-2.5 p-4 @5xl:min-h-[168px] @5xl:p-5">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <CreditCard aria-hidden="true" className="h-4 w-4" style={{ color: "var(--accent)" }} />
            <span className="text-xs font-semibold" style={{ color: "var(--text-secondary)" }}>
              当前订阅
            </span>
          </div>
          <div className="flex items-center gap-1.5">
            {expiry && (
              <span
                className="rounded-full px-2.5 py-0.5 text-[11px] font-medium tabular-nums"
                style={{
                  backgroundColor: expiry.warning ? "var(--warn-bg)" : "var(--accent-soft)",
                  color: expiry.warning ? "var(--warn-text)" : "var(--accent-text)",
                }}
              >
                {expiry.text}
              </span>
            )}
            <button
              type="button"
              disabled={busy || !activeSub}
              onClick={() => activeSub && onRefreshSubscription(activeSub.id)}
              aria-label="更新当前订阅"
              className="vb-elastic vb-prism-block flex h-7 w-7 items-center justify-center rounded-full disabled:opacity-50"
              style={{ color: "var(--text-secondary)" }}
            >
              <RefreshCw
                aria-hidden="true"
                className={`h-3.5 w-3.5 ${refreshingSub ? "prism-busy-pulse" : ""}`}
              />
            </button>
          </div>
        </div>

        <button
          type="button"
          onClick={onOpenSubscriptions}
          className="vb-elastic flex flex-col gap-0.5 text-left"
        >
          <span
            className="truncate text-[13.5px] font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            {activeSub ? activeSub.name : "点击添加或导入订阅"}
          </span>
          <div className="flex items-baseline justify-between gap-2">
            <span
              className="font-mono text-xs font-semibold tabular-nums"
              style={{ color: "var(--text-primary)" }}
            >
              {quota?.hasQuota ? (
                <>
                  {quota.percent}%{" "}
                  <span className="font-sans font-normal" style={{ color: "var(--text-muted)" }}>
                    已用
                  </span>
                </>
              ) : activeSub ? (
                `${activeSub.nodeCount} 个节点`
              ) : (
                "未配置订阅"
              )}
            </span>
            <span className="font-mono text-[11.5px] tabular-nums" style={{ color: "var(--text-muted)" }}>
              {quota?.hasQuota ? `${quota.usedText} / ${quota.totalText}` : "点此管理订阅 →"}
            </span>
          </div>
        </button>

        <svg
          viewBox="0 0 236 16"
          className="h-4 w-full overflow-visible"
          aria-label="订阅流量配额进度"
        >
          {wave.waveD && (
            <path
              d={wave.waveD}
              fill="none"
              stroke="var(--accent)"
              strokeWidth="3.8"
              strokeLinecap="round"
            />
          )}
          <line
            x1={wave.trackX1}
            y1="8"
            x2={wave.trackX2}
            y2="8"
            stroke="var(--prism-inset)"
            strokeWidth="3.8"
            strokeLinecap="round"
          />
          <circle cx={wave.endDotX} cy="8" r="2.2" fill="var(--accent)" />
        </svg>
      </div>

      {/* Card 2: Second-Level 网络急救 2x2 Grid & Non-Destructive Quick Fix */}
      <div className="vb-prism-card flex min-h-[152px] flex-col justify-between gap-2.5 p-4 @5xl:min-h-[168px] @5xl:p-5">
        <div className="flex items-center justify-between gap-2">
          <button
            type="button"
            onClick={onOpenRescuePopover}
            className="vb-elastic flex items-center gap-2 text-left"
          >
            <LifeBuoy aria-hidden="true" className="h-4 w-4" style={{ color: "var(--accent)" }} />
            <span className="text-xs font-semibold" style={{ color: "var(--text-secondary)" }}>
              网络急救
            </span>
          </button>
          <div className="flex items-center gap-1.5">
            <span
              className="rounded-full px-2 py-0.5 text-[11px] font-medium"
              style={{
                backgroundColor: allHealthy ? "var(--ok-bg)" : "var(--warn-bg)",
                color: allHealthy ? "var(--ok-text)" : "var(--warn-text)",
              }}
            >
              {allHealthy ? "全部可用" : "建议修复"}
            </span>
            <button
              type="button"
              disabled={busy || quickFixing}
              onClick={onQuickFix}
              aria-label="无损一键修复网络"
              className="vb-elastic vb-prism-block flex h-7 w-7 items-center justify-center rounded-full disabled:opacity-50"
              style={{ color: "var(--accent)" }}
            >
              <Wrench
                aria-hidden="true"
                className={`h-3.5 w-3.5 ${quickFixing ? "prism-busy-pulse" : ""}`}
              />
            </button>
          </div>
        </div>

        <div className="grid grid-cols-2 gap-1.5 @5xl:gap-2">
          {probeCells.map((cell) => (
            <button
              key={cell.title}
              type="button"
              onClick={onOpenRescuePopover}
              className="vb-elastic vb-prism-block flex items-center justify-between gap-1 rounded-[12px] p-1.5 pr-2 text-left @5xl:gap-1.5 @5xl:rounded-[14px] @5xl:p-2 @5xl:pr-2.5"
            >
              <span className="flex min-w-0 items-center gap-1 @5xl:gap-1.5">
                <span
                  className="vb-prism-well flex h-5.5 w-5.5 shrink-0 items-center justify-center font-mono text-[10px] font-bold @5xl:h-6 @5xl:w-6 @5xl:text-[10.5px]"
                  style={{ color: "var(--accent-text)" }}
                >
                  {cell.badge}
                </span>
                <span
                  className="truncate text-[11.5px] font-medium @5xl:text-xs"
                  style={{ color: "var(--text-primary)" }}
                >
                  {cell.title}
                </span>
              </span>
              <span
                className="shrink-0 font-mono text-[11px] font-semibold tabular-nums @5xl:text-[11.5px]"
                style={{ color: cell.ok ? "var(--ok-text)" : "var(--warn-text)" }}
              >
                {cell.val}
              </span>
            </button>
          ))}
        </div>
      </div>

      {/* Card 3: Intranet, Tailscale & Hermes Standby Coexistence */}
      <div className="vb-prism-card flex min-h-[152px] flex-col justify-between gap-2 p-4 @5xl:min-h-[168px] @5xl:p-5">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Laptop aria-hidden="true" className="h-4 w-4" style={{ color: "var(--accent)" }} />
            <span className="text-xs font-semibold" style={{ color: "var(--text-secondary)" }}>
              内网与共存
            </span>
          </div>
          <span
            className="rounded-full px-2 py-0.5 text-[11px] font-medium"
            style={{ backgroundColor: "var(--ok-bg)", color: "var(--ok-text)" }}
          >
            静默保护
          </span>
        </div>

        <div className="flex flex-col gap-1.5">
          <button
            type="button"
            onClick={onOpenTuneDrawer}
            className="vb-elastic vb-prism-block flex items-center justify-between gap-2 rounded-[10px] px-3 py-1 text-left"
          >
            <span className="text-xs" style={{ color: "var(--text-secondary)" }}>
              公司内网
            </span>
            <span
              className="truncate font-mono text-xs font-semibold tabular-nums"
              style={{ color: "var(--text-primary)" }}
            >
              {snapshot.guard.intranetSuffixes.length > 0
                ? `${snapshot.guard.intranetSuffixes.length} 项 → ${snapshot.guard.intranetDns[0] ?? "系统 DNS"}`
                : "点此添加后缀"}
            </span>
          </button>

          <div className="vb-prism-block flex items-center justify-between gap-2 rounded-[10px] px-3 py-1">
            <span className="text-xs" style={{ color: "var(--text-secondary)" }}>
              Tailscale 组网
            </span>
            <span
              className="truncate text-xs font-medium tabular-nums"
              style={{
                color: snapshot.guard.tailscaleRunning ? "var(--ok-text)" : "var(--text-muted)",
              }}
            >
              {snapshot.guard.tailscaleRunning
                ? `${snapshot.guard.tailscaleIp ?? "100.64/10"}${snapshot.guard.tailscaleIface ? `#${snapshot.guard.tailscaleIface}` : ""} 直连`
                : "未运行"}
            </span>
          </div>

          <div className="vb-prism-block flex items-center justify-between gap-2 rounded-[10px] px-3 py-1">
            <span className="text-xs" style={{ color: "var(--text-secondary)" }}>
              本地待命口
            </span>
            <span
              className="text-xs font-medium tabular-nums"
              style={{
                color: snapshot.guard.standbyPortListening ? "var(--ok-text)" : "var(--text-muted)",
              }}
            >
              :{snapshot.mixedPort} {snapshot.guard.standbyPortListening ? "常驻免断流" : "未监听"}
            </span>
          </div>
        </div>
      </div>

      {/* Card 4: Core Memory & One-Level Undo / Routing Tune Drawer */}
      <div className="vb-prism-card flex min-h-[152px] flex-col justify-between gap-2.5 p-4 @5xl:min-h-[168px] @5xl:p-5">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Cpu aria-hidden="true" className="h-4 w-4" style={{ color: "var(--accent)" }} />
            <span className="text-xs font-semibold" style={{ color: "var(--text-secondary)" }}>
              内核与微调
            </span>
          </div>
          <span
            className="font-mono text-xs font-semibold tabular-nums"
            style={{ color: "var(--text-primary)" }}
          >
            {coreMemoryMb != null ? `${coreMemoryMb.toFixed(1)} MB` : snapshot.binary.version}
          </span>
        </div>

        <div className="flex flex-col gap-1.5">
          <div className="vb-prism-well flex h-2.5 w-full gap-0.5 overflow-hidden rounded-full p-0.5">
            <div
              className="h-full rounded-full transition-all duration-500"
              style={{
                width: snapshot.coreRunning ? "46%" : "22%",
                backgroundColor: "var(--accent)",
              }}
            />
            <div
              className="h-full rounded-full transition-all duration-500"
              style={{
                width: snapshot.groups.length > 0 ? "44%" : "18%",
                backgroundColor: "var(--series-muted)",
                opacity: 0.85,
              }}
            />
          </div>
          <div
            className="flex items-center justify-between text-[11.5px] tabular-nums"
            style={{ color: "var(--text-muted)" }}
          >
            <span>置顶规则 {enabledRuleCount}/{ruleCount} 条</span>
            <span>策略组 {snapshot.groups.length} 个</span>
          </div>
        </div>

        {snapshot.guard.canUndoRuleChange ? (
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={busy}
              onClick={onUndoLastChange}
              className="vb-elastic vb-prism-block flex h-8 flex-1 items-center justify-center gap-1.5 rounded-full px-3 text-xs font-semibold disabled:opacity-50"
              style={{ color: "var(--accent-text)" }}
            >
              <RotateCcw aria-hidden="true" className="h-3.5 w-3.5" />
              撤销上次修改
            </button>
            <button
              type="button"
              onClick={onOpenTuneDrawer}
              aria-label="打开分流微调抽屉"
              className="vb-elastic vb-prism-block flex h-8 w-8 shrink-0 items-center justify-center rounded-full"
              style={{ color: "var(--text-secondary)" }}
            >
              <SlidersHorizontal aria-hidden="true" className="h-3.5 w-3.5" />
            </button>
          </div>
        ) : (
          <button
            type="button"
            onClick={onOpenTuneDrawer}
            className="vb-elastic vb-prism-block flex h-8 w-full items-center justify-center gap-1.5 rounded-full px-3 text-xs font-semibold"
            style={{ color: "var(--accent-text)" }}
          >
            <SlidersHorizontal aria-hidden="true" className="h-3.5 w-3.5" />
            分流微调 · 内网与置顶规则
          </button>
        )}
      </div>
    </section>
  );
}
