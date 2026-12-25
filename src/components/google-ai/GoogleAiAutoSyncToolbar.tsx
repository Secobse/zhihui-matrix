import { useState } from "react";
import {
  CheckCircle2,
  Clock,
  Info,
  Plus,
  RefreshCw,
  Sparkles,
  Terminal,
  Zap,
} from "lucide-react";
import { formatRelativeTimestamp } from "../../googleAiHelpers";
import {
  MAX_GOOGLE_AI_ACCOUNTS,
  type GoogleAiOverviewResponse,
  type GoogleAiSyncSettings,
} from "../../types";
import { ChronoSelect, type ChronoSelectOption } from "../ui/Select";

export interface GoogleAiAutoSyncToolbarProps {
  readonly isDesktop: boolean;
  readonly overview: GoogleAiOverviewResponse;
  readonly nowMs: number;
  readonly autoSyncing: boolean;
  readonly manualRefreshing: boolean;
  readonly savingSettings: boolean;
  readonly importingDefaultAgy?: boolean;
  readonly onSaveSyncSettings: (next: GoogleAiSyncSettings) => void;
  readonly onOpenAddAccount: () => void;
  readonly onManualRefreshAll: () => void;
  readonly onImportDefaultAgy?: () => void;
}

const INTERVAL_OPTIONS: readonly ChronoSelectOption<string>[] = [
  { value: "15", label: "15 分钟" },
  { value: "30", label: "30 分钟" },
  { value: "60", label: "60 分钟" },
  { value: "120", label: "120 分钟" },
];

