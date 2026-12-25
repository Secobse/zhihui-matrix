use std::fs;
use std::path::PathBuf;

/// Primary application data directory (`~/.zhihui-matrix`, mode `0700` on Unix).
pub fn app_data_dir() -> PathBuf {
    if let Some(override_dir) = std::env::var("ZHIHUI_MATRIX_HOME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        let dir = PathBuf::from(override_dir);
        ensure_private_dir(&dir);
        return dir;
    }
    let dir = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".zhihui-matrix");
    ensure_private_dir(&dir);
    dir
}

/// Strictly read-only reference to an existing `~/.pulsedeck` directory on the host,
/// used solely for non-destructive profile/subscription discovery and import.
pub fn readonly_legacy_pulsedeck_dir() -> Option<PathBuf> {
    let dir = dirs::home_dir()?.join(".pulsedeck");
    let meta = fs::symlink_metadata(&dir).ok()?;
    (!meta.file_type().is_symlink() && meta.is_dir()).then_some(dir)
}

pub fn ensure_private_dir(dir: &PathBuf) {
    let _ = fs::create_dir_all(dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
}
