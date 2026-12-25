import { useCallback, useEffect, useId, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  AlertTriangle, Check, CheckCircle2, Chrome, Copy, ExternalLink,
  KeyRound, RefreshCw, ShieldCheck, Terminal, Unlink, X,
} from "lucide-react";
import { isTauriRuntime } from "../../api";
import {
  bindGoogleAiDefaultAgy, cancelGoogleAiAgyLogin, startGoogleAiAgyLogin,
  submitGoogleAiAgyLoginCode, unlinkGoogleAiAgyProfile,
} from "../../googleAiApi";
import { formatRelativeTimestamp } from "../../googleAiHelpers";
import type {
  GoogleAiAccountView, GoogleAiAgyCliStatus,
  GoogleAiAgyLoginMode, GoogleAiOverviewResponse,
} from "../../types";
import { ConfirmButton } from "../ui/ConfirmButton";
import { DiscardChangesBar } from "../ui/DiscardChangesBar";
import { SegmentedControl } from "../ui/SegmentedControl";
import { useGuardedDialog } from "../ui/useGuardedDialog";

export interface GoogleAiAgyAuthDialogProps {
  readonly open: boolean;
  readonly account: GoogleAiAccountView | null;
  readonly agyCli: GoogleAiAgyCliStatus;
  readonly onClose: () => void;
  readonly onOverviewChange: (next: GoogleAiOverviewResponse) => void;
  readonly onToast: (message: string, type?: "success" | "error" | "info") => void;
}

