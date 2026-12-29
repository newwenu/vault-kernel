use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::port::sync::SyncTransport;
use crate::types::sync::{PendingRemovals, SyncConfig};
use crate::vault_file::{CipherProvider, VaultFileManager};

mod export;
mod history;
mod lifecycle;
mod preview;
mod pull_push;
mod remote_admin;

// `mask_entry_preview` 只由测试支撑面消费（`test_support::reexports`），生产构建不产生该符号。
#[cfg(any(test, feature = "test-support"))]
pub use preview::mask_entry_preview;

/// 拼装 `conflict:{entryId}:{side}:{field}:{pathDigest}`。
///
/// `resolved` 表示调用点是否已完成字段解析：揭示成功后的非标准字段名必然是真实的自定义字段，
/// 可安全收敛为 `customFields`；限流分支在任何解析之前触发，无法区分「自定义字段」与畸形入参，
/// 一律写 `unknown`，避免把未校验的前端串写进 `detail`。
pub fn conflict_audit_detail(path: &str, side: &str, field: &str, resolved: bool) -> String {
    let entry_id = preview::parse_entry_id(path)
        .filter(|id| uuid::Uuid::parse_str(id).is_ok())
        .unwrap_or_else(|| "unknown".to_string());
    let side = match side {
        "local" | "remote" => side,
        _ => "unknown",
    };
    let field = match field {
        "password" => "password",
        "notes" => "notes",
        "totp" | "totpSecret" => "totp",
        _ if resolved => "customFields",
        _ => "unknown",
    };
    format!(
        "conflict:{}:{}:{}:{}",
        entry_id,
        side,
        field,
        crate::audit::path_digest(path)
    )
}

pub struct SyncEngine {
    git_sync: Mutex<Box<dyn SyncTransport>>,
    vault_file: Arc<VaultFileManager>,
    config: Mutex<SyncConfig>,
    pending_removals: Mutex<Option<PendingRemovals>>,
}

impl SyncEngine {
    /// 过渡构造入口：仅供既有测试使用，`transport` 由调用方注入。应用层应改用 `new_with_repo`。
    pub fn new(
        vault_dir: PathBuf,
        config: SyncConfig,
        cipher: CipherProvider,
        transport: Box<dyn SyncTransport>,
    ) -> Self {
        Self::new_with_repo(
            Arc::new(VaultFileManager::new(vault_dir, cipher)),
            config,
            transport,
        )
    }

    /// 复用应用层 `VaultRepo` 持有的同一实例：git 目录直接取自仓库句柄，保证两者指向同一路径。
    pub fn new_with_repo(
        repo: Arc<VaultFileManager>,
        config: SyncConfig,
        transport: Box<dyn SyncTransport>,
    ) -> Self {
        Self {
            git_sync: Mutex::new(transport),
            vault_file: repo,
            config: Mutex::new(config),
            pending_removals: Mutex::new(None),
        }
    }

    pub fn vault_file_manager(&self) -> &VaultFileManager {
        &self.vault_file
    }
}
