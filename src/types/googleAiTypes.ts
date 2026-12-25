export const MAX_GOOGLE_AI_ACCOUNTS = 10;

export type GoogleAiPlanTier = "pro" | "ultra" | "plus" | "custom";
export type GoogleAiBillingCycle = "monthly" | "yearly" | "trial" | "custom";
export type GoogleAiPortalTarget =
  | "google_one"
  | "subscriptions"
  | "gemini"
  | "aistudio";

export type GoogleAiQuotaBucketStatus =
  | "ready"
  | "moderate"
  | "low"
  | "exhausted"
  | "reset_ready"
  | "uncalibrated";

export type GoogleAiOverallStatus =
  | "ready"
  | "cooling"
  | "low"
  | "expired"
  | "uncalibrated";

export type GoogleAiAgyAuthStatus =
  | "unbound"
  | "pending"
  | "authorized"
  | "expired"
  | "error";

export type GoogleAiSyncMode = "manual" | "page_open" | "scheduled";
export type GoogleAiAgyLoginMode = "no_browser" | "browser";
export type GoogleAiAgyProfileMode = "default" | "isolated";

export interface GoogleAiAgyCliStatus {
  installed: boolean;
  binaryPath: string | null;
  version: string | null;
  supportsIsolatedProfile: boolean;
  defaultLoggedIn: boolean;
  defaultEmailHint: string | null;
}

export interface GoogleAiAgyBucketItem {
  id: string;
  groupName: string;
  label: string;
  window: string;
  remainingPct: number;
  resetsAt: string | null;
}

export interface GoogleAiSyncSettings {
  autoSyncEnabled: boolean;
  intervalMinutes: number;
  syncOnPageOpen: boolean;
  lastAutoSyncAt: string | null;
}

export interface GoogleAiAgyLoginStartResult {
  sessionId: string | null;
  mode: GoogleAiAgyLoginMode;
  authUrl: string | null;
  openedChromeProfile: string | null;
  completed: boolean;
  message: string;
  overview: GoogleAiOverviewResponse | null;
}

export interface GoogleAiAccountInput {
  id?: string | null;
  alias: string;
  emailHint: string;
  planTier: GoogleAiPlanTier;
  billingCycle: GoogleAiBillingCycle;
  cyclePriceUsd: number;
  subscribedAt: string;
  renewsAt: string;
  autoRenew: boolean;
  primaryLabel: string;
  primaryWindowHours: number;
  secondaryLabel: string;
  secondaryWindowHours: number;
  creditsTotal: number | null;
  chromeProfileDir: string;
  notes: string;
  isActiveLocal?: boolean;
}

export interface GoogleAiQuotaCalibrateInput {
  accountId: string;
  primaryRemainingPct: number | null;
  primaryResetsAt: string | null;
  secondaryRemainingPct: number | null;
  secondaryResetsAt: string | null;
  creditsRemaining: number | null;
  markActiveLocal?: boolean;
}

export interface GoogleAiQuotaBucketView {
  label: string;
  windowHours: number;
  recordedRemainingPct: number | null;
  effectiveRemainingPct: number | null;
  resetsAt: string | null;
  resetPassed: boolean;
  secondsUntilReset: number | null;
  status: GoogleAiQuotaBucketStatus;
}

export interface GoogleAiAccountTelemetry {
  window5hTokens: number;
  window5hRequests: number;
  window7dTokens: number;
  window7dRequests: number;
  billingCycleTokens: number;
  billingCycleRequests: number;
  billingCycleEquivalentUsd: number;
}

export interface GoogleAiAccountView {
  id: string;
  alias: string;
  emailHint: string;
  planTier: GoogleAiPlanTier;
  billingCycle: GoogleAiBillingCycle;
  cyclePriceUsd: number;
  monthlyEquivalentUsd: number;
  subscribedAt: string;
  cycleStartDate: string;
  renewsAt: string;
  autoRenew: boolean;
  daysUntilRenewal: number;
  renewalUrgent: boolean;
  renewalExpired: boolean;
  isActiveLocal: boolean;
  primaryQuota: GoogleAiQuotaBucketView;
  secondaryQuota: GoogleAiQuotaBucketView;
  creditsRemaining: number | null;
  creditsTotal: number | null;
  chromeProfileDir: string;
  notes: string;
  telemetry: GoogleAiAccountTelemetry;
  lastCalibratedAt: string | null;
  lastRefreshedAt: string | null;
  overallStatus: GoogleAiOverallStatus;
  sortOrder: number;
  agyProfileEnabled: boolean;
  agyProfileMode: GoogleAiAgyProfileMode;
  agyAuthStatus: GoogleAiAgyAuthStatus;
  agyDetectedPlan: string | null;
  lastAgySyncedAt: string | null;
  lastAgyError: string | null;
  agyBuckets: GoogleAiAgyBucketItem[];
}

export interface GoogleAiOverviewResponse {
  accounts: GoogleAiAccountView[];
  totalAccounts: number;
  maxAccounts: number;
  readyAccounts: number;
  coolingAccounts: number;
  activeAccountId: string | null;
  recommendedAccountId: string | null;
  recommendationReason: string | null;
  nearestResetAt: string | null;
  nearestResetAccountAlias: string | null;
  nearestRenewalDate: string | null;
  nearestRenewalDays: number | null;
  nearestRenewalAccountAlias: string | null;
  monthlyTotalCostUsd: number;
  totalCycleEquivalentUsd: number;
  detectedLocalEmailHint: string | null;
  lastManualRefreshAt: string | null;
  refreshSummary: string | null;
  agyCli: GoogleAiAgyCliStatus;
  syncSettings: GoogleAiSyncSettings;
  lastSyncMode: GoogleAiSyncMode | null;
  lastSyncedCount: number;
  lastSkippedCount: number;
}
