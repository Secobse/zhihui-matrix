use crate::proxy_engine::active_engine::{native_controller_auth, resolve_controller_target, ControllerTarget};
use crate::proxy_engine::types::{load_engine_prefs, load_engine_state, save_engine_prefs};
use crate::security::validate_local_controller;
#[cfg(unix)]
use crate::security::validate_unix_socket_path;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(target_os = "macos")]
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub const LIVE_NETWORK_SPEED_EVENT: &str = "live-network-speed";
pub const MAIN_TRAY_ID: &str = "main-tray";
const MAX_TRAFFIC_LINE_BYTES: usize = 65_536;
const STREAM_IO_TIMEOUT: Duration = Duration::from_millis(2500);
const FALLBACK_POLL_MS: u64 = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveNetworkSpeedPayload { pub up_bps: u64, pub down_bps: u64 }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InterfaceBytes { pub rx_bytes: u64, pub tx_bytes: u64 }

pub type PhysicalNicSnapshot = BTreeMap<String, InterfaceBytes>;

struct MenubarSpeedRuntime {
    enabled: bool,
    latest_up_bps: u64,
    latest_down_bps: u64,
    last_applied_title: Option<String>,
}

static LOOP_STARTED: AtomicBool = AtomicBool::new(false);

fn speed_runtime() -> &'static Mutex<MenubarSpeedRuntime> {
    static RT: OnceLock<Mutex<MenubarSpeedRuntime>> = OnceLock::new();
    RT.get_or_init(|| Mutex::new(MenubarSpeedRuntime {
        enabled: true, latest_up_bps: 0, latest_down_bps: 0, last_applied_title: None,
    }))
}

pub fn format_rate_bps(bps: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    if bps < 1024 { return format!("{bps} B/s"); }
    let b = bps as f64;
    if b < MB && (b / KB) < 999.5 {
        let kb = b / KB;
        if kb < 9.95 { format!("{kb:.1} KB/s") } else { format!("{kb:.0} KB/s") }
    } else if b < GB && (b / MB) < 999.5 {
        let mb = b / MB;
        if mb < 99.95 { format!("{mb:.1} MB/s") } else { format!("{mb:.0} MB/s") }
    } else {
        let gb = b / GB;
        if gb < 9.995 { format!("{gb:.2} GB/s") } else { format!("{gb:.1} GB/s") }
    }
}

pub fn format_tray_speed_title(up_bps: u64, down_bps: u64) -> String {
    format!("↑ {}  ↓ {}", format_rate_bps(up_bps), format_rate_bps(down_bps))
}

fn json_non_neg_u64(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_f64().filter(|f| f.is_finite() && *f >= 0.0).map(|f| f.round() as u64))
}

pub fn parse_traffic_json_line(raw: &str) -> Option<(u64, u64)> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('{') || !trimmed.ends_with('}') { return None; }
    let v: Value = serde_json::from_str(trimmed).ok()?;
    Some((json_non_neg_u64(v.get("up")?)?, json_non_neg_u64(v.get("down")?)?))
}

pub fn is_primary_physical_interface(raw_name: &str) -> bool {
    if raw_name.ends_with('*') { return false; }
    let digits_after = |prefix: &str| {
        raw_name.strip_prefix(prefix).is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit()))
    };
    digits_after("en") || digits_after("pdp_ip")
}

pub fn parse_netstat_physical_counters(output: &str) -> PhysicalNicSnapshot {
    let mut map = BTreeMap::new();
    let (mut ibytes_from_end, mut obytes_from_end) = (5usize, 2usize);
    for line in output.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.is_empty() { continue; }
        if cols[0].eq_ignore_ascii_case("Name") {
            if let Some(i) = cols.iter().position(|c| c.eq_ignore_ascii_case("Ibytes")) {
                ibytes_from_end = cols.len() - i;
            }
            if let Some(o) = cols.iter().position(|c| c.eq_ignore_ascii_case("Obytes")) {
                obytes_from_end = cols.len() - o;
            }
            continue;
        }
        let min_cols = ibytes_from_end.max(obytes_from_end) + 3;
        if cols.len() < min_cols
            || !is_primary_physical_interface(cols[0])
            || !(cols[2].starts_with("<Link#") && cols[2].ends_with('>'))
        {
            continue;
        }
        if let (Ok(ibytes), Ok(obytes)) = (
            cols[cols.len() - ibytes_from_end].parse::<u64>(),
            cols[cols.len() - obytes_from_end].parse::<u64>(),
        ) {
            map.entry(cols[0].to_string()).or_insert(InterfaceBytes { rx_bytes: ibytes, tx_bytes: obytes });
        }
    }
    map
}

