use super::types::{GoogleAiAgyBucketItem, ParsedAgyUsageSnapshot};
use chrono::{DateTime, NaiveDateTime, Utc};
use regex::Regex;
use serde_json::Value;
use std::cmp::Ordering;
use std::sync::OnceLock;

/// Official `agy` emits `"1970-01-01T00:00:00Z"` (epoch 0) for untouched 100% buckets.
const EPOCH_ZERO_GUARD_SECS: i64 = 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModelFamily { Gemini, ClaudeOnly, GptOnly, ThirdParty, Other }

#[derive(Debug, Clone)]
struct RawBucketDraft {
    id: String,
    group_name: String,
    raw_name: String,
    window: String,
    family: ModelFamily,
    remaining_pct: f64,
    resets_at: Option<String>,
}

/// Parses output from `agy usage --json`, `agy -p "/usage" --output-format json`,
/// or plain-text fallback when JSON is absent.
pub fn parse_agy_usage_output(raw_output: &str) -> Result<ParsedAgyUsageSnapshot, String> {
    static ANSI_RE: OnceLock<Regex> = OnceLock::new();
    let cleaned = ANSI_RE.get_or_init(|| Regex::new(r"\x1b\[[0-9;]*[A-Za-z]").unwrap()).replace_all(raw_output, "");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return Err("本地 agy 返回内容为空，未能解析配额数据".to_string());
    }

    let mut json_err: Option<String> = None;
    for (idx, _) in trimmed.match_indices('{') {
        let mut stream = serde_json::Deserializer::from_str(&trimmed[idx..]).into_iter::<Value>();
        let Some(Ok(val)) = stream.next().filter(|r| r.as_ref().map(|v| v.is_object()).unwrap_or(false)) else {
            continue;
        };
        if json_err.is_none() {
            json_err = val.get("error").and_then(|e| {
                e.as_str().or_else(|| e.get("message").and_then(Value::as_str))
                    .map(str::trim).filter(|s| !s.is_empty()).map(ToString::to_string)
            });
        }
        if let Some(snap) = parse_snapshot_from_json(&val) {
            return Ok(snap);
        }
    }

    if let Some(snap) = parse_plain_text_usage(trimmed) {
        return Ok(snap);
    }
    if let Some(msg) = json_err {
        return Err(format!("agy 返回错误: {}", msg));
    }
    Err("未能从本地 agy 输出中识别有效的模型配额桶信息".to_string())
}

fn parse_snapshot_from_json(root: &Value) -> Option<ParsedAgyUsageSnapshot> {
    let scopes: Vec<&Value> = [
        Some(root), root.get("command").and_then(|c| c.get("data")), root.get("command"),
        root.get("data"), root.get("usage"), root.get("quota"), root.get("result"),
    ].into_iter().flatten().collect();

    let (mut plan_label, mut plan_tier) = extract_plan_info(&scopes);
    let (credits_rem, credits_tot) = extract_credits_info(&scopes);

    for scope in &scopes {
        let drafts = extract_bucket_drafts(scope);
        if !drafts.is_empty() {
            if plan_label.is_none() && plan_tier.is_none() && looks_like_starter_quota_scope(scope, &drafts) {
                plan_label = Some("Antigravity Starter Quota".to_string());
                plan_tier = Some("custom".to_string());
            }
            return Some(finalize_snapshot(drafts, plan_label, plan_tier, credits_rem, credits_tot));
        }
    }
    for key in ["response", "output", "text", "content", "result", "message"] {
        if let Some(Ok(mut nested)) = root.get(key).and_then(Value::as_str).map(parse_agy_usage_output) {
            nested.detected_plan_label = nested.detected_plan_label.or(plan_label);
            nested.normalized_plan_tier = nested.normalized_plan_tier.or(plan_tier);
            nested.credits_remaining = nested.credits_remaining.or(credits_rem);
            nested.credits_total = nested.credits_total.or(credits_tot);
            return Some(nested);
        }
    }
    None
}

