import { useMemo, useState } from "react";
import {
  Bot,
  ChevronRight,
  Gauge,
  Globe,
  Layers,
  Pin,
  Zap,
} from "lucide-react";
import { classifyLatencyTone, toneBadgeColors } from "../../proxyHelpers";
import type { ProxyEngineSnapshot, ProxyGroupRuntime } from "../../types";

export interface PrismQuickGroupsCardProps {
  readonly snapshot: ProxyEngineSnapshot;
  readonly onSelectGroupTile: (groupName: string) => void;
  readonly onOpenAllGroups: () => void;
  readonly onTestGroupDelay?: (groupName: string) => Promise<void>;
}

type GroupScope = "all" | "core";

function groupTileIcon(g: ProxyGroupRuntime) {
  if (g.role === "ai") return Bot;
  if (g.role === "main") return Globe;
  if (g.role === "region") return Zap;
  return Layers;
}

export function resolveGroupCardMeta(
  g: ProxyGroupRuntime,
  allGroups: readonly ProxyGroupRuntime[]
): {
  subtitle: string;
  delayMs: number | null;
  delayLabel: string;
  delayTone: "ok" | "warn" | "err" | "muted";
} {
  const now = g.now ?? g.members[0]?.name ?? "待选择";
  const childGrp = allGroups.find((x) => x.name === now);
  const member =
    childGrp?.members.find((m) => m.name === childGrp.now) ??
    g.members.find((m) => m.name === now);
  const delayMs = member?.delayMs ?? null;
  const lat = classifyLatencyTone(delayMs);
  const subtitle = childGrp?.now ? `${now} → ${childGrp.now}` : now;
  return {
    subtitle,
    delayMs,
    delayLabel: delayMs == null ? "待测" : lat.label,
    delayTone: lat.tone,
  };
}

