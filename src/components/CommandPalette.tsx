import { useEffect, useMemo, useRef, useState } from "react";
import {
  Activity,
  Globe,
  Moon,
  Network,
  Palette,
  RefreshCw,
  Search,
  Shield,
  SlidersHorizontal,
  Sparkles,
  Zap,
} from "lucide-react";
import { PRISM_THEMES, type PrismThemeId, type PrismThemeMeta } from "../theme";
import type { ProxyAccessMode, ProxyOutboundMode } from "../types";
import type { ActiveWorkspace } from "./AppSidebar";

export interface CommandActionItem {
  readonly id: string;
  readonly group: string;
  readonly title: string;
  readonly subtitle: string;
  readonly shortcut?: string;
  readonly keywords: string;
  readonly icon: React.ReactNode;
  readonly run: () => void;
}

export interface CommandPaletteProps {
  readonly open: boolean;
  readonly activeTheme: PrismThemeMeta;
  readonly onClose: () => void;
  readonly onSelectWorkspace: (ws: ActiveWorkspace) => void;
  readonly onOpenProxyRescue: () => void;
  readonly onOpenProxyTune: () => void;
  readonly onSetOutboundMode: (mode: ProxyOutboundMode) => void;
  readonly onSetAccessMode: (mode: ProxyAccessMode) => void;
  readonly onSyncGoogleAiNow: () => void;
  readonly onToggleTwinTheme: () => void;
  readonly onSelectTheme: (id: PrismThemeId) => void;
}

