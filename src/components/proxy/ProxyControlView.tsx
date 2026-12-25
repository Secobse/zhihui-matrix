import { useCallback, useEffect, useState, type ReactNode } from "react";
import {
  applyNetworkQuickFix,
  deleteProxySubscription,
  importClashVergeProfiles,
  installOrVerifyConcordBinary,
  listenProxyDeployProgress,
  refreshProxySubscription,
  resolveEngineConflict,
  restoreSystemDefaultNetwork,
  runNetworkQuickCheck,
  saveIntranetSuffixes,
  saveProxySubscription,
  saveProxyUserRules,
  selectProxyNode,
  setProxyAccessMode,
  setProxyOutboundMode,
  switchActiveSubscription,
  testProxyGroupDelay,
  undoLastRuleChange,
  uninstallTunDaemonService,
} from "../../proxyApi";
import type {
  ProxyAccessMode,
  ProxyDeployProgress,
  ProxyEngineSnapshot,
  ProxyOutboundMode,
  QuickCheckReport,
  RestoreTransactionReport,
} from "../../types";
import { useSlidingIndicator } from "../ui/useSlidingIndicator";
import { DaemonStatusControl } from "./DaemonStatusControl";
import { NetworkRescuePopover } from "./NetworkRescuePopover";
import { PrismHeroAndSpeedRow } from "./PrismHeroAndSpeedRow";
import { PrismModeControlRow } from "./PrismModeControlRow";
import { PrismStreamAndQuickGroupsRow } from "./PrismStreamAndQuickGroupsRow";
import { PrismWidgetsRow } from "./PrismWidgetsRow";
import { ProxyAlertsStack } from "./ProxyAlertsStack";
import { ProxyGroupsPanel } from "./ProxyGroupsPanel";
import { RoutingTuneDrawer } from "./RoutingTuneDrawer";
import { SubscriptionManagerDialog } from "./SubscriptionManagerDialog";
import { usePrismTelemetry } from "./usePrismTelemetry";

export type ProxyFocusPanel = "none" | "rescue" | "tune";
type PrismSurfaceView = "cockpit" | "groups";

export interface ProxyControlViewProps {
  readonly snapshot: ProxyEngineSnapshot;
  /** Panel requested from outside (command palette); reset via `onFocusHandled`. */
  readonly focusPanel?: ProxyFocusPanel;
  /** Global right-side capsules (`云同步`, `速控搜索 ⌘K`, `主题与偏好`) merged into a single Stitch header. */
  readonly globalRightActions?: ReactNode;
  readonly onFocusHandled?: () => void;
  readonly onSnapshotChange: (next?: ProxyEngineSnapshot) => void;
  readonly onSystemRefresh: () => void;
  readonly onToast: (message: string, type?: "success" | "error" | "info") => void;
}

