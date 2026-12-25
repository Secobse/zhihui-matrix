import { ArrowLeftRight, GitFork, Globe, Shield, Zap } from "lucide-react";
import {
  composeAccessMode,
  isSysproxyAccessEnabled,
  isTunAccessEnabled,
} from "../../proxyHelpers";
import type {
  ProxyAccessMode,
  ProxyEngineSnapshot,
  ProxyOutboundMode,
} from "../../types";

export interface PrismModeControlRowProps {
  readonly snapshot: ProxyEngineSnapshot;
  readonly busy: boolean;
  readonly onChangeAccessMode: (mode: ProxyAccessMode) => void;
  readonly onChangeOutboundMode: (mode: ProxyOutboundMode) => void;
}

const OUTBOUND_ITEMS: readonly {
  id: ProxyOutboundMode;
  label: string;
  icon: typeof GitFork;
}[] = [
  { id: "rule", label: "规则", icon: GitFork },
  { id: "global", label: "全局", icon: Globe },
  { id: "direct", label: "直连", icon: Zap },
];

/**
 * Row 2: 58px Optical Concentric Control Strip.
 * - Left 2 cols: M3 Expressive morphing connected outbound group (`规则 | 全局 | 直连`);
 * - Col 3: `系统代理` independent switch (`sysproxy` alone or combined with TUN in `hybrid`);
 * - Col 4: `TUN 增强网卡` independent switch (`tun` alone or combined with System Proxy in `hybrid`).
 */
export function PrismModeControlRow({
  snapshot,
  busy,
  onChangeAccessMode,
  onChangeOutboundMode,
}: PrismModeControlRowProps) {
  const sysproxyOn = isSysproxyAccessEnabled(snapshot.accessMode);
  const tunOn = isTunAccessEnabled(snapshot.accessMode);

  const handleToggleSysproxy = () => {
    if (busy) return;
    onChangeAccessMode(composeAccessMode(!sysproxyOn, tunOn));
  };

  const handleToggleTun = () => {
    if (busy) return;
    onChangeAccessMode(composeAccessMode(sysproxyOn, !tunOn));
  };

  return (
    <section className="vb-stagger-2 grid grid-cols-1 gap-3.5 select-none sm:grid-cols-2 @compact:grid-cols-12 @bento:gap-4">
      {/* Outbound Mode M3 Morphing Connected Group: stays aligned on 6/12 across all desktop widths */}
      <div className="vb-prism-card flex min-h-[58px] items-center justify-between gap-2.5 py-2 pr-2 pl-3.5 sm:col-span-2 @compact:col-span-6 @bento:gap-4 @bento:pl-5">
        <div className="flex shrink-0 items-center gap-1.5 @bento:gap-2">
          <GitFork aria-hidden="true" className="h-4 w-4" style={{ color: "var(--accent)" }} />
          <span className="text-xs font-semibold @bento:text-[13px]" style={{ color: "var(--text-primary)" }}>
            出站模式
          </span>
        </div>

        <div
          role="group"
          aria-label="切换出站分流模式"
          className="vb-m3-group h-[42px] flex-1"
        >
          {OUTBOUND_ITEMS.map((item) => {
            const Icon = item.icon;
            const active = snapshot.outboundMode === item.id;
            return (
              <button
                key={item.id}
                type="button"
                disabled={busy}
                data-active={active}
                aria-pressed={active}
                onClick={() => !active && onChangeOutboundMode(item.id)}
                className="vb-m3-seg flex flex-1 items-center justify-center gap-1 px-2 text-xs font-semibold whitespace-nowrap disabled:opacity-50 @bento:gap-1.5 @bento:px-3 @bento:text-[13px]"
              >
                <Icon aria-hidden="true" className="h-3.5 w-3.5 shrink-0" />
                <span>{item.label}</span>
              </button>
            );
          })}
        </div>
      </div>

      {/* System Proxy Independent Liquid Switch Tile (3/12 cols in desktop, aligned with col 3) */}
      <div className="vb-prism-card flex min-h-[58px] items-center justify-between gap-2 px-3 py-2 @compact:col-span-3 @bento:gap-3 @bento:px-4">
        <div className="flex min-w-0 items-center gap-2.5 @bento:gap-3">
          <span
            className="vb-prism-well hidden h-9 w-9 shrink-0 items-center justify-center @bento:flex"
            style={{ color: "var(--accent)" }}
          >
            <ArrowLeftRight aria-hidden="true" className="h-4 w-4" />
          </span>
          <div className="flex min-w-0 flex-col">
            <span className="truncate text-xs font-semibold @bento:text-[13px]" style={{ color: "var(--text-primary)" }}>
              系统代理
            </span>
            <span
              className="truncate text-[11px] tabular-nums @bento:text-[11.5px]"
              style={{ color: "var(--text-muted)" }}
            >
              :{snapshot.mixedPort} ·{" "}
              {sysproxyOn
                ? tunOn
                  ? "与 TUN 同开"
                  : "系统已开启"
                : snapshot.guard.standbyPortListening
                  ? "端口保活"
                  : "已关闭"}
            </span>
          </div>
        </div>
        <button
          type="button"
          role="switch"
          disabled={busy}
          aria-checked={sysproxyOn}
          aria-label="系统代理开关"
          onClick={handleToggleSysproxy}
          className="vb-liquid-switch shrink-0 disabled:opacity-50"
        >
          <span className="vb-liquid-thumb" />
        </button>
      </div>

      {/* TUN Virtual NIC Independent Liquid Switch Tile (3/12 cols in desktop, aligned with col 4) */}
      <div className="vb-prism-card flex min-h-[58px] items-center justify-between gap-2 px-3 py-2 @compact:col-span-3 @bento:gap-3 @bento:px-4">
        <div className="flex min-w-0 items-center gap-2.5 @bento:gap-3">
          <span
            className="hidden h-9 w-9 shrink-0 items-center justify-center rounded-[10px] @bento:flex"
            style={{
              backgroundColor: "var(--accent-soft)",
              color: "var(--accent-text)",
            }}
          >
            <Shield aria-hidden="true" className="h-4 w-4" />
          </span>
          <div className="flex min-w-0 flex-col">
            <span className="truncate text-xs font-semibold @bento:text-[13px]" style={{ color: "var(--text-primary)" }}>
              TUN 增强网卡
            </span>
            <span className="truncate text-[11px] @bento:text-[11.5px]" style={{ color: "var(--text-muted)" }}>
              {tunOn
                ? sysproxyOn
                  ? "双栈已开启"
                  : "仅 TUN 已开启"
                : snapshot.binary.daemonHealth === "online"
                  ? "守护待命秒切"
                  : "自动部署守护"}
            </span>
          </div>
        </div>
        <button
          type="button"
          role="switch"
          disabled={busy}
          aria-checked={tunOn}
          aria-label="TUN 增强模式开关"
          onClick={handleToggleTun}
          className="vb-liquid-switch shrink-0 disabled:opacity-50"
        >
          <span className="vb-liquid-thumb" />
        </button>
      </div>
    </section>
  );
}
