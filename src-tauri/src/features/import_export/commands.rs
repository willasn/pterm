//! 导入导出对外命令：连接导出 / 导入与完整备份。
//!
//! 读写文件会阻塞磁盘，因此导出 / 导入放进 `spawn_blocking`；
//! 默认路径只读环境信息，保持同步。

use tauri::State;

use crate::config::feature_flags::module_id;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

use super::{
    build_backup, decode_secrets, export_file, format_name, home_dir_text, import_into,
    normalize_path, parse_backup, parse_pterm, parse_ssh_config, resolve_format,
    safety_backup_path, ssh_config_path, write_backup, write_export, BackupImportReport,
    BackupReport, ExportReport, ImportExportDefaults, ImportFormat, ImportReport, BACKUP_TAG,
};

/// 导出连接配置到 JSON 文件。`ids` 为空或未提供时导出全部连接。
/// **导出内容永不包含凭据**，只含主机、端口、用户名、认证方式等非敏感字段。
#[tauri::command]
pub async fn connection_export(
    state: State<'_, AppState>,
    path: String,
    ids: Option<Vec<String>>,
) -> AppResult<ExportReport> {
    state.require_module(module_id::IMPORT_EXPORT)?;
    let store = state.store.clone();
    spawn(
        move || {
            let target = normalize_path(&path)?;
            let all = store.list_connections()?;
            let selected: Vec<_> = match ids.filter(|v| !v.is_empty()) {
                Some(ids) => all.into_iter().filter(|c| ids.contains(&c.id)).collect(),
                None => all,
            };
            let file = export_file(&selected);
            let bytes = write_export(&target, &file)?;
            Ok(ExportReport {
                path: target.display().to_string(),
                count: file.connections.len(),
                bytes,
            })
        },
        "导出连接配置",
    )
    .await
}

/// 从文件导入连接。支持 pterm 导出文件与 `~/.ssh/config`，`format` 默认自动识别。
/// 导入一律新建连接，不覆盖已有配置，也不导入任何凭据。
#[tauri::command]
pub async fn connection_import(
    state: State<'_, AppState>,
    path: String,
    format: Option<ImportFormat>,
) -> AppResult<ImportReport> {
    state.require_module(module_id::IMPORT_EXPORT)?;
    let store = state.store.clone();
    spawn(
        move || {
            let target = normalize_path(&path)?;
            let text = std::fs::read_to_string(&target)?;
            if is_backup_file(&text) {
                return Err(AppError::Config(
                    "这是 pterm 完整备份文件，请使用「完整备份 → 导入完整备份」。".into(),
                ));
            }
            let resolved = resolve_format(format.unwrap_or(ImportFormat::Auto), &text);
            let (candidates, warnings) = match resolved {
                ImportFormat::Pterm => parse_pterm(&text)?,
                _ => parse_ssh_config(&text),
            };
            if candidates.is_empty() {
                return Ok(ImportReport {
                    format: format_name(resolved),
                    imported: 0,
                    skipped: 0,
                    warnings,
                    connections: Vec::new(),
                });
            }
            let (imported, skipped, connections) = import_into(&store, candidates)?;
            Ok(ImportReport {
                format: format_name(resolved),
                imported,
                skipped,
                warnings,
                connections,
            })
        },
        "导入连接配置",
    )
    .await
}

/// 默认路径。**不做模块门控**，否则关闭后设置界面无法显示入口与原因。
#[tauri::command]
pub fn import_export_defaults() -> ImportExportDefaults {
    ImportExportDefaults {
        home_dir: home_dir_text(),
        ssh_config_path: ssh_config_path().display().to_string(),
    }
}

// ---------------------------------------------------------------------------
// 完整备份
// ---------------------------------------------------------------------------

