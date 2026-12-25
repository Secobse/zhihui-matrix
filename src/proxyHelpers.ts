import type {
  ArbiterPhase,
  ProxyAccessMode,
  ProxyEngineSnapshot,
  ProxyGroupRuntime,
  ProxyNodeItem,
} from "./types";

export interface RegionMetaItem {
  readonly code: string;
  readonly name: string;
  readonly flag: string;
  readonly shortHint: string;
}

export const REGION_CATALOG: readonly RegionMetaItem[] = [
  { code: "HK", name: "香港", flag: "HK", shortHint: "日常超低延迟首选" },
  { code: "JP", name: "日本", flag: "JP", shortHint: "AI 模型与流媒体优选" },
  { code: "SG", name: "新加坡", flag: "SG", shortHint: "东南亚高速中枢" },
  { code: "US", name: "美国", flag: "US", shortHint: "北美原生服务直达" },
  { code: "TW", name: "台湾", flag: "TW", shortHint: "华语低延迟节点" },
  { code: "KR", name: "韩国", flag: "KR", shortHint: "东亚低延迟专线" },
  { code: "DE", name: "德国", flag: "DE", shortHint: "欧洲法兰克福骨干" },
  { code: "UK", name: "英国", flag: "UK", shortHint: "伦敦欧洲门户" },
];

export function getRegionMeta(code: string): RegionMetaItem {
  const upper = (code || "").trim().toUpperCase();
  return (
    REGION_CATALOG.find((r) => r.code === upper) ?? {
      code: upper || "OTHER",
      name: upper || "其他",
      flag: upper || "OTHER",
      shortHint: "自定义地区",
    }
  );
}

export function formatBinaryBytes(bytes: number | null | undefined): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const tb = 1024 ** 4;
  const gb = 1024 ** 3;
  const mb = 1024 ** 2;
  if (bytes >= tb) return `${(bytes / tb).toFixed(2)} TB`;
  if (bytes >= gb) return `${(bytes / gb).toFixed(1)} GB`;
  if (bytes >= mb) return `${(bytes / mb).toFixed(1)} MB`;
  return `${(bytes / 1024).toFixed(0)} KB`;
}

export function formatQuotaUsage(
  uploadBytes: number | null,
  downloadBytes: number | null,
  totalBytes: number | null
): {
  hasQuota: boolean;
  usedText: string;
  remainingText: string;
  totalText: string;
  percent: number;
  exhausted: boolean;
  exhaustedOrHigh: boolean;
} {
  if (totalBytes == null || totalBytes <= 0) {
    return {
      hasQuota: false,
      usedText: "--",
      remainingText: "不限",
      totalText: "不限流量",
      percent: 0,
      exhausted: false,
      exhaustedOrHigh: false,
    };
  }
  const used = Math.max(0, (uploadBytes ?? 0) + (downloadBytes ?? 0));
  const remaining = Math.max(0, totalBytes - used);
  const exhausted = used >= totalBytes;
  const pct = Math.min(100, Math.round((used / totalBytes) * 1000) / 10);
  return {
    hasQuota: true,
    usedText: formatBinaryBytes(used),
    remainingText: exhausted ? "0 B" : formatBinaryBytes(remaining),
    totalText: formatBinaryBytes(totalBytes),
    percent: exhausted ? 100 : pct,
    exhausted,
    exhaustedOrHigh: exhausted || pct >= 85,
  };
}

export function formatExpireCountdown(
  expireUnix: number | null,
  nowMs = Date.now()
): {
  text: string;
  daysLeft: number | null;
  expired: boolean;
  warning: boolean;
} {
  if (!expireUnix || expireUnix <= 0) {
    return {
      text: "长期有效",
      daysLeft: null,
      expired: false,
      warning: false,
    };
  }
  const diffMs = expireUnix * 1000 - nowMs;
  const days = Math.ceil(diffMs / (24 * 3600 * 1000));
  if (days <= 0) {
    return { text: "已到期", daysLeft: 0, expired: true, warning: true };
  }
  return {
    text: `剩余 ${days} 天`,
    daysLeft: days,
    expired: false,
    warning: days <= 7,
  };
}

/** Delay colouring shared by node cards: <600ms green, ≥600ms amber, failed red. */
export function classifyLatencyTone(delayMs: number | null): {
  label: string;
  tone: "ok" | "warn" | "err" | "muted";
} {
  if (delayMs == null) {
    return { label: "未测", tone: "muted" };
  }
  if (delayMs <= 0) {
    return { label: "超时", tone: "err" };
  }
  if (delayMs < 600) {
    return { label: `${delayMs} ms`, tone: "ok" };
  }
  return { label: `${delayMs} ms`, tone: "warn" };
}

export function nodeLatencyTone(node: ProxyNodeItem): {
  label: string;
  tone: "ok" | "warn" | "err" | "muted";
} {
  if (!node.alive && node.delayMs != null) {
    return { label: "超时", tone: "err" };
  }
  return classifyLatencyTone(node.delayMs);
}

