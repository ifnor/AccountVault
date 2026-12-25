use crate::vault;
use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use rand::RngCore;
use serde::{Deserialize, Serialize};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use {
    crate::AppState,
    parking_lot::Mutex,
    std::collections::HashMap,
    std::io::{BufRead, BufReader, Read, Write},
    std::net::{TcpListener, TcpStream},
    std::sync::atomic::{AtomicBool, Ordering},
    std::sync::OnceLock,
    tauri::{AppHandle, Emitter, Manager},
};

pub const DEFAULT_LAN_PORT: u16 = 47292;
const LAN_AAD: &[u8] = b"AccountVault:LAN:v1";
const MAX_CLOCK_SKEW_SECS: i64 = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanSyncConfig {
    pub enabled: bool,
    pub port: u16,
    pub secret_hex: String,
    pub device_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LanSyncStatus {
    pub enabled: bool,
    pub running: bool,
    pub host: String,
    pub port: u16,
    pub secret_hex: String,
    pub device_name: String,
    pub pairing_uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanPeerConfig {
    pub host: String,
    pub port: u16,
    pub secret_hex: String,
    #[serde(default)]
    pub device_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanCommandPayload {
    pub action: String,
    pub timestamp: i64,
    pub nonce: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub account: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub totp_code: String,
    #[serde(default)]
    pub master_password: String,
    #[serde(default)]
    pub sender: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LanEncryptedEnvelope {
    v: u8,
    iv: String,
    data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanCommandResult {
    pub ok: bool,
    pub message: String,
}

fn generate_secret_hex() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| format!("AccountVault-{}", std::env::consts::OS))
}

pub fn detect_lan_ip() -> String {
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0")
        && sock.connect("8.8.8.8:80").is_ok()
        && let Ok(addr) = sock.local_addr()
    {
        return addr.ip().to_string();
    }
    "127.0.0.1".to_string()
}

pub fn load_lan_config() -> LanSyncConfig {
    if let Ok(Some(bytes)) = vault::load_encrypted_setting("lan_sync_config")
        && let Ok(cfg) = serde_json::from_slice::<LanSyncConfig>(&bytes)
        && cfg.secret_hex.len() == 64
    {
        return cfg;
    }
    let cfg = LanSyncConfig {
        enabled: false, // 安全默认：局域网协同默认关闭，需用户显式开启
        port: DEFAULT_LAN_PORT,
        secret_hex: generate_secret_hex(),
        device_name: default_device_name(),
    };
    let _ = save_lan_config(&cfg);
    cfg
}

pub fn save_lan_config(cfg: &LanSyncConfig) -> Result<(), String> {
    let data = serde_json::to_vec(cfg).map_err(|e| format!("序列化局域网配置失败: {e}"))?;
    vault::save_encrypted_setting("lan_sync_config", &data)
}

pub fn load_lan_peer() -> Option<LanPeerConfig> {
    vault::load_encrypted_setting("lan_peer_config")
        .ok()
        .flatten()
        .and_then(|b| serde_json::from_slice::<LanPeerConfig>(&b).ok())
}

pub fn save_lan_peer(peer: Option<&LanPeerConfig>) -> Result<(), String> {
    match peer {
        Some(p) => {
            let data = serde_json::to_vec(p).map_err(|e| format!("序列化配对设备失败: {e}"))?;
            vault::save_encrypted_setting("lan_peer_config", &data)
        }
        None => vault::save_encrypted_setting("lan_peer_config", b""),
    }
}

pub fn build_pairing_uri(host: &str, port: u16, secret_hex: &str, device_name: &str) -> String {
    let encoded_name = BASE64.encode(device_name.as_bytes());
    format!("avlan://pair?host={host}&port={port}&key={secret_hex}&name={encoded_name}")
}

pub fn parse_pairing_uri(raw: &str) -> Result<LanPeerConfig, String> {
    let trimmed = raw.trim();
    if !trimmed.starts_with("avlan://pair?") {
        return Err("无效的配对码，应以 avlan://pair? 开头".to_string());
    }
    let query = &trimmed["avlan://pair?".len()..];
    let mut host = String::new();
    let mut port: u16 = DEFAULT_LAN_PORT;
    let mut secret_hex = String::new();
    let mut device_name = String::new();

    for part in query.split('&') {
        if let Some((k, v)) = part.split_once('=') {
            match k {
                "host" => host = v.trim().to_string(),
                "port" => port = v.trim().parse().unwrap_or(DEFAULT_LAN_PORT),
                "key" => secret_hex = v.trim().to_string(),
                "name" => {
                    if let Ok(bytes) = BASE64.decode(v.trim())
                        && let Ok(s) = String::from_utf8(bytes)
                    {
                        device_name = s;
                    }
                }
                _ => {}
            }
        }
    }

    if host.is_empty() {
        return Err("配对码缺少主机地址".to_string());
    }
    if secret_hex.len() != 64 || hex::decode(&secret_hex).is_err() {
        return Err("配对码密钥格式非法".to_string());
    }

    let final_name = if device_name.is_empty() {
        host.clone()
    } else {
        device_name
    };
    Ok(LanPeerConfig {
        host,
        port,
        secret_hex,
        device_name: final_name,
    })
}

pub fn encrypt_lan_payload(payload: &LanCommandPayload, secret_hex: &str) -> Result<String, String> {
    let key_bytes = hex::decode(secret_hex).map_err(|_| "配对密钥格式错误".to_string())?;
    if key_bytes.len() != 32 {
        return Err("配对密钥长度错误".to_string());
    }
    let cipher = Aes256Gcm::new_from_slice(&key_bytes).map_err(|e| format!("初始化加密器失败: {e}"))?;
    let mut iv = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut iv);
    let plain = serde_json::to_vec(payload).map_err(|e| format!("序列化指令失败: {e}"))?;
    let ct = cipher
        .encrypt(
            Nonce::from_slice(&iv),
            aes_gcm::aead::Payload {
                msg: &plain,
                aad: LAN_AAD,
            },
        )
        .map_err(|e| format!("加密指令失败: {e}"))?;
    let env = LanEncryptedEnvelope {
        v: 1,
        iv: hex::encode(iv),
        data: BASE64.encode(ct),
    };
    serde_json::to_string(&env).map_err(|e| format!("编码密文信封失败: {e}"))
}

pub fn decrypt_lan_payload(body: &str, secret_hex: &str) -> Result<LanCommandPayload, String> {
    let key_bytes = hex::decode(secret_hex).map_err(|_| "本机密钥格式错误".to_string())?;
    if key_bytes.len() != 32 {
        return Err("本机密钥长度错误".to_string());
    }
    let env: LanEncryptedEnvelope =
        serde_json::from_str(body).map_err(|_| "密文信封格式非法".to_string())?;
    let iv = hex::decode(&env.iv).map_err(|_| "IV 解码失败".to_string())?;
    if iv.len() != 12 {
        return Err("IV 长度非法".to_string());
    }
    let ct = BASE64
        .decode(&env.data)
        .map_err(|_| "密文解码失败".to_string())?;
    let cipher = Aes256Gcm::new_from_slice(&key_bytes).map_err(|e| format!("初始化解密器失败: {e}"))?;
    let plain = cipher
        .decrypt(
            Nonce::from_slice(&iv),
            aes_gcm::aead::Payload {
                msg: &ct,
                aad: LAN_AAD,
            },
        )
        .map_err(|_| "配对密钥不匹配或密文已被篡改".to_string())?;
    serde_json::from_slice(&plain).map_err(|_| "指令内容解析失败".to_string())
}

pub async fn send_lan_command(
    peer: &LanPeerConfig,
    mut payload: LanCommandPayload,
) -> Result<LanCommandResult, String> {
    payload.timestamp = chrono::Utc::now().timestamp();
    if payload.nonce.is_empty() {
        let mut n = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut n);
        payload.nonce = hex::encode(n);
    }
    if payload.sender.is_empty() {
        payload.sender = default_device_name();
    }

    let encrypted = encrypt_lan_payload(&payload, &peer.secret_hex)?;
    let url = format!("http://{}:{}/api/lan/command", peer.host.trim(), peer.port);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .map_err(|e| format!("创建网络客户端失败: {e}"))?;

    let resp = client
        .post(&url)
        .header("Content-Type", "application/json")
        .body(encrypted)
        .send()
        .await
        .map_err(|e| format!("连接局域网设备失败（请确认两台设备在同一局域网且桌面端已开启协同）: {e}"))?;

    let text = resp
        .text()
        .await
        .map_err(|e| format!("读取响应失败: {e}"))?;
    serde_json::from_str::<LanCommandResult>(&text)
        .map_err(|_| format!("设备返回了异常响应: {text}"))
}

// ==================== DESKTOP LAN SERVER ====================

#[cfg(not(any(target_os = "android", target_os = "ios")))]
static LAN_SERVER_RUNNING: AtomicBool = AtomicBool::new(false);

#[cfg(not(any(target_os = "android", target_os = "ios")))]
static LAN_SERVER_STARTED: AtomicBool = AtomicBool::new(false);

#[cfg(not(any(target_os = "android", target_os = "ios")))]
static SEEN_NONCES: OnceLock<Mutex<HashMap<String, i64>>> = OnceLock::new();

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn check_and_record_nonce(nonce: &str, now: i64) -> Result<(), String> {
    if nonce.len() < 16 {
        return Err("缺少有效防重放 Nonce".to_string());
    }
    let map_lock = SEEN_NONCES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map_lock.lock();
    map.retain(|_, ts| now - *ts <= 60);
    if map.contains_key(nonce) {
        return Err("检测到重放请求，已拒绝".to_string());
    }
    map.insert(nonce.to_string(), now);
    Ok(())
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn get_lan_status() -> LanSyncStatus {
    let cfg = load_lan_config();
    let host = detect_lan_ip();
    let pairing_uri = build_pairing_uri(&host, cfg.port, &cfg.secret_hex, &cfg.device_name);
    LanSyncStatus {
        enabled: cfg.enabled,
        running: LAN_SERVER_RUNNING.load(Ordering::Relaxed),
        host,
        port: cfg.port,
        secret_hex: cfg.secret_hex,
        device_name: cfg.device_name,
        pairing_uri,
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn get_lan_status() -> LanSyncStatus {
    let cfg = load_lan_config();
    LanSyncStatus {
        enabled: false,
        running: false,
        host: detect_lan_ip(),
        port: cfg.port,
        secret_hex: cfg.secret_hex,
        device_name: cfg.device_name,
        pairing_uri: String::new(),
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn regenerate_lan_secret() -> Result<LanSyncStatus, String> {
    let mut cfg = load_lan_config();
    cfg.secret_hex = generate_secret_hex();
    save_lan_config(&cfg)?;
    Ok(get_lan_status())
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn regenerate_lan_secret() -> Result<LanSyncStatus, String> {
    Err("移动端不作为局域网协同服务端运行".to_string())
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn set_lan_enabled(app: AppHandle, enabled: bool) -> Result<LanSyncStatus, String> {
    let mut cfg = load_lan_config();
    cfg.enabled = enabled;
    save_lan_config(&cfg)?;
    if enabled {
        ensure_lan_server_started(app);
    }
    Ok(get_lan_status())
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn ensure_lan_server_started(app: AppHandle) {
    if LAN_SERVER_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let cfg = load_lan_config();
    let port = cfg.port;
    std::thread::spawn(move || {
        let addr = format!("0.0.0.0:{port}");
        let Ok(listener) = TcpListener::bind(&addr) else {
            LAN_SERVER_RUNNING.store(false, Ordering::Relaxed);
            LAN_SERVER_STARTED.store(false, Ordering::SeqCst);
            return;
        };
        LAN_SERVER_RUNNING.store(true, Ordering::Relaxed);
        for stream in listener.incoming().flatten() {
            let app_clone = app.clone();
            std::thread::spawn(move || {
                handle_lan_connection(stream, &app_clone);
            });
        }
        LAN_SERVER_RUNNING.store(false, Ordering::Relaxed);
    });
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn write_http_json(stream: &mut TcpStream, status: u16, res: &LanCommandResult) {
    let body = serde_json::to_string(res).unwrap_or_else(|_| r#"{"ok":false,"message":"err"}"#.to_string());
    let reason = if status == 200 { "OK" } else if status == 403 { "Forbidden" } else { "Bad Request" };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn handle_lan_connection(mut stream: TcpStream, app: &AppHandle) {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    let cfg = load_lan_config();
    if !cfg.enabled {
        write_http_json(
            &mut stream,
            403,
            &LanCommandResult {
                ok: false,
                message: "桌面端未开启局域网协同服务".to_string(),
            },
        );
        return;
    }

    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }
    let mut content_len: usize = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            content_len = v.trim().parse().unwrap_or(0);
        }
    }

    if !request_line.starts_with("POST /api/lan/command") || content_len == 0 || content_len > 65536 {
        write_http_json(
            &mut stream,
            400,
            &LanCommandResult {
                ok: false,
                message: "非法请求".to_string(),
            },
        );
        return;
    }

    let mut body_buf = vec![0u8; content_len];
    if reader.read_exact(&mut body_buf).is_err() {
        return;
    }
    let body_str = String::from_utf8_lossy(&body_buf);

    let payload = match decrypt_lan_payload(&body_str, &cfg.secret_hex) {
        Ok(p) => p,
        Err(e) => {
            write_http_json(&mut stream, 403, &LanCommandResult { ok: false, message: e });
            return;
        }
    };

    let now = chrono::Utc::now().timestamp();
    if (now - payload.timestamp).abs() > MAX_CLOCK_SKEW_SECS {
        write_http_json(
            &mut stream,
            403,
            &LanCommandResult {
                ok: false,
                message: "请求已过期，请检查两台设备系统时间".to_string(),
            },
        );
        return;
    }
    if let Err(e) = check_and_record_nonce(&payload.nonce, now) {
        write_http_json(&mut stream, 403, &LanCommandResult { ok: false, message: e });
        return;
    }

    let result = match payload.action.as_str() {
        "ping" => LanCommandResult {
            ok: true,
            message: format!("已安全连接到 {}", cfg.device_name),
        },
        "remote_lock" => {
            let st = app.state::<AppState>();
            *st.master_password.write() = None;
            *st.vault_key.write() = None;
            st.records.write().clear();
            let _ = app.emit("vault-remote-locked", payload.sender.clone());
            LanCommandResult {
                ok: true,
                message: "桌面端保险库已立即锁定".to_string(),
            }
        }
        "remote_unlock" => {
            if payload.master_password.is_empty() {
                LanCommandResult {
                    ok: false,
                    message: "缺少解锁凭据".to_string(),
                }
            } else {
                match vault::unlock_vault_db(&payload.master_password) {
                    Ok((records, key, salt)) => {
                        let st = app.state::<AppState>();
                        *st.master_password.write() = Some(payload.master_password);
                        *st.vault_key.write() = Some((key, salt));
                        *st.records.write() = records;
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                        let _ = app.emit("vault-lan-unlocked", payload.sender.clone());
                        LanCommandResult {
                            ok: true,
                            message: "桌面端已通过局域网安全解锁".to_string(),
                        }
                    }
                    Err(e) => LanCommandResult {
                        ok: false,
                        message: format!("桌面端解锁失败: {e}"),
                    },
                }
            }
        }
        "push_credential" => {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_focus();
            }
            let _ = app.emit("lan-credential-received", &payload);
            LanCommandResult {
                ok: true,
                message: "凭据已加密推送至桌面端".to_string(),
            }
        }
        "trigger_sync" => {
            let _ = app.emit("lan-trigger-sync", payload.sender.clone());
            LanCommandResult {
                ok: true,
                message: "已通知桌面端触发云端同步".to_string(),
            }
        }
        _ => LanCommandResult {
            ok: false,
            message: "不支持的协同指令".to_string(),
        },
    };

    write_http_json(&mut stream, 200, &result);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lan_pairing_uri_and_encryption_roundtrip() {
        let secret = generate_secret_hex();
        let uri = build_pairing_uri("192.168.1.88", 47292, &secret, "MyDesktop");
        let peer = parse_pairing_uri(&uri).unwrap();
        assert_eq!(peer.host, "192.168.1.88");
        assert_eq!(peer.port, 47292);
        assert_eq!(peer.secret_hex, secret);
        assert_eq!(peer.device_name, "MyDesktop");

        let payload = LanCommandPayload {
            action: "push_credential".to_string(),
            timestamp: 1_700_000_000,
            nonce: "0123456789abcdef0123456789abcdef".to_string(),
            title: "GitHub".to_string(),
            account: "octocat".to_string(),
            password: "secret!".to_string(),
            totp_code: "123456".to_string(),
            master_password: String::new(),
            sender: "Phone".to_string(),
        };
        let enc = encrypt_lan_payload(&payload, &secret).unwrap();
        let dec = decrypt_lan_payload(&enc, &secret).unwrap();
        assert_eq!(dec.action, "push_credential");
        assert_eq!(dec.title, "GitHub");
        assert_eq!(dec.password, "secret!");

        let wrong_secret = generate_secret_hex();
        assert!(decrypt_lan_payload(&enc, &wrong_secret).is_err());
    }
}
