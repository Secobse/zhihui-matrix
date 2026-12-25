import { useEffect, useRef, useState, type ReactNode } from "react";

export interface ConfirmButtonProps {
  /** Runs only after the second click within `resetMs`. */
  readonly onConfirm: () => void | Promise<void>;
  /** Idle content (usually an icon). */
  readonly children: ReactNode;
  /** Content shown while waiting for the confirming click. */
  readonly confirmLabel?: ReactNode;
  readonly ariaLabel: string;
  readonly title?: string;
  readonly disabled?: boolean;
  readonly size?: "xs" | "sm" | "md";
  readonly className?: string;
  readonly resetMs?: number;
}

const SIZE_CLASS: Record<NonNullable<ConfirmButtonProps["size"]>, string> = {
  xs: "h-6 min-w-6 px-1.5 text-[11px]",
  sm: "h-7 min-w-7 px-2 text-[11px]",
  md: "h-8 min-w-8 px-2.5 text-xs",
};

/**
 * Two-step destructive button: first click arms it ("确认删除?"), second click within
 * `resetMs` executes. Clicking elsewhere or waiting disarms it automatically.
 */
export function ConfirmButton({
  onConfirm,
  children,
  confirmLabel = "确认删除",
  ariaLabel,
  title,
  disabled = false,
  size = "sm",
  className = "",
  resetMs = 3000,
}: ConfirmButtonProps) {
  const [armed, setArmed] = useState(false);
  const [running, setRunning] = useState(false);
  const timerRef = useRef<number | null>(null);

  useEffect(
    () => () => {
      if (timerRef.current) window.clearTimeout(timerRef.current);
    },
    []
  );

  const handleClick = async () => {
    if (disabled || running) return;
    if (!armed) {
      setArmed(true);
      if (timerRef.current) window.clearTimeout(timerRef.current);
      timerRef.current = window.setTimeout(() => setArmed(false), resetMs);
      return;
    }
    if (timerRef.current) window.clearTimeout(timerRef.current);
    setArmed(false);
    setRunning(true);
    try {
      await onConfirm();
    } finally {
      setRunning(false);
    }
  };

  return (
    <button
      type="button"
      disabled={disabled || running}
      onClick={handleClick}
      onBlur={() => setArmed(false)}
      aria-label={armed ? `${ariaLabel}（再次点击确认）` : ariaLabel}
      title={armed ? "再次点击确认" : title ?? ariaLabel}
      className={`inline-flex shrink-0 items-center justify-center gap-1 rounded-full font-medium transition disabled:opacity-50 ${SIZE_CLASS[size]} ${
        armed ? "" : "vb-btn-secondary"
      } ${className}`}
      style={
        armed
          ? {
              backgroundColor: "var(--err-bg)",
              color: "var(--err-text)",
              fontWeight: 600,
            }
          : { color: "var(--err-text)" }
      }
    >
      {armed ? confirmLabel : children}
    </button>
  );
}