export function PrismQuickGroupsCard({
  snapshot,
  onSelectGroupTile,
  onOpenAllGroups,
  onTestGroupDelay,
}: PrismQuickGroupsCardProps) {
  const [groupScope, setGroupScope] = useState<GroupScope>("all");
  const [probingQuick, setProbingQuick] = useState(false);

  const orderedGroups = useMemo(() => {
    const primary = snapshot.groups.filter((g) => g.role !== "service");
    const services = snapshot.groups.filter((g) => g.role === "service");
    return groupScope === "core" && primary.length > 0
      ? primary
      : [...primary, ...services];
  }, [snapshot.groups, groupScope]);

  const hasServiceGroups = useMemo(
    () => snapshot.groups.some((g) => g.role === "service"),
    [snapshot.groups]
  );

  const handleQuickProbe = async () => {
    if (!onTestGroupDelay || probingQuick || !snapshot.coreRunning) return;
    const target = snapshot.mainGroupName || snapshot.groups[0]?.name;
    if (!target) return;
    setProbingQuick(true);
    try {
      await onTestGroupDelay(target);
      if (
        snapshot.aiGroupName &&
        snapshot.aiGroupName !== target &&
        snapshot.groups.some((g) => g.name === snapshot.aiGroupName)
      ) {
        await onTestGroupDelay(snapshot.aiGroupName);
      }
    } finally {
      setProbingQuick(false);
    }
  };

  return (
    <div className="vb-prism-card @container flex h-[364px] min-w-0 flex-col gap-2.5 p-4 @split:col-span-5 @bento:h-[372px]">
      <div className="flex h-8 shrink-0 items-center justify-between gap-2 select-none">
        <div className="flex min-w-0 items-center gap-2">
          <Layers aria-hidden="true" className="h-4 w-4 shrink-0" style={{ color: "var(--accent)" }} />
          <span className="truncate text-[13px] font-semibold" style={{ color: "var(--text-primary)" }}>
            策略组速切
          </span>
          <span
            className="vb-prism-block rounded-full px-2 py-0.5 font-mono text-[11px] tabular-nums"
            style={{ color: "var(--text-secondary)" }}
          >
            {orderedGroups.length}/{snapshot.groups.length}
          </span>
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          {hasServiceGroups && (
            <div role="group" aria-label="策略组展示范围" className="vb-m3-group h-7">
              <button
                type="button"
                data-active={groupScope === "all"}
                onClick={() => setGroupScope("all")}
                className="vb-m3-seg px-2 text-[11px] font-semibold"
              >
                全部
              </button>
              <button
                type="button"
                data-active={groupScope === "core"}
                onClick={() => setGroupScope("core")}
                className="vb-m3-seg px-2 text-[11px] font-semibold"
              >
                核心
              </button>
            </div>
          )}
          {onTestGroupDelay && (
            <button
              type="button"
              disabled={!snapshot.coreRunning || probingQuick}
              onClick={() => void handleQuickProbe()}
              aria-label="并发测速主出口与 AI 策略组"
              className="vb-elastic inline-flex h-7 items-center gap-1 rounded-full px-2.5 text-[11px] font-semibold disabled:opacity-45"
              style={{
                backgroundColor: "var(--accent-soft)",
                color: "var(--accent-text)",
              }}
            >
              {probingQuick ? (
                <Gauge aria-hidden="true" className="h-3 w-3 prism-busy-pulse" />
              ) : (
                <Zap aria-hidden="true" className="h-3 w-3" />
              )}
              测速
            </button>
          )}
          <button
            type="button"
            onClick={onOpenAllGroups}
            aria-label="打开完整策略组与节点矩阵"
            className="vb-elastic vb-prism-block flex h-7 items-center gap-0.5 rounded-full px-2.5 text-[11px] font-medium"
            style={{ color: "var(--text-secondary)" }}
          >
            节点矩阵
            <ChevronRight aria-hidden="true" className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto pr-0.5">
        {orderedGroups.length === 0 ? (
          <div
            className="flex h-full items-center justify-center text-xs"
            style={{ color: "var(--text-muted)" }}
          >
            导入或刷新订阅后自动呈现策略组磁贴
          </div>
        ) : (
          <div className="grid auto-rows-max grid-cols-2 content-start gap-2 @xl:grid-cols-3">
            {orderedGroups.map((grp) => {
              const Icon = groupTileIcon(grp);
              const highlight = grp.role === "ai";
              const meta = resolveGroupCardMeta(grp, snapshot.groups);
              const badge = toneBadgeColors(meta.delayTone);
              return (
                <button
                  key={grp.name}
                  type="button"
                  onClick={() => onSelectGroupTile(grp.name)}
                  className="vb-elastic flex h-[56px] min-w-0 items-center justify-between gap-2 rounded-[13px] px-2.5 py-2 text-left transition-colors"
                  style={{
                    backgroundColor: highlight ? "var(--accent-soft)" : "var(--prism-block)",
                  }}
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <span
                      className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg"
                      style={
                        highlight
                          ? {
                              backgroundColor: "var(--accent)",
                              color: "var(--accent-on)",
                            }
                          : {
                              backgroundColor: "var(--prism-inset)",
                              color: "var(--text-secondary)",
                            }
                      }
                    >
                      <Icon aria-hidden="true" className="h-3.5 w-3.5" />
                    </span>
                    <div className="flex min-w-0 flex-col">
                      <span
                        className="flex items-center gap-1 truncate text-[12px] leading-tight font-semibold"
                        style={{
                          color: highlight ? "var(--accent-text)" : "var(--text-primary)",
                        }}
                      >
                        <span className="truncate">{grp.name}</span>
                        {grp.fixed && (
                          <Pin
                            aria-label="已固定节点"
                            className="h-2.5 w-2.5 shrink-0"
                            style={{ color: "var(--accent)" }}
                          />
                        )}
                      </span>
                      <span
                        className="mt-0.5 truncate text-[10.5px] leading-tight"
                        style={{
                          color: highlight ? "var(--accent-text)" : "var(--text-muted)",
                        }}
                      >
                        {meta.subtitle}
                      </span>
                    </div>
                  </div>
                  <span
                    className="shrink-0 rounded-md px-1.5 py-0.5 font-mono text-[10.5px] font-semibold tabular-nums"
                    style={{
                      backgroundColor: badge.bg,
                      color: badge.fg,
                    }}
                  >
                    {meta.delayLabel}
                  </span>
                </button>
              );
            })}
          </div>
        )}
      </div>

      <div
        className="flex h-6 shrink-0 items-center justify-between border-t pt-1.5 text-[11px]"
        style={{ borderColor: "var(--border-subtle)", color: "var(--text-muted)" }}
      >
        <span className="truncate">点击任意策略组直达对应节点切换面板</span>
        <span className="shrink-0 font-mono tabular-nums">
          共 {snapshot.groups.length} 组
        </span>
      </div>
    </div>
  );
}
