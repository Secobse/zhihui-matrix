#[path = "core_updater.rs"]
pub mod core_updater;

pub use core_updater::{
    check_concord_core_update, compare_concord_versions_newer, concord_staging_bin_path,
    concord_version_file_path, parse_sha256sums_for_asset, resolve_installed_concord_version,
    stage_verified_concord_update, target_asset_triple_suffix, write_concord_version_file,
    ConcordCoreUpdateStatus, ConcordCoreUpgradeOutcome,
};

use super::daemon::{
    is_daemon_plist_present, is_root_binary_ownership_safe, root_concord_bin_path,
    root_concord_work_dir,
};
use super::daemon_health::inspect_daemon_health;
use super::types::{
    load_engine_prefs, load_or_create_controller_secret, proxy_root_dir, proxy_work_dir,
    ConcordBinaryStatus,
};
use crate::clash_verge::verge_handoff::read_verge_guard_and_port_info;
use crate::clash_verge::detect_clash_verge_dir;
use crate::security::{atomic_write_file, set_restrictive_dir_perms, sha256_bytes, sha256_file};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(target_os = "macos")]
use std::process::Command;
use std::time::Duration;

pub const PINNED_CONCORD_VERSION: &str = "v0.1.1+3";
pub const PINNED_CONCORD_FILE_VER: &str = "v0.1.1.3";

const FALLBACK_COUNTRY_MMDB_URL: &str =
    "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb";
const FALLBACK_GEOSITE_DAT_URL: &str =
    "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geosite.dat";

/// Official SHA-256 digests pinned in 智绘矩阵 source code for automatic download verification.
pub fn pinned_concord_asset_for_current_platform(
) -> Result<(&'static str, &'static str, &'static str), String> {
    let arch = std::env::consts::ARCH;
    let os = std::env::consts::OS;
    match (os, arch) {
        ("macos", "aarch64") => Ok((
            "concord-v0.1.1.3-aarch64-apple-darwin",
            "63ce5f73edd5478e2ff8ca7e78c97e0e240a9b616a718733059dbdf00830b794",
            "aarch64",
        )),
        ("macos", "x86_64") => Ok((
            "concord-v0.1.1.3-x86_64-apple-darwin",
            "c5d2b139020c708194d396a6fe09dbe576999c4ad122b89bb4a5cdf856fd9fb8",
            "x86_64",
        )),
        ("linux", "aarch64") => Ok((
            "concord-v0.1.1.3-aarch64-unknown-linux-gnu",
            "68c0c905060d3ecab303d8a3766e3943fb374873e6f6f5607a98e0e6d923e1a4",
            "aarch64",
        )),
        ("linux", "x86_64") => Ok((
            "concord-v0.1.1.3-x86_64-unknown-linux-gnu",
            "99494c8e2e63b7ffae1751477dd5ea1575e3290777be8824089998cd4cac9369",
            "x86_64",
        )),
        _ => Err(format!(
            "当前平台 {}/{} 暂无内置固定哈希的 Concord 内核",
            os, arch
        )),
    }
}

pub fn user_concord_bin_dir() -> PathBuf {
    let dir = proxy_root_dir().join("bin");
    let _ = fs::create_dir_all(&dir);
    set_restrictive_dir_perms(&dir);
    dir
}

pub fn user_concord_bin_path() -> PathBuf {
    user_concord_bin_dir().join("concord")
}

/// Resolves the best available Concord binary for read-only `-t` precheck (`root` deployed first or `user` cache).
pub fn effective_concord_bin_for_precheck() -> PathBuf {
    let root_bin = root_concord_bin_path();
    if is_root_binary_ownership_safe(&root_bin) {
        return root_bin;
    }
    user_concord_bin_path()
}

/// Resolves the best available Geo workdir (`root` daemon workdir when populated, else user workdir).
pub fn effective_geo_workdir() -> PathBuf {
    let root_wd = root_concord_work_dir();
    if is_geo_ready_in_dir(&root_wd) {
        return root_wd;
    }
    let user_wd = proxy_work_dir();
    let _ = import_geo_files_from_verge_if_available(&user_wd);
    user_wd
}

pub fn has_geoip_in_dir(workdir: &Path) -> bool {
    workdir.join("Country.mmdb").exists() || workdir.join("geoip.metadb").exists()
}

pub fn has_geosite_in_dir(workdir: &Path) -> bool {
    workdir.join("GeoSite.dat").exists()
}

pub fn is_geo_ready_in_dir(workdir: &Path) -> bool {
    has_geoip_in_dir(workdir) && has_geosite_in_dir(workdir)
}

