import { describe, expect, it } from "vitest";
import {
  AI_GROUP_NAME,
  createOfflineProxySnapshot,
  LIVE_CONNECTIONS_EVENT,
} from "./proxyApi";
import {
  buildSmoothSparklinePaths,
  buildWavyProgressPath,
  CIRCLE_FAB_PATH,
  COOKIE_12_FAB_PATH,
  formatRatePerSec,
} from "./components/proxy/prismSvgUtils";
import { resolveGroupCardMeta } from "./components/proxy/PrismStreamAndQuickGroupsRow";
import { computeTelemetryRates } from "./components/proxy/usePrismTelemetry";
import {
  arbiterPhaseMeta,
  classifyLatencyTone,
  composeAccessMode,
  formatTrafficBytes,
  isAutoFailoverGroup,
  isSysproxyAccessEnabled,
  isTunAccessEnabled,
  nodeLatencyTone,
  normalizeRuleDomain,
  splitGroupsForPills,
  formatExpireCountdown,
  formatQuotaUsage,
  getRegionMeta,
  REGION_CATALOG,
} from "./proxyHelpers";

describe("ChronoDeck Native Concord proxyHelpers", () => {
  it("resolves region metadata without emoji flags", () => {
    expect(getRegionMeta("hk")).toMatchObject({
      code: "HK",
      name: "香港",
      flag: "HK",
    });
    expect(getRegionMeta("JP").name).toBe("日本");
    expect(getRegionMeta("CUSTOM").code).toBe("CUSTOM");
    expect(REGION_CATALOG.some((r) => r.flag.includes("🇹🇼"))).toBe(false);
  });

  it("computes subscription quota percentage and warning threshold", () => {
    const unlimited = formatQuotaUsage(null, null, null);
    expect(unlimited.hasQuota).toBe(false);

    const gb = 1024 ** 3;
    const normal = formatQuotaUsage(10 * gb, 30 * gb, 100 * gb);
    expect(normal.hasQuota).toBe(true);
    expect(normal.percent).toBe(40);
    expect(normal.exhaustedOrHigh).toBe(false);

    const high = formatQuotaUsage(45 * gb, 45 * gb, 100 * gb);
    expect(high.percent).toBe(90);
    expect(high.exhausted).toBe(false);
    expect(high.exhaustedOrHigh).toBe(true);
    expect(high.remainingText).toBe("10.0 GB");

    const exhausted = formatQuotaUsage(95 * gb, 106 * gb, 200 * gb);
    expect(exhausted.percent).toBe(100);
    expect(exhausted.exhausted).toBe(true);
    expect(exhausted.remainingText).toBe("0 B");
  });

  it("formats subscription expiry countdown accurately", () => {
    const baseNow = 1_800_000_000_000;
    const fiveDaysSec = Math.floor((baseNow + 5 * 86400 * 1000) / 1000);
    const soon = formatExpireCountdown(fiveDaysSec, baseNow);
    expect(soon.daysLeft).toBe(5);
    expect(soon.warning).toBe(true);
    expect(soon.expired).toBe(false);

    const pastSec = Math.floor((baseNow - 86400 * 1000) / 1000);
    expect(formatExpireCountdown(pastSec, baseNow).expired).toBe(true);
  });

  it("classifies node latency tones and arbiter phases", () => {
    expect(classifyLatencyTone(null).tone).toBe("muted");
    expect(classifyLatencyTone(92).tone).toBe("ok");
    expect(classifyLatencyTone(599).tone).toBe("ok");
    expect(classifyLatencyTone(600).tone).toBe("warn");
    expect(classifyLatencyTone(0).tone).toBe("err");
    expect(
      nodeLatencyTone({ name: "n", kind: "AnyTLS", isGroup: false, delayMs: 300, alive: false }).tone
    ).toBe("err");

    expect(arbiterPhaseMeta("system_default", "off")).toMatchObject({
      badgeText: "系统默认直连",
      tone: "muted",
    });
    expect(arbiterPhaseMeta("native_active", "tun")).toMatchObject({
      badgeText: "Concord · 仅 TUN 增强运行中",
      tone: "ok",
    });
    expect(arbiterPhaseMeta("native_active", "sysproxy")).toMatchObject({
      badgeText: "Concord · 仅系统代理运行中",
      tone: "ok",
    });
    expect(arbiterPhaseMeta("native_active", "hybrid")).toMatchObject({
      badgeText: "Concord · 系统代理 + TUN 运行中",
      tone: "ok",
    });
    expect(arbiterPhaseMeta("verge_active", "off")).toMatchObject({
      badgeText: "外部 Clash Verge 接管中",
      tone: "accent",
    });
    expect(arbiterPhaseMeta("conflict", "sysproxy").tone).toBe("warn");

    const offline = createOfflineProxySnapshot();
    expect(offline.phase).toBe("system_default");
    expect(offline.aiGroupName).toBe(AI_GROUP_NAME);
    expect(offline.groups).toEqual([]);
    expect(offline.guard.canUndoRuleChange).toBe(false);
  });

  it("supports orthogonal independent System Proxy and TUN toggles", () => {
    expect(composeAccessMode(false, false)).toBe("off");
    expect(composeAccessMode(true, false)).toBe("sysproxy");
    expect(composeAccessMode(false, true)).toBe("tun");
    expect(composeAccessMode(true, true)).toBe("hybrid");

    expect(isSysproxyAccessEnabled("sysproxy")).toBe(true);
    expect(isSysproxyAccessEnabled("tun")).toBe(false);
    expect(isSysproxyAccessEnabled("hybrid")).toBe(true);
    expect(isTunAccessEnabled("tun")).toBe(true);
    expect(isTunAccessEnabled("sysproxy")).toBe(false);
    expect(isTunAccessEnabled("hybrid")).toBe(true);
  });

  it("computes live upload/download rates from /traffic stream and monotonic delta fallback", () => {
    expect(LIVE_CONNECTIONS_EVENT).toBe("concord-live-connections");

    const direct = computeTelemetryRates(
      null,
      {
        engineActive: true,
        uploadTotalBytes: 10_000,
        downloadTotalBytes: 80_000,
        upRateBps: 4096,
        downRateBps: 131_072,
      },
      1000
    );
    expect(direct.upRateBps).toBe(4096);
    expect(direct.downRateBps).toBe(131_072);

    const s1 = computeTelemetryRates(
      null,
      {
        engineActive: true,
        uploadTotalBytes: 10_000,
        downloadTotalBytes: 50_000,
        upRateBps: null,
        downRateBps: null,
      },
      2000
    );
    expect(s1.upRateBps).toBeNull();
    const s2 = computeTelemetryRates(
      s1.nextRef,
      {
        engineActive: true,
        uploadTotalBytes: 22_000,
        downloadTotalBytes: 150_000,
        upRateBps: null,
        downRateBps: null,
      },
      3000
    );
    expect(s2.upRateBps).toBe(12_000);
    expect(s2.downRateBps).toBe(100_000);

    const inactive = computeTelemetryRates(
      s2.nextRef,
      {
        engineActive: false,
        uploadTotalBytes: 0,
        downloadTotalBytes: 0,
      },
      4000
    );
    expect(inactive.upRateBps).toBe(0);
    expect(inactive.downRateBps).toBe(0);
    expect(inactive.nextRef).toBeNull();
  });

  it("resolves nested strategy group quick-card metadata and latency tones", () => {
    const groups = [
      {
        name: "Proxies",
        groupType: "select",
        role: "main" as const,
        now: "香港自动",
        fixed: null,
        members: [{ name: "香港自动", kind: "URLTest", isGroup: true, delayMs: null, alive: true }],
      },
      {
        name: "香港自动",
        groupType: "url-test",
        role: "region" as const,
        now: "HK-BGP-01",
        fixed: null,
        members: [{ name: "HK-BGP-01", kind: "AnyTLS", isGroup: false, delayMs: 72, alive: true }],
      },
    ];
    const meta = resolveGroupCardMeta(groups[0], groups);
    expect(meta.subtitle).toBe("香港自动 → HK-BGP-01");
    expect(meta.delayLabel).toBe("72 ms");
    expect(meta.delayTone).toBe("ok");
  });

  it("splits policy groups into primary pills and folded service groups", () => {
    const mk = (name: string, role: "main" | "ai" | "region" | "service", groupType = "select") => ({
      name,
      groupType,
      role,
      now: null,
      fixed: null,
      members: [],
    });
    const { primary, services } = splitGroupsForPills([
      mk("Proxies", "main"),
      mk(AI_GROUP_NAME, "ai"),
      mk("JP", "region", "fallback"),
      mk("YouTube", "service"),
    ]);
    expect(primary.map((g) => g.name)).toEqual(["Proxies", AI_GROUP_NAME, "JP"]);
    expect(services.map((g) => g.name)).toEqual(["YouTube"]);
    expect(isAutoFailoverGroup(mk("JP", "region", "Fallback"))).toBe(true);
    expect(isAutoFailoverGroup(mk("Proxies", "main", "Selector"))).toBe(false);
  });

  it("formats live connection helpers", () => {
    expect(formatTrafficBytes(0)).toBe("0 B");
    expect(formatTrafficBytes(2048)).toBe("2.0 KB");
    expect(normalizeRuleDomain("www.anthropic.com.")).toBe("anthropic.com");
    expect(normalizeRuleDomain("198.18.0.2")).toBeNull();
  });

  it("generates matched polar-harmonic 12-petal & circle SVG morph paths and wavy/sparkline metrics", () => {
    const cookieCurves = COOKIE_12_FAB_PATH.split(" C ").length;
    const circleCurves = CIRCLE_FAB_PATH.split(" C ").length;
    expect(cookieCurves).toBe(circleCurves);
    expect(cookieCurves).toBeGreaterThan(60);

    const wave = buildWavyProgressPath(236, 0.42, 0);
    expect(wave.waveD.startsWith("M ")).toBe(true);
    expect(wave.trackX1).toBeLessThan(wave.trackX2);

    const spark = buildSmoothSparklinePaths([120, 480, 260, 920], 280, 56);
    expect(spark.line.includes(" C ")).toBe(true);
    expect(spark.area.endsWith(" Z")).toBe(true);

    expect(formatRatePerSec(0)).toEqual({ value: "0", unit: "KB/s" });
    expect(formatRatePerSec(417_792)).toEqual({ value: "408", unit: "KB/s" });
    expect(formatRatePerSec(14.1 * 1024 * 1024)).toEqual({ value: "14.1", unit: "MB/s" });
  });
});
