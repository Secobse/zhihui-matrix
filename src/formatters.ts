export interface FormatMoneyOptions {
  /** Currency symbol prefix, default `¥`. */
  readonly symbol?: string;
  /** Show `+` for positive values. */
  readonly signed?: boolean;
  /** Fixed fraction digits, default 2. */
  readonly decimals?: number;
}

/** Unified money formatter: thousands separators + fixed decimals + sign before symbol (`-¥1,234.50`). */
export function formatMoney(value: number, opts: FormatMoneyOptions = {}): string {
  const { symbol = "¥", signed = false, decimals = 2 } = opts;
  if (!Number.isFinite(value)) return `${symbol}--`;
  const abs = Math.abs(value).toLocaleString("zh-CN", {
    minimumFractionDigits: decimals,
    maximumFractionDigits: decimals,
  });
  if (value < 0) return `-${symbol}${abs}`;
  return `${signed && value > 0 ? "+" : ""}${symbol}${abs}`;
}

/** Plain number with thousands separators and fixed decimals (no currency symbol). */
export function formatNumberFixed(value: number, decimals = 2): string {
  if (!Number.isFinite(value)) return "--";
  return value.toLocaleString("zh-CN", {
    minimumFractionDigits: decimals,
    maximumFractionDigits: decimals,
  });
}
