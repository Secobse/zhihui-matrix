import {
  Network,
  PanelLeftClose,
  PanelLeftOpen,
  Sparkles,
} from "lucide-react";
import { accessModeShortLabel } from "../proxyHelpers";
import type {
  GoogleAiOverviewResponse,
  ProxyEngineSnapshot,
  ProxyOutboundMode,
} from "../types";

function formatOutboundLabel(mode: ProxyOutboundMode): string {
  return mode === "global" ? "全局" : mode === "direct" ? "直连" : "规则";
}

export type ActiveWorkspace = "proxy" | "google-ai";

export interface AppSidebarProps {
  readonly activeWorkspace: ActiveWorkspace;
  readonly collapsed: boolean;
  readonly proxySnapshot: ProxyEngineSnapshot;
  readonly googleAiOverview: GoogleAiOverviewResponse;
  readonly onSelectWorkspace: (ws: ActiveWorkspace) => void;
  readonly onToggleCollapse: () => void;
}

export function AppSidebar({
  activeWorkspace,
  collapsed,
  proxySnapshot,
  googleAiOverview,
  onSelectWorkspace,
  onToggleCollapse,
}: AppSidebarProps) {
  const proxyConflict =
    proxySnapshot.phase === "conflict" ||
    proxySnapshot.phase === "dirty";
  const expiredQuotas = googleAiOverview.accounts.filter(
    (a) => a.agyAuthStatus === "expired"
  ).length;

  const isRunning = proxySnapshot.coreRunning;
  const isExternalVerge = proxySnapshot.phase === "verge_active";
  const engineDotColor = proxyConflict
    ? "var(--err-icon)"
    : isRunning
      ? "var(--ok-icon)"
      : isExternalVerge
        ? "var(--warn-icon)"
        : "var(--text-faint)";

  const statusHeadline = isRunning
    ? `Concord · ${accessModeShortLabel(proxySnapshot.accessMode)}`
    : isExternalVerge
      ? "外部代理接管中"
      : "系统默认直连";

  const modeTag = formatOutboundLabel(proxySnapshot.outboundMode);

  return (
    <aside
      aria-label="智绘矩阵主导航栏"
      className={`prism-rail flex h-full shrink-0 select-none flex-col justify-between ${
        collapsed ? "w-[68px] px-2.5 pb-3 pt-9" : "w-[224px] px-3.5 pb-3.5 pt-9"
      }`}
    >
      {/* Top Drag Strip + Brand Emblem + Dual-Core Navigation */}
      <div className="space-y-5">
        <div
          data-tauri-drag-region
          className={`flex items-center ${
            collapsed ? "flex-col gap-2" : "justify-between gap-2 px-1"
          }`}
        >
          <div className="flex min-w-0 items-center gap-2.5">
            <div
              aria-hidden="true"
              className="prism-brand-emblem flex h-9 w-9 shrink-0 items-center justify-center rounded-[12px]"
            >
              <svg
                viewBox="0 0 24 24"
                className="h-5 w-5"
                fill="none"
                aria-hidden="true"
              >
                <rect
                  x="3.5"
                  y="3.5"
                  width="7"
                  height="7"
                  rx="2.4"
                  fill="currentColor"
                />
                <rect
                  x="13.5"
                  y="3.5"
                  width="7"
                  height="7"
                  rx="2.4"
                  fill="currentColor"
                  fillOpacity="0.48"
                />
                <rect
                  x="3.5"
                  y="13.5"
                  width="7"
                  height="7"
                  rx="2.4"
                  fill="currentColor"
                  fillOpacity="0.48"
                />
                <rect
                  x="13.5"
                  y="13.5"
                  width="7"
                  height="7"
                  rx="2.4"
                  fill="currentColor"
                />
              </svg>
            </div>
            {!collapsed && (
              <div className="min-w-0">
                <div className="flex items-center gap-1.5">
                  <span
                    className="truncate text-[14px] font-bold tracking-tight"
                    style={{ color: "var(--text-primary)" }}
                  >
                    智绘矩阵
                  </span>
                  <span className="prism-version-pill rounded-full px-1.5 py-0.5 font-mono text-[10px] font-semibold">
                    v0.1.0
                  </span>
                </div>
                <p
                  className="truncate text-[11px]"
                  style={{ color: "var(--text-muted)" }}
                >
                  网络分流与 AI 额度工作台
                </p>
              </div>
            )}
          </div>

          <button
            type="button"
            onClick={onToggleCollapse}
            aria-label={collapsed ? "展开侧边导航轨" : "收起侧边导航轨"}
            title={collapsed ? "展开导航栏" : "收起导航栏"}
            className={`${
              collapsed ? "prism-expand-btn h-8 w-8" : "prism-collapse-btn h-7 w-7"
            } inline-flex shrink-0 items-center justify-center rounded-[10px]`}
          >
            {collapsed ? (
              <PanelLeftOpen className="h-4 w-4" />
            ) : (
              <PanelLeftClose className="h-4 w-4" />
            )}
          </button>
        </div>

        {/* Pure Dual-Core Workspace Navigation */}
        <nav aria-label="核心工作区" className="space-y-1.5">
          {!collapsed && (
            <div
              className="px-2.5 pb-0.5 text-[11px] font-semibold"
              style={{ color: "var(--text-muted)" }}
            >
              核心工作区
            </div>
          )}

          <button
            type="button"
            onClick={() => onSelectWorkspace("proxy")}
            data-active={activeWorkspace === "proxy" ? "true" : undefined}
            title={collapsed ? "代理与网络 (⌘1)" : undefined}
            className={`prism-nav-pill relative flex w-full items-center ${
              collapsed
                ? "h-10 justify-center rounded-[16px]"
                : "justify-between rounded-[20px] px-3 py-2.5"
            }`}
          >
            <span className="flex min-w-0 items-center gap-2.5">
              <Network className="prism-nav-icon h-4 w-4 shrink-0" />
              {!collapsed && (
                <span className="truncate text-[13px] font-semibold">
                  代理与网络
                </span>
              )}
            </span>
            {!collapsed && (
              <span className="flex items-center gap-1.5">
                {proxyConflict && (
                  <span
                    className="h-2 w-2 rounded-full"
                    style={{ backgroundColor: "var(--err-icon)" }}
                  />
                )}
                <kbd className="prism-nav-kbd rounded-[8px] px-1.5 py-0.5 font-mono text-[10px] font-semibold">
                  ⌘1
                </kbd>
              </span>
            )}
            {collapsed && proxyConflict && (
              <span
                className="prism-alert-dot absolute right-2 top-2 h-2 w-2 rounded-full"
                style={{ backgroundColor: "var(--err-icon)" }}
              />
            )}
          </button>

          <button
            type="button"
            onClick={() => onSelectWorkspace("google-ai")}
            data-active={activeWorkspace === "google-ai" ? "true" : undefined}
            title={collapsed ? "Google AI 订阅额度 (⌘2)" : undefined}
            className={`prism-nav-pill relative flex w-full items-center ${
              collapsed
                ? "h-10 justify-center rounded-[16px]"
                : "justify-between rounded-[20px] px-3 py-2.5"
            }`}
          >
            <span className="flex min-w-0 items-center gap-2.5">
              <Sparkles className="prism-nav-icon h-4 w-4 shrink-0" />
              {!collapsed && (
                <span className="truncate text-[13px] font-semibold">
                  Google AI 额度
                </span>
              )}
            </span>
            {!collapsed && (
              <span className="flex items-center gap-1.5">
                {expiredQuotas > 0 && (
                  <span
                    className="rounded-full px-1.5 py-0.2 font-mono text-[10px] font-bold"
                    style={{
                      backgroundColor: "var(--warn-bg)",
                      color: "var(--warn-text)",
                    }}
                  >
                    {expiredQuotas}
                  </span>
                )}
                <kbd className="prism-nav-kbd rounded-[8px] px-1.5 py-0.5 font-mono text-[10px] font-semibold">
                  ⌘2
                </kbd>
              </span>
            )}
            {collapsed && expiredQuotas > 0 && (
              <span
                className="prism-alert-dot absolute right-2 top-2 h-2 w-2 rounded-full"
                style={{ backgroundColor: "var(--warn-icon)" }}
              />
            )}
          </button>
        </nav>
      </div>

      {/* Bottom Live Engine Telemetry Capsule (Surface 1 floating pill) */}
      <button
        type="button"
        onClick={() => onSelectWorkspace("proxy")}
        title={`${statusHeadline} · ${modeTag}`}
        className={`prism-telemetry-card flex w-full items-center ${
          collapsed
            ? "h-10 justify-center rounded-full"
            : "justify-between gap-2 rounded-full px-3.5 py-2"
        }`}
      >
        <span className="flex min-w-0 items-center gap-2">
          <span
            className={`h-2 w-2 shrink-0 rounded-full ${isRunning ? "vb-live-dot" : ""}`}
            style={{ backgroundColor: engineDotColor }}
          />
          {!collapsed && (
            <span
              className="truncate text-[12px] font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              {statusHeadline}
            </span>
          )}
        </span>
        {!collapsed && (
          <span
            className="shrink-0 rounded-full px-2 py-0.5 text-[10px] font-semibold"
            style={{
              backgroundColor: "var(--prism-surface-inset)",
              color: "var(--text-secondary)",
            }}
          >
            {modeTag}
          </span>
        )}
      </button>
    </aside>
  );
}
