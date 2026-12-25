import { useEffect, useId, useMemo, useState } from "react";
import { Calendar, Sparkles, Wand2, X } from "lucide-react";
import { formatLocalIsoDate } from "../../dateUtils";
import {
  computeNextRenewalLocalIso,
  defaultCreditsForTier,
  defaultPriceForTier,
} from "../../googleAiHelpers";
import type {
  GoogleAiAccountInput,
  GoogleAiAccountView,
  GoogleAiBillingCycle,
  GoogleAiPlanTier,
} from "../../types";
import { DatePicker } from "../DatePicker";
import { DiscardChangesBar } from "../ui/DiscardChangesBar";
import { ChronoSelect, type ChronoSelectOption } from "../ui/Select";
import { useGuardedDialog } from "../ui/useGuardedDialog";

export interface GoogleAiAccountEditorDialogProps {
  readonly open: boolean;
  readonly editingAccount: GoogleAiAccountView | null;
  readonly existingCount: number;
  readonly saving: boolean;
  readonly onClose: () => void;
  readonly onSave: (input: GoogleAiAccountInput) => Promise<void>;
}

const PLAN_OPTIONS: readonly ChronoSelectOption<GoogleAiPlanTier>[] = [
  { value: "pro", label: "Google AI Pro ($19.99/月)" },
  { value: "ultra", label: "Google AI Ultra ($249.99/月)" },
  { value: "plus", label: "Google AI Plus ($9.99/月)" },
  { value: "custom", label: "自定义 Google AI 订阅" },
];

const CYCLE_OPTIONS: readonly ChronoSelectOption<GoogleAiBillingCycle>[] = [
  { value: "monthly", label: "按月订阅 (Monthly)" },
  { value: "yearly", label: "按年订阅 (Yearly)" },
  { value: "trial", label: "优惠 / 体验期" },
  { value: "custom", label: "自定义到期日" },
];

const CHROME_PROFILE_OPTIONS: readonly ChronoSelectOption<string>[] = [
  { value: "", label: "默认浏览器窗口（不指定 Profile）" },
  { value: "Default", label: "Chrome · Default (主配置)" },
  ...Array.from({ length: 10 }, (_, idx) => ({
    value: `Profile ${idx + 1}`,
    label: `Chrome · Profile ${idx + 1}`,
  })),
];

function buildInitialDraft(
  editing: GoogleAiAccountView | null,
  existingCount: number
): GoogleAiAccountInput {
  if (editing) {
    return {
      id: editing.id,
      alias: editing.alias,
      emailHint: editing.emailHint,
      planTier: editing.planTier,
      billingCycle: editing.billingCycle,
      cyclePriceUsd: editing.cyclePriceUsd,
      subscribedAt: editing.subscribedAt,
      renewsAt: editing.renewsAt,
      autoRenew: editing.autoRenew,
      primaryLabel: editing.primaryQuota.label,
      primaryWindowHours: editing.primaryQuota.windowHours,
      secondaryLabel: editing.secondaryQuota.label,
      secondaryWindowHours: editing.secondaryQuota.windowHours,
      creditsTotal: editing.creditsTotal,
      chromeProfileDir: editing.chromeProfileDir,
      notes: editing.notes,
      isActiveLocal: editing.isActiveLocal,
    };
  }
  const todayIso = formatLocalIsoDate(new Date());
  const defaultProfile =
    existingCount === 0
      ? "Default"
      : existingCount <= 9
        ? `Profile ${existingCount}`
        : "";
  return {
    id: null,
    alias: `Google AI 订阅 #${existingCount + 1}`,
    emailHint: "",
    planTier: "pro",
    billingCycle: "monthly",
    cyclePriceUsd: 19.99,
    subscribedAt: todayIso,
    renewsAt: computeNextRenewalLocalIso(todayIso, "monthly"),
    autoRenew: true,
    primaryLabel: "Gemini 主池 (5h 窗口)",
    primaryWindowHours: 5,
    secondaryLabel: "周度 / 3P 模型池 (7d 窗口)",
    secondaryWindowHours: 168,
    creditsTotal: 1000,
    chromeProfileDir: defaultProfile,
    notes: "",
    isActiveLocal: existingCount === 0,
  };
}

