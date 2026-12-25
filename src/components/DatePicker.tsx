import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Calendar,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  X,
} from "lucide-react";
import {
  buildMonthGrid,
  describeRelativeDateTag,
  formatLocalIsoDate,
  isMonthAfterMax,
  parseIsoDate,
  shiftLocalDays,
  shiftYearMonth,
} from "../dateUtils";
import { useAnchoredPopover } from "../popoverUtils";

interface DatePickerProps {
  value: string;
  onChange: (nextDate: string) => void;
  maxDate?: string;
  allowFuture?: boolean;
  clearable?: boolean;
  activeDates?: ReadonlySet<string>;
  placeholder?: string;
  ariaLabel?: string;
  activeDateHint?: string;
}

const WEEKDAY_LABELS = ["一", "二", "三", "四", "五", "六", "日"];

export function DatePicker({
  value,
  onChange,
  maxDate,
  allowFuture = false,
  clearable = true,
  activeDates,
  placeholder = "指定日期",
  ariaLabel = "按指定日期筛选",
  activeDateHint = "有用量记录",
}: DatePickerProps) {
  const todayIso = useMemo(() => formatLocalIsoDate(new Date()), []);
  const effectiveMax = allowFuture ? "9999-12-31" : (maxDate ?? todayIso);

  const [viewYearMonth, setViewYearMonth] = useState(() => {
    const parsed = parseIsoDate(value) ?? parseIsoDate(todayIso);
    return parsed
      ? { year: parsed.year, month: parsed.month }
      : { year: new Date().getFullYear(), month: new Date().getMonth() + 1 };
  });

  const handleOpenChange = useCallback(
    (next: boolean) => {
      if (next) {
        const anchor = parseIsoDate(value) ?? parseIsoDate(todayIso);
        if (anchor) {
          setViewYearMonth({ year: anchor.year, month: anchor.month });
        }
      }
    },
    [todayIso, value]
  );

  const {
    popoverId,
    triggerRef,
    popoverRef,
    isOpen: open,
    close,
    triggerStyle,
    popoverStyle,
  } = useAnchoredPopover({
    onOpenChange: handleOpenChange,
    align: "start",
    panelWidth: 280,
    panelHeight: 340,
  });

  // Sync displayed month when value changes externally (e.g., clicking a row in "按日" tab)
  useEffect(() => {
    const parsed = parseIsoDate(value);
    if (parsed) {
      setViewYearMonth({ year: parsed.year, month: parsed.month });
    }
  }, [value]);

  const cells = useMemo(
    () =>
      buildMonthGrid(
        viewYearMonth.year,
        viewYearMonth.month,
        todayIso,
        effectiveMax
      ),
    [viewYearMonth.year, viewYearMonth.month, todayIso, effectiveMax]
  );

  const nextMonth = shiftYearMonth(viewYearMonth.year, viewYearMonth.month, 1);
  const nextMonthDisabled = isMonthAfterMax(
    nextMonth.year,
    nextMonth.month,
    effectiveMax
  );

  const relativeTag = describeRelativeDateTag(value, todayIso);

  const quickShortcuts = useMemo(
    () => [
      { label: "今天", iso: todayIso },
      { label: "昨天", iso: shiftLocalDays(todayIso, -1) },
      { label: "前天", iso: shiftLocalDays(todayIso, -2) },
    ],
    [todayIso]
  );

  const handleSelectDate = (iso: string) => {
    onChange(iso);
    close();
  };

  return (
    <div className="relative shrink-0">
      {/* Trigger Pill */}
      <div
        className="flex h-8 items-center rounded-full transition-colors"
        style={{
          backgroundColor: value
            ? "var(--accent-soft)"
            : "var(--prism-block)",
          border:
            value || open
              ? "none"
              : "none",
        }}
      >
        <button
          ref={triggerRef}
          type="button"
          popoverTarget={popoverId}
          aria-label={ariaLabel}
          aria-expanded={open}
          aria-controls={popoverId}
          title={value ? `当前筛选日期：${value}` : "点击选择指定日期"}
          className="flex h-full cursor-pointer items-center gap-1.5 px-3 text-xs font-medium outline-none"
          style={{
            ...triggerStyle,
            color: value ? "var(--accent-text)" : "var(--text-primary)",
          }}
        >
          <Calendar
            className="h-3.5 w-3.5 shrink-0"
            style={{
              color: value || open ? "var(--accent-text)" : "var(--text-muted)",
            }}
          />
          {value ? (
            <span className="inline-flex items-center gap-1.5 tabular-nums">
              <span>{value}</span>
              {relativeTag && (
                <span
                  className="rounded-full px-1.5 py-0.5 text-[10px] leading-none font-semibold"
                  style={{
                    backgroundColor: "var(--prism-card)",
                    color: "var(--accent-text)",
                  }}
                >
                  {relativeTag}
                </span>
              )}
            </span>
          ) : (
            <span style={{ color: "var(--text-secondary)" }}>
              {placeholder}
            </span>
          )}
          {!value && (
            <ChevronDown
              className="ml-0.5 h-3.5 w-3.5 shrink-0 transition-transform duration-150"
              style={{
                color: open ? "var(--accent-text)" : "var(--text-muted)",
                transform: open ? "rotate(180deg)" : undefined,
              }}
            />
          )}
        </button>

        {clearable && value && (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onChange("");
            }}
            aria-label="清除指定日期"
            title="清除指定日期"
            className="mr-1.5 flex h-5 w-5 shrink-0 cursor-pointer items-center justify-center rounded-full transition hover:opacity-80"
            style={{
              color: "var(--accent-text)",
              backgroundColor: "var(--prism-card)",
            }}
          >
            <X className="h-3 w-3" />
          </button>
        )}
      </div>

      {/* Calendar Popover Panel */}
      <div
        ref={popoverRef}
        id={popoverId}
        popover="auto"
        data-align="start"
        className="vb-popover-panel w-[288px] rounded-[24px] p-4"
        style={{
          ...popoverStyle,
          backgroundColor: "var(--prism-card)",
          boxShadow: "var(--shadow-popover)",
        }}
      >
          {/* Quick Relative Date Pills */}
          <div className="mb-3 flex items-center justify-between gap-1.5">
            <div className="flex items-center gap-1">
              {quickShortcuts.map((item) => {
                const isSelected = value === item.iso;
                const disabled = item.iso > effectiveMax;
                return (
                  <button
                    key={item.label}
                    type="button"
                    disabled={disabled}
                    onClick={() => handleSelectDate(item.iso)}
                    className="vb-elastic cursor-pointer rounded-full px-2.5 py-1 text-[11px] font-medium disabled:cursor-not-allowed disabled:opacity-40"
                    style={
                      isSelected
                        ? {
                            backgroundColor: "var(--accent-soft)",
                            color: "var(--accent-text)",
                          }
                        : {
                            backgroundColor: "var(--prism-block)",
                            color: "var(--text-secondary)",
                          }
                    }
                  >
                    {item.label}
                  </button>
                );
              })}
            </div>

            {clearable && value && (
              <button
                type="button"
                onClick={() => {
                  onChange("");
                  close();
                }}
                className="cursor-pointer rounded-lg px-2 py-1 text-[11px] font-medium transition hover:opacity-85"
                style={{ color: "var(--text-muted)" }}
              >
                清除
              </button>
            )}
          </div>

          {/* Month Header & Navigation */}
          <div className="mb-2.5 flex items-center justify-between">
            <button
              type="button"
              onClick={() =>
                setViewYearMonth((prev) =>
                  shiftYearMonth(prev.year, prev.month, -1)
                )
              }
              aria-label="上个月"
              className="vb-btn-secondary flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg"
            >
              <ChevronLeft className="h-3.5 w-3.5" />
            </button>

            <span
              className="text-xs font-semibold tracking-tight tabular-nums"
              style={{ color: "var(--text-primary)" }}
            >
              {viewYearMonth.year}年 {String(viewYearMonth.month).padStart(2, "0")}月
            </span>

            <button
              type="button"
              disabled={nextMonthDisabled}
              onClick={() =>
                setViewYearMonth((prev) =>
                  shiftYearMonth(prev.year, prev.month, 1)
                )
              }
              aria-label="下个月"
              className="vb-btn-secondary flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg disabled:cursor-not-allowed disabled:opacity-35"
            >
              <ChevronRight className="h-3.5 w-3.5" />
            </button>
          </div>

          {/* Weekday Labels */}
          <div className="mb-1 grid grid-cols-7 gap-1 text-center">
            {WEEKDAY_LABELS.map((wd) => (
              <div
                key={wd}
                className="py-1 text-[10px] font-medium select-none"
                style={{ color: "var(--text-faint)" }}
              >
                {wd}
              </div>
            ))}
          </div>

          {/* Calendar Day Grid */}
          <div className="grid grid-cols-7 gap-1">
            {cells.map((cell) => {
              const isSelected = value === cell.iso;
              const hasActivity = Boolean(activeDates?.has(cell.iso));

              return (
                <button
                  key={cell.iso}
                  type="button"
                  disabled={cell.isDisabled}
                  onClick={() => handleSelectDate(cell.iso)}
                  title={
                    hasActivity ? `${cell.iso} · ${activeDateHint}` : cell.iso
                  }
                  className="group relative flex h-8 w-full cursor-pointer flex-col items-center justify-center rounded-xl text-xs tabular-nums transition disabled:cursor-not-allowed disabled:opacity-25"
                  style={
                    isSelected
                      ? {
                          backgroundColor: "var(--accent)",
                          color: "var(--accent-on)",
                          fontWeight: 600,
                        }
                      : cell.isToday
                        ? {
                            backgroundColor: "var(--accent-soft)",
                            color: "var(--accent-text)",
                            boxShadow: "inset 0 0 0 1px var(--accent-border)",
                            fontWeight: 600,
                          }
                        : {
                            color: cell.inCurrentMonth
                              ? "var(--text-primary)"
                              : "var(--text-faint)",
                            opacity: cell.inCurrentMonth ? 1 : 0.45,
                          }
                  }
                  onMouseEnter={(e) => {
                    if (!isSelected && !cell.isDisabled && !cell.isToday) {
                      e.currentTarget.style.backgroundColor =
                        "var(--bg-surface-hover)";
                    }
                  }}
                  onMouseLeave={(e) => {
                    if (!isSelected && !cell.isDisabled && !cell.isToday) {
                      e.currentTarget.style.backgroundColor = "transparent";
                    }
                  }}
                >
                  <span className="leading-none">{cell.day}</span>
                  {hasActivity && (
                    <span
                      className="mt-0.5 h-1 w-1 rounded-full"
                      style={{
                        backgroundColor: isSelected
                          ? "var(--accent-btn-text)"
                          : "var(--accent)",
                      }}
                    />
                  )}
                </button>
              );
            })}
          </div>

          {/* Footer Legend & Jump to Today */}
          <div
            className="mt-3 flex items-center justify-between border-t pt-2.5 text-[10px]"
            style={{
              borderColor: "var(--border-subtle)",
              color: "var(--text-muted)",
            }}
          >
            {activeDates && activeDates.size > 0 ? (
              <span className="inline-flex items-center gap-1.5">
                <span
                  className="h-1.5 w-1.5 rounded-full"
                  style={{ backgroundColor: "var(--accent)" }}
                />
                {activeDateHint}
              </span>
            ) : (
              <span>按日查看单日消耗</span>
            )}
            <button
              type="button"
              onClick={() => {
                const parsed = parseIsoDate(todayIso);
                if (parsed) {
                  setViewYearMonth({ year: parsed.year, month: parsed.month });
                }
              }}
              className="cursor-pointer font-medium transition hover:opacity-80"
              style={{ color: "var(--accent-text)" }}
            >
              回到本月
            </button>
          </div>
      </div>
    </div>
  );
}
