import { useEffect, useId, useRef } from "react";
import { Rss, X } from "lucide-react";
import type { ProxySubscriptionInfo, SaveSubscriptionInput } from "../../types";
import { SubscriptionCard } from "./SubscriptionCard";

export interface SubscriptionManagerDialogProps {
  readonly open: boolean;
  readonly subscriptions: readonly ProxySubscriptionInfo[];
  readonly activeSubscriptionId: string | null;
  readonly busy: boolean;
  readonly onClose: () => void;
  readonly onImportVerge: () => Promise<void>;
  readonly onRefreshSub: (id: string | null) => Promise<void>;
  readonly onSwitchSub: (id: string) => Promise<void>;
  readonly onSaveSub: (input: SaveSubscriptionInput) => Promise<void>;
  readonly onDeleteSub: (id: string) => Promise<void>;
}

/** Modal wrapper around the subscription list (add / edit / quota / delete). */
export function SubscriptionManagerDialog({
  open,
  onClose,
  ...cardProps
}: SubscriptionManagerDialogProps) {
  const dialogRef = useRef<HTMLDialogElement | null>(null);
  const titleId = useId();

  useEffect(() => {
    const el = dialogRef.current;
    if (!el) return;
    if (open && !el.open) el.showModal();
    else if (!open && el.open) el.close();
  }, [open]);

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby={titleId}
      onClose={onClose}
      onClick={(e) => {
        if (e.target === dialogRef.current) onClose();
      }}
      className="vb-dialog-pop m-auto w-[min(880px,calc(100vw-32px))] max-w-none border-0 bg-transparent p-0"
    >
      {open && (
        <div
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
                <Rss aria-hidden="true" className="h-4 w-4" />
              </span>
              <h3 id={titleId} className="text-sm font-semibold" style={{ color: "var(--text-primary)" }}>
                订阅管理
              </h3>
            </div>
            <button
              type="button"
              onClick={onClose}
              aria-label="关闭订阅管理"
              className="vb-elastic vb-prism-block inline-flex h-7 w-7 items-center justify-center rounded-full"
              style={{ color: "var(--text-secondary)" }}
            >
              <X aria-hidden="true" className="h-3.5 w-3.5" />
            </button>
          </div>
          <div className="@container max-h-[75dvh] overflow-y-auto p-3.5">
            <SubscriptionCard {...cardProps} />
          </div>
        </div>
      )}
    </dialog>
  );
}