fn extract_plan_info(scopes: &[&Value]) -> (Option<String>, Option<String>) {
    let (mut raw_label, mut raw_tier) = (None, None);
    let plan_keys = ["plan", "plan_name", "planName", "plan_label", "planLabel", "subscriptionPlan"];
    for s in scopes {
        for c in [Some(*s), s.get("account"), s.get("subscription"), s.get("user")].into_iter().flatten() {
            if raw_label.is_none() {
                for k in plan_keys {
                    if let Some(v) = c.get(k) {
                        if let Some(txt) = v.as_str().map(str::trim).filter(|x| !x.is_empty()) {
                            raw_label = Some(txt.to_string());
                            break;
                        } else if v.is_object() {
                            raw_label = first_str(v, &["name", "label", "title"]);
                            raw_tier = raw_tier.or_else(|| first_str(v, &["tier", "id"]));
                        }
                    }
                }
            }
            raw_tier = raw_tier.or_else(|| first_str(c, &["tier", "plan_tier", "planTier"]));
        }
    }
    let tier = raw_tier.as_deref().and_then(normalize_plan_tier).or_else(|| raw_label.as_deref().and_then(normalize_plan_tier));
    let label = raw_label.or_else(|| tier.clone()).or(raw_tier).map(|s| prettify_plan_label(&s));
    (label, tier)
}

fn looks_like_starter_quota_scope(scope: &Value, drafts: &[RawBucketDraft]) -> bool {
    if drafts.len() != 1 || drafts[0].window != "7d" || drafts[0].family != ModelFamily::Gemini {
        return false;
    }
    let Some(groups) = scope.get("groups").and_then(Value::as_array) else {
        return false;
    };
    if groups.len() != 1 {
        return false;
    }
    let desc = groups[0]
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    desc.contains("helium") && !desc.contains("neon") && !desc.contains("carbon")
}

fn normalize_plan_tier(raw: &str) -> Option<String> {
    let l = raw.to_ascii_lowercase();
    if l.contains("ultra") { Some("ultra".to_string()) }
    else if l.contains("pro") || l.contains("premium") { Some("pro".to_string()) }
    else if l.contains("plus") { Some("plus".to_string()) }
    else if l.contains("starter") || l.contains("free") { Some("custom".to_string()) }
    else { None }
}

fn prettify_plan_label(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "pro" => "Google AI Pro".to_string(),
        "ultra" => "Google AI Ultra".to_string(),
        "plus" => "Google AI Plus".to_string(),
        _ => raw.trim().to_string(),
    }
}

fn extract_credits_info(scopes: &[&Value]) -> (Option<i64>, Option<i64>) {
    let (mut rem, mut tot) = (None, None);
    let rem_keys = ["remaining", "available", "balance", "left", "remaining_credits", "remainingCredits", "credits_remaining", "creditsRemaining"];
    let tot_keys = ["total", "limit", "quota", "max", "credits_total", "creditsTotal"];
    for s in scopes {
        if let Some(cr) = s.get("credits") {
            if let Some(n) = val_to_i64(cr) { rem = rem.or(Some(n)); }
            else if cr.is_object() {
                rem = rem.or_else(|| rem_keys.iter().find_map(|k| cr.get(*k).and_then(val_to_i64)));
                tot = tot.or_else(|| tot_keys.iter().find_map(|k| cr.get(*k).and_then(val_to_i64)));
            }
        }
        rem = rem.or_else(|| ["remaining_credits", "remainingCredits", "credits_remaining", "creditsRemaining"].iter().find_map(|k| s.get(*k).and_then(val_to_i64)));
        tot = tot.or_else(|| ["credits_total", "creditsTotal"].iter().find_map(|k| s.get(*k).and_then(val_to_i64)));
    }
    (rem, tot)
}

