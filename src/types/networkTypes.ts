export interface NameserverPolicyEntry {
  pattern: string;
  servers: string[];
}

export interface ClashVergeStatus {
  detected: boolean;
  configDir: string | null;
  variant: string;
  mihomoRunning: boolean;
  mihomoVersion: string | null;
  mode: string;
  tunEnabledInVerge: boolean;
  tunEnabledInRuntime: boolean;
  tunDevice: string | null;
  dnsOverrideEnabled: boolean;
  systemProxyEnabled: boolean;
  routeExcludeAddress: string[];
  runtimeRouteExcludeAddress: string[];
  runtimeUseSystemHosts: boolean | null;
  runtimeFakeIpFilter: string[];
  runtimeNameserverPolicy: NameserverPolicyEntry[];
  runtimeTopDirectRules: string[];
  scriptPath: string | null;
  scriptHasManagedBlock: boolean;
  externalController: string | null;
  currentProfileName: string | null;
}

export interface PhysicalInterfaceInfo {
  name: string;
  ipv4: string | null;
  router: string | null;
  dnsServers: string[];
  searchDomain: string | null;
}

export interface NetworkOverview {
  defaultInterface: string | null;
  defaultGateway: string | null;
  defaultIsTun: boolean;
  physicalInterfaces: PhysicalInterfaceInfo[];
  activeTunInterfaces: string[];
  systemDnsServers: string[];
  detectedInternalDns: string[];
  suggestedDhcpIface: string | null;
}

export interface TailscaleStatus {
  installed: boolean;
  running: boolean;
  ipv4: string | null;
  interface: string | null;
}

export interface HostEntry {
  ip: string;
  domain: string;
  category: "private" | "loopback" | "public";
  lineNumber: number;
}

export interface HealthCheckItem {
  id: string;
  title: string;
  status: "pass" | "warn" | "fail";
  summary: string;
  detail: string;
  fixAction: string | null;
}

export interface BridgeConfig {
  internalDomains: string[];
  dnsMode: "dhcp" | "static";
  internalDns: string[];
  dhcpInterface: string;
  excludeCidrs: string[];
  useSystemHosts: boolean;
  tailscaleCoexistence: boolean;
}

export interface GitHubSshStatus {
  sshConfigPath: string;
  configured443: boolean;
  hasExistingGithubHost: boolean;
  hasManagedBlock: boolean;
  managedSnippet: string;
}

export interface GitHubSshApplyResult {
  success: boolean;
  sshConfigPath: string;
  backupPath: string | null;
  message: string;
}

export interface GitHubSshTestResult {
  port22Ok: boolean;
  port22LatencyMs: number | null;
  port443Ok: boolean;
  port443LatencyMs: number | null;
  sshAuthOk: boolean;
  authenticatedUser: string | null;
  summary: string;
  rawOutput: string;
}

export interface SystemSnapshot {
  timestamp: string;
  clash: ClashVergeStatus;
  network: NetworkOverview;
  tailscale: TailscaleStatus;
  hosts: HostEntry[];
  githubSsh: GitHubSshStatus;
  healthChecks: HealthCheckItem[];
  suggestedConfig: BridgeConfig;
}

export interface ConfigPreview {
  concordYamlSnippet: string;
  noProxyExport: string;
}

export interface ApplyResult {
  success: boolean;
  reloaded: boolean;
  message: string;
}

export interface ReloadResult {
  success: boolean;
  transport: string;
  message: string;
}

export interface DiagnosticFinding {
  level: "pass" | "warn" | "fail";
  stage: string;
  message: string;
  suggestion: string | null;
}

export interface DiagnosticFixOption {
  action: string;
  label: string;
  payload: string | null;
  primary: boolean;
}

export interface SmartFixRequest {
  action: string;
  payload?: string | null;
}

export interface SmartFixResult {
  success: boolean;
  action: string;
  reloaded: boolean;
  steps: string[];
  message: string;
}

export interface DiagnosticResult {
  target: string;
  host: string;
  port: number;
  scheme: string;
  isIpLiteral: boolean;
  overallStatus: "pass" | "warn" | "fail";
  matchedPolicy: string;
  hostsMatchedIp: string | null;
  systemResolvedIps: string[];
  isFakeIp: boolean;
  internalDnsQueried: string | null;
  internalDnsIps: string[];
  routeTargetIp: string | null;
  routeInterface: string | null;
  routeGateway: string | null;
  routeViaTun: boolean;
  tcpReachable: boolean;
  tcpLatencyMs: number | null;
  httpStatus: number | null;
  httpError: string | null;
  findings: DiagnosticFinding[];
  fixes: DiagnosticFixOption[];
}
