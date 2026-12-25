use crate::loopback_http::loopback_http_request;
use crate::proxy_engine::daemon::{is_daemon_plist_present, root_concord_bin_path};
use crate::proxy_engine::types::{load_engine_prefs, load_or_create_controller_secret};
use crate::proxy_engine::validator::{runtime_synthesized_yaml_path, validate_yaml_with_concord};
use crate::security::{atomic_write_file, sha256_bytes, sha256_file};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const CONCORD_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/concord-net/concord/releases/latest";
const UPDATER_USER_AGENT: &str = "ZhihuiMatrix-Concord-Updater/2.6";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConcordCoreUpdateStatus {
    pub installed_version: String,
    pub pinned_baseline_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub asset_name: String,
    pub expected_sha256: String,
    pub published_at: Option<String>,
    pub release_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConcordCoreUpgradeOutcome {
    pub previous_version: String,
    pub current_version: String,
    pub reloaded_daemon: bool,
    pub message: String,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubReleasePayload {
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    published_at: Option<String>,
    html_url: Option<String>,
    #[serde(default)]
    assets: Vec<GithubReleaseAsset>,
}

pub fn concord_version_file_path() -> PathBuf { super::user_concord_bin_dir().join("concord.version") }
pub fn concord_staging_bin_path() -> PathBuf { super::user_concord_bin_dir().join("concord.staging") }

pub fn write_concord_version_file(version: &str) -> Result<(), String> {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return Err("内核版本号不能为空".to_string());
    }
    atomic_write_file(&concord_version_file_path(), format!("{trimmed}\n").as_bytes(), false)
}

pub fn target_asset_triple_suffix() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Ok("aarch64-apple-darwin"),
        ("macos", "x86_64") => Ok("x86_64-apple-darwin"),
        ("linux", "aarch64") => Ok("aarch64-unknown-linux-gnu"),
        ("linux", "x86_64") => Ok("x86_64-unknown-linux-gnu"),
        (os, arch) => Err(format!("当前平台 {os}/{arch} 暂不支持匹配官方 Concord 预编译资产")),
    }
}

/// Parses standard `SHA256SUMS` lines (`<64-hex>  <filename>` or `<64-hex> *<filename>`),
/// validates 64 hex chars, and returns lowercase hex for an exact filename match.
pub fn parse_sha256sums_for_asset(sums_text: &str, asset_name: &str) -> Option<String> {
    let target = asset_name.trim();
    if target.is_empty() {
        return None;
    }
    for raw_line in sums_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(ws_idx) = line.find(char::is_whitespace) else {
            continue;
        };
        let hex_part = &line[..ws_idx];
        if hex_part.len() != 64 || !hex_part.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let rest = line[ws_idx..].trim_start();
        let file_part = rest.strip_prefix('*').unwrap_or(rest);
        let file_part = file_part.strip_prefix("./").unwrap_or(file_part);
        if file_part == target {
            return Some(hex_part.to_ascii_lowercase());
        }
    }
    None
}

fn parse_concord_version_segments(raw: &str) -> Option<(Vec<u64>, bool)> {
    let token = raw.split_whitespace().find(|t| t.chars().any(|c| c.is_ascii_digit()))?.trim();
    let stripped = token.strip_prefix('v').or_else(|| token.strip_prefix('V')).unwrap_or(token);
    let (before_plus, build_part) = match stripped.split_once('+') {
        Some((core, b)) => (core, Some(b)),
        None => (stripped, None),
    };
    let (core_part, has_pre) = match before_plus.split_once('-') {
        Some((core, pre)) => (core, !pre.is_empty()),
        None => (before_plus, false),
    };
    let mut segs = Vec::new();
    for part in core_part.split('.') {
        if part.is_empty() {
            return None;
        }
        segs.push(part.parse::<u64>().ok()?);
    }
    if let Some(build_raw) = build_part {
        for part in build_raw.split('-').next().unwrap_or(build_raw).split('.') {
            if let Ok(n) = part.parse::<u64>() {
                segs.push(n);
            }
        }
    }
    (!segs.is_empty()).then_some((segs, has_pre))
}

/// Normalizes `v0.1.0+3` / `v0.1.0.3` numeric segments so `v0.1.0+4` or `v0.2.0`
/// is recognized as newer than `v0.1.0+3`, while identical versions return `false`.
pub fn compare_concord_versions_newer(installed: &str, candidate: &str) -> bool {
    let Some((cand_segs, cand_pre)) = parse_concord_version_segments(candidate) else {
        return false;
    };
    let Some((inst_segs, inst_pre)) = parse_concord_version_segments(installed) else {
        return !cand_pre;
    };
    for idx in 0..inst_segs.len().max(cand_segs.len()) {
        let a = inst_segs.get(idx).copied().unwrap_or(0);
        let b = cand_segs.get(idx).copied().unwrap_or(0);
        if b != a {
            return b > a;
        }
    }
    inst_pre && !cand_pre
}

