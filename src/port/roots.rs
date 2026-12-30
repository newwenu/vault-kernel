use std::path::{Path, PathBuf};

use assistant_vault_crypto::error::VaultError;

const BACKUPS_DIR: &str = "backups";
const AUDIT_DIR: &str = "audit";

/// 值对象端口：保险库落盘根。
///
/// 只持有安全库路径，`backups` / `audit` 目录由它的父目录派生，目录布局零变更（K8）。
/// 父目录规则与 `security_db::state` 现行实现一致；SB3 收口后由本值对象成为唯一来源。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultRoots {
    db_path: PathBuf,
}

impl VaultRoots {
    pub fn new(db_path: impl Into<PathBuf>) -> Self {
        Self {
            db_path: db_path.into(),
        }
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn backups_dir(&self) -> Result<PathBuf, VaultError> {
        Ok(self.parent_dir()?.join(BACKUPS_DIR))
    }

    pub fn audit_dir(&self) -> Result<PathBuf, VaultError> {
        Ok(self.parent_dir()?.join(AUDIT_DIR))
    }

    /// 派生目录必须落在绝对路径下，否则 `backups/` 会落到进程 cwd。
    fn parent_dir(&self) -> Result<&Path, VaultError> {
        let parent = self
            .db_path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .ok_or_else(|| {
                VaultError::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "Security db path has no parent directory",
                ))
            })?;
        if !parent.is_absolute() {
            return Err(VaultError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Security db path must be absolute",
            )));
        }
        Ok(parent)
    }
}
