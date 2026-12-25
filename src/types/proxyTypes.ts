export type ProxyEngineOwner = "none" | "native" | "verge";
export type ProxyAccessMode = "tun" | "sysproxy" | "hybrid" | "off";
export type ProxyOutboundMode = "rule" | "global" | "direct";
export type ArbiterPhase =
  | "system_default"
  | "native_active"
  | "verge_active"
  | "conflict"
  | "dirty";

export type RegionCode =
  | "HK"
  | "JP"
  | "SG"
  | "US"
  | "TW"
  | "KR"
  | "DE"
  | "UK"
  | string;

export interface ProxySubscriptionInfo {
  id: string;
  name: string;
  urlMasked: string;
  userAgent: string;
  updateIntervalHours: number;
  enabled: boolean;
  sortOrder: number;
  lastUpdatedAt: string | null;
  lastError: string | null;
  uploadBytes: number | null;
  downloadBytes: number | null;
  totalBytes: number | null;
  expireUnix: number | null;
  nodeCount: number;
  regionCounts: Record<string, number>;
  oneTimeLinkExpired?: boolean;
}

export interface SaveSubscriptionInput {
  id?: string | null;
  name: string;
  url?: string | null;
  userAgent?: string | null;
  updateIntervalHours?: number;
  enabled?: boolean;
}

export type UserRuleKind =
  | "DOMAIN-SUFFIX"
  | "DOMAIN"
  | "DOMAIN-KEYWORD"
  | "IP-CIDR"
  | "PROCESS-NAME";

/** `DIRECT` / `MAIN` / `AI` / `REJECT`, or the name of any policy group in the subscription. */
export type UserRuleTarget = "DIRECT" | "MAIN" | "AI" | "REJECT" | (string & {});

export interface ProxyUserRule {
  id: string;
  kind: UserRuleKind;
  payload: string;
  target: UserRuleTarget;
  enabled: boolean;
  note: string;
}

export type DaemonHealth =
  | "not_installed"
  | "online"
  | "crashing"
  | "helper_missing";

export interface ConcordBinaryStatus {
  installed: boolean;
  version: string;
  binaryPath: string;
  sha256Verified: boolean;
  pinnedSha256: string;
  arch: string;
  geoReady: boolean;
  tunDaemonInstalled: boolean;
  tunDaemonRunning: boolean;
  daemonHealth: DaemonHealth;
  /** Last non-empty line of the Concord daemon log while crash-looping. */
  daemonLastError: string | null;
}

export type ProxyDeployStage = "download" | "authorize" | "wait_online";

export interface ProxyDeployProgress {
  stage: ProxyDeployStage;
  message: string;
}

export interface RestoreVerificationCheck {
  id: string;
  title: string;
  passed: boolean;
  summary: string;
  detail: string;
}

export interface RestoreTransactionReport {
  success: boolean;
  restoredAt: string;
  steps: string[];
  checks: RestoreVerificationCheck[];
  requiresDnsConfirm: boolean;
  dnsDiffSummary: string | null;
  message: string;
}

export interface ArbiterConflictInfo {
  detectedAt: string;
  reasons: string[];
  vergeProcessRunning: boolean;
  vergePortsListening: number[];
  vergeSystemProxyEndpoint: string | null;
  vergeAutoLaunchEnabled: boolean;
  vergeProxyGuardEnabled: boolean;
}

export interface ProxyNodeItem {
  name: string;
  /** Concord outbound type, e.g. `AnyTLS` / `Fallback` / `Selector` / `Direct`. */
  kind: string;
  isGroup: boolean;
  delayMs: number | null;
  alive: boolean;
}

export type ProxyGroupRole = "main" | "ai" | "region" | "service";

export interface ProxyGroupRuntime {
  name: string;
  /** `select` | `fallback` | `url-test` | ... */
  groupType: string;
  role: ProxyGroupRole;
  now: string | null;
  /** Manually pinned member of an auto-failover group. */
  fixed: string | null;
  members: ProxyNodeItem[];
}

export interface EnvironmentGuardStatus {
  intranetSuffixes: string[];
  intranetDns: string[];
  tailscaleRunning: boolean;
  tailscaleIface: string | null;
  tailscaleIp: string | null;
  standbyPortListening: boolean;
  canUndoRuleChange: boolean;
}

export interface ProxyEngineSnapshot {
  phase: ArbiterPhase;
  owner: ProxyEngineOwner;
  accessMode: ProxyAccessMode;
  desiredAccessMode: ProxyAccessMode;
  outboundMode: ProxyOutboundMode;
  activeSubscriptionId: string | null;
  subscriptions: ProxySubscriptionInfo[];
  userRules: ProxyUserRule[];
  binary: ConcordBinaryStatus;
  coreRunning: boolean;
  corePid: number | null;
  mixedPort: number;
  controllerPort: number;
  conflict: ArbiterConflictInfo | null;
  mainGroupName: string;
  aiGroupName: string;
  groups: ProxyGroupRuntime[];
  guard: EnvironmentGuardStatus;
  lastError: string | null;
  updatedAt: string;
  /** One-shot notices, delivered exactly once. */
  notices: string[];
  /** Outcome message of the command that produced this snapshot. */
  actionMessage: string | null;
}

export type QuickCheckStatus = "ok" | "warn" | "fail" | "skip";

export interface QuickCheckItem {
  id: string;
  title: string;
  status: QuickCheckStatus;
  detail: string;
}

export interface QuickCheckReport {
  checkedAt: string;
  items: QuickCheckItem[];
  healthy: boolean;
}