export function isAutoFailoverGroup(group: ProxyGroupRuntime): boolean {
  const t = group.groupType.toLowerCase();
  return t === "fallback" || t === "url-test" || t === "load-balance";
}

export function groupTypeLabel(group: ProxyGroupRuntime): string {
  switch (group.groupType.toLowerCase()) {
    case "fallback":
      return "自动故障转移";
    case "url-test":
      return "自动测速";
    case "load-balance":
      return "负载均衡";
    default:
      return "手动选择";
  }
}

/** Main + AI + region groups are shown as primary pills; service groups fold under「更多」. */
export function splitGroupsForPills(groups: readonly ProxyGroupRuntime[]): {
  primary: ProxyGroupRuntime[];
  services: ProxyGroupRuntime[];
} {
  const primary = groups.filter((g) => g.role !== "service");
  const services = groups.filter((g) => g.role === "service");
  return { primary, services };
}

export function isSysproxyAccessEnabled(mode: ProxyAccessMode): boolean {
  return mode === "sysproxy" || mode === "hybrid";
}

export function isTunAccessEnabled(mode: ProxyAccessMode): boolean {
  return mode === "tun" || mode === "hybrid";
}

export function composeAccessMode(
  sysproxyOn: boolean,
  tunOn: boolean
): ProxyAccessMode {
  if (sysproxyOn && tunOn) return "hybrid";
  if (sysproxyOn) return "sysproxy";
  if (tunOn) return "tun";
  return "off";
}

export function accessModeShortLabel(mode: ProxyAccessMode): string {
  switch (mode) {
    case "hybrid":
      return "系统代理 + TUN";
    case "tun":
      return "仅 TUN 增强";
    case "sysproxy":
      return "仅系统代理";
    default:
      return "默认直连";
  }
}

export function arbiterPhaseMeta(
  phase: ArbiterPhase,
  accessMode: ProxyAccessMode
): {
  badgeText: string;
  subtitle: string;
  tone: "ok" | "warn" | "err" | "accent" | "muted";
} {
  switch (phase) {
    case "native_active": {
      const label = accessModeShortLabel(accessMode);
      const sep = /[A-Za-z0-9]$/.test(label) ? " " : "";
      return {
        badgeText: `Concord · ${label}${sep}运行中`,
        subtitle: "单引擎独占运行，关闭或完全退出时自动恢复系统默认网络",
        tone: "ok",
      };
    }
    case "verge_active":
      return {
        badgeText: "外部 Clash Verge 接管中",
        subtitle: "智绘矩阵 已严格避让，不会写入任何系统代理或路由配置",
        tone: "accent",
      };
    case "conflict":
      return {
        badgeText: "双引擎互斥暂停 · 待确认",
        subtitle: "检测到 Clash Verge 同时运行，已暂停所有系统写入并等待你的选择",
        tone: "warn",
      };
    case "dirty":
      return {
        badgeText: "检测到异常残留 · 待自愈",
        subtitle: "上次代理会话未正常退出，可点击「一键恢复系统默认」立即清理",
        tone: "err",
      };
    default:
      return {
        badgeText: "系统默认直连",
        subtitle: "系统代理关闭、持久化 DNS 干净、默认路由直走物理网卡",
        tone: "muted",
      };
  }
}

export function toneBadgeColors(
  tone: "ok" | "warn" | "err" | "accent" | "muted"
): { bg: string; border: string; fg: string } {
  switch (tone) {
    case "ok":
      return { bg: "var(--ok-bg)", border: "var(--ok-border)", fg: "var(--ok-text)" };
    case "warn":
      return { bg: "var(--warn-bg)", border: "var(--warn-border)", fg: "var(--warn-text)" };
    case "err":
      return { bg: "var(--err-bg)", border: "var(--err-border)", fg: "var(--err-text)" };
    case "accent":
      return {
        bg: "var(--accent-soft)",
        border: "var(--accent-border)",
        fg: "var(--accent-text)",
      };
    default:
      return {
        bg: "var(--bg-surface-muted)",
        border: "var(--border-subtle)",
        fg: "var(--text-secondary)",
      };
  }
}

/** Short label of the current AI exit (`now` of the `🤖 AI` group), e.g. `JP`. */
export function aiExitLabel(
  snap: Pick<ProxyEngineSnapshot, "groups"> | null | undefined
): string {
  const ai = snap?.groups.find((g) => g.role === "ai");
  return ai?.now ?? "AI";
}

export function formatTrafficBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(1)} MB`;
  return `${(mb / 1024).toFixed(2)} GB`;
}

export function normalizeRuleDomain(rawHost: string): string | null {
  const clean = rawHost.trim().toLowerCase().replace(/\.$/, "");
  if (!clean || clean.includes(":") || /^\d+\.\d+\.\d+\.\d+$/.test(clean)) {
    return null;
  }
  return clean.startsWith("www.") && clean.split(".").length >= 3
    ? clean.slice(4)
    : clean;
}
