export type PrismThemeId =
  | "light"
  | "amber-dark"
  | "graphite-dark"
  | "glacier-slate"
  | "deep-tide"
  | "lavender-meadow"
  | "aurora-night"
  | "birch-paper"
  | "alpine-dusk"
  | "sahara-dune"
  | "volcanic-basalt"
  | "monsoon-moss"
  | "midnight-pine"
  | "fern-hollow";

export type ResolvedMode = "light" | "dark";
export type PrismThemeTier = "baseline" | "tier1" | "tier2";

export interface PrismThemeMeta {
  id: PrismThemeId;
  label: string;
  subtitle: string;
  scheme: ResolvedMode;
  tier: PrismThemeTier;
  twin: PrismThemeId;
  swatches: readonly [string, string, string, string];
}

export const PRISM_THEMES: readonly PrismThemeMeta[] = [
  {
    id: "light",
    label: "云母浅色",
    subtitle: "基准浅色 · 棱镜钴蓝",
    scheme: "light",
    tier: "baseline",
    twin: "amber-dark",
    swatches: ["#F2F4F8", "#FFFFFF", "#1A73E8", "#E8F1FD"],
  },
  {
    id: "amber-dark",
    label: "暖曜深色",
    subtitle: "签名深色 · 琥珀曜石",
    scheme: "dark",
    tier: "baseline",
    twin: "light",
    swatches: ["#161311", "#211C19", "#F59E42", "#3D2A14"],
  },
  {
    id: "graphite-dark",
    label: "石墨深色",
    subtitle: "工程深色 · 冷冽天钴",
    scheme: "dark",
    tier: "baseline",
    twin: "light",
    swatches: ["#13151A", "#1C1F26", "#58A6FF", "#1E3A5F"],
  },
  {
    id: "glacier-slate",
    label: "冰川岩板",
    subtitle: "主力双生 · 极地冰青",
    scheme: "light",
    tier: "tier1",
    twin: "deep-tide",
    swatches: ["#EEF3F7", "#FFFFFF", "#0F769E", "#E0F2FE"],
  },
  {
    id: "deep-tide",
    label: "深海暗潮",
    subtitle: "主力双生 · 深渊潮青",
    scheme: "dark",
    tier: "tier1",
    twin: "glacier-slate",
    swatches: ["#0F171E", "#17222C", "#38BDF8", "#163247"],
  },
  {
    id: "lavender-meadow",
    label: "薰衣草甸",
    subtitle: "主力双生 · 晨雾鸢尾",
    scheme: "light",
    tier: "tier1",
    twin: "aurora-night",
    swatches: ["#F4F2F8", "#FFFFFF", "#5B4AE5", "#ECE9FE"],
  },
  {
    id: "aurora-night",
    label: "极光夜幕",
    subtitle: "主力双生 · 星云紫光",
    scheme: "dark",
    tier: "tier1",
    twin: "lavender-meadow",
    swatches: ["#14121D", "#1E1B2B", "#A78BFA", "#2D254C"],
  },
  {
    id: "birch-paper",
    label: "白桦原纸",
    subtitle: "人文校准 · 暖纸墨棕",
    scheme: "light",
    tier: "tier2",
    twin: "alpine-dusk",
    swatches: ["#F5F2EC", "#FDFBF7", "#8C5828", "#F3E6D8"],
  },
  {
    id: "alpine-dusk",
    label: "高山暮色",
    subtitle: "人文校准 · 暮岩暖金",
    scheme: "dark",
    tier: "tier2",
    twin: "birch-paper",
    swatches: ["#17161B", "#212027", "#EAB366", "#3A2E1E"],
  },
  {
    id: "sahara-dune",
    label: "撒哈拉沙丘",
    subtitle: "大地校准 · 赤陶暖砂",
    scheme: "light",
    tier: "tier2",
    twin: "volcanic-basalt",
    swatches: ["#F6F1EB", "#FFFDF9", "#B4532A", "#F9E6DC"],
  },
  {
    id: "volcanic-basalt",
    label: "火山玄武岩",
    subtitle: "大地校准 · 熔岩余烬",
    scheme: "dark",
    tier: "tier2",
    twin: "sahara-dune",
    swatches: ["#171312", "#221C1A", "#F28B54", "#3E2419"],
  },
  {
    id: "monsoon-moss",
    label: "季风青苔",
    subtitle: "生态校准 · 森林苔绿",
    scheme: "light",
    tier: "tier2",
    twin: "midnight-pine",
    swatches: ["#EFF4F0", "#FFFFFF", "#2E7D5B", "#E1F3EA"],
  },
  {
    id: "midnight-pine",
    label: "午夜松林",
    subtitle: "生态校准 · 松针冷翠",
    scheme: "dark",
    tier: "tier2",
    twin: "monsoon-moss",
    swatches: ["#101815", "#17231E", "#4ADE9E", "#15382B"],
  },
  {
    id: "fern-hollow",
    label: "蕨谷幽林",
    subtitle: "生态校准 · 幽谷嫩蕨",
    scheme: "dark",
    tier: "tier2",
    twin: "monsoon-moss",
    swatches: ["#131A11", "#1A2317", "#A3C968", "#27351B"],
  },
] as const;

