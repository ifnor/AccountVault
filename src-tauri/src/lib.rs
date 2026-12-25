pub mod android_autofill;
pub mod backups;
#[cfg(not(target_os = "android"))]
pub mod browser_bridge;
pub mod favicon;
pub mod hello;
pub mod in_app_browser;
pub mod lan_sync;
pub mod models;
pub mod remote_control;
pub mod takeover;
pub mod totp;
pub mod updater;
pub mod utils;
pub mod vault;
pub mod webdav;

use android_autofill::{consume_android_pending_saves, sync_android_autofill_records};
use models::{AccountRecord, TotpQrResult, TotpResult};
use parking_lot::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri::Emitter;
use tauri::{Manager, State};

static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(true);

pub struct AppState {
    pub master_password: RwLock<Option<String>>,
    pub vault_key: RwLock<Option<([u8; 32], [u8; 16])>>,
    pub records: RwLock<Vec<AccountRecord>>,
}

#[tauri::command]
fn check_vault_exists() -> bool {
    vault::vault_exists()
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct HelloStatus {
    pub available: bool,
    pub enrolled: bool,
}

#[tauri::command]
async fn check_windows_hello_status() -> Result<HelloStatus, String> {
    let available = hello::check_hello_availability().await.unwrap_or(false);
    let enrolled = hello::is_hello_enrolled();
    Ok(HelloStatus {
        available,
        enrolled,
    })
}

#[tauri::command]
async fn enable_windows_hello(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let password = {
        let guard = state.master_password.read();
        guard
            .as_ref()
            .ok_or("请先解锁保险库后再启用 Windows Hello")?
            .clone()
    };
    let _ = window.show();
    let _ = window.set_focus();
    #[cfg(target_os = "windows")]
    let raw_hwnd = window.hwnd().ok().map(|h| h.0 as isize);
    #[cfg(not(target_os = "windows"))]
    let raw_hwnd: Option<isize> = None;
    let verified =
        hello::verify_user_consent("验证身份以启用 Windows Hello / PIN 快速解锁", raw_hwnd).await?;
    if !verified {
        return Err("身份验证未通过或已取消".to_string());
    }
    hello::save_hello_credentials(&password)?;
    Ok(())
}

#[tauri::command]
fn disable_windows_hello() -> Result<(), String> {
    hello::disable_hello()
}

#[tauri::command]
async fn unlock_vault_with_hello(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
) -> Result<Vec<AccountRecord>, String> {
    let _ = window.show();
    let _ = window.set_focus();
    #[cfg(target_os = "windows")]
    let raw_hwnd = window.hwnd().ok().map(|h| h.0 as isize);
    #[cfg(not(target_os = "windows"))]
    let raw_hwnd: Option<isize> = None;
    let verified = hello::verify_user_consent(
        "验证 Windows Hello / PIN 身份以解锁账号管家",
        raw_hwnd,
    )
    .await?;
    if !verified {
        return Err("身份验证未通过或已取消".to_string());
    }
    let password = hello::get_hello_credentials()?;
    if !vault::vault_exists() {
        return Err("保险库数据库不存在，请先创建保险库".to_string());
    }
    let (mut records, key, salt) = vault::unlock_vault_db(&password)?;
    consume_android_pending_saves(&mut records, &key);
    sync_android_autofill_records(&records);

    *state.master_password.write() = Some(password);
    *state.vault_key.write() = Some((key, salt));
    *state.records.write() = records.clone();
    Ok(records.into_iter().filter(|r| r.deleted_at.is_none()).collect())
}

#[tauri::command]
fn unlock_vault(
    password: String,
    state: State<'_, AppState>,
) -> Result<Vec<AccountRecord>, String> {
    if !vault::vault_exists() {
        return Err("保险库数据库不存在，请先创建保险库".to_string());
    }
    let (mut records, key, salt) = vault::unlock_vault_db(&password)?;
    consume_android_pending_saves(&mut records, &key);
    sync_android_autofill_records(&records);

    *state.master_password.write() = Some(password);
    *state.vault_key.write() = Some((key, salt));
    *state.records.write() = records.clone();
    Ok(records.into_iter().filter(|r| r.deleted_at.is_none()).collect())
}

#[tauri::command]
fn create_vault(password: String, state: State<'_, AppState>) -> Result<(), String> {
    if password.trim().is_empty() {
        return Err("主密码不能为空".to_string());
    }
    let (key, salt) = vault::create_vault_db(&password)?;
    let records: Vec<AccountRecord> = Vec::new();
    *state.master_password.write() = Some(password);
    *state.vault_key.write() = Some((key, salt));
    *state.records.write() = records;
    Ok(())
}

#[tauri::command]
fn lock_vault(state: State<'_, AppState>) -> Result<(), String> {
    *state.master_password.write() = None;
    *state.vault_key.write() = None;
    state.records.write().clear();
    Ok(())
}

#[tauri::command]
fn get_records(state: State<'_, AppState>) -> Result<Vec<AccountRecord>, String> {
    if state.master_password.read().is_none() {
        return Err("保险库已锁定".to_string());
    }
    let all = state.records.read();
    sync_android_autofill_records(&all);
    Ok(all.iter().filter(|r| r.deleted_at.is_none()).cloned().collect())
}

#[tauri::command]
fn save_record(
    mut record: AccountRecord,
    state: State<'_, AppState>,
) -> Result<AccountRecord, String> {
    let password_lock = state.master_password.read();
    let password = password_lock.as_ref().ok_or("保险库已锁定，无法保存")?;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;

    if record.id.trim().is_empty() {
        record.id = uuid::Uuid::new_v4().to_string();
    }
    record.title = record.title.trim().to_string();
    record.login_url = record.login_url.trim().to_string();
    record.username = record.username.trim().to_string();
    record.email = record.email.trim().to_string();
    record.group = record.group.trim().to_string();
    record.plan = record.plan.trim().to_string();
    if record.status.trim().is_empty() {
        record.status = "正常".to_string();
    }
    record.updated_at = now;
    record.deleted_at = None;

    let mut records = state.records.write();
    if let Some(pos) = records.iter().position(|r| r.id == record.id) {
        let existing = &records[pos];
        if record.created_at == 0 {
            record.created_at = if existing.created_at != 0 {
                existing.created_at
            } else if existing.updated_at != 0 {
                existing.updated_at
            } else {
                now
            };
        }
        // 保留既有密码历史，若密码发生变更则自动追加旧密码（最多保留 10 条）
        let mut history = existing.password_history.clone();
        if !existing.password.is_empty() && existing.password != record.password {
            let duplicate_latest = history
                .first()
                .is_some_and(|h| h.password == existing.password);
            if !duplicate_latest {
                history.insert(
                    0,
                    models::PasswordHistoryEntry {
                        password: existing.password.clone(),
                        changed_at: now,
                    },
                );
                history.truncate(10);
            }
        }
        record.password_history = history;
        records[pos] = record.clone();
    } else {
        if record.created_at == 0 {
            record.created_at = now;
        }
        records.push(record.clone());
    }

    if let Some((key, _)) = state.vault_key.read().as_ref() {
        vault::save_record_to_db(&record, key)?;
    } else {
        vault::save_vault_atomic(&records, password, 30)?;
    }
    Ok(record)
}

#[tauri::command]
fn delete_record(id: String, state: State<'_, AppState>) -> Result<(), String> {
    let password_lock = state.master_password.read();
    let password = password_lock.as_ref().ok_or("保险库已锁定，无法删除")?;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;

    let mut records = state.records.write();
    if let Some(pos) = records.iter().position(|r| r.id == id) {
        records[pos].deleted_at = Some(now);
        records[pos].updated_at = now;

        if let Some((key, _)) = state.vault_key.read().as_ref() {
            vault::save_record_to_db(&records[pos], key)?;
        } else {
            vault::save_vault_atomic(&records, password, 30)?;
        }
    }
    Ok(())
}

#[tauri::command]
fn get_trash_records(state: State<'_, AppState>) -> Result<Vec<AccountRecord>, String> {
    if state.master_password.read().is_none() {
        return Err("保险库已锁定".to_string());
    }
    let records = state.records.read();
    let mut trashed: Vec<AccountRecord> = records
        .iter()
        .filter(|r| r.deleted_at.is_some())
        .cloned()
        .collect();
    trashed.sort_by_key(|a| std::cmp::Reverse(a.deleted_at.unwrap_or(0)));
    Ok(trashed)
}

#[tauri::command]
fn restore_record(id: String, state: State<'_, AppState>) -> Result<AccountRecord, String> {
    let password_lock = state.master_password.read();
    let password = password_lock.as_ref().ok_or("保险库已锁定，无法恢复")?;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;

    let mut records = state.records.write();
    let pos = records
        .iter()
        .position(|r| r.id == id)
        .ok_or_else(|| "回收站中未找到该记录".to_string())?;

    records[pos].deleted_at = None;
    records[pos].updated_at = now;
    let restored = records[pos].clone();

    if let Some((key, _)) = state.vault_key.read().as_ref() {
        vault::save_record_to_db(&restored, key)?;
    } else {
        vault::save_vault_atomic(&records, password, 30)?;
    }
    sync_android_autofill_records(&records);
    Ok(restored)
}

#[tauri::command]
fn purge_record(id: String, state: State<'_, AppState>) -> Result<(), String> {
    let password_lock = state.master_password.read();
    let password = password_lock.as_ref().ok_or("保险库已锁定，无法彻底删除")?;

    let mut records = state.records.write();
    records.retain(|r| r.id != id);

    if state.vault_key.read().is_some() {
        vault::purge_record_from_db(&id)?;
    } else {
        vault::save_vault_atomic(&records, password, 30)?;
    }
    Ok(())
}

#[tauri::command]
fn empty_trash(state: State<'_, AppState>) -> Result<usize, String> {
    let password_lock = state.master_password.read();
    let password = password_lock.as_ref().ok_or("保险库已锁定，无法清空回收站")?;

    let mut records = state.records.write();
    let before = records.len();
    records.retain(|r| r.deleted_at.is_none());
    let removed = before.saturating_sub(records.len());

    if state.vault_key.read().is_some() {
        let _ = vault::purge_trash_from_db()?;
    } else {
        vault::save_vault_atomic(&records, password, 30)?;
    }
    Ok(removed)
}

#[tauri::command]
fn batch_update_records(
    ids: Vec<String>,
    group: Option<String>,
    status: Option<String>,
    plan: Option<String>,
    is_pinned: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Vec<AccountRecord>, String> {
    let password_lock = state.master_password.read();
    let password = password_lock.as_ref().ok_or("保险库已锁定，无法批量修改")?;

    if ids.is_empty() {
        let all = state.records.read();
    sync_android_autofill_records(&all);
        return Ok(all.iter().filter(|r| r.deleted_at.is_none()).cloned().collect());
    }

    let id_set: std::collections::HashSet<String> = ids.into_iter().collect();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;

    let mut records = state.records.write();
    let mut updated_rows = Vec::new();

    for r in records.iter_mut() {
        if r.deleted_at.is_none() && id_set.contains(&r.id) {
            if let Some(ref g) = group {
                r.group = g.trim().to_string();
            }
            if let Some(ref st) = status {
                r.status = st.trim().to_string();
            }
            if let Some(ref pl) = plan {
                r.plan = pl.trim().to_string();
            }
            if let Some(pin) = is_pinned {
                r.is_pinned = pin;
            }
            r.updated_at = now;
            updated_rows.push(r.clone());
        }
    }

    if !updated_rows.is_empty() {
        if let Some((key, _)) = state.vault_key.read().as_ref() {
            vault::save_records_batch_to_db(&updated_rows, key)?;
        } else {
            vault::save_vault_atomic(&records, password, 30)?;
        }
    }

    Ok(records
        .iter()
        .filter(|r| r.deleted_at.is_none())
        .cloned()
        .collect())
}

#[tauri::command]
fn batch_delete_records(
    ids: Vec<String>,
    state: State<'_, AppState>,
) -> Result<Vec<AccountRecord>, String> {
    let password_lock = state.master_password.read();
    let password = password_lock.as_ref().ok_or("保险库已锁定，无法批量删除")?;

    let id_set: std::collections::HashSet<String> = ids.into_iter().collect();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;

    let mut records = state.records.write();
    let mut deleted_rows = Vec::new();

    for r in records.iter_mut() {
        if r.deleted_at.is_none() && id_set.contains(&r.id) {
            r.deleted_at = Some(now);
            r.updated_at = now;
            deleted_rows.push(r.clone());
        }
    }

    if !deleted_rows.is_empty() {
        if let Some((key, _)) = state.vault_key.read().as_ref() {
            vault::save_records_batch_to_db(&deleted_rows, key)?;
        } else {
            vault::save_vault_atomic(&records, password, 30)?;
        }
    }

    Ok(records
        .iter()
        .filter(|r| r.deleted_at.is_none())
        .cloned()
        .collect())
}

#[tauri::command]
fn change_master_password(
    old_password: String,
    new_password: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let current_pwd = {
        let guard = state.master_password.read();
        guard
            .as_ref()
            .ok_or("保险库已锁定，请先解锁")?
            .clone()
    };

    if old_password != current_pwd {
        return Err("原主密码输入不正确".to_string());
    }
    if new_password.trim().is_empty() {
        return Err("新主密码不能为空".to_string());
    }
    if new_password.len() < 4 {
        return Err("新主密码长度建议至少 4 位".to_string());
    }

    let mut salt = [0u8; 16];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut salt);
    let key = vault::derive_key(&new_password, &salt)?;

    let records = state.records.read().clone();
    vault::save_vault_atomic_with_key(&records, &key, &salt, 30)?;

    *state.master_password.write() = Some(new_password.clone());
    *state.vault_key.write() = Some((key, salt));

    if hello::is_hello_enrolled() {
        let _ = hello::save_hello_credentials(&new_password);
    }

    Ok(())
}

#[tauri::command]
fn get_totp(secret: String) -> Result<TotpResult, String> {
    totp::calculate_totp(&secret)
}

#[tauri::command]
fn get_totp_qr(
    secret: String,
    account: String,
    issuer: Option<String>,
) -> Result<TotpQrResult, String> {
    totp::generate_totp_qr(&secret, &account, issuer.as_deref())
}

#[tauri::command]
fn parse_totp_input(raw: String) -> Result<String, String> {
    totp::normalize_totp_secret(&raw)
}

#[tauri::command]
fn generate_pwd(length: usize, symbols: bool) -> Result<String, String> {
    utils::generate_password(length, symbols)
}

#[tauri::command]
fn generate_custom_pwd(options: utils::PasswordGenOptions) -> Result<String, String> {
    utils::generate_custom_password(options)
}

#[tauri::command]
async fn test_webdav_connection(config: webdav::WebDavConfig) -> Result<String, String> {
    webdav::test_connection(&config).await
}

#[tauri::command]
fn save_webdav_config(config: webdav::WebDavConfig) -> Result<(), String> {
    webdav::save_config(&config)
}

#[tauri::command]
fn load_webdav_config() -> Result<Option<webdav::WebDavConfig>, String> {
    webdav::load_config()
}

#[tauri::command]
async fn upload_webdav_vault(
    config: webdav::WebDavConfig,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let password = {
        let guard = state.master_password.read();
        guard
            .as_ref()
            .cloned()
            .ok_or("保险库已锁定，无法上传")?
    };
    let current_records = state.records.read().clone();
    let vault_key_copy = *state.vault_key.read();
    let _ = webdav::upload_vault(&config, &current_records, &password, vault_key_copy.as_ref())
        .await?;
    Ok(())
}

#[tauri::command]
async fn sync_webdav_smart(
    state: State<'_, AppState>,
) -> Result<webdav::SmartSyncResult, String> {
    let password = {
        let password_lock = state.master_password.read();
        password_lock
            .as_ref()
            .cloned()
            .ok_or("请先解锁保险库，以便同步数据")?
    };

    let mut config = match webdav::load_config()? {
        Some(c) => c,
        None => {
            return Ok(webdav::SmartSyncResult {
                synced: false,
                message: "未配置 WebDAV 云端同步".to_string(),
                records_updated: false,
                records_count: 0,
                last_sync_time: 0,
            });
        }
    };

    let current_records = state.records.read().clone();
    let vault_key_copy = *state.vault_key.read();

    let (res, new_records_opt) = webdav::smart_sync_vault(
        &mut config,
        &current_records,
        &password,
        vault_key_copy.as_ref(),
    )
    .await?;

    if let Some(new_records) = new_records_opt {
        *state.records.write() = new_records;
    }

    Ok(res)
}

#[tauri::command]
async fn download_webdav_vault(
    config: webdav::WebDavConfig,
    state: State<'_, AppState>,
) -> Result<Vec<AccountRecord>, String> {
    let password = {
        let password_lock = state.master_password.read();
        password_lock
            .as_ref()
            .cloned()
            .ok_or("请先解锁保险库，以便验证并解密云端数据")?
    };
    let records = webdav::download_vault(&config, &password).await?;
    *state.records.write() = records.clone();
    Ok(records)
}

#[tauri::command]
fn list_vault_backups() -> Result<Vec<backups::BackupFileInfo>, String> {
    backups::list_backups()
}

#[tauri::command]
fn create_manual_vault_backup(
    state: State<'_, AppState>,
) -> Result<backups::BackupFileInfo, String> {
    if state.master_password.read().is_none() {
        return Err("请先解锁保险库".to_string());
    }
    backups::create_snapshot_now()
}

#[tauri::command]
fn restore_vault_backup(
    filename: String,
    state: State<'_, AppState>,
) -> Result<Vec<AccountRecord>, String> {
    let password_lock = state.master_password.read();
    let password = password_lock
        .as_ref()
        .ok_or("请先解锁保险库，以便解密历史快照")?;
    let records = backups::restore_backup(&filename, password)?;
    *state.records.write() = records.clone();
    Ok(records)
}

#[tauri::command]
fn export_records_csv_string(state: State<'_, AppState>) -> Result<String, String> {
    if state.master_password.read().is_none() {
        return Err("保险库已锁定，无法导出".to_string());
    }
    let records = state.records.read();
    Ok(backups::export_records_csv(&records))
}

#[tauri::command]
fn export_encrypted_vault_string(state: State<'_, AppState>) -> Result<String, String> {
    let password_lock = state.master_password.read();
    let password = password_lock
        .as_ref()
        .ok_or("保险库已锁定，无法导出密文文件")?;

    let records = state.records.read();
    if let Some((key, salt)) = state.vault_key.read().as_ref() {
        vault::encrypt_records_with_key(&records, key, salt)
    } else {
        vault::encrypt_records(&records, password)
    }
}

#[tauri::command]
fn import_encrypted_vault_blob(
    blob: String,
    password_override: Option<String>,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let password_lock = state.master_password.read();
    let current_password = password_lock
        .as_ref()
        .ok_or("保险库已锁定，请先解锁后再导入")?;
    let pwd = password_override.as_deref().unwrap_or(current_password);

    let (imported, _, _) = vault::decrypt_records_compat(&blob, pwd)?;
    let count = imported.len();
    if count == 0 {
        return Ok(0);
    }

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;

    let mut records = state.records.write();
    for mut r in imported {
        r.updated_at = now;
        r.deleted_at = None;
        if r.id.trim().is_empty() {
            r.id = uuid::Uuid::new_v4().to_string();
        }
        let match_pos = records.iter().position(|existing| {
            (!r.id.is_empty() && existing.id == r.id)
                || (existing.title.eq_ignore_ascii_case(&r.title)
                    && !r.primary_identifier().is_empty()
                    && existing
                        .primary_identifier()
                        .eq_ignore_ascii_case(r.primary_identifier()))
        });

        if let Some(pos) = match_pos {
            if r.created_at == 0 {
                r.created_at = if records[pos].created_at != 0 {
                    records[pos].created_at
                } else {
                    now
                };
            }
            records[pos] = r;
        } else {
            if r.created_at == 0 {
                r.created_at = now;
            }
            records.push(r);
        }
    }

    if let Some((key, salt)) = state.vault_key.read().as_ref() {
        vault::save_vault_atomic_with_key(&records, key, salt, 30)?;
    } else {
        vault::save_vault_atomic(&records, current_password, 30)?;
    }

    Ok(count)
}

#[tauri::command]
fn batch_import_records(
    new_records: Vec<AccountRecord>,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let password_lock = state.master_password.read();
    let password = password_lock.as_ref().ok_or("保险库已锁定，无法导入")?;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;

    let mut records = state.records.write();
    let mut imported_count = 0;

    for mut r in new_records {
        r.title = r.title.trim().to_string();
        r.username = r.username.trim().to_string();
        r.email = r.email.trim().to_string();
        if r.username.is_empty() && !r.email.is_empty() {
            r.username = r.email.clone();
        }
        if r.primary_identifier().is_empty() && r.title.is_empty() {
            continue;
        }
        if r.id.trim().is_empty() {
            r.id = uuid::Uuid::new_v4().to_string();
        }
        r.updated_at = now;
        r.deleted_at = None;

        let match_pos = records.iter().position(|existing| {
            existing.title.eq_ignore_ascii_case(&r.title)
                && !r.primary_identifier().is_empty()
                && existing
                    .primary_identifier()
                    .eq_ignore_ascii_case(r.primary_identifier())
        });

        if let Some(pos) = match_pos {
            let existing = &mut records[pos];
            existing.updated_at = now;
            existing.deleted_at = None;
            if existing.created_at == 0 {
                existing.created_at = now;
            }
            if !r.password.trim().is_empty() {
                existing.password = r.password;
            }
            if !r.email.trim().is_empty() {
                existing.email = r.email;
            }
            if !r.login_url.trim().is_empty() {
                existing.login_url = r.login_url;
            }
            if !r.group.trim().is_empty() {
                existing.group = r.group;
            }
            if !r.recovery_email.trim().is_empty() {
                existing.recovery_email = r.recovery_email;
            }
            if !r.phone.trim().is_empty() {
                existing.phone = r.phone;
            }
            if !r.totp.trim().is_empty() {
                existing.totp = r.totp;
            }
            if !r.backup_codes.trim().is_empty() {
                existing.backup_codes = r.backup_codes;
            }
            if !r.notes.trim().is_empty() {
                existing.notes = r.notes;
            }
            if !r.status.trim().is_empty() {
                existing.status = r.status;
            }
            if !r.plan.trim().is_empty() {
                existing.plan = r.plan;
            }
            if !r.expire_at.trim().is_empty() {
                existing.expire_at = r.expire_at;
            }
            if !r.proxy.trim().is_empty() {
                existing.proxy = r.proxy;
            }
            if r.is_pinned {
                existing.is_pinned = true;
            }
        } else {
            if r.status.trim().is_empty() {
                r.status = "正常".to_string();
            }
            if r.created_at == 0 {
                r.created_at = now;
            }
            records.push(r);
        }
        imported_count += 1;
    }

    if let Some((key, salt)) = state.vault_key.read().as_ref() {
        vault::save_vault_atomic_with_key(&records, key, salt, 30)?;
    } else {
        vault::save_vault_atomic(&records, password, 30)?;
    }
    Ok(imported_count)
}

#[derive(serde::Serialize)]
pub struct BrowserBridgeStatusDto {
    pub enabled: bool,
    pub port: u16,
    pub token: String,
    pub running: bool,
}

#[tauri::command]
fn get_browser_bridge_status() -> BrowserBridgeStatusDto {
    #[cfg(not(target_os = "android"))]
    {
        let st = browser_bridge::get_status();
        BrowserBridgeStatusDto {
            enabled: st.enabled,
            port: st.port,
            token: st.token,
            running: st.running,
        }
    }
    #[cfg(target_os = "android")]
    {
        BrowserBridgeStatusDto {
            enabled: false,
            port: 47291,
            token: String::new(),
            running: false,
        }
    }
}

#[tauri::command]
fn set_browser_bridge_enabled(enabled: bool) -> Result<BrowserBridgeStatusDto, String> {
    #[cfg(not(target_os = "android"))]
    {
        let st = browser_bridge::set_enabled(enabled)?;
        Ok(BrowserBridgeStatusDto {
            enabled: st.enabled,
            port: st.port,
            token: st.token,
            running: st.running,
        })
    }
    #[cfg(target_os = "android")]
    {
        let _ = enabled;
        Err("Android 端不支持桌面浏览器扩展桥接".to_string())
    }
}

#[tauri::command]
fn regenerate_browser_bridge_token() -> Result<BrowserBridgeStatusDto, String> {
    #[cfg(not(target_os = "android"))]
    {
        let st = browser_bridge::regenerate_token()?;
        Ok(BrowserBridgeStatusDto {
            enabled: st.enabled,
            port: st.port,
            token: st.token,
            running: st.running,
        })
    }
    #[cfg(target_os = "android")]
    {
        Err("Android 端不支持桌面浏览器扩展桥接".to_string())
    }
}


#[tauri::command]
fn increment_hotp_counter(
    id: String,
    state: State<'_, AppState>,
) -> Result<AccountRecord, String> {
    let key_opt = *state.vault_key.read();
    let Some((key, _)) = key_opt else {
        return Err("保险库已锁定".to_string());
    };
    let now = chrono::Utc::now().timestamp();
    let mut records = state.records.write();
    let rec = records
        .iter_mut()
        .find(|r| r.id == id && r.deleted_at.is_none())
        .ok_or_else(|| "未找到对应账号".to_string())?;
    rec.totp = totp::increment_hotp_counter(&rec.totp)?;
    rec.updated_at = now;
    let updated = rec.clone();
    vault::save_record_to_db(&updated, &key)?;
    sync_android_autofill_records(&records);
    Ok(updated)
}


#[tauri::command]
fn set_close_to_tray(enabled: bool) {
    CLOSE_TO_TRAY.store(enabled, Ordering::Relaxed);
}

#[tauri::command]
async fn trigger_remote_lock_all(
    reason: Option<String>,
    state: State<'_, AppState>,
) -> Result<remote_control::RemoteControlState, String> {
    let (key, salt) = state
        .vault_key
        .read()
        .ok_or("请先解锁保险库后再发起远程锁定")?;
    remote_control::trigger_remote_lock_all(&key, &salt, reason).await
}

#[tauri::command]
async fn check_remote_lock_status(
    state: State<'_, AppState>,
) -> Result<remote_control::RemoteLockCheckResult, String> {
    let Some((key, salt)) = *state.vault_key.read() else {
        return Ok(remote_control::RemoteLockCheckResult {
            should_lock: false,
            remote_epoch: 0,
            local_epoch: 0,
            locked_by: String::new(),
            locked_at: 0,
            reason: String::new(),
        });
    };
    let res = remote_control::check_remote_lock(&key, &salt).await?;
    if res.should_lock {
        *state.master_password.write() = None;
        *state.vault_key.write() = None;
        state.records.write().clear();
    }
    Ok(res)
}

#[tauri::command]
fn get_lan_sync_status() -> lan_sync::LanSyncStatus {
    lan_sync::get_lan_status()
}

#[tauri::command]
fn set_lan_sync_enabled(
    enabled: bool,
    app: tauri::AppHandle,
) -> Result<lan_sync::LanSyncStatus, String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        lan_sync::set_lan_enabled(app, enabled)
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = (app, enabled);
        Err("移动端不作为局域网协同服务端运行，请使用下方「配对桌面端」功能".to_string())
    }
}

