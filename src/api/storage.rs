//! 落盘与密钥存储用途：库句柄、文件句柄与生物密钥存储。

pub use crate::biometric::{create_key_store, warm_up_keyring_backend, BiometricKeyStore};
pub use crate::security_db::SecurityDbState;
pub use crate::vault_file::VaultFileManager;
