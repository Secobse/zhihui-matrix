import { useEffect, useState, type KeyboardEvent } from "react";
import { Check, ChevronDown } from "lucide-react";
import { useAnchoredPopover } from "../../popoverUtils";

export interface ChronoSelectOption<T extends string = string> {
  readonly value: T;
  readonly label: string;
  readonly disabled?: boolean;
}

export interface ChronoSelectProps<T extends string = string> {
  readonly value: T;
  readonly options: readonly ChronoSelectOption<T>[];
  readonly onChange: (next: T) => void;
  readonly ariaLabel: string;
  readonly id?: string;
  readonly disabled?: boolean;
  readonly mono?: boolean;
  readonly highlightActive?: boolean;
  readonly className?: string;
}

export function ChronoSelect<T extends string = string>({
  value,
  options,
  onChange,
  ariaLabel,
  id,
  disabled = false,
  mono = false,
  highlightActive = false,
  className = "",
}: ChronoSelectProps<T>) {
  const {
    popoverId,
    triggerRef,
    popoverRef,
    isOpen,
    close,
    triggerStyle,
    popoverStyle,
  } = useAnchoredPopover({
    align: "start",
    panelWidth: 220,
    panelHeight: 280,
  });

  const selectedOpt =
    options.find((opt) => opt.value === value) ?? options[0] ?? null;
  const activeHighlighted = highlightActive && Boolean(value);

  const handleStep = (delta: -1 | 1) => {
    const enabled = options.filter((o) => !o.disabled);
    if (enabled.length === 0) return;
    const idx = enabled.findIndex((o) => o.value === value);
    const nextIdx =
      idx === -1
        ? 0
        : (idx + delta + enabled.length) % enabled.length;
    onChange(enabled[nextIdx].value);
  };

  // 展开后的键盘高亮：↑/↓ 移动、回车选中、Esc 关闭
  const [highlightIdx, setHighlightIdx] = useState(-1);

  useEffect(() => {
    if (!isOpen) {
      setHighlightIdx(-1);
      return;
    }
    const selectedIdx = options.findIndex(
      (o) => o.value === value && !o.disabled
    );
    setHighlightIdx(
      selectedIdx >= 0 ? selectedIdx : options.findIndex((o) => !o.disabled)
    );
    // WebKit 点击按钮不会聚焦，展开后把焦点放回触发器，保证方向键可用
    const active = document.activeElement;
    if (
      active !== triggerRef.current &&
      !popoverRef.current?.contains(active)
    ) {
      triggerRef.current?.focus({ preventScroll: true });
    }
    // 仅在展开时定位到当前选中项
  }, [isOpen]);

  useEffect(() => {
    if (!isOpen || highlightIdx < 0) return;
    popoverRef.current
      ?.querySelector<HTMLElement>(`[data-opt-index="${highlightIdx}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [highlightIdx, isOpen, popoverRef]);

  const moveHighlight = (delta: -1 | 1) => {
    const n = options.length;
    if (n === 0) return;
    let idx = highlightIdx;
    for (let i = 0; i < n; i += 1) {
      idx = idx < 0 ? (delta === 1 ? 0 : n - 1) : (idx + delta + n) % n;
      if (!options[idx]?.disabled) {
        setHighlightIdx(idx);
        return;
      }
    }
  };

  const handleOpenKeyDown = (e: KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      moveHighlight(1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      moveHighlight(-1);
    } else if (e.key === "Enter" && !e.nativeEvent.isComposing) {
      const opt = options[highlightIdx];
      e.preventDefault();
      if (opt && !opt.disabled) onChange(opt.value);
      close();
      triggerRef.current?.focus();
    } else if (e.key === "Escape") {
      e.preventDefault();
      close();
      triggerRef.current?.focus();
    }
  };

  return (
    <div className={`relative flex h-8 items-center ${className}`}>
      <button
        ref={triggerRef}
        id={id}
        type="button"
        disabled={disabled}
        popoverTarget={disabled ? undefined : popoverId}
        aria-label={ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={isOpen}
        aria-controls={popoverId}
        onKeyDown={(e) => {
          if (disabled) return;
          if (isOpen) {
            handleOpenKeyDown(e);
          } else if (e.key === "ArrowDown") {
            e.preventDefault();
            handleStep(1);
          } else if (e.key === "ArrowUp") {
            e.preventDefault();
            handleStep(-1);
          }
        }}
        className={`flex h-8 w-full cursor-pointer items-center justify-between gap-1.5 rounded-xl px-3 text-left text-xs font-medium transition-colors outline-none disabled:cursor-not-allowed disabled:opacity-50 ${
          activeHighlighted ? "" : "vb-input"
        } ${mono ? "font-mono tabular-nums" : ""}`}
        style={{
          ...triggerStyle,
          ...(activeHighlighted
            ? {
                backgroundColor: "var(--accent-soft)",
                color: "var(--accent-text)",
              }
            : {
                color: "var(--text-primary)",
              }),
        }}
      >
        <span className="min-w-0 flex-1 truncate">
          {selectedOpt?.label ?? value}
        </span>
        <ChevronDown
          className={`h-3.5 w-3.5 shrink-0 transition-transform duration-150 ${
            isOpen ? "rotate-180" : ""
          }`}
          style={{
            color: activeHighlighted
              ? "var(--accent-text)"
              : "var(--text-muted)",
          }}
        />
      </button>

      <div
        ref={popoverRef}
        id={popoverId}
        popover="auto"
        data-align="start"
        role="listbox"
        aria-label={ariaLabel}
        onKeyDown={(e) => {
          if (isOpen) handleOpenKeyDown(e);
        }}
        className="vb-popover-panel max-h-64 min-w-[168px] overflow-y-auto rounded-[20px] p-1.5"
        style={{
          ...popoverStyle,
          backgroundColor: "var(--prism-card)",
          boxShadow: "var(--shadow-popover)",
        }}
      >
        {options.map((opt, idx) => {
          const selected = opt.value === value;
          const highlighted = idx === highlightIdx;
          return (
            <button
              key={opt.value}
              type="button"
              role="option"
              data-opt-index={idx}
              aria-selected={selected}
              disabled={opt.disabled}
              onMouseEnter={() => {
                if (!opt.disabled) setHighlightIdx(idx);
              }}
              onClick={() => {
                if (opt.disabled) return;
                onChange(opt.value);
                close();
              }}
              className={`flex w-full items-center justify-between gap-2 rounded-xl px-3 py-1.5 text-left text-xs transition disabled:cursor-not-allowed disabled:opacity-45 ${
                mono ? "font-mono tabular-nums" : ""
              }`}
              style={
                selected
                  ? {
                      backgroundColor: "var(--accent-soft)",
                      color: "var(--accent-text)",
                      fontWeight: 600,
                      ...(highlighted
                        ? { boxShadow: "inset 0 0 0 1px var(--accent-border)" }
                        : {}),
                    }
                  : {
                      color: "var(--text-primary)",
                      ...(highlighted
                        ? { backgroundColor: "var(--bg-surface-hover)" }
                        : {}),
                    }
              }
            >
              <span className="truncate">{opt.label}</span>
              {selected && (
                <Check
                  className="h-3.5 w-3.5 shrink-0"
                  style={{ color: "var(--accent)" }}
                />
              )}
            </button>
          );
        })}
      </div>
    </div>
  );
}
