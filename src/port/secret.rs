use assistant_vault_crypto::error::VaultError;

/// 密钥存取端口：只承载「按 id 存 / 取 / 删 / 判存在」与「非保护写入」，
/// 不含可用性判断与身份校验（那两件在 `BiometricGate`）。
pub trait SecretStore: Send + Sync {
    fn set_key(&self, key_id: &str, data: &[u8]) -> Result<(), VaultError>;
    fn get_key(&self, key_id: &str) -> Result<Vec<u8>, VaultError>;
    fn delete_key(&self, key_id: &str) -> Result<(), VaultError>;
    fn has_key(&self, key_id: &str) -> Result<bool, VaultError>;

    fn set_key_unprotected(&self, key_id: &str, data: &[u8]) -> Result<(), VaultError> {
        self.set_key(key_id, data)
    }
}
