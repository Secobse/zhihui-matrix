use crate::proxy_engine::types::{proxy_root_dir, ProxyUserRule};
use crate::security::{atomic_write_file, validate_and_normalize_domain, validate_cidr};
use std::fs;
use std::path::{Path, PathBuf};

/// Built-in AI Web & IDE dedicated suffixes silently routed to the `🤖 AI` group ahead of the
/// subscription's own rules (never shown in the UI). Covers Web portals, SSO/OAuth endpoints that
/// would otherwise taint Google AI cookies with another region, and AI CLI / IDE backends.
pub const AI_DEDICATED_DOMAINS: &[&str] = &[
    // OpenAI / ChatGPT / Sora / Codex Web + FeatureGate, Auth & Static CDN
    "openai.com",
    "chatgpt.com",
    "sora.com",
    "oaistatic.com",
    "oaiusercontent.com",
    "openaiapi-site.azureedge.net",
    "featuregates.org",
    "livekit.cloud",
    "arkoselabs.com",
    "auth0.com",
    // Anthropic / Claude Code CLI, MCP & Web
    "anthropic.com",
    "claude.ai",
    "claude.com",
    "claudeusercontent.com",
    // Google Account Auth (prevents HK region cookie tainting Gemini / AI Studio Web)
    "accounts.google.com",
    "myaccount.google.com",
    "oauth2.googleapis.com",
    "oauthaccountmanager.googleapis.com",
    // Google AI Web Suite (Gemini, AI Studio, NotebookLM, Jules, Opal, Stitch, IDX, Antigravity)
    "gemini.google.com",
    "gemini.google",
    "aistudio.google.com",
    "makersuite.google.com",
    "notebooklm.google.com",
    "notebooklm.google",
    "jules.google.com",
    "jules.google",
    "labs.google",
    "antigravity.google",
    "ai.google",
    "deepmind.google",
    "opal.google",
    "idx.google",
    "firebase.studio",
    "stitch.withgoogle.com",
    "gemini.gstatic.com",
    // Google Gemini / Cloud Code / Antigravity Backend RPC & SSE Streams
    "generativelanguage.googleapis.com",
    "aicode.googleapis.com",
    "cloudaicompanion.googleapis.com",
    "cloudcode-pa.googleapis.com",
    "daily-cloudcode-pa.googleapis.com",
    "autopush-cloudcode-pa.googleapis.com",
    "jetski-webchannel.googleapis.com",
    "proactivebackend-pa.googleapis.com",
    "stitch.googleapis.com",
    "signaler-pa.googleapis.com",
    "robinfrontend-pa.googleapis.com",
    "alkalimakersuite-pa.clients6.google.com",
    "appsgenaiserver-pa.clients6.google.com",
    "aicode.clients6.google.com",
    // xAI / Grok standalone Web (x.com stays on daily HK per user preference)
    "grok.com",
    "x.ai",
    // AI Coding CLIs, Desktop IDEs, App Builders & Agent Platforms
    "cursor.sh",
    "cursor.com",
    "cursorapi.com",
    "cursor-cdn.com",
    "windsurf.com",
    "windsurf.ai",
    "codeium.com",
    "githubcopilot.com",
    "copilot.microsoft.com",
    "opencode.ai",
    "ampcode.com",
    "augmentcode.com",
    "continue.dev",
    "supermaven.com",
    "tabnine.com",
    "sourcegraph.com",
    "zed.dev",
    "kilo.ai",
    "nousresearch.com",
    "v0.dev",
    "v0.app",
    "bolt.new",
    "lovable.dev",
    "devin.ai",
    "cognition.ai",
    "manus.im",
    "genspark.ai",
    // AI Search, Aggregators, Overseas Model APIs & Creative Web Platforms
    "z.ai",
    "moonshot.ai",
    "minimax.io",
    "hailuoai.video",
    "qwen.ai",
    "novita.ai",
    "cerebras.ai",
    "sambanova.ai",
    "hyperbolic.xyz",
    "chutes.ai",
    "perplexity.ai",
    "pplx.ai",
    "poe.com",
    "poecdn.net",
    "openrouter.ai",
    "huggingface.co",
    "hf.co",
    "mistral.ai",
    "cohere.com",
    "groq.com",
    "together.ai",
    "fireworks.ai",
    "replicate.com",
    "dify.ai",
    "midjourney.com",
    "runwayml.com",
    "suno.com",
    "suno.ai",
    "udio.com",
    "elevenlabs.io",
    "heygen.com",
];