pub fn compute_nic_delta_speed(prev: &PhysicalNicSnapshot, curr: &PhysicalNicSnapshot, elapsed_ms: u64) -> (u64, u64) {
    if elapsed_ms == 0 || prev.is_empty() || curr.is_empty() { return (0, 0); }
    let (mut delta_tx, mut delta_rx) = (0u64, 0u64);
    for (iface, curr_b) in curr {
        if let Some(prev_b) = prev.get(iface) {
            if curr_b.tx_bytes >= prev_b.tx_bytes {
                delta_tx = delta_tx.saturating_add(curr_b.tx_bytes - prev_b.tx_bytes);
            }
            if curr_b.rx_bytes >= prev_b.rx_bytes {
                delta_rx = delta_rx.saturating_add(curr_b.rx_bytes - prev_b.rx_bytes);
            }
        }
    }
    let elapsed = elapsed_ms as u128;
    let up_bps = u64::try_from((delta_tx as u128).saturating_mul(1000) / elapsed).unwrap_or(u64::MAX);
    let down_bps = u64::try_from((delta_rx as u128).saturating_mul(1000) / elapsed).unwrap_or(u64::MAX);
    (up_bps, down_bps)
}

fn sync_tray_title(app: &AppHandle, new_enabled: Option<bool>, sample: Option<(u64, u64)>, force: bool) {
    let mut update: Option<Option<String>> = None;
    if let Ok(mut rt) = speed_runtime().lock() {
        if let Some(en) = new_enabled { rt.enabled = en; }
        if let Some((u, d)) = sample {
            rt.latest_up_bps = u;
            rt.latest_down_bps = d;
        }
        let desired = rt.enabled.then(|| format_tray_speed_title(rt.latest_up_bps, rt.latest_down_bps));
        if force || rt.last_applied_title != desired {
            rt.last_applied_title.clone_from(&desired);
            update = Some(desired);
        }
    }
    if let Some(desired) = update {
        if let Some(tray) = app.tray_by_id(MAIN_TRAY_ID) {
            let _ = tray.set_title(desired.as_deref());
        }
    }
}

pub fn init_tray_speed_title(app: &AppHandle, show_menubar_speed: bool) {
    sync_tray_title(app, Some(show_menubar_speed), Some((0, 0)), true);
}

pub fn toggle_menubar_speed(app: &AppHandle) {
    let mut prefs = load_engine_prefs();
    let next = !prefs.show_menubar_speed;
    prefs.show_menubar_speed = next;
    let _ = save_engine_prefs(&prefs);
    if let Some(state) = app.try_state::<crate::proxy_tray::TrayState>() {
        let _ = state.menubar_speed_item.set_checked(next);
    }
    sync_tray_title(app, Some(next), None, false);
}

fn publish_speed_sample(app: &AppHandle, up_bps: u64, down_bps: u64) {
    let _ = app.emit(LIVE_NETWORK_SPEED_EVENT, LiveNetworkSpeedPayload { up_bps, down_bps });
    sync_tray_title(app, None, Some((up_bps, down_bps)), false);
}

fn build_traffic_http_request(host_header: &str, secret: Option<&str>) -> String {
    let mut req = format!(
        "GET /traffic HTTP/1.1\r\nHost: {host_header}\r\nAccept: application/json\r\nConnection: keep-alive\r\n"
    );
    if let Some(sec) = secret {
        let clean: String = sec.chars().filter(|c| !matches!(c, '\r' | '\n' | '\0')).collect();
        if !clean.is_empty() { req.push_str(&format!("Authorization: Bearer {clean}\r\n")); }
    }
    req.push_str("\r\n");
    req
}

fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    buf: &mut String,
    timeouts: &mut u8,
    keep_going: &mut impl FnMut() -> bool,
) -> Result<bool, String> {
    loop {
        buf.clear();
        match reader.by_ref().take(MAX_TRAFFIC_LINE_BYTES as u64).read_line(buf) {
            Ok(0) => return Ok(false),
            Ok(_) => { *timeouts = 0; return Ok(true); }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                *timeouts += 1;
                if *timeouts >= 2 || !keep_going() { return Ok(false); }
            }
            Err(e) => return Err(format!("读取 /traffic 流失败: {e}")),
        }
    }
}

