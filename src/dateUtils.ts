export interface CalendarCell {
  iso: string;
  year: number;
  month: number; // 1-12
  day: number;
  inCurrentMonth: boolean;
  isToday: boolean;
  isDisabled: boolean;
}

export function formatLocalIsoDate(date: Date): string {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, "0");
  const d = String(date.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

export function parseIsoDate(iso: string): { year: number; month: number; day: number } | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso.trim());
  if (!match) return null;
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  if (month < 1 || month > 12 || day < 1 || day > 31) return null;
  const probe = new Date(year, month - 1, day);
  if (
    probe.getFullYear() !== year ||
    probe.getMonth() !== month - 1 ||
    probe.getDate() !== day
  ) {
    return null;
  }
  return { year, month, day };
}

export function shiftLocalDays(baseIso: string, deltaDays: number): string {
  const parsed = parseIsoDate(baseIso);
  if (!parsed) return baseIso;
  const d = new Date(parsed.year, parsed.month - 1, parsed.day + deltaDays);
  return formatLocalIsoDate(d);
}

export function shiftYearMonth(
  year: number,
  month: number,
  deltaMonths: number
): { year: number; month: number } {
  const d = new Date(year, month - 1 + deltaMonths, 1);
  return { year: d.getFullYear(), month: d.getMonth() + 1 };
}

export function isMonthAfterMax(
  year: number,
  month: number,
  maxIso: string
): boolean {
  const max = parseIsoDate(maxIso);
  if (!max) return false;
  return year > max.year || (year === max.year && month > max.month);
}

export function describeRelativeDateTag(
  iso: string,
  todayIso: string
): string | null {
  if (!iso || !todayIso) return null;
  if (iso === todayIso) return "今天";
  if (iso === shiftLocalDays(todayIso, -1)) return "昨天";
  if (iso === shiftLocalDays(todayIso, -2)) return "前天";
  return null;
}

/**
 * Builds a Monday-first 42-cell (6x7) calendar grid for the given year & month (1-12).
 */
export function buildMonthGrid(
  year: number,
  month: number,
  todayIso: string,
  maxIso?: string
): CalendarCell[] {
  const firstOfMonth = new Date(year, month - 1, 1);
  // Convert JS Sunday=0..Saturday=6 to Monday=0..Sunday=6
  const startWeekday = (firstOfMonth.getDay() + 6) % 7;
  const gridStart = new Date(year, month - 1, 1 - startWeekday);

  const cells: CalendarCell[] = [];
  for (let i = 0; i < 42; i++) {
    const cur = new Date(
      gridStart.getFullYear(),
      gridStart.getMonth(),
      gridStart.getDate() + i
    );
    const curYear = cur.getFullYear();
    const curMonth = cur.getMonth() + 1;
    const curDay = cur.getDate();
    const iso = formatLocalIsoDate(cur);
    cells.push({
      iso,
      year: curYear,
      month: curMonth,
      day: curDay,
      inCurrentMonth: curYear === year && curMonth === month,
      isToday: iso === todayIso,
      isDisabled: Boolean(maxIso && iso > maxIso),
    });
  }
  return cells;
}