/// 导出完整备份：连接、加密凭据、命令片段与全部应用设置。
///
/// 凭据以本机保险库（`secrets.json`）密文原样嵌入，文件本身不含明文；
/// 导入到其他设备后需输入备份时设置的主密码解锁。
#[tauri::command]
pub async fn backup_export(state: State<'_, AppState>, path: String) -> AppResult<BackupReport> {
    state.require_module(module_id::IMPORT_EXPORT)?;
    let store = state.store.clone();
    let config = state.config.clone();
    spawn(
        move || {
            let target = normalize_path(&path)?;
            let secrets = crate::config::vault::export_bytes()?;
            let file = build_backup(
                store.list_connections()?,
                store.list_snippets()?,
                config.snapshot(),
                secrets.as_deref(),
                env!("CARGO_PKG_VERSION"),
            );
            let bytes = write_backup(&target, &file)?;
            Ok(BackupReport {
                path: target.display().to_string(),
                connections: file.connections.len(),
                snippets: file.snippets.len(),
                has_secrets: file.secrets.is_some(),
                bytes,
            })
        },
        "导出完整备份",
    )
    .await
}

/// 从完整备份覆盖恢复本机数据。
///
/// 覆盖前会先把当前连接 / 片段 / 设置 / 保险库另行备份到同目录，
/// 因此误操作仍可回退。设置与数据整体替换；保险库若与备份不同则重新加锁，
/// 之后需要输入备份时的主密码。
#[tauri::command]
pub async fn backup_import(
    state: State<'_, AppState>,
    path: String,
) -> AppResult<BackupImportReport> {
    state.require_module(module_id::IMPORT_EXPORT)?;
    let store = state.store.clone();
    let config = state.config.clone();
    spawn(
        move || {
            let target = normalize_path(&path)?;
            let text = std::fs::read_to_string(&target)?;
            let (backup, mut warnings) = parse_backup(&text)?;

            // 覆盖前先把当前数据完整另存，防止误导入无法回退
            let safety = safety_backup_path(&target);
            let current = build_backup(
                store.list_connections()?,
                store.list_snippets()?,
                config.snapshot(),
                crate::config::vault::export_bytes()?.as_deref(),
                env!("CARGO_PKG_VERSION"),
            );
            write_backup(&safety, &current)?;

            store.replace_connections(&backup.connections)?;
            store.replace_snippets(&backup.snippets)?;

            let settings_restored = match backup.settings {
                Some(settings) => {
                    config.replace(settings)?;
                    true
                }
                None => {
                    warnings.push("备份不包含应用设置，已保留本机设置。".into());
                    false
                }
            };

            let secrets = match backup.secrets.as_deref() {
                Some(encoded) => {
                    let bytes = decode_secrets(encoded)?;
                    if !crate::config::vault::overwrite(&bytes)? {
                        "unchanged"
                    } else if crate::config::vault::status()?.unlocked {
                        "imported_unlocked"
                    } else {
                        "imported_locked"
                    }
                }
                None => {
                    warnings.push("备份不包含凭据，本机保险库保持不变。".into());
                    "absent"
                }
            };

            Ok(BackupImportReport {
                path: target.display().to_string(),
                safety_path: Some(safety.display().to_string()),
                connections: backup.connections.len(),
                snippets: backup.snippets.len(),
                settings_restored,
                secrets: secrets.to_string(),
                warnings,
            })
        },
        "导入完整备份",
    )
    .await
}

// ---------------------------------------------------------------------------
// 辅助
// ---------------------------------------------------------------------------

/// 文件是否为本模块导出的完整备份（按 JSON `format` 字段识别）。
fn is_backup_file(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|v| {
            v.get("format")
                .and_then(|f| f.as_str())
                .map(|s| s == BACKUP_TAG)
        })
        .unwrap_or(false)
}

/// 把阻塞任务搬到专用线程池，并把 panic / 取消统一转成配置错误。
async fn spawn<T: Send + 'static>(
    job: impl FnOnce() -> AppResult<T> + Send + 'static,
    label: &str,
) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(|e| AppError::Config(format!("{label}任务异常结束：{e}")))?
}