use crate::vault;
use crate::webdav::{self, WebDavConfig};
use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use rand::RngCore;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde::{Deserialize, Serialize};

const CONTROL_AAD: &[u8] = b"AccountVault:v1";

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct RemoteControlState {
    #[serde(default)]
    pub lock_epoch: u64,
    #[serde(default)]
    pub locked_at: i64,
    #[serde(default)]
    pub locked_by: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ControlEnvelope {
    version: u8,
    salt: String,
    nonce: String,
    data: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RemoteLockCheckResult {
    pub should_lock: bool,
    pub remote_epoch: u64,
    pub local_epoch: u64,
    pub locked_by: String,
    pub locked_at: i64,
    pub reason: String,
}

pub fn encrypt_control_state(
    state: &RemoteControlState,
    key: &[u8; 32],
    salt: &[u8; 16],
) -> Result<String, String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| format!("初始化加密器失败: {e}"))?;
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let plain = serde_json::to_vec(state).map_err(|e| format!("序列化控制状态失败: {e}"))?;
    let encrypted = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            aes_gcm::aead::Payload {
                msg: &plain,
                aad: CONTROL_AAD,
            },
        )
        .map_err(|e| format!("加密控制信封失败: {e}"))?;

    let env = ControlEnvelope {
        version: 1,
        salt: hex::encode(salt),
        nonce: hex::encode(nonce_bytes),
        data: BASE64.encode(encrypted),
    };
    serde_json::to_string_pretty(&env).map_err(|e| format!("编码控制信封失败: {e}"))
}

pub fn decrypt_control_state(blob: &str, key: &[u8; 32], salt: &[u8; 16]) -> Result<RemoteControlState, String> {
    let env: ControlEnvelope =
        serde_json::from_str(blob).map_err(|e| format!("解析控制信封失败: {e}"))?;
    if env.salt != hex::encode(salt) {
        return Err("控制信封盐值与当前保险库不一致".to_string());
    }
    let nonce_vec = hex::decode(&env.nonce).map_err(|e| format!("解码 Nonce 失败: {e}"))?;
    if nonce_vec.len() != 12 {
        return Err("控制信封 Nonce 长度非法".to_string());
    }
    let cipher_bytes = BASE64
        .decode(&env.data)
        .map_err(|e| format!("解码密文失败: {e}"))?;
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| format!("初始化解密器失败: {e}"))?;
    let plain = cipher
        .decrypt(
            Nonce::from_slice(&nonce_vec),
            aes_gcm::aead::Payload {
                msg: &cipher_bytes,
                aad: CONTROL_AAD,
            },
        )
        .map_err(|_| "解密远程控制信封失败".to_string())?;
    serde_json::from_slice(&plain).map_err(|e| format!("反序列化控制状态失败: {e}"))
}

pub fn load_seen_lock_epoch() -> u64 {
    vault::load_encrypted_setting("remote_lock_epoch")
        .ok()
        .flatten()
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0)
}

pub fn save_seen_lock_epoch(epoch: u64) -> Result<(), String> {
    vault::save_encrypted_setting("remote_lock_epoch", epoch.to_string().as_bytes())
}

fn control_file_url(config: &WebDavConfig) -> Result<String, String> {
    let trimmed = config.url.trim();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("WebDAV 地址必须以 http:// 或 https:// 开头".to_string());
    }
    let base = if trimmed.ends_with('/') {
        trimmed.to_string()
    } else {
        format!("{trimmed}/")
    };
    Ok(format!("{base}control.avault"))
}

fn build_headers(config: &WebDavConfig) -> Result<HeaderMap, String> {
    let mut headers = HeaderMap::new();
    let credentials = format!("{}:{}", config.username.trim(), config.password);
    let encoded = BASE64.encode(credentials.as_bytes());
    let auth = format!("Basic {encoded}");
    headers.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&auth).map_err(|e| format!("构造认证头失败: {e}"))?,
    );
    Ok(headers)
}

fn current_device_label() -> String {
    let os = std::env::consts::OS;
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "AccountVault".to_string());
    format!("{host} ({os})")
}

