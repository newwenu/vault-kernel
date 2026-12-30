use assistant_vault_crypto::error::VaultError;

/// 身份校验端口：可用性、凭据注册、签名请求与 ACL 判定。
///
/// 「不可用 / 已取消 / 校验失败」三态必须分别表达，禁止压成两态：
/// 取消与失败在用户侧是不同的可见结果，压平会让调用方无法区分「重试」与「换路径」。
pub trait BiometricGate: Send + Sync {
    fn is_available(&self) -> Result<bool, VaultError>;

    fn ensure_credential(&self, key_id: &str) -> Result<(), VaultError> {
        let _ = key_id;
        Ok(())
    }

    fn request_signature(&self, key_id: &str) -> Result<Vec<u8>, VaultError> {
        let _ = key_id;
        Err(VaultError::BiometricUnavailable)
    }

    /// ACL 不满足时注册必须失败，禁止静默降级为不保护写入。
    fn acl_satisfied(&self) -> Result<bool, VaultError> {
        Ok(true)
    }
}
