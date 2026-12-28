use assistant_crypto::error::VaultError;

/// 剪贴板端口。`clear` 与 `write` 分开表达，使「写入后定时清空」的时机判断留在内核。
pub trait Clipboard: Send + Sync {
    fn write(&self, text: &str) -> Result<(), VaultError>;
    fn clear(&self) -> Result<(), VaultError>;
}
