import { useEffect, useMemo, useState } from "react";
import {
  ArrowUpDown,
  Check,
  ChevronDown,
  Gauge,
  Pin,
  PinOff,
  Search,
  Zap,
} from "lucide-react";
import {
  groupTypeLabel,
  isAutoFailoverGroup,
  nodeLatencyTone,
  splitGroupsForPills,
  toneBadgeColors,
} from "../../proxyHelpers";
import type { ProxyGroupRuntime, ProxyNodeItem } from "../../types";

export interface ProxyGroupsPanelProps {
  readonly groups: readonly ProxyGroupRuntime[];
  readonly coreRunning: boolean;
  readonly busy: boolean;
  readonly initialGroup?: string;
  readonly onSelectNode: (group: string, node: string | null) => Promise<void>;
  readonly onTestDelay: (group: string) => Promise<void>;
}

const ROLE_HINT: Record<string, string> = {
  main: "默认",
  ai: "AI",
  region: "自动",
  service: "服务",
};

function GroupPill({
  group,
  active,
  onClick,
}: {
  readonly group: ProxyGroupRuntime;
  readonly active: boolean;
  readonly onClick: () => void;
}) {
  return (
    <button
      type="button"
      role="tab"
      aria-selected={active}
      onClick={onClick}
      data-active={active}
      className="vb-group-pill inline-flex h-8 shrink-0 items-center gap-1.5 rounded-full px-3.5 text-xs font-semibold whitespace-nowrap"
    >
      <span className="truncate">{group.name}</span>
      <span className="text-[10px] opacity-75">{ROLE_HINT[group.role] ?? ""}</span>
    </button>
  );
}

function PrismNodeCard({
  node,
  isCurrent,
  isFixed,
  failover,
  disabled,
  testingNode,
  onSelect,
  onTestNode,
}: {
  readonly node: ProxyNodeItem;
  readonly isCurrent: boolean;
  readonly isFixed: boolean;
  readonly failover: boolean;
  readonly disabled: boolean;
  readonly testingNode: boolean;
  readonly onSelect: () => void;
  readonly onTestNode: () => void;
}) {
  const lat = nodeLatencyTone(node);
  const colors = toneBadgeColors(lat.tone === "muted" ? "muted" : lat.tone);
  return (
    <div
      data-current={isCurrent}
      className="vb-node-card flex min-w-0 flex-col justify-between gap-2.5 p-3.5 text-left"
    >
      <button
        type="button"
        disabled={disabled}
        onClick={onSelect}
        aria-pressed={isCurrent}
        className="flex min-w-0 items-center justify-between gap-2 text-left disabled:cursor-default"
      >
        <span
          className="truncate text-[13px] font-semibold"
          style={{ color: "var(--text-primary)" }}
        >
          {node.name}
        </span>
        {failover ? (
          <span
            aria-label={isFixed ? "已图钉固定" : "自动故障转移候选"}
            className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full transition-transform duration-200"
            style={
              isFixed
                ? {
                    backgroundColor: "var(--accent)",
                    color: "var(--accent-btn-text)",
                    transform: "rotate(-25deg)",
                  }
                : {
                    backgroundColor: "var(--prism-inset)",
                    color: "var(--text-muted)",
                    opacity: 0.72,
                  }
            }
          >
            <Pin aria-hidden="true" className="h-3 w-3" />
          </span>
        ) : (
          isCurrent && (
            <span
              className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full"
              style={{
                backgroundColor: "var(--accent)",
                color: "var(--accent-btn-text)",
              }}
            >
              <Check aria-hidden="true" className="h-3 w-3" />
            </span>
          )
        )}
      </button>

      <div className="flex items-center justify-between gap-2">
        <button
          type="button"
          disabled={disabled}
          onClick={onSelect}
          className="rounded-lg px-2 py-0.5 font-mono text-[10.5px] disabled:cursor-default"
          style={{
            backgroundColor: "var(--prism-card)",
            color: "var(--text-secondary)",
          }}
        >
          {node.isGroup ? "策略组" : node.kind || "节点"}
        </button>
        <button
          type="button"
          disabled={disabled || testingNode}
          onClick={onTestNode}
          aria-label={`测速 ${node.name}`}
          className="vb-elastic inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 font-mono text-[11px] font-semibold tabular-nums disabled:opacity-60"
          style={{ backgroundColor: colors.bg, color: colors.fg }}
        >
          {testingNode ? (
            <>
              <Gauge aria-hidden="true" className="h-2.5 w-2.5 prism-busy-pulse" />
              测速
            </>
          ) : (
            lat.label
          )}
        </button>
      </div>
    </div>
  );
}

