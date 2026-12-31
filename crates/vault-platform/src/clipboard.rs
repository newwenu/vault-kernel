//! 剪贴板端口实现：平台接触只在 `arboard`，清空时机策略留在内核。
//!
//! 三方法体逐字迁自 `assistant-security::clipboard_guard` 的 `ArboardBackend`；
//! 错误统一折成 `VaultError::Clipboard`，`ContentNotAvailable` 保留为 `Ok(None)`。

use assistant_vault::port::clipboard::Clipboard;
use assistant_vault::types::VaultError;

pub struct ArboardBackend;

impl Clipboard for ArboardBackend {
    fn write(&self, text: &str) -> Result<(), VaultError> {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|e| VaultError::Clipboard(e.to_string()))?;
        #[cfg(target_os = "windows")]
        {
            use arboard::SetExtWindows;
            clipboard
                .set()
                .exclude_from_monitoring()
                .text(text)
                .map_err(|e| VaultError::Clipboard(e.to_string()))
        }
        #[cfg(target_os = "macos")]
        {
            use arboard::SetExtApple;
            clipboard
                .set()
                .exclude_from_history()
                .text(text)
                .map_err(|e| VaultError::Clipboard(e.to_string()))
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            clipboard
                .set_text(text)
                .map_err(|e| VaultError::Clipboard(e.to_string()))
        }
    }

    fn read(&self) -> Result<Option<String>, VaultError> {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|e| VaultError::Clipboard(e.to_string()))?;
        match clipboard.get_text() {
            Ok(text) => Ok(Some(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(e) => Err(VaultError::Clipboard(e.to_string())),
        }
    }

    fn clear(&self) -> Result<(), VaultError> {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|e| VaultError::Clipboard(e.to_string()))?;
        clipboard
            .clear()
            .map_err(|e| VaultError::Clipboard(e.to_string()))
    }
}
