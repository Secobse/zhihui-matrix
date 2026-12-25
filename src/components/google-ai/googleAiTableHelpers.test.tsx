import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import type { GoogleAiAccountView, GoogleAiQuotaBucketView } from "../../types";
import { GoogleAiSubscriptionsTable } from "./GoogleAiSubscriptionsTable";
import {
  resolveAccountPlanBadge,
  resolveAccountRenewalSummary,
  resolveAgySyncDescriptor,
  resolveTableQuotaPools,
  summarizeLiveGoogleAiAccounts,
} from "./googleAiTableHelpers";

function makeQuotaBucket(
  overrides: Partial<GoogleAiQuotaBucketView> = {}
): GoogleAiQuotaBucketView {
  return {
    label: "Gemini 主池 (5h 窗口)",
    windowHours: 5,
    recordedRemainingPct: 80,
    effectiveRemainingPct: 80,
    resetsAt: "2026-12-26T04:00:00Z",
    resetPassed: false,
    secondsUntilReset: 14400,
    status: "ready",
    ...overrides,
  };
}

function makeAccount(
  overrides: Partial<GoogleAiAccountView> = {}
): GoogleAiAccountView {
  return {
    id: "gai_local_default",
    alias: "主力 AI Ultra #1",
    emailHint: "dev.primary@example.com",
    planTier: "ultra",
    billingCycle: "monthly",
    cyclePriceUsd: 249.99,
    monthlyEquivalentUsd: 249.99,
    subscribedAt: "2026-10-01",
    cycleStartDate: "2026-12-01",
    renewsAt: "2027-01-01",
    autoRenew: true,
    daysUntilRenewal: 7,
    renewalUrgent: false,
    renewalExpired: false,
    isActiveLocal: true,
    primaryQuota: makeQuotaBucket(),
    secondaryQuota: makeQuotaBucket({
      label: "周度 / 3P 模型池 (7d 窗口)",
      windowHours: 168,
      recordedRemainingPct: 65,
      effectiveRemainingPct: 65,
    }),
    creditsRemaining: 21450,
    creditsTotal: 25000,
    chromeProfileDir: "Profile 1",
    notes: "主力高频编码环境",
    telemetry: {
      window5hTokens: 1_240_000,
      window5hRequests: 42,
      window7dTokens: 8_900_000,
      window7dRequests: 310,
      billingCycleTokens: 18_500_000,
      billingCycleRequests: 620,
      billingCycleEquivalentUsd: 168.4,
    },
    lastCalibratedAt: null,
    lastRefreshedAt: "2026-12-25T23:50:00Z",
    overallStatus: "ready",
    sortOrder: 0,
    agyProfileEnabled: true,
    agyProfileMode: "default",
    agyAuthStatus: "authorized",
    agyDetectedPlan: "Google AI Ultra",
    lastAgySyncedAt: "2026-12-25T23:58:00Z",
    lastAgyError: null,
    agyBuckets: [
      {
        id: "gemini-5h",
        groupName: "Gemini Models",
        label: "Gemini 5h",
        window: "5h",
        remainingPct: 92.4,
        resetsAt: "2026-12-26T04:38:00Z",
      },
      {
        id: "gemini-7d",
        groupName: "Gemini Models",
        label: "Gemini 7d",
        window: "7d",
        remainingPct: 85,
        resetsAt: "2026-12-29T08:00:00Z",
      },
      {
        id: "3p-5h",
        groupName: "Claude & GPT",
        label: "Claude/GPT 5h",
        window: "5h",
        remainingPct: 25.2,
        resetsAt: "2026-12-26T02:15:00Z",
      },
      {
        id: "3p-7d",
        groupName: "Claude & GPT",
        label: "Claude/GPT 7d",
        window: "7d",
        remainingPct: 100,
        resetsAt: null,
      },
    ],
    ...overrides,
  };
}

