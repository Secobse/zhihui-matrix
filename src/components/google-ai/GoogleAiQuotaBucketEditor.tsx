import { formatLocalIsoDate } from "../../dateUtils";
import { DatePicker } from "../DatePicker";

export interface GoogleAiBucketDraft {
  pctStr: string;
  dateIso: string;
  timeHm: string;
}

const PCT_PRESETS = [100, 80, 60, 40, 20, 0] as const;
const OFFSET_PRESETS: readonly { label: string; hours: number }[] = [
  { label: "+1h", hours: 1 },
  { label: "+2h", hours: 2 },
  { label: "+3h", hours: 3 },
  { label: "+5h", hours: 5 },
  { label: "+24h", hours: 24 },
  { label: "+3d", hours: 72 },
  { label: "+7d", hours: 168 },
];

export function GoogleAiQuotaBucketEditor({
  title,
  draft,
  onChange,
}: {
  readonly title: string;
  readonly draft: GoogleAiBucketDraft;
  readonly onChange: (next: GoogleAiBucketDraft) => void;
}) {
  const applyOffsetHours = (hours: number) => {
    const dt = new Date(Date.now() + hours * 3600 * 1000);
    const pad = (n: number) => String(n).padStart(2, "0");
    onChange({
      ...draft,
      dateIso: formatLocalIsoDate(dt),
      timeHm: `${pad(dt.getHours())}:${pad(dt.getMinutes())}`,
    });
  };

  return (
    <div
      className="space-y-3 rounded-[18px] p-3.5"
      style={{ backgroundColor: "var(--prism-block)" }}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span
          className="text-xs font-semibold"
          style={{ color: "var(--text-primary)" }}
        >
          {title}
        </span>
        <div className="flex flex-wrap items-center gap-1">
          {PCT_PRESETS.map((p) => (
            <button
              key={p}
              type="button"
              onClick={() => onChange({ ...draft, pctStr: String(p) })}
              className="vb-elastic rounded-full px-2 py-0.5 font-mono text-[11px] font-semibold tabular-nums"
              style={
                draft.pctStr === String(p)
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
              {p}%
            </button>
          ))}
        </div>
      </div>

      <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <div>
          <span className="vb-eyebrow mb-1 block">剩余额度 (%)</span>
          <input
            type="number"
            min="0"
            max="100"
            step="0.1"
            value={draft.pctStr}
            onChange={(e) => onChange({ ...draft, pctStr: e.target.value })}
            placeholder="0 ~ 100"
            className="vb-input h-8 w-full px-3 font-mono text-xs tabular-nums"
          />
        </div>
        <div>
          <span className="vb-eyebrow mb-1 block">重置日期</span>
          <DatePicker
            value={draft.dateIso}
            allowFuture={true}
            clearable={true}
            placeholder="重置日期"
            ariaLabel={`${title} 重置日期`}
            onChange={(d) =>
              onChange({
                ...draft,
                dateIso: d,
                timeHm: d ? draft.timeHm || "12:00" : "",
              })
            }
          />
        </div>
        <div>
          <span className="vb-eyebrow mb-1 block">重置时刻 (24h HH:MM)</span>
          <input
            type="text"
            inputMode="numeric"
            maxLength={5}
            value={draft.timeHm}
            onChange={(e) => onChange({ ...draft, timeHm: e.target.value })}
            placeholder="例如 23:30"
            className="vb-input h-8 w-full px-3 font-mono text-xs tabular-nums"
          />
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-1.5">
        <span className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          快捷重置倒计时：
        </span>
        {OFFSET_PRESETS.map((op) => (
          <button
            key={op.label}
            type="button"
            onClick={() => applyOffsetHours(op.hours)}
            className="vb-btn-secondary inline-flex h-6 items-center px-2 font-mono text-[11px] tabular-nums"
          >
            {op.label}
          </button>
        ))}
        {(draft.dateIso || draft.timeHm) && (
          <button
            type="button"
            onClick={() => onChange({ ...draft, dateIso: "", timeHm: "" })}
            className="vb-btn-secondary inline-flex h-6 items-center px-2 text-[11px]"
          >
            清空重置点
          </button>
        )}
      </div>
    </div>
  );
}
