import { useCallback, useEffect, useId, useRef, useState } from "react";
import type { CSSProperties } from "react";

export type PopoverAlign = "start" | "end";

export interface PopoverRect {
  top: number;
  bottom: number;
  left: number;
  right: number;
}

export interface PopoverViewport {
  width: number;
  height: number;
}

export interface PopoverFallbackCoords {
  top: number;
  left?: number;
  right?: number;
}

export function toAnchorName(reactId: string): string {
  const safe = reactId.replace(/[^a-zA-Z0-9_-]/g, "");
  return `--vb-anchor-${safe || "popover"}`;
}

export function computePopoverFallbackCoords(
  triggerRect: PopoverRect,
  viewport: PopoverViewport,
  align: PopoverAlign = "end",
  panelWidth = 360,
  panelHeight = 420,
  gap = 8,
  margin = 12
): PopoverFallbackCoords {
  const spaceBelow = viewport.height - triggerRect.bottom - gap - margin;
  const spaceAbove = triggerRect.top - gap - margin;
  const openAbove = spaceBelow < Math.min(panelHeight, 260) && spaceAbove > spaceBelow;

  const rawTop = openAbove
    ? triggerRect.top - gap - Math.min(panelHeight, Math.max(spaceAbove, 160))
    : triggerRect.bottom + gap;
  const top = Math.max(margin, Math.min(rawTop, Math.max(margin, viewport.height - 160)));

  if (align === "start") {
    const maxLeft = Math.max(margin, viewport.width - panelWidth - margin);
    const left = Math.max(margin, Math.min(triggerRect.left, maxLeft));
    return { top: Math.round(top), left: Math.round(left) };
  }

  const maxRight = Math.max(margin, viewport.width - panelWidth - margin);
  const right = Math.max(margin, Math.min(viewport.width - triggerRect.right, maxRight));
  return { top: Math.round(top), right: Math.round(right) };
}

interface UseAnchoredPopoverOptions {
  controlledOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  align?: PopoverAlign;
  panelWidth?: number;
  panelHeight?: number;
}

export function useAnchoredPopover({
  controlledOpen,
  onOpenChange,
  align = "end",
  panelWidth = 360,
  panelHeight = 420,
}: UseAnchoredPopoverOptions = {}) {
  const popoverId = useId();
  const anchorName = toAnchorName(popoverId);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const popoverRef = useRef<HTMLDivElement | null>(null);
  const [internalOpen, setInternalOpen] = useState(false);

  const isOpen = controlledOpen ?? internalOpen;

  const updatePosition = useCallback(() => {
    const trigger = triggerRef.current;
    const panel = popoverRef.current;
    if (!trigger || !panel || typeof window === "undefined") return;

    const rect = trigger.getBoundingClientRect();
    const measuredWidth = panel.offsetWidth || panelWidth;
    const measuredHeight = panel.offsetHeight || panelHeight;
    const coords = computePopoverFallbackCoords(
      rect,
      { width: window.innerWidth, height: window.innerHeight },
      align,
      measuredWidth,
      measuredHeight
    );

    panel.style.setProperty("--vb-popover-top", `${coords.top}px`);
    panel.style.setProperty(
      "--vb-popover-left",
      coords.left !== undefined ? `${coords.left}px` : "auto"
    );
    panel.style.setProperty(
      "--vb-popover-right",
      coords.right !== undefined ? `${coords.right}px` : "auto"
    );
  }, [align, panelHeight, panelWidth]);

  // Listen to native Popover API beforetoggle/toggle events
  useEffect(() => {
    const panel = popoverRef.current;
    if (!panel) return;

    const handleBeforeToggle = (event: Event) => {
      const nextState = (event as ToggleEvent).newState;
      if (nextState === "open") {
        updatePosition();
      }
    };

    const handleToggle = (event: Event) => {
      const nextOpen = (event as ToggleEvent).newState === "open";
      if (nextOpen) {
        updatePosition();
      }
      setInternalOpen(nextOpen);
      onOpenChange?.(nextOpen);
    };

    panel.addEventListener("beforetoggle", handleBeforeToggle);
    panel.addEventListener("toggle", handleToggle);
    return () => {
      panel.removeEventListener("beforetoggle", handleBeforeToggle);
      panel.removeEventListener("toggle", handleToggle);
    };
  }, [onOpenChange, updatePosition]);

  // Sync controlled open state (e.g., Cmd+, shortcut) with native Popover API
  useEffect(() => {
    if (controlledOpen === undefined) return;
    const panel = popoverRef.current;
    if (!panel || typeof panel.showPopover !== "function") return;

    const currentlyOpen = panel.matches(":popover-open");
    if (controlledOpen && !currentlyOpen) {
      updatePosition();
      try {
        panel.showPopover();
      } catch {
        // Ignore if already open or detached
      }
    } else if (!controlledOpen && currentlyOpen) {
      try {
        panel.hidePopover();
      } catch {
        // Ignore if already closed
      }
    }
  }, [controlledOpen, updatePosition]);

  // Keep fallback coordinates aligned on window resize / ancestor scroll while open
  useEffect(() => {
    if (!isOpen) return;
    updatePosition();
    const onRelayout = () => updatePosition();
    window.addEventListener("resize", onRelayout);
    window.addEventListener("scroll", onRelayout, true);
    return () => {
      window.removeEventListener("resize", onRelayout);
      window.removeEventListener("scroll", onRelayout, true);
    };
  }, [isOpen, updatePosition]);

  const close = useCallback(() => {
    const panel = popoverRef.current;
    if (panel && typeof panel.hidePopover === "function" && panel.matches(":popover-open")) {
      panel.hidePopover();
    } else {
      setInternalOpen(false);
      onOpenChange?.(false);
    }
  }, [onOpenChange]);

  const triggerStyle = { anchorName } as CSSProperties;
  const popoverStyle = { positionAnchor: anchorName } as CSSProperties;

  return {
    popoverId,
    triggerRef,
    popoverRef,
    isOpen,
    close,
    triggerStyle,
    popoverStyle,
  };
}
