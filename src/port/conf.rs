use assistant_vault_crypto::error::VaultError;

use crate::conf::VaultConf;

/// 配置读取端口。失败一律以 `VaultError::Validation` 表达，调用方不需要认识配置层错误类型。
pub trait ConfStore: Send + Sync {
    fn vault_conf(&self) -> Result<VaultConf, VaultError>;
}
