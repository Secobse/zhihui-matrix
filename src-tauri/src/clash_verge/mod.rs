mod control;
mod discovery;
mod health;
mod inspect;
pub mod verge_handoff;

#[cfg(test)]
mod unit_tests;

pub use control::{reload_clash_core, set_clash_mode};
pub use discovery::detect_clash_verge_dir;
pub use health::build_health_checks;
pub use inspect::{
    build_suggested_config, inspect_clash_verge, parse_legacy_managed_config_from_script,
};

pub(crate) use control::patch_mode_over_http;
pub(crate) use discovery::{
    candidate_unix_sockets, current_unix_uid, query_controller_live_over_http,
    read_controller_endpoints, run_curl_with_secret_stdin,
};
