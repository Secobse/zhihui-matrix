import { useCallback, useEffect, useRef, useState } from "react";
import { CheckCircle2, Info, Search, XCircle } from "lucide-react";
import {
  getAutostart,
  getMinimizeToTray,
  isTauriRuntime,
  safeListen,
  setAutostart as saveDesktopAutostart,
  setMinimizeToTray as saveDesktopMinimize,
  setWindowTheme,
} from "./api";
import { AppSidebar, type ActiveWorkspace } from "./components/AppSidebar";
import { CommandPalette } from "./components/CommandPalette";
import { PrismThemePopover } from "./components/PrismThemePopover";
import { GoogleAiQuotaView } from "./components/google-ai/GoogleAiQuotaView";
import {
  ProxyControlView,
  type ProxyFocusPanel,
} from "./components/proxy/ProxyControlView";
import {
  createEmptyGoogleAiOverview,
  getGoogleAiOverview,
  syncGoogleAiQuotas,
} from "./googleAiApi";
import {
  createOfflineProxySnapshot,
  getProxyEngineSnapshot,
  setProxyAccessMode,
  setProxyOutboundMode,
} from "./proxyApi";
import {
  applyThemeToDom,
  loadPreferences,
  savePreferences,
  toggleThemeTwin,
  type PrismThemeId,
  type UserPreferences,
} from "./theme";
import type {
  GoogleAiOverviewResponse,
  ProxyAccessMode,
  ProxyEngineSnapshot,
  ProxyOutboundMode,
  ReloadResult,
} from "./types";

interface ToastItem {
  readonly id: number;
  readonly message: string;
  readonly type: "success" | "error" | "info";
}

