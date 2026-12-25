/**
 * FlClash Prism geometric primitives:
 * 1. Polar-harmonic 12-petal scalloped closed cubic Bezier paths (matched command count for morphing);
 * 2. Sinusoidal wavy quota progress path;
 * 3. Smooth Catmull-Rom / cubic Bezier area sparkline paths & rate formatter.
 */

export function buildPolarClosedBezierPath(
  cx: number,
  cy: number,
  r0: number,
  amp: number,
  lobes: number,
  samples = 72
): string {
  const pts: [number, number][] = [];
  for (let i = 0; i < samples; i++) {
    const theta = (2 * Math.PI * i) / samples - Math.PI / 2;
    const r = r0 + amp * Math.cos(lobes * theta);
    pts.push([cx + r * Math.cos(theta), cy + r * Math.sin(theta)]);
  }
  const cmds: string[] = [`M ${pts[0][0].toFixed(2)} ${pts[0][1].toFixed(2)}`];
  for (let i = 0; i < samples; i++) {
    const p0 = pts[(i - 1 + samples) % samples];
    const p1 = pts[i];
    const p2 = pts[(i + 1) % samples];
    const p3 = pts[(i + 2) % samples];
    const c1x = p1[0] + (p2[0] - p0[0]) / 6;
    const c1y = p1[1] + (p2[1] - p0[1]) / 6;
    const c2x = p2[0] - (p3[0] - p1[0]) / 6;
    const c2y = p2[1] - (p3[1] - p1[1]) / 6;
    cmds.push(
      `C ${c1x.toFixed(2)} ${c1y.toFixed(2)}, ${c2x.toFixed(2)} ${c2y.toFixed(2)}, ${p2[0].toFixed(2)} ${p2[1].toFixed(2)}`
    );
  }
  cmds.push("Z");
  return cmds.join(" ");
}

export const COOKIE_12_FAB_PATH = buildPolarClosedBezierPath(50, 50, 42.5, 4.3, 12, 72);
export const CIRCLE_FAB_PATH = buildPolarClosedBezierPath(50, 50, 43.0, 0.0, 12, 72);
export const BACKDROP_COOKIE_12_PATH = buildPolarClosedBezierPath(100, 100, 84.0, 8.5, 12, 72);

export function buildWavyProgressPath(
  width: number,
  ratio: number,
  phase = 0,
  yMid = 8,
  amp = 2.3,
  wavelength = 14
): { waveD: string; trackX1: number; trackX2: number; endDotX: number } {
  const start = 3;
  const end = width - 3;
  const clamped = Math.max(0, Math.min(1, ratio));
  const split = start + (end - start) * clamped;
  const pts: string[] = [];
  for (let x = start; x <= split; x += 2) {
    const y = yMid + amp * Math.sin(((x - start) / wavelength) * 2 * Math.PI + phase);
    pts.push(`${x.toFixed(1)} ${y.toFixed(2)}`);
  }
  if (split > start) {
    const yEnd = yMid + amp * Math.sin(((split - start) / wavelength) * 2 * Math.PI + phase);
    pts.push(`${split.toFixed(1)} ${yEnd.toFixed(2)}`);
  }
  return {
    waveD: pts.length > 0 ? `M ${pts.join(" L ")}` : "",
    trackX1: Math.min(end - 5, split + 8),
    trackX2: end - 7,
    endDotX: end,
  };
}

export function buildSmoothSparklinePaths(
  values: readonly number[],
  width = 280,
  height = 56
): { line: string; area: string } {
  const safe = values.length >= 2 ? values : [0, 0];
  const maxVal = Math.max(1024, ...safe);
  const step = width / (safe.length - 1);
  const pts: [number, number][] = safe.map((v, i) => [
    i * step,
    height - 5 - (Math.max(0, v) / maxVal) * (height - 14),
  ]);
  let d = `M ${pts[0][0].toFixed(1)} ${pts[0][1].toFixed(1)}`;
  for (let i = 0; i < pts.length - 1; i++) {
    const p0 = pts[Math.max(0, i - 1)];
    const p1 = pts[i];
    const p2 = pts[i + 1];
    const p3 = pts[Math.min(pts.length - 1, i + 2)];
    const c1x = p1[0] + (p2[0] - p0[0]) / 6;
    const c1y = p1[1] + (p2[1] - p0[1]) / 6;
    const c2x = p2[0] - (p3[0] - p1[0]) / 6;
    const c2y = p2[1] - (p3[1] - p1[1]) / 6;
    d += ` C ${c1x.toFixed(1)} ${c1y.toFixed(1)}, ${c2x.toFixed(1)} ${c2y.toFixed(1)}, ${p2[0].toFixed(1)} ${p2[1].toFixed(1)}`;
  }
  return {
    line: d,
    area: `${d} L ${width} ${height} L 0 ${height} Z`,
  };
}

export function formatRatePerSec(bytesPerSec: number): { value: string; unit: string } {
  if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 0) {
    return { value: "0", unit: "KB/s" };
  }
  const mb = 1024 * 1024;
  const kb = 1024;
  if (bytesPerSec >= mb) {
    return { value: (bytesPerSec / mb).toFixed(1), unit: "MB/s" };
  }
  if (bytesPerSec >= kb) {
    const v = bytesPerSec / kb;
    return { value: v >= 100 ? v.toFixed(0) : v.toFixed(1), unit: "KB/s" };
  }
  return { value: Math.round(bytesPerSec).toString(), unit: "B/s" };
}