/// Matches both `*.googleapis.com` and `*.clients6.google.com` Google AI / Workspace / Antigravity
/// streaming WebChannel & gRPC-Web gateways (e.g. `signaler-pa.clients6.google.com`, `daily-cloudcode-pa.googleapis.com`).
pub const AI_DEDICATED_KEYWORDS: &[&str] = &[
    "cloudcode-pa",
    "jetski-",
    "alkalimakersuite",
    "signaler-pa",
    "robinfrontend-pa",
    "proactivebackend-pa",
    "appsgenaiserver-pa",
    "notebooklm-pa",
    "jules-pa",
    "aisandbox-pa",
    "codeassist-pa",
    "exoskeleton-pa",
    "cloudaicompanion",
];

/// macOS connectivity probes, APNs push, NTP clock sync, WebRTC STUN and RFC 6761 reserved names
/// that must bypass Fake-IP so captive-portal / DNS-hijack probes get honest answers (`NXDOMAIN`).
pub const SYSTEM_FAKE_IP_BYPASS_PATTERNS: &[&str] = &[
    "+.lan",
    "+.local",
    "+.localhost",
    "+.localdomain",
    "+.home.arpa",
    "+.arpa",
    "+.invalid",
    "+.internal",
    "+.test",
    "+.example",
    "localhost.ptlogin2.qq.com",
    "captive.apple.com",
    "time.apple.com",
    "+.push.apple.com",
    "time.*.com",
    "ntp.*.com",
    "stun.*.*",
    "stun.*.*.*",
    "+.stun.twilio.com",
    "*.msftncsi.com",
    "www.msftconnecttest.com",
];

/// Domestic long-lived endpoints resolved to real IPs (not Fake-IP) so their sockets keep working
/// when TUN is toggled off (e.g. Hermes WeChat iLink channel and Zhipu GLM bypass `:17990`).
pub const DOMESTIC_REAL_IP_PATTERNS: &[&str] = &["+.cn", "+.qq.com", "+.weixin.qq.com", "+.wechat.com"];

/// Rule targets a user rule may point at besides any live proxy-group name.
pub const USER_RULE_TARGET_CODES: [&str; 4] = ["DIRECT", "MAIN", "AI", "REJECT"];

pub fn is_builtin_ai_domain(host: &str) -> bool {
    let h = host.trim();
    if h.is_empty() {
        return false;
    }
    let low = h.to_ascii_lowercase();
    AI_DEDICATED_DOMAINS
        .iter()
        .any(|d| crate::network::domain_matches_pattern(&low, d))
        || AI_DEDICATED_KEYWORDS.iter().any(|kw| low.contains(kw))
}

/// Identifies low-multiplier shared budget nodes (e.g. `[0.2]`, `0.2x`, `日用`) so auto-failover
/// groups try full-tier nodes first and keep budget nodes as a last-resort heterogeneous backup.
pub fn is_low_multiplier_budget_node(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    [
        "[0.1]", "[0.2]", "[0.3]", "[0.5]", "0.1x", "0.2x", "0.3x", "0.5x", "0.1倍", "0.2倍",
        "0.3倍", "0.5倍", "低倍率", "日用",
    ]
    .iter()
    .any(|kw| low.contains(kw))
}

pub fn user_rules_path() -> PathBuf {
    proxy_root_dir().join("user_rules.json")
}

/// One-level undo backup of the previous rules / intranet suffixes (`<file>.prev`).
pub fn undo_backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".prev");
    path.with_file_name(name)
}

/// Copies the current file to its `.prev` slot before a user edit (no-op if it does not exist).
pub fn backup_before_edit(path: &Path) {
    if let Ok(bytes) = fs::read(path) {
        let _ = atomic_write_file(&undo_backup_path(path), &bytes, true);
    }
}