export function GoogleAiAgyAuthDialog({
  open,
  account,
  agyCli,
  onClose,
  onOverviewChange,
  onToast,
}: GoogleAiAgyAuthDialogProps) {
  const titleId = useId();
  const [mode, setMode] = useState<GoogleAiAgyLoginMode>("no_browser");
  const [starting, setStarting] = useState(false);
  const [bindingDefault, setBindingDefault] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [sessionId, setSessionId] = useState<string | null>(null);
  const [authUrl, setAuthUrl] = useState<string | null>(null);
  const [openedProfile, setOpenedProfile] = useState<string | null>(null);
  const [authCode, setAuthCode] = useState("");
  const [copiedUrl, setCopiedUrl] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const sessionIdRef = useRef<string | null>(null);
  sessionIdRef.current = sessionId;

  const cancelActiveSession = useCallback(() => {
    const sid = sessionIdRef.current;
    if (sid) {
      sessionIdRef.current = null;
      setSessionId(null);
      void cancelGoogleAiAgyLogin(sid).catch(() => {});
    }
  }, []);

  useEffect(() => {
    if (open) {
      setMode("no_browser");
      setStarting(false);
      setBindingDefault(false);
      setSubmitting(false);
      setSessionId(null);
      setAuthUrl(null);
      setOpenedProfile(null);
      setAuthCode("");
      setCopiedUrl(false);
      setErrorMsg(null);
    }
  }, [open, account?.id]);

  useEffect(() => () => cancelActiveSession(), [cancelActiveSession]);

  const handleFinalizeClose = useCallback(() => {
    cancelActiveSession();
    onClose();
  }, [cancelActiveSession, onClose]);

  const isDirty = Boolean(open && authCode.trim().length > 0);
  const { dialogRef, requestClose, discardPromptOpen, confirmDiscard, cancelDiscard } =
    useGuardedDialog({ open, isDirty, onClose: handleFinalizeClose });

  const handleModeChange = (nextMode: GoogleAiAgyLoginMode) => {
    cancelActiveSession();
    setAuthUrl(null);
    setOpenedProfile(null);
    setAuthCode("");
    setErrorMsg(null);
    setMode(nextMode);
  };

  const handleStartNoBrowser = async () => {
    if (!account) return;
    cancelActiveSession();
    setStarting(true);
    setErrorMsg(null);
    setCopiedUrl(false);
    try {
      const res = await startGoogleAiAgyLogin(account.id, "no_browser", Boolean(account.chromeProfileDir));
      if (res.completed && res.overview) {
        onOverviewChange(res.overview);
        onToast(res.message || `已完成「${account.alias}」本地 agy 授权`, "success");
        onClose();
        return;
      }
      setSessionId(res.sessionId);
      sessionIdRef.current = res.sessionId;
      setAuthUrl(res.authUrl);
      setOpenedProfile(res.openedChromeProfile);
    } catch (e) {
      const msg = String(e);
      setErrorMsg(msg);
      onToast(msg, "error");
    } finally {
      setStarting(false);
    }
  };

  const handleSubmitCode = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!account || !sessionId || !authCode.trim()) return;
    setSubmitting(true);
    setErrorMsg(null);
    try {
      const next = await submitGoogleAiAgyLoginCode(account.id, sessionId, authCode.trim());
      sessionIdRef.current = null;
      setSessionId(null);
      setAuthCode("");
      onOverviewChange(next);
      onToast(`已完成「${account.alias}」隔离 agy 绑定并同步最新额度`, "success");
      onClose();
    } catch (err) {
      const msg = String(err);
      setErrorMsg(msg);
      onToast(msg, "error");
    } finally {
      setSubmitting(false);
    }
  };

  const handleStartDefaultBrowser = async () => {
    if (!account) return;
    cancelActiveSession();
    setStarting(true);
    setErrorMsg(null);
    try {
      const res = await startGoogleAiAgyLogin(account.id, "browser", false);
      if (res.overview) onOverviewChange(res.overview);
      onToast(res.message || `已完成「${account.alias}」默认浏览器 agy 授权`, "success");
      onClose();
    } catch (e) {
      const msg = String(e);
      setErrorMsg(msg);
      onToast(msg, "error");
    } finally {
      setStarting(false);
    }
  };

  const handleCopyAuthUrl = async () => {
    if (!authUrl) return;
    try {
      await navigator.clipboard.writeText(authUrl);
      setCopiedUrl(true);
      window.setTimeout(() => setCopiedUrl(false), 2000);
    } catch {
      onToast("复制链接失败，请手动选中链接复制", "error");
    }
  };

  const handleOpenAuthUrl = async () => {
    if (!authUrl || !authUrl.startsWith("https://")) return;
    try {
      if (isTauriRuntime()) await openUrl(authUrl);
      else window.open(authUrl, "_blank", "noopener,noreferrer");
    } catch (e) {
      onToast(String(e), "error");
    }
  };

  const handleBindDefaultHostAgy = async () => {
    if (!account) return;
    cancelActiveSession();
    setBindingDefault(true);
    setErrorMsg(null);
    try {
      const next = await bindGoogleAiDefaultAgy(account.id);
      onOverviewChange(next);
      onToast(`已将「${account.alias}」直连绑定至本机默认 agy 会话并同步实时额度`, "success");
      onClose();
    } catch (e) {
      const msg = String(e);
      setErrorMsg(msg);
      onToast(msg, "error");
    } finally {
      setBindingDefault(false);
    }
  };

  const handleUnlink = async () => {
    if (!account) return;
    cancelActiveSession();
    const wasDefault = account.agyProfileMode === "default";
    try {
      const next = await unlinkGoogleAiAgyProfile(account.id);
      onOverviewChange(next);
      onToast(
        wasDefault
          ? `已解除「${account.alias}」默认 agy 关联（不影响本机全局登录）`
          : `已解除「${account.alias}」本地 agy 隔离绑定`,
        "info"
      );
      onClose();
    } catch (e) {
      const msg = String(e);
      setErrorMsg(msg);
      onToast(msg, "error");
    }
  };

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby={titleId}
      className="vb-dialog-pop m-auto w-[min(620px,calc(100vw-32px))] max-w-none border-0 bg-transparent p-0"
    >
      {open && account && (
        <div
          className="overflow-hidden rounded-[26px]"
          style={{ backgroundColor: "var(--prism-card)", boxShadow: "var(--shadow-popover)" }}
        >
          <div className="flex items-center justify-between px-5 py-4" style={{ }}>
            <div className="flex items-center gap-2.5">
              <span
                className="flex h-8 w-8 shrink-0 items-center justify-center rounded-[10px]"
                style={{ backgroundColor: "var(--accent-soft)", color: "var(--accent-text)" }}
              >
                <Terminal className="h-4 w-4" />
              </span>
              <div>
                <h3 id={titleId} className="text-sm font-semibold" style={{ color: "var(--text-primary)" }}>
                  绑定「{account.alias}」本地 agy 实时额度同步
                </h3>
                <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                  {account.agyProfileEnabled && account.agyProfileMode === "default"
                    ? "当前直连复用本机默认 agy 登录会话，零重复授权同步，绝不触碰或登出本机全局会话"
                    : `支持直连本机默认 agy，或使用独立隔离目录（~/.zhihui-matrix/agy-profiles/${account.id}）多号并行`}
                </p>
              </div>
            </div>
            <button
              type="button"
              onClick={requestClose}
              aria-label="关闭窗口"
              className="vb-elastic vb-prism-block inline-flex h-7 w-7 items-center justify-center rounded-full"
              style={{ color: "var(--text-secondary)" }}
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>

          <div className="max-h-[76dvh] space-y-4 overflow-y-auto p-5">
            <DiscardChangesBar open={discardPromptOpen} onDiscard={confirmDiscard} onKeepEditing={cancelDiscard} />

            {!agyCli.installed && (
              <div
                className="flex items-start gap-2.5 rounded-2xl px-3.5 py-2.5 text-xs"
                style={{ backgroundColor: "var(--warn-bg)", color: "var(--warn-text)" }}
              >
                <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
                <span>当前尚未在本机检测到 <code className="font-mono font-semibold">agy</code> 可执行文件，请先安装官方 Antigravity CLI。</span>
              </div>
            )}

            {agyCli.installed && agyCli.defaultLoggedIn && (
              account.agyProfileEnabled && account.agyProfileMode === "default" && account.agyAuthStatus === "authorized" ? (
                <div
                  className="flex items-start gap-2.5 rounded-2xl px-3.5 py-2.5 text-xs leading-relaxed"
                  style={{ backgroundColor: "var(--ok-bg)", color: "var(--ok-text)" }}
                >
                  <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0" />
                  <span>
                    已直连本机默认 <code className="font-mono font-semibold">agy</code> 登录会话
                    {agyCli.defaultEmailHint ? `（${agyCli.defaultEmailHint}）` : ""}
                    。如需将该档案固定为独立隔离目录（不受终端切换默认号影响），可在下方执行隔离授权。
                  </span>
                </div>
              ) : (
                <div
                  className="flex flex-wrap items-center justify-between gap-3 rounded-[18px] px-4 py-3"
                  style={{ backgroundColor: "var(--accent-soft)" }}
                >
                  <div className="min-w-0 flex-1 space-y-0.5">
                    <div className="text-xs font-semibold" style={{ color: "var(--accent-text)" }}>
                      检测到本机默认 agy 已登录{agyCli.defaultEmailHint ? `（${agyCli.defaultEmailHint}）` : ""}
                    </div>
                    <div className="text-[11px]" style={{ color: "var(--text-secondary)" }}>
                      若该档案即为你本机当前主号，可免重走浏览器 OAuth，一键直连复用实时额度。
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={handleBindDefaultHostAgy}
                    disabled={bindingDefault || starting || submitting}
                    className="vb-btn-primary inline-flex h-8 shrink-0 items-center gap-1.5 px-3.5 text-xs font-semibold disabled:opacity-50"
                  >
                    {bindingDefault ? <RefreshCw className="h-3.5 w-3.5 prism-busy-pulse" /> : <Terminal className="h-3.5 w-3.5" />}
                    直接复用本机默认登录态
                  </button>
                </div>
              )
            )}

            <SegmentedControl<GoogleAiAgyLoginMode>
              ariaLabel="选择 agy 授权方式"
              fullWidth={true}
              value={mode}
              onChange={handleModeChange}
              options={[
                { id: "no_browser", label: "推荐 · 免切号 Chrome Profile 授权", icon: <Chrome className="h-3.5 w-3.5" /> },
                { id: "browser", label: "默认浏览器一键授权", icon: <ExternalLink className="h-3.5 w-3.5" /> },
              ]}
            />

            {mode === "no_browser" ? (
              <form onSubmit={handleSubmitCode} className="space-y-3.5">
                <div className="space-y-3 rounded-[18px] p-4" style={{ backgroundColor: "var(--prism-block)" }}>
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="inline-flex items-center gap-1.5 text-xs font-semibold" style={{ color: "var(--text-primary)" }}>
                      <ShieldCheck className="h-3.5 w-3.5" style={{ color: "var(--accent)" }} />
                      第 1 步：生成隔离授权链接（多账号互不串号）
                    </span>
                    {account.emailHint && (
                      <span
                        className="rounded-full px-2.5 py-0.5 text-[11px]"
                        style={{ backgroundColor: "var(--prism-inset)", color: "var(--text-secondary)" }}
                      >
                        目标账号：{account.emailHint}
                      </span>
                    )}
                  </div>

                  <button
                    type="button"
                    onClick={handleStartNoBrowser}
                    disabled={starting || submitting}
                    className="vb-btn-primary inline-flex h-9 w-full items-center justify-center gap-1.5 px-4 text-xs font-semibold disabled:opacity-50"
                  >
                    {starting ? (
                      <><RefreshCw className="h-3.5 w-3.5 prism-busy-pulse" />正在启动本地隔离 agy 授权会话…</>
                    ) : (
                      <><Chrome className="h-3.5 w-3.5" />{`启动免切号授权${account.chromeProfileDir ? `（自动在 ${account.chromeProfileDir} 打开）` : ""}`}</>
                    )}
                  </button>

                  {authUrl && (
                    <div className="vb-fade-in space-y-2.5 pt-1">
                      {openedProfile && (
                        <div
                          className="inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11px] font-medium"
                          style={{ backgroundColor: "var(--ok-bg)", color: "var(--ok-text)" }}
                        >
                          <CheckCircle2 className="h-3 w-3" />已在 Chrome {openedProfile} 自动拉起授权页
                        </div>
                      )}
                      <div
                        className="break-all rounded-xl px-3 py-2 font-mono text-[11px] select-all"
                        style={{ backgroundColor: "var(--prism-inset)", color: "var(--text-secondary)" }}
                      >
                        {authUrl}
                      </div>
                      <div className="flex flex-wrap items-center gap-2">
                        <button type="button" onClick={handleCopyAuthUrl} className="vb-btn-secondary inline-flex h-7 items-center gap-1.5 px-3 text-[11px] font-medium">
                          {copiedUrl ? <><Check className="h-3 w-3" style={{ color: "var(--ok-text)" }} />已复制链接</> : <><Copy className="h-3 w-3" />复制授权链接</>}
                        </button>
                        <button type="button" onClick={handleOpenAuthUrl} className="vb-btn-secondary inline-flex h-7 items-center gap-1.5 px-3 text-[11px] font-medium">
                          <ExternalLink className="h-3 w-3" />在浏览器打开
                        </button>
                      </div>
                    </div>
                  )}
                </div>

                {sessionId && (
                  <div
                    className="vb-fade-in space-y-2.5 rounded-[18px] p-4"
                    style={{ backgroundColor: "var(--prism-block)" }}
                  >
                    <label htmlFor={`${titleId}-code`} className="inline-flex items-center gap-1.5 text-xs font-semibold" style={{ color: "var(--text-primary)" }}>
                      <KeyRound className="h-3.5 w-3.5" style={{ color: "var(--accent)" }} />
                      粘贴浏览器返回的授权码 (Authorization Code)
                    </label>
                    <div className="flex flex-col gap-2 sm:flex-row">
                      <input
                        id={`${titleId}-code`}
                        type="text"
                        required
                        autoFocus
                        value={authCode}
                        onChange={(e) => setAuthCode(e.target.value)}
                        placeholder="粘贴 Google 授权完成后显示的 Authorization Code…"
                        className="vb-input h-9 flex-1 px-3 font-mono text-xs"
                      />
                      <button
                        type="submit"
                        disabled={submitting || !authCode.trim()}
                        className="vb-btn-primary inline-flex h-9 shrink-0 items-center justify-center gap-1.5 px-4 text-xs font-semibold disabled:opacity-50"
                      >
                        {submitting ? <><RefreshCw className="h-3.5 w-3.5 prism-busy-pulse" />验证并同步中…</> : "确认完成绑定"}
                      </button>
                    </div>
                  </div>
                )}
              </form>
            ) : (
              <div className="space-y-3 rounded-[18px] p-4" style={{ backgroundColor: "var(--prism-block)" }}>
                <p className="text-xs leading-relaxed" style={{ color: "var(--text-secondary)" }}>
                  适合系统默认浏览器当前已登录该 Google 订阅号（
                  <strong style={{ color: "var(--text-primary)" }}>{account.emailHint || account.alias}</strong>
                  ）的场景。点击下方按钮将在默认浏览器拉起官方授权并在回调完成后自动同步四池余量。
                </p>
                <button
                  type="button"
                  onClick={handleStartDefaultBrowser}
                  disabled={starting}
                  className="vb-btn-primary inline-flex h-9 w-full items-center justify-center gap-1.5 px-4 text-xs font-semibold disabled:opacity-50"
                >
                  {starting ? (
                    <><RefreshCw className="h-3.5 w-3.5 prism-busy-pulse" />等待默认浏览器完成 Google 授权回调…</>
                  ) : (
                    <><ExternalLink className="h-3.5 w-3.5" />在默认浏览器一键完成授权</>
                  )}
                </button>
              </div>
            )}

            {errorMsg && (
              <div
                className="rounded-2xl px-3.5 py-2.5 text-xs break-words"
                style={{ backgroundColor: "var(--err-bg)", color: "var(--err-text)" }}
              >
                {errorMsg}
              </div>
            )}
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2 px-5 py-3.5" style={{ }}>
            <div className="flex flex-wrap items-center gap-2 text-[11px] tabular-nums">
              {account.agyProfileEnabled ? (
                <>
                  <ConfirmButton
                    size="md"
                    ariaLabel={account.agyProfileMode === "default" ? "解除默认 agy 关联" : "解除本地 agy 绑定"}
                    confirmLabel="再次点击确认解绑"
                    onConfirm={handleUnlink}
                  >
                    <Unlink className="h-3.5 w-3.5" />
                    <span>{account.agyProfileMode === "default" ? "解除默认 agy 关联" : "解除本地 agy 绑定"}</span>
                  </ConfirmButton>
                  {account.lastAgySyncedAt && (
                    <span style={{ color: "var(--text-muted)" }}>上次同步 {formatRelativeTimestamp(account.lastAgySyncedAt)}</span>
                  )}
                </>
              ) : (
                <span style={{ color: "var(--text-muted)" }}>绑定后支持打开即检与定时静默核对</span>
              )}
            </div>
            <button type="button" onClick={requestClose} className="vb-btn-secondary inline-flex h-8 items-center px-4 text-xs font-medium">
              关闭
            </button>
          </div>
        </div>
      )}
    </dialog>
  );
}
