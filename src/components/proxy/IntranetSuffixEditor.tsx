import { useEffect, useState } from "react";
import { Building2, Plus, X } from "lucide-react";

export interface IntranetSuffixEditorProps {
  readonly suffixes: readonly string[];
  readonly intranetDns: readonly string[];
  readonly busy: boolean;
  readonly onSave: (next: string[]) => Promise<void>;
}

const DOMAIN_RE = /^(?=.{1,253}$)([a-z0-9-]{1,63}\.)+[a-z]{2,63}$/;

function normalizeSuffix(raw: string): string {
  return raw
    .trim()
    .toLowerCase()
    .replace(/^https?:\/\//, "")
    .replace(/^\+\./, "")
    .replace(/^\*\./, "")
    .replace(/^\./, "")
    .replace(/\/.*$/, "");
}

/** Company intranet suffixes: split DNS to the office resolver + DIRECT + system-proxy bypass. */
export function IntranetSuffixEditor({
  suffixes,
  intranetDns,
  busy,
  onSave,
}: IntranetSuffixEditorProps) {
  const [items, setItems] = useState<string[]>(() => [...suffixes]);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => setItems([...suffixes]), [suffixes]);

  const commit = async (next: string[]) => {
    const prev = items;
    setItems(next);
    try {
      await onSave(next);
    } catch {
      setItems(prev);
    }
  };

  const handleAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    const clean = normalizeSuffix(draft);
    if (!clean) return;
    if (!DOMAIN_RE.test(clean)) {
      setError("请输入域名后缀，例如 corp.example.com");
      return;
    }
    setError(null);
    setDraft("");
    if (items.includes(clean)) return;
    await commit([...items, clean]);
  };

  return (
    <section className="space-y-2.5">
      <header className="flex items-center justify-between gap-2">
        <h4
          className="flex items-center gap-1.5 text-xs font-semibold"
          style={{ color: "var(--text-primary)" }}
        >
          <Building2 aria-hidden="true" className="h-3.5 w-3.5" style={{ color: "var(--accent)" }} />
          公司内网域名
        </h4>
        <span className="text-[10.5px]" style={{ color: "var(--text-faint)" }}>
          {intranetDns.length > 0 ? `内网 DNS ${intranetDns.join(" / ")}` : "未检测到内网 DNS"}
        </span>
      </header>
      <div className="flex flex-wrap gap-1.5">
        {items.map((d) => (
          <span
            key={d}
            className="vb-fade-in inline-flex h-7 items-center gap-1 rounded-full pr-1 pl-2.5 font-mono text-[11px]"
            style={{
              backgroundColor: "var(--bg-surface-muted)",
              color: "var(--text-secondary)",
            }}
          >
            {d}
            <button
              type="button"
              disabled={busy}
              onClick={() => commit(items.filter((x) => x !== d))}
              aria-label={`移除 ${d}`}
              className="inline-flex h-5 w-5 items-center justify-center rounded-full hover:opacity-70 disabled:opacity-40"
            >
              <X aria-hidden="true" className="h-3 w-3" />
            </button>
          </span>
        ))}
        {items.length === 0 && (
          <span className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            暂无内网域名，公司内网系统打不开时在这里添加后缀。
          </span>
        )}
      </div>
      <form onSubmit={handleAdd} className="flex items-center gap-1.5">
        <label htmlFor="intranet-suffix-input" className="sr-only">
          内网域名后缀
        </label>
        <input
          id="intranet-suffix-input"
          type="text"
          value={draft}
          onChange={(e) => {
            setDraft(e.target.value);
            setError(null);
          }}
          autoCorrect="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder="corp.example.com"
          className="vb-input h-8 min-w-0 flex-1 rounded-lg px-3 font-mono text-xs"
        />
        <button
          type="submit"
          disabled={busy || !draft.trim()}
          className="vb-btn-secondary inline-flex h-8 items-center gap-1 rounded-lg px-3 text-xs font-medium disabled:opacity-50"
        >
          <Plus aria-hidden="true" className="h-3.5 w-3.5" />
          添加
        </button>
      </form>
      {error && (
        <p role="alert" className="text-[11px]" style={{ color: "var(--err-text)" }}>
          {error}
        </p>
      )}
    </section>
  );
}
