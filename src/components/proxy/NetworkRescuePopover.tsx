import { useCallback, useState } from "react";
import {
  CheckCircle2,
  CircleAlert,
  CircleMinus,
  RotateCcw,
  ShieldCheck,
  Wrench,
  XCircle,
} from "lucide-react";
import { useAnchoredPopover } from "../../popoverUtils";
import { applyNetworkQuickFix, runNetworkQuickCheck } from "../../proxyApi";
import type { QuickCheckItem, QuickCheckReport } from "../../types";

export interface NetworkRescuePopoverProps {
  readonly open: boolean;
  readonly busy: boolean;
  readonly onOpenChange: (open: boolean) => void;
  readonly onRestoreDefault: () => void;
  readonly onFixed: () => void;
  readonly onToast: (message: string, type?: "success" | "error" | "info") => void;
}

const STATUS_META: Record<
  string,
  { icon: typeof CheckCircle2; color: string }
> = {
  ok: { icon: CheckCircle2, color: "var(--ok-text)" },
  warn: { icon: CircleAlert, color: "var(--warn-text)" },
  fail: { icon: XCircle, color: "var(--err-text)" },
  skip: { icon: CircleMinus, color: "var(--text-faint)" },
};

function CheckRow({ item }: { readonly item: QuickCheckItem }) {
  const meta = STATUS_META[item.status] ?? STATUS_META.skip;
  const Icon = meta.icon;
  return (
    <li className="vb-fade-in flex items-start gap-2.5 py-2">
      <Icon aria-hidden="true" className="mt-0.5 h-4 w-4 shrink-0" style={{ color: meta.color }} />
      <div className="min-w-0">
        <div className="text-xs font-medium" style={{ color: "var(--text-primary)" }}>
          {item.title}
        </div>
        <div className="break-words text-[11px]" style={{ color: "var(--text-muted)" }}>
          {item.detail}
        </div>
      </div>
    </li>
  );
}

/** 「网络急救」: second-level checks + one safe fix (never flushes Fake-IP or drops all sockets). */
export function NetworkRescuePopover({
  open,
  busy,
  onOpenChange,
  onRestoreDefault,
  onFixed,
  onToast,
}: NetworkRescuePopoverProps) {
  const [report, setReport] = useState<QuickCheckReport | null>(null);
  const [running, setRunning] = useState<"check" | "fix" | null>(null);

  const runCheck = useCallback(async () => {
    setRunning("check");
    try {
      setReport(await runNetworkQuickCheck());
    } catch (e) {
      onToast(String(e), "error");
    } finally {
      setRunning(null);
    }
  }, [onToast]);

  const handleOpenChange = useCallback(
    (next: boolean) => {
      onOpenChange(next);
      if (next && running === null) void runCheck();
    },
    [onOpenChange, runCheck, running]
  );

  const { popoverId, triggerRef, popoverRef, triggerStyle, popoverStyle } =
    useAnchoredPopover({
      controlledOpen: open,
      onOpenChange: handleOpenChange,
      align: "end",
      panelWidth: 340,
      panelHeight: 420,
    });

  const handleFix = async () => {
    setRunning("fix");
    try {
      const rep = await applyNetworkQuickFix();
      setReport(rep);
      onFixed();
      onToast(rep.healthy ? "已修复，网络检查全部通过" : "已执行修复，仍有项目需要关注", rep.healthy ? "success" : "info");
    } catch (e) {
      onToast(String(e), "error");
    } finally {
      setRunning(null);
    }
  };

  const unhealthy = report ? !report.healthy : false;

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        popoverTarget={popoverId}
        aria-expanded={open}
        aria-controls={popoverId}
        className="vb-top-pill inline-flex h-8.5 items-center gap-1.5 px-3.5 text-[13px] font-semibold"
        style={triggerStyle}
      >
        <ShieldCheck
          aria-hidden="true"
          className="h-3.5 w-3.5"
          style={{ color: unhealthy ? "var(--warn-icon)" : "var(--ok-icon)" }}
        />
        <span>网络急救</span>
        {unhealthy && (
          <span
            aria-label="有异常"
            className="h-1.5 w-1.5 rounded-full"
            style={{ backgroundColor: "var(--err-icon)" }}
          />
        )}
      </button>
      <div
        ref={popoverRef}
        id={popoverId}
        popover="auto"
        data-align="end"
        className="vb-popover-panel w-[348px] rounded-[24px] p-4"
        style={{
          ...popoverStyle,
          backgroundColor: "var(--prism-card)",
          boxShadow: "var(--shadow-popover)",
        }}
      >
        <div className="flex items-center justify-between">
          <span className="text-xs font-semibold" style={{ color: "var(--text-primary)" }}>
            网络急救
          </span>
          <button
            type="button"
            disabled={running !== null}
            onClick={runCheck}
            className="text-[11px] font-medium underline-offset-2 hover:underline disabled:opacity-50"
            style={{ color: "var(--accent-text)" }}
          >
            {running === "check" ? "检查中…" : "重新检查"}
          </button>
        </div>
        <ul className="mt-1 divide-y" style={{ borderColor: "var(--border-subtle)" }}>
          {report?.items.map((item) => <CheckRow key={item.id} item={item} />)}
          {!report && (
            <li className="py-6 text-center text-[11px]" style={{ color: "var(--text-muted)" }}>
              正在检查内核、出口、DNS 与 Tailscale…
            </li>
          )}
        </ul>
        <div className="mt-3 flex items-center gap-2">
          <button
            type="button"
            disabled={running !== null || busy}
            onClick={handleFix}
            className="vb-btn-primary inline-flex h-8 flex-1 items-center justify-center gap-1.5 rounded-lg text-xs font-semibold disabled:opacity-50"
          >
            <Wrench aria-hidden="true" className="h-3.5 w-3.5" />
            {running === "fix" ? "修复中…" : "一键修复"}
          </button>
          <button
            type="button"
            disabled={running !== null || busy}
            onClick={onRestoreDefault}
            className="vb-btn-secondary inline-flex h-8 items-center gap-1.5 rounded-lg px-3 text-xs disabled:opacity-50"
          >
            <RotateCcw aria-hidden="true" className="h-3.5 w-3.5" />
            恢复系统默认
          </button>
        </div>
        <p className="mt-2 text-[10.5px]" style={{ color: "var(--text-faint)" }}>
          一键修复：刷新环境、重新应用配置并清理系统 DNS 缓存，不会中断正在进行的连接。
        </p>
      </div>
    </>
  );
}
