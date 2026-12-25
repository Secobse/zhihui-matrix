import { invoke } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { isTauriRuntime } from "./api";

export interface ExportFileResult {
  /** Absolute saved path on desktop; `null` in browser mode (handled by the browser downloader). */
  readonly path: string | null;
}

async function toBytes(data: Blob | string | Uint8Array): Promise<Uint8Array> {
  if (data instanceof Uint8Array) return data;
  if (typeof data === "string") return new TextEncoder().encode(data);
  return new Uint8Array(await data.arrayBuffer());
}

/**
 * Saves an export to disk. Desktop: writes into `~/Downloads` via Rust (WKWebView silently
 * cancels `<a download>` inside Tauri windows). Browser: falls back to the native download.
 */
export async function saveExportFile(
  fileName: string,
  data: Blob | string | Uint8Array,
  mime = "application/octet-stream"
): Promise<ExportFileResult> {
  if (isTauriRuntime()) {
    const bytes = await toBytes(data);
    const path = await invoke<string>("save_export_file", bytes, {
      headers: { "x-file-name": encodeURIComponent(fileName) },
    });
    return { path };
  }
  const blob =
    data instanceof Blob
      ? data
      : new Blob([data as BlobPart], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = fileName;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  return { path: null };
}

/** Shortens `/Users/<name>/Downloads/x.json` to `~/Downloads/x.json` for toasts. */
export function shortenHomePath(path: string): string {
  return path.replace(/^\/Users\/[^/]+/, "~");
}

export function describeExportResult(res: ExportFileResult, label: string): string {
  return res.path
    ? `${label}已保存至 ${shortenHomePath(res.path)}`
    : `${label}已交给浏览器下载`;
}

export async function revealExportedFile(path: string): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    await revealItemInDir(path);
  } catch {
    /* 打开访达失败不影响导出结果 */
  }
}
