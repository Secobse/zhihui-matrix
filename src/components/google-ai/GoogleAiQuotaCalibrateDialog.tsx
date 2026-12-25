import { useEffect, useId, useMemo, useState } from "react";
import { ClipboardPaste, SlidersHorizontal, Wand2, X } from "lucide-react";
import {
  combineLocalDateAndTimeToRfc3339,
  evaluateLiveQuotaBucket,
  formatExactResetLocalTime,
  parseGoogleAiQuotaPaste,
  splitRfc3339ToLocalDateAndTime,
} from "../../googleAiHelpers";
import type {
  GoogleAiAccountView,
  GoogleAiQuotaCalibrateInput,
} from "../../types";
import { DiscardChangesBar } from "../ui/DiscardChangesBar";
import { useGuardedDialog } from "../ui/useGuardedDialog";
import {
  GoogleAiQuotaBucketEditor,
  type GoogleAiBucketDraft,
} from "./GoogleAiQuotaBucketEditor";

export interface GoogleAiQuotaCalibrateDialogProps {
  readonly open: boolean;
  readonly account: GoogleAiAccountView | null;
  readonly saving: boolean;
  readonly onClose: () => void;
  readonly onSave: (input: GoogleAiQuotaCalibrateInput) => Promise<void>;
}

function initBucketDraft(
  effPct: number | null,
  resetsAt: string | null,
  resetPassed: boolean
): GoogleAiBucketDraft {
  if (resetPassed) {
    return { pctStr: "100", dateIso: "", timeHm: "" };
  }
  const { dateIso, timeHm } = splitRfc3339ToLocalDateAndTime(resetsAt);
  return {
    pctStr: effPct !== null ? String(effPct) : "",
    dateIso,
    timeHm: timeHm || (dateIso ? "00:00" : ""),
  };
}

