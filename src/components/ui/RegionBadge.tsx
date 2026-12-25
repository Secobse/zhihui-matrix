export interface RegionBadgeProps {
  readonly code: string;
  readonly size?: "xs" | "sm" | "md";
}

/**
 * Crisp vector micro-emblem for region codes (HK, JP, SG, US, TW, KR, DE, UK).
 * Avoids OS emoji font inconsistencies and eliminates the missing-glyph `[X]` tofu box
 * that CN-region macOS renders for certain regional indicator emojis.
 */
export function RegionBadge({ code, size = "sm" }: RegionBadgeProps) {
  const upper = (code || "").trim().toUpperCase();
  const dims =
    size === "xs"
      ? "h-3 w-4 rounded-[2.5px]"
      : size === "md"
        ? "h-4 w-5.5 rounded-[3.5px]"
        : "h-3.5 w-[19px] rounded-[3px]";

  const renderArtwork = () => {
    switch (upper) {
      case "HK":
        return (
          <>
            <rect width="20" height="14" fill="#DE2910" />
            <circle cx="10" cy="7" r="3.4" fill="none" stroke="#FFFFFF" strokeWidth="1.25" strokeDasharray="2.3 1.2" />
            <circle cx="10" cy="7" r="1.2" fill="#FFFFFF" />
          </>
        );
      case "JP":
        return (
          <>
            <rect width="20" height="14" fill="#F8FAFC" />
            <circle cx="10" cy="7" r="3.8" fill="#BC002D" />
          </>
        );
      case "SG":
        return (
          <>
            <rect width="20" height="7" fill="#EF3340" />
            <rect y="7" width="20" height="7" fill="#F8FAFC" />
            <circle cx="5.6" cy="3.6" r="2.1" fill="#FFFFFF" />
            <circle cx="6.5" cy="3.6" r="1.8" fill="#EF3340" />
          </>
        );
      case "US":
        return (
          <>
            <rect width="20" height="14" fill="#F8FAFC" />
            <rect width="20" height="2.4" fill="#B22234" />
            <rect y="4.6" width="20" height="2.2" fill="#B22234" />
            <rect y="9.2" width="20" height="2.2" fill="#B22234" />
            <rect y="12.2" width="20" height="1.8" fill="#B22234" />
            <rect width="9" height="7.5" fill="#3C3B6E" />
            <circle cx="3" cy="2.6" r="0.8" fill="#FFFFFF" />
            <circle cx="6" cy="2.6" r="0.8" fill="#FFFFFF" />
            <circle cx="4.5" cy="5" r="0.8" fill="#FFFFFF" />
          </>
        );
      case "TW":
        // Clean oceanic silicon-node aviation emblem — crisp across all macOS/Windows/Linux regions
        return (
          <>
            <rect width="20" height="14" fill="#0E7490" />
            <path d="M0 9.5 L20 5.5 L20 14 L0 14 Z" fill="#0891B2" />
            <polygon points="10,2.6 13.4,7 10,11.4 6.6,7" fill="#E0F2FE" />
            <circle cx="10" cy="7" r="1.35" fill="#0284C7" />
          </>
        );
      case "KR":
        return (
          <>
            <rect width="20" height="14" fill="#F8FAFC" />
            <path d="M6.4 7 A3.6 3.6 0 0 1 13.6 7 Z" fill="#CD2E3A" />
            <path d="M6.4 7 A3.6 3.6 0 0 0 13.6 7 Z" fill="#0047A0" />
          </>
        );
      case "DE":
        return (
          <>
            <rect width="20" height="4.7" fill="#1E293B" />
            <rect y="4.7" width="20" height="4.6" fill="#DD0000" />
            <rect y="9.3" width="20" height="4.7" fill="#FFCE00" />
          </>
        );
      case "UK":
      case "GB":
        return (
          <>
            <rect width="20" height="14" fill="#012169" />
            <path d="M0 0 L20 14 M20 0 L0 14" stroke="#FFFFFF" strokeWidth="2.4" />
            <path d="M10 0 V14 M0 7 H20" stroke="#FFFFFF" strokeWidth="4" />
            <path d="M10 0 V14 M0 7 H20" stroke="#C8102E" strokeWidth="2.2" />
          </>
        );
      default:
        return (
          <>
            <rect width="20" height="14" fill="#334155" />
            <circle cx="10" cy="7" r="3.8" fill="none" stroke="#94A3B8" strokeWidth="1.2" />
            <path d="M6.2 7 H13.8 M10 3.2 V10.8" stroke="#94A3B8" strokeWidth="1" />
          </>
        );
    }
  };

  return (
    <span
      aria-hidden="true"
      className={`inline-flex shrink-0 overflow-hidden align-middle shadow-2xs ${dims}`}
      style={{ boxShadow: "inset 0 0 0 1px rgba(128, 138, 156, 0.32)" }}
    >
      <svg viewBox="0 0 20 14" className="h-full w-full">
        {renderArtwork()}
      </svg>
    </span>
  );
}
