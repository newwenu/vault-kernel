use assistant_vault_crypto::error::VaultError;

/// 代理侧看到的密钥条目。与适配器侧的键信息同构，但定义在契约面，
/// 使内核不必认识宿主 crate 的类型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshKeyEntry {
    pub fingerprint: String,
    pub key_type: String,
    pub comment: String,
    pub bits: u32,
    pub added_by_vault: bool,
}

/// ssh-agent 端口：提交 / 列举 / 移除 / 探活，对位宿主侧桥接的四方法，S4 只换实现位置。
pub trait SshAgent: Send + Sync {
    fn submit(
        &self,
        private_key: &[u8],
        fingerprint: &str,
        lifetime: Option<u32>,
    ) -> Result<(), VaultError>;
    fn list(&self) -> Result<Vec<SshKeyEntry>, VaultError>;
    fn remove(&self, fingerprint: &str) -> Result<(), VaultError>;
    fn is_agent_running(&self) -> Result<bool, VaultError>;
}
