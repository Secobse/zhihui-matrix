import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";
import { safeListen } from "./tauriEvents";
import type {
  ProxyAccessMode,
  ProxyDeployProgress,
  ProxyEngineSnapshot,
  ProxyOutboundMode,
  ProxySubscriptionInfo,
  ProxyUserRule,
  QuickCheckReport,
  RestoreTransactionReport,
  SaveSubscriptionInput,
} from "./types";

export const AI_GROUP_NAME = "🤖 AI";

export function createOfflineProxySnapshot(): ProxyEngineSnapshot {
  return {
    phase: "system_default",
    owner: "none",
    accessMode: "off",
    desiredAccessMode: "off",
    outboundMode: "rule",
    activeSubscriptionId: null,
    subscriptions: [],
    userRules: [],
    binary: {
      installed: false,
      version: "v0.1.1+3",
      binaryPath: "",
      sha256Verified: false,
      pinnedSha256: "",
      arch: "aarch64",
      geoReady: false,
      tunDaemonInstalled: false,
      tunDaemonRunning: false,
      daemonHealth: "not_installed",
      daemonLastError: null,
    },
    coreRunning: false,
    corePid: null,
    mixedPort: 17990,
    controllerPort: 19190,
    conflict: null,
    mainGroupName: "",
    aiGroupName: AI_GROUP_NAME,
    groups: [],
    guard: {
      intranetSuffixes: [],
      intranetDns: [],
      tailscaleRunning: false,
      tailscaleIface: null,
      tailscaleIp: null,
      standbyPortListening: false,
      canUndoRuleChange: false,
    },
    lastError: null,
    updatedAt: "",
    notices: [],
    actionMessage: null,
  };
}

export async function getProxyEngineSnapshot(): Promise<ProxyEngineSnapshot> {
  if (!isTauriRuntime()) {
    return createOfflineProxySnapshot();
  }
  return invoke<ProxyEngineSnapshot>("get_proxy_engine_snapshot");
}

export async function installOrVerifyConcordBinary(): Promise<ProxyEngineSnapshot> {
  return invoke<ProxyEngineSnapshot>("install_or_verify_concord_binary");
}

export async function importClashVergeProfiles(): Promise<ProxyEngineSnapshot> {
  return invoke<ProxyEngineSnapshot>("import_clash_verge_profiles");
}

export async function saveProxySubscription(
  input: SaveSubscriptionInput
): Promise<ProxySubscriptionInfo> {
  return invoke<ProxySubscriptionInfo>("save_proxy_subscription", { input });
}

export async function deleteProxySubscription(id: string): Promise<void> {
  return invoke<void>("delete_proxy_subscription", { id });
}

export async function refreshProxySubscription(
  id: string | null
): Promise<ProxyEngineSnapshot> {
  return invoke<ProxyEngineSnapshot>("refresh_proxy_subscription", { id });
}

export async function switchActiveSubscription(
  id: string
): Promise<ProxyEngineSnapshot> {
  return invoke<ProxyEngineSnapshot>("switch_active_subscription", { id });
}

export async function setProxyAccessMode(
  mode: ProxyAccessMode
): Promise<ProxyEngineSnapshot> {
  return invoke<ProxyEngineSnapshot>("set_proxy_access_mode", { mode });
}

export async function setProxyOutboundMode(
  mode: ProxyOutboundMode
): Promise<ProxyEngineSnapshot> {
  return invoke<ProxyEngineSnapshot>("set_proxy_outbound_mode", { mode });
}

/** Selects a member inside any policy group; `null` clears the pin of an auto-failover group. */
export async function selectProxyNode(
  groupName: string,
  nodeName: string | null
): Promise<ProxyEngineSnapshot> {
  return invoke<ProxyEngineSnapshot>("select_proxy_node", {
    groupName,
    nodeName,
  });
}

export async function testProxyGroupDelay(
  groupName: string
): Promise<ProxyEngineSnapshot> {
  return invoke<ProxyEngineSnapshot>("test_proxy_group_delay", { groupName });
}

export async function saveIntranetSuffixes(
  domains: string[]
): Promise<ProxyEngineSnapshot> {
  return invoke<ProxyEngineSnapshot>("save_intranet_suffixes", { domains });
}

export async function undoLastRuleChange(): Promise<ProxyEngineSnapshot> {
  return invoke<ProxyEngineSnapshot>("undo_last_rule_change");
}

export async function runNetworkQuickCheck(): Promise<QuickCheckReport> {
  if (!isTauriRuntime()) {
    return { checkedAt: "", items: [], healthy: true };
  }
  return invoke<QuickCheckReport>("run_network_quick_check");
}

