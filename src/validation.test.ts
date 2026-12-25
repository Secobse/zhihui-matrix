import { describe, expect, it } from "vitest";
import {
  splitBatchInput,
  validateCidrInput,
  validateDiagnosticTargetInput,
  validateDnsServerInput,
  validateDomainInput,
  validateInterfaceNameInput,
} from "./validation";

describe("splitBatchInput", () => {
  it("splits comma, semicolon, whitespace, and newline lists and deduplicates", () => {
    expect(
      splitBatchInput("a.corp.com, b.corp.com\nc.corp.com; a.corp.com  ")
    ).toEqual(["a.corp.com", "b.corp.com", "c.corp.com"]);
  });
});

describe("validateDomainInput", () => {
  it("normalizes valid domains, wildcards, and URLs", () => {
    expect(validateDomainInput("https://Test.Company.com:8443/api")).toEqual({
      ok: true,
      value: "test.company.com",
    });
    expect(validateDomainInput("*.corp.local.")).toEqual({
      ok: true,
      value: "corp.local",
    });
    expect(validateDomainInput("+.internal.dev")).toEqual({
      ok: true,
      value: "internal.dev",
    });
  });

  it("rejects rule injection, JS injection, and IP literals", () => {
    expect(validateDomainInput("evil.com,PROXY").ok).toBe(false);
    expect(validateDomainInput('evil.com";alert(1)').ok).toBe(false);
    expect(validateDomainInput("evil.com\n- MATCH,DIRECT").ok).toBe(false);
    expect(validateDomainInput("10.10.0.1").ok).toBe(false);
    expect(validateDomainInput("-bad.com").ok).toBe(false);
    expect(validateDomainInput("bad..com").ok).toBe(false);
  });
});

describe("validateCidrInput", () => {
  it("accepts private IPv4 and IPv6 CIDRs", () => {
    expect(validateCidrInput("10.0.0.0/8")).toEqual({
      ok: true,
      value: "10.0.0.0/8",
    });
    expect(validateCidrInput("172.16.0.0/12").ok).toBe(true);
    expect(validateCidrInput("fd00::/8").ok).toBe(true);
  });

  it("rejects full-internet exclusion and malformed CIDRs", () => {
    expect(validateCidrInput("0.0.0.0/0").ok).toBe(false);
    expect(validateCidrInput("::/0").ok).toBe(false);
    expect(validateCidrInput("10.0.0.0/33").ok).toBe(false);
    expect(validateCidrInput("10.0.0.1").ok).toBe(false);
    expect(validateCidrInput("10.0.0.0/8,DIRECT").ok).toBe(false);
  });
});

describe("validateDnsServerInput & validateInterfaceNameInput", () => {
  it("accepts IP, IP:port, dhcp://enX, system, and DoH", () => {
    expect(validateDnsServerInput("10.10.0.53").ok).toBe(true);
    expect(validateDnsServerInput("10.10.0.53:5353").ok).toBe(true);
    expect(validateDnsServerInput("dhcp://en1")).toEqual({
      ok: true,
      value: "dhcp://en1",
    });
    expect(validateDnsServerInput("system").ok).toBe(true);
    expect(
      validateDnsServerInput("https://dns.corp.local/dns-query").ok
    ).toBe(true);
  });

  it("rejects shell metacharacters and invalid schemes", () => {
    expect(validateDnsServerInput("dhcp://en0;id").ok).toBe(false);
    expect(validateDnsServerInput("file:///etc/passwd").ok).toBe(false);
    expect(validateDnsServerInput("10.10.0.53:0").ok).toBe(false);
    expect(validateInterfaceNameInput("../en0").ok).toBe(false);
  });
});

describe("validateDiagnosticTargetInput", () => {
  it("accepts http(s) URLs, domains, and IP:port", () => {
    expect(
      validateDiagnosticTargetInput("https://api.test.corp.com:8443/health").ok
    ).toBe(true);
    expect(validateDiagnosticTargetInput("10.10.1.2:8080").ok).toBe(true);
    expect(validateDiagnosticTargetInput("test.corp.local").ok).toBe(true);
  });

  it("rejects flag injection, non-http schemes, and embedded credentials", () => {
    expect(validateDiagnosticTargetInput("--output=/tmp/pwn").ok).toBe(false);
    expect(validateDiagnosticTargetInput("-K").ok).toBe(false);
    expect(validateDiagnosticTargetInput("file:///etc/passwd").ok).toBe(false);
    expect(validateDiagnosticTargetInput("gopher://127.0.0.1:6379").ok).toBe(
      false
    );
    expect(
      validateDiagnosticTargetInput("http://user:pass@corp.com").ok
    ).toBe(false);
  });
});
