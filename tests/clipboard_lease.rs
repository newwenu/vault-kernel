// 剪贴板租约的语义断言：5 条等价迁移自 `assistant-security/tests/clipboard_guard.rs`，
// 1 条新增覆盖「超时前已被清理则定时线程跳过」，1 条覆盖 `clear_secs` 的配置失败回退。
//
// 断言依赖测试支撑面（替身），故与 `test-support` 特性同门控；manifest 同步声明
// `required-features`，避免无特性构建时静默 0 用例。

#![cfg(feature = "test-support")]

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use assistant_vault::api::clipboard::{clear_secs, ClipboardLease};
use assistant_vault::port::clipboard::Clipboard;
use assistant_vault::test_support::doubles::{MemoryConf, RecordingClipboard};

/// 预置「用户自己的剪贴板内容」：走端口写入，使初始态可被读回。
fn seeded_clipboard(text: &str) -> Arc<RecordingClipboard> {
    let clipboard = Arc::new(RecordingClipboard::new());
    clipboard.write(text).unwrap();
    clipboard
}

fn content(clipboard: &RecordingClipboard) -> Option<String> {
    clipboard.read().unwrap()
}

/// 锁库兜底（`clear_on_lock`）→ 剪贴板恢复原内容，且再调用是幂等的。
#[test]
fn clear_on_lock_restores_original_clipboard() {
    let backend = seeded_clipboard("original-text");
    let lease = ClipboardLease::new(backend.clone());

    lease.copy_secret("secret-password", 3600).unwrap();
    assert_eq!(content(&backend).as_deref(), Some("secret-password"));

    lease.clear_on_lock();
    assert_eq!(
        content(&backend).as_deref(),
        Some("original-text"),
        "clear_on_lock 必须把剪贴板恢复到复制前的内容"
    );

    lease.clear_on_lock();
    assert_eq!(
        content(&backend).as_deref(),
        Some("original-text"),
        "已无在管秘密时再调用必须幂等，不得误动用户自己的剪贴板内容"
    );
}

/// 自动清理到期后同样不得残留秘密。
#[test]
fn auto_clear_after_timeout_restores_original() {
    let backend = seeded_clipboard("original-text");
    let lease = ClipboardLease::new(backend.clone());

    lease.copy_secret("secret-password", 1).unwrap();
    assert_eq!(content(&backend).as_deref(), Some("secret-password"));

    thread::sleep(Duration::from_millis(1200));
    assert_eq!(
        content(&backend).as_deref(),
        Some("original-text"),
        "超时后必须恢复原内容而不是保留秘密"
    );
    drop(lease);
}

/// `vault_clipboard_clear_seconds = 0` → 不自动清除（锁定仍会兜底清理）。
#[test]
fn zero_timeout_disables_auto_clear() {
    let backend = seeded_clipboard("original-text");
    let lease = ClipboardLease::new(backend.clone());

    lease.copy_secret("secret-password", 0).unwrap();
    thread::sleep(Duration::from_millis(150));
    assert_eq!(
        content(&backend).as_deref(),
        Some("secret-password"),
        "0 表示关闭自动清除，超时后不得被动清理"
    );

    lease.clear_on_lock();
    assert_eq!(
        content(&backend).as_deref(),
        Some("original-text"),
        "锁定/退出路径仍必须兜底恢复剪贴板"
    );
}

/// `Drop` 也会清理剪贴板（进程内最后一处引用释放时）。
#[test]
fn drop_clears_secret() {
    let backend = Arc::new(RecordingClipboard::new());
    {
        let lease = ClipboardLease::new(backend.clone());
        lease.copy_secret("secret-password", 3600).unwrap();
        assert_eq!(content(&backend).as_deref(), Some("secret-password"));
    }
    assert_eq!(content(&backend), None, "lease 释放后剪贴板不得保留秘密");
}

/// 复制新秘密时先清掉旧秘密，避免两条秘密同时存在于后端记录里。
#[test]
fn copy_twice_keeps_single_tracked_secret() {
    let backend = seeded_clipboard("original-text");
    let lease = ClipboardLease::new(backend.clone());

    lease.copy_secret("first-secret", 3600).unwrap();
    lease.copy_secret("second-secret", 3600).unwrap();
    assert_eq!(content(&backend).as_deref(), Some("second-secret"));

    lease.clear_on_lock();
    assert_eq!(
        content(&backend).as_deref(),
        Some("original-text"),
        "两次复制后原始内容仍应被正确恢复"
    );
}

/// 超时前已由锁库路径清理 → 定时线程发现无在管秘密即跳过，不再二次写剪贴板。
#[test]
fn clear_before_timeout_makes_timer_skip() {
    let backend = seeded_clipboard("original-text");
    let lease = ClipboardLease::new(backend.clone());

    lease.copy_secret("secret-password", 1).unwrap();
    lease.clear_on_lock();
    backend.write("user-own-text").unwrap();

    thread::sleep(Duration::from_millis(1200));
    assert_eq!(
        content(&backend).as_deref(),
        Some("user-own-text"),
        "已无在管秘密时定时线程必须跳过，不得覆盖用户之后写入的内容"
    );
}

/// 清空时长来自配置端口；配置读失败回退 30 秒。
#[test]
fn clear_secs_reads_conf_with_fallback() {
    let conf = MemoryConf::default_conf();
    assert_eq!(clear_secs(&conf), 30);

    let broken = MemoryConf::invalid("synthetic broken conf");
    assert_eq!(clear_secs(&broken), 30, "配置读失败必须回退默认值");
}
