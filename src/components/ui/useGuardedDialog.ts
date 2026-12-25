import { useCallback, useEffect, useRef, useState } from "react";

export interface GuardedDialogOptions {
  /** Whether the dialog should be shown. */
  readonly open: boolean;
  /** Whether the dialog currently holds unsaved edits. */
  readonly isDirty?: boolean;
  /** Called after the user confirmed closing (or when nothing is dirty). */
  readonly onClose: () => void;
  /** Allow closing by clicking the backdrop (default true). */
  readonly closeOnBackdrop?: boolean;
}

export interface GuardedDialogState {
  readonly dialogRef: React.RefObject<HTMLDialogElement | null>;
  /** Use for every "关闭 / 取消" button so dirty drafts are protected uniformly. */
  readonly requestClose: () => void;
  readonly discardPromptOpen: boolean;
  readonly confirmDiscard: () => void;
  readonly cancelDiscard: () => void;
}

/**
 * Unified modal behaviour for editing dialogs:
 * - Esc (`cancel`) and backdrop clicks route through `requestClose` instead of closing instantly;
 * - backdrop close requires BOTH pointerdown and pointerup outside the panel, so drag-selecting
 *   text inside an input and releasing outside never dismisses the dialog;
 * - dirty drafts show an inline "放弃修改?" prompt instead of being silently discarded.
 */
export function useGuardedDialog({
  open,
  isDirty = false,
  onClose,
  closeOnBackdrop = true,
}: GuardedDialogOptions): GuardedDialogState {
  const dialogRef = useRef<HTMLDialogElement | null>(null);
  const [discardPromptOpen, setDiscardPromptOpen] = useState(false);
  const dirtyRef = useRef(isDirty);
  const onCloseRef = useRef(onClose);
  dirtyRef.current = isDirty;
  onCloseRef.current = onClose;

  useEffect(() => {
    const el = dialogRef.current;
    if (!el) return;
    if (open && !el.open && typeof el.showModal === "function") {
      el.showModal();
    } else if (!open && el.open) {
      el.close();
    }
    if (!open) setDiscardPromptOpen(false);
  }, [open]);

  const requestClose = useCallback(() => {
    if (dirtyRef.current) {
      setDiscardPromptOpen(true);
      return;
    }
    onCloseRef.current();
  }, []);

  useEffect(() => {
    const el = dialogRef.current;
    if (!el) return;
    const onCancel = (e: Event) => {
      e.preventDefault();
      requestClose();
    };
    let pressedOutside = false;
    const isOutside = (e: PointerEvent) => {
      const r = el.getBoundingClientRect();
      return (
        e.clientX < r.left ||
        e.clientX > r.right ||
        e.clientY < r.top ||
        e.clientY > r.bottom
      );
    };
    const onPointerDown = (e: PointerEvent) => {
      pressedOutside = e.target === el && isOutside(e);
    };
    const onPointerUp = (e: PointerEvent) => {
      if (closeOnBackdrop && pressedOutside && e.target === el && isOutside(e)) {
        requestClose();
      }
      pressedOutside = false;
    };
    el.addEventListener("cancel", onCancel);
    el.addEventListener("pointerdown", onPointerDown);
    el.addEventListener("pointerup", onPointerUp);
    return () => {
      el.removeEventListener("cancel", onCancel);
      el.removeEventListener("pointerdown", onPointerDown);
      el.removeEventListener("pointerup", onPointerUp);
    };
  }, [closeOnBackdrop, requestClose]);

  const confirmDiscard = useCallback(() => {
    setDiscardPromptOpen(false);
    onCloseRef.current();
  }, []);
  const cancelDiscard = useCallback(() => setDiscardPromptOpen(false), []);

  return {
    dialogRef,
    requestClose,
    discardPromptOpen,
    confirmDiscard,
    cancelDiscard,
  };
}

/** True when any modal `<dialog>` is open (used to suspend global ⌘1-7 shortcuts). */
export function isAnyModalDialogOpen(): boolean {
  return typeof document !== "undefined" && document.querySelector("dialog[open]") !== null;
}
