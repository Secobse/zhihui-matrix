import { useCallback, useEffect, useRef, useState } from "react";
import { CalendarClock, CheckCircle2, Clock, Layers, Plus, RefreshCw, Sparkles, Terminal, Wallet } from "lucide-react";
import {
  bindGoogleAiDefaultAgy, bootstrapDefaultGoogleAiAccounts, calibrateGoogleAiQuota, deleteGoogleAiAccount,
  openGoogleAiPortal, saveGoogleAiAccount, saveGoogleAiSyncSettings,
  setActiveGoogleAiAccount, syncGoogleAiQuotas,
} from "../../googleAiApi";
import {
  evaluateLiveQuotaBucket, formatCountdownSeconds,
  formatExactResetLocalTime, parseGoogleAiQuotaPaste,
} from "../../googleAiHelpers";
import {
  MAX_GOOGLE_AI_ACCOUNTS, type GoogleAiAccountInput, type GoogleAiAccountView,
  type GoogleAiOverviewResponse, type GoogleAiPortalTarget,
  type GoogleAiQuotaCalibrateInput, type GoogleAiSyncSettings,
} from "../../types";
import { ChronoMetricStrip } from "../ui/MetricStrip";
import { GoogleAiAccountCard } from "./GoogleAiAccountCard";
import { GoogleAiAccountEditorDialog } from "./GoogleAiAccountEditorDialog";
import { GoogleAiAgyAuthDialog } from "./GoogleAiAgyAuthDialog";
import { GoogleAiAutoSyncToolbar } from "./GoogleAiAutoSyncToolbar";
import { GoogleAiQuotaCalibrateDialog } from "./GoogleAiQuotaCalibrateDialog";
import { GoogleAiSubscriptionsTable } from "./GoogleAiSubscriptionsTable";
import { summarizeLiveGoogleAiAccounts } from "./googleAiTableHelpers";

export interface GoogleAiQuotaPanelProps {
  readonly isDesktop: boolean;
  readonly overview: GoogleAiOverviewResponse;
  readonly viewMode?: "table" | "cards";
  readonly onOverviewChange: (next: GoogleAiOverviewResponse) => void;
  readonly formatTokens: (n: number) => string;
  readonly formatCost: (usd: number) => string;
  readonly onToast: (message: string, type?: "success" | "error" | "info") => void;
}