fn file_matches_sha256(path: &Path, expected_hex: &str) -> bool {
    path.is_file() && sha256_file(path).map(|a| a.eq_ignore_ascii_case(expected_hex)).unwrap_or(false)
}

fn is_more_specific_match(base: &[u64], full: &str, allow_equal_len: bool) -> bool {
    parse_concord_version_segments(full)
        .map(|(segs, _)| {
            let len_ok = if allow_equal_len { segs.len() >= base.len() } else { segs.len() > base.len() };
            len_ok && segs.starts_with(base)
        })
        .unwrap_or(false)
}

fn reconcile_live_and_recorded_version(
    live_ver: Option<&str>,
    recorded_ver: Option<&str>,
    matches_pinned_sha: bool,
) -> String {
    if let Some(live) = live_ver.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some((live_segs, _)) = parse_concord_version_segments(live) {
            if let Some(rec) = recorded_ver.map(str::trim).filter(|s| !s.is_empty()) {
                if is_more_specific_match(&live_segs, rec, false) {
                    return rec.to_string();
                }
            }
            if matches_pinned_sha && is_more_specific_match(&live_segs, super::PINNED_CONCORD_VERSION, true) {
                return super::PINNED_CONCORD_VERSION.to_string();
            }
        }
        return live.to_string();
    }
    recorded_ver.map(str::trim).filter(|s| !s.is_empty()).map(String::from)
        .unwrap_or_else(|| super::PINNED_CONCORD_VERSION.to_string())
}

fn query_live_native_concord_version() -> Option<String> {
    let prefs = load_engine_prefs();
    let secret = load_or_create_controller_secret().ok()?;
    let addr = format!("127.0.0.1:{}", prefs.controller_port);
    let (code, body) =
        loopback_http_request(&addr, Some(&secret), "GET", "/version", None, Duration::from_millis(600))
            .ok()??;
    if !(200..300).contains(&code) {
        return None;
    }
    let val: serde_json::Value = serde_json::from_str(&body).ok()?;
    val.get("version")?.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

pub fn resolve_installed_concord_version() -> String {
    let recorded = fs::read_to_string(concord_version_file_path())
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let live = query_live_native_concord_version();
    let matches_pinned = super::pinned_concord_asset_for_current_platform()
        .ok()
        .map(|(_, pinned_sha, _)| {
            let root_bin = root_concord_bin_path();
            let active_bin = if root_bin.is_file() { root_bin } else { super::user_concord_bin_path() };
            file_matches_sha256(&active_bin, pinned_sha)
        })
        .unwrap_or(false);
    reconcile_live_and_recorded_version(live.as_deref(), recorded.as_deref(), matches_pinned)
}

fn select_release_assets_for_triple<'a>(
    assets: &'a [GithubReleaseAsset],
    triple: &str,
) -> Result<(&'a GithubReleaseAsset, &'a GithubReleaseAsset), String> {
    let expected_suffix = format!("-{triple}");
    let bin_asset = assets
        .iter()
        .find(|a| {
            let n = a.name.trim();
            n.starts_with("concord-") && n.ends_with(&expected_suffix)
                && !n.ends_with(".tar.gz") && !n.ends_with(".zip") && !n.ends_with(".exe")
        })
        .ok_or_else(|| format!("上游最新发行中未找到当前平台 ({triple}) 的独立内核二进制"))?;
    let sums_asset = assets
        .iter()
        .find(|a| a.name.trim().eq_ignore_ascii_case("SHA256SUMS"))
        .ok_or_else(|| "上游最新发行缺少官方 SHA256SUMS 校验文件，已拒绝不安全升级".to_string())?;
    if !bin_asset.browser_download_url.starts_with("https://")
        || !sums_asset.browser_download_url.starts_with("https://")
    {
        return Err("安全拦截：上游发行资产下载地址必须使用 HTTPS 协议".to_string());
    }
    Ok((bin_asset, sums_asset))
}

