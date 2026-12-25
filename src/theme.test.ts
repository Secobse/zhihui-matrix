import { describe, expect, it } from "vitest";
import {
  PRISM_THEMES,
  getPrismThemeMeta,
  isValidPrismTheme,
  resolveActiveTheme,
  toggleThemeTwin,
} from "./theme";

describe("Prism Expressive v4.1 14-Theme Catalog", () => {
  it("registers exact 14 official production themes and excludes coral-lagoon", () => {
    expect(PRISM_THEMES).toHaveLength(14);
    expect(isValidPrismTheme("light")).toBe(true);
    expect(isValidPrismTheme("amber-dark")).toBe(true);
    expect(isValidPrismTheme("glacier-slate")).toBe(true);
    expect(isValidPrismTheme("fern-hollow")).toBe(true);
    expect(isValidPrismTheme("coral-lagoon")).toBe(false);
  });

  it("pairs every theme with an opposite-polarity twin for instant day/night flip", () => {
    for (const theme of PRISM_THEMES) {
      const twin = getPrismThemeMeta(theme.twin);
      expect(twin.scheme).not.toBe(theme.scheme);
      expect(toggleThemeTwin(theme.id)).toBe(twin.id);
    }
  });

  it("resolves active theme automatically when followSystem is enabled", () => {
    expect(resolveActiveTheme("glacier-slate", true, "light").id).toBe("glacier-slate");
    expect(resolveActiveTheme("glacier-slate", true, "dark").id).toBe("deep-tide");
    expect(resolveActiveTheme("amber-dark", false, "light").id).toBe("amber-dark");
  });
});
