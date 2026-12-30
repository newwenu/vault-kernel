use assistant_vault_crypto::error::VaultError;

pub trait BiometricKeyStore: Send + Sync {
    fn is_available(&self) -> Result<bool, VaultError>;
    fn set_key(&self, key_id: &str, data: &[u8]) -> Result<(), VaultError>;
    fn get_key(&self, key_id: &str) -> Result<Vec<u8>, VaultError>;
    fn delete_key(&self, key_id: &str) -> Result<(), VaultError>;
    fn has_key(&self, key_id: &str) -> Result<bool, VaultError>;
    fn ensure_credential(&self, key_id: &str) -> Result<(), VaultError> {
        let _ = key_id;
        Ok(())
    }
    fn request_signature(&self, key_id: &str) -> Result<Vec<u8>, VaultError> {
        let _ = key_id;
        Err(VaultError::BiometricUnavailable)
    }
    fn set_key_unprotected(&self, key_id: &str, data: &[u8]) -> Result<(), VaultError> {
        self.set_key(key_id, data)
    }

    /// 非 Windows 平台 wrapping key 与密文共用同一 key store。
    /// ACL 不满足时注册必须返回 `BiometricUnavailable`，禁止静默降级。
    /// Windows Hello（TPM）天然满足，默认返回 true。
    fn acl_satisfied(&self) -> Result<bool, VaultError> {
        Ok(true)
    }
}