/** FlClash Prism Strategy Groups Strip + Search / Delay Sort + Concentric Node Matrix. */
export function ProxyGroupsPanel({
  groups,
  coreRunning,
  busy,
  initialGroup,
  onSelectNode,
  onTestDelay,
}: ProxyGroupsPanelProps) {
  const { primary, services } = useMemo(() => splitGroupsForPills(groups), [groups]);
  const [selected, setSelected] = useState<string>(() => initialGroup || groups[0]?.name || "");
  const [showServices, setShowServices] = useState(false);
  const [query, setQuery] = useState("");
  const [sortByDelay, setSortByDelay] = useState(false);
  const [testing, setTesting] = useState(false);
  const [testingNode, setTestingNode] = useState<string | null>(null);
  const [pending, setPending] = useState<string | null>(null);

  useEffect(() => {
    if (initialGroup && groups.some((g) => g.name === initialGroup)) {
      setSelected(initialGroup);
      if (services.some((s) => s.name === initialGroup)) {
        setShowServices(true);
      }
    }
  }, [initialGroup, groups, services]);

  useEffect(() => {
    if (!groups.some((g) => g.name === selected)) {
      setSelected(groups[0]?.name ?? "");
    }
  }, [groups, selected]);

  const group = groups.find((g) => g.name === selected) ?? null;
  const failover = group ? isAutoFailoverGroup(group) : false;
  const selectLocked = busy || pending !== null || !coreRunning;
  const testLocked = busy || testing || !coreRunning;

  const visibleMembers = useMemo(() => {
    if (!group) return [];
    const q = query.trim().toLowerCase();
    let list = q
      ? group.members.filter((m) => m.name.toLowerCase().includes(q))
      : [...group.members];
    if (sortByDelay) {
      list = [...list].sort((a, b) => {
        const da = a.delayMs && a.delayMs > 0 ? a.delayMs : 999_999;
        const db = b.delayMs && b.delayMs > 0 ? b.delayMs : 999_999;
        return da - db;
      });
    }
    return list;
  }, [group, query, sortByDelay]);

  const handleSelect = async (node: string) => {
    if (!group || selectLocked) return;
    const unpin = failover && group.fixed === node;
    setPending(node);
    try {
      await onSelectNode(group.name, unpin ? null : node);
    } finally {
      setPending(null);
    }
  };

  const handleTest = async () => {
    if (!group || testLocked) return;
    setTesting(true);
    try {
      await onTestDelay(group.name);
    } finally {
      setTesting(false);
    }
  };

  const handleTestSingleNode = async (nodeName: string) => {
    if (!coreRunning || testingNode !== null) return;
    setTestingNode(nodeName);
    try {
      await onTestDelay(nodeName);
    } finally {
      setTestingNode(null);
    }
  };

  if (groups.length === 0) {
    return (
      <section
        className="vb-prism-card px-6 py-10 text-center text-xs"
        style={{ color: "var(--text-muted)" }}
      >
        添加订阅并开启代理后，此处呈现订阅原生策略组与节点矩阵。
      </section>
    );
  }

  return (
    <div className="space-y-3.5">
      {/* Top Group Pill Bar + Search / Sort / Batch Speedtest */}
      <section className="vb-prism-card vb-stagger-1 space-y-2.5 px-4 py-3.5">
        <div className="flex flex-wrap items-center justify-between gap-2.5">
          <div role="tablist" aria-label="策略组" className="flex flex-wrap items-center gap-1.5">
            {primary.map((g) => (
              <GroupPill
                key={g.name}
                group={g}
                active={g.name === selected}
                onClick={() => setSelected(g.name)}
              />
            ))}
            {services.length > 0 && (
              <button
                type="button"
                aria-expanded={showServices}
                onClick={() => setShowServices((v) => !v)}
                className="vb-elastic vb-prism-block inline-flex h-8 items-center gap-1 rounded-full px-3 text-xs font-medium"
                style={{ color: "var(--text-secondary)" }}
              >
                更多服务组 {services.length}
                <ChevronDown
                  aria-hidden="true"
                  className="h-3.5 w-3.5 transition-transform duration-200"
                  style={{ transform: showServices ? "rotate(180deg)" : "none" }}
                />
              </button>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <div className="vb-prism-block flex h-8 w-44 items-center gap-1.5 rounded-full px-3">
              <Search aria-hidden="true" className="h-3.5 w-3.5 shrink-0" style={{ color: "var(--text-muted)" }} />
              <input
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="筛选节点或地区…"
                aria-label="筛选节点或地区"
                className="w-full border-0 bg-transparent p-0 text-xs outline-none"
                style={{ color: "var(--text-primary)" }}
              />
            </div>

            <button
              type="button"
              aria-pressed={sortByDelay}
              onClick={() => setSortByDelay((v) => !v)}
              aria-label="按延迟升序排列"
              className="vb-elastic flex h-8 w-8 items-center justify-center rounded-full"
              style={{
                backgroundColor: sortByDelay ? "var(--accent-soft)" : "var(--prism-block)",
                color: sortByDelay ? "var(--accent-text)" : "var(--text-secondary)",
              }}
            >
              <ArrowUpDown aria-hidden="true" className="h-3.5 w-3.5" />
            </button>

            <button
              type="button"
              disabled={testLocked}
              onClick={handleTest}
              className="vb-elastic inline-flex h-8 items-center gap-1.5 rounded-full px-3.5 text-xs font-semibold disabled:opacity-50"
              style={{
                backgroundColor: "var(--accent-soft)",
                color: "var(--accent-text)",
              }}
            >
              {testing ? (
                <Gauge aria-hidden="true" className="h-3.5 w-3.5 prism-busy-pulse" />
              ) : (
                <Zap aria-hidden="true" className="h-3.5 w-3.5" />
              )}
              {testing ? "并发测速中…" : "极速测速"}
            </button>
          </div>
        </div>

        {showServices && (
          <div className="vb-fade-in flex flex-wrap gap-1.5 pt-1">
            {services.map((g) => (
              <GroupPill
                key={g.name}
                group={g}
                active={g.name === selected}
                onClick={() => setSelected(g.name)}
              />
            ))}
          </div>
        )}
      </section>

      {group && (
        <>
          {/* Active Group Resolution Pill Banner */}
          <section className="vb-prism-card vb-stagger-2 flex flex-wrap items-center justify-between gap-3 rounded-full px-5 py-2.5">
            <div className="flex min-w-0 flex-wrap items-center gap-2.5 text-xs">
              <span className="text-[13px] font-semibold" style={{ color: "var(--text-primary)" }}>
                {group.name}
              </span>
              <span
                className="vb-prism-block rounded-full px-2.5 py-0.5 text-[11px]"
                style={{ color: "var(--text-secondary)" }}
              >
                {groupTypeLabel(group)}
              </span>
              <span
                className="rounded-full px-3 py-0.5 font-medium tabular-nums"
                style={{ backgroundColor: "var(--ok-bg)", color: "var(--ok-text)" }}
              >
                当前：{group.now ?? "—"}
              </span>
              {failover && group.fixed && (
                <button
                  type="button"
                  disabled={selectLocked}
                  onClick={() => onSelectNode(group.name, null)}
                  className="vb-elastic vb-prism-block inline-flex h-6 items-center gap-1 rounded-full px-2.5 text-[11px] font-medium disabled:opacity-50"
                  style={{ color: "var(--accent-text)" }}
                >
                  <PinOff aria-hidden="true" className="h-3 w-3" />
                  取消图钉固定
                </button>
              )}
            </div>
            <div className="flex items-center gap-3 text-[11px]" style={{ color: "var(--text-muted)" }}>
              <span className="inline-flex items-center gap-1">
                <span className="inline-block h-2 w-2 rounded-full" style={{ backgroundColor: "var(--ok-icon)" }} />
                &lt; 600 ms 畅通
              </span>
              <span className="inline-flex items-center gap-1">
                <span className="inline-block h-2 w-2 rounded-full" style={{ backgroundColor: "var(--warn-icon)" }} />
                ≥ 600 ms 拥塞
              </span>
            </div>
          </section>

          {/* Concentric 4-Column Node Matrix */}
          <section className="vb-prism-card vb-stagger-3 space-y-3 p-5">
            {failover && (
              <p className="text-xs" style={{ color: "var(--text-muted)" }}>
                自动故障转移组：默认选用首个可用节点；点击节点名称即图钉固定偏好节点（失联自动回落），点击右下角延迟标签可单节点复测。
              </p>
            )}
            <div className="grid grid-cols-1 gap-2.5 @md:grid-cols-2 @3xl:grid-cols-3 @bento:grid-cols-4">
              {visibleMembers.map((m) => (
                <PrismNodeCard
                  key={m.name}
                  node={m}
                  isCurrent={group.now === m.name}
                  isFixed={failover && group.fixed === m.name}
                  failover={failover}
                  disabled={selectLocked}
                  testingNode={testingNode === m.name}
                  onSelect={() => handleSelect(m.name)}
                  onTestNode={() => void handleTestSingleNode(m.name)}
                />
              ))}
            </div>
            {!coreRunning && (
              <p className="text-xs" style={{ color: "var(--text-muted)" }}>
                代理内核当前处于关闭待命状态，点击开启代理后即可切换节点与并发测速。
              </p>
            )}
          </section>
        </>
      )}
    </div>
  );
}