export function ProxyControlView({
  snapshot,
  focusPanel = "none",
  globalRightActions,
  onFocusHandled,
  onSnapshotChange,
  onSystemRefresh,
  onToast,
}: ProxyControlViewProps) {
  const [surfaceView, setSurfaceView] = useState<PrismSurfaceView>("cockpit");
  const {
    containerRef: pillsRef,
    hasIndicator,
    indicatorStyle,
  } = useSlidingIndicator<HTMLDivElement>(surfaceView);
  const [focusedGroup, setFocusedGroup] = useState<string>("");
  const [busy, setBusy] = useState(false);
  const [refreshingSub, setRefreshingSub] = useState(false);
  const [quickFixing, setQuickFixing] = useState(false);
  const [quickReport, setQuickReport] = useState<QuickCheckReport | null>(null);
  const [deployingLabel, setDeployingLabel] = useState<string | null>(null);
  const [deployProgress, setDeployProgress] = useState<ProxyDeployProgress | null>(null);
  const [dnsConfirm, setDnsConfirm] = useState<RestoreTransactionReport | null>(null);
  const [rescueOpen, setRescueOpen] = useState(false);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [subsOpen, setSubsOpen] = useState(false);

  const telemetry = usePrismTelemetry(snapshot.coreRunning);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    listenProxyDeployProgress((p) => {
      if (!disposed) setDeployProgress(p);
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    for (const notice of snapshot.notices ?? []) onToast(notice, "info");
  }, [snapshot.notices, onToast]);

  useEffect(() => {
    if (focusPanel === "none") return;
    if (focusPanel === "tune") setDrawerOpen(true);
    if (focusPanel === "rescue") setRescueOpen(true);
    onFocusHandled?.();
  }, [focusPanel, onFocusHandled]);

  const jumpToGroupMatrix = useCallback((groupName: string) => {
    setFocusedGroup(groupName);
    setSurfaceView("groups");
  }, []);

  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      onToast(String(e), "error");
    } finally {
      setBusy(false);
    }
  };

  const runOrThrow = async (fn: () => Promise<void>) => {
    try {
      await fn();
    } catch (e) {
      onToast(String(e), "error");
      throw e;
    }
  };

  const withDeploy = async (label: string, needed: boolean, fn: () => Promise<void>) => {
    if (needed) {
      setDeployingLabel(label);
      setDeployProgress(null);
    }
    try {
      await fn();
    } finally {
      if (needed) {
        setDeployingLabel(null);
        setDeployProgress(null);
      }
    }
  };

  const handleInstallDaemon = () =>
    run(() =>
      withDeploy("正在部署 Concord 守护服务", true, async () => {
        const next = await installOrVerifyConcordBinary();
        onSnapshotChange(next);
        onToast(`Concord ${next.binary.version} 守护服务已就绪`, "success");
      })
    );

  const handleAccessMode = (mode: ProxyAccessMode) => {
    const needsDeploy =
      mode !== "off" &&
      (!snapshot.binary.installed ||
        !snapshot.binary.tunDaemonInstalled ||
        snapshot.binary.daemonHealth === "helper_missing");
    if (needsDeploy) {
      return run(() =>
        withDeploy("正在部署守护服务并切换接入模式", true, async () => {
          const next = await setProxyAccessMode(mode);
          onSnapshotChange(next);
          onSystemRefresh();
          onToast(next.actionMessage ?? "接入模式已切换", "success");
        })
      );
    }
    const prev = snapshot;
    onSnapshotChange({
      ...snapshot,
      accessMode: mode,
      desiredAccessMode: mode !== "off" ? mode : snapshot.desiredAccessMode,
      phase: mode === "off" ? "system_default" : "native_active",
      owner: mode === "off" ? "none" : "native",
      coreRunning: mode !== "off" ? true : snapshot.coreRunning,
    });
    void setProxyAccessMode(mode)
      .then((next) => {
        onSnapshotChange(next);
        onSystemRefresh();
      })
      .catch((e) => {
        onSnapshotChange(prev);
        onToast(String(e), "error");
      });
  };

  const handleOutbound = (mode: ProxyOutboundMode) => {
    const prev = snapshot;
    onSnapshotChange({ ...snapshot, outboundMode: mode });
    void setProxyOutboundMode(mode)
      .then((next) => {
        onSnapshotChange(next);
      })
      .catch((e) => {
        onSnapshotChange(prev);
        onToast(String(e), "error");
      });
  };

  const handleRestoreDefault = (forceResetDns = false) =>
    run(async () => {
      const rep = await restoreSystemDefaultNetwork(forceResetDns);
      setDnsConfirm(rep.requiresDnsConfirm ? rep : null);
      setRescueOpen(false);
      setDrawerOpen(false);
      onSnapshotChange();
      onSystemRefresh();
      onToast(rep.message, rep.success ? "success" : "info");
    });

  const handleResolveConflict = (keep: "native" | "verge") =>
    run(async () => {
      onSnapshotChange(await resolveEngineConflict(keep));
      onSystemRefresh();
      onToast(
        keep === "native"
          ? "已退出 Clash Verge 并由 智绘矩阵 接管"
          : "已将代理控制权留给 Clash Verge",
        "success"
      );
    });

  const handleRefreshSub = (id: string | null) =>
    run(async () => {
      setRefreshingSub(true);
      try {
        onSnapshotChange(await refreshProxySubscription(id));
        onToast("订阅节点与配额已更新", "success");
      } finally {
        setRefreshingSub(false);
      }
    });

  const handleQuickFixInline = async () => {
    setQuickFixing(true);
    try {
      const rep = await applyNetworkQuickFix();
      setQuickReport(rep);
      onSnapshotChange();
      onToast(
        rep.healthy
          ? "已执行无损一键修复，网络检查全部通过"
          : "已执行修复，部分项目仍需关注",
        rep.healthy ? "success" : "info"
      );
    } catch (e) {
      onToast(String(e), "error");
    } finally {
      setQuickFixing(false);
    }
  };

  const handleUndoInline = () =>
    run(async () => {
      onSnapshotChange(await undoLastRuleChange());
      onSystemRefresh();
      onToast("已撤销上次分流修改并无损生效", "success");
    });

  const handleTestDelay = async (target: string) => {
    await runOrThrow(async () => {
      onSnapshotChange(await testProxyGroupDelay(target));
    }).catch(() => {});
  };

  const showDaemonBadge =
    deployingLabel !== null || snapshot.binary.daemonHealth !== "online";

  return (
    <div className="space-y-3.5 pb-8 @bento:space-y-4">
      {/* Unified Single-Row FlClash Prism Sliding Pill & Global Action Header */}
      <header
        data-tauri-drag-region
        className="flex flex-wrap items-center justify-between gap-2.5 select-none @split:flex-nowrap"
      >
        <div
          ref={pillsRef}
          role="tablist"
          aria-label="代理与网络视图切换"
          data-has-indicator={hasIndicator ? "true" : "false"}
          className="vb-sliding-pills shrink-0"
        >
          <span
            aria-hidden="true"
            className="vb-sliding-indicator"
            style={indicatorStyle}
          />
          {(
            [
              { id: "cockpit", label: "主控仪舱", active: surfaceView === "cockpit", onClick: () => setSurfaceView("cockpit") },
              { id: "groups", label: "策略组与节点", active: surfaceView === "groups", onClick: () => setSurfaceView("groups") },
              { id: "subs", label: "订阅管理", active: false, onClick: () => setSubsOpen(true) },
              { id: "tune", label: "分流微调", active: false, onClick: () => setDrawerOpen(true) },
            ] as const
          ).map((p) => (
            <button
              key={p.id}
              type="button"
              role="tab"
              aria-selected={p.active}
              data-active={p.active}
              onClick={p.onClick}
              className="vb-sliding-pill-btn px-3 py-1.5 text-[12.5px] font-semibold whitespace-nowrap @bento:px-4 @bento:text-[13px]"
            >
              {p.label}
            </button>
          ))}
        </div>

        <div className="flex flex-wrap items-center justify-end gap-1.5 @bento:gap-2">
          {showDaemonBadge && (
            <DaemonStatusControl
              binary={snapshot.binary}
              deploying={deployingLabel !== null}
              progress={deployProgress}
              disabled={busy}
              onDeploy={handleInstallDaemon}
            />
          )}
          <NetworkRescuePopover
            open={rescueOpen}
            busy={busy}
            onOpenChange={(next) => {
              setRescueOpen(next);
              if (next) {
                runNetworkQuickCheck()
                  .then(setQuickReport)
                  .catch(() => {});
              }
            }}
            onRestoreDefault={() => handleRestoreDefault(false)}
            onFixed={() => onSnapshotChange()}
            onToast={onToast}
          />
          {globalRightActions}
        </div>
      </header>

      <ProxyAlertsStack
        snapshot={snapshot}
        deployingLabel={deployingLabel}
        deployProgress={deployProgress}
        dnsConfirm={dnsConfirm}
        busy={busy}
        onConfirmForceResetDns={() => handleRestoreDefault(true)}
        onDismissDnsConfirm={() => setDnsConfirm(null)}
        onResolveConflict={handleResolveConflict}
      />

      {surfaceView === "cockpit" ? (
        <>
          <PrismHeroAndSpeedRow
            snapshot={snapshot}
            telemetry={telemetry}
            busy={busy}
            onChangeAccessMode={handleAccessMode}
            onJumpToGroup={jumpToGroupMatrix}
          />

          <PrismModeControlRow
            snapshot={snapshot}
            busy={busy}
            onChangeAccessMode={handleAccessMode}
            onChangeOutboundMode={handleOutbound}
          />

          <PrismWidgetsRow
            snapshot={snapshot}
            coreMemoryMb={telemetry.overview?.coreMemoryMb ?? null}
            quickReport={quickReport}
            quickFixing={quickFixing}
            refreshingSub={refreshingSub}
            busy={busy}
            onRefreshSubscription={handleRefreshSub}
            onOpenSubscriptions={() => setSubsOpen(true)}
            onQuickFix={() => void handleQuickFixInline()}
            onOpenRescuePopover={() => setRescueOpen(true)}
            onOpenTuneDrawer={() => setDrawerOpen(true)}
            onUndoLastChange={handleUndoInline}
          />

          <PrismStreamAndQuickGroupsRow
            snapshot={snapshot}
            connections={telemetry.overview?.connections ?? []}
            activeCount={telemetry.overview?.activeCount ?? 0}
            onSelectGroupTile={jumpToGroupMatrix}
            onOpenAllGroups={() => setSurfaceView("groups")}
            onTestGroupDelay={handleTestDelay}
            onRulesUpdated={() => onSnapshotChange()}
            onToast={onToast}
          />
        </>
      ) : (
        <ProxyGroupsPanel
          groups={snapshot.groups}
          coreRunning={snapshot.coreRunning}
          busy={busy}
          initialGroup={focusedGroup}
          onSelectNode={async (group, node) => {
            const prev = snapshot;
            onSnapshotChange({
              ...snapshot,
              groups: snapshot.groups.map((g) =>
                g.name === group
                  ? { ...g, now: node ?? g.now, fixed: node }
                  : g
              ),
            });
            try {
              onSnapshotChange(await selectProxyNode(group, node));
            } catch (e) {
              onSnapshotChange(prev);
              onToast(String(e), "error");
            }
          }}
          onTestDelay={handleTestDelay}
        />
      )}

      <RoutingTuneDrawer
        open={drawerOpen}
        snapshot={snapshot}
        busy={busy}
        onClose={() => setDrawerOpen(false)}
        onSaveRules={(rules) =>
          runOrThrow(async () => {
            await saveProxyUserRules(rules);
            onSnapshotChange();
            onToast("置顶规则已热重载生效", "success");
          })
        }
        onSaveIntranet={(domains) =>
          runOrThrow(async () => {
            onSnapshotChange(await saveIntranetSuffixes(domains));
            onSystemRefresh();
            onToast("公司内网域名已生效", "success");
          })
        }
        onUndo={() =>
          runOrThrow(async () => {
            onSnapshotChange(await undoLastRuleChange());
            onSystemRefresh();
            onToast("已撤销上次修改", "success");
          })
        }
        onRestoreDefault={() => handleRestoreDefault(false)}
        onUninstallDaemon={() =>
          runOrThrow(async () => {
            onSnapshotChange(await uninstallTunDaemonService());
            onToast("已卸载 Concord 守护服务", "success");
          })
        }
        onSnapshotChange={onSnapshotChange}
        onToast={onToast}
      />

      <SubscriptionManagerDialog
        open={subsOpen}
        subscriptions={snapshot.subscriptions}
        activeSubscriptionId={snapshot.activeSubscriptionId}
        busy={busy}
        onClose={() => setSubsOpen(false)}
        onImportVerge={() => run(async () => { onSnapshotChange(await importClashVergeProfiles()); onToast("已从 Clash Verge 导入订阅", "success"); })}
        onRefreshSub={handleRefreshSub}
        onSwitchSub={(id) => run(async () => { onSnapshotChange(await switchActiveSubscription(id)); onToast("已切换订阅", "success"); })}
        onSaveSub={(input) => run(async () => { await saveProxySubscription(input); onSnapshotChange(); onToast("订阅已保存", "success"); })}
        onDeleteSub={(id) => run(async () => { await deleteProxySubscription(id); onSnapshotChange(); onToast("订阅已删除", "info"); })}
      />
    </div>
  );
}