pub fn import_geo_files_from_verge_if_available(target_workdir: &Path) -> bool {
    let _ = fs::create_dir_all(target_workdir);
    if let Some((verge_dir, _)) = detect_clash_verge_dir() {
        let mappings = [
            ("Country.mmdb", "Country.mmdb"),
            ("geoip.metadb", "geoip.metadb"),
            ("ASN.mmdb", "ASN.mmdb"),
            ("GeoSite.dat", "GeoSite.dat"),
            // Clash Verge often stores lowercase `geosite.dat`; Concord requires `GeoSite.dat`.
            ("geosite.dat", "GeoSite.dat"),
        ];
        for (src_name, dst_name) in mappings {
            let src = verge_dir.join(src_name);
            let dst = target_workdir.join(dst_name);
            if src.exists() && !dst.exists() {
                if let Ok(bytes) = fs::read(&src) {
                    let _ = atomic_write_file(&dst, &bytes, false);
                }
            }
        }
    }
    is_geo_ready_in_dir(target_workdir)
}

fn detect_active_local_proxy_port() -> Option<u16> {
    let mut candidates = vec![load_engine_prefs().mixed_port];
    let sp = crate::net_first_aid::inspect_system_proxy();
    for (enabled, srv) in [
        (sp.http_enabled, sp.http_server.as_deref()),
        (sp.https_enabled, sp.https_server.as_deref()),
    ] {
        if enabled {
            if let Some(ep) = srv.map(str::trim) {
                if ep.starts_with("127.0.0.1:") || ep.starts_with("localhost:") {
                    if let Some((_, p_str)) = ep.rsplit_once(':') {
                        if let Ok(port) = p_str.parse::<u16>() {
                            if !candidates.contains(&port) {
                                candidates.push(port);
                            }
                        }
                    }
                }
            }
        }
    }
    for p in read_verge_guard_and_port_info().2 {
        if !candidates.contains(&p) {
            candidates.push(p);
        }
    }
    for fallback_port in [7897u16, 7890u16] {
        if !candidates.contains(&fallback_port) {
            candidates.push(fallback_port);
        }
    }
    for port in candidates {
        if port == 0 {
            continue;
        }
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
        if TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok() {
            return Some(port);
        }
    }
    None
}

/// Fetches a URL trying `.no_proxy()` direct or active local proxy port fallback
/// (solving macOS GUI sessions lacking `HTTPS_PROXY` env vars while preventing broken proxy deadlocks).
pub async fn fetch_url_with_direct_fallback(
    url: &str,
    user_agent: &str,
    timeout_secs: u64,
    prefer_direct_first: bool,
) -> Result<reqwest::Response, String> {
    let active_local_port = detect_active_local_proxy_port();
    let build_client = |direct: bool| {
        let mut b = reqwest::Client::builder()
            .user_agent(user_agent)
            .timeout(Duration::from_secs(timeout_secs));
        if direct {
            b = b.no_proxy();
        } else if let Some(port) = active_local_port {
            if let Ok(px) = reqwest::Proxy::all(format!("http://127.0.0.1:{}", port)) {
                b = b.proxy(px);
            }
        }
        b.build()
            .map_err(|e| format!("初始化 HTTP 客户端失败: {}", e))
    };

    let primary = build_client(prefer_direct_first)?;
    if let Ok(resp) = primary.get(url).send().await {
        if resp.status().is_success() {
            return Ok(resp);
        }
    }

    let fallback = build_client(!prefer_direct_first)?;
    fallback
        .get(url)
        .send()
        .await
        .map_err(|_| "网络请求超时或连接被拒绝（直连与代理通道均不可达）".to_string())
}

async fn ensure_geo_files_downloaded_if_missing(workdir: &Path) {
    if import_geo_files_from_verge_if_available(workdir) {
        return;
    }
    let targets: [(&str, PathBuf, bool); 2] = [
        (
            FALLBACK_COUNTRY_MMDB_URL,
            workdir.join("Country.mmdb"),
            has_geoip_in_dir(workdir),
        ),
        (
            FALLBACK_GEOSITE_DAT_URL,
            workdir.join("GeoSite.dat"),
            has_geosite_in_dir(workdir),
        ),
    ];
    for (url, dst, already_present) in targets {
        if already_present {
            continue;
        }
        if let Ok(resp) =
            fetch_url_with_direct_fallback(url, "ZhihuiMatrix-Geo-Sync/2.0", 45, false).await
        {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes().await {
                    if bytes.len() > 64 * 1024 {
                        let _ = atomic_write_file(&dst, &bytes, false);
                    }
                }
            }
        }
    }
}

fn cached_sha256_matches(path: &Path, expected_sha: &str) -> bool {
    type CacheKey = (PathBuf, u64, Option<std::time::SystemTime>, String);
    static SHA_CACHE: std::sync::OnceLock<std::sync::Mutex<Option<CacheKey>>> =
        std::sync::OnceLock::new();
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    let len = meta.len();
    let mtime = meta.modified().ok();
    let lock = SHA_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(guard) = lock.lock() {
        if let Some((p, l, m, actual)) = guard.as_ref() {
            if p == path && *l == len && *m == mtime {
                return actual.eq_ignore_ascii_case(expected_sha);
            }
        }
    }
    let Ok(actual) = sha256_file(path) else {
        return false;
    };
    let matches = actual.eq_ignore_ascii_case(expected_sha);
    if let Ok(mut guard) = lock.lock() {
        *guard = Some((path.to_path_buf(), len, mtime, actual));
    }
    matches
}

