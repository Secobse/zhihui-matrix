import type { ReactNode } from "react";

export interface ChronoPageHeaderProps {
  readonly eyebrow?: string;
  readonly title: string;
  readonly subtitle?: string;
  readonly badge?: ReactNode;
  readonly actions?: ReactNode;
}

/**
 * Compact sub-header bar under the unified top workspace header:
 * avoids duplicating the visible main title while keeping subtitle, status chips, and actions crisp.
 */
export function ChronoPageHeader({
  eyebrow,
  title,
  subtitle,
  badge,
  actions,
}: ChronoPageHeaderProps) {
  if (!subtitle && !badge && !actions && !eyebrow) {
    return null;
  }

  return (
    <div className="flex flex-wrap items-center justify-between gap-3">
      <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
        <span className="visually-hidden">{title}</span>
        {eyebrow && <span className="vb-eyebrow">{eyebrow}</span>}
        {badge}
        {subtitle && (
          <p
            className="truncate text-xs leading-relaxed tabular-nums"
            style={{ color: "var(--text-muted)" }}
          >
            {subtitle}
          </p>
        )}
      </div>
      {actions && (
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          {actions}
        </div>
      )}
    </div>
  );
}