export function CommandPalette({
  open,
  activeTheme,
  onClose,
  onSelectWorkspace,
  onOpenProxyRescue,
  onOpenProxyTune,
  onSetOutboundMode,
  onSetAccessMode,
  onSyncGoogleAiNow,
  onToggleTwinTheme,
  onSelectTheme,
}: CommandPaletteProps) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState("");
  const [selectedIndex, setSelectedIndex] = useState(0);

  useEffect(() => {
    const dlg = dialogRef.current;
    if (!dlg) return;
    if (open) {
      if (!dlg.open) dlg.showModal();
      setQuery("");
      setSelectedIndex(0);
      window.setTimeout(() => inputRef.current?.focus(), 10);
    } else if (dlg.open) {
      dlg.close();
    }
  }, [open]);

  const actions = useMemo<CommandActionItem[]>(() => {
    const base: CommandActionItem[] = [
      {
        id: "nav-proxy",
        group: "核心工作区",
        title: "前往：代理与网络主控仪舱",
        subtitle: "原生 Concord 引擎、策略组测速、实时连接流与网络急救",
        shortcut: "⌘1",
        keywords: "proxy network concord 代理 网络 分流 节点",
        icon: <Network className="h-4 w-4" />,
        run: () => onSelectWorkspace("proxy"),
      },
      {
        id: "nav-google-ai",
        group: "核心工作区",
        title: "前往：Google AI 订阅额度矩阵",
        subtitle: "最多 10 账号 Gemini / Claude 4 池余量、倒计时与免切号授权",
        shortcut: "⌘2",
        keywords: "google ai gemini ultra pro agy quota 额度 订阅 算力",
        icon: <Sparkles className="h-4 w-4" />,
        run: () => onSelectWorkspace("google-ai"),
      },
      {
        id: "proxy-rescue",
        group: "代理与网络操控",
        title: "打开网络急救与 4 项秒级体检",
        subtitle: "秒级诊断 Concord 内核、默认出口、AI 出口与 Tailscale 共存",
        keywords: "rescue check fix 急救 诊断 修复 体检",
        icon: <Activity className="h-4 w-4" />,
        run: () => {
          onSelectWorkspace("proxy");
          onOpenProxyRescue();
        },
      },
      {
        id: "proxy-tune",
        group: "代理与网络操控",
        title: "打开分流微调与内网直连抽屉",
        subtitle: "管理高优自定义分流规则、内网域名后缀与 Concord 内核在线升级",
        keywords: "tune rules intranet 分流 规则 内网 微调 升级",
        icon: <SlidersHorizontal className="h-4 w-4" />,
        run: () => {
          onSelectWorkspace("proxy");
          onOpenProxyTune();
        },
      },
      {
        id: "mode-rule",
        group: "代理与网络操控",
        title: "切换出站模式：规则分流",
        subtitle: "国内与内网直连，海外与 AI 流量按智能策略组自动分流",
        keywords: "rule 规则 模式",
        icon: <Globe className="h-4 w-4" />,
        run: () => onSetOutboundMode("rule"),
      },
      {
        id: "mode-global",
        group: "代理与网络操控",
        title: "切换出站模式：全局代理",
        subtitle: "全部外部流量统一走主策略组出口（保留本地回环保护）",
        keywords: "global 全局 模式",
        icon: <Globe className="h-4 w-4" />,
        run: () => onSetOutboundMode("global"),
      },
      {
        id: "mode-direct",
        group: "代理与网络操控",
        title: "切换出站模式：直连出站",
        subtitle: "所有连接不经代理节点直接出站",
        keywords: "direct 直连 模式",
        icon: <Zap className="h-4 w-4" />,
        run: () => onSetOutboundMode("direct"),
      },
      {
        id: "access-sysproxy",
        group: "代理与网络操控",
        title: "启用系统代理接入模式",
        subtitle: "免密开启 macOS 系统代理（127.0.0.1:17990）",
        keywords: "sysproxy 系统代理 开启",
        icon: <Shield className="h-4 w-4" />,
        run: () => onSetAccessMode("sysproxy"),
      },
      {
        id: "access-tun",
        group: "代理与网络操控",
        title: "启用 TUN 增强网卡模式",
        subtitle: "全系统透明接管终端 CLI 与桌面客户端流量",
        keywords: "tun 虚拟网卡 增强 开启",
        icon: <Shield className="h-4 w-4" />,
        run: () => onSetAccessMode("tun"),
      },
      {
        id: "access-off",
        group: "代理与网络操控",
        title: "关闭代理并恢复系统默认网络",
        subtitle: "撤销系统代理与虚拟网卡并执行 5 项干净回读校验",
        keywords: "off close restore 关闭 恢复 默认",
        icon: <Shield className="h-4 w-4" />,
        run: () => onSetAccessMode("off"),
      },
      {
        id: "gai-sync",
        group: "Google AI 订阅额度",
        title: "立即同步全部 Google AI 订阅实时配额",
        subtitle: "扫描本机 Antigravity 产出并拉取最新四池配额快照",
        keywords: "sync refresh quota agy 同步 刷新 配额",
        icon: <RefreshCw className="h-4 w-4" />,
        run: () => {
          onSelectWorkspace("google-ai");
          onSyncGoogleAiNow();
        },
      },
      {
        id: "theme-twin",
        group: "Prism 14 主题引擎",
        title: `翻转日夜双生主题（当前：${activeTheme.label}）`,
        subtitle: "在当前配对的浅色与深色双生主题之间一键互切",
        keywords: "twin dark light 双生 日夜 深色 浅色 主题",
        icon: <Moon className="h-4 w-4" />,
        run: () => onToggleTwinTheme(),
      },
    ];

    const themeActions: CommandActionItem[] = PRISM_THEMES.map((t) => ({
      id: `theme-${t.id}`,
      group: "Prism 14 主题引擎",
      title: `切换主题：${t.label}`,
      subtitle: `${t.subtitle} · ${t.scheme === "dark" ? "深色" : "浅色"}`,
      keywords: `theme 主题 ${t.id} ${t.label} ${t.subtitle}`,
      icon: <Palette className="h-4 w-4" />,
      run: () => onSelectTheme(t.id),
    }));

    return [...base, ...themeActions];
  }, [
    activeTheme.label,
    onOpenProxyRescue,
    onOpenProxyTune,
    onSelectTheme,
    onSelectWorkspace,
    onSetAccessMode,
    onSetOutboundMode,
    onSyncGoogleAiNow,
    onToggleTwinTheme,
  ]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return actions.slice(0, 12);
    return actions.filter(
      (item) =>
        item.title.toLowerCase().includes(q) ||
        item.subtitle.toLowerCase().includes(q) ||
        item.keywords.toLowerCase().includes(q)
    );
  }, [actions, query]);

  useEffect(() => {
    setSelectedIndex(0);
  }, [query]);

  const executeItem = (item: CommandActionItem | undefined) => {
    if (!item) return;
    onClose();
    item.run();
  };

  return (
    <dialog
      ref={dialogRef}
      onClose={onClose}
      onClick={(e) => {
        if (e.target === dialogRef.current) onClose();
      }}
      aria-label="智绘矩阵全局速控面板"
      className="vb-dialog-pop m-auto w-full max-w-[560px] bg-transparent p-4 backdrop:bg-black/45"
    >
      <div
        className="vb-card overflow-hidden p-3"
        style={{ boxShadow: "var(--shadow-popover)" }}
      >
        <div className="vb-prism-block flex items-center gap-2.5 px-3.5 py-2.5">
          <Search
            className="h-4 w-4 shrink-0"
            style={{ color: "var(--prism-primary)" }}
          />
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setSelectedIndex((i) =>
                  filtered.length ? (i + 1) % filtered.length : 0
                );
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setSelectedIndex((i) =>
                  filtered.length
                    ? (i - 1 + filtered.length) % filtered.length
                    : 0
                );
              } else if (e.key === "Enter") {
                e.preventDefault();
                executeItem(filtered[selectedIndex]);
              }
            }}
            placeholder="搜索功能、切换代理模式、同步 AI 额度或输入任意 Prism 主题名…"
            className="w-full bg-transparent text-[13px] font-medium outline-none"
            style={{ color: "var(--text-primary)" }}
          />
          <kbd className="vb-kbd shrink-0 font-mono">ESC</kbd>
        </div>

        <div className="mt-2.5 max-h-[360px] space-y-1 overflow-y-auto pr-0.5">
          {filtered.length === 0 ? (
            <div
              className="py-10 text-center text-[12px]"
              style={{ color: "var(--text-muted)" }}
            >
              未找到匹配的命令或主题
            </div>
          ) : (
            filtered.map((item, idx) => {
              const active = idx === selectedIndex;
              return (
                <button
                  key={item.id}
                  type="button"
                  onMouseEnter={() => setSelectedIndex(idx)}
                  onClick={() => executeItem(item)}
                  className="flex w-full items-center justify-between gap-3 rounded-[16px] px-3 py-2.5 text-left transition-colors"
                  style={{
                    backgroundColor: active
                      ? "var(--prism-primary-container)"
                      : "transparent",
                    color: active
                      ? "var(--prism-on-primary-container)"
                      : "var(--text-primary)",
                  }}
                >
                  <div className="flex min-w-0 items-center gap-3">
                    <span
                      className="flex h-8 w-8 shrink-0 items-center justify-center rounded-[10px]"
                      style={{
                        backgroundColor: active
                          ? "var(--prism-surface-card)"
                          : "var(--prism-surface-block)",
                        color: active
                          ? "var(--prism-primary)"
                          : "var(--text-secondary)",
                      }}
                    >
                      {item.icon}
                    </span>
                    <div className="min-w-0">
                      <div className="truncate text-[13px] font-semibold">
                        {item.title}
                      </div>
                      <div
                        className="truncate text-[11px]"
                        style={{ color: "var(--text-muted)" }}
                      >
                        {item.group} · {item.subtitle}
                      </div>
                    </div>
                  </div>
                  {item.shortcut && (
                    <kbd className="vb-kbd shrink-0 font-mono">
                      {item.shortcut}
                    </kbd>
                  )}
                </button>
              );
            })
          )}
        </div>
      </div>
    </dialog>
  );
}