pub async fn fetch_remote_control_state(
    config: &WebDavConfig,
    key: &[u8; 32],
    salt: &[u8; 16],
) -> Result<Option<RemoteControlState>, String> {
    let url = control_file_url(config)?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|e| format!("创建网络客户端失败: {e}"))?;
    let resp = client
        .get(&url)
        .headers(build_headers(config)?)
        .send()
        .await
        .map_err(|e| format!("拉取远程控制状态失败: {e}"))?;
    if resp.status().as_u16() == 404 {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(format!("读取远程控制文件失败 (HTTP {})", resp.status()));
    }
    let body = resp
        .text()
        .await
        .map_err(|e| format!("读取远程控制内容失败: {e}"))?;
    let state = decrypt_control_state(&body, key, salt)?;
    Ok(Some(state))
}

pub async fn trigger_remote_lock_all(
    key: &[u8; 32],
    salt: &[u8; 16],
    reason: Option<String>,
) -> Result<RemoteControlState, String> {
    let config = webdav::load_config()?.ok_or("请先在「云端同步」中配置 WebDAV 后再使用远程锁定")?;
    let prev = fetch_remote_control_state(&config, key, salt)
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    let local_seen = load_seen_lock_epoch();
    let next_epoch = prev.lock_epoch.max(local_seen) + 1;
    let now = chrono::Utc::now().timestamp();

    let next_state = RemoteControlState {
        lock_epoch: next_epoch,
        locked_at: now,
        locked_by: current_device_label(),
        reason: reason
            .unwrap_or_default()
            .trim()
            .to_string(),
    };

    let blob = encrypt_control_state(&next_state, key, salt)?;
    let url = control_file_url(&config)?;
    let mut headers = build_headers(&config)?;
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("创建网络客户端失败: {e}"))?;
    let resp = client
        .put(&url)
        .headers(headers)
        .body(blob)
        .send()
        .await
        .map_err(|e| format!("上传远程锁定指令失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("上传远程锁定指令失败 (HTTP {})", resp.status()));
    }

    // 发起锁定的本机同步更新本地 epoch，避免误锁当前操作会话
    save_seen_lock_epoch(next_epoch)?;
    Ok(next_state)
}

pub async fn check_remote_lock(
    key: &[u8; 32],
    salt: &[u8; 16],
) -> Result<RemoteLockCheckResult, String> {
    let local_epoch = load_seen_lock_epoch();
    let Some(config) = webdav::load_config()? else {
        return Ok(RemoteLockCheckResult {
            should_lock: false,
            remote_epoch: local_epoch,
            local_epoch,
            locked_by: String::new(),
            locked_at: 0,
            reason: String::new(),
        });
    };

    let Some(remote) = fetch_remote_control_state(&config, key, salt).await? else {
        return Ok(RemoteLockCheckResult {
            should_lock: false,
            remote_epoch: 0,
            local_epoch,
            locked_by: String::new(),
            locked_at: 0,
            reason: String::new(),
        });
    };

    let should_lock = remote.lock_epoch > local_epoch;
    if should_lock {
        let _ = save_seen_lock_epoch(remote.lock_epoch);
    }

    Ok(RemoteLockCheckResult {
        should_lock,
        remote_epoch: remote.lock_epoch,
        local_epoch,
        locked_by: remote.locked_by,
        locked_at: remote.locked_at,
        reason: remote.reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_state_encrypt_decrypt_roundtrip() {
        let key = [0x42u8; 32];
        let salt = [0x19u8; 16];
        let state = RemoteControlState {
            lock_epoch: 7,
            locked_at: 1_700_000_000,
            locked_by: "Pixel (android)".to_string(),
            reason: "设备遗失紧急锁定".to_string(),
        };
        let blob = encrypt_control_state(&state, &key, &salt).unwrap();
        let decoded = decrypt_control_state(&blob, &key, &salt).unwrap();
        assert_eq!(decoded, state);

        // Wrong salt or wrong key must fail
        let bad_salt = [0x20u8; 16];
        assert!(decrypt_control_state(&blob, &key, &bad_salt).is_err());
        let bad_key = [0x43u8; 32];
        assert!(decrypt_control_state(&blob, &bad_key, &salt).is_err());
    }
}
