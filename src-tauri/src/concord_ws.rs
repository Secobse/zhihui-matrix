use crate::mihomo_cockpit::{parse_concord_rss_mb_from_ps, LiveConnectionItem, LiveConnectionsOverview};
use crate::proxy_engine::active_engine::{is_native_concord_active, resolve_controller_target, ControllerTarget};
use crate::proxy_engine::types::AI_GROUP;
use crate::security::validate_local_controller;
use serde_json::Value;
use std::fs::File;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
#[cfg(unix)]
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

pub const LIVE_CONNECTIONS_EVENT: &str = "concord-live-connections";
const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_WS_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;
const WS_READ_TIMEOUT_MS: u64 = 2000;

static STREAM_ACTIVE: AtomicBool = AtomicBool::new(false);
static STREAM_GEN: AtomicU64 = AtomicU64::new(0);
fn stream_ctrl_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 { padded.push(0); }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (i, &word) in chunk.as_chunks::<4>().0.iter().enumerate() { w[i] = u32::from_be_bytes(word); }
        for i in 16..80 { w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1); }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, t);
        }
        for (dst, add) in h.iter_mut().zip([a, b, c, d, e]) { *dst = dst.wrapping_add(add); }
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() { out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes()); }
    out
}

fn base64_encode(bytes: &[u8]) -> String {
    const LUT: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let t = ((c[0] as u32) << 16) | ((c.get(1).copied().unwrap_or(0) as u32) << 8) | (c.get(2).copied().unwrap_or(0) as u32);
        out.push(LUT[((t >> 18) & 0x3F) as usize] as char);
        out.push(LUT[((t >> 12) & 0x3F) as usize] as char);
        out.push(if c.len() > 1 { LUT[((t >> 6) & 0x3F) as usize] as char } else { '=' });
        out.push(if c.len() > 2 { LUT[(t & 0x3F) as usize] as char } else { '=' });
    }
    out
}

fn compute_websocket_accept(sec_key: &str) -> String {
    base64_encode(&sha1_digest(&[sec_key.trim().as_bytes(), WS_GUID.as_bytes()].concat()))
}

fn random_bytes_16() -> [u8; 16] {
    let mut buf = [0u8; 16];
    if File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).is_ok() { return buf; }
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0x9E37_79B9);
    buf.copy_from_slice(&nanos.to_le_bytes());
    buf
}

fn next_mask_key(state: &mut u64) -> [u8; 4] {
    if *state == 0 { *state = 0x517C_C1B7_2722_0A95; }
    *state ^= *state << 13; *state ^= *state >> 7; *state ^= *state << 17;
    (*state as u32).to_le_bytes()
}

fn apply_ws_mask(payload: &mut [u8], mask: [u8; 4]) {
    for (i, b) in payload.iter_mut().enumerate() { *b ^= mask[i & 3]; }
}

fn encode_client_ws_frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let len = payload.len();
    let mut frame = Vec::with_capacity(len + 14);
    frame.push(0x80 | (opcode & 0x0F));
    if len <= 125 { frame.push(0x80 | (len as u8)); }
    else if len <= 65_535 { frame.push(0x80 | 126); frame.extend_from_slice(&(len as u16).to_be_bytes()); }
    else { frame.push(0x80 | 127); frame.extend_from_slice(&(len as u64).to_be_bytes()); }
    frame.extend_from_slice(&mask);
    let start = frame.len();
    frame.extend_from_slice(payload);
    apply_ws_mask(&mut frame[start..], mask);
    frame
}

#[derive(Debug, PartialEq, Eq)]
struct WsFrame { fin: bool, opcode: u8, payload: Vec<u8> }

#[derive(Debug, PartialEq, Eq)]
enum WsReadStep { Frame(WsFrame), IdleTimeout, Eof }

