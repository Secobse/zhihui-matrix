import { useMemo, useState } from "react";
import { X } from "lucide-react";
import {
  closeSingleProxyConnection,
  saveProxyUserRules,
  type LiveConnectionItem,
} from "../../proxyApi";
import { formatTrafficBytes, normalizeRuleDomain } from "../../proxyHelpers";
import type {
  ProxyEngineSnapshot,
  ProxyUserRule,
  UserRuleTarget,
} from "../../types";
import {
  PrismQuickGroupsCard,
  resolveGroupCardMeta,
} from "./PrismQuickGroupsCard";

export { resolveGroupCardMeta };

export interface PrismStreamAndQuickGroupsRowProps {
  readonly snapshot: ProxyEngineSnapshot;
  readonly connections: readonly LiveConnectionItem[];
  readonly activeCount: number;
  readonly onSelectGroupTile: (groupName: string) => void;
  readonly onOpenAllGroups: () => void;
  readonly onTestGroupDelay?: (groupName: string) => Promise<void>;
  readonly onRulesUpdated: () => void;
  readonly onToast: (message: string, type?: "success" | "error" | "info") => void;
}

type StreamFilter = "all" | "ai" | "main" | "direct";

export function PrismStreamAndQuickGroupsRow({
  snapshot,
  connections,
  activeCount,
  onSelectGroupTile,
  onOpenAllGroups,
  onTestGroupDelay,
  onRulesUpdated,
  onToast,
}: PrismStreamAndQuickGroupsRowProps) {
  const [filter, setFilter] = useState<StreamFilter>("all");
  const [actingId, setActingId] = useState<string | null>(null);

  const tcpCount = useMemo(
    () => connections.filter((c) => c.network.toLowerCase() === "tcp").length,
    [connections]
  );
  const udpCount = Math.max(0, connections.length - tcpCount);

  const filteredConnections = useMemo(() => {
    const list =
      filter === "all"
        ? connections
        : connections.filter((c) => c.channelTag === filter);
    return list.slice(0, 32);
  }, [connections, filter]);

  const handleQuickRoute = async (
    conn: LiveConnectionItem,
    target: UserRuleTarget,
    label: string
  ) => {
    const domain = normalizeRuleDomain(conn.host);
    if (!domain) {
      onToast("纯 IP 连接请在「分流微调」中按网段添加规则", "info");
      return;
    }
    setActingId(conn.id);
    try {
      const idx = snapshot.userRules.findIndex(
        (r) =>
          r.kind === "DOMAIN-SUFFIX" &&
          r.payload.toLowerCase() === domain.toLowerCase()
      );
      const next: ProxyUserRule[] =
        idx >= 0
          ? snapshot.userRules.map((r, i) =>
              i === idx ? { ...r, target, enabled: true } : r
            )
          : [
              {
                id: `ur_${Date.now()}`,
                kind: "DOMAIN-SUFFIX",
                payload: domain,
                target,
                enabled: true,
                note: "",
              },
              ...snapshot.userRules,
            ];
      await saveProxyUserRules(next);
      onRulesUpdated();
      onToast(`已将 ${domain} 设为${label}`, "success");
    } catch (e) {
      onToast(String(e), "error");
    } finally {
      setActingId(null);
    }
  };

  const handleCloseConn = async (id: string) => {
    setActingId(id);
    try {
      await closeSingleProxyConnection(id);
    } catch (e) {
      onToast(String(e), "error");
    } finally {
      setActingId(null);
    }
  };

  return (
    <section className="vb-stagger-4 grid grid-cols-1 items-stretch gap-3.5 @split:grid-cols-12 @bento:gap-4">
      {/* Left 7 cols: Height-locked Live Connections Stream Card */}
      <div className="vb-prism-card flex h-[364px] min-w-0 flex-col gap-2.5 p-4 @split:col-span-7 @bento:h-[372px]">
        <div className="flex h-8 shrink-0 items-center justify-between gap-2 select-none">
          <div role="group" aria-label="按通道筛选活跃连接" className="vb-m3-group h-8">
            {(
              [
                { id: "all", label: "活跃连接", count: activeCount },
                { id: "ai", label: "AI 出口", count: null },
                { id: "main", label: "默认代理", count: null },
                { id: "direct", label: "直连", count: null },
              ] as const
            ).map((tab) => {
              const active = filter === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  data-active={active}
                  onClick={() => setFilter(tab.id)}
                  className="vb-m3-seg flex items-center gap-1.5 px-2.5 py-1 text-xs font-semibold"
                >
                  {tab.count !== null && (
                    <span className="font-mono tabular-nums">{tab.count}</span>
                  )}
                  <span>{tab.label}</span>
                </button>
              );
            })}
          </div>

          <div className="hidden items-center gap-1.5 sm:flex">
            <span
              className="vb-prism-block rounded-lg px-2 py-1 font-mono text-[11px] tabular-nums"
              style={{ color: "var(--text-secondary)" }}
            >
              TCP {tcpCount}
            </span>
            <span
              className="vb-prism-block rounded-lg px-2 py-1 font-mono text-[11px] tabular-nums"
              style={{ color: "var(--text-secondary)" }}
            >
              UDP {udpCount}
            </span>
          </div>
        </div>

        <div
          className="vb-prism-block grid shrink-0 grid-cols-12 gap-2 rounded-xl px-3 py-1.5 text-[11px] font-medium select-none"
          style={{ color: "var(--text-muted)" }}
        >
          <span className="col-span-3">来源进程</span>
          <span className="col-span-4">目标主机</span>
          <span className="col-span-2">命中规则</span>
          <span className="col-span-2">实际出口</span>
          <span className="col-span-1 text-right">流量</span>
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto pr-0.5">
          {filteredConnections.length === 0 ? (
            <div
              className="flex h-full items-center justify-center text-xs"
              style={{ color: "var(--text-muted)" }}
            >
              {snapshot.coreRunning
                ? "当前筛选条件下暂无活跃连接"
                : "开启代理后，此处实时展示进程与分流出口轨迹"}
            </div>
          ) : (
            <div className="flex flex-col gap-0.5">
              {filteredConnections.map((conn, idx) => {
                const proc = conn.process || "系统流量";
                const monogram = proc.trim().slice(0, 1).toUpperCase() || "S";
                const targetHost = `${conn.host || conn.destinationIp}:${conn.destinationPort}`;
                const totalBytes = conn.uploadBytes + conn.downloadBytes;
                const isAi = conn.channelTag === "ai";
                const isDirect = conn.channelTag === "direct";
                const canRoute = Boolean(normalizeRuleDomain(conn.host));
                const rowZebra = idx % 2 === 1;

                return (
                  <div
                    key={conn.id}
                    className="group grid grid-cols-12 items-center gap-2 rounded-[10px] px-3 py-1.5 text-xs transition-colors"
                    style={{
                      backgroundColor: rowZebra ? "var(--prism-block)" : "transparent",
                    }}
                  >
                    <div className="col-span-3 flex min-w-0 items-center gap-2">
                      <span
                        className="flex h-5 w-5 shrink-0 items-center justify-center rounded-md font-mono text-[10.5px] font-bold"
                        style={{
                          backgroundColor: isAi
                            ? "var(--accent-soft)"
                            : isDirect
                              ? "var(--ok-bg)"
                              : "var(--prism-inset)",
                          color: isAi
                            ? "var(--accent-text)"
                            : isDirect
                              ? "var(--ok-text)"
                              : "var(--text-primary)",
                        }}
                      >
                        {monogram}
                      </span>
                      <span
                        className="truncate font-medium"
                        style={{ color: "var(--text-primary)" }}
                      >
                        {proc}
                      </span>
                    </div>

                    <span
                      className="col-span-4 truncate font-mono text-[11px] tabular-nums"
                      style={{ color: "var(--text-primary)" }}
                    >
                      {targetHost}
                    </span>

                    <span
                      className="col-span-2 truncate text-[11px]"
                      style={{ color: isDirect ? "var(--ok-text)" : "var(--text-secondary)" }}
                    >
                      {conn.rulePayload ? `${conn.rule} · ${conn.rulePayload}` : conn.rule}
                    </span>

                    <span
                      className="col-span-2 truncate text-[11px] font-medium"
                      style={{
                        color: isAi
                          ? "var(--accent-text)"
                          : isDirect
                            ? "var(--text-muted)"
                            : "var(--text-secondary)",
                      }}
                    >
                      {conn.chainSummary}
                    </span>

                    <div className="col-span-1 flex items-center justify-end">
                      <span
                        className="font-mono text-[11px] tabular-nums group-hover:hidden"
                        style={{ color: "var(--text-primary)" }}
                      >
                        {formatTrafficBytes(totalBytes)}
                      </span>
                      <div className="hidden items-center gap-1 group-hover:flex">
                        {canRoute && (
                          <button
                            type="button"
                            disabled={actingId === conn.id}
                            onClick={() => handleQuickRoute(conn, "AI", "走 AI 出口")}
                            className="rounded px-1 py-0.5 text-[10px] font-semibold"
                            style={{
                              backgroundColor: "var(--accent-soft)",
                              color: "var(--accent-text)",
                            }}
                          >
                            AI
                          </button>
                        )}
                        <button
                          type="button"
                          disabled={actingId === conn.id}
                          onClick={() => handleCloseConn(conn.id)}
                          aria-label="断开此连接"
                          className="rounded p-0.5"
                          style={{ color: "var(--err-text)" }}
                        >
                          <X aria-hidden="true" className="h-3 w-3" />
                        </button>
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div
          className="flex h-6 shrink-0 items-center justify-between border-t pt-1.5 text-[11px]"
          style={{ borderColor: "var(--border-subtle)", color: "var(--text-muted)" }}
        >
          <span className="truncate">实时连接轨迹 · 悬停行可快速分流至 AI 出口或断开连接</span>
          <span className="shrink-0 font-mono tabular-nums">
            显示 {filteredConnections.length} / {activeCount}
          </span>
        </div>
      </div>

      {/* Right 5 cols: Height-locked Compact Multi-Column Strategy Group Quick Switcher */}
      <PrismQuickGroupsCard
        snapshot={snapshot}
        onSelectGroupTile={onSelectGroupTile}
        onOpenAllGroups={onOpenAllGroups}
        onTestGroupDelay={onTestGroupDelay}
      />
    </section>
  );
}
