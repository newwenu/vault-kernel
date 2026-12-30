use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};

use super::conf_group::ConfGroup;

/// 组级写锁登记表：`GROUP` 短名 → 该组唯一的一把锁。
/// 锁本体 `Box::leak` 到 `'static` 以便 `MutexGuard` 越过登记表互斥区存活；登记表只在查表/建锁瞬间被持有。
fn registry() -> &'static Mutex<HashMap<&'static str, &'static Mutex<()>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<&'static str, &'static Mutex<()>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 取某配置组的写锁。粒度「一组一把锁」：同组互斥、异组并发。
pub fn lock_group<C: ConfGroup>() -> MutexGuard<'static, ()> {
    lock_named(C::GROUP)
}

/// 按静态键取锁，供不属于任何 [`ConfGroup`] 的写路径使用。键必须 `'static`：
/// 登记表按键复用同一把 `Mutex`，动态键需 `Box::leak` 才能满足生命周期，会变成无界泄漏。
pub fn lock_named(key: &'static str) -> MutexGuard<'static, ()> {
    let slot: &'static Mutex<()> = {
        let mut map = registry().lock().unwrap_or_else(|e| e.into_inner());
        map.entry(key)
            .or_insert_with(|| Box::leak(Box::new(Mutex::new(()))))
    };
    slot.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use super::lock_named;

    #[test]
    fn lock_named_excludes_same_key() {
        let guard = lock_named("test-lock-named-same");
        let (tx, rx) = mpsc::channel();
        let handle = thread::spawn(move || {
            let _g = lock_named("test-lock-named-same");
            tx.send(()).unwrap();
        });
        assert!(
            rx.recv_timeout(Duration::from_millis(100)).is_err(),
            "同键第二次取锁必须等待第一次释放"
        );
        drop(guard);
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        handle.join().unwrap();
    }

    #[test]
    fn lock_named_allows_other_keys() {
        let guard = lock_named("test-lock-named-a");
        let (tx, rx) = mpsc::channel();
        let handle = thread::spawn(move || {
            let _g = lock_named("test-lock-named-b");
            tx.send(()).unwrap();
        });
        // 只验「不被同进程另一把锁挡住」：并行跑全量测试时线程调度可能远超 100ms，
        // 用秒级等待避免把调度延迟误判成互斥。
        rx.recv_timeout(Duration::from_secs(2))
            .expect("异键取锁不应被阻塞");
        handle.join().unwrap();
        drop(guard);
    }
}