async fn fetch_verified_release_plan() -> Result<(ConcordCoreUpdateStatus, String), String> {
    let triple = target_asset_triple_suffix()?;
    let resp =
        super::fetch_url_with_direct_fallback(CONCORD_LATEST_RELEASE_API, UPDATER_USER_AGENT, 20, false).await?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        return Err(if code == 403 || code == 429 {
            format!("查询 GitHub 官方发行接口受速率限制 (HTTP {code})，请稍后重试")
        } else {
            format!("查询 Concord 最新版本接口返回 HTTP {code}")
        });
    }
    let release: GithubReleasePayload = resp
        .json()
        .await
        .map_err(|e| format!("解析 Concord 官方发行元数据失败: {e}"))?;
    if release.prerelease || release.draft {
        return Err("上游最新发行为预发布或草稿版本，已跳过非正式版内核".to_string());
    }
    let latest_version = release.tag_name.trim().to_string();
    if latest_version.is_empty() {
        return Err("上游发行元数据缺少有效的 tag_name 版本标签".to_string());
    }

    let (bin_asset, sums_asset) = select_release_assets_for_triple(&release.assets, triple)?;
    let sums_resp =
        super::fetch_url_with_direct_fallback(&sums_asset.browser_download_url, UPDATER_USER_AGENT, 20, false)
            .await?;
    if !sums_resp.status().is_success() {
        return Err(format!("下载官方 SHA256SUMS 校验文件失败 (HTTP {})", sums_resp.status().as_u16()));
    }
    let sums_text = sums_resp.text().await.map_err(|e| format!("读取 SHA256SUMS 文本流失败: {e}"))?;
    let expected_sha256 = parse_sha256sums_for_asset(&sums_text, &bin_asset.name)
        .ok_or_else(|| format!("官方 SHA256SUMS 中未找到资产 {} 的有效 64 位哈希条目", bin_asset.name))?;

    let mut installed_version = resolve_installed_concord_version();
    let root_bin = root_concord_bin_path();
    let binary_already_latest = file_matches_sha256(&root_bin, &expected_sha256)
        || (!root_bin.exists()
            && !is_daemon_plist_present()
            && file_matches_sha256(&super::user_concord_bin_path(), &expected_sha256));
    if binary_already_latest && compare_concord_versions_newer(&installed_version, &latest_version) {
        installed_version = latest_version.clone();
    }
    let update_available =
        !binary_already_latest && compare_concord_versions_newer(&installed_version, &latest_version);

    let status = ConcordCoreUpdateStatus {
        installed_version,
        pinned_baseline_version: super::PINNED_CONCORD_VERSION.to_string(),
        latest_version,
        update_available,
        asset_name: bin_asset.name.clone(),
        expected_sha256,
        published_at: release.published_at,
        release_url: release.html_url,
    };
    Ok((status, bin_asset.browser_download_url.clone()))
}

pub async fn check_concord_core_update() -> Result<ConcordCoreUpdateStatus, String> {
    fetch_verified_release_plan().await.map(|(status, _)| status)
}

