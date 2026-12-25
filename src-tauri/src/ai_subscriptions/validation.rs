use chrono::{Duration, Months, NaiveDate, Utc};

pub fn validate_iso_date(raw: &str, field_label: &str) -> Result<NaiveDate, String> {
    let trimmed = raw.trim();
    NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .map_err(|_| format!("{} 格式无效（应为 YYYY-MM-DD）: {}", field_label, trimmed))
}

pub fn validate_chrome_profile_dir(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "Default" {
        return Ok(trimmed.to_string());
    }
    if let Some(rest) = trimmed.strip_prefix("Profile ") {
        if !rest.is_empty() && rest.len() <= 2 && rest.bytes().all(|b| b.is_ascii_digit()) {
            let num: u32 = rest.parse().unwrap_or(0);
            if (1..=99).contains(&num) {
                return Ok(trimmed.to_string());
            }
        }
    }
    Err("浏览器 Profile 名称仅允许为空、Default 或 Profile 1 ~ Profile 99".to_string())
}

pub fn validate_optional_rfc3339(raw: Option<&str>, label: &str) -> Result<Option<String>, String> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let dt = chrono::DateTime::parse_from_rfc3339(s)
        .map_err(|_| format!("{} 重置时间格式无效（需为 RFC3339 ISO 时间戳）", label))?;
    Ok(Some(dt.with_timezone(&Utc).to_rfc3339()))
}

pub fn advance_date_by_cycle(anchor: NaiveDate, billing_cycle: &str) -> NaiveDate {
    match billing_cycle {
        "yearly" => anchor
            .checked_add_months(Months::new(12))
            .unwrap_or_else(|| anchor + Duration::days(365)),
        "trial" | "custom" => anchor + Duration::days(30),
        _ => anchor
            .checked_add_months(Months::new(1))
            .unwrap_or_else(|| anchor + Duration::days(30)),
    }
}

pub fn compute_next_renewal_from_start(
    subscribed_at: NaiveDate,
    billing_cycle: &str,
    today: NaiveDate,
) -> NaiveDate {
    let mut cursor = advance_date_by_cycle(subscribed_at, billing_cycle);
    let mut guard = 0;
    while cursor < today && guard < 240 {
        cursor = advance_date_by_cycle(cursor, billing_cycle);
        guard += 1;
    }
    cursor
}
