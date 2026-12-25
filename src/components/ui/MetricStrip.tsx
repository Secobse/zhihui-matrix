import type { ReactNode } from "react";

export interface ChronoMetricItem {
  readonly id: string;
  readonly label: string;
  readonly value: ReactNode;
  readonly subtext?: ReactNode;
  readonly badge?: ReactNode;
  readonly footer?: ReactNode;
  readonly valueColor?: string;
  readonly icon?: ReactNode;
}

export interface ChronoMetricStripProps {
  readonly items: readonly ChronoMetricItem[];
  readonly columns?: 2 | 3 | 4 | 5;
}

export function ChronoMetricStrip({
  items,
  columns = 4,
}: ChronoMetricStripProps) {
  const gridClass =
    columns === 2
      ? "grid-cols-1 @lg:grid-cols-2"
      : columns === 3
        ? "grid-cols-1 @2xl:grid-cols-3"
        : columns === 5
          ? "grid-cols-1 @sm:grid-cols-2 @3xl:grid-cols-3 @bento:grid-cols-5"
          : "grid-cols-1 @md:grid-cols-2 @split:grid-cols-4";

  return (
    <section className="vb-metric-strip vb-stagger-1">
      <div className={`grid gap-3.5 ${gridClass}`}>
        {items.map((item) => (
          <div
            key={item.id}
            className="vb-metric-cell flex flex-col justify-between gap-2"
          >
            <div className="flex min-w-0 items-center justify-between gap-2">
              <span className="inline-flex min-w-0 items-center gap-2">
                {item.icon && (
                  <span
                    className="vb-prism-well flex h-7 w-7 shrink-0 items-center justify-center"
                    style={{ color: "var(--accent)" }}
                  >
                    {item.icon}
                  </span>
                )}
                <span className="vb-eyebrow truncate">{item.label}</span>
              </span>
              {item.badge && <div className="shrink-0">{item.badge}</div>}
            </div>
            <div
              className="truncate font-mono text-xl font-bold tracking-tight tabular-nums @bento:text-[22px]"
              style={{ color: item.valueColor ?? "var(--text-primary)" }}
            >
              {item.value}
            </div>
            {(item.subtext || item.footer) && (
              <div className="min-w-0 space-y-1.5">
                {item.subtext && (
                  <div
                    className="truncate text-[11.5px] tabular-nums"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {item.subtext}
                  </div>
                )}
                {item.footer}
              </div>
            )}
          </div>
        ))}
      </div>
    </section>
  );
}