describe("Google AI Prism Subscriptions Table", () => {
  const fixedNowMs = Date.parse("2026-12-26T00:00:00Z");

  it("resolves plan badges, agy profile paths, and 4 granular buckets without truncation", () => {
    const hostUltra = makeAccount();
    expect(resolveAccountPlanBadge(hostUltra)).toMatchObject({
      text: "AI Ultra",
      uppercase: true,
    });
    expect(resolveAgySyncDescriptor(hostUltra)).toMatchObject({
      pillLabel: "本机默认 agy",
      buttonLabel: "agy 源设置",
      envPath: "~/.gemini/antigravity-cli",
    });

    const pools = resolveTableQuotaPools(hostUltra, fixedNowMs);
    expect(pools.map((p) => p.label)).toEqual([
      "Gemini 5h",
      "Gemini 7d",
      "Claude/GPT 5h",
      "Claude/GPT 7d",
    ]);
    expect(pools[0].pctText).toBe("92.4%");
    expect(pools[0].countdownText).toBe("4h 38m 后");
    expect(pools[2].pctText).toBe("25.2%");
    expect(pools[3].resetTimeText).toBe("满额待启用 (7d)");

    const externalStarter = makeAccount({
      id: "bak2",
      alias: "备用账号 (bak2)",
      planTier: "custom",
      agyProfileMode: "isolated",
      agyDetectedPlan: "Antigravity Starter Quota",
      agyBuckets: [
        {
          id: "gemini-7d",
          groupName: "Gemini",
          label: "Gemini 7d",
          window: "7d",
          remainingPct: 76.5,
          resetsAt: "2026-12-30T00:00:00Z",
        },
      ],
    });
    expect(resolveAccountPlanBadge(externalStarter)).toMatchObject({
      text: "Starter Quota",
      uppercase: false,
    });
    expect(resolveAgySyncDescriptor(externalStarter)).toMatchObject({
      pillLabel: "agy 隔离同步",
      buttonLabel: "agy 授权",
      envPath: "~/.zhihui-matrix/agy-profiles/bak2",
    });
    const starterPools = resolveTableQuotaPools(externalStarter, fixedNowMs);
    expect(starterPools).toHaveLength(1);
    expect(starterPools[0].label).toBe("Gemini 周度总池 (7d)");
  });

  it("falls back to primaryQuota/secondaryQuota and formats AI Credits & expired renewals", () => {
    const manualPro = makeAccount({
      id: "gai_slot_3",
      alias: "手动校准 Pro",
      planTier: "pro",
      isActiveLocal: false,
      agyProfileEnabled: false,
      agyAuthStatus: "unbound",
      agyBuckets: [],
      creditsTotal: null,
      creditsRemaining: 640,
      renewalExpired: true,
      daysUntilRenewal: -3,
    });

    const pools = resolveTableQuotaPools(manualPro, fixedNowMs);
    expect(pools.map((p) => p.label)).toEqual([
      "Gemini 主池 (5h 窗口)",
      "周度 / 3P 模型池 (7d 窗口)",
    ]);
    const renewal = resolveAccountRenewalSummary(manualPro, fixedNowMs);
    expect(renewal.pillText).toBe("已逾期 3 天");
    expect(renewal.creditsText).toBe("剩余: 640");
  });

  it("aggregates live cooling accounts and earliest granular bucket reset across accounts", () => {
    const active = makeAccount();
    const cooling = makeAccount({
      id: "bak1",
      alias: "冷却号",
      isActiveLocal: false,
      agyBuckets: [
        {
          id: "3p-5h",
          groupName: "Claude & GPT",
          label: "Claude/GPT 5h",
          window: "5h",
          remainingPct: 0,
          resetsAt: "2026-12-26T00:45:00Z",
        },
      ],
    });
    const summary = summarizeLiveGoogleAiAccounts([active, cooling], fixedNowMs);
    expect(summary.liveReadyCount).toBe(1);
    expect(summary.liveCoolingCount).toBe(1);
    expect(summary.liveNearestReset).toEqual({
      secs: 45 * 60,
      iso: "2026-12-26T00:45:00Z",
      alias: "冷却号",
    });
  });

  it("renders 4+ multi-mode accounts in SSR markup with zero truncate classes and all 8 actions", () => {
    const accounts: GoogleAiAccountView[] = [
      makeAccount(),
      makeAccount({
        id: "bak1",
        alias: "隔离 Pro (bak1)",
        emailHint: "team.isolated.worker01@company.dev",
        planTier: "pro",
        isActiveLocal: false,
        agyProfileMode: "isolated",
        creditsRemaining: 820,
        creditsTotal: 1000,
      }),
      makeAccount({
        id: "bak2",
        alias: "Starter 备用 (bak2)",
        emailHint: "starter.backup@example.com",
        planTier: "custom",
        isActiveLocal: false,
        agyProfileMode: "isolated",
        agyDetectedPlan: "Antigravity Starter Quota",
        creditsRemaining: null,
        creditsTotal: null,
        agyBuckets: [
          {
            id: "gemini-7d",
            groupName: "Gemini",
            label: "Gemini 7d",
            window: "7d",
            remainingPct: 100,
            resetsAt: "2026-12-30T10:00:00Z",
          },
        ],
      }),
      makeAccount({
        id: "gai_slot_4",
        alias: "重登告警号 #4",
        emailHint: "expired.reauth@example.com",
        planTier: "plus",
        isActiveLocal: false,
        agyProfileMode: "isolated",
        agyAuthStatus: "expired",
        lastAgyError: "AGY_AUTH_EXPIRED: OAuth 凭证已过期，请重新登录",
        agyBuckets: [],
      }),
    ];

    const html = renderToStaticMarkup(
      <GoogleAiSubscriptionsTable
        isDesktop={true}
        accounts={accounts}
        recommendedAccountId="bak1"
        refreshingAll={false}
        refreshingId={null}
        nowMs={fixedNowMs}
        formatTokens={(n) => `${(n / 1_000_000).toFixed(1)}M`}
        formatCost={(usd) => `$${usd.toFixed(2)}`}
        onRefreshSingle={vi.fn()}
        onSetActive={vi.fn()}
        onOpenAgyAuth={vi.fn()}
        onQuickClipboardCalibrate={vi.fn()}
        onOpenCalibrate={vi.fn()}
        onOpenEdit={vi.fn()}
        onDelete={async () => {}}
        onOpenPortal={vi.fn()}
      />
    );

    expect(html).not.toContain("truncate");
    expect(html).toContain("订阅账号与隔离环境");
    expect(html).toContain("实时配额池与重置倒计时");
    expect(html).toContain("续费周期与实测产出");
    expect(html).toContain("快捷操作");
    expect(html).toContain("~/.gemini/antigravity-cli");
    expect(html).toContain("~/.zhihui-matrix/agy-profiles/bak1");
    expect(html).toContain("Gemini 5h");
    expect(html).toContain("Gemini 7d");
    expect(html).toContain("Claude/GPT 5h");
    expect(html).toContain("Claude/GPT 7d");
    expect(html).toContain("Gemini 周度总池 (7d)");
    expect(html).toContain("Starter Quota");
    expect(html).toContain("本机活跃");
    expect(html).toContain("优选调度");
    expect(html).toContain("AI Credits 21,450 / 25,000");
    expect(html).toContain("AGY_AUTH_EXPIRED: OAuth 凭证已过期，请重新登录");
    expect(html).toContain("重新授权");
    for (const actionLabel of [
      "设为活跃",
      "agy 源设置",
      "agy 授权",
      "重登 agy",
      "刷新",
      "速贴",
      "校准",
      "官方页",
      "编辑",
      "删除",
    ]) {
      expect(html).toContain(actionLabel);
    }
  });
});