fn consume_traffic_http_stream<R, C, F>(stream: R, mut keep_going: C, mut on_sample: F) -> Result<(), String>
where
    R: Read,
    C: FnMut() -> bool,
    F: FnMut(u64, u64),
{
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).map_err(|e| format!("读取状态行失败: {e}"))? == 0 {
        return Err("连接已关闭".to_string());
    }
    if line.split_whitespace().nth(1) != Some("200") {
        return Err(format!("/traffic 返回非 200: {}", line.trim()));
    }
    let mut is_chunked = false;
    for _ in 0..64 {
        line.clear();
        let n = reader.read_line(&mut line).map_err(|e| format!("读取响应头失败: {e}"))?;
        if n == 0 || line == "\r\n" || line == "\n" { break; }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("transfer-encoding") && v.to_ascii_lowercase().contains("chunked") {
                is_chunked = true;
            }
        }
    }

    let mut timeouts = 0u8;
    while keep_going() && read_line_bounded(&mut reader, &mut line, &mut timeouts, &mut keep_going)? {
        if is_chunked {
            let hex = line.trim().split(';').next().unwrap_or("").trim();
            if hex.is_empty() { continue; }
            let len = usize::from_str_radix(hex, 16).map_err(|_| "无效 chunk 长度".to_string())?;
            if len == 0 { break; }
            if len > MAX_TRAFFIC_LINE_BYTES { return Err("chunk 超过上限".to_string()); }
            let mut buf = vec![0u8; len];
            reader.read_exact(&mut buf).map_err(|e| format!("读取 chunk 负载失败: {e}"))?;
            let mut crlf = [0u8; 2];
            let _ = reader.read_exact(&mut crlf);
            if let Ok(text) = std::str::from_utf8(&buf) {
                for sub in text.lines() {
                    if let Some((u, d)) = parse_traffic_json_line(sub) {
                        on_sample(u, d);
                        if !keep_going() { return Ok(()); }
                    }
                }
            }
        } else if let Some((u, d)) = parse_traffic_json_line(&line) {
            on_sample(u, d);
        }
    }
    Ok(())
}

fn stream_tcp_traffic<C: FnMut() -> bool, F: FnMut(u64, u64)>(
    ctrl: &str,
    secret: Option<&str>,
    keep_going: C,
    on_sample: F,
) -> bool {
    let Ok(base_url) = validate_local_controller(ctrl) else { return false };
    let Some(host_port) = base_url.strip_prefix("http://") else { return false };
    let Ok(addr) = host_port.parse::<SocketAddr>() else { return false };
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(1000)) else { return false };
    let _ = (s.set_nodelay(true), s.set_read_timeout(Some(STREAM_IO_TIMEOUT)), s.set_write_timeout(Some(Duration::from_millis(1500))));
    let req = build_traffic_http_request(host_port, secret);
    s.write_all(req.as_bytes()).and_then(|_| s.flush()).is_ok() && consume_traffic_http_stream(s, keep_going, on_sample).is_ok()
}

#[cfg(unix)]
fn stream_unix_traffic<C: FnMut() -> bool, F: FnMut(u64, u64)>(
    sock_path: &str,
    secret: Option<&str>,
    keep_going: C,
    on_sample: F,
) -> bool {
    let Ok(valid) = validate_unix_socket_path(sock_path) else { return false };
    let Ok(mut s) = UnixStream::connect(valid) else { return false };
    let _ = (s.set_read_timeout(Some(STREAM_IO_TIMEOUT)), s.set_write_timeout(Some(Duration::from_millis(1500))));
    let req = build_traffic_http_request("localhost", secret);
    s.write_all(req.as_bytes()).and_then(|_| s.flush()).is_ok() && consume_traffic_http_stream(s, keep_going, on_sample).is_ok()
}

fn is_native_active_flag() -> bool {
    let est = load_engine_state();
    est.owner == "native" && est.access_mode != "off"
}