/// Applies `/credits` JSON output onto an existing usage snapshot (`remaining_credits` + Ultra inference).
pub fn apply_credits_command_output(raw_output: &str, snap: &mut ParsedAgyUsageSnapshot) {
    for (idx, _) in raw_output.match_indices('{') {
        let mut stream = serde_json::Deserializer::from_str(&raw_output[idx..]).into_iter::<Value>();
        let Some(Ok(root)) = stream.next().filter(|r| r.as_ref().map(|v| v.is_object()).unwrap_or(false)) else { continue };
        let cmd_obj = root.get("command");
        let is_credits_cmd = cmd_obj.and_then(|c| c.get("name")).and_then(Value::as_str).map(|n| n.eq_ignore_ascii_case("credits")).unwrap_or(false);
        let data = cmd_obj.and_then(|c| c.get("data")).unwrap_or(&root);
        let rem = ["remaining_credits", "remainingCredits", "credits_remaining", "creditsRemaining"].iter().find_map(|k| data.get(*k).and_then(val_to_i64));
        if !is_credits_cmd && rem.is_none() { continue; }
        if let Some(c) = rem { snap.credits_remaining = Some(c); }
        let has_upgrade = ["upgrade_uri", "upgradeUri"].iter().any(|k| data.get(*k).and_then(Value::as_str).map(|s| !s.trim().is_empty()).unwrap_or(false));
        let multi_paid = snap.buckets.len() >= 2 && snap.buckets.iter().any(|b| b.window == "5h");
        let ultra_credits = rem.map(|c| c > 1000).unwrap_or(false);
        if is_credits_cmd && rem.is_some() && (!has_upgrade || ultra_credits) && multi_paid && snap.normalized_plan_tier.is_none() {
            snap.normalized_plan_tier = Some("ultra".to_string());
            snap.detected_plan_label = Some("Google AI Ultra".to_string());
        }
        break;
    }
}

fn val_to_i64(v: &Value) -> Option<i64> {
    if let Some(i) = v.as_i64() { return Some(i.max(0)); }
    if let Some(f) = v.as_f64().filter(|f| f.is_finite()) { return Some((f.round() as i64).max(0)); }
    v.as_str()?.trim().replace(',', "").parse::<i64>().ok().map(|i| i.max(0))
}

fn extract_bucket_drafts(scope: &Value) -> Vec<RawBucketDraft> {
    let mut drafts = Vec::new();
    if let Some(groups) = scope.get("groups").and_then(Value::as_array) {
        for (gi, g) in groups.iter().enumerate() {
            let g_name = first_str(g, &["name", "label", "title", "group", "id"]).unwrap_or_else(|| format!("Group {}", gi + 1));
            if let Some(arr) = g.get("buckets").or_else(|| g.get("quotas")).and_then(Value::as_array) {
                for (bi, b) in arr.iter().enumerate() {
                    if let Some(d) = parse_bucket_val(b, Some(&g_name), drafts.len() + bi) { drafts.push(d); }
                }
            }
        }
    }
    if !drafts.is_empty() { return drafts; }
    for key in ["buckets", "quotas", "limits", "pools"] {
        if let Some(arr) = scope.get(key).and_then(Value::as_array) {
            drafts.extend(arr.iter().enumerate().filter_map(|(i, b)| parse_bucket_val(b, None, i)));
            if !drafts.is_empty() { return drafts; }
        }
    }
    drafts
}

fn parse_bucket_val(b: &Value, parent_group: Option<&str>, idx: usize) -> Option<RawBucketDraft> {
    let remaining_pct = extract_remaining_pct(b)?;
    let raw_id = first_str(b, &["id", "bucket_id", "bucketId", "key"]);
    let raw_name = first_str(b, &["name", "label", "title", "displayName", "display_name", "model"])
        .or_else(|| raw_id.clone()).unwrap_or_else(|| format!("Bucket {}", idx + 1));
    let group_name = first_str(b, &["group_name", "groupName", "group", "category", "family"])
        .or_else(|| parent_group.map(ToString::to_string))
        .unwrap_or_else(|| infer_group_name(&raw_name, raw_id.as_deref()));

    let raw_win = first_str(b, &["window", "period", "interval", "duration"]).or_else(|| {
        b.get("window_hours").or_else(|| b.get("windowHours")).and_then(Value::as_u64)
            .map(|h| if h == 168 { "7d".to_string() } else { format!("{}h", h) })
    });
    let combined = format!("{} {} {}", group_name, raw_id.as_deref().unwrap_or(""), raw_name);
    let window = normalize_window(raw_win.as_deref(), &combined);
    let family = classify_family(&combined);
    let id = raw_id.unwrap_or_else(|| synthesize_id(family, &window, idx));

    let reset_keys = ["reset_time", "resetTime", "resets_at", "resetsAt", "reset_at", "resetAt", "nextResetTime"];
    let resets_at = first_str(b, &reset_keys).as_deref().and_then(normalize_reset_timestamp).or_else(|| {
        reset_keys.iter().find_map(|k| b.get(*k).and_then(Value::as_i64)).and_then(|raw| {
            let secs = if raw > 1_000_000_000_000 { raw / 1000 } else { raw };
            (secs > EPOCH_ZERO_GUARD_SECS).then(|| DateTime::from_timestamp(secs, 0).map(|dt| dt.to_rfc3339())).flatten()
        })
    });
    Some(RawBucketDraft { id, group_name, raw_name, window, family, remaining_pct, resets_at })
}