export function GoogleAiAutoSyncToolbar({
  isDesktop,
  overview,
  nowMs,
  autoSyncing,
  manualRefreshing,
  savingSettings,
  importingDefaultAgy = false,
  onSaveSyncSettings,
  onOpenAddAccount,
  onManualRefreshAll,
  onImportDefaultAgy,
}: GoogleAiAutoSyncToolbarProps) {
  const [showCliTip, setShowCliTip] = useState(false);

  const maxAccounts = overview.maxAccounts || MAX_GOOGLE_AI_ACCOUNTS;
  const atAccountLimit = overview.totalAccounts >= maxAccounts;
  const { syncSettings, agyCli } = overview;
  const hasDefaultAgyAccount = overview.accounts.some(
    (a) => a.agyProfileEnabled && a.agyProfileMode === "default"
  );
  const canQuickImportDefault =
    Boolean(onImportDefaultAgy) &&
    agyCli.installed &&
    agyCli.defaultLoggedIn &&
    !hasDefaultAgyAccount &&
    !atAccountLimit;

  const recommendedAccount =
    overview.accounts.find((a) => a.id === overview.recommendedAccountId) ??
    null;

  const smartStatusText = autoSyncing
    ? "智能核对中…"
    : overview.refreshSummary
      ? overview.refreshSummary
      : overview.lastSyncMode !== null && overview.lastSyncedCount === 0
        ? "智能核对：当前额度无需更新"
        : syncSettings.lastAutoSyncAt
          ? `上次核对 ${formatRelativeTimestamp(syncSettings.lastAutoSyncAt, nowMs)}`
          : null;

  const togglePageOpen = () => {
    onSaveSyncSettings({
      ...syncSettings,
      syncOnPageOpen: !syncSettings.syncOnPageOpen,
    });
  };

  const toggleAutoSync = () => {
    onSaveSyncSettings({
      ...syncSettings,
      autoSyncEnabled: !syncSettings.autoSyncEnabled,
    });
  };

  const handleIntervalChange = (val: string) => {
    const mins = Number(val);
    if (Number.isFinite(mins) && mins > 0) {
      onSaveSyncSettings({
        ...syncSettings,
        intervalMinutes: mins,
      });
    }
  };

  return (
    <div className="vb-card space-y-2.5 px-5 py-3.5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        {/* Left: agy CLI Detection Badge + Non-blocking Smart Sync Pill + Recommendation */}
        <div className="flex flex-wrap items-center gap-2 text-xs">
          {agyCli.installed ? (
            <span
              className="inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-[11px] font-semibold tabular-nums"
              style={{
                backgroundColor: "var(--ok-bg)",
                color: "var(--ok-text)",
              }}
            >
              <Terminal className="h-3.5 w-3.5" />
              agy {agyCli.version ?? "CLI"} 已就绪 ·{" "}
              {agyCli.defaultLoggedIn ? "默认宿主 + 隔离多号" : "隔离多账号模式"}
            </span>
          ) : (
            <button
              type="button"
              aria-expanded={showCliTip}
              onClick={() => setShowCliTip((prev) => !prev)}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-full px-3 py-1 text-[11px] font-medium transition-colors"
              style={{
                backgroundColor: "var(--prism-block)",
                color: "var(--text-secondary)",
              }}
            >
              <Terminal className="h-3.5 w-3.5" />
              <span>未检测到本地 agy · 手动/剪贴板模式</span>
              <Info
                className="h-3 w-3"
                style={{ color: "var(--accent)" }}
              />
            </button>
          )}

          {smartStatusText && (
            <span
              className="inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] font-medium tabular-nums"
              style={
                autoSyncing
                  ? {
                      backgroundColor: "var(--accent-soft)",
                      color: "var(--accent-text)",
                    }
                  : {
                      backgroundColor: "var(--prism-block)",
                      color: "var(--text-muted)",
                    }
              }
            >
              {autoSyncing ? (
                <RefreshCw className="h-3 w-3 prism-busy-pulse" />
              ) : (
                <CheckCircle2
                  className="h-3 w-3"
                  style={{ color: "var(--ok-text)" }}
                />
              )}
              <span>{smartStatusText}</span>
            </span>
          )}

          {recommendedAccount && (
            <span
              className="inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-[11px] font-medium"
              style={{
                backgroundColor: "var(--prism-block)",
                color: "var(--text-secondary)",
              }}
            >
              <Sparkles
                className="h-3.5 w-3.5"
                style={{ color: "var(--accent)" }}
              />
              建议优先使用{" "}
              <strong style={{ color: "var(--text-primary)" }}>
                {recommendedAccount.alias}
              </strong>
              {overview.recommendationReason
                ? `（${overview.recommendationReason}）`
                : ""}
            </span>
          )}
        </div>

        {/* Right: Smart Sync Controls + Account Cap CTA + Manual Refresh */}
        {isDesktop && (
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              role="switch"
              aria-checked={syncSettings.syncOnPageOpen}
              disabled={savingSettings}
              onClick={togglePageOpen}
              className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-xl px-2.5 text-xs font-medium transition-colors disabled:opacity-50"
              style={
                syncSettings.syncOnPageOpen
                  ? {
                      backgroundColor: "var(--accent-soft)",
                      color: "var(--accent-text)",
                    }
                  : {
                      backgroundColor: "var(--prism-block)",
                      color: "var(--text-muted)",
                    }
              }
            >
              <Zap className="h-3.5 w-3.5" />
              <span>打开即检</span>
              <span
                className="rounded-full px-1.5 py-0.5 text-[10px] font-semibold"
                style={{
                  backgroundColor: syncSettings.syncOnPageOpen
                    ? "var(--accent)"
                    : "var(--prism-inset)",
                  color: syncSettings.syncOnPageOpen
                    ? "var(--accent-on)"
                    : "var(--text-muted)",
                }}
              >
                {syncSettings.syncOnPageOpen ? "开" : "关"}
              </span>
            </button>

            <button
              type="button"
              role="switch"
              aria-checked={syncSettings.autoSyncEnabled}
              disabled={savingSettings}
              onClick={toggleAutoSync}
              className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-xl px-2.5 text-xs font-medium transition-colors disabled:opacity-50"
              style={
                syncSettings.autoSyncEnabled
                  ? {
                      backgroundColor: "var(--accent-soft)",
                      color: "var(--accent-text)",
                    }
                  : {
                      backgroundColor: "var(--prism-block)",
                      color: "var(--text-muted)",
                    }
              }
            >
              <Clock className="h-3.5 w-3.5" />
              <span>定时同步</span>
              <span
                className="rounded-full px-1.5 py-0.5 text-[10px] font-semibold"
                style={{
                  backgroundColor: syncSettings.autoSyncEnabled
                    ? "var(--accent)"
                    : "var(--prism-inset)",
                  color: syncSettings.autoSyncEnabled
                    ? "var(--accent-on)"
                    : "var(--text-muted)",
                }}
              >
                {syncSettings.autoSyncEnabled ? "开" : "关"}
              </span>
            </button>

            <ChronoSelect<string>
              ariaLabel="定时同步间隔"
              value={String(syncSettings.intervalMinutes || 30)}
              options={INTERVAL_OPTIONS}
              disabled={!syncSettings.autoSyncEnabled || savingSettings}
              mono={true}
              onChange={handleIntervalChange}
              className="w-[104px]"
            />

            {canQuickImportDefault && (
              <button
                type="button"
                onClick={onImportDefaultAgy}
                disabled={importingDefaultAgy}
                className="vb-btn-accent inline-flex h-8 items-center gap-1.5 px-3 text-xs font-semibold disabled:opacity-50"
              >
                {importingDefaultAgy ? (
                  <RefreshCw className="h-3.5 w-3.5 prism-busy-pulse" />
                ) : (
                  <Terminal className="h-3.5 w-3.5" />
                )}
                导入本机默认 agy
              </button>
            )}

            <button
              type="button"
              onClick={onOpenAddAccount}
              disabled={atAccountLimit}
              className="vb-btn-secondary inline-flex h-8 items-center gap-1.5 px-3 text-xs font-medium tabular-nums disabled:cursor-not-allowed disabled:opacity-50"
            >
              <Plus className="h-3.5 w-3.5" />
              {atAccountLimit
                ? `已达 ${maxAccounts} 个上限 (${overview.totalAccounts}/${maxAccounts})`
                : `新增账号 (${overview.totalAccounts}/${maxAccounts})`}
            </button>

            <button
              type="button"
              onClick={onManualRefreshAll}
              disabled={manualRefreshing || overview.totalAccounts === 0}
              className="vb-btn-primary inline-flex h-8 items-center gap-1.5 px-3.5 text-xs font-semibold disabled:opacity-50"
            >
              <RefreshCw
                className={`h-3.5 w-3.5 ${manualRefreshing ? "prism-busy-pulse" : ""}`}
              />
              手动刷新全部
            </button>
          </div>
        )}
      </div>

      {!agyCli.installed && showCliTip && (
        <div
          className="vb-fade-in flex flex-wrap items-center justify-between gap-2 rounded-2xl px-3.5 py-2.5 text-[11px] leading-relaxed"
          style={{
            backgroundColor: "var(--prism-block)",
            color: "var(--text-secondary)",
          }}
        >
          <span>
            安装官方 Antigravity CLI（
            <code
              className="rounded px-1 py-0.5 font-mono"
              style={{ backgroundColor: "var(--prism-inset)" }}
            >
              agy
            </code>
            ）后，可为最多 {maxAccounts} 个订阅号建立独立本地隔离目录（
            <code
              className="rounded px-1 py-0.5 font-mono"
              style={{ backgroundColor: "var(--prism-inset)" }}
            >
              ~/.zhihui-matrix/agy-profiles/&lt;id&gt;
            </code>
            ），免切号实时同步 Gemini 与 Claude/GPT 四池余量；未安装时亦可直接使用每张卡片上的「剪贴板速贴」一键校准。
          </span>
          <button
            type="button"
            onClick={() => setShowCliTip(false)}
            className="vb-btn-secondary inline-flex h-6 shrink-0 items-center px-2.5 text-[11px]"
          >
            收起
          </button>
        </div>
      )}
    </div>
  );
}
