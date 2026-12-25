import { useEffect, useId, useRef } from "react";
import { X } from "lucide-react";
import type { SaveSubscriptionInput } from "../../types";

export interface SubscriptionEditorFormProps {
  readonly editingId: string | null;
  readonly replaceLinkOnly: boolean;
  readonly name: string;
  readonly url: string;
  readonly userAgent: string;
  readonly intervalHours: number;
  readonly busy: boolean;
  readonly onChangeName: (v: string) => void;
  readonly onChangeUrl: (v: string) => void;
  readonly onChangeUserAgent: (v: string) => void;
  readonly onChangeIntervalHours: (v: number) => void;
  readonly onSubmit: (input: SaveSubscriptionInput) => Promise<void>;
  readonly onClose: () => void;
}

export function SubscriptionEditorForm({
  editingId,
  replaceLinkOnly,
  name,
  url,
  userAgent,
  intervalHours,
  busy,
  onChangeName,
  onChangeUrl,
  onChangeUserAgent,
  onChangeIntervalHours,
  onSubmit,
  onClose,
}: SubscriptionEditorFormProps) {
  const formUid = useId();
  const urlInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (replaceLinkOnly) {
      urlInputRef.current?.focus();
    }
  }, [replaceLinkOnly, editingId]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim()) return;
    if ((!editingId || replaceLinkOnly) && !url.trim()) {
      urlInputRef.current?.focus();
      return;
    }
    await onSubmit({
      id: editingId,
      name: name.trim(),
      url: url.trim() ? url.trim() : null,
      userAgent: userAgent.trim() || "clash.meta",
      updateIntervalHours: intervalHours,
      enabled: true,
    });
  };

  const formHeadingId = `${formUid}-heading`;
  const nameId = `${formUid}-name`;
  const urlId = `${formUid}-url`;
  const uaId = `${formUid}-ua`;
  const intervalId = `${formUid}-interval`;

  return (
    <form
      onSubmit={handleSubmit}
      aria-labelledby={formHeadingId}
      className="vb-card-muted mb-4 space-y-3 rounded-xl p-4"
    >
      <div className="flex items-center justify-between">
        <span
          id={formHeadingId}
          className="text-xs font-semibold"
          style={{ color: "var(--text-primary)" }}
        >
          {replaceLinkOnly
            ? `粘贴新一次性链接覆盖「${name}」节点池（保留原订阅 ID，自动清空旧隔离记录并重测稳定性）`
            : editingId
              ? "编辑订阅元数据"
              : "新增远程 Clash YAML 订阅"}
        </span>
        <button
          type="button"
          onClick={onClose}
          className="vb-btn-secondary rounded-md p-1"
          aria-label="关闭订阅编辑表单"
        >
          <X aria-hidden="true" className="h-3.5 w-3.5" />
        </button>
      </div>

      <div className="grid grid-cols-1 gap-3 @3xl:grid-cols-12">
        <div className="@3xl:col-span-3">
          <label
            htmlFor={nameId}
            className="mb-1 block text-[11px]"
            style={{ color: "var(--text-muted)" }}
          >
            订阅名称 *
          </label>
          <input
            id={nameId}
            name="subscription_name"
            type="text"
            required
            value={name}
            onChange={(e) => onChangeName(e.target.value)}
            placeholder="例如：主力专线"
            className="vb-input h-8 w-full rounded-lg px-2.5 text-xs"
          />
        </div>

        <div className="@3xl:col-span-5">
          <label
            htmlFor={urlId}
            className="mb-1 block text-[11px]"
            style={{ color: "var(--text-muted)" }}
          >
            {replaceLinkOnly
              ? "新一次性订阅链接（粘贴后立即覆盖更新节点池） *"
              : editingId
                ? "订阅链接（留空保持原 0600 加密链接不变）"
                : "订阅链接（仅本机 0600 落盘，严禁上云） *"}
          </label>
          <input
            ref={urlInputRef}
            id={urlId}
            name="subscription_url"
            type="url"
            required={!editingId || replaceLinkOnly}
            autoCorrect="off"
            autoCapitalize="none"
            spellCheck={false}
            value={url}
            onChange={(e) => onChangeUrl(e.target.value)}
            placeholder="https://sub.provider.com/api/v1/client/subscribe?token=..."
            className="vb-input h-8 w-full rounded-lg px-2.5 font-mono text-xs"
          />
        </div>

        <div className="@3xl:col-span-2">
          <label
            htmlFor={uaId}
            className="mb-1 block text-[11px]"
            style={{ color: "var(--text-muted)" }}
          >
            User-Agent
          </label>
          <input
            id={uaId}
            name="user_agent"
            type="text"
            autoCorrect="off"
            autoCapitalize="none"
            spellCheck={false}
            value={userAgent}
            onChange={(e) => onChangeUserAgent(e.target.value)}
            className="vb-input h-8 w-full rounded-lg px-2.5 font-mono text-xs"
          />
        </div>

        <div className="@3xl:col-span-2">
          <label
            htmlFor={intervalId}
            className="mb-1 block text-[11px]"
            style={{ color: "var(--text-muted)" }}
          >
            更新周期（小时）
          </label>
          <input
            id={intervalId}
            name="update_interval_hours"
            type="number"
            min={1}
            max={168}
            value={intervalHours}
            onChange={(e) =>
              onChangeIntervalHours(Math.max(1, Number(e.target.value) || 12))
            }
            className="vb-input h-8 w-full rounded-lg px-2 font-mono text-xs tabular-nums"
          />
        </div>
      </div>

      <div className="flex justify-end gap-2">
        <button
          type="button"
          onClick={onClose}
          className="vb-btn-secondary h-8 rounded-lg px-3 text-xs"
        >
          取消
        </button>
        <button
          type="submit"
          disabled={busy}
          className="vb-btn-primary h-8 rounded-lg px-3.5 text-xs font-semibold disabled:opacity-50"
        >
          {replaceLinkOnly ? "覆盖拉取并重测稳定性" : "保存并拉取节点"}
        </button>
      </div>
    </form>
  );
}