fn extract_remaining_pct(b: &Value) -> Option<f64> {
    let f = |v: &Value| v.as_f64().or_else(|| v.as_str()?.trim().trim_end_matches('%').parse().ok()).filter(|x| x.is_finite());
    if let Some(v) = ["remaining_percent", "remainingPercent", "remaining_percentage", "remainingPercentage", "remaining_pct", "remainingPct"].iter().find_map(|k| b.get(*k).and_then(f)) {
        return Some(round_pct(v));
    }
    if let Some(v) = ["remaining_fraction", "remainingFraction", "fraction"].iter().find_map(|k| b.get(*k).and_then(f)) {
        return Some(round_pct(v * 100.0));
    }
    if let Some(v) = ["used_fraction", "usedFraction"].iter().find_map(|k| b.get(*k).and_then(f)) {
        return Some(round_pct((1.0 - v) * 100.0));
    }
    ["used_percent", "usedPercent"].iter().find_map(|k| b.get(*k).and_then(f)).map(|v| round_pct(100.0 - v))
}

fn round_pct(pct: f64) -> f64 { ((pct.clamp(0.0, 100.0)) * 10.0).round() / 10.0 }

fn first_str(obj: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| obj.get(*k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(ToString::to_string))
}

fn normalize_reset_timestamp(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() || matches!(s.to_ascii_lowercase().as_str(), "0" | "null" | "none" | "n/a" | "-") { return None; }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return (dt.timestamp() > EPOCH_ZERO_GUARD_SECS).then(|| dt.with_timezone(&Utc).to_rfc3339());
    }
    for fmt in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S"] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(s, fmt) {
            let dt = ndt.and_utc();
            return (dt.timestamp() > EPOCH_ZERO_GUARD_SECS).then(|| dt.to_rfc3339());
        }
    }
    None
}

fn classify_family(text: &str) -> ModelFamily {
    let l = text.to_ascii_lowercase();
    let (claude, gpt) = (l.contains("claude") || l.contains("anthropic"), l.contains("gpt") || l.contains("openai"));
    let tp = ["3p", "third-party", "third_party", "third party", "partner", "non-gemini"].iter().any(|k| l.contains(k));
    if tp || (claude && gpt) { ModelFamily::ThirdParty }
    else if claude { ModelFamily::ClaudeOnly }
    else if gpt { ModelFamily::GptOnly }
    else if l.contains("gemini") { ModelFamily::Gemini }
    else { ModelFamily::Other }
}

fn infer_group_name(name: &str, id: Option<&str>) -> String {
    match classify_family(&format!("{} {}", name, id.unwrap_or(""))) {
        ModelFamily::Gemini => "Gemini Models".to_string(),
        ModelFamily::Other => "Models".to_string(),
        _ => "Claude / GPT Models".to_string(),
    }
}

fn normalize_window(raw_win: Option<&str>, hint: &str) -> String {
    let check = format!("{} {}", raw_win.unwrap_or(""), hint).to_ascii_lowercase();
    let w = raw_win.unwrap_or("").trim().to_ascii_lowercase();
    if matches!(w.as_str(), "5h" | "5hr" | "5hrs" | "300m") || ["5h", "5-hour", "5_hour", "5 hour"].iter().any(|k| check.contains(k)) {
        "5h".to_string()
    } else if matches!(w.as_str(), "7d" | "168h" | "1w" | "weekly" | "week") || ["7d", "weekly", "7-day", "7_day", "7 day", "168h"].iter().any(|k| check.contains(k)) {
        "7d".to_string()
    } else if matches!(w.as_str(), "24h" | "1d" | "daily") || check.contains("24h") || check.contains("daily") {
        "24h".to_string()
    } else if !w.is_empty() {
        raw_win.unwrap_or("").trim().to_string()
    } else {
        "5h".to_string()
    }
}

