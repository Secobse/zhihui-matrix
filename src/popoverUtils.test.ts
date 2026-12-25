import { describe, expect, it } from "vitest";
import { computePopoverFallbackCoords, toAnchorName } from "./popoverUtils";

describe("popoverUtils", () => {
  it("normalizes React useId values into valid CSS dashed-ident anchor names", () => {
    expect(toAnchorName(":r1a:")).toBe("--vb-anchor-r1a");
    expect(toAnchorName("«r0»")).toBe("--vb-anchor-r0");
    expect(toAnchorName("")).toBe("--vb-anchor-popover");
  });

  it("anchors end-aligned popovers below the trigger and clamps inside viewport", () => {
    const coords = computePopoverFallbackCoords(
      { top: 10, bottom: 42, left: 680, right: 760 },
      { width: 1200, height: 800 },
      "end",
      368,
      420
    );
    expect(coords).toEqual({ top: 50, right: 440 });
  });

  it("clamps narrow viewport popovers without overflowing left or right edges", () => {
    const endCoords = computePopoverFallbackCoords(
      { top: 10, bottom: 42, left: 20, right: 90 },
      { width: 500, height: 800 },
      "end",
      368,
      420
    );
    expect(endCoords.right).toBe(120);

    const startCoords = computePopoverFallbackCoords(
      { top: 10, bottom: 42, left: 420, right: 490 },
      { width: 500, height: 800 },
      "start",
      280,
      320
    );
    expect(startCoords.left).toBe(208);
  });

  it("flips above the trigger when space below is insufficient", () => {
    const coords = computePopoverFallbackCoords(
      { top: 620, bottom: 652, left: 100, right: 220 },
      { width: 1000, height: 700 },
      "start",
      280,
      300
    );
    expect(coords.top).toBeLessThan(620);
    expect(coords.top).toBeGreaterThanOrEqual(12);
  });
});
