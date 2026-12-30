//! 配置读取端口的落地实现（S4 薄包）：把 `VaultConf::load()` 包成 `ConfStore`。
//!
//! 读取失败一律折成 `VaultError::Validation`（端口契约要求调用方不认识配置层错误类型）。

use assistant_vault_crypto::error::VaultError;

use crate::conf::VaultConf;
use crate::port::conf::ConfStore;

pub struct VaultConfStore;

impl ConfStore for VaultConfStore {
    fn vault_conf(&self) -> Result<VaultConf, VaultError> {
        VaultConf::load().map_err(|e| VaultError::Validation(e.to_string()))
    }
}
