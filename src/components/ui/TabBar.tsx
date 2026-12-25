import type { ReactNode } from "react";
import { useSlidingIndicator } from "./useSlidingIndicator";

export interface ChronoTabOption<T extends string> {
  readonly id: T;
  readonly label: string;
  readonly icon?: ReactNode;
  readonly badge?: ReactNode;
  readonly badgeTone?: "accent" | "muted";
}

export interface ChronoTabBarProps<T extends string> {
  readonly value: T;
  readonly tabs: readonly ChronoTabOption<T>[];
  readonly onChange: (next: T) => void;
  readonly ariaLabel: string;
  readonly rightSlot?: ReactNode;
}

export function ChronoTabBar<T extends string>({
  value,
  tabs,
  onChange,
  ariaLabel,
  rightSlot,
}: ChronoTabBarProps<T>) {
  const { containerRef, hasIndicator, indicatorStyle } =
    useSlidingIndicator<HTMLDivElement>(value);

  return (
    <div className="flex flex-wrap items-center justify-between gap-2.5 select-none">
      <div
        ref={containerRef}
        role="tablist"
        aria-label={ariaLabel}
        data-has-indicator={hasIndicator ? "true" : "false"}
        className="vb-tab-bar min-w-0 max-w-full"
      >
        <span
          aria-hidden="true"
          className="vb-sliding-indicator"
          style={indicatorStyle}
        />
        {tabs.map((tab) => {
          const active = tab.id === value;
          const isPrimitiveBadge =
            typeof tab.badge === "string" || typeof tab.badge === "number";
          return (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={active}
              data-active={active ? "true" : "false"}
              onClick={(e) => {
                onChange(tab.id);
                e.currentTarget.scrollIntoView({
                  block: "nearest",
                  inline: "nearest",
                });
              }}
              className="vb-tab-btn"
            >
              {tab.icon}
              <span>{tab.label}</span>
              {tab.badge !== undefined && tab.badge !== null ? (
                isPrimitiveBadge ? (
                  <span
                    className="rounded-full px-1.5 py-0.5 font-mono text-[10px] font-bold tabular-nums"
                    style={
                      active
                        ? {
                            backgroundColor: "rgba(0, 0, 0, 0.16)",
                            color: "currentColor",
                          }
                        : tab.badgeTone === "accent"
                          ? {
                              backgroundColor: "var(--accent-soft)",
                              color: "var(--accent-text)",
                            }
                          : {
                              backgroundColor: "var(--prism-block)",
                              color: "var(--text-muted)",
                            }
                    }
                  >
                    {tab.badge}
                  </span>
                ) : (
                  tab.badge
                )
              ) : null}
            </button>
          );
        })}
      </div>
      {rightSlot && <div>{rightSlot}</div>}
    </div>
  );
}
