import { useEffect, useMemo, useState } from "react";
import { ListFilter, Plus, Trash2 } from "lucide-react";
import type { ProxyUserRule, UserRuleKind, UserRuleTarget } from "../../types";
import { ConfirmButton } from "../ui/ConfirmButton";
import { ChronoSelect } from "../ui/Select";

export interface UserRulesEditorProps {
  readonly rules: readonly ProxyUserRule[];
  /** Policy groups that can be used as a rule target (subscription groups + `🤖 AI`). */
  readonly groupNames: readonly string[];
  readonly busy: boolean;
  readonly onSaveRules: (next: ProxyUserRule[]) => Promise<void>;
}

const RULE_KINDS: { id: UserRuleKind; label: string; placeholder: string }[] = [
  { id: "DOMAIN-SUFFIX", label: "域名后缀", placeholder: "example.com" },
  { id: "DOMAIN", label: "精确域名", placeholder: "api.example.com" },
  { id: "DOMAIN-KEYWORD", label: "域名关键词", placeholder: "example" },
  { id: "IP-CIDR", label: "IP 网段", placeholder: "10.20.0.0/16" },
  { id: "PROCESS-NAME", label: "进程名称", placeholder: "Docker" },
];

const BASE_TARGETS: { value: string; label: string }[] = [
  { value: "DIRECT", label: "直连" },
  { value: "MAIN", label: "默认代理" },
  { value: "AI", label: "AI 出口" },
  { value: "REJECT", label: "拦截" },
];

const AI_GROUP_NAME = "🤖 AI";

/** Top-priority override rules. Built-in AI / intranet / Tailscale rules stay hidden and always apply. */
export function UserRulesEditor({
  rules,
  groupNames,
  busy,
  onSaveRules,
}: UserRulesEditorProps) {
  const [items, setItems] = useState<ProxyUserRule[]>(() => [...rules]);
  const [submitting, setSubmitting] = useState(false);
  const [kind, setKind] = useState<UserRuleKind>("DOMAIN-SUFFIX");
  const [payload, setPayload] = useState("");
  const [target, setTarget] = useState<UserRuleTarget>("MAIN");

  useEffect(() => setItems([...rules]), [rules]);

  const targetOptions = useMemo(() => {
    const extra = groupNames
      .filter((g) => g !== AI_GROUP_NAME)
      .map((g) => ({ value: g, label: g }));
    const known = new Set([...BASE_TARGETS, ...extra].map((t) => t.value));
    const orphan = items
      .map((r) => r.target)
      .filter((t) => !known.has(t))
      .map((t) => ({ value: t, label: `${t}（已失效，按默认代理）` }));
    return [...BASE_TARGETS, ...extra, ...orphan];
  }, [groupNames, items]);

  const locked = busy || submitting;
  const kindMeta = RULE_KINDS.find((k) => k.id === kind) ?? RULE_KINDS[0];

  const commit = async (next: ProxyUserRule[]) => {
    const prev = items;
    setItems(next);
    setSubmitting(true);
    try {
      await onSaveRules(next);
    } catch {
      setItems(prev);
    } finally {
      setSubmitting(false);
    }
  };

  const handleAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    const clean = payload.trim();
    if (!clean || locked) return;
    const idx = items.findIndex(
      (r) => r.kind === kind && r.payload.toLowerCase() === clean.toLowerCase()
    );
    const next =
      idx >= 0
        ? items.map((r, i) => (i === idx ? { ...r, target, enabled: true } : r))
        : [
            { id: `ur_${Date.now()}`, kind, payload: clean, target, enabled: true, note: "" },
            ...items,
          ];
    setPayload("");
    await commit(next);
  };

  return (
    <section className="space-y-2.5">
      <header className="flex items-center justify-between gap-2">
        <h4
          id="user-rules-heading"
          className="flex items-center gap-1.5 text-xs font-semibold"
          style={{ color: "var(--text-primary)" }}
        >
          <ListFilter aria-hidden="true" className="h-3.5 w-3.5" style={{ color: "var(--accent)" }} />
          置顶规则
        </h4>
        <span className="text-[10.5px] tabular-nums" style={{ color: "var(--text-faint)" }}>
          {submitting ? "正在生效…" : `${items.length} 条 · 优先于订阅规则`}
        </span>
      </header>

      <form
        aria-labelledby="user-rules-heading"
        onSubmit={handleAdd}
        className="grid grid-cols-[7.5rem_1fr] gap-1.5"
      >
        <ChronoSelect
          ariaLabel="规则类型"
          value={kind}
          options={RULE_KINDS.map((k) => ({ value: k.id, label: k.label }))}
          onChange={(v) => setKind(v as UserRuleKind)}
          className="w-full"
        />
        <input
          type="text"
          aria-label="匹配值"
          value={payload}
          onChange={(e) => setPayload(e.target.value)}
          autoCorrect="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder={kindMeta.placeholder}
          className="vb-input h-8 min-w-0 rounded-lg px-3 font-mono text-xs"
        />
        <ChronoSelect
          ariaLabel="出口"
          value={target}
          options={targetOptions}
          onChange={(v) => setTarget(v)}
          className="w-full"
        />
        <button
          type="submit"
          disabled={locked || !payload.trim()}
          className="vb-btn-primary inline-flex h-8 items-center justify-center gap-1 rounded-lg text-xs font-semibold disabled:opacity-50"
        >
          <Plus aria-hidden="true" className="h-3.5 w-3.5" />
          添加规则
        </button>
      </form>

      {items.length === 0 ? (
        <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          AI 工具、公司内网与 Tailscale 已自动处理；只有个别网站需要单独指定出口时再添加。
        </p>
      ) : (
        <ul
          className="space-y-1 overflow-hidden rounded-2xl p-1"
          style={{ backgroundColor: "var(--prism-surface-block)" }}
        >
          {items.map((r) => (
            <li
              key={r.id}
              className="vb-fade-in flex items-center gap-2 px-3 py-2"
              style={{ opacity: r.enabled ? 1 : 0.55 }}
            >
              <input
                type="checkbox"
                className="vb-switch"
                checked={r.enabled}
                disabled={locked}
                onChange={() =>
                  commit(items.map((x) => (x.id === r.id ? { ...x, enabled: !x.enabled } : x)))
                }
                aria-label={`启用规则 ${r.payload}`}
              />
              <div className="min-w-0 flex-1">
                <div
                  className="truncate font-mono text-[11.5px] font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  {r.payload}
                </div>
                <div className="text-[10px]" style={{ color: "var(--text-faint)" }}>
                  {RULE_KINDS.find((k) => k.id === r.kind)?.label ?? r.kind}
                </div>
              </div>
              <ChronoSelect
                ariaLabel={`规则 ${r.payload} 的出口`}
                value={r.target}
                disabled={locked}
                options={targetOptions}
                onChange={(v) =>
                  commit(items.map((x) => (x.id === r.id ? { ...x, target: v } : x)))
                }
                className="w-32"
              />
              <ConfirmButton
                size="sm"
                disabled={locked}
                ariaLabel={`删除规则 ${r.payload}`}
                confirmLabel="删除"
                onConfirm={() => commit(items.filter((x) => x.id !== r.id))}
              >
                <Trash2 aria-hidden="true" className="h-3 w-3" />
              </ConfirmButton>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