export async function applyNetworkQuickFix(): Promise<QuickCheckReport> {
  return invoke<QuickCheckReport>("apply_network_quick_fix");
}

export async function resolveEngineConflict(
  keep: "native" | "verge"
): Promise<ProxyEngineSnapshot> {
  return invoke<ProxyEngineSnapshot>("resolve_engine_conflict", {
    keep,
  });
}

export async function restoreSystemDefaultNetwork(
  forceResetDns = false
): Promise<RestoreTransactionReport> {
  return invoke<RestoreTransactionReport>("restore_system_default_network", {
    forceResetDns,
  });
}

export async function saveProxyUserRules(
  rules: ProxyUserRule[]
): Promise<ProxyUserRule[]> {
  return invoke<ProxyUserRule[]>("save_proxy_user_rules", { rules });
}

export async function uninstallTunDaemonService(): Promise<ProxyEngineSnapshot> {
  return invoke<ProxyEngineSnapshot>("uninstall_tun_daemon_service");
}

export interface LiveConnectionItem {
  readonly id: string;
  readonly host: string;
  readonly destinationIp: string;
  readonly destinationPort: string;
  readonly network: string;
  readonly process: string;
  readonly rule: string;
  readonly rulePayload: string;
  readonly chainSummary: string;
  readonly channelTag: "ai" | "main" | "direct" | "reject" | "other";
  readonly uploadBytes: number;
  readonly downloadBytes: number;
  readonly start: string;
}

export const LIVE_CONNECTIONS_EVENT = "concord-live-connections";

export interface LiveConnectionsOverview {
  readonly engineActive: boolean;
  readonly nativeConcord: boolean;
  readonly coreMemoryMb: number | null;
  readonly bbrEnabled: boolean;
  readonly tcpConcurrentEnabled: boolean;
  readonly activeCount: number;
  readonly uploadTotalBytes: number;
  readonly downloadTotalBytes: number;
  readonly upRateBps?: number | null;
  readonly downRateBps?: number | null;
  readonly connections: LiveConnectionItem[];
}

export async function getLiveProxyConnections(): Promise<LiveConnectionsOverview> {
  if (!isTauriRuntime()) {
    return {
      engineActive: false,
      nativeConcord: false,
      coreMemoryMb: null,
      bbrEnabled: false,
      tcpConcurrentEnabled: false,
      activeCount: 0,
      uploadTotalBytes: 0,
      downloadTotalBytes: 0,
      upRateBps: 0,
      downRateBps: 0,
      connections: [],
    };
  }
  return invoke<LiveConnectionsOverview>("get_live_proxy_connections");
}

export async function closeSingleProxyConnection(
  connectionId: string
): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("close_single_proxy_connection", { connectionId });
}

export interface ConcordCoreUpdateStatus {
  readonly installedVersion: string;
  readonly pinnedBaselineVersion: string;
  readonly latestVersion: string;
  readonly updateAvailable: boolean;
  readonly assetName: string;
  readonly expectedSha256: string;
  readonly publishedAt: string | null;
  readonly releaseUrl: string | null;
}

export interface ConcordCoreUpgradeOutcome {
  readonly previousVersion: string;
  readonly currentVersion: string;
  readonly reloadedDaemon: boolean;
  readonly message: string;
}

export async function checkConcordCoreUpdate(): Promise<ConcordCoreUpdateStatus> {
  return invoke<ConcordCoreUpdateStatus>("check_concord_core_update_cmd");
}

export async function upgradeConcordCoreOnline(): Promise<ConcordCoreUpgradeOutcome> {
  return invoke<ConcordCoreUpgradeOutcome>("upgrade_concord_core_online_cmd");
}

export async function startLiveProxyConnectionsStream(): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("start_live_proxy_connections_stream");
}

export async function stopLiveProxyConnectionsStream(): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("stop_live_proxy_connections_stream");
}

/** Subscribes to 1Hz Concord live connection + throughput frames (`concord-live-connections`). */
export function listenLiveProxyConnections(
  handler: (overview: LiveConnectionsOverview) => void
): Promise<() => void> {
  return safeListen<LiveConnectionsOverview>(LIVE_CONNECTIONS_EVENT, (ev) =>
    handler(ev.payload)
  );
}

/** Subscribes to daemon deploy stages pushed from Rust (`proxy-deploy-progress`). */
export function listenProxyDeployProgress(
  handler: (progress: ProxyDeployProgress) => void
): Promise<() => void> {
  return safeListen<ProxyDeployProgress>("proxy-deploy-progress", (ev) =>
    handler(ev.payload)
  );
}
