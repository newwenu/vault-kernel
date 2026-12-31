pub mod types;

mod entry;
mod meta;

use std::fs;
use std::path::{Path, PathBuf};

use crate::types::sync::SyncError;
use assistant_vault_crypto::vault_crypto::types::CipherAlgorithm;

pub use crate::dto::integrity::IntegrityResult;
pub use entry::{decode_entry_content, peek_entry_dek_version};

// `canonical_meta_bytes` 只由测试支撑面消费（`test_support::reexports`），生产构建不产生该符号。
#[cfg(any(test, feature = "test-support"))]
pub use meta::canonical_meta_bytes;

const ENTRIES_DIR: &str = "entries";
const VAULT_META_FILE: &str = ".vault-meta";
pub const VAULT_META_FILE_NAME: &str = VAULT_META_FILE;
const GITIGNORE_FILE: &str = ".gitignore";
const GIT_DIR: &str = ".git";
const TEMP_SUFFIX: &str = ".tmp";

const MINIMAL_GITIGNORE: &str = "\
security.db
security.db-wal
security.db-shm
backups/
.audit/
vault-config.json
recovery/
*.tmp
";

pub type CipherProvider = Box<dyn Fn() -> CipherAlgorithm + Send + Sync>;

pub struct VaultFileManager {
    vault_dir: PathBuf,
    cipher: CipherProvider,
}

impl VaultFileManager {
    pub fn new(vault_dir: PathBuf, cipher: CipherProvider) -> Self {
        Self { vault_dir, cipher }
    }

    pub(crate) fn cipher_algorithm(&self) -> CipherAlgorithm {
        (self.cipher)()
    }

    pub fn vault_dir(&self) -> &Path {
        &self.vault_dir
    }

    pub fn entries_dir(&self) -> PathBuf {
        self.vault_dir.join(ENTRIES_DIR)
    }

    pub fn ensure_structure(&self) -> Result<(), SyncError> {
        fs::create_dir_all(self.entries_dir())?;
        Ok(())
    }

    pub fn ensure_gitignore(&self) -> Result<(), SyncError> {
        fs::create_dir_all(&self.vault_dir)?;
        let path = self.vault_dir.join(GITIGNORE_FILE);
        if !path.exists() {
            fs::write(&path, MINIMAL_GITIGNORE)?;
        }
        Ok(())
    }

    pub fn clean_temp_files(&self) -> Result<u32, SyncError> {
        let mut removed = 0u32;
        for dir in [self.vault_dir.clone(), self.entries_dir()] {
            if !dir.exists() {
                continue;
            }
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.ends_with(TEMP_SUFFIX) {
                    continue;
                }
                // 只删常规文件与符号链接：`x.tmp` 若是目录，删它要么失败要么连带删除内容。
                let file_type = entry.file_type()?;
                if !file_type.is_file() && !file_type.is_symlink() {
                    continue;
                }
                fs::remove_file(entry.path())?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    pub fn check_repository_layout(&self) -> Result<(), SyncError> {
        if !self.vault_dir.exists() {
            return Ok(());
        }

        // 白名单布局容不下 `.tmp`：崩溃或 rename 失败留下的暂存文件会让此后每次校验都判红，
        // 且错误信息指向「仓库含禁用文件」而非真实原因。进入校验前先自愈，坏状态自动消失。
        self.clean_temp_files()?;

        for entry in fs::read_dir(&self.vault_dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_string();

            if name == VAULT_META_FILE || name == GITIGNORE_FILE || name == GIT_DIR {
                continue;
            }

            if name == ENTRIES_DIR {
                if !entry.file_type()?.is_dir() {
                    return Err(SyncError::RepositoryContainsForbiddenFile(name));
                }
                for inner in fs::read_dir(entry.path())? {
                    let inner = inner?;
                    let inner_name = inner.file_name().to_string_lossy().to_string();
                    if !inner.file_type()?.is_file() || !inner_name.ends_with(".enc") {
                        return Err(SyncError::RepositoryContainsForbiddenFile(format!(
                            "{}/{}",
                            ENTRIES_DIR, inner_name
                        )));
                    }
                }
                continue;
            }

            return Err(SyncError::RepositoryContainsForbiddenFile(name));
        }

        Ok(())
    }

    /// 条目 id 的唯一咽喉点：所有 `.enc` 的读写删都经此拼路径，故校验也在这里收口。
    ///
    /// 非法 id 一律返回错误而不是拼出路径——`id` 可能来自远端条目文件内容，若放任
    /// `../../x` 拼进去，写盘会落到仓库目录之外，读盘会读出别的条目。
    pub fn entry_file_path(&self, entry_id: &str) -> Result<PathBuf, SyncError> {
        if !is_safe_entry_id(entry_id) {
            return Err(SyncError::EntryCorrupted(format!(
                "unsafe entry id: {entry_id:?}"
            )));
        }
        Ok(self.entries_dir().join(format!("{entry_id}.enc")))
    }
}

/// 条目 id 白名单：非空、非 `.`/`..`、纯 ASCII 可打印（不含 NUL 与控制字符）、不含路径分隔符。
///
/// 与密码学 AAD 的断言口径一致（`entry_file_aad` 要求 id 为 ASCII 且不含 NUL），
/// 因此先于 AAD 构造校验即可避免用畸形输入触发断言。
pub fn is_safe_entry_id(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains("..")
        && id.bytes().all(|b| b.is_ascii() && !b.is_ascii_control())
}

fn write_atomically(path: &Path, contents: &[u8]) -> Result<(), SyncError> {
    // 复用机制层的统一落盘实现：暂存、文件同步、rename、父目录同步，失败清理暂存。
    crate::atomic_write::durable_write(path, contents)
        .map_err(|error| SyncError::Io(error.to_string()))
}
