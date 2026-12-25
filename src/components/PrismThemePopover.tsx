import { Check, Moon, Palette, Sun } from "lucide-react";
import { useAnchoredPopover } from "../popoverUtils";
import {
  PRISM_THEMES,
  getPrismThemeMeta,
  type PrismThemeId,
  type PrismThemeMeta,
  type PrismThemeTier,
} from "../theme";

export interface PrismThemePopoverProps {
  readonly activeTheme: PrismThemeMeta;
  readonly selectedThemeId: PrismThemeId;
  readonly followSystem: boolean;
  readonly isDesktop: boolean;
  readonly minimizeToTray: boolean;
  readonly autostart: boolean;
  readonly onSelectTheme: (id: PrismThemeId) => void;
  readonly onToggleTwin: () => void;
  readonly onToggleFollowSystem: (next: boolean) => void;
  readonly onToggleMinimizeToTray: (next: boolean) => void;
  readonly onToggleAutostart: (next: boolean) => void;
}

const TIER_SECTIONS: readonly {
  tier: PrismThemeTier;
  title: string;
  badge: string;
}[] = [
  { tier: "baseline", title: "基准三原色", badge: "3 套" },
  { tier: "tier1", title: "主力零冲突双生", badge: "4 套" },
  { tier: "tier2", title: "垂直校准扩展", badge: "7 套" },
];

