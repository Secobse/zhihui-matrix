import type { ReactNode } from "react";

export interface SegmentedOption<T extends string> {
  readonly id: T;
  readonly label: string;
  readonly icon?: ReactNode;
  readonly badge?: ReactNode;
  readonly disabled?: boolean;
  readonly title?: string;
}

export interface SegmentedControlProps<T extends string> {
  readonly value: T;
  readonly options: readonly SegmentedOption<T>[];
  readonly onChange: (next: T) => void;
  readonly ariaLabel: string;
  readonly size?: "sm" | "md";
  readonly fullWidth?: boolean;
}

export function SegmentedControl<T extends string>({
  value,
  options,
  onChange,
  ariaLabel,
  size = "md",
  fullWidth = false,
}: SegmentedControlProps<T>) {
  return (
    <div
      role="group"
      aria-label={ariaLabel}
      className={`vb-segmented ${size === "sm" ? "h-7" : "h-8"} ${
        fullWidth ? "flex w-full" : ""
      }`}
    >
      {options.map((opt) => {
        const active = opt.id === value;
        const padClass =
          size === "sm"
            ? fullWidth
              ? "h-6 px-1.5 text-[11px]"
              : "h-6 px-2.5 text-[11px]"
            : fullWidth
              ? "h-7 px-2 text-xs"
              : "h-7 px-3 text-xs";

        return (
          <button
            key={opt.id}
            type="button"
            disabled={opt.disabled}
            aria-pressed={active}
            data-active={active ? "true" : "false"}
            title={opt.title ?? opt.label}
            onClick={() => {
              if (!opt.disabled && opt.id !== value) {
                onChange(opt.id);
              }
            }}
            className={`vb-segment-btn ${padClass} ${
              fullWidth ? "min-w-0 flex-1" : ""
            } disabled:cursor-not-allowed disabled:opacity-45`}
          >
            {opt.icon && <span className="shrink-0">{opt.icon}</span>}
            <span className="truncate">{opt.label}</span>
            {opt.badge && <span className="shrink-0">{opt.badge}</span>}
          </button>
        );
      })}
    </div>
  );
}
