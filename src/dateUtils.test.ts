import { describe, expect, it } from "vitest";
import {
  buildMonthGrid,
  describeRelativeDateTag,
  formatLocalIsoDate,
  isMonthAfterMax,
  parseIsoDate,
  shiftLocalDays,
  shiftYearMonth,
} from "./dateUtils";

describe("dateUtils", () => {
  it("formats local Date as YYYY-MM-DD without UTC drift", () => {
    expect(formatLocalIsoDate(new Date(2026, 11, 6))).toBe("2026-12-06");
    expect(formatLocalIsoDate(new Date(2026, 0, 1))).toBe("2026-01-01");
  });

  it("parses valid ISO dates and rejects invalid calendar dates", () => {
    expect(parseIsoDate("2026-12-06")).toEqual({
      year: 2026,
      month: 12,
      day: 6,
    });
    expect(parseIsoDate("2026-02-30")).toBeNull();
    expect(parseIsoDate("not-a-date")).toBeNull();
  });

  it("shifts days and months across year boundaries", () => {
    expect(shiftLocalDays("2026-01-01", -1)).toBe("2025-12-31");
    expect(shiftLocalDays("2026-12-06", -2)).toBe("2026-12-04");
    expect(shiftYearMonth(2026, 1, -1)).toEqual({ year: 2025, month: 12 });
    expect(shiftYearMonth(2026, 12, 1)).toEqual({ year: 2027, month: 1 });
  });

  it("checks whether a month exceeds maxDate", () => {
    expect(isMonthAfterMax(2026, 12, "2026-12-06")).toBe(false);
    expect(isMonthAfterMax(2027, 1, "2026-12-06")).toBe(true);
    expect(isMonthAfterMax(2026, 11, "2026-12-06")).toBe(false);
  });

  it("labels relative dates (今天/昨天/前天)", () => {
    expect(describeRelativeDateTag("2026-12-06", "2026-12-06")).toBe("今天");
    expect(describeRelativeDateTag("2026-12-05", "2026-12-06")).toBe("昨天");
    expect(describeRelativeDateTag("2026-12-04", "2026-12-06")).toBe("前天");
    expect(describeRelativeDateTag("2026-12-01", "2026-12-06")).toBeNull();
  });

  it("builds a 42-cell Monday-first calendar grid with today & maxDate flags", () => {
    // 2026-12-01 is Tuesday -> grid starts Monday 2026-11-30
    const grid = buildMonthGrid(2026, 12, "2026-12-06", "2026-12-06");
    expect(grid).toHaveLength(42);
    expect(grid[0]).toMatchObject({
      iso: "2026-11-30",
      inCurrentMonth: false,
      isToday: false,
      isDisabled: false,
    });
    const dec6 = grid.find((c) => c.iso === "2026-12-06");
    expect(dec6).toMatchObject({
      inCurrentMonth: true,
      isToday: true,
      isDisabled: false,
    });
    const dec7 = grid.find((c) => c.iso === "2026-12-07");
    expect(dec7).toMatchObject({
      inCurrentMonth: true,
      isToday: false,
      isDisabled: true,
    });
  });
});