fn read_ws_frame<R: Read>(reader: &mut R) -> Result<WsReadStep, String> {
    let mut first = [0u8; 1];
    loop {
        match reader.read(&mut first) {
            Ok(0) => return Ok(WsReadStep::Eof),
            Ok(_) => break,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Ok(WsReadStep::IdleTimeout),
            Err(e) => return Err(format!("读取 WebSocket 帧头失败: {}", e)),
        }
    }
    let mut second = [0u8; 1];
    reader.read_exact(&mut second).map_err(|e| format!("读取 WebSocket 长度失败: {}", e))?;
    let (fin, opcode) = ((first[0] & 0x80) != 0, first[0] & 0x0F);
    let (masked, len_code) = ((second[0] & 0x80) != 0, (second[0] & 0x7F) as usize);
    let payload_len = match len_code {
        0..=125 => len_code,
        126 => {
            let mut ext = [0u8; 2];
            reader.read_exact(&mut ext).map_err(|e| format!("读取 16-bit 帧长失败: {}", e))?;
            u16::from_be_bytes(ext) as usize
        }
        _ => {
            let mut ext = [0u8; 8];
            reader.read_exact(&mut ext).map_err(|e| format!("读取 64-bit 帧长失败: {}", e))?;
            let raw = u64::from_be_bytes(ext);
            if (raw >> 63) != 0 || raw > MAX_WS_PAYLOAD_BYTES as u64 {
                return Err("WebSocket 帧负载超出 4 MiB 安全上限".to_string());
            }
            raw as usize
        }
    };
    if payload_len > MAX_WS_PAYLOAD_BYTES || (opcode >= 0x8 && (payload_len > 125 || !fin)) {
        return Err("非法的 WebSocket 帧长度或控制帧分片".to_string());
    }
    let mut mask_key = [0u8; 4];
    if masked { reader.read_exact(&mut mask_key).map_err(|e| format!("读取掩码失败: {}", e))?; }
    let mut payload = vec![0u8; payload_len];
    if payload_len > 0 {
        reader.read_exact(&mut payload).map_err(|e| format!("读取负载失败: {}", e))?;
        if masked { apply_ws_mask(&mut payload, mask_key); }
    }
    Ok(WsReadStep::Frame(WsFrame { fin, opcode, payload }))
}

fn connect_loopback_ws(ctrl: &str, secret: Option<&str>, api_path: &str) -> Result<BufReader<TcpStream>, String> {
    let base_url = validate_local_controller(ctrl)?;
    let host_port = base_url.strip_prefix("http://").ok_or_else(|| "回环协议前缀异常".to_string())?;
    let addr: SocketAddr = host_port.parse().map_err(|_| format!("解析回环地址失败: {}", host_port))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(1200)).map_err(|e| format!("连接回环 WebSocket 失败: {}", e))?;
    let _ = (stream.set_nodelay(true), stream.set_read_timeout(Some(Duration::from_millis(WS_READ_TIMEOUT_MS))), stream.set_write_timeout(Some(Duration::from_millis(WS_READ_TIMEOUT_MS))));
    let sec_key = base64_encode(&random_bytes_16());
    let expected_accept = compute_websocket_accept(&sec_key);
    let mut req = format!("GET {api_path} HTTP/1.1\r\nHost: {host_port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {sec_key}\r\nSec-WebSocket-Version: 13\r\nOrigin: http://{host_port}\r\n");
    if let Some(sec) = secret {
        let clean: String = sec.chars().filter(|c| !matches!(c, '\r' | '\n' | '\0')).collect();
        if !clean.is_empty() { req.push_str(&format!("Authorization: Bearer {clean}\r\n")); }
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).and_then(|_| stream.flush()).map_err(|e| format!("握手发送失败: {}", e))?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).map_err(|e| format!("读取握手响应失败: {}", e))?;
    if status_line.split_whitespace().nth(1) != Some("101") { return Err(format!("WebSocket 握手未返回 101: {}", status_line.trim())); }
    let (mut upgraded, mut accept_ok) = (false, false);
    for _ in 0..64 {
        let mut line = String::new();
        if reader.read_line(&mut line).map_err(|e| format!("读取响应头失败: {}", e))? == 0 || line == "\r\n" || line == "\n" { break; }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("upgrade") && v.to_ascii_lowercase().contains("websocket") { upgraded = true; }
            else if k.trim().eq_ignore_ascii_case("sec-websocket-accept") && v.trim() == expected_accept { accept_ok = true; }
        }
    }
    if !upgraded || !accept_ok { return Err("WebSocket 握手校验未通过 (Upgrade / Sec-WebSocket-Accept)".to_string()); }
    Ok(reader)
}

