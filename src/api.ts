import { invoke } from "@tauri-apps/api/core";
import { emitAppEvent, isTauriRuntime, safeListen } from "./tauriEvents";
import type {
  ApplyResult,
  BridgeConfig,
  ReloadResult,
  SystemSnapshot,
} from "./types";

export { emitAppEvent, isTauriRuntime, safeListen };

export async function getSystemSnapshot(): Promise<SystemSnapshot> {
  return invoke<SystemSnapshot>("get_system_snapshot");
}

export async function applyBridgeConfig(
  config: BridgeConfig
): Promise<ApplyResult> {
  return invoke<ApplyResult>("apply_bridge_config", { config });
}

export async function reloadClashCore(): Promise<ReloadResult> {
  return invoke<ReloadResult>("reload_clash_core");
}

export async function setClashMode(
  mode: "rule" | "global" | "direct"
): Promise<ReloadResult> {
  return invoke<ReloadResult>("set_clash_mode", { mode });
}

export async function setWindowTheme(
  mode: "system" | "light" | "dark"
): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("set_window_theme", { mode });
}

export async function getMinimizeToTray(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("get_minimize_to_tray");
}

export async function setMinimizeToTray(enabled: boolean): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("set_minimize_to_tray", { enabled });
}

export async function getAutostart(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("get_autostart");
}

export async function setAutostart(enabled: boolean): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("set_autostart", { enabled });
}

export async function extractPrivateHostDomains(): Promise<string[]> {
  return invoke<string[]>("extract_private_host_domains");
}

export async function scanGoogleUsageNow(): Promise<number> {
  if (!isTauriRuntime()) return 0;
  return invoke<number>("scan_google_usage_now");
}