export function GoogleAiQuotaPanel({
  isDesktop,
  overview,
  viewMode = "table",
  onOverviewChange,
  formatTokens,
  formatCost,
  onToast,
}: GoogleAiQuotaPanelProps) {
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [autoSyncing, setAutoSyncing] = useState(false);
  const [refreshingAll, setRefreshingAll] = useState(false);
  const [refreshingId, setRefreshingId] = useState<string | null>(null);
  const [savingSettings, setSavingSettings] = useState(false);
  const [bootstrapping, setBootstrapping] = useState(false);
  const [importingDefault, setImportingDefault] = useState(false);
  const [savingAccount, setSavingAccount] = useState(false);
  const [savingQuota, setSavingQuota] = useState(false);

  const [editorOpen, setEditorOpen] = useState(false);
  const [editingAccount, setEditingAccount] = useState<GoogleAiAccountView | null>(null);
  const [calibratingAccount, setCalibratingAccount] = useState<GoogleAiAccountView | null>(null);
  const [agyAuthAccountId, setAgyAuthAccountId] = useState<string | null>(null);

  const didAutoPageOpenRef = useRef(false);
  const autoSyncRunningRef = useRef(false);
  const lastAutoCheckMsRef = useRef(Date.now());

  useEffect(() => {
    const timer = window.setInterval(() => setNowMs(Date.now()), 15_000);
    return () => window.clearInterval(timer);
  }, []);

  const runSilentAutoSync = useCallback(
    async (mode: "page_open" | "scheduled") => {
      if (!isDesktop || autoSyncRunningRef.current) return;
      autoSyncRunningRef.current = true;
      lastAutoCheckMsRef.current = Date.now();
      setAutoSyncing(true);
      try {
        const next = await syncGoogleAiQuotas(mode, null);
        onOverviewChange(next);
        setNowMs(Date.now());
      } catch {
        // Silent on automatic background checks so skipped/idle states never spam toasts
      } finally {
        autoSyncRunningRef.current = false;
        setAutoSyncing(false);
      }
    },
    [isDesktop, onOverviewChange]
  );

  useEffect(() => {
    if (isDesktop && overview.totalAccounts > 0 && overview.syncSettings.syncOnPageOpen && !didAutoPageOpenRef.current) {
      didAutoPageOpenRef.current = true;
      void runSilentAutoSync("page_open");
    }
  }, [isDesktop, overview.totalAccounts, overview.syncSettings.syncOnPageOpen, runSilentAutoSync]);

  useEffect(() => {
    if (!isDesktop || !overview.syncSettings.autoSyncEnabled || overview.totalAccounts <= 0) return;
    const intervalMs = Math.max(15, overview.syncSettings.intervalMinutes || 30) * 60_000;
    const timer = window.setInterval(() => void runSilentAutoSync("scheduled"), intervalMs);

    const onVisibilityChange = () => {
      if (document.visibilityState !== "visible") return;
      const lastIso = overview.syncSettings.lastAutoSyncAt;
      const parsedMs = lastIso ? Date.parse(lastIso) : Number.NaN;
      const baselineMs = Number.isFinite(parsedMs) ? Math.max(parsedMs, lastAutoCheckMsRef.current) : lastAutoCheckMsRef.current;
      if (Date.now() - baselineMs >= intervalMs) void runSilentAutoSync("scheduled");
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [
    isDesktop,
    overview.totalAccounts,
    overview.syncSettings.autoSyncEnabled,
    overview.syncSettings.intervalMinutes,
    overview.syncSettings.lastAutoSyncAt,
    runSilentAutoSync,
  ]);

  const handleManualRefresh = useCallback(
    async (accountId?: string) => {
      if (!isDesktop) return;
      if (accountId) setRefreshingId(accountId);
      else setRefreshingAll(true);
      try {
        const next = await syncGoogleAiQuotas("manual", accountId ?? null);
        onOverviewChange(next);
        setNowMs(Date.now());
        onToast(next.refreshSummary ?? "已完成手动额度刷新与重置状态核对", "success");
      } catch (e) {
        onToast(String(e), "error");
      } finally {
        setRefreshingAll(false);
        setRefreshingId(null);
      }
    },
    [isDesktop, onOverviewChange, onToast]
  );

  const handleSaveSyncSettings = async (nextSettings: GoogleAiSyncSettings) => {
    if (!isDesktop) return;
    setSavingSettings(true);
    try {
      onOverviewChange(await saveGoogleAiSyncSettings(nextSettings));
    } catch (e) {
      onToast(String(e), "error");
    } finally {
      setSavingSettings(false);
    }
  };

  const handleImportDefaultAgy = async () => {
    setImportingDefault(true);
    try {
      const next = await bindGoogleAiDefaultAgy(null);
      onOverviewChange(next);
      setNowMs(Date.now());
      onToast("已导入并直连本机默认 agy 登录账号", "success");
    } catch (e) {
      onToast(String(e), "error");
    } finally {
      setImportingDefault(false);
    }
  };

  const handleBootstrapFour = async () => {
    setBootstrapping(true);
    try {
      onOverviewChange(await bootstrapDefaultGoogleAiAccounts(4));
      onToast("已创建 4 个常用订阅模板，可按需绑定 agy 或增删至最多 10 个账号", "success");
    } catch (e) {
      onToast(String(e), "error");
    } finally {
      setBootstrapping(false);
    }
  };

  const handleSaveAccount = async (input: GoogleAiAccountInput) => {
    setSavingAccount(true);
    try {
      onOverviewChange(await saveGoogleAiAccount(input));
      setEditorOpen(false);
      setEditingAccount(null);
      onToast("已保存 Google AI 订阅账号档案", "success");
    } catch (e) {
      onToast(String(e), "error");
    } finally {
      setSavingAccount(false);
    }
  };

  const handleSaveCalibrate = async (input: GoogleAiQuotaCalibrateInput) => {
    setSavingQuota(true);
    try {
      onOverviewChange(await calibrateGoogleAiQuota(input));
      setCalibratingAccount(null);
      setNowMs(Date.now());
      onToast("已更新账号额度与重置时间快照", "success");
    } catch (e) {
      onToast(String(e), "error");
    } finally {
      setSavingQuota(false);
    }
  };

  const handleQuickClipboardCalibrate = async (account: GoogleAiAccountView) => {
    let rawText = "";
    try {
      rawText = await navigator.clipboard.readText();
    } catch {
      setCalibratingAccount(account);
      onToast("无法直接读取系统剪贴板，已打开手动粘贴校准面板", "info");
      return;
    }

    const currentMs = Date.now();
    const parsed = rawText.trim() ? parseGoogleAiQuotaPaste(rawText, currentMs) : { primary: null, secondary: null };
    if (!parsed.primary && !parsed.secondary) {
      setCalibratingAccount(account);
      onToast("剪贴板未识别到官方额度文本，已打开校准面板供粘贴", "info");
      return;
    }

    const lp = evaluateLiveQuotaBucket(account.primaryQuota, currentMs);
    const ls = evaluateLiveQuotaBucket(account.secondaryQuota, currentMs);
    try {
      const next = await calibrateGoogleAiQuota({
        accountId: account.id,
        primaryRemainingPct: parsed.primary?.remainingPct ?? lp.effectiveRemainingPct,
        primaryResetsAt: parsed.primary?.resetsAtIso ?? (lp.resetPassed ? null : account.primaryQuota.resetsAt),
        secondaryRemainingPct: parsed.secondary?.remainingPct ?? ls.effectiveRemainingPct,
        secondaryResetsAt: parsed.secondary?.resetsAtIso ?? (ls.resetPassed ? null : account.secondaryQuota.resetsAt),
        creditsRemaining: account.creditsRemaining,
        markActiveLocal: account.isActiveLocal,
      });
      onOverviewChange(next);
      setNowMs(Date.now());
      onToast(`已从剪贴板一键校准「${account.alias}」最新额度`, "success");
    } catch (e) {
      onToast(String(e), "error");
    }
  };

  const handleSetActive = async (accountId: string) => {
    try {
      onOverviewChange(await setActiveGoogleAiAccount(accountId));
      onToast("已切换本机活跃归属账号", "success");
    } catch (e) {
      onToast(String(e), "error");
    }
  };

  const handleDelete = async (accountId: string) => {
    const wasDefault = overview.accounts.find((a) => a.id === accountId)?.agyProfileMode === "default";
    try {
      onOverviewChange(await deleteGoogleAiAccount(accountId));
      onToast(
        wasDefault
          ? "已移除本机默认 agy 订阅档案（未影响本机全局登录态，可随时一键重新导入）"
          : "已删除该 Google AI 订阅账号并清理本地隔离档案",
        "info"
      );
    } catch (e) {
      onToast(String(e), "error");
    }
  };

  const handleOpenPortal = async (target: GoogleAiPortalTarget, chromeProfileDir: string) => {
    try {
      await openGoogleAiPortal(target, chromeProfileDir);
    } catch (e) {
      onToast(String(e), "error");
    }
  };

  const { liveReadyCount, liveCoolingCount, liveNearestReset } =
    summarizeLiveGoogleAiAccounts(overview.accounts, nowMs);

  const activeAccount = overview.accounts.find((a) => a.isActiveLocal) ?? null;
  const maxAccounts = overview.maxAccounts || MAX_GOOGLE_AI_ACCOUNTS;
  const agyAuthAccount =
    agyAuthAccountId !== null ? overview.accounts.find((a) => a.id === agyAuthAccountId) ?? null : null;

  return (
    <div className="space-y-4">
      <ChronoMetricStrip
        columns={4}
        items={[
          {
            id: "gai-pool",
            label: "可用订阅池",
            value: overview.totalAccounts > 0 ? `${liveReadyCount} / ${overview.totalAccounts} 可用` : "待建档",
            subtext: activeAccount
              ? `当前活跃：${activeAccount.alias}${liveCoolingCount > 0 ? ` · ${liveCoolingCount} 个冷却中` : ""}`
              : overview.detectedLocalEmailHint
                ? `检测到本机登录 ${overview.detectedLocalEmailHint}`
                : "支持灵活纳管最多 10 个订阅号 · 本地 agy 实时同步",
            valueColor: liveReadyCount > 0 ? "var(--ok-text)" : "var(--text-primary)",
            icon: <CheckCircle2 className="h-3.5 w-3.5" />,
          },
          {
            id: "gai-reset",
            label: "最近额度重置",
            value: liveNearestReset ? `${formatCountdownSeconds(liveNearestReset.secs)} 后` : "无冷却锁",
            subtext: liveNearestReset
              ? `${liveNearestReset.alias} · ${formatExactResetLocalTime(liveNearestReset.iso, new Date(nowMs))}`
              : "跨过重置时刻自动恢复 100%",
            icon: <Clock className="h-3.5 w-3.5" />,
          },
          {
            id: "gai-renewal",
            label: "最近订阅续费/到期",
            value:
              overview.nearestRenewalDays !== null
                ? overview.nearestRenewalDays === 0
                  ? "今日续费"
                  : `${overview.nearestRenewalDays} 天后`
                : "--",
            subtext:
              overview.nearestRenewalDate && overview.nearestRenewalAccountAlias
                ? `${overview.nearestRenewalAccountAlias} · ${overview.nearestRenewalDate}`
                : "明确追踪开通日与续费周期",
            valueColor:
              overview.nearestRenewalDays !== null && overview.nearestRenewalDays <= 3 ? "var(--warn-text)" : undefined,
            icon: <CalendarClock className="h-3.5 w-3.5" />,
          },
          {
            id: "gai-cost",
            label: "月度订阅与算力产出",
            value: `${formatCost(overview.monthlyTotalCostUsd)} / 月`,
            subtext:
              overview.totalCycleEquivalentUsd > 0.01
                ? `本周期本机实测产出 ≈ ${formatCost(overview.totalCycleEquivalentUsd)}`
                : "本机活跃期内算力自动归集",
            icon: <Wallet className="h-3.5 w-3.5" />,
          },
        ]}
      />

      <GoogleAiAutoSyncToolbar
        isDesktop={isDesktop}
        overview={overview}
        nowMs={nowMs}
        autoSyncing={autoSyncing}
        manualRefreshing={refreshingAll}
        savingSettings={savingSettings}
        importingDefaultAgy={importingDefault}
        onSaveSyncSettings={handleSaveSyncSettings}
        onOpenAddAccount={() => {
          if (overview.totalAccounts >= maxAccounts) return;
          setEditingAccount(null);
          setEditorOpen(true);
        }}
        onManualRefreshAll={() => handleManualRefresh()}
        onImportDefaultAgy={handleImportDefaultAgy}
      />

      {overview.accounts.length > 0 ? (
        viewMode === "cards" ? (
          <div className="grid grid-cols-1 gap-4 @split:grid-cols-2">
            {overview.accounts.map((acc) => (
              <GoogleAiAccountCard
                key={acc.id}
                isDesktop={isDesktop}
                account={acc}
                isRecommended={overview.recommendedAccountId === acc.id}
                refreshing={refreshingAll || refreshingId === acc.id}
                nowMs={nowMs}
                formatTokens={formatTokens}
                formatCost={formatCost}
                onRefreshSingle={(id) => handleManualRefresh(id)}
                onSetActive={handleSetActive}
                onOpenAgyAuth={(a) => setAgyAuthAccountId(a.id)}
                onQuickClipboardCalibrate={handleQuickClipboardCalibrate}
                onOpenCalibrate={(a) => setCalibratingAccount(a)}
                onOpenEdit={(a) => { setEditingAccount(a); setEditorOpen(true); }}
                onDelete={handleDelete}
                onOpenPortal={handleOpenPortal}
              />
            ))}
          </div>
        ) : (
        <GoogleAiSubscriptionsTable
          isDesktop={isDesktop}
          accounts={overview.accounts}
          recommendedAccountId={overview.recommendedAccountId}
          refreshingAll={refreshingAll}
          refreshingId={refreshingId}
          nowMs={nowMs}
          formatTokens={formatTokens}
          formatCost={formatCost}
          onRefreshSingle={(id) => handleManualRefresh(id)}
          onSetActive={handleSetActive}
          onOpenAgyAuth={(a) => setAgyAuthAccountId(a.id)}
          onQuickClipboardCalibrate={handleQuickClipboardCalibrate}
          onOpenCalibrate={(a) => setCalibratingAccount(a)}
          onOpenEdit={(a) => {
            setEditingAccount(a);
            setEditorOpen(true);
          }}
          onDelete={handleDelete}
          onOpenPortal={handleOpenPortal}
        />
        )
      ) : (
        <div className="vb-card flex flex-col items-center justify-center gap-3 px-6 py-12 text-center">
          <span
            className="flex h-11 w-11 items-center justify-center rounded-2xl"
            style={{ backgroundColor: "var(--accent-soft)", color: "var(--accent-text)" }}
          >
            <Sparkles className="h-5 w-5" />
          </span>
          <div className="max-w-md space-y-1">
            <h3 className="text-sm font-semibold" style={{ color: "var(--text-primary)" }}>
              尚未建立 Google AI 付费订阅档案
            </h3>
            <p className="text-xs leading-relaxed" style={{ color: "var(--text-muted)" }}>
              支持灵活纳管最多 10 个订阅号 · 本地 agy 实时同步。同屏管理你的 Google AI Pro / Ultra
              订阅开通与续费到期日、Gemini 与 Claude/GPT 四池剩余额度及精确重置倒计时，免切号实时掌握全局余量。
            </p>
          </div>
          {isDesktop && (
            <div className="mt-1 flex flex-wrap items-center justify-center gap-2.5">
              {overview.agyCli.installed && overview.agyCli.defaultLoggedIn && (
                <button
                  type="button"
                  onClick={handleImportDefaultAgy}
                  disabled={importingDefault}
                  className="vb-btn-accent inline-flex h-9 items-center gap-1.5 px-4 text-xs font-semibold disabled:opacity-50"
                >
                  {importingDefault ? <RefreshCw className="h-3.5 w-3.5 prism-busy-pulse" /> : <Terminal className="h-3.5 w-3.5" />}
                  一键导入本机默认 agy 账号
                </button>
              )}
              <button
                type="button"
                onClick={() => {
                  setEditingAccount(null);
                  setEditorOpen(true);
                }}
                className="vb-btn-primary inline-flex h-9 items-center gap-1.5 px-4 text-xs font-semibold"
              >
                <Plus className="h-3.5 w-3.5" />新增 Google AI 订阅账号
              </button>
              <button
                type="button"
                onClick={handleBootstrapFour}
                disabled={bootstrapping}
                className="vb-btn-secondary inline-flex h-9 items-center gap-1.5 px-4 text-xs font-medium disabled:opacity-50"
              >
                <Layers className="h-3.5 w-3.5" />
                {bootstrapping ? "创建中..." : "快速创建 4 个常用模板"}
              </button>
            </div>
          )}
        </div>
      )}

      <GoogleAiAccountEditorDialog
        open={editorOpen}
        editingAccount={editingAccount}
        existingCount={overview.totalAccounts}
        saving={savingAccount}
        onClose={() => {
          setEditorOpen(false);
          setEditingAccount(null);
        }}
        onSave={handleSaveAccount}
      />

      <GoogleAiQuotaCalibrateDialog
        open={calibratingAccount !== null}
        account={calibratingAccount}
        saving={savingQuota}
        onClose={() => setCalibratingAccount(null)}
        onSave={handleSaveCalibrate}
      />

      <GoogleAiAgyAuthDialog
        open={agyAuthAccount !== null}
        account={agyAuthAccount}
        agyCli={overview.agyCli}
        onClose={() => setAgyAuthAccountId(null)}
        onOverviewChange={onOverviewChange}
        onToast={onToast}
      />
    </div>
  );
}
