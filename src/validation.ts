export interface ValidationResult {
  ok: boolean;
  value?: string;
  error?: string;
}

export function splitBatchInput(raw: string): string[] {
  return Array.from(
    new Set(
      raw
        .split(/[\n,;\s]+/)
        .map((s) => s.trim())
        .filter(Boolean)
    )
  );
}

const FORBIDDEN_RE = /[\x00-\x1f\x7f\s,;'"`\\$(){}<>|&]/;
const IPV4_RE = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/;
const IFACE_RE = /^[a-zA-Z][a-zA-Z0-9_-]{0,15}$/;

export function isValidIpv4(ip: string): boolean {
  const m = IPV4_RE.exec(ip);
  if (!m) return false;
  return m.slice(1).every((oct) => {
    const n = Number(oct);
    return n >= 0 && n <= 255 && String(n) === oct;
  });
}

export function isValidHostname(host: string): boolean {
  const clean = host.trim().replace(/\.$/, "").toLowerCase();
  if (!clean || clean.length > 253) return false;
  if (clean.startsWith("-") || clean.startsWith(".") || clean.includes("..")) {
    return false;
  }
  if (FORBIDDEN_RE.test(clean)) return false;
  const labels = clean.split(".");
  return labels.every(
    (label) =>
      label.length >= 1 &&
      label.length <= 63 &&
      !label.startsWith("-") &&
      !label.endsWith("-") &&
      /^[a-z0-9-]+$/.test(label)
  );
}

export function validateDomainInput(raw: string): ValidationResult {
  const trimmed = raw.trim();
  if (!trimmed) return { ok: false, error: "域名不能为空" };
  if (FORBIDDEN_RE.test(trimmed)) {
    return { ok: false, error: `域名包含非法或注入风险字符：${trimmed}` };
  }
  const stripped = trimmed
    .replace(/^https?:\/\//i, "")
    .split("/")[0]
    .split(":")[0]
    .replace(/^(\*\.|\+\.|\.)/, "")
    .replace(/\.$/, "")
    .toLowerCase();

  if (isValidIpv4(stripped)) {
    return { ok: false, error: "请将 IP 地址添加到内网排除网段（CIDR）而非域名列表" };
  }
  if (!isValidHostname(stripped)) {
    return { ok: false, error: `无效域名格式：${trimmed}` };
  }
  return { ok: true, value: stripped };
}

export function validateCidrInput(raw: string): ValidationResult {
  const trimmed = raw.trim();
  if (!trimmed || FORBIDDEN_RE.test(trimmed)) {
    return { ok: false, error: `无效 CIDR 网段：${trimmed}` };
  }
  const parts = trimmed.split("/");
  if (parts.length !== 2) {
    return { ok: false, error: "CIDR 格式应为 IP/掩码（如 10.0.0.0/8）" };
  }
  const [ip, prefixStr] = parts;
  if (!/^\d{1,3}$/.test(prefixStr)) {
    return { ok: false, error: `掩码长度非法：${trimmed}` };
  }
  const prefix = Number(prefixStr);
  if (prefix === 0) {
    return {
      ok: false,
      error: "安全限制：禁止排除 0.0.0.0/0 或 ::/0（会导致全部流量绕过 TUN）",
    };
  }
  if (isValidIpv4(ip)) {
    if (prefix > 32) return { ok: false, error: "IPv4 CIDR 掩码不能超过 32" };
    return { ok: true, value: `${ip}/${prefix}` };
  }
  if (ip.includes(":") && /^[0-9a-fA-F:]+$/.test(ip)) {
    if (prefix > 128) return { ok: false, error: "IPv6 CIDR 掩码不能超过 128" };
    return { ok: true, value: `${ip}/${prefix}` };
  }
  return { ok: false, error: `CIDR 中的 IP 地址无效：${ip}` };
}

export function validateInterfaceNameInput(raw: string): ValidationResult {
  const trimmed = raw.trim();
  if (!IFACE_RE.test(trimmed)) {
    return { ok: false, error: "网卡名仅允许字母开头，如 en0、en1" };
  }
  return { ok: true, value: trimmed };
}

export function validateDnsServerInput(raw: string): ValidationResult {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > 256 || FORBIDDEN_RE.test(trimmed)) {
    return { ok: false, error: `DNS 地址包含非法字符：${trimmed}` };
  }
  if (trimmed.toLowerCase() === "system") {
    return { ok: true, value: "system" };
  }
  if (trimmed.startsWith("dhcp://")) {
    const ifaceRes = validateInterfaceNameInput(trimmed.slice("dhcp://".length));
    return ifaceRes.ok
      ? { ok: true, value: `dhcp://${ifaceRes.value}` }
      : { ok: false, error: ifaceRes.error };
  }
  if (isValidIpv4(trimmed)) {
    return { ok: true, value: trimmed };
  }
  const portMatch = /^(\d{1,3}(?:\.\d{1,3}){3}):(\d{1,5})$/.exec(trimmed);
  if (portMatch) {
    const port = Number(portMatch[2]);
    if (isValidIpv4(portMatch[1]) && port >= 1 && port <= 65535) {
      return { ok: true, value: trimmed };
    }
    return { ok: false, error: `DNS IP 或端口无效：${trimmed}` };
  }
  if (/^(udp|tcp|tls|https|quic):\/\//i.test(trimmed)) {
    const rest = trimmed.replace(/^(udp|tcp|tls|https|quic):\/\//i, "");
    const authority = rest.split("/")[0];
    const host = authority.split(":")[0];
    if (isValidIpv4(host) || isValidHostname(host)) {
      return { ok: true, value: trimmed };
    }
    return { ok: false, error: `DNS 主机名无效：${trimmed}` };
  }
  return {
    ok: false,
    error: "DNS 格式不支持（请填写内网 IP、IP:端口、dhcp://en0 或 DoH/DoT 地址）",
  };
}

export function validateDiagnosticTargetInput(raw: string): ValidationResult {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > 512) {
    return { ok: false, error: "诊断目标为空或超过 512 字符" };
  }
  if (trimmed.startsWith("-")) {
    return { ok: false, error: `诊断目标不能以 '-' 开头：${trimmed}` };
  }
  if (/[\x00-\x1f\x7f\s]/.test(trimmed)) {
    return { ok: false, error: `诊断目标包含非法空白字符：${trimmed}` };
  }
  if (trimmed.includes("://") && !/^https?:\/\//i.test(trimmed)) {
    return { ok: false, error: `安全限制：仅允许 http/https 协议（${trimmed}）` };
  }
  const rest = trimmed.replace(/^https?:\/\//i, "");
  const authority = rest.split("/")[0];
  if (!authority || authority.includes("@")) {
    return { ok: false, error: `目标格式非法或包含内嵌凭证：${trimmed}` };
  }
  const [host, portStr] = authority.split(":");
  if (portStr !== undefined) {
    const p = Number(portStr);
    if (!/^\d+$/.test(portStr) || p < 1 || p > 65535) {
      return { ok: false, error: `端口号无效：${trimmed}` };
    }
  }
  if (!isValidIpv4(host) && !isValidHostname(host)) {
    return { ok: false, error: `无效域名或 IP：${trimmed}` };
  }
  return { ok: true, value: trimmed };
}