export function GoogleAiAccountEditorDialog({
  open,
  editingAccount,
  existingCount,
  saving,
  onClose,
  onSave,
}: GoogleAiAccountEditorDialogProps) {
  const titleId = useId();
  const initialDraft = useMemo(
    () => buildInitialDraft(editingAccount, existingCount),
    [editingAccount, existingCount]
  );
  const [draft, setDraft] = useState<GoogleAiAccountInput>(initialDraft);
  const [priceStr, setPriceStr] = useState(String(initialDraft.cyclePriceUsd));
  const [creditsStr, setCreditsStr] = useState(
    initialDraft.creditsTotal !== null ? String(initialDraft.creditsTotal) : ""
  );

  useEffect(() => {
    if (open) {
      const next = buildInitialDraft(editingAccount, existingCount);
      setDraft(next);
      setPriceStr(String(next.cyclePriceUsd));
      setCreditsStr(next.creditsTotal !== null ? String(next.creditsTotal) : "");
    }
  }, [open, editingAccount, existingCount]);

  const isDirty = useMemo(
    () =>
      open &&
      (draft.alias !== initialDraft.alias ||
        draft.emailHint !== initialDraft.emailHint ||
        draft.planTier !== initialDraft.planTier ||
        draft.billingCycle !== initialDraft.billingCycle ||
        draft.subscribedAt !== initialDraft.subscribedAt ||
        draft.renewsAt !== initialDraft.renewsAt ||
        draft.chromeProfileDir !== initialDraft.chromeProfileDir ||
        draft.notes !== initialDraft.notes ||
        priceStr !== String(initialDraft.cyclePriceUsd)),
    [draft, initialDraft, open, priceStr]
  );

  const {
    dialogRef,
    requestClose,
    discardPromptOpen,
    confirmDiscard,
    cancelDiscard,
  } = useGuardedDialog({
    open,
    isDirty,
    onClose,
  });

  const handleTierChange = (tier: GoogleAiPlanTier) => {
    const nextPrice = defaultPriceForTier(tier, draft.billingCycle);
    const nextCredits = defaultCreditsForTier(tier);
    setDraft((prev) => ({
      ...prev,
      planTier: tier,
      cyclePriceUsd: nextPrice,
      creditsTotal: nextCredits,
    }));
    setPriceStr(String(nextPrice));
    setCreditsStr(nextCredits !== null ? String(nextCredits) : "");
  };

  const handleCycleChange = (cycle: GoogleAiBillingCycle) => {
    const nextPrice = defaultPriceForTier(draft.planTier, cycle);
    const nextRenewal = computeNextRenewalLocalIso(draft.subscribedAt, cycle);
    setDraft((prev) => ({
      ...prev,
      billingCycle: cycle,
      cyclePriceUsd: nextPrice,
      renewsAt: nextRenewal,
    }));
    setPriceStr(String(nextPrice));
  };

  const handleSubscribedAtChange = (nextDate: string) => {
    if (!nextDate) return;
    setDraft((prev) => ({
      ...prev,
      subscribedAt: nextDate,
      renewsAt: computeNextRenewalLocalIso(nextDate, prev.billingCycle),
    }));
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const parsedPrice = Number(priceStr);
    const parsedCredits =
      creditsStr.trim() === "" ? null : Math.max(0, Math.round(Number(creditsStr)));
    await onSave({
      ...draft,
      cyclePriceUsd: Number.isFinite(parsedPrice) && parsedPrice >= 0 ? parsedPrice : 0,
      creditsTotal:
        parsedCredits !== null && Number.isFinite(parsedCredits)
          ? parsedCredits
          : null,
    });
  };

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby={titleId}
      className="vb-dialog-pop m-auto w-[min(640px,calc(100vw-32px))] max-w-none border-0 bg-transparent p-0"
    >
      {open && (
        <form
          onSubmit={handleSubmit}
          className="overflow-hidden rounded-[26px]"
          style={{
            backgroundColor: "var(--prism-card)",
            boxShadow: "var(--shadow-popover)",
          }}
        >
          <div
            className="flex items-center justify-between px-5 py-4"
            style={{ }}
          >
            <div className="flex items-center gap-2.5">
              <span
                className="flex h-8 w-8 shrink-0 items-center justify-center rounded-[10px]"
                style={{ backgroundColor: "var(--accent-soft)", color: "var(--accent-text)" }}
              >
                <Sparkles className="h-4 w-4" />
              </span>
              <div>
                <h3 id={titleId} className="text-sm font-semibold" style={{ color: "var(--text-primary)" }}>
                  {editingAccount ? "编辑 Google AI 订阅账号" : "新增 Google AI 订阅账号"}
                </h3>
                <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                  仅保存在本地 SQLite，不采集或存储任何登录密码与 OAuth 密钥
                </p>
              </div>
            </div>
            <button
              type="button"
              onClick={requestClose}
              aria-label="关闭窗口"
              className="vb-elastic vb-prism-block inline-flex h-7 w-7 items-center justify-center rounded-full"
              style={{ color: "var(--text-secondary)" }}
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>

          <div className="max-h-[75dvh] space-y-4 overflow-y-auto p-5">
            <DiscardChangesBar open={discardPromptOpen} onDiscard={confirmDiscard} onKeepEditing={cancelDiscard} />

            <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
              <div>
                <label className="vb-eyebrow mb-1.5 block">账号名称 / 备注别名</label>
                <input
                  type="text"
                  required
                  maxLength={48}
                  value={draft.alias}
                  onChange={(e) => setDraft((p) => ({ ...p, alias: e.target.value }))}
                  placeholder="例如：主力 AI Pro #1"
                  className="vb-input h-9 w-full px-3 text-xs"
                />
              </div>
              <div>
                <label className="vb-eyebrow mb-1.5 block">邮箱标识（选填，用于本机活跃自动匹配）</label>
                <input
                  type="text"
                  maxLength={120}
                  value={draft.emailHint}
                  onChange={(e) => setDraft((p) => ({ ...p, emailHint: e.target.value }))}
                  placeholder="例如：work.01@example.com"
                  className="vb-input h-9 w-full px-3 text-xs"
                />
              </div>
            </div>

            <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-3">
              <div>
                <label className="vb-eyebrow mb-1.5 block">订阅档位</label>
                <ChronoSelect<GoogleAiPlanTier>
                  ariaLabel="选择订阅档位"
                  value={draft.planTier}
                  options={PLAN_OPTIONS}
                  onChange={handleTierChange}
                  className="w-full"
                />
              </div>
              <div>
                <label className="vb-eyebrow mb-1.5 block">计费周期</label>
                <ChronoSelect<GoogleAiBillingCycle>
                  ariaLabel="选择计费周期"
                  value={draft.billingCycle}
                  options={CYCLE_OPTIONS}
                  onChange={handleCycleChange}
                  className="w-full"
                />
              </div>
              <div>
                <label className="vb-eyebrow mb-1.5 block">周期订阅费 (USD)</label>
                <input
                  type="number"
                  step="0.01"
                  min="0"
                  max="10000"
                  value={priceStr}
                  onChange={(e) => setPriceStr(e.target.value)}
                  className="vb-input h-8 w-full px-3 font-mono text-xs tabular-nums"
                />
              </div>
            </div>

            {/* Subscription Dates using 智绘矩阵 custom DatePicker */}
            <div
              className="space-y-3 rounded-[18px] p-3.5"
              style={{ backgroundColor: "var(--prism-block)" }}
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span
                  className="inline-flex items-center gap-1.5 text-xs font-semibold"
                  style={{ color: "var(--text-primary)" }}
                >
                  <Calendar className="h-3.5 w-3.5" style={{ color: "var(--accent)" }} />
                  订阅开通与下次续费/到期时间
                </span>
                <button
                  type="button"
                  onClick={() =>
                    setDraft((p) => ({
                      ...p,
                      renewsAt: computeNextRenewalLocalIso(
                        p.subscribedAt,
                        p.billingCycle
                      ),
                    }))
                  }
                  className="vb-btn-accent inline-flex h-6 items-center gap-1 px-2.5 text-[11px] font-medium"
                >
                  <Wand2 className="h-3 w-3" />
                  按开通日推算下一续费日
                </button>
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div>
                  <span className="vb-eyebrow mb-1 block">订阅开通日期</span>
                  <DatePicker
                    value={draft.subscribedAt}
                    allowFuture={true}
                    clearable={false}
                    ariaLabel="选择订阅开通日期"
                    placeholder="开通日期"
                    onChange={handleSubscribedAtChange}
                  />
                </div>
                <div>
                  <span className="vb-eyebrow mb-1 block">下次续费 / 到期日期</span>
                  <DatePicker
                    value={draft.renewsAt}
                    allowFuture={true}
                    clearable={false}
                    ariaLabel="选择下次续费或到期日期"
                    placeholder="续费日期"
                    onChange={(d) =>
                      d && setDraft((p) => ({ ...p, renewsAt: d }))
                    }
                  />
                </div>
              </div>

              <label className="inline-flex cursor-pointer items-center gap-2 text-xs">
                <input
                  type="checkbox"
                  checked={draft.autoRenew}
                  onChange={(e) =>
                    setDraft((p) => ({ ...p, autoRenew: e.target.checked }))
                  }
                  className="accent-[var(--accent)]"
                />
                <span style={{ color: "var(--text-secondary)" }}>
                  开启自动续费（刷新时若已过续费日，自动顺延至下一计费周期）
                </span>
              </label>
            </div>

            <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
              <div>
                <label className="vb-eyebrow mb-1.5 block">
                  关联独立 Chrome Profile（免切号直达官方页）
                </label>
                <ChronoSelect<string>
                  ariaLabel="选择关联 Chrome Profile"
                  value={draft.chromeProfileDir}
                  options={CHROME_PROFILE_OPTIONS}
                  onChange={(v) =>
                    setDraft((p) => ({ ...p, chromeProfileDir: v }))
                  }
                  className="w-full"
                />
              </div>
              <div>
                <label className="vb-eyebrow mb-1.5 block">
                  周期 AI Credits 点数上限（选填）
                </label>
                <input
                  type="number"
                  min="0"
                  max="10000000"
                  value={creditsStr}
                  onChange={(e) => setCreditsStr(e.target.value)}
                  placeholder="Pro 默认 1000 / Ultra 25000"
                  className="vb-input h-8 w-full px-3 font-mono text-xs tabular-nums"
                />
              </div>
            </div>

            <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
              <div>
                <label className="vb-eyebrow mb-1.5 block">主配额池名称</label>
                <input
                  type="text"
                  maxLength={48}
                  value={draft.primaryLabel}
                  onChange={(e) =>
                    setDraft((p) => ({ ...p, primaryLabel: e.target.value }))
                  }
                  className="vb-input h-8 w-full px-3 text-xs"
                />
              </div>
              <div>
                <label className="vb-eyebrow mb-1.5 block">次配额池名称</label>
                <input
                  type="text"
                  maxLength={48}
                  value={draft.secondaryLabel}
                  onChange={(e) =>
                    setDraft((p) => ({ ...p, secondaryLabel: e.target.value }))
                  }
                  className="vb-input h-8 w-full px-3 text-xs"
                />
              </div>
            </div>

            <div>
              <label className="vb-eyebrow mb-1.5 block">用途备注（选填）</label>
              <input
                type="text"
                maxLength={120}
                value={draft.notes}
                onChange={(e) =>
                  setDraft((p) => ({ ...p, notes: e.target.value }))
                }
                placeholder="例如：日常 Antigravity 主力编码 / 高并发备用池"
                className="vb-input h-8 w-full px-3 text-xs"
              />
            </div>
          </div>

          <div
            className="flex items-center justify-end gap-2 px-5 py-3.5"
            style={{ }}
          >
            <button
              type="button"
              onClick={requestClose}
              className="vb-btn-secondary inline-flex h-8 items-center px-4 text-xs font-medium"
            >
              取消
            </button>
            <button
              type="submit"
              disabled={saving || !draft.alias.trim()}
              className="vb-btn-primary inline-flex h-8 items-center px-4 text-xs font-semibold disabled:opacity-50"
            >
              {saving ? "保存中..." : "保存账号档案"}
            </button>
          </div>
        </form>
      )}
    </dialog>
  );
}
