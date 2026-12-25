/// Compact API-equivalent model pricing table (USD per 1M tokens) used by the
/// local Antigravity / Google AI quota telemetry probe (`5h` / `7d` / billing cycle
/// equivalent value and `Google AI Ultra` 5x capacity inference).

#[derive(Debug, Clone, Copy)]
pub struct ModelRate {
    pub input_per_m: f64,
    pub output_per_m: f64,
    pub cache_read_per_m: f64,
    pub cache_write_per_m: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct CostEstimate {
    pub cost_usd: f64,
    pub cost_known: bool,
}

pub fn normalize_model_key(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    let without_ns = trimmed
        .rsplit_once('/')
        .map(|(_, tail)| tail)
        .unwrap_or(&trimmed);
    let without_tag = without_ns
        .split_once(':')
        .map(|(head, _)| head)
        .unwrap_or(without_ns);
    without_tag.to_string()
}

pub fn lookup_rate(model: &str, provider: &str) -> Option<ModelRate> {
    let m = normalize_model_key(model);
    let p = provider.trim().to_ascii_lowercase();

    // Google Gemini & Antigravity internal codenames (Neon / Hydrogen / Helium / Carbon)
    if m.contains("gemini-4-neon")
        || m.contains("gemini-3.1-pro")
        || m.contains("gemini-3-pro")
        || m.contains("gemini-2.5-pro")
        || m.contains("gemini-1.5-pro")
        || m.contains("hydrogen")
    {
        return Some(ModelRate {
            input_per_m: 1.25,
            output_per_m: 10.0,
            cache_read_per_m: 0.3125,
            cache_write_per_m: 1.25,
        });
    }
    if m.contains("gemini") || m.contains("helium") || m.contains("carbon") || p == "google" {
        return Some(ModelRate {
            input_per_m: 0.30,
            output_per_m: 2.50,
            cache_read_per_m: 0.075,
            cache_write_per_m: 0.30,
        });
    }

    // Anthropic Claude (used inside Antigravity 3P model pool)
    if m.contains("opus") {
        return Some(ModelRate {
            input_per_m: 15.0,
            output_per_m: 75.0,
            cache_read_per_m: 1.50,
            cache_write_per_m: 18.75,
        });
    }
    if m.contains("sonnet") || p == "anthropic" {
        return Some(ModelRate {
            input_per_m: 3.0,
            output_per_m: 15.0,
            cache_read_per_m: 0.30,
            cache_write_per_m: 3.75,
        });
    }
    if m.contains("haiku") {
        return Some(ModelRate {
            input_per_m: 0.80,
            output_per_m: 4.0,
            cache_read_per_m: 0.08,
            cache_write_per_m: 1.0,
        });
    }

    // OpenAI GPT / o-series (used inside Antigravity 3P model pool)
    if m.starts_with("gpt-5")
        || m.starts_with("gpt-4")
        || m.starts_with("o1")
        || m.starts_with("o3")
        || m.starts_with("o4")
        || p == "openai"
    {
        return Some(ModelRate {
            input_per_m: 2.50,
            output_per_m: 10.0,
            cache_read_per_m: 0.625,
            cache_write_per_m: 2.50,
        });
    }

    None
}

pub fn estimate_cost_with_coverage(
    model: &str,
    provider: &str,
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
) -> CostEstimate {
    let Some(rate) = lookup_rate(model, provider) else {
        return CostEstimate {
            cost_usd: 0.0,
            cost_known: false,
        };
    };
    let usd = (input_tokens as f64 * rate.input_per_m
        + output_tokens as f64 * rate.output_per_m
        + cache_read_tokens as f64 * rate.cache_read_per_m
        + cache_write_tokens as f64 * rate.cache_write_per_m)
        / 1_000_000.0;
    CostEstimate {
        cost_usd: (usd * 1_000_000.0).round() / 1_000_000.0,
        cost_known: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_gemini_and_claude_rates_accurately() {
        let gem = estimate_cost_with_coverage(
            "agy-cli/gemini-4-neon:high",
            "Google",
            1_000_000,
            100_000,
            0,
            0,
        );
        assert!(gem.cost_known);
        assert!((gem.cost_usd - 2.25).abs() < 1e-6);

        let opus = estimate_cost_with_coverage(
            "claude-opus-4-6",
            "Anthropic",
            1_000_000,
            0,
            0,
            0,
        );
        assert!(opus.cost_known);
        assert!((opus.cost_usd - 15.0).abs() < 1e-6);
    }
}