fn synthesize_id(family: ModelFamily, window: &str, idx: usize) -> String {
    let p = match family { ModelFamily::Gemini => "gemini", ModelFamily::GptOnly => "gpt", ModelFamily::Other => "bucket", _ => "3p" };
    format!("{}-{}-{}", p, window, idx + 1)
}

fn finalize_snapshot(
    drafts: Vec<RawBucketDraft>,
    detected_plan_label: Option<String>,
    normalized_plan_tier: Option<String>,
    credits_remaining: Option<i64>,
    credits_total: Option<i64>,
) -> ParsedAgyUsageSnapshot {
    let split_3p = drafts.iter().any(|d| d.family == ModelFamily::ClaudeOnly)
        && drafts.iter().any(|d| d.family == ModelFamily::GptOnly);
    let buckets: Vec<GoogleAiAgyBucketItem> = drafts.iter().map(|d| {
        let label = match d.family {
            ModelFamily::Gemini => format!("Gemini {}", d.window),
            ModelFamily::ClaudeOnly if split_3p => format!("Claude {}", d.window),
            ModelFamily::GptOnly if split_3p => format!("GPT {}", d.window),
            ModelFamily::Other => format!("{} ({})", d.raw_name, d.window),
            _ => format!("Claude/GPT {}", d.window),
        };
        GoogleAiAgyBucketItem {
            id: d.id.clone(), group_name: d.group_name.clone(), label,
            window: d.window.clone(), remaining_pct: d.remaining_pct, resets_at: d.resets_at.clone(),
        }
    }).collect();

    let primary_idx = drafts.iter().position(|d| d.family == ModelFamily::Gemini && d.window == "5h")
        .or_else(|| drafts.iter().position(|d| d.window == "5h"))
        .or((!drafts.is_empty()).then_some(0));

    let is_3p = |f: ModelFamily| matches!(f, ModelFamily::ThirdParty | ModelFamily::ClaudeOnly | ModelFamily::GptOnly);
    let mut sec_cands: Vec<usize> = drafts.iter().enumerate()
        .filter(|(i, d)| Some(*i) != primary_idx && (d.window == "7d" || is_3p(d.family)))
        .map(|(i, _)| i).collect();
    if sec_cands.is_empty() {
        sec_cands = (0..drafts.len()).filter(|i| Some(*i) != primary_idx).collect();
    }

    let now_ep = Utc::now().timestamp();
    let secondary_idx = sec_cands.into_iter().min_by(|&a, &b| compare_bottleneck(&drafts[a], &drafts[b], now_ep));

    ParsedAgyUsageSnapshot {
        detected_plan_label, normalized_plan_tier, credits_remaining, credits_total,
        primary_remaining_pct: primary_idx.map(|i| buckets[i].remaining_pct),
        primary_resets_at: primary_idx.and_then(|i| buckets[i].resets_at.clone()),
        secondary_remaining_pct: secondary_idx.map(|i| buckets[i].remaining_pct),
        secondary_resets_at: secondary_idx.and_then(|i| buckets[i].resets_at.clone()),
        buckets,
    }
}

fn compare_bottleneck(a: &RawBucketDraft, b: &RawBucketDraft, now_ep: i64) -> Ordering {
    if (a.remaining_pct - b.remaining_pct).abs() > 1e-6 {
        return a.remaining_pct.partial_cmp(&b.remaining_pct).unwrap_or(Ordering::Equal);
    }
    let rank = |ts: Option<&str>| -> (u8, i64) {
        let Some(ep) = ts.and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|d| d.timestamp()) else {
            return (2, i64::MAX);
        };
        if ep > now_ep { (0, ep) } else { (1, ep) }
    };
    rank(a.resets_at.as_deref()).cmp(&rank(b.resets_at.as_deref())).then_with(|| (b.window == "7d").cmp(&(a.window == "7d")))
}

