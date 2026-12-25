use super::types::proxy_root_dir;
use crate::security::atomic_write_file;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static PRECHECK_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConcordWarningEntry {
    pub level: String,
    pub code: String,
    #[serde(default)]
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct ValidationReport {
    pub valid: bool,
    pub warnings: Vec<ConcordWarningEntry>,
    pub error: Option<String>,
}

pub fn last_known_good_yaml_path() -> PathBuf {
    proxy_root_dir().join("last_known_good.yaml")
}

pub fn runtime_synthesized_yaml_path() -> PathBuf {
    proxy_root_dir().join("synthesized_config.yaml")
}

/// Parses stdout JSON from `concord -t -c <file>`:
/// - Exit 0: `{"warnings":[{"level":"warning"|"info","code":"...","path":"...","message":"..."}]}`
/// - Exit != 0: `{"error":"..."}`
pub fn parse_concord_check_output(exit_ok: bool, stdout: &str, stderr: &str) -> ValidationReport {
    let trimmed = stdout.trim();
    if exit_ok {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            let warnings = val
                .get("warnings")
                .and_then(|w| serde_json::from_value::<Vec<ConcordWarningEntry>>(w.clone()).ok())
                .unwrap_or_default();
            return ValidationReport {
                valid: true,
                warnings,
                error: None,
            };
        }
        return ValidationReport {
            valid: true,
            warnings: Vec::new(),
            error: None,
        };
    }

    if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
        if let Some(err_str) = val.get("error").and_then(|e| e.as_str()) {
            return ValidationReport {
                valid: false,
                warnings: Vec::new(),
                error: Some(err_str.to_string()),
            };
        }
    }
    let fallback = if !stderr.trim().is_empty() {
        stderr.trim().to_string()
    } else if !trimmed.is_empty() {
        trimmed.to_string()
    } else {
        "Concord 配置预检未通过".to_string()
    };
    ValidationReport {
        valid: false,
        warnings: Vec::new(),
        error: Some(fallback),
    }
}

/// Validates synthesized YAML using `concord -t -c <temp_config.yaml>` with `.stdin(Stdio::null())`
/// and `.current_dir(workdir)` so `GEOSITE` / `GEOIP` rules resolve Geo databases accurately
/// without passing unsupported `-d` to `-t`.
pub fn validate_yaml_with_concord(
    concord_bin: &Path,
    workdir: &Path,
    yaml_content: &str,
) -> Result<ValidationReport, String> {
    let _: serde_yaml::Value = serde_yaml::from_str(yaml_content)
        .map_err(|e| format!("合成 YAML 语法校验失败: {}", e))?;

    if !concord_bin.exists() {
        return Err("Concord 内核尚未安装，请先点击「部署 Concord 守护引擎」".to_string());
    }

    let seq = PRECHECK_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp_path = proxy_root_dir().join(format!("precheck_{}_{}.yaml", std::process::id(), seq));
    atomic_write_file(&temp_path, yaml_content.as_bytes(), true)?;

    let mut cmd = Command::new(concord_bin);
    if workdir.is_dir() {
        cmd.current_dir(workdir);
    }
    let out_res = cmd
        .args(["-t", "-c", &temp_path.to_string_lossy()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();

    let _ = fs::remove_file(&temp_path);

    let out = out_res.map_err(|e| format!("执行 concord -t 配置预检失败: {}", e))?;
    let report = parse_concord_check_output(
        out.status.success(),
        &String::from_utf8_lossy(&out.stdout),
        &String::from_utf8_lossy(&out.stderr),
    );
    Ok(report)
}

pub fn commit_validated_yaml_as_lkg(yaml_content: &str) -> Result<PathBuf, String> {
    let runtime_path = runtime_synthesized_yaml_path();
    let lkg_path = last_known_good_yaml_path();
    atomic_write_file(&runtime_path, yaml_content.as_bytes(), true)?;
    atomic_write_file(&lkg_path, yaml_content.as_bytes(), true)?;
    Ok(runtime_path)
}