pub fn inspect_concord_binary_status() -> ConcordBinaryStatus {
    let (_, pinned_sha, arch) = pinned_concord_asset_for_current_platform().unwrap_or((
        "unsupported",
        "",
        std::env::consts::ARCH,
    ));
    let root_bin = root_concord_bin_path();
    let user_bin = user_concord_bin_path();
    let root_safe = is_root_binary_ownership_safe(&root_bin);
    let user_exists = user_bin.exists();
    let installed = root_safe || user_exists;

    let display_path = if root_safe { &root_bin } else { &user_bin };
    let user_sha_ok = user_exists
        && !pinned_sha.is_empty()
        && cached_sha256_matches(&user_bin, pinned_sha);
    let sha256_verified = root_safe || user_sha_ok;

    let user_wd = proxy_work_dir();
    let geo_ready = is_geo_ready_in_dir(&root_concord_work_dir()) || is_geo_ready_in_dir(&user_wd);

    let prefs = load_engine_prefs();
    let secret = load_or_create_controller_secret().ok();
    let health = inspect_daemon_health(prefs.controller_port, secret.as_deref());

    ConcordBinaryStatus {
        installed,
        version: resolve_installed_concord_version(),
        binary_path: display_path.to_string_lossy().to_string(),
        sha256_verified,
        pinned_sha256: pinned_sha.to_string(),
        arch: arch.to_string(),
        geo_ready,
        tun_daemon_installed: is_daemon_plist_present(),
        tun_daemon_running: health.running,
        daemon_health: health.health.to_string(),
        daemon_last_error: health.last_error,
    }
}

/// Prepares the downloaded Concord executable in user cache WITHOUT mutating Mach-O bytes.
/// Important: running `codesign --force --sign -` rewrites the `__LINKEDIT` signature blob
/// and changes the file's SHA-256, which would cause subsequent SHA-256 verification before
/// privileged daemon deployment to fail and re-download in an endless loop. Official macOS
/// arm64 builds already ship with a valid linker-signed ad-hoc signature, so we strip only
/// the `com.apple.quarantine` extended attribute and run read-only `codesign --verify`.
pub(crate) fn prepare_downloaded_executable(bin_path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        let mut perms = fs::metadata(bin_path)
            .map_err(|e| format!("读取二进制权限失败: {}", e))?
            .permissions();
        perms.set_mode(0o755);
        fs::set_permissions(bin_path, perms)
            .map_err(|e| format!("设置二进制可执行权限失败: {}", e))?;
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("xattr")
            .args(["-d", "com.apple.quarantine", &bin_path.to_string_lossy()])
            .output();
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        let verify_out = Command::new("codesign")
            .args(["--verify", "--strict", &bin_path.to_string_lossy()])
            .output()
            .map_err(|e| format!("调用 codesign 校验 Concord 二进制签名失败: {}", e))?;
        if !verify_out.status.success() {
            let _ = fs::remove_file(bin_path);
            return Err(format!(
                "Concord 二进制原始 Mach-O 签名校验未通过: {}",
                String::from_utf8_lossy(&verify_out.stderr).trim()
            ));
        }
    }
    Ok(())
}

/// Downloads official Concord binary (enforcing hardcoded SHA-256 on automatic download)
/// and ensures Geo databases are imported from Clash Verge or fetched from official fallback.
pub async fn download_and_verify_concord_binary() -> Result<ConcordBinaryStatus, String> {
    let (asset_name, expected_sha256, _) = pinned_concord_asset_for_current_platform()?;
    let bin_path = user_concord_bin_path();
    let workdir = proxy_work_dir();
    ensure_geo_files_downloaded_if_missing(&workdir).await;

    if bin_path.exists() {
        if let Ok(actual) = sha256_file(&bin_path) {
            if actual.eq_ignore_ascii_case(expected_sha256) {
                prepare_downloaded_executable(&bin_path)?;
                return Ok(inspect_concord_binary_status());
            }
        }
    }

    let tag_encoded = PINNED_CONCORD_VERSION.replace('+', "%2B");
    let url = format!(
        "https://github.com/concord-net/concord/releases/download/{}/{}",
        tag_encoded, asset_name
    );

    let resp =
        fetch_url_with_direct_fallback(&url, "ZhihuiMatrix-Concord-Installer/2.0", 180, false).await?;
    if !resp.status().is_success() {
        return Err(format!(
            "下载 Concord 官方发行包返回 HTTP {}",
            resp.status().as_u16()
        ));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("读取 Concord 二进制响应流失败: {}", e))?;

    let actual_sha = sha256_bytes(&bytes);
    if !actual_sha.eq_ignore_ascii_case(expected_sha256) {
        return Err(format!(
            "安全拦截：下载文件的 SHA-256 ({}) 与内置固定哈希 ({}) 不一致，已拒绝写入！",
            actual_sha, expected_sha256
        ));
    }

    atomic_write_file(&bin_path, &bytes, false)?;
    prepare_downloaded_executable(&bin_path)?;

    let _ = PINNED_CONCORD_FILE_VER;
    Ok(inspect_concord_binary_status())
}