export function App() {
  const isDesktop = isTauriRuntime();
  const [prefs, setPrefs] = useState<UserPreferences>(() => loadPreferences());
  const [activeTheme, setActiveTheme] = useState(() =>
    applyThemeToDom(prefs.theme, prefs.followSystem)
  );
  const [workspace, setWorkspace] = useState<ActiveWorkspace>("proxy");
  const [proxyFocusPanel, setProxyFocusPanel] =
    useState<ProxyFocusPanel>("none");
  const [paletteOpen, setPaletteOpen] = useState(false);

  const [proxySnap, setProxySnap] = useState<ProxyEngineSnapshot>(() =>
    createOfflineProxySnapshot()
  );
  const [googleAiOverview, setGoogleAiOverview] =
    useState<GoogleAiOverviewResponse>(() => createEmptyGoogleAiOverview());
  const [googleAiLoading, setGoogleAiLoading] = useState(true);
  const [autostart, setAutostart] = useState(false);
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const toastSeqRef = useRef(1);

  const pushToast = useCallback(
    (message: string, type: "success" | "error" | "info" = "info") => {
      const clean = message.replace(/^Error:\s*/i, "").trim();
      if (!clean) return;
      const id = toastSeqRef.current++;
      setToasts((prev) => [...prev.slice(-3), { id, message: clean, type }]);
      window.setTimeout(() => {
        setToasts((prev) => prev.filter((t) => t.id !== id));
      }, 3800);
    },
    []
  );

  // Sync Prism v4.1 theme to DOM and native Tauri window chrome
  useEffect(() => {
    savePreferences(prefs);
    const resolved = applyThemeToDom(prefs.theme, prefs.followSystem);
    setActiveTheme(resolved);
    void setWindowTheme(prefs.followSystem ? "system" : resolved.scheme);
  }, [prefs]);

  // Follow OS dark/light transitions when `followSystem` is active
  useEffect(() => {
    if (typeof window === "undefined" || !prefs.followSystem) return;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = () => {
      setActiveTheme(applyThemeToDom(prefs.theme, true));
    };
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, [prefs.followSystem, prefs.theme]);

  const refreshProxySnapshot = useCallback(async () => {
    if (!isDesktop) return;
    try {
      const snap = await getProxyEngineSnapshot();
      setProxySnap(snap);
    } catch {
      // keep previous snapshot on transient errors
    }
  }, [isDesktop]);

  const refreshGoogleAiOverview = useCallback(async () => {
    try {
      const ov = await getGoogleAiOverview();
      setGoogleAiOverview(ov);
    } catch {
      // keep previous overview
    } finally {
      setGoogleAiLoading(false);
    }
  }, []);

  // Initial hydration & desktop preference sync
  useEffect(() => {
    void refreshProxySnapshot();
    void refreshGoogleAiOverview();
    if (!isDesktop) return;

    void getMinimizeToTray().then((val) => {
      setPrefs((p) => (p.minimizeToTray === val ? p : { ...p, minimizeToTray: val }));
    });
    void getAutostart().then(setAutostart).catch(() => {});
  }, [isDesktop, refreshGoogleAiOverview, refreshProxySnapshot]);

  // Subscribe to Tauri backend & tray events
  useEffect(() => {
    const cleanups: Array<() => void> = [];
    const register = async () => {
      cleanups.push(
        await safeListen<boolean>("proxy-engine-updated", () => {
          void refreshProxySnapshot();
        })
      );
      cleanups.push(
        await safeListen<void>("tray-refresh", () => {
          void refreshProxySnapshot();
        })
      );
      cleanups.push(
        await safeListen<boolean>("google-ai-overview-updated", () => {
          void refreshGoogleAiOverview();
        })
      );
      cleanups.push(
        await safeListen<boolean>("usage-updated", () => {
          void refreshGoogleAiOverview();
        })
      );
      cleanups.push(
        await safeListen<ReloadResult>("tray-toast", ({ payload }) => {
          if (payload?.message) {
            pushToast(payload.message, payload.success ? "success" : "error");
          }
        })
      );
      cleanups.push(
        await safeListen<string>("tray-appearance-changed", ({ payload }) => {
          if (payload === "system") {
            setPrefs((p) => ({ ...p, followSystem: true }));
          } else if (payload === "light" || payload === "dark") {
            setPrefs((p) => {
              const cur = applyThemeToDom(p.theme, false);
              const target =
                cur.scheme === payload ? cur.id : toggleThemeTwin(cur.id);
              return { ...p, followSystem: false, theme: target };
            });
          }
        })
      );
      cleanups.push(
        await safeListen<boolean>("tray-minimize-changed", ({ payload }) => {
          setPrefs((p) => ({ ...p, minimizeToTray: Boolean(payload) }));
        })
      );
      cleanups.push(
        await safeListen<boolean>("tray-autostart-changed", ({ payload }) => {
          setAutostart(Boolean(payload));
        })
      );
    };
    void register();
    return () => {
      for (const fn of cleanups) fn();
    };
  }, [pushToast, refreshGoogleAiOverview, refreshProxySnapshot]);

  // Global keyboard shortcuts: ⌘K (Command Palette), ⌘1 (Proxy), ⌘2 (Google AI)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey)) return;
      const k = e.key.toLowerCase();
      if (k === "k") {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      } else if (k === "1") {
        e.preventDefault();
        setWorkspace("proxy");
      } else if (k === "2") {
        e.preventDefault();
        setWorkspace("google-ai");
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const handleSelectTheme = useCallback((id: PrismThemeId) => {
    setPrefs((p) => ({ ...p, theme: id, followSystem: false }));
  }, []);

  const handleToggleTwin = useCallback(() => {
    setPrefs((p) => ({
      ...p,
      theme: toggleThemeTwin(activeTheme.id),
      followSystem: false,
    }));
  }, [activeTheme.id]);

  const handleQuickOutbound = useCallback(
    async (mode: ProxyOutboundMode) => {
      try {
        const next = await setProxyOutboundMode(mode);
        setProxySnap(next);
        pushToast(`已切换出站策略至：${mode === "global" ? "全局" : mode === "direct" ? "直连" : "规则"}`, "success");
      } catch (e) {
        pushToast(String(e), "error");
      }
    },
    [pushToast]
  );

  const handleQuickAccess = useCallback(
    async (mode: ProxyAccessMode) => {
      try {
        const next = await setProxyAccessMode(mode);
        setProxySnap(next);
      } catch (e) {
        pushToast(String(e), "error");
      }
    },
    [pushToast]
  );

  const handleQuickSyncGoogleAi = useCallback(async () => {
    try {
      const next = await syncGoogleAiQuotas("manual", null);
      setGoogleAiOverview(next);
      pushToast(next.refreshSummary ?? "已完成 Google AI 订阅实时配额同步", "success");
    } catch (e) {
      pushToast(String(e), "error");
    }
  }, [pushToast]);

  const globalRightActions = (
    <>
      <button
        type="button"
        onClick={() => setPaletteOpen(true)}
        aria-label="打开全局速控搜索 (⌘K)"
        className="vb-top-pill inline-flex h-9 items-center gap-2 px-3 text-[12px] font-semibold"
      >
        <Search className="h-3.5 w-3.5" style={{ color: "var(--text-muted)" }} />
        <span>速控搜索</span>
        <kbd className="vb-kbd font-mono">⌘K</kbd>
      </button>

      <PrismThemePopover
        activeTheme={activeTheme}
        selectedThemeId={prefs.theme}
        followSystem={prefs.followSystem}
        isDesktop={isDesktop}
        minimizeToTray={prefs.minimizeToTray}
        autostart={autostart}
        onSelectTheme={handleSelectTheme}
        onToggleTwin={handleToggleTwin}
        onToggleFollowSystem={(next) =>
          setPrefs((p) => ({ ...p, followSystem: next }))
        }
        onToggleMinimizeToTray={(next) => {
          setPrefs((p) => ({ ...p, minimizeToTray: next }));
          void saveDesktopMinimize(next);
        }}
        onToggleAutostart={(next) => {
          void saveDesktopAutostart(next)
            .then(setAutostart)
            .catch((e) => pushToast(String(e), "error"));
        }}
      />
    </>
  );

  return (
    <div className="vb-stage flex h-screen w-screen overflow-hidden">
      <AppSidebar
        activeWorkspace={workspace}
        collapsed={prefs.sidebarCollapsed}
        proxySnapshot={proxySnap}
        googleAiOverview={googleAiOverview}
        onSelectWorkspace={setWorkspace}
        onToggleCollapse={() =>
          setPrefs((p) => ({ ...p, sidebarCollapsed: !p.sidebarCollapsed }))
        }
      />

      <main className="relative flex min-w-0 flex-1 flex-col overflow-hidden">
        {/* Top macOSOverlay Drag Region */}
        <div
          data-tauri-drag-region
          aria-hidden="true"
          className="h-5 w-full shrink-0"
        />

        <div className="flex-1 overflow-y-auto px-5 pb-6 pt-1">
          <div className="mx-auto max-w-[1380px]">
            {workspace === "proxy" ? (
              <ProxyControlView
                snapshot={proxySnap}
                focusPanel={proxyFocusPanel}
                globalRightActions={globalRightActions}
                onFocusHandled={() => setProxyFocusPanel("none")}
                onSnapshotChange={(next) => {
                  if (next) setProxySnap(next);
                  else void refreshProxySnapshot();
                }}
                onSystemRefresh={() => void refreshProxySnapshot()}
                onToast={pushToast}
              />
            ) : (
              <GoogleAiQuotaView
                isDesktop={isDesktop}
                loading={googleAiLoading}
                overview={googleAiOverview}
                globalRightActions={globalRightActions}
                onOverviewChange={setGoogleAiOverview}
                onToast={pushToast}
              />
            )}
          </div>
        </div>
      </main>

      <CommandPalette
        open={paletteOpen}
        activeTheme={activeTheme}
        onClose={() => setPaletteOpen(false)}
        onSelectWorkspace={setWorkspace}
        onOpenProxyRescue={() => setProxyFocusPanel("rescue")}
        onOpenProxyTune={() => setProxyFocusPanel("tune")}
        onSetOutboundMode={handleQuickOutbound}
        onSetAccessMode={handleQuickAccess}
        onSyncGoogleAiNow={handleQuickSyncGoogleAi}
        onToggleTwinTheme={handleToggleTwin}
        onSelectTheme={handleSelectTheme}
      />

      {/* Borderless Tonal Toast Stack */}
      {toasts.length > 0 && (
        <div
          aria-live="polite"
          className="pointer-events-none fixed bottom-5 right-5 z-[110] flex max-w-sm flex-col gap-2"
        >
          {toasts.map((t) => {
            const bg =
              t.type === "error"
                ? "var(--err-bg)"
                : t.type === "success"
                  ? "var(--ok-bg)"
                  : "var(--prism-surface-card)";
            const fg =
              t.type === "error"
                ? "var(--err-text)"
                : t.type === "success"
                  ? "var(--ok-text)"
                  : "var(--text-primary)";
            return (
              <div
                key={t.id}
                className="vb-fade-in pointer-events-auto flex items-start gap-2.5 rounded-[20px] px-4 py-3 text-[12px] font-semibold"
                style={{
                  backgroundColor: bg,
                  color: fg,
                  boxShadow: "var(--shadow-popover)",
                }}
              >
                {t.type === "error" ? (
                  <XCircle className="mt-0.5 h-4 w-4 shrink-0" />
                ) : t.type === "success" ? (
                  <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0" />
                ) : (
                  <Info
                    className="mt-0.5 h-4 w-4 shrink-0"
                    style={{ color: "var(--prism-primary)" }}
                  />
                )}
                <span className="leading-snug">{t.message}</span>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
