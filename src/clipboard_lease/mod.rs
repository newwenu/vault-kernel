//! 剪贴板清空时机策略（S4 从宿主搬回内核）。
//!
//! 策略体逐字迁移自 `assistant-security::clipboard_guard`：先还原上一条在管秘密 → 读原内容 →
//! 写 → 起定时线程 → 超时比对后还原/清空 → 内容被他人改写则跳过。后端由泛型换成端口
//! `Arc<dyn Clipboard>`，时长由调用方传入（内核不读配置）。

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use assistant_vault_crypto::error::VaultError;
use log::{debug, info, warn};
use zeroize::Zeroizing;

use crate::port::clipboard::Clipboard;
use crate::port::conf::ConfStore;

/// 剪贴板租约：复制秘密后按超时还原或清空，锁库与 `Drop` 时兜底清理。
pub struct ClipboardLease {
    backend: Arc<dyn Clipboard>,
    original: Arc<Mutex<Option<Zeroizing<String>>>>,
    current_password: Arc<Mutex<Option<Zeroizing<String>>>>,
}

impl ClipboardLease {
    pub fn new(backend: Arc<dyn Clipboard>) -> Self {
        Self {
            backend,
            original: Arc::new(Mutex::new(None)),
            current_password: Arc::new(Mutex::new(None)),
        }
    }

    pub fn copy_secret(&self, text: &str, timeout_secs: u64) -> Result<(), VaultError> {
        // 已有在管的秘密先还原，避免把上一条秘密当成「用户原始内容」记录下来。
        if self.has_tracked_secret() {
            self.clear()?;
        }

        let original_content = match self.backend.read() {
            Ok(content) => content,
            Err(e) => {
                warn!("Failed to read clipboard before copy: {}", e);
                None
            }
        };

        self.backend.write(text)?;
        if timeout_secs > 0 {
            info!(
                "Vault secret copied to clipboard (auto-clear in {}s)",
                timeout_secs
            );
        } else {
            info!("Vault secret copied to clipboard (auto-clear disabled)");
        }

        {
            let mut orig = self.original.lock().unwrap_or_else(|e| e.into_inner());
            *orig = original_content.map(Zeroizing::new);
        }
        {
            let mut cur = self
                .current_password
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            *cur = Some(Zeroizing::new(text.to_string()));
        }

        if timeout_secs == 0 {
            return Ok(());
        }

        let backend = Arc::clone(&self.backend);
        let original = Arc::clone(&self.original);
        let current_password = Arc::clone(&self.current_password);
        let secret_owned = Zeroizing::new(text.to_string());
        let timeout = Duration::from_secs(timeout_secs);

        // best-effort: 定时清理线程，创建失败不影响复制结果
        let _ = thread::spawn(move || {
            thread::sleep(timeout);

            let should_clear = {
                let cur = current_password.lock().unwrap_or_else(|e| e.into_inner());
                match cur.as_ref() {
                    Some(p) => p.as_str() == secret_owned.as_str(),
                    None => false,
                }
            };

            if should_clear {
                let original_content = {
                    let mut orig = original.lock().unwrap_or_else(|e| e.into_inner());
                    orig.take()
                };
                match original_content {
                    Some(ref text) => {
                        if let Err(e) = backend.write(text.as_str()) {
                            warn!("clipboard restore write failed: {e}");
                        }
                    }
                    None => {
                        if let Err(e) = backend.clear() {
                            warn!("clipboard auto-clear failed: {e}");
                        }
                    }
                }
                {
                    let mut cur = current_password.lock().unwrap_or_else(|e| e.into_inner());
                    *cur = None;
                }
            } else {
                debug!("clipboard content changed, skip auto-clear");
            }
        });

        Ok(())
    }

    fn has_tracked_secret(&self) -> bool {
        let cur = self
            .current_password
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        cur.is_some()
    }

    /// 还原/清空在管的秘密。没有在管秘密时不动剪贴板（避免抹掉用户自己的内容）。
    fn clear(&self) -> Result<(), VaultError> {
        let had_secret = {
            let mut cur = self
                .current_password
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            cur.take().is_some()
        };

        let original_content = {
            let mut orig = self.original.lock().unwrap_or_else(|e| e.into_inner());
            orig.take()
        };

        if !had_secret && original_content.is_none() {
            return Ok(());
        }

        match original_content {
            Some(original) => self.backend.write(original.as_str())?,
            None => {
                if let Err(e) = self.backend.clear() {
                    warn!("Clipboard clear failed: {}", e);
                    return Err(e);
                }
            }
        }

        info!("Clipboard force-cleared");
        Ok(())
    }

    /// 锁库兜底：失败只告警，返回 `()` 以免宿主 `on_locked` 多出新分支。
    pub fn clear_on_lock(&self) {
        if let Err(e) = self.clear() {
            warn!("Clipboard force_clear on vault lock failed: {}", e);
        }
    }
}

impl Drop for ClipboardLease {
    fn drop(&mut self) {
        if let Err(e) = self.clear() {
            warn!("Clipboard force_clear on drop failed: {}", e);
        }
    }
}

/// 清空时长（秒）：`vault_conf()` 读取失败时回退 30 并告警。
pub fn clear_secs(store: &dyn ConfStore) -> u64 {
    match store.vault_conf() {
        Ok(c) => u64::from(c.vault_clipboard_clear_seconds),
        Err(e) => {
            warn!(
                "Failed to load VaultConf for clipboard clear seconds, using 30: {}",
                e
            );
            30
        }
    }
}
