import { useState } from "react";
import {
  Check,
  Download,
  Edit3,
  Link2,
  Plus,
  RefreshCw,
  Rss,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { formatExpireCountdown, formatQuotaUsage } from "../../proxyHelpers";
import type { ProxySubscriptionInfo, SaveSubscriptionInput } from "../../types";
import { RegionBadge } from "../ui/RegionBadge";
import { SubscriptionEditorForm } from "./SubscriptionEditorForm";

export interface SubscriptionCardProps {
  readonly subscriptions: readonly ProxySubscriptionInfo[];
  readonly activeSubscriptionId: string | null;
  readonly busy: boolean;
  readonly onImportVerge: () => Promise<void>;
  readonly onRefreshSub: (id: string | null) => Promise<void>;
  readonly onSwitchSub: (id: string) => Promise<void>;
  readonly onSaveSub: (input: SaveSubscriptionInput) => Promise<void>;
  readonly onDeleteSub: (id: string) => Promise<void>;
}

export function SubscriptionCard({
  subscriptions,
  activeSubscriptionId,
  busy,
  onImportVerge,
  onRefreshSub,
  onSwitchSub,
  onSaveSub,
  onDeleteSub,
}: SubscriptionCardProps) {
  const [editorOpen, setEditorOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [replaceLinkOnly, setReplaceLinkOnly] = useState(false);
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [userAgent, setUserAgent] = useState("clash.meta");
  const [intervalHours, setIntervalHours] = useState(12);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  const openNewForm = () => {
    setEditingId(null);
    setReplaceLinkOnly(false);
    setName("");
    setUrl("");
    setUserAgent("clash.meta");
    setIntervalHours(12);
    setEditorOpen(true);
  };

  const openEditForm = (sub: ProxySubscriptionInfo, focusNewUrl = false) => {
    setEditingId(sub.id);
    setReplaceLinkOnly(focusNewUrl);
    setName(sub.name);
    setUrl("");
    setUserAgent(sub.userAgent || "clash.meta");
    setIntervalHours(sub.updateIntervalHours || 12);
    setEditorOpen(true);
  };

  const anyRemoteRefreshable = subscriptions.some((s) => !s.oneTimeLinkExpired);

  return (
    <section className="vb-card rounded-2xl p-5">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <div>
          <h3
            className="text-sm font-semibold tabular-nums"
            style={{ color: "var(--text-primary)" }}
          >
            订阅列表（{subscriptions.length} 个）
          </h3>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={busy}
            onClick={onImportVerge}
            className="vb-btn-secondary inline-flex h-8 items-center gap-1.5 rounded-lg px-3 text-xs font-medium disabled:opacity-50"
          >
            <Download aria-hidden="true" className="h-3.5 w-3.5" style={{ color: "var(--accent)" }} />
            导入本机既有订阅
          </button>

          {subscriptions.length > 0 && anyRemoteRefreshable && (
            <button
              type="button"
              disabled={busy}
              onClick={() => onRefreshSub(null)}
              className="vb-btn-secondary inline-flex h-8 items-center gap-1.5 rounded-lg px-3 text-xs font-medium disabled:opacity-50"
            >
              <RefreshCw aria-hidden="true" className={`h-3.5 w-3.5 ${busy ? "prism-busy-pulse" : ""}`} />
              全部更新
            </button>
          )}

          <button
            type="button"
            onClick={openNewForm}
            className="vb-btn-primary inline-flex h-8 items-center gap-1.5 rounded-lg px-3 text-xs font-semibold"
          >
            <Plus aria-hidden="true" className="h-3.5 w-3.5" />
            新增订阅
          </button>
        </div>
      </div>

      {editorOpen && (
        <SubscriptionEditorForm
          editingId={editingId}
          replaceLinkOnly={replaceLinkOnly}
          name={name}
          url={url}
          userAgent={userAgent}
          intervalHours={intervalHours}
          busy={busy}
          onChangeName={setName}
          onChangeUrl={setUrl}
          onChangeUserAgent={setUserAgent}
          onChangeIntervalHours={setIntervalHours}
          onClose={() => setEditorOpen(false)}
          onSubmit={async (input) => {
            await onSaveSub(input);
            setEditorOpen(false);
            setReplaceLinkOnly(false);
          }}
        />
      )}

      {subscriptions.length === 0 ? (
        <div
          className="flex flex-col items-center justify-center gap-2 rounded-xl py-8 text-center"
          style={{
            backgroundColor: "var(--bg-surface-muted)",
            border: "1px dashed var(--border-main)",
          }}
        >
          <Rss aria-hidden="true" className="h-5 w-5" style={{ color: "var(--text-faint)" }} />
          <p className="text-xs font-medium" style={{ color: "var(--text-secondary)" }}>
            暂未配置代理订阅
          </p>
          <p className="max-w-md text-[11px]" style={{ color: "var(--text-muted)" }}>
            支持一键从本机 Clash Verge 导入全部远程订阅，或点击右上角「新增订阅」粘贴 HTTPS 订阅链接。
          </p>
        </div>
      ) : (
        <div className="grid grid-cols-1 gap-3 @4xl:grid-cols-2">
          {subscriptions.map((sub) => {
            const isActive = sub.id === activeSubscriptionId;
            const isOneTimeCached = Boolean(sub.oneTimeLinkExpired && sub.nodeCount > 0);
            const quota = formatQuotaUsage(sub.uploadBytes, sub.downloadBytes, sub.totalBytes);
            const expiry = formatExpireCountdown(sub.expireUnix);
            const regionEntries = Object.entries(sub.regionCounts).sort((a, b) => b[1] - a[1]);

            return (
              <div
                key={sub.id}
                className="vb-card-muted flex flex-col justify-between gap-3 rounded-xl p-4 transition"
                style={
                  isActive
                    ? {
                        borderColor: "var(--accent-border)",
                        boxShadow: "inset 0 0 0 1px var(--accent-border)",
                      }
                    : undefined
                }
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span
                        className="truncate text-sm font-semibold"
                        style={{ color: "var(--text-primary)" }}
                      >
                        {sub.name}
                      </span>
                      {isActive ? (
                        <span
                          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold"
                          style={{ backgroundColor: "var(--ok-bg)", color: "var(--ok-text)" }}
                        >
                          <Check aria-hidden="true" className="h-2.5 w-2.5" />
                          当前主订阅
                        </span>
                      ) : (
                        sub.enabled &&
                        sub.nodeCount > 0 &&
                        !quota.exhausted && (
                          <span
                            className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-medium"
                            style={{ backgroundColor: "var(--accent-soft)", color: "var(--accent-text)" }}
                          >
                            <ShieldCheck aria-hidden="true" className="h-2.5 w-2.5" />
                            可用
                          </span>
                        )
                      )}
                      {isOneTimeCached && (
                        <span
                          className="rounded-full px-2 py-0.5 text-[10px] font-medium"
                          style={{ backgroundColor: "var(--prism-inset)", color: "var(--text-secondary)" }}
                        >
                          一次性快照 · 缓存生效
                        </span>
                      )}
                      {quota.exhausted && (
                        <span
                          className="rounded-full px-2 py-0.5 font-mono text-[10px] font-semibold"
                          style={{ backgroundColor: "var(--err-bg)", color: "var(--err-text)" }}
                        >
                          流量已耗尽
                        </span>
                      )}
                      <span
                        className="rounded-full px-2 py-0.5 font-mono text-[10px] tabular-nums"
                        style={{
                          backgroundColor: "var(--prism-inset)",
                          color: expiry.warning ? "var(--warn-text)" : "var(--text-muted)",
                        }}
                      >
                        {expiry.text}
                      </span>
                    </div>
                    <div
                      className="mt-0.5 flex min-w-0 items-center gap-1.5 font-mono text-[11px] tabular-nums"
                      style={{ color: "var(--text-faint)" }}
                    >
                      <span className="min-w-0 truncate">{sub.urlMasked}</span>
                      <span className="shrink-0">· 共 {sub.nodeCount} 节点</span>
                    </div>
                  </div>

                  <div className="flex shrink-0 items-center gap-1">
                    {!isActive && (
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => onSwitchSub(sub.id)}
                        className="vb-btn-accent h-7 rounded-lg px-2.5 text-xs font-semibold disabled:opacity-50"
                      >
                        切换为主用
                      </button>
                    )}
                    {isOneTimeCached ? (
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => openEditForm(sub, true)}
                        aria-label={`更新一次性链接 ${sub.name}`}
                        className="vb-btn-secondary inline-flex h-7 items-center gap-1 rounded-lg px-2.5 text-[11px] font-medium"
                      >
                        <Link2 aria-hidden="true" className="h-3 w-3" style={{ color: "var(--accent)" }} />
                        更新一次性链接
                      </button>
                    ) : (
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => onRefreshSub(sub.id)}
                        aria-label={`刷新订阅 ${sub.name}`}
                        className="vb-btn-secondary inline-flex h-7 w-7 items-center justify-center rounded-lg"
                      >
                        <RefreshCw aria-hidden="true" className="h-3.5 w-3.5" />
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => openEditForm(sub, false)}
                      aria-label={`编辑订阅 ${sub.name}`}
                      className="vb-btn-secondary inline-flex h-7 w-7 items-center justify-center rounded-lg"
                    >
                      <Edit3 aria-hidden="true" className="h-3.5 w-3.5" />
                    </button>
                    {confirmDeleteId === sub.id ? (
                      <button
                        type="button"
                        onClick={() => {
                          setConfirmDeleteId(null);
                          onDeleteSub(sub.id);
                        }}
                        className="h-7 rounded-lg px-2 text-[11px] font-semibold"
                        style={{ backgroundColor: "var(--err-bg)", color: "var(--err-text)" }}
                      >
                        确认删
                      </button>
                    ) : (
                      <button
                        type="button"
                        onClick={() => setConfirmDeleteId(sub.id)}
                        aria-label={`删除订阅 ${sub.name}`}
                        className="vb-btn-secondary inline-flex h-7 w-7 items-center justify-center rounded-lg"
                        style={{ color: "var(--err-text)" }}
                      >
                        <Trash2 aria-hidden="true" className="h-3.5 w-3.5" />
                      </button>
                    )}
                  </div>
                </div>

                {quota.hasQuota && (
                  <div className="space-y-1">
                    <div className="flex flex-wrap items-center justify-between gap-2 font-mono text-[11px] tabular-nums">
                      <span style={{ color: "var(--text-muted)" }}>
                        {quota.exhausted
                          ? `已耗尽 (${quota.usedText} / ${quota.totalText})`
                          : `剩余 ${quota.remainingText} · 已用 ${quota.usedText} / ${quota.totalText}`}
                      </span>
                      <span
                        style={{
                          color: quota.exhausted
                            ? "var(--err-text)"
                            : quota.exhaustedOrHigh
                              ? "var(--warn-text)"
                              : "var(--text-secondary)",
                        }}
                      >
                        {quota.percent}%
                      </span>
                    </div>
                    <div
                      className="h-1.5 overflow-hidden rounded-full"
                      style={{ backgroundColor: "var(--prism-inset)" }}
                    >
                      <div
                        className="h-full rounded-full transition-all"
                        style={{
                          width: `${quota.percent}%`,
                          backgroundColor: quota.exhausted
                            ? "var(--err-icon)"
                            : quota.exhaustedOrHigh
                              ? "var(--warn-icon)"
                              : "var(--accent)",
                        }}
                      />
                    </div>
                  </div>
                )}

                <div className="space-y-1.5">
                  <div className="flex flex-wrap gap-1">
                    {regionEntries.length > 0 ? (
                      regionEntries.map(([code, cnt]) => (
                        <span
                          key={code}
                          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-mono text-[10px] tabular-nums"
                          style={{
                            backgroundColor: "var(--prism-inset)",
                            color: "var(--text-secondary)",
                          }}
                        >
                          <RegionBadge code={code} size="xs" />
                          <span>{code}</span>
                          <span>{cnt}</span>
                        </span>
                      ))
                    ) : (
                      <span className="text-[11px]" style={{ color: "var(--text-faint)" }}>
                        尚未缓存节点分布，点击更新一次性链接或导入 Clash Verge 同步
                      </span>
                    )}
                  </div>

                  {sub.lastError && !isOneTimeCached && (
                    <div
                      role="status"
                      className="text-[11px] leading-relaxed"
                      style={{ color: sub.nodeCount > 0 ? "var(--warn-text)" : "var(--err-text)" }}
                    >
                      {sub.lastError}
                    </div>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