pub async fn stage_verified_concord_update() -> Result<(ConcordCoreUpdateStatus, PathBuf), String> {
    let (status, download_url) = fetch_verified_release_plan().await?;
    let cached_user_bin = super::user_concord_bin_path();
    let bytes: Vec<u8> = if file_matches_sha256(&cached_user_bin, &status.expected_sha256) {
        fs::read(&cached_user_bin).map_err(|e| format!("读取本地已缓存内核失败: {e}"))?
    } else {
        let resp = super::fetch_url_with_direct_fallback(&download_url, UPDATER_USER_AGENT, 180, false).await?;
        if !resp.status().is_success() {
            return Err(format!(
                "下载 Concord 官方内核资产 {} 返回 HTTP {}",
                status.asset_name,
                resp.status().as_u16()
            ));
        }
        resp.bytes().await.map_err(|e| format!("读取 Concord 内核下载流失败: {e}"))?.to_vec()
    };
    let actual_sha = sha256_bytes(&bytes);
    if !actual_sha.eq_ignore_ascii_case(&status.expected_sha256) {
        return Err(format!(
            "安全拦截：下载内核 SHA-256 ({actual_sha}) 与官方 SHA256SUMS ({}) 不一致，已拒绝暂存",
            status.expected_sha256
        ));
    }

    let staging_path = concord_staging_bin_path();
    atomic_write_file(&staging_path, &bytes, false)?;
    if let Err(err) = super::prepare_downloaded_executable(&staging_path) {
        let _ = fs::remove_file(&staging_path);
        return Err(err);
    }

    let runtime_yaml_path = runtime_synthesized_yaml_path();
    if runtime_yaml_path.exists() {
        let precheck_res: Result<(), String> = (|| {
            let yaml = fs::read_to_string(&runtime_yaml_path)
                .map_err(|e| format!("读取当前合成配置进行升级前兼容性预检失败: {e}"))?;
            if yaml.trim().is_empty() {
                return Ok(());
            }
            let report = validate_yaml_with_concord(&staging_path, &super::effective_geo_workdir(), &yaml)
                .map_err(|e| format!("执行配置兼容性预检失败（{e}）"))?;
            if !report.valid {
                let detail = report.error.unwrap_or_else(|| "配置结构不兼容".to_string());
                return Err(format!("未通过当前配置兼容性预检（{detail}）"));
            }
            Ok(())
        })();
        if let Err(reason) = precheck_res {
            let _ = fs::remove_file(&staging_path);
            return Err(format!(
                "升级已安全拦截：上游新版 Concord ({}) {reason}，已删除暂存文件，现有网络连接未受任何影响",
                status.latest_version
            ));
        }
    }

    let user_bin = super::user_concord_bin_path();
    atomic_write_file(&user_bin, &bytes, false)?;
    super::prepare_downloaded_executable(&user_bin)?;
    write_concord_version_file(&status.latest_version)?;
    Ok((status, staging_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_sha256sums_handles_spaces_star_and_substring_traps() {
        let sums = "\
# Official Concord SHA256SUMS\r\n\
4ef1407496afdf2ef0d59325cd13a84cd5b5a58ed19ddaca177ada6e2638bb1f  concord-v0.1.0.3-aarch64-apple-darwin.tar.gz\r\n\
80e886673a92ea166bdbc051e588ea3227217ca4557d0fa80c7cd10379750613  concord-v0.1.0.3-aarch64-apple-darwin\r\n\
5ADF269199FAEAB00B57C66A20C6298527698713043D36D578834FAE277B5221 *concord-v0.1.0.3-x86_64-apple-darwin\r\n\
zzzz269199faeab00b57c66a20c6298527698713043d36d578834fae277b5221  concord-bad-hex\r\n\
12345  concord-short-hex\r\n";

        assert_eq!(
            parse_sha256sums_for_asset(sums, "concord-v0.1.0.3-aarch64-apple-darwin").as_deref(),
            Some("80e886673a92ea166bdbc051e588ea3227217ca4557d0fa80c7cd10379750613")
        );
        assert_eq!(
            parse_sha256sums_for_asset(sums, "concord-v0.1.0.3-x86_64-apple-darwin").as_deref(),
            Some("5adf269199faeab00b57c66a20c6298527698713043d36d578834fae277b5221")
        );
        assert_eq!(
            parse_sha256sums_for_asset(sums, "concord-v0.1.0.3-aarch64-apple-darwin.tar.gz").as_deref(),
            Some("4ef1407496afdf2ef0d59325cd13a84cd5b5a58ed19ddaca177ada6e2638bb1f")
        );
        for invalid in ["concord-v0.1.0.3", "concord-bad-hex", "concord-short-hex"] {
            assert!(parse_sha256sums_for_asset(sums, invalid).is_none());
        }
    }

    #[test]
    fn test_compare_concord_versions_newer_normalizes_plus_and_dot_segments() {
        assert!(!compare_concord_versions_newer("v0.1.0+3", "v0.1.0+3"));
        assert!(!compare_concord_versions_newer("v0.1.0+3", "v0.1.0.3"));
        assert!(!compare_concord_versions_newer("v0.1.0.3", "v0.1.0+3"));
        assert!(compare_concord_versions_newer("v0.1.0+3", "v0.1.0+4"));
        assert!(compare_concord_versions_newer("v0.1.0+4", "v0.1.0+10"));
        assert!(compare_concord_versions_newer("v0.1.0+3", "v0.2.0"));
        assert!(!compare_concord_versions_newer("v0.2.0", "v0.1.0+9"));
        assert!(compare_concord_versions_newer("v0.1.0", "v0.1.0+3"));
        assert!(!compare_concord_versions_newer("v0.1.0+3", "v0.1.0"));
        assert!(!compare_concord_versions_newer("v0.2.0", "v0.2.0-rc.1"));
    }

    #[test]
    fn test_select_release_assets_and_reconcile_live_version() {
        let assets = vec![
            GithubReleaseAsset { name: "concord-v0.1.0.4-aarch64-apple-darwin.tar.gz".into(), browser_download_url: "https://github.com/concord-net/concord/a.tar.gz".into() },
            GithubReleaseAsset { name: "concord-v0.1.0.4-aarch64-apple-darwin".into(), browser_download_url: "https://github.com/concord-net/concord/a".into() },
            GithubReleaseAsset { name: "SHA256SUMS".into(), browser_download_url: "https://github.com/concord-net/concord/SHA256SUMS".into() },
        ];
        let (bin, sums) = select_release_assets_for_triple(&assets, "aarch64-apple-darwin").unwrap();
        assert_eq!(bin.name, "concord-v0.1.0.4-aarch64-apple-darwin");
        assert_eq!(sums.name, "SHA256SUMS");

        assert_eq!(reconcile_live_and_recorded_version(Some("v0.1.0"), Some("v0.1.0+4"), false), "v0.1.0+4");
        assert_eq!(reconcile_live_and_recorded_version(Some("v0.1.1"), None, true), super::super::PINNED_CONCORD_VERSION);
        assert_eq!(reconcile_live_and_recorded_version(Some("v0.2.0"), Some("v0.1.0+4"), false), "v0.2.0");
    }
}