fn sample_macos_physical_counters() -> PhysicalNicSnapshot {
    #[cfg(target_os = "macos")]
    {
        Command::new("/usr/sbin/netstat").arg("-ibn").output().ok()
            .filter(|o| o.status.success())
            .map(|o| parse_netstat_physical_counters(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or_default()
    }
    #[cfg(not(target_os = "macos"))]
    { BTreeMap::new() }
}

fn try_stream_verge(app: &AppHandle, unix_sockets: &[String], http_ctrl: Option<&str>, secret: Option<&str>) -> bool {
    #[cfg(unix)]
    for sock in unix_sockets {
        let mut got = false;
        let _ = stream_unix_traffic(sock, secret, || !is_native_active_flag(), |u, d| {
            got = true;
            publish_speed_sample(app, u, d);
        });
        if got { return true; }
    }
    #[cfg(not(unix))]
    let _ = unix_sockets;

    if let Some(ctrl) = http_ctrl {
        let mut got = false;
        let _ = stream_tcp_traffic(ctrl, secret, || !is_native_active_flag(), |u, d| {
            got = true;
            publish_speed_sample(app, u, d);
        });
        if got { return true; }
    }
    false
}

fn run_speed_monitor_loop(app: AppHandle) {
    let mut prev_nic: Option<(PhysicalNicSnapshot, Instant)> = None;
    let mut verge_probe_skip: u8 = 0;
    loop {
        if let Some((ctrl_addr, secret)) = native_controller_auth() {
            prev_nic = None;
            let mut got_any = false;
            let _ = stream_tcp_traffic(&ctrl_addr, Some(&secret), is_native_active_flag, |u, d| {
                got_any = true;
                publish_speed_sample(&app, u, d);
            });
            if !got_any { std::thread::sleep(Duration::from_millis(600)); }
            continue;
        }

        if verge_probe_skip == 0 {
            if let Ok(ControllerTarget::Verge { unix_sockets, http_ctrl, secret }) = resolve_controller_target() {
                if try_stream_verge(&app, &unix_sockets, http_ctrl.as_deref(), secret.as_deref()) {
                    prev_nic = None;
                    continue;
                }
            }
            verge_probe_skip = 3;
        } else {
            verge_probe_skip -= 1;
        }

        let curr_snap = sample_macos_physical_counters();
        let now = Instant::now();
        if let Some((prev_snap, prev_at)) = &prev_nic {
            let elapsed_ms = now.duration_since(*prev_at).as_millis() as u64;
            if elapsed_ms >= 200 {
                let (up, down) = compute_nic_delta_speed(prev_snap, &curr_snap, elapsed_ms);
                publish_speed_sample(&app, up, down);
            }
            prev_nic = Some((curr_snap, now));
            for _ in 0..(FALLBACK_POLL_MS / 500) {
                std::thread::sleep(Duration::from_millis(500));
                if is_native_active_flag() { break; }
            }
        } else {
            publish_speed_sample(&app, 0, 0);
            prev_nic = Some((curr_snap, now));
            std::thread::sleep(Duration::from_millis(1000));
        }
    }
}

pub fn start_menubar_speed_loop(app: AppHandle) {
    if LOOP_STARTED.swap(true, Ordering::SeqCst) { return; }
    let _ = std::thread::Builder::new().name("menubar-speed".to_string()).spawn(move || run_speed_monitor_loop(app));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy_engine::types::EnginePrefsFile;
    use std::cell::Cell;
    use std::io::Cursor;
    use std::net::TcpListener;

    #[test]
    fn test_rate_and_tray_title_formatting() {
        for (bps, expected) in [
            (0, "0 B/s"), (512, "512 B/s"), (1023, "1023 B/s"), (1536, "1.5 KB/s"),
            (88_064, "86 KB/s"), (1_048_575, "1.0 MB/s"), (2_516_582, "2.4 MB/s"),
            (157_286_400, "150 MB/s"), (1_610_612_736, "1.50 GB/s"),
        ] {
            assert_eq!(format_rate_bps(bps), expected);
        }
        assert_eq!(format_tray_speed_title(88_064, 2_516_582), "↑ 86 KB/s  ↓ 2.4 MB/s");
        assert_eq!(format_tray_speed_title(0, 0), "↑ 0 B/s  ↓ 0 B/s");
    }

    #[test]
    fn test_parse_traffic_json_lines_and_chunked_stream() {
        assert_eq!(parse_traffic_json_line(r#"{"up":1234,"down":5678}"#), Some((1234, 5678)));
        assert_eq!(parse_traffic_json_line("  {\"up\":0,\"down\":4096.4}\r\n"), Some((0, 4096)));
        assert_eq!(parse_traffic_json_line(r#"{"up":-1,"down":100}"#), None);
        assert_eq!(parse_traffic_json_line(r#"{"up":100}"#), None);
        assert_eq!(parse_traffic_json_line("1a"), None);

        let raw_http = concat!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            "16\r\n{\"up\":1024,\"down\":512}\r\n",
            "18\r\n{\"up\":2048,\"down\":65536}\r\n",
            "0\r\n\r\n"
        );
        let mut samples = Vec::new();
        consume_traffic_http_stream(Cursor::new(raw_http.as_bytes()), || true, |u, d| samples.push((u, d)))
            .expect("chunked /traffic stream should parse");
        assert_eq!(samples, vec![(1024, 512), (2048, 65536)]);
    }

    #[test]
    fn test_loopback_tcp_traffic_bearer_stream_and_prefs_default() {
        assert!(EnginePrefsFile::default().show_menubar_speed);
        let legacy: EnginePrefsFile = serde_json::from_str(
            r#"{"lastAccessMode":"off","lastOutboundMode":"rule","activeSubscriptionId":null,"mainRegion":"HK","aiRegion":"JP","mixedPort":17990,"controllerPort":19190}"#,
        ).unwrap();
        assert!(legacy.show_menubar_speed);
        assert!(!stream_tcp_traffic("192.168.1.9:9090", Some("sec"), || true, |_, _| {}));

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ctrl = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut r = BufReader::new(sock.try_clone().unwrap());
            let mut req_headers = String::new();
            loop {
                let mut l = String::new();
                r.read_line(&mut l).unwrap();
                req_headers.push_str(&l);
                if l == "\r\n" || l.is_empty() { break; }
            }
            assert!(req_headers.starts_with("GET /traffic HTTP/1.1\r\n"));
            assert!(req_headers.contains("Authorization: Bearer tok_xyz\r\n"));
            sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"up\":300,\"down\":900}\n{\"up\":700,\"down\":1400}\n").unwrap();
        });

        let mut out = Vec::new();
        let count = Cell::new(0usize);
        assert!(stream_tcp_traffic(&ctrl, Some("tok_xyz\r\n"), || count.get() < 2, |u, d| { count.set(count.get() + 1); out.push((u, d)); }));
        assert_eq!(out, vec![(300, 900), (700, 1400)]);
        server.join().unwrap();
    }

    #[test]
    fn test_netstat_physical_parsing_and_delta_edge_cases() {
        let sample = "\
Name       Mtu   Network       Address            Ipkts Ierrs     Ibytes    Opkts Oerrs     Obytes  Coll
lo0        16384 <Link#1>                          1000     0      50000     1000     0      50000     0
en0        1500  <Link#7>    d0:11:e5:c3:d5:cc        0     0          0        0     0          0     0
en1        1500  <Link#16>   d0:11:e5:ad:e8:fd      500     0    1000000      200     0     400000     0
en1        1500  192.168.2     192.168.2.132        500     -    1000000      200     -     400000     -
en1        1500  fe80::1%en1 fe80:10::1             500     -    1000000      200     -     400000     -
en9*       1500  <Link#17>   aa:bb:cc:dd:ee:ff       50     0      99999       50     0      99999     0
pdp_ip0    1500  <Link#25>                          100     0     200000       80     0     100000     0
awdl0      1500  <Link#18>   66:08:f1:87:fc:f7      300     0     900000      100     0     300000     0
utun6      9000  <Link#36>                         5000     0    1000000     2000     0     400000     0
";
        let snap1 = parse_netstat_physical_counters(sample);
        assert_eq!(snap1.len(), 3);
        assert_eq!(snap1["en0"], InterfaceBytes { rx_bytes: 0, tx_bytes: 0 });
        assert_eq!(snap1["en1"], InterfaceBytes { rx_bytes: 1_000_000, tx_bytes: 400_000 });
        assert_eq!(snap1["pdp_ip0"], InterfaceBytes { rx_bytes: 200_000, tx_bytes: 100_000 });
        assert!(!snap1.contains_key("utun6") && !snap1.contains_key("lo0") && !snap1.contains_key("en9*"));

        let mut snap2 = snap1.clone();
        snap2.get_mut("en1").unwrap().rx_bytes = 3_000_000;
        snap2.get_mut("en1").unwrap().tx_bytes = 600_000;
        snap2.get_mut("pdp_ip0").unwrap().rx_bytes = 50;
        snap2.get_mut("pdp_ip0").unwrap().tx_bytes = 10;
        snap2.insert("en5".to_string(), InterfaceBytes { rx_bytes: 9_000_000_000, tx_bytes: 4_000_000_000 });

        assert_eq!(compute_nic_delta_speed(&snap1, &snap2, 0), (0, 0));
        assert_eq!(compute_nic_delta_speed(&snap1, &snap2, 2000), (100_000, 1_000_000));
    }
}