pub fn load_user_rules() -> Vec<ProxyUserRule> {
    fs::read_to_string(user_rules_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn normalize_target(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    let upper = t.to_ascii_uppercase();
    if USER_RULE_TARGET_CODES.contains(&upper.as_str()) {
        return Ok(upper);
    }
    if t.is_empty() || t.chars().count() > 64 || t.contains(',') || t.contains('\n') {
        return Err(format!("出站目标非法: {}", raw));
    }
    Ok(t.to_string())
}

pub fn validate_user_rules(rules: Vec<ProxyUserRule>) -> Result<Vec<ProxyUserRule>, String> {
    if rules.len() > 200 {
        return Err("自定义规则最多支持 200 条".to_string());
    }
    let mut sanitized = Vec::with_capacity(rules.len());
    for (idx, mut r) in rules.into_iter().enumerate() {
        let kind = r.kind.trim().to_uppercase();
        if !matches!(
            kind.as_str(),
            "DOMAIN-SUFFIX" | "DOMAIN" | "DOMAIN-KEYWORD" | "IP-CIDR" | "PROCESS-NAME"
        ) {
            return Err(format!("第 {} 条规则类型非法: {}", idx + 1, kind));
        }
        let payload = r.payload.trim().to_string();
        if payload.is_empty() || payload.len() > 128 || payload.contains(',') {
            return Err(format!("第 {} 条规则匹配值非法", idx + 1));
        }
        match kind.as_str() {
            "DOMAIN-SUFFIX" | "DOMAIN" => {
                validate_and_normalize_domain(&payload)?;
            }
            "IP-CIDR" => {
                validate_cidr(&payload)?;
            }
            _ => {}
        }
        let target = normalize_target(&r.target).map_err(|e| format!("第 {} 条规则{}", idx + 1, e))?;
        if r.id.trim().is_empty() {
            r.id = format!("ur_{}_{}", chrono::Utc::now().timestamp_millis(), idx);
        }
        r.kind = kind;
        r.payload = payload;
        r.target = target;
        sanitized.push(r);
    }
    Ok(sanitized)
}

pub fn validate_and_save_user_rules(
    rules: Vec<ProxyUserRule>,
) -> Result<Vec<ProxyUserRule>, String> {
    let sanitized = validate_user_rules(rules)?;
    let path = user_rules_path();
    backup_before_edit(&path);
    let bytes = serde_json::to_vec_pretty(&sanitized)
        .map_err(|e| format!("序列化用户规则失败: {}", e))?;
    atomic_write_file(&path, &bytes, true)?;
    Ok(sanitized)
}

/// Resolves a user rule target code into a concrete outbound present in the synthesized config.
/// Unknown group names fall back to the main group so switching subscriptions never breaks the config.
pub fn resolve_rule_outbound(
    target: &str,
    main_group: &str,
    ai_group: &str,
    known_groups: &[String],
) -> String {
    match target {
        "DIRECT" => "DIRECT".to_string(),
        "REJECT" => "REJECT".to_string(),
        "AI" => ai_group.to_string(),
        "MAIN" => main_group.to_string(),
        other if known_groups.iter().any(|g| g == other) => other.to_string(),
        _ => main_group.to_string(),
    }
}

pub fn format_user_rule_line(r: &ProxyUserRule, outbound: &str) -> Option<String> {
    if !r.enabled {
        return None;
    }
    if r.kind == "IP-CIDR" {
        let kind = if r.payload.contains(':') { "IP-CIDR6" } else { "IP-CIDR" };
        Some(format!("{},{},{},no-resolve", kind, r.payload, outbound))
    } else {
        Some(format!("{},{},{}", r.kind, r.payload, outbound))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(kind: &str, payload: &str, target: &str) -> ProxyUserRule {
        ProxyUserRule {
            id: String::new(),
            kind: kind.to_string(),
            payload: payload.to_string(),
            target: target.to_string(),
            enabled: true,
            note: String::new(),
        }
    }

    #[test]
    fn user_rule_targets_accept_codes_and_group_names() {
        let ok = validate_user_rules(vec![
            rule("domain-suffix", "example.com", "ai"),
            rule("DOMAIN", "a.example.com", "JP"),
            rule("IP-CIDR", "10.1.0.0/16", "direct"),
        ])
        .unwrap();
        assert_eq!(ok[0].target, "AI");
        assert_eq!(ok[1].target, "JP");
        assert_eq!(ok[2].target, "DIRECT");
        assert!(validate_user_rules(vec![rule("DOMAIN", "x.com", "A,B")]).is_err());
        assert!(validate_user_rules(vec![rule("GEOIP", "CN", "DIRECT")]).is_err());
    }

    #[test]
    fn rule_outbound_falls_back_to_main_for_unknown_groups() {
        let groups = vec!["Proxies".to_string(), "JP".to_string()];
        assert_eq!(resolve_rule_outbound("JP", "Proxies", "🤖 AI", &groups), "JP");
        assert_eq!(resolve_rule_outbound("Gone", "Proxies", "🤖 AI", &groups), "Proxies");
        assert_eq!(resolve_rule_outbound("AI", "Proxies", "🤖 AI", &groups), "🤖 AI");
        let r = rule("IP-CIDR", "fd00::/8", "DIRECT");
        assert_eq!(
            format_user_rule_line(&r, "DIRECT").unwrap(),
            "IP-CIDR6,fd00::/8,DIRECT,no-resolve"
        );
    }

    #[test]
    fn builtin_ai_and_budget_detection() {
        assert!(is_builtin_ai_domain("daily-cloudcode-pa.googleapis.com"));
        assert!(is_builtin_ai_domain("signaler-pa.clients6.google.com"));
        assert!(is_builtin_ai_domain("api.anthropic.com"));
        assert!(!is_builtin_ai_domain("www.google.com"));
        assert!(is_low_multiplier_budget_node("🇯🇵 日用 专线 日本[0.2]"));
        assert!(!is_low_multiplier_budget_node("🇯🇵 高级 专线 日本 01"));
    }
}