export function PrismThemePopover({
  activeTheme,
  selectedThemeId,
  followSystem,
  isDesktop,
  minimizeToTray,
  autostart,
  onSelectTheme,
  onToggleTwin,
  onToggleFollowSystem,
  onToggleMinimizeToTray,
  onToggleAutostart,
}: PrismThemePopoverProps) {
  const {
    popoverId,
    triggerRef,
    popoverRef,
    isOpen,
    triggerStyle,
    popoverStyle,
  } = useAnchoredPopover({ align: "end", panelWidth: 388, panelHeight: 520 });
  const twinMeta = getPrismThemeMeta(activeTheme.twin);

  return (
    <div className="inline-flex items-center gap-1.5">
      {/* Instant Day/Night Twin Flip Capsule */}
      <button
        type="button"
        onClick={onToggleTwin}
        aria-label={`切换双生主题至 ${twinMeta.label}`}
        title={`日夜双生互切：${activeTheme.label} ↔ ${twinMeta.label}`}
        className="vb-top-pill inline-flex h-9 w-9 items-center justify-center"
      >
        {activeTheme.scheme === "dark" ? (
          <Sun className="h-4 w-4" style={{ color: "var(--prism-primary)" }} />
        ) : (
          <Moon className="h-4 w-4" style={{ color: "var(--prism-primary)" }} />
        )}
      </button>

      {/* 14-Theme Prism Palette Trigger Capsule */}
      <button
        ref={triggerRef}
        type="button"
        popoverTarget={popoverId}
        style={triggerStyle}
        aria-expanded={isOpen}
        aria-haspopup="dialog"
        aria-label="打开 Prism 14 主题调色盘与系统偏好"
        className="vb-top-pill inline-flex h-9 items-center gap-2 px-3 text-[12px] font-semibold"
      >
        <span className="inline-flex items-center -space-x-1" aria-hidden="true">
          <span
            className="h-3 w-3 rounded-full"
            style={{ backgroundColor: activeTheme.swatches[2] }}
          />
          <span
            className="h-3 w-3 rounded-full"
            style={{ backgroundColor: activeTheme.swatches[0] }}
          />
        </span>
        <span style={{ color: "var(--text-primary)" }}>{activeTheme.label}</span>
        <Palette className="h-3.5 w-3.5" style={{ color: "var(--text-muted)" }} />
      </button>

      {/* Anchored Top-Layer Surface 1 Borderless Popover */}
      <div
        id={popoverId}
        ref={popoverRef}
        popover="auto"
        role="dialog"
        aria-label="Prism 主题调色盘与系统偏好"
        className="vb-popover-panel vb-card w-[388px] p-4"
        style={{ ...popoverStyle, boxShadow: "var(--shadow-popover)" }}
      >
        <div className="space-y-4">
          {/* Header & Twin Summary */}
          <div className="flex items-center justify-between gap-2">
            <div>
              <h3
                className="text-[13px] font-bold"
                style={{ color: "var(--text-primary)" }}
              >
                Prism Expressive 主题引擎
              </h3>
              <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                14 套校准主题 · 当前双生对：{activeTheme.label} ↔ {twinMeta.label}
              </p>
            </div>
            <button
              type="button"
              onClick={onToggleTwin}
              className="vb-btn-accent inline-flex h-7 items-center gap-1 px-2.5 text-[11px] font-semibold"
            >
              {activeTheme.scheme === "dark" ? (
                <Sun className="h-3 w-3" />
              ) : (
                <Moon className="h-3 w-3" />
              )}
              翻转双生
            </button>
          </div>

          {/* System Twin Auto-Follow Switch */}
          <div className="vb-prism-block flex items-center justify-between gap-3 px-3.5 py-2.5">
            <div className="min-w-0">
              <div
                className="text-[12px] font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                跟随系统日夜自动切换双生
              </div>
              <div
                className="truncate text-[11px]"
                style={{ color: "var(--text-muted)" }}
              >
                系统深浅变化时在配对双生主题间自动切换
              </div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={followSystem}
              aria-label="跟随系统日夜自动切换双生"
              onClick={() => onToggleFollowSystem(!followSystem)}
              className="vb-liquid-switch"
            >
              <span className="vb-liquid-thumb" />
            </button>
          </div>

          {/* 14 Production Themes Grouped Swatch Grid */}
          <div className="space-y-3">
            {TIER_SECTIONS.map((sec) => {
              const items = PRISM_THEMES.filter((t) => t.tier === sec.tier);
              return (
                <div key={sec.tier} className="space-y-1.5">
                  <div className="flex items-center justify-between px-1">
                    <span
                      className="text-[11px] font-semibold"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {sec.title}
                    </span>
                    <span
                      className="font-mono text-[10px]"
                      style={{ color: "var(--text-faint)" }}
                    >
                      {sec.badge}
                    </span>
                  </div>
                  <div className="grid grid-cols-2 gap-1.5">
                    {items.map((item) => {
                      const isActive = activeTheme.id === item.id;
                      const isBaseSelected = selectedThemeId === item.id;
                      return (
                        <button
                          key={item.id}
                          type="button"
                          onClick={() => onSelectTheme(item.id)}
                          data-current={isActive ? "true" : undefined}
                          className="vb-node-card flex items-center justify-between gap-2 px-2.5 py-2 text-left"
                        >
                          <div className="min-w-0">
                            <div className="flex items-center gap-1">
                              <span
                                className="truncate text-[12px] font-semibold"
                                style={{
                                  color: isActive
                                    ? "var(--prism-on-primary-container)"
                                    : "var(--text-primary)",
                                }}
                              >
                                {item.label}
                              </span>
                              {isActive && (
                                <Check
                                  className="h-3 w-3 shrink-0"
                                  style={{ color: "var(--prism-primary)" }}
                                />
                              )}
                            </div>
                            <div
                              className="truncate text-[10px]"
                              style={{
                                color: isBaseSelected
                                  ? "var(--text-secondary)"
                                  : "var(--text-muted)",
                              }}
                            >
                              {item.subtitle}
                            </div>
                          </div>

                          {/* 4-Stop Tonal & Primary Swatch Pill */}
                          <span
                            aria-hidden="true"
                            className="flex shrink-0 items-center gap-0.5 rounded-full p-1"
                            style={{ backgroundColor: item.swatches[0] }}
                          >
                            <span
                              className="h-2.5 w-2.5 rounded-full"
                              style={{ backgroundColor: item.swatches[1] }}
                            />
                            <span
                              className="h-2.5 w-2.5 rounded-full"
                              style={{ backgroundColor: item.swatches[2] }}
                            />
                            <span
                              className="h-2.5 w-2.5 rounded-full"
                              style={{ backgroundColor: item.swatches[3] }}
                            />
                          </span>
                        </button>
                      );
                    })}
                  </div>
                </div>
              );
            })}
          </div>

          {/* Desktop Tray & Autostart Preferences */}
          {isDesktop && (
            <div className="vb-prism-block space-y-2.5 px-3.5 py-2.5">
              <div className="flex items-center justify-between gap-3">
                <span
                  className="text-[12px] font-medium"
                  style={{ color: "var(--text-secondary)" }}
                >
                  关闭窗口时后台常驻菜单栏
                </span>
                <button
                  type="button"
                  role="switch"
                  aria-checked={minimizeToTray}
                  aria-label="关闭窗口时后台常驻菜单栏"
                  onClick={() => onToggleMinimizeToTray(!minimizeToTray)}
                  className="vb-liquid-switch"
                >
                  <span className="vb-liquid-thumb" />
                </button>
              </div>
              <div className="flex items-center justify-between gap-3">
                <span
                  className="text-[12px] font-medium"
                  style={{ color: "var(--text-secondary)" }}
                >
                  登录 macOS 时自动启动
                </span>
                <button
                  type="button"
                  role="switch"
                  aria-checked={autostart}
                  aria-label="登录 macOS 时自动启动"
                  onClick={() => onToggleAutostart(!autostart)}
                  className="vb-liquid-switch"
                >
                  <span className="vb-liquid-thumb" />
                </button>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