#[tauri::command]
fn regenerate_lan_sync_secret() -> Result<lan_sync::LanSyncStatus, String> {
    lan_sync::regenerate_lan_secret()
}

#[tauri::command]
fn get_lan_peer() -> Option<lan_sync::LanPeerConfig> {
    lan_sync::load_lan_peer()
}

#[tauri::command]
fn pair_lan_peer(uri: String) -> Result<lan_sync::LanPeerConfig, String> {
    let peer = lan_sync::parse_pairing_uri(&uri)?;
    lan_sync::save_lan_peer(Some(&peer))?;
    Ok(peer)
}

#[tauri::command]
fn clear_lan_peer() -> Result<(), String> {
    lan_sync::save_lan_peer(None)
}

#[tauri::command]
async fn send_lan_action(
    action: String,
    title: Option<String>,
    account: Option<String>,
    password: Option<String>,
    totp_code: Option<String>,
    state: State<'_, AppState>,
) -> Result<lan_sync::LanCommandResult, String> {
    let peer = lan_sync::load_lan_peer().ok_or("尚未配对任何局域网桌面端设备")?;
    let master_password = if action == "remote_unlock" {
        state
            .master_password
            .read()
            .clone()
            .ok_or("请先在本机解锁保险库后再远程解锁电脑端")?
    } else {
        String::new()
    };

    let payload = lan_sync::LanCommandPayload {
        action,
        timestamp: 0,
        nonce: String::new(),
        title: title.unwrap_or_default(),
        account: account.unwrap_or_default(),
        password: password.unwrap_or_default(),
        totp_code: totp_code.unwrap_or_default(),
        master_password,
        sender: String::new(),
    };
    lan_sync::send_lan_command(&peer, payload).await
}

