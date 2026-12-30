//! SSH 私钥编排（S4 从宿主 `features/vault/cmds/ssh.rs` 搬回内核）。
//!
//! 八条编排逐字迁移：解密 → 校验 → 代理提交 / 列举 / 移除 → 审计。失败分支语义不变
//! （能忽略的忽略并 `warn!`，必须上报的用 `?`）。

pub(crate) mod validate;

pub use validate::validate_private_key;

use assistant_vault_crypto::error::VaultError;
use log::{info, warn};

use crate::audit::sanitized_fingerprint;
use crate::port::ssh_agent::{SshAgent, SshKeyEntry};
use crate::security_db::SecurityDbState;
use crate::types::VaultCategory;

/// 校验通过的私钥元信息。定义在规则模块内，经 `dto::ssh` 转成契约面 DTO。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshKeyMeta {
    pub key_type: String,
    pub bits: u32,
    pub fingerprint: String,
    pub comment: String,
    pub public_key: String,
}

/// 条目指纹：解密或校验失败一律 `None`（不泄露失败原因）。
pub fn fingerprint_of(db: &SecurityDbState, id: &str) -> Option<String> {
    let private_key = db.decrypt_ssh_private_key(id).ok()?;
    validate_private_key(private_key.expose())
        .ok()
        .map(|meta| meta.fingerprint)
}

/// 手动加入代理：失败必须上报（用户主动操作）。
pub fn add_key(
    db: &SecurityDbState,
    id: &str,
    lifetime: Option<u32>,
    agent: &dyn SshAgent,
) -> Result<String, VaultError> {
    let private_key = db.decrypt_ssh_private_key(id)?;
    let meta = validate_private_key(private_key.expose())?;
    agent.submit(private_key.expose(), &meta.fingerprint, lifetime)?;

    db.audit_or_pending(crate::audit::AuditEvent::SshKeyLoaded, Some(id));
    info!(
        "SSH key added to agent: {} (entry: {})",
        meta.fingerprint, id
    );
    Ok(meta.fingerprint)
}

/// 手动移除代理：失败必须上报；审计 detail 先过指纹形态校验。
pub fn remove_key(
    db: &SecurityDbState,
    fingerprint: &str,
    agent: &dyn SshAgent,
) -> Result<(), VaultError> {
    agent.remove(fingerprint)?;

    let detail = sanitized_fingerprint(fingerprint);
    db.audit_or_pending(crate::audit::AuditEvent::SshKeyRemoved, Some(&detail));
    info!("SSH key removed from agent: {}", fingerprint);
    Ok(())
}

/// 列举代理内密钥：直接转发端口结果。
pub fn list_keys(agent: &dyn SshAgent) -> Result<Vec<SshKeyEntry>, VaultError> {
    agent.list()
}

/// 解锁后批量加入：开关关闭时返回空集；逐条失败只跳过，不影响其余条目。
pub fn auto_add_all(
    db: &SecurityDbState,
    agent: &dyn SshAgent,
    enabled: bool,
) -> Result<Vec<String>, VaultError> {
    if !enabled {
        return Ok(Vec::new());
    }

    let entries = db.list_entries(Some(VaultCategory::SshKey), None, None)?;
    let mut loaded = Vec::new();
    for entry in &entries {
        let Ok(private_key) = db.decrypt_ssh_private_key(&entry.id) else {
            continue;
        };
        let Ok(meta) = validate_private_key(private_key.expose()) else {
            continue;
        };
        if agent
            .submit(private_key.expose(), &meta.fingerprint, None)
            .is_err()
        {
            continue;
        }
        loaded.push(meta.fingerprint);
    }

    if !loaded.is_empty() {
        info!("SSH auto-add: {} keys added to agent", loaded.len());
    }
    Ok(loaded)
}

/// 新建条目后自动加入：代理未运行、解密失败、校验失败、提交失败都安静跳过。
pub fn auto_add_on_create(
    db: &SecurityDbState,
    id: &str,
    agent: &dyn SshAgent,
) -> Result<Option<String>, VaultError> {
    if !agent.is_agent_running().unwrap_or(false) {
        return Ok(None);
    }

    let Ok(private_key) = db.decrypt_ssh_private_key(id) else {
        return Ok(None);
    };
    let Ok(meta) = validate_private_key(private_key.expose()) else {
        return Ok(None);
    };
    if let Err(e) = agent.submit(private_key.expose(), &meta.fingerprint, None) {
        warn!(
            "SSH auto-add on create failed ({}): {}",
            meta.fingerprint, e
        );
        return Ok(None);
    }

    info!(
        "SSH key auto-added on entry create: {} (entry: {})",
        meta.fingerprint, id
    );
    Ok(Some(meta.fingerprint))
}

/// 删除条目后自动移除：失败只 `warn!` 并返回 `Err`，宿主据此决定是否遗忘指纹。
pub fn remove_on_delete(agent: &dyn SshAgent, fingerprint: &str) -> Result<(), VaultError> {
    if let Err(e) = agent.remove(fingerprint) {
        warn!("SSH auto-remove on delete failed ({}): {}", fingerprint, e);
        return Err(e);
    }

    info!("SSH key auto-removed on entry delete: {}", fingerprint);
    Ok(())
}

/// 锁库时全量移除：入参是宿主已记下的指纹集，逐条失败只 `warn!` 并继续。
///
/// 末尾 `info!` 的计数口径是**尝试条数**（与原 `fingerprints.len()` 同值），
/// 返回值是成功移除条数，只供内核用例断言，宿主忽略。
pub fn remove_all_on_lock(
    db: &SecurityDbState,
    fingerprints: &[String],
    agent: &dyn SshAgent,
) -> Result<usize, VaultError> {
    let mut removed = 0usize;
    for fp in fingerprints {
        match agent.remove(fp) {
            Ok(()) => {
                // 锁库时 DB 连接已关闭：进内存 pending，解锁后统一 flush；detail 与单条移除路径同形态。
                let detail = sanitized_fingerprint(fp);
                db.record_locked_event(crate::audit::AuditEvent::SshKeyRemoved, Some(&detail));
                removed += 1;
            }
            Err(e) => {
                warn!("Failed to remove SSH key {} from agent: {}", fp, e);
            }
        }
    }
    info!(
        "Removed {} SSH keys from agent on vault lock",
        fingerprints.len()
    );
    Ok(removed)
}
