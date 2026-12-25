import { useCallback, useEffect, useRef, useState } from "react";
import { isTauriRuntime } from "../../api";
import {
  getLiveProxyConnections,
  listenLiveProxyConnections,
  startLiveProxyConnectionsStream,
  stopLiveProxyConnectionsStream,
  type LiveConnectionsOverview,
} from "../../proxyApi";

const SERIES_LEN = 14;
const WS_STALE_MS = 2200;
const FALLBACK_POLL_MS = 1500;

export interface TelemetrySampleRef {
  readonly atMs: number;
  readonly up: number;
  readonly down: number;
}

export interface ComputedTelemetryRates {
  readonly nextRef: TelemetrySampleRef | null;
  readonly upRateBps: number | null;
  readonly downRateBps: number | null;
}

/**
 * Pure rate calculator combining Concord's 1Hz `/traffic` byte rates (`upRateBps`/`downRateBps`)
 * with monotonic total-byte delta fallback so short-lived sockets and HTTP fallback polls both tick smoothly.
 */
export function computeTelemetryRates(
  prev: TelemetrySampleRef | null,
  data: Pick<
    LiveConnectionsOverview,
    "engineActive" | "uploadTotalBytes" | "downloadTotalBytes" | "upRateBps" | "downRateBps"
  >,
  nowMs: number
): ComputedTelemetryRates {
  if (!data.engineActive) {
    return { nextRef: null, upRateBps: 0, downRateBps: 0 };
  }

  const nextRef: TelemetrySampleRef = {
    atMs: nowMs,
    up: data.uploadTotalBytes,
    down: data.downloadTotalBytes,
  };

  const hasDirectRates =
    typeof data.upRateBps === "number" &&
    Number.isFinite(data.upRateBps) &&
    typeof data.downRateBps === "number" &&
    Number.isFinite(data.downRateBps);

  if (hasDirectRates) {
    return {
      nextRef,
      upRateBps: Math.max(0, data.upRateBps!),
      downRateBps: Math.max(0, data.downRateBps!),
    };
  }

  if (!prev || data.uploadTotalBytes < prev.up || data.downloadTotalBytes < prev.down) {
    return { nextRef, upRateBps: null, downRateBps: null };
  }

  const dtMs = nowMs - prev.atMs;
  if (dtMs < 180) {
    return { nextRef: prev, upRateBps: null, downRateBps: null };
  }
  const dtSec = dtMs / 1000;
  return {
    nextRef,
    upRateBps: Math.max(0, (data.uploadTotalBytes - prev.up) / dtSec),
    downRateBps: Math.max(0, (data.downloadTotalBytes - prev.down) / dtSec),
  };
}

export interface PrismTelemetryState {
  readonly overview: LiveConnectionsOverview | null;
  readonly upRateBps: number;
  readonly downRateBps: number;
  readonly peakUpBps: number;
  readonly peakDownBps: number;
  readonly upSeries: readonly number[];
  readonly downSeries: readonly number[];
  readonly uptimeText: string;
  readonly refreshNow: () => Promise<void>;
}

function formatDurationHms(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  const h = String(Math.floor(s / 3600)).padStart(2, "0");
  const m = String(Math.floor((s % 3600) / 60)).padStart(2, "0");
  const r = String(s % 60).padStart(2, "0");
  return `${h}:${m}:${r}`;
}

/**
 * Streams 1Hz live connections & `/traffic` byte rates from Concord's WebSocket bridge
 * (`concord-live-connections`), with automatic HTTP fallback polling when WebSocket is warming up.
 */
export function usePrismTelemetry(coreRunning: boolean): PrismTelemetryState {
  const [overview, setOverview] = useState<LiveConnectionsOverview | null>(null);
  const [upRateBps, setUpRateBps] = useState(0);
  const [downRateBps, setDownRateBps] = useState(0);
  const [peakUpBps, setPeakUpBps] = useState(0);
  const [peakDownBps, setPeakDownBps] = useState(0);
  const [upSeries, setUpSeries] = useState<number[]>(() => Array(SERIES_LEN).fill(0));
  const [downSeries, setDownSeries] = useState<number[]>(() => Array(SERIES_LEN).fill(0));
  const [uptimeSec, setUptimeSec] = useState(0);

  const prevSampleRef = useRef<TelemetrySampleRef | null>(null);
  const lastWsTickRef = useRef<number>(0);

  const ingestSnapshot = useCallback((data: LiveConnectionsOverview, fromWs = false) => {
    const nowMs = Date.now();
    if (fromWs) {
      lastWsTickRef.current = nowMs;
    }
    setOverview(data);
    const step = computeTelemetryRates(prevSampleRef.current, data, nowMs);
    prevSampleRef.current = step.nextRef;
    if (step.upRateBps == null || step.downRateBps == null) {
      return;
    }
    const uBps = step.upRateBps;
    const dBps = step.downRateBps;
    setUpRateBps(uBps);
    setDownRateBps(dBps);
    setPeakUpBps((p) => Math.max(p, uBps));
    setPeakDownBps((p) => Math.max(p, dBps));
    setUpSeries((arr) => [...arr.slice(1), uBps]);
    setDownSeries((arr) => [...arr.slice(1), dBps]);
  }, []);

  const refreshNow = useCallback(async () => {
    try {
      const data = await getLiveProxyConnections();
      ingestSnapshot(data, false);
    } catch {
      // Keep last known telemetry on transient error
    }
  }, [ingestSnapshot]);

  useEffect(() => {
    void refreshNow();
  }, [refreshNow, coreRunning]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let disposed = false;
    let unlistenFn: (() => void) | null = null;
    listenLiveProxyConnections((payload) => {
      if (!disposed) ingestSnapshot(payload, true);
    })
      .then((fn) => {
        if (disposed) fn();
        else unlistenFn = fn;
      })
      .catch(() => {});
    startLiveProxyConnectionsStream().catch(() => {});

    const fallbackTimer = window.setInterval(() => {
      if (!disposed && Date.now() - lastWsTickRef.current > WS_STALE_MS) {
        void refreshNow();
      }
    }, FALLBACK_POLL_MS);

    return () => {
      disposed = true;
      window.clearInterval(fallbackTimer);
      if (unlistenFn) unlistenFn();
      stopLiveProxyConnectionsStream().catch(() => {});
    };
  }, [ingestSnapshot, refreshNow]);

  useEffect(() => {
    if (!coreRunning) {
      prevSampleRef.current = null;
      setUpRateBps(0);
      setDownRateBps(0);
      setUptimeSec(0);
      return;
    }
    const t = window.setInterval(() => setUptimeSec((s) => s + 1), 1000);
    return () => window.clearInterval(t);
  }, [coreRunning]);

  return {
    overview,
    upRateBps,
    downRateBps,
    peakUpBps,
    peakDownBps,
    upSeries,
    downSeries,
    uptimeText: formatDurationHms(uptimeSec),
    refreshNow,
  };
}
