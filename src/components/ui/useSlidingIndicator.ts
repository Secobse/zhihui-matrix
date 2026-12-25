import { useCallback, useLayoutEffect, useRef, useState, type CSSProperties } from "react";

export interface SlidingIndicatorResult<T extends HTMLElement> {
  readonly containerRef: React.RefObject<T | null>;
  readonly hasIndicator: boolean;
  readonly indicatorStyle: CSSProperties;
}

/**
 * Measures the active `[data-active="true"]` child inside a pill bar and drives
 * a physical compositor-friendly `translate3d(x, 0, 0)` + `width` pill indicator.
 */
export function useSlidingIndicator<T extends HTMLElement>(
  activeKey: string
): SlidingIndicatorResult<T> {
  const containerRef = useRef<T | null>(null);
  const [box, setBox] = useState<{ left: number; width: number } | null>(null);

  const measure = useCallback(() => {
    const root = containerRef.current;
    if (!root) return;
    const activeEl = root.querySelector<HTMLElement>('[data-active="true"]');
    if (!activeEl) {
      setBox(null);
      return;
    }
    const left = activeEl.offsetLeft;
    const width = activeEl.offsetWidth;
    if (width <= 0) return;
    setBox((prev) =>
      prev && prev.left === left && prev.width === width ? prev : { left, width }
    );
  }, []);

  useLayoutEffect(() => {
    measure();
    const root = containerRef.current;
    if (!root || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => measure());
    ro.observe(root);
    for (const child of Array.from(root.children)) {
      if (child instanceof HTMLElement) ro.observe(child);
    }
    return () => ro.disconnect();
  }, [activeKey, measure]);

  return {
    containerRef,
    hasIndicator: box !== null,
    indicatorStyle: box
      ? {
          width: `${box.width}px`,
          transform: `translate3d(${box.left}px, 0, 0)`,
          opacity: 1,
        }
      : { width: 0, opacity: 0 },
  };
}