const THEME_MAP = new Map<PrismThemeId, PrismThemeMeta>(
  PRISM_THEMES.map((item) => [item.id, item])
);

export function isValidPrismTheme(value: unknown): value is PrismThemeId {
  return typeof value === "string" && THEME_MAP.has(value as PrismThemeId);
}

export function getPrismThemeMeta(id: PrismThemeId): PrismThemeMeta {
  return THEME_MAP.get(id) ?? PRISM_THEMES[0];
}

export interface UserPreferences {
  theme: PrismThemeId;
  followSystem: boolean;
  sidebarCollapsed: boolean;
  minimizeToTray: boolean;
}

export const PREFS_STORAGE_KEY = "zhihui-matrix-prefs";

export const DEFAULT_PREFS: UserPreferences = {
  theme: "light",
  followSystem: true,
  sidebarCollapsed: false,
  minimizeToTray: true,
};

export function loadPreferences(): UserPreferences {
  try {
    const raw = localStorage.getItem(PREFS_STORAGE_KEY);
    if (!raw) return DEFAULT_PREFS;
    const parsed = JSON.parse(raw) as Partial<UserPreferences>;
    return {
      theme: isValidPrismTheme(parsed.theme) ? parsed.theme : "light",
      followSystem:
        typeof parsed.followSystem === "boolean" ? parsed.followSystem : true,
      sidebarCollapsed:
        typeof parsed.sidebarCollapsed === "boolean"
          ? parsed.sidebarCollapsed
          : false,
      minimizeToTray:
        typeof parsed.minimizeToTray === "boolean"
          ? parsed.minimizeToTray
          : true,
    };
  } catch {
    return DEFAULT_PREFS;
  }
}

export function savePreferences(prefs: UserPreferences): void {
  try {
    localStorage.setItem(PREFS_STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    // ignore storage errors
  }
}

export function getSystemResolvedMode(): ResolvedMode {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return "light";
  }
  return window.matchMedia("(prefers-color-scheme: dark)").matches
    ? "dark"
    : "light";
}

export function resolveActiveTheme(
  theme: PrismThemeId,
  followSystem: boolean,
  systemScheme: ResolvedMode = getSystemResolvedMode()
): PrismThemeMeta {
  const base = getPrismThemeMeta(theme);
  if (!followSystem || base.scheme === systemScheme) {
    return base;
  }
  return getPrismThemeMeta(base.twin);
}

export function toggleThemeTwin(activeThemeId: PrismThemeId): PrismThemeId {
  return getPrismThemeMeta(activeThemeId).twin;
}

export function applyThemeToDom(
  theme: PrismThemeId,
  followSystem: boolean
): PrismThemeMeta {
  const active = resolveActiveTheme(theme, followSystem);
  if (typeof document !== "undefined") {
    document.documentElement.setAttribute("data-theme", active.id);
    document.documentElement.setAttribute("data-mode", active.scheme);
  }
  return active;
}
