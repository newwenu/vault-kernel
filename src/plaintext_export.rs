use std::io::Write;
use std::path::{Path, PathBuf};

use crate::types::VaultError;

/// 缺失或不等即拒绝导出：明文出口必须由用户显式请求，任何调用方都不能绕过。
pub const EXPORT_CONFIRM_TOKEN: &str = "EXPORT-PLAINTEXT";

pub fn verify_export_token(token: &str) -> Result<(), VaultError> {
    if token == EXPORT_CONFIRM_TOKEN {
        Ok(())
    } else {
        Err(VaultError::Validation(
            "Plaintext export requires explicit confirmation".to_string(),
        ))
    }
}

/// 失败即拒绝：非绝对路径、无父目录、父目录不存在、落在禁止目录、目标已存在（禁止静默覆盖）。
/// 与系统级路径校验叠加：调用方先归一外部输入，本函数只叠加仓库域约束。
pub fn validate_export_target(
    target: &Path,
    forbidden_dirs: &[&Path],
) -> Result<PathBuf, VaultError> {
    if !target.is_absolute() {
        return Err(VaultError::Validation(
            "Export path must be absolute".to_string(),
        ));
    }

    let parent = target
        .parent()
        .ok_or_else(|| VaultError::Validation("Export path has no parent directory".to_string()))?;
    if !parent.is_dir() {
        return Err(VaultError::Validation(
            "Export path parent directory does not exist".to_string(),
        ));
    }

    for dir in forbidden_dirs {
        if target.starts_with(dir) || parent.starts_with(dir) {
            return Err(VaultError::Validation(format!(
                "Export path must not be inside '{}'",
                dir.display()
            )));
        }
    }

    if target.exists() {
        return Err(VaultError::Validation(
            "Export path already exists; choose a new file".to_string(),
        ));
    }

    Ok(target.to_path_buf())
}

/// 同目录 `.tmp` + `rename`，不落系统临时目录；失败必清理 `.tmp`，不留半截目标文件。
/// 权限：Unix `0600`，Windows 依赖当前用户 ACL（不额外放宽）。
pub fn write_private_file(target: &Path, content: &[u8]) -> Result<(), VaultError> {
    let parent = target
        .parent()
        .ok_or_else(|| VaultError::Validation("Export path has no parent directory".to_string()))?;
    let file_name = target
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "vault-export".to_string());

    let tmp = parent.join(format!(".{}.{}.tmp", file_name, uuid::Uuid::new_v4()));

    let write_result = (|| -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // 八进制字面量必须写 `0o600`：`0_600` 是十进制 600（= 0o1130），
            // 落地后属主只有执行位，写能靠已打开的 fd 通过，事后读取会 EACCES。
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        file.write_all(content)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(VaultError::Io(err));
    }

    if let Err(err) = std::fs::rename(&tmp, target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(VaultError::Io(err));
    }

    // 目录项同样要落盘：rename 只是目录元数据变更，断电后可能未持久。
    crate::atomic_write::sync_dir(parent).map_err(VaultError::Io)?;

    Ok(())
}