export function GoogleAiQuotaCalibrateDialog({
  open,
  account,
  saving,
  onClose,
  onSave,
}: GoogleAiQuotaCalibrateDialogProps) {
  const titleId = useId();
  const [pasteText, setPasteText] = useState("");
  const [primaryDraft, setPrimaryDraft] = useState<GoogleAiBucketDraft>({
    pctStr: "",
    dateIso: "",
    timeHm: "",
  });
  const [secondaryDraft, setSecondaryDraft] = useState<GoogleAiBucketDraft>({
    pctStr: "",
    dateIso: "",
    timeHm: "",
  });
  const [creditsStr, setCreditsStr] = useState("");
  const [markActive, setMarkActive] = useState(false);

  useEffect(() => {
    if (open && account) {
      const now = Date.now();
      const lp = evaluateLiveQuotaBucket(account.primaryQuota, now);
      const ls = evaluateLiveQuotaBucket(account.secondaryQuota, now);
      setPasteText("");
      setPrimaryDraft(
        initBucketDraft(lp.effectiveRemainingPct, lp.resetsAt, lp.resetPassed)
      );
      setSecondaryDraft(
        initBucketDraft(ls.effectiveRemainingPct, ls.resetsAt, ls.resetPassed)
      );
      setCreditsStr(
        account.creditsRemaining !== null ? String(account.creditsRemaining) : ""
      );
      setMarkActive(account.isActiveLocal);
    }
  }, [open, account]);

  const isDirty = Boolean(open && pasteText.trim().length > 0);
  const {
    dialogRef,
    requestClose,
    discardPromptOpen,
    confirmDiscard,
    cancelDiscard,
  } = useGuardedDialog({ open, isDirty, onClose });

  const parsedPreview = useMemo(
    () => (pasteText.trim() ? parseGoogleAiQuotaPaste(pasteText) : null),
    [pasteText]
  );

  const handleApplyPaste = () => {
    if (!parsedPreview) return;
    if (parsedPreview.primary) {
      const { remainingPct, resetsAtIso } = parsedPreview.primary;
      const split = splitRfc3339ToLocalDateAndTime(resetsAtIso);
      setPrimaryDraft((prev) => ({
        pctStr: remainingPct !== null ? String(remainingPct) : prev.pctStr,
        dateIso: split.dateIso || prev.dateIso,
        timeHm: split.timeHm || prev.timeHm,
      }));
    }
    if (parsedPreview.secondary) {
      const { remainingPct, resetsAtIso } = parsedPreview.secondary;
      const split = splitRfc3339ToLocalDateAndTime(resetsAtIso);
      setSecondaryDraft((prev) => ({
        pctStr: remainingPct !== null ? String(remainingPct) : prev.pctStr,
        dateIso: split.dateIso || prev.dateIso,
        timeHm: split.timeHm || prev.timeHm,
      }));
    }
    setPasteText("");
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!account) return;

    const parsePct = (s: string): number | null => {
      if (s.trim() === "") return null;
      const n = Number(s);
      return Number.isFinite(n) ? Math.max(0, Math.min(100, n)) : null;
    };

    const pReset = primaryDraft.dateIso
      ? combineLocalDateAndTimeToRfc3339(
          primaryDraft.dateIso,
          primaryDraft.timeHm || "00:00"
        )
      : null;
    const sReset = secondaryDraft.dateIso
      ? combineLocalDateAndTimeToRfc3339(
          secondaryDraft.dateIso,
          secondaryDraft.timeHm || "00:00"
        )
      : null;
    const parsedCredits =
      creditsStr.trim() === ""
        ? null
        : Math.max(0, Math.round(Number(creditsStr)));

    await onSave({
      accountId: account.id,
      primaryRemainingPct: parsePct(primaryDraft.pctStr),
      primaryResetsAt: pReset,
      secondaryRemainingPct: parsePct(secondaryDraft.pctStr),
      secondaryResetsAt: sReset,
      creditsRemaining:
        parsedCredits !== null && Number.isFinite(parsedCredits)
          ? parsedCredits
          : null,
      markActiveLocal: markActive,
    });
  };

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby={titleId}
      className="vb-dialog-pop m-auto w-[min(660px,calc(100vw-32px))] max-w-none border-0 bg-transparent p-0"
    >
      {open && account && (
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
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent-text)",
                }}
              >
                <SlidersHorizontal className="h-4 w-4" />
              </span>
              <div>
                <h3
                  id={titleId}
                  className="text-sm font-semibold"
                  style={{ color: "var(--text-primary)" }}
                >
                  校准「{account.alias}」额度与重置时间
                </h3>
                <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                  记录一次后，智绘矩阵 将自动倒计时并在跨过重置点时恢复 100% 就绪态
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

          <div className="max-h-[76dvh] space-y-4 overflow-y-auto p-5">
            <DiscardChangesBar
              open={discardPromptOpen}
              onDiscard={confirmDiscard}
              onKeepEditing={cancelDiscard}
            />

            <div
              className="space-y-2 rounded-[18px] p-3.5"
              style={{
                backgroundColor: "var(--prism-block)",
                border: "1px dashed var(--accent-border)",
              }}
            >
              <div className="flex items-center justify-between gap-2">
                <span
                  className="inline-flex items-center gap-1.5 text-xs font-semibold"
                  style={{ color: "var(--accent-text)" }}
                >
                  <ClipboardPaste className="h-3.5 w-3.5" />
                  智能文本识别（支持直接粘贴官方额度提示）
                </span>
                {parsedPreview &&
                  (parsedPreview.primary || parsedPreview.secondary) && (
                    <button
                      type="button"
                      onClick={handleApplyPaste}
                      className="vb-btn-primary inline-flex h-6 items-center gap-1 px-2.5 text-[11px] font-semibold"
                    >
                      <Wand2 className="h-3 w-3" />
                      填入识别结果
                    </button>
                  )}
              </div>
              <textarea
                rows={2}
                value={pasteText}
                onChange={(e) => setPasteText(e.target.value)}
                placeholder="示例：Gemini 64% remaining, resets in 3h 25m（支持多行同时识别主池与周度/Claude 池，亦支持“已用 70% 2小时15分后重置”）"
                className="vb-input w-full px-3 py-2 text-xs"
              />
              {parsedPreview &&
                (parsedPreview.primary || parsedPreview.secondary) && (
                  <div
                    className="flex flex-wrap items-center gap-3 text-[11px] tabular-nums"
                    style={{ color: "var(--ok-text)" }}
                  >
                    {parsedPreview.primary && (
                      <span>
                        识别主池：
                        {parsedPreview.primary.remainingPct !== null
                          ? `剩余 ${parsedPreview.primary.remainingPct}%`
                          : ""}
                        {parsedPreview.primary.resetsAtIso
                          ? ` · 重置 ${formatExactResetLocalTime(parsedPreview.primary.resetsAtIso)}`
                          : ""}
                      </span>
                    )}
                    {parsedPreview.secondary && (
                      <span>
                        识别次池：
                        {parsedPreview.secondary.remainingPct !== null
                          ? `剩余 ${parsedPreview.secondary.remainingPct}%`
                          : ""}
                        {parsedPreview.secondary.resetsAtIso
                          ? ` · 重置 ${formatExactResetLocalTime(parsedPreview.secondary.resetsAtIso)}`
                          : ""}
                      </span>
                    )}
                  </div>
                )}
            </div>

            <GoogleAiQuotaBucketEditor
              title={account.primaryQuota.label}
              draft={primaryDraft}
              onChange={setPrimaryDraft}
            />

            <GoogleAiQuotaBucketEditor
              title={account.secondaryQuota.label}
              draft={secondaryDraft}
              onChange={setSecondaryDraft}
            />

            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-2">
                <span className="vb-eyebrow">剩余 AI Credits 点数：</span>
                <input
                  type="number"
                  min="0"
                  max="10000000"
                  value={creditsStr}
                  onChange={(e) => setCreditsStr(e.target.value)}
                  placeholder={
                    account.creditsTotal !== null
                      ? `上限 ${account.creditsTotal}`
                      : "选填"
                  }
                  className="vb-input h-8 w-36 px-3 font-mono text-xs tabular-nums"
                />
              </div>

              <label className="inline-flex cursor-pointer items-center gap-2 text-xs">
                <input
                  type="checkbox"
                  checked={markActive}
                  onChange={(e) => setMarkActive(e.target.checked)}
                  className="accent-[var(--accent)]"
                />
                <span style={{ color: "var(--text-secondary)" }}>
                  同时设为当前本机活跃账号
                </span>
              </label>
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
              disabled={saving}
              className="vb-btn-primary inline-flex h-8 items-center px-4 text-xs font-semibold disabled:opacity-50"
            >
              {saving ? "保存中..." : "保存额度快照"}
            </button>
          </div>
        </form>
      )}
    </dialog>
  );
}
