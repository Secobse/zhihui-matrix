import { AlertTriangle } from "lucide-react";

export interface DiscardChangesBarProps {
  readonly open: boolean;
  readonly onDiscard: () => void;
  readonly onKeepEditing: () => void;
  readonly message?: string;
}

/** Inline "unsaved changes" prompt rendered inside a guarded dialog (pairs with `useGuardedDialog`). */
export function DiscardChangesBar({
  open,
  onDiscard,
  onKeepEditing,
  message = "有尚未保存的修改，关闭后将丢失。",
}: DiscardChangesBarProps) {
  if (!open) return null;
  return (
    <div
      role="alertdialog"
      aria-live="assertive"
      className="flex flex-wrap items-center justify-between gap-2 rounded-[18px] px-4 py-2.5 text-xs"
      style={{
        backgroundColor: "var(--warn-bg)",
        color: "var(--warn-text)",
      }}
    >
      <span className="inline-flex items-center gap-1.5 font-medium">
        <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
        {message}
      </span>
      <span className="flex items-center gap-1.5">
        <button
          type="button"
          autoFocus
          onClick={onKeepEditing}
          className="vb-btn-secondary inline-flex h-7 items-center rounded-lg px-2.5 text-xs font-medium"
        >
          继续编辑
        </button>
        <button
          type="button"
          onClick={onDiscard}
          className="vb-elastic inline-flex h-7 items-center rounded-full px-3 text-xs font-semibold"
          style={{
            backgroundColor: "var(--err-bg)",
            color: "var(--err-text)",
          }}
        >
          放弃修改
        </button>
      </span>
    </div>
  );
}
