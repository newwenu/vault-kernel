//! 平台实现外置 crate：三平台生物识别后端 + 四端口 impl（Biometric / Secret / Clipboard /
//! `SshAgent`）+ 工厂与预热入口。
//!
//! 只经内核门面取符号（`api::storage` / `port::*` / `types::VaultError`），不触碰内核私有模块。
//! 错误类型由内核门面转出，应用标识符由本 crate 的 `build.rs` 注入（`identity` 模块），
//! 不依赖父仓 `assistant-crypto` / `assistant-config`。

use assistant_vault::api::storage::BiometricKeyStore;

pub mod clipboard;
pub mod identity;
pub mod ssh_agent;

pub use clipboard::ArboardBackend;
pub use ssh_agent::create_agent_bridge;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::LibsecretKeyStore as PlatformKeyStore;
#[cfg(target_os = "macos")]
pub use macos::TouchIdKeyStore as PlatformKeyStore;
#[cfg(target_os = "windows")]
pub use windows::WindowsHelloKeyStore as PlatformKeyStore;

#[cfg(target_os = "windows")]
pub fn warm_up_keyring_backend() -> Result<(), String> {
    match *keyring::Entry::store_status() {
        Ok(()) => Ok(()),
        Err(ref e) => Err(e.to_string()),
    }
}

pub fn create_key_store() -> Box<dyn BiometricKeyStore> {
    #[cfg(target_os = "windows")]
    {
        log::trace!("Biometric key store: Windows Hello");
        Box::new(PlatformKeyStore)
    }
    #[cfg(target_os = "macos")]
    {
        log::debug!("Biometric key store: Touch ID");
        Box::new(PlatformKeyStore)
    }
    #[cfg(target_os = "linux")]
    {
        log::debug!("Biometric key store: libsecret");
        Box::new(PlatformKeyStore)
    }
}
