#![allow(dead_code)]

use assistant_crypto::vault_crypto::types::CipherAlgorithm;
use assistant_testkit::{TestScope, WithDir};
use assistant_vault::security_db::SecurityDbState;
use assistant_vault::types::VaultError;
use assistant_vault::vault_file::VaultFileManager;
use std::path::{Path, PathBuf};

pub const STRONG_PW: &str = "Str0ng#P@ssw0rd!2025";

/// 临时目录里的文件路径：载体持有目录，`Deref` 出 `PathBuf` 可直接当路径用。
pub type TempPath = WithDir<PathBuf>;

/// 返回配置路径，目录由载体持有到返回值析构。
///
/// 只返回路径会让临时目录在语句结束时就删除，之后的 `save_to`
/// 重建父目录便再无人回收，导致每跑一次配置测试都泄漏目录。
pub fn conf_path(name: &str) -> TempPath {
    let scope = TestScope::with_label("vault-conf");
    let path = scope.join(name);
    scope.with(path)
}

/// 测试库目录载体：持有临时根到库路径析构，测试结束（含 panic）后自动回收。
///
/// 只返回 `PathBuf` 时临时目录没有所有者，测试末尾手工 `cleanup` 一旦被断言
/// 打断就会把库目录泄漏；值字段声明在前，保证删除时已无连接。
pub fn temp_db_path() -> TempPath {
    let scope = TestScope::with_label("vault-db");
    let db_path = scope.join("vault.db");
    scope.with(db_path)
}

pub fn cleanup(path: &Path) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

pub fn repo_for(db_path: &Path) -> VaultFileManager {
    let vault_dir = db_path.parent().unwrap().join("vault");
    VaultFileManager::new(vault_dir, Box::new(|| CipherAlgorithm::Aes256Gcm))
}

pub fn initialize_at(db: &SecurityDbState, password: &str) {
    let repo = repo_for(Path::new(db.db_path()));
    assistant_vault::lifecycle::initialize(db, &repo, password).unwrap();
}

pub fn try_initialize_at(db: &SecurityDbState, password: &str) -> Result<(), VaultError> {
    let repo = repo_for(Path::new(db.db_path()));
    assistant_vault::lifecycle::initialize(db, &repo, password)
}

pub fn unlock_at(db: &SecurityDbState, password: &str) -> Result<(), VaultError> {
    let repo = repo_for(Path::new(db.db_path()));
    assistant_vault::lifecycle::unlock(db, &repo, password)
}

pub fn init_vault(path: &Path, password: &str) -> SecurityDbState {
    let _ = std::fs::remove_file(path);
    let db = SecurityDbState::new(path.to_str().unwrap());
    initialize_at(&db, password);
    db
}