fn classify_chain_channel(chains: &[String]) -> &'static str {
    if chains.iter().any(|c| c == AI_GROUP) { "ai" }
    else if chains.iter().any(|c| c.eq_ignore_ascii_case("DIRECT")) { "direct" }
    else if chains.iter().any(|c| c.to_uppercase().starts_with("REJECT")) { "reject" }
    else if chains.iter().any(|c| !c.is_empty()) { "main" }
    else { "other" }
}

fn sample_concord_rss_mb() -> Option<f64> {
    #[cfg(unix)]
    { Command::new("ps").args(["-axo", "rss=,comm="]).output().ok().filter(|o| o.status.success()).and_then(|o| parse_concord_rss_mb_from_ps(&String::from_utf8_lossy(&o.stdout))) }
    #[cfg(not(unix))]
    { None }
}

fn jstr<'a>(v: Option<&'a Value>, key: &str) -> &'a str { v.and_then(|m| m.get(key)).and_then(Value::as_str).unwrap_or("") }

fn parse_overview_with_ctx(body: &str, native_active: bool, core_memory_mb: Option<f64>) -> Result<LiveConnectionsOverview, String> {
    let parsed: Value = serde_json::from_str(body).map_err(|e| format!("解析连接流 JSON 失败: {}", e))?;
    let (upload_total_bytes, download_total_bytes) = (
        parsed.get("uploadTotal").and_then(Value::as_u64).unwrap_or(0),
        parsed.get("downloadTotal").and_then(Value::as_u64).unwrap_or(0),
    );
    let mut items = Vec::new();
    if let Some(arr) = parsed.get("connections").and_then(Value::as_array) {
        for c in arr {
            let id = jstr(Some(c), "id").to_string();
            if id.is_empty() { continue; }
            let meta = c.get("metadata");
            let raw_host = jstr(meta, "host");
            let host = if !raw_host.is_empty() { raw_host } else { jstr(meta, "sniffHost") }.to_string();
            let destination_port = meta.and_then(|m| m.get("destinationPort"))
                .and_then(|v| v.as_str().map(String::from).or_else(|| v.as_u64().map(|n| n.to_string()))).unwrap_or_default();
            let net = jstr(meta, "network");
            let network = if net.is_empty() { "TCP".to_string() } else { net.to_uppercase() };
            let raw_chains: Vec<String> = c.get("chains").and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            let channel_tag = classify_chain_channel(&raw_chains).to_string();
            let chain_summary = raw_chains.into_iter().rev().collect::<Vec<_>>().join(" → ");
            items.push(LiveConnectionItem {
                id, host, destination_ip: jstr(meta, "destinationIP").to_string(), destination_port,
                network, process: jstr(meta, "process").to_string(), rule: jstr(Some(c), "rule").to_string(),
                rule_payload: jstr(Some(c), "rulePayload").to_string(), chain_summary, channel_tag,
                upload_bytes: c.get("upload").and_then(Value::as_u64).unwrap_or(0),
                download_bytes: c.get("download").and_then(Value::as_u64).unwrap_or(0),
                start: jstr(Some(c), "start").to_string(),
            });
        }
    }
    items.sort_by(|a, b| (b.download_bytes + b.upload_bytes).cmp(&(a.download_bytes + a.upload_bytes)).then_with(|| b.start.cmp(&a.start)));
    let active_count = items.len();
    items.truncate(150);
    Ok(LiveConnectionsOverview {
        engine_active: true, native_concord: native_active, core_memory_mb,
        bbr_enabled: native_active, tcp_concurrent_enabled: native_active,
        active_count, upload_total_bytes, download_total_bytes,
        up_rate_bps: None, down_rate_bps: None, connections: items,
    })
}

pub fn build_live_connections_overview_from_json(body: &str) -> Result<LiveConnectionsOverview, String> {
    let native_active = is_native_concord_active();
    parse_overview_with_ctx(body, native_active, native_active.then(sample_concord_rss_mb).flatten())
}