#[tauri::command]
fn get_autostart_enabled() -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "AccountVault",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("查询开机自启状态失败: {e}"))?;
        Ok(output.status.success())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(false)
    }
}

#[tauri::command]
fn set_autostart_enabled(enabled: bool) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let reg_key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("无法获取当前程序路径: {e}"))?;
            let value = format!("\"{}\" --minimized", exe.display());
            let status = std::process::Command::new("reg")
                .args([
                    "add",
                    reg_key,
                    "/v",
                    "AccountVault",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &value,
                    "/f",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| format!("写入开机自启注册表失败: {e}"))?;
            if !status.success() {
                return Err("写入开机自启注册表失败".to_string());
            }
            Ok(true)
        } else {
            let _ = std::process::Command::new("reg")
                .args(["delete", reg_key, "/v", "AccountVault", "/f"])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
            Ok(false)
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = enabled;
        Err("当前平台暂不支持开机自启设置".to_string())
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let state = AppState {
        master_password: RwLock::new(None),
        vault_key: RwLock::new(None),
        records: RwLock::new(Vec::new()),
    };

    let builder = tauri::Builder::default();

    #[cfg(any(target_os = "android", target_os = "ios"))]
    let builder = builder.plugin(tauri_plugin_biometric::init());

    builder
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .setup(|app| {
            let data_dir = {
                #[cfg(target_os = "windows")]
                {
                    dirs::data_local_dir()
                        .map(|p| p.join("AccountVault"))
                        .or_else(|| app.path().app_data_dir().ok())
                        .unwrap_or_else(|| std::path::PathBuf::from("."))
                }
                #[cfg(not(target_os = "windows"))]
                {
                    app.path()
                        .app_data_dir()
                        .unwrap_or_else(|_| std::path::PathBuf::from("."))
                }
            };

            let _ = std::fs::create_dir_all(&data_dir);
            vault::init_vault_data_dir(data_dir);

            #[cfg(not(target_os = "android"))]
            browser_bridge::start_bridge_server(app.handle().clone());

            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            if lan_sync::load_lan_config().enabled {
                lan_sync::ensure_lan_server_started(app.handle().clone());
            }

            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                use tauri::menu::{Menu, MenuItem};
                use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

                let show_item = MenuItem::with_id(app, "show", "打开账号管家", true, None::<&str>)?;
                let lock_item = MenuItem::with_id(app, "lock", "立即锁定保险库", true, None::<&str>)?;
                let quit_item = MenuItem::with_id(app, "quit", "退出账号管家", true, None::<&str>)?;
                let menu = Menu::with_items(app, &[&show_item, &lock_item, &quit_item])?;

                let mut tray_builder = TrayIconBuilder::with_id("main-tray")
                    .menu(&menu)
                    .tooltip("账号管家 (Account Vault)")
                    .show_menu_on_left_click(false)
                    .on_menu_event(|app, event| match event.id.as_ref() {
                        "show" => {
                            if let Some(win) = app.get_webview_window("main") {
                                let _ = win.unminimize();
                                let _ = win.show();
                                let _ = win.set_focus();
                            }
                        }
                        "lock" => {
                            let st = app.state::<AppState>();
                            *st.master_password.write() = None;
                            *st.vault_key.write() = None;
                            st.records.write().clear();
                            let _ = app.emit("vault-locked-from-tray", ());
                        }
                        "quit" => {
                            app.exit(0);
                        }
                        _ => {}
                    })
                    .on_tray_icon_event(|tray, event| {
                        if let TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } = event
                            && let Some(win) = tray.app_handle().get_webview_window("main")
                        {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    });

                if let Some(icon) = app.default_window_icon().cloned() {
                    tray_builder = tray_builder.icon(icon);
                }
                let _ = tray_builder.build(app)?;

                if std::env::args().any(|a| a == "--minimized")
                    && let Some(win) = app.get_webview_window("main")
                {
                    let _ = win.hide();
                }

                // Windows 全局快捷键：Ctrl+Shift+Space 随时唤起快速检索面板
                #[cfg(target_os = "windows")]
                {
                    let hotkey_app = app.handle().clone();
                    std::thread::spawn(move || {
                        use windows::Win32::UI::Input::KeyboardAndMouse::{
                            RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_CONTROL,
                            MOD_NOREPEAT, MOD_SHIFT, VK_SPACE,
                        };
                        use windows::Win32::UI::WindowsAndMessaging::{
                            GetMessageW, MSG, WM_HOTKEY,
                        };

                        const HOTKEY_ID: i32 = 0x4156;
                        let mods: HOT_KEY_MODIFIERS = MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT;
                        // SAFETY: Win32 RegisterHotKey / GetMessageW on dedicated thread with no HWND
                        unsafe {
                            if RegisterHotKey(None, HOTKEY_ID, mods, VK_SPACE.0 as u32).is_ok() {
                                let mut msg = MSG::default();
                                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                                    if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == HOTKEY_ID
                                    {
                                        if let Some(win) =
                                            hotkey_app.get_webview_window("main")
                                        {
                                            let _ = win.unminimize();
                                            let _ = win.show();
                                            let _ = win.set_focus();
                                        }
                                        let _ = hotkey_app.emit("open-quick-access", ());
                                    }
                                }
                                let _ = UnregisterHotKey(None, HOTKEY_ID);
                            }
                        }
                    });
                }
            }

            #[cfg(debug_assertions)]
            if let Some(window) = app.get_webview_window("main") {
                window.open_devtools();
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            if window.label() == "main"
                && let tauri::WindowEvent::CloseRequested { api, .. } = event
                && CLOSE_TO_TRAY.load(Ordering::Relaxed)
            {
                api.prevent_close();
                let _ = window.hide();
            }
            let _ = (window, event);
        })
        .invoke_handler(tauri::generate_handler![
            check_vault_exists,
            unlock_vault,
            create_vault,
            lock_vault,
            get_records,
            save_record,
            delete_record,
            get_trash_records,
            restore_record,
            purge_record,
            empty_trash,
            batch_update_records,
            batch_delete_records,
            change_master_password,
            get_totp,
            get_totp_qr,
            parse_totp_input,
            generate_pwd,
            in_app_browser::open_in_app_browser,
            in_app_browser::clear_account_browser_session,
            test_webdav_connection,
            save_webdav_config,
            load_webdav_config,
            upload_webdav_vault,
            download_webdav_vault,
            list_vault_backups,
            create_manual_vault_backup,
            restore_vault_backup,
            export_records_csv_string,
            export_encrypted_vault_string,
            import_encrypted_vault_blob,
            batch_import_records,
            check_windows_hello_status,
            enable_windows_hello,
            disable_windows_hello,
            unlock_vault_with_hello,
            generate_custom_pwd,
            updater::check_github_update,
            updater::open_external_url,
            updater::start_auto_update,
            sync_webdav_smart,
            takeover::start_browser_takeover,
            takeover::stop_browser_takeover,
            takeover::poll_browser_takeover,
            get_browser_bridge_status,
            set_browser_bridge_enabled,
            regenerate_browser_bridge_token,
            android_autofill::get_android_autofill_status,
            android_autofill::open_android_autofill_settings,
            favicon::get_cached_favicons,
            favicon::fetch_and_cache_favicon,
            increment_hotp_counter,
            set_close_to_tray,
            get_autostart_enabled,
            set_autostart_enabled,
            trigger_remote_lock_all,
            check_remote_lock_status,
            get_lan_sync_status,
            set_lan_sync_enabled,
            regenerate_lan_sync_secret,
            get_lan_peer,
            pair_lan_peer,
            clear_lan_peer,
            send_lan_action
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}