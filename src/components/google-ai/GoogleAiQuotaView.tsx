import { useState, type ReactNode } from "react";
import { LayoutGrid, TableProperties } from "lucide-react";
import type { GoogleAiOverviewResponse } from "../../types";
import { useSlidingIndicator } from "../ui/useSlidingIndicator";
import { GoogleAiQuotaPanel } from "./GoogleAiQuotaPanel";

export type GoogleAiDisplayMode = "table" | "cards";

export interface GoogleAiQuotaViewProps {
  readonly isDesktop: boolean;
  readonly loading: boolean;
  readonly overview: GoogleAiOverviewResponse;
  readonly globalRightActions?: ReactNode;
  readonly onOverviewChange: (next: GoogleAiOverviewResponse) => void;
  readonly onToast: (message: string, type?: "success" | "error" | "info") => void;
}

function formatCompactTokens(tokens: number): string {
  if (!Number.isFinite(tokens) || tokens <= 0) return "0";
  if (tokens >= 1_000_000_000) return `${(tokens / 1_000_000_000).toFixed(2)}B`;
  if (tokens >= 1_000_000) return `${(tokens / 1_000_000).toFixed(2)}M`;
  if (tokens >= 1_000) return `${(tokens / 1_000).toFixed(1)}K`;
  return String(Math.round(tokens));
}

function formatUsdCost(usd: number): string {
  if (!Number.isFinite(usd) || usd <= 0) return "$0.00";
  if (usd >= 100) return `$${usd.toFixed(1)}`;
  return `$${usd.toFixed(2)}`;
}

export function GoogleAiQuotaView({
  isDesktop,
  loading,
  overview,
  globalRightActions,
  onOverviewChange,
  onToast,
}: GoogleAiQuotaViewProps) {
  const [displayMode, setDisplayMode] = useState<GoogleAiDisplayMode>("table");
  const {
    containerRef: pillsRef,
    hasIndicator,
    indicatorStyle,
  } = useSlidingIndicator<HTMLDivElement>(displayMode);

  return (
    <div className="@container space-y-4 pb-8">
      {/* Unified Prism Expressive v4.1 Top Capsule Header */}
      <div className="flex flex-wrap items-center justify-between gap-2.5">
        <div
          ref={pillsRef}
          role="tablist"
          aria-label="Google AI 订阅额度视图切换"
          data-has-indicator={hasIndicator ? "true" : undefined}
          className="vb-sliding-pills"
        >
          <span
            aria-hidden="true"
            className="vb-sliding-indicator"
            style={indicatorStyle}
          />
          <button
            type="button"
            role="tab"
            aria-selected={displayMode === "table"}
            data-active={displayMode === "table" ? "true" : undefined}
            onClick={() => setDisplayMode("table")}
            className="vb-sliding-pill-btn px-3.5 py-1.5 text-[13px] font-semibold"
          >
            <TableProperties className="h-3.5 w-3.5" />
            矩阵总览
            {overview.totalAccounts > 0 && (
              <span className="ml-0.5 rounded-full bg-black/10 px-1.5 py-0.2 text-[11px] font-mono tabular-nums">
                {overview.totalAccounts}
              </span>
            )}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={displayMode === "cards"}
            data-active={displayMode === "cards" ? "true" : undefined}
            onClick={() => setDisplayMode("cards")}
            className="vb-sliding-pill-btn px-3.5 py-1.5 text-[13px] font-semibold"
          >
            <LayoutGrid className="h-3.5 w-3.5" />
            卡片视图
          </button>
        </div>

        {globalRightActions && (
          <div className="flex flex-wrap items-center gap-2">
            {globalRightActions}
          </div>
        )}
      </div>

      {loading && overview.totalAccounts === 0 ? (
        <div
          aria-busy="true"
          aria-label="正在加载 Google AI 订阅额度档案"
          className="space-y-4"
        >
          <div className="grid grid-cols-1 gap-3 @compact:grid-cols-2 @bento:grid-cols-4">
            {[0, 1, 2, 3].map((i) => (
              <div
                key={i}
                className="prism-shimmer h-24 rounded-[26px]"
              />
            ))}
          </div>
          <div className="prism-shimmer h-16 rounded-[26px]" />
          <div className="prism-shimmer h-64 rounded-[26px]" />
        </div>
      ) : (
        <GoogleAiQuotaPanel
          isDesktop={isDesktop}
          overview={overview}
          viewMode={displayMode}
          onOverviewChange={onOverviewChange}
          formatTokens={formatCompactTokens}
          formatCost={formatUsdCost}
          onToast={onToast}
        />
      )}
    </div>
  );
}