fn is_gen_active(my_gen: u64) -> bool { STREAM_ACTIVE.load(Ordering::SeqCst) && STREAM_GEN.load(Ordering::SeqCst) == my_gen }

fn sleep_interruptible(my_gen: u64, total_ms: u64) -> bool {
    for _ in 0..(total_ms / 100).max(1) {
        if !is_gen_active(my_gen) { return false; }
        std::thread::sleep(Duration::from_millis(100));
    }
    is_gen_active(my_gen)
}

struct TrafficTicker {
    up_bps: AtomicU64,
    down_bps: AtomicU64,
    has_sample: AtomicBool,
    stop: AtomicBool,
}

fn run_traffic_ws(my_gen: u64, ctrl: &str, secret: Option<&str>, ticker: &TrafficTicker) {
    let Ok(mut reader) = connect_loopback_ws(ctrl, secret, "/traffic") else { return };
    let mut prng = u64::from_le_bytes(random_bytes_16()[0..8].try_into().unwrap_or([7; 8]));
    let mut frag_buf: Vec<u8> = Vec::new();
    while is_gen_active(my_gen) && !ticker.stop.load(Ordering::Relaxed) {
        match read_ws_frame(&mut reader) {
            Ok(WsReadStep::IdleTimeout) => continue,
            Ok(WsReadStep::Eof) | Err(_) => break,
            Ok(WsReadStep::Frame(f)) => match f.opcode {
                0x9 => {
                    let pong = encode_client_ws_frame(0xA, &f.payload, next_mask_key(&mut prng));
                    if reader.get_mut().write_all(&pong).and_then(|_| reader.get_mut().flush()).is_err() { break; }
                }
                0x8 => break,
                0x0..=0x2 => {
                    if f.opcode != 0x0 { frag_buf.clear(); }
                    if frag_buf.len().saturating_add(f.payload.len()) > 65_536 { break; }
                    frag_buf.extend_from_slice(&f.payload);
                    if f.fin {
                        if let Ok(v) = serde_json::from_slice::<Value>(&frag_buf) {
                            if let (Some(u), Some(d)) = (v.get("up").and_then(Value::as_u64), v.get("down").and_then(Value::as_u64)) {
                                ticker.up_bps.store(u, Ordering::Relaxed);
                                ticker.down_bps.store(d, Ordering::Relaxed);
                                ticker.has_sample.store(true, Ordering::Release);
                            }
                        }
                        frag_buf.clear();
                    }
                }
                _ => {}
            },
        }
    }
}