fn parse_plain_text_usage(text: &str) -> Option<ParsedAgyUsageSnapshot> {
    static PLAN_RE: OnceLock<Regex> = OnceLock::new();
    static CRED_RE: OnceLock<Regex> = OnceLock::new();
    static PCT_RE: OnceLock<Regex> = OnceLock::new();
    static TS_RE: OnceLock<Regex> = OnceLock::new();

    let plan_re = PLAN_RE.get_or_init(|| Regex::new(r"(?i)^\s*(?:plan|tier|subscription)\s*[:=]\s*(.+)$").unwrap());
    let cred_re = CRED_RE.get_or_init(|| Regex::new(r"(?i)credits?(?:\s+remaining)?\s*[:=]?\s*(\d[\d,]*)(?:\s*/\s*(\d[\d,]*))?").unwrap());
    let pct_re = PCT_RE.get_or_init(|| Regex::new(r"(\d+(?:\.\d+)?)\s*%").unwrap());
    let ts_re = TS_RE.get_or_init(|| Regex::new(r"\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})?").unwrap());

    let (mut plan_lbl, mut plan_tier, mut cred_rem, mut cred_tot) = (None, None, None, None);
    let mut drafts = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(c) = plan_re.captures(line) {
            let raw = c[1].trim();
            plan_tier = plan_tier.or_else(|| normalize_plan_tier(raw));
            plan_lbl = plan_lbl.or_else(|| Some(prettify_plan_label(raw)));
            continue;
        }
        if line.to_ascii_lowercase().contains("credit") {
            if let Some(c) = cred_re.captures(line) {
                cred_rem = c.get(1).and_then(|m| m.as_str().replace(',', "").parse().ok());
                cred_tot = c.get(2).and_then(|m| m.as_str().replace(',', "").parse().ok());
                continue;
            }
        }
        if let Some(c) = pct_re.captures(line) {
            let Ok(num) = c[1].parse::<f64>() else { continue };
            let low = line.to_ascii_lowercase();
            let used = (low.contains("used") || line.contains("已用"))
                && !low.contains("remaining") && !low.contains("left") && !line.contains("剩余");
            let family = classify_family(line);
            if family == ModelFamily::Other && !["5h", "7d", "weekly"].iter().any(|k| low.contains(k)) { continue; }
            let window = normalize_window(None, line);
            let idx = drafts.len();
            drafts.push(RawBucketDraft {
                id: synthesize_id(family, &window, idx),
                group_name: infer_group_name(line, None),
                raw_name: line.split(':').next().unwrap_or(line).trim().to_string(),
                window, family,
                remaining_pct: round_pct(if used { 100.0 - num } else { num }),
                resets_at: ts_re.find(line).and_then(|m| normalize_reset_timestamp(m.as_str())),
            });
        }
    }
    (!drafts.is_empty()).then(|| finalize_snapshot(drafts, plan_lbl, plan_tier, cred_rem, cred_tot))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_envelope_a_four_buckets_with_epoch_zero_guard() {
        let raw = concat!(
            r#"{"command":{"data":{"plan":"Google AI Pro","credits":{"remaining":820,"total":1000},"groups":["#,
            r#"{"name":"Gemini Models","buckets":[{"id":"gemini-5h","name":"Gemini 5-hour","window":"5h","remaining_fraction":0.924,"reset_time":"2027-01-15T12:40:40Z"},{"id":"gemini-weekly","name":"Gemini Weekly","window":"7d","remaining_fraction":0.85,"reset_time":"2027-01-20T00:00:00+08:00"}]},"#,
            r#"{"name":"Third-Party Models","buckets":[{"id":"3p-5h","name":"Claude & GPT 5h","window":"5h","remaining_fraction":1.0,"reset_time":"1970-01-01T00:00:00Z"},{"id":"3p-weekly","name":"Claude & GPT Weekly","window":"weekly","remaining_fraction":1.0,"reset_time":"1970-01-01T00:00:00Z"}]}]}}}"#,
        );
        let snap = parse_agy_usage_output(raw).expect("parse envelope A");
        assert_eq!((snap.detected_plan_label.as_deref(), snap.normalized_plan_tier.as_deref()), (Some("Google AI Pro"), Some("pro")));
        assert_eq!((snap.credits_remaining, snap.credits_total), (Some(820), Some(1000)));
        assert_eq!(snap.buckets.iter().map(|b| b.label.as_str()).collect::<Vec<_>>(), vec!["Gemini 5h", "Gemini 7d", "Claude/GPT 5h", "Claude/GPT 7d"]);
        assert_eq!((snap.buckets[2].resets_at.as_deref(), snap.buckets[3].resets_at.as_deref()), (None, None));
        assert_eq!((snap.primary_remaining_pct, snap.secondary_remaining_pct), (Some(92.4), Some(85.0)));
        assert_eq!(snap.primary_resets_at.as_deref(), Some("2027-01-15T12:40:40+00:00"));
        assert_eq!(snap.secondary_resets_at.as_deref(), Some("2027-01-19T16:00:00+00:00"));
    }

    #[test]
    fn parses_envelope_b_camel_case_with_noisy_banner_and_prompt_wrapper() {
        let raw = concat!(
            "\x1b[32m[agy] Starting isolated session...\x1b[0m\nWARN: experimental\n",
            r#"{"planName":"Google AI Ultra","tier":"ULTRA","buckets":[{"bucketId":"gemini-5h","groupName":"Gemini","windowHours":5,"remainingFraction":0.678,"resetTime":"2027-02-01T05:00:00Z"},{"bucketId":"3p-weekly","groupName":"Partner Models","windowHours":168,"remainingPercent":42.5,"resetsAt":"2027-02-05T00:00:00Z"}]}"#,
            "\nDone.\n"
        );
        let snap = parse_agy_usage_output(raw).expect("parse noisy envelope B");
        assert_eq!((snap.detected_plan_label.as_deref(), snap.normalized_plan_tier.as_deref()), (Some("Google AI Ultra"), Some("ultra")));
        assert_eq!((snap.primary_remaining_pct, snap.secondary_remaining_pct), (Some(67.8), Some(42.5)));

        let wrapped = r#"{"response":"Gemini 5h: 77% remaining (2027-02-01T05:00:00Z)\nGemini 7d: 55% remaining"}"#;
        let snap2 = parse_agy_usage_output(wrapped).expect("parse prompt json wrapper");
        assert_eq!((snap2.primary_remaining_pct, snap2.secondary_remaining_pct), (Some(77.0), Some(55.0)));
    }

    #[test]
    fn selects_exhausted_weekly_bottleneck_and_breaks_ties_by_earliest_reset() {
        let raw = concat!(
            r#"{"groups":[{"name":"Gemini","buckets":[{"id":"gemini-5h","window":"5h","remaining_fraction":0.90,"reset_time":"2027-03-01T06:00:00Z"},{"id":"gemini-weekly","window":"7d","remaining_fraction":0.0,"reset_time":"2027-03-06T00:00:00Z"}]},"#,
            r#"{"name":"3P","buckets":[{"id":"3p-5h","window":"5h","remaining_fraction":0.40,"reset_time":"2027-03-01T04:00:00Z"},{"id":"3p-weekly","window":"7d","remaining_fraction":0.0,"reset_time":"2027-03-04T12:00:00Z"}]}]}"#,
        );
        let snap = parse_agy_usage_output(raw).expect("parse bottleneck");
        assert_eq!((snap.primary_remaining_pct, snap.secondary_remaining_pct), (Some(90.0), Some(0.0)));
        assert_eq!(snap.secondary_resets_at.as_deref(), Some("2027-03-04T12:00:00+00:00"));
    }

    #[test]
    fn falls_back_to_plain_text_usage_output() {
        let raw = "Plan: Google AI Plus\nCredits: 450 / 500\nGemini 5h: 81.5% remaining (resets 2027-04-10T10:00:00Z)\nGemini Weekly (7d): 64% remaining (resets 2027-04-15T00:00:00Z)\nClaude/GPT Weekly: 1970-01-01T00:00:00Z 100% remaining\n";
        let snap = parse_agy_usage_output(raw).expect("parse plain text");
        assert_eq!((snap.detected_plan_label.as_deref(), snap.normalized_plan_tier.as_deref()), (Some("Google AI Plus"), Some("plus")));
        assert_eq!((snap.credits_remaining, snap.credits_total), (Some(450), Some(500)));
        assert_eq!((snap.primary_remaining_pct, snap.secondary_remaining_pct), (Some(81.5), Some(64.0)));
        assert_eq!(snap.buckets[2].resets_at, None);
    }
}
