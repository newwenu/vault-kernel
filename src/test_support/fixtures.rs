use std::path::Path;
use std::sync::Arc;

use assistant_vault_crypto::vault_crypto::types::CipherAlgorithm;

use crate::clock::SystemClock;
use crate::port::clock::Clock;
use crate::port::roots::VaultRoots;
use crate::security_db::SecurityDbState;
use crate::vault_file::VaultFileManager;

/// 内存库构造器：默认注入系统时钟，签名稳定，构造变更只改这里。
pub fn state_fixture(db_path: impl AsRef<Path>) -> SecurityDbState {
    state_with_clock(db_path, Arc::new(SystemClock))
}

/// 带指定时钟的内存库构造器：需要可预设 / 可推进时间的用例用它。
pub fn state_with_clock(db_path: impl AsRef<Path>, clock: Arc<dyn Clock>) -> SecurityDbState {
    SecurityDbState::new(VaultRoots::new(db_path.as_ref()), clock)
}

/// 文件管理器构造器：注入固定算法，避免测试依赖配置解析。
pub fn vault_fixture(dir: impl AsRef<Path>) -> VaultFileManager {
    VaultFileManager::new(
        dir.as_ref().to_path_buf(),
        Box::new(|| CipherAlgorithm::Aes256Gcm),
    )
}