fn run_ws_session(app: &AppHandle, my_gen: u64, ctrl: &str, secret: Option<&str>, native: bool) {
    let Ok(mut reader) = connect_loopback_ws(ctrl, secret, "/connections?interval=1000") else { return };
    let ticker = TrafficTicker {
        up_bps: AtomicU64::new(0), down_bps: AtomicU64::new(0),
        has_sample: AtomicBool::new(false), stop: AtomicBool::new(false),
    };
    std::thread::scope(|scope| {
        let ticker_ref = &ticker;
        scope.spawn(move || run_traffic_ws(my_gen, ctrl, secret, ticker_ref));
        let mut prng = u64::from_le_bytes(random_bytes_16()[0..8].try_into().unwrap_or([1; 8]));
        let mut frag_buf: Vec<u8> = Vec::new();
        let (mut last_rss_at, mut cached_rss): (Option<Instant>, Option<f64>) = (None, None);
        let mut prev_totals: Option<(u64, u64, Instant)> = None;
        while is_gen_active(my_gen) {
            match read_ws_frame(&mut reader) {
                Ok(WsReadStep::IdleTimeout) => continue,
                Ok(WsReadStep::Eof) | Err(_) => break,
                Ok(WsReadStep::Frame(frame)) => match frame.opcode {
                    0x9 => {
                        let pong = encode_client_ws_frame(0xA, &frame.payload, next_mask_key(&mut prng));
                        if reader.get_mut().write_all(&pong).and_then(|_| reader.get_mut().flush()).is_err() { break; }
                    }
                    0x8 => {
                        let close = encode_client_ws_frame(0x8, &[0x03, 0xE8], next_mask_key(&mut prng));
                        let _ = reader.get_mut().write_all(&close).and_then(|_| reader.get_mut().flush());
                        break;
                    }
                    0x0..=0x2 => {
                        if frame.opcode != 0x0 { frag_buf.clear(); }
                        if frag_buf.len().saturating_add(frame.payload.len()) > MAX_WS_PAYLOAD_BYTES { break; }
                        frag_buf.extend_from_slice(&frame.payload);
                        if frame.fin {
                            if let Ok(text) = std::str::from_utf8(&frag_buf) {
                                let rss = native.then(|| {
                                    if last_rss_at.map(|t| t.elapsed() >= Duration::from_secs(5)).unwrap_or(true) {
                                        cached_rss = sample_concord_rss_mb();
                                        last_rss_at = Some(Instant::now());
                                    }
                                    cached_rss
                                }).flatten();
                                if is_gen_active(my_gen) {
                                    if let Ok(mut ov) = parse_overview_with_ctx(text, native, rss) {
                                        let now = Instant::now();
                                        let delta_rates = prev_totals.and_then(|(pu, pd, pt)| {
                                            let dt = now.duration_since(pt).as_secs_f64();
                                            (dt >= 0.15 && ov.upload_total_bytes >= pu && ov.download_total_bytes >= pd).then(|| (
                                                ((ov.upload_total_bytes - pu) as f64 / dt).round() as u64,
                                                ((ov.download_total_bytes - pd) as f64 / dt).round() as u64,
                                            ))
                                        });
                                        prev_totals = Some((ov.upload_total_bytes, ov.download_total_bytes, now));
                                        if ticker.has_sample.load(Ordering::Acquire) {
                                            ov.up_rate_bps = Some(ticker.up_bps.load(Ordering::Relaxed));
                                            ov.down_rate_bps = Some(ticker.down_bps.load(Ordering::Relaxed));
                                        } else if let Some((du, dd)) = delta_rates {
                                            ov.up_rate_bps = Some(du);
                                            ov.down_rate_bps = Some(dd);
                                        }
                                        let _ = app.emit(LIVE_CONNECTIONS_EVENT, &ov);
                                    }
                                }
                            }
                            frag_buf.clear();
                        }
                    }
                    _ => {}
                },
            }
        }
        ticker.stop.store(true, Ordering::Relaxed);
        let close = encode_client_ws_frame(0x8, &[0x03, 0xE8], next_mask_key(&mut prng));
        let _ = reader.get_mut().write_all(&close).and_then(|_| reader.get_mut().flush());
    });
}

fn run_stream_worker(app: AppHandle, my_gen: u64) {
    while is_gen_active(my_gen) {
        match resolve_controller_target() {
            Ok(ControllerTarget::NativeLoopback { ctrl_addr, secret }) => run_ws_session(&app, my_gen, &ctrl_addr, Some(&secret), true),
            Ok(ControllerTarget::Verge { http_ctrl: Some(ctrl), secret, .. }) => run_ws_session(&app, my_gen, &ctrl, secret.as_deref(), false),
            Ok(ControllerTarget::Verge { http_ctrl: None, .. }) => {
                let ov = crate::mihomo_cockpit::inspect_live_connections_overview();
                if is_gen_active(my_gen) { let _ = app.emit(LIVE_CONNECTIONS_EVENT, &ov); }
            }
            Err(_) => {
                let inactive = LiveConnectionsOverview {
                    engine_active: false, native_concord: false, core_memory_mb: None,
                    bbr_enabled: false, tcp_concurrent_enabled: false, active_count: 0,
                    upload_total_bytes: 0, download_total_bytes: 0,
                    up_rate_bps: Some(0), down_rate_bps: Some(0), connections: Vec::new(),
                };
                if is_gen_active(my_gen) { let _ = app.emit(LIVE_CONNECTIONS_EVENT, &inactive); }
            }
        }
        if !sleep_interruptible(my_gen, 600) { break; }
    }
}

