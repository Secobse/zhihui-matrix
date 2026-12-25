import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";
import {
  MAX_GOOGLE_AI_ACCOUNTS,
  type GoogleAiAccountInput,
  type GoogleAiAgyCliStatus,
  type GoogleAiAgyLoginMode,
  type GoogleAiAgyLoginStartResult,
  type GoogleAiOverviewResponse,
  type GoogleAiPortalTarget,
  type GoogleAiQuotaCalibrateInput,
  type GoogleAiSyncMode,
  type GoogleAiSyncSettings,
} from "./types";

export function createEmptyGoogleAiOverview(): GoogleAiOverviewResponse {
  return {
    accounts: [],
    totalAccounts: 0,
    maxAccounts: MAX_GOOGLE_AI_ACCOUNTS,
    readyAccounts: 0,
    coolingAccounts: 0,
    activeAccountId: null,
    recommendedAccountId: null,
    recommendationReason: null,
    nearestResetAt: null,
    nearestResetAccountAlias: null,
    nearestRenewalDate: null,
    nearestRenewalDays: null,
    nearestRenewalAccountAlias: null,
    monthlyTotalCostUsd: 0,
    totalCycleEquivalentUsd: 0,
    detectedLocalEmailHint: null,
    lastManualRefreshAt: null,
    refreshSummary: null,
    agyCli: {
      installed: false,
      binaryPath: null,
      version: null,
      supportsIsolatedProfile: false,
      defaultLoggedIn: false,
      defaultEmailHint: null,
    },
    syncSettings: {
      autoSyncEnabled: true,
      intervalMinutes: 30,
      syncOnPageOpen: true,
      lastAutoSyncAt: null,
    },
    lastSyncMode: null,
    lastSyncedCount: 0,
    lastSkippedCount: 0,
  };
}

function desktopOnlyError<T>(): Promise<T> {
  return Promise.reject(
    new Error("请在智绘矩阵桌面端执行该操作")
  );
}

export async function getGoogleAiOverview(): Promise<GoogleAiOverviewResponse> {
  if (!isTauriRuntime()) {
    return createEmptyGoogleAiOverview();
  }
  return invoke<GoogleAiOverviewResponse>("get_google_ai_overview");
}

export async function refreshGoogleAiQuotasManual(
  accountId?: string | null
): Promise<GoogleAiOverviewResponse> {
  if (!isTauriRuntime()) return desktopOnlyError();
  return invoke<GoogleAiOverviewResponse>("refresh_google_ai_quotas_manual", {
    accountId: accountId ?? null,
  });
}

export async function syncGoogleAiQuotas(
  mode: GoogleAiSyncMode,
  accountId?: string | null
): Promise<GoogleAiOverviewResponse> {
  if (!isTauriRuntime()) return desktopOnlyError();
  return invoke<GoogleAiOverviewResponse>("sync_google_ai_quotas", {
    mode,
    accountId: accountId ?? null,
  });
}

export async function getGoogleAiAgyCliStatus(): Promise<GoogleAiAgyCliStatus> {
  if (!isTauriRuntime()) {
    return {
      installed: false,
      binaryPath: null,
      version: null,
      supportsIsolatedProfile: false,
      defaultLoggedIn: false,
      defaultEmailHint: null,
    };
  }
  return invoke<GoogleAiAgyCliStatus>("get_google_ai_agy_cli_status");
}

export async function saveGoogleAiSyncSettings(
  settings: GoogleAiSyncSettings
): Promise<GoogleAiOverviewResponse> {
  if (!isTauriRuntime()) return desktopOnlyError();
  return invoke<GoogleAiOverviewResponse>("save_google_ai_sync_settings", {
    settings,
  });
}

export async function startGoogleAiAgyLogin(
  accountId: string,
  mode: GoogleAiAgyLoginMode,
  openChromeProfile: boolean
): Promise<GoogleAiAgyLoginStartResult> {
  if (!isTauriRuntime()) return desktopOnlyError();
  return invoke<GoogleAiAgyLoginStartResult>("start_google_ai_agy_login", {
    accountId,
    mode,
    openChromeProfile,
  });
}

export async function submitGoogleAiAgyLoginCode(
  accountId: string,
  sessionId: string,
  code: string
): Promise<GoogleAiOverviewResponse> {
  if (!isTauriRuntime()) return desktopOnlyError();
  return invoke<GoogleAiOverviewResponse>("submit_google_ai_agy_login_code", {
    accountId,
    sessionId,
    code,
  });
}

export async function cancelGoogleAiAgyLogin(sessionId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("cancel_google_ai_agy_login", { sessionId });
}

export async function unlinkGoogleAiAgyProfile(
  accountId: string
): Promise<GoogleAiOverviewResponse> {
  if (!isTauriRuntime()) return desktopOnlyError();
  return invoke<GoogleAiOverviewResponse>("unlink_google_ai_agy_profile", {
    accountId,
  });
}

export async function bindGoogleAiDefaultAgy(
  accountId?: string | null
): Promise<GoogleAiOverviewResponse> {
  if (!isTauriRuntime()) return desktopOnlyError();
  return invoke<GoogleAiOverviewResponse>("bind_google_ai_default_agy", {
    accountId: accountId ?? null,
  });
}

export async function saveGoogleAiAccount(
  input: GoogleAiAccountInput
): Promise<GoogleAiOverviewResponse> {
  if (!isTauriRuntime()) return desktopOnlyError();
  return invoke<GoogleAiOverviewResponse>("save_google_ai_account", { input });
}

export async function calibrateGoogleAiQuota(
  input: GoogleAiQuotaCalibrateInput
): Promise<GoogleAiOverviewResponse> {
  if (!isTauriRuntime()) return desktopOnlyError();
  return invoke<GoogleAiOverviewResponse>("calibrate_google_ai_quota", {
    input,
  });
}

export async function setActiveGoogleAiAccount(
  accountId: string
): Promise<GoogleAiOverviewResponse> {
  if (!isTauriRuntime()) return desktopOnlyError();
  return invoke<GoogleAiOverviewResponse>("set_active_google_ai_account", {
    accountId,
  });
}

export async function deleteGoogleAiAccount(
  accountId: string
): Promise<GoogleAiOverviewResponse> {
  if (!isTauriRuntime()) return desktopOnlyError();
  return invoke<GoogleAiOverviewResponse>("delete_google_ai_account", {
    accountId,
  });
}

export async function bootstrapDefaultGoogleAiAccounts(
  count?: number
): Promise<GoogleAiOverviewResponse> {
  if (!isTauriRuntime()) return desktopOnlyError();
  return invoke<GoogleAiOverviewResponse>(
    "bootstrap_default_google_ai_accounts",
    { count: count ?? null }
  );
}

export async function openGoogleAiPortal(
  target: GoogleAiPortalTarget,
  chromeProfileDir: string
): Promise<void> {
  if (!isTauriRuntime()) return desktopOnlyError();
  return invoke<void>("open_google_ai_portal", {
    target,
    chromeProfileDir,
  });
}