pub fn start_live_connections_stream(app: AppHandle) -> Result<(), String> {
    let _guard = stream_ctrl_lock().lock().map_err(|_| "实时连接流状态锁异常".to_string())?;
    if STREAM_ACTIVE.load(Ordering::SeqCst) { return Ok(()); }
    let my_gen = STREAM_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    STREAM_ACTIVE.store(true, Ordering::SeqCst);
    std::thread::Builder::new().name("concord-ws-live".to_string()).spawn(move || run_stream_worker(app, my_gen)).map(|_| ()).map_err(|e| {
        STREAM_ACTIVE.store(false, Ordering::SeqCst);
        format!("启动实时活跃连接监听线程失败: {}", e)
    })
}

pub fn stop_live_connections_stream() {
    let _guard = stream_ctrl_lock().lock();
    STREAM_ACTIVE.store(false, Ordering::SeqCst);
    STREAM_GEN.fetch_add(1, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::net::TcpListener;

    #[test]
    fn test_rfc6455_accept_key_extended_frames_and_masking() {
        assert_eq!(compute_websocket_accept("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        for size in [42usize, 320usize, 70_000usize] {
            let payload = vec![0xABu8; size];
            let wire = encode_client_ws_frame(0x1, &payload, [0x12, 0x34, 0x56, 0x78]);
            match read_ws_frame(&mut Cursor::new(wire)).expect("decode frame") {
                WsReadStep::Frame(f) => assert!(f.fin && f.opcode == 0x1 && f.payload == payload),
                other => panic!("unexpected step: {:?}", other),
            }
        }
    }

    #[test]
    fn test_loopback_ws_handshake_ping_pong_and_json_overview() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ctrl = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let (mut key, mut auth_ok) = (String::new(), false);
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() { break; }
                if let Some((k, v)) = line.split_once(':') {
                    if k.eq_ignore_ascii_case("sec-websocket-key") { key = v.trim().to_string(); }
                    else if k.eq_ignore_ascii_case("authorization") && v.trim() == "Bearer s3cr3t" { auth_ok = true; }
                }
            }
            assert!(auth_ok);
            let resp = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                compute_websocket_accept(&key)
            );
            s.write_all(resp.as_bytes()).unwrap();
            s.write_all(&[0x89, 0x02, b'h', b'i']).unwrap();
            let json = br#"{"uploadTotal":100,"downloadTotal":500,"connections":[{"id":"c1","metadata":{"host":"api.anthropic.com","destinationIP":"1.1.1.1","destinationPort":"443","network":"tcp","process":"Cursor"},"rule":"DOMAIN-SUFFIX","rulePayload":"anthropic.com","chains":["Node-JP","\ud83e\udd16 AI"],"upload":40,"download":260,"start":"2026-12-20T00:00:00Z"}]}"#;
            let mut hdr = vec![0x81, 126];
            hdr.extend_from_slice(&(json.len() as u16).to_be_bytes());
            s.write_all(&hdr).unwrap();
            s.write_all(json).unwrap();
            s.flush().unwrap();
            let WsReadStep::Frame(pong) = read_ws_frame(&mut r).unwrap() else { panic!("expected pong") };
            assert!(pong.opcode == 0xA && pong.payload == b"hi");
        });

        let mut ws = connect_loopback_ws(&ctrl, Some("s3cr3t"), "/connections?interval=1000").unwrap();
        let WsReadStep::Frame(ping) = read_ws_frame(&mut ws).unwrap() else { panic!("ping") };
        assert_eq!(ping.opcode, 0x9);
        ws.get_mut().write_all(&encode_client_ws_frame(0xA, &ping.payload, [1, 2, 3, 4])).unwrap();
        let WsReadStep::Frame(txt) = read_ws_frame(&mut ws).unwrap() else { panic!("text") };
        let ov = parse_overview_with_ctx(std::str::from_utf8(&txt.payload).unwrap(), true, Some(38.5)).unwrap();
        assert_eq!(ov.active_count, 1);
        assert_eq!(ov.connections[0].channel_tag, "ai");
        assert_eq!(ov.connections[0].host, "api.anthropic.com");
        server.join().unwrap();
    }
}
