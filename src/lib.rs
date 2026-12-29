#![deny(clippy::cast_sign_loss, clippy::cast_possible_truncation)]

// 系统时钟实现：由装配层构造并注入，是全仓唯一取时落点（G7 ⑥ 扫描排除本模块）。
// 私有模块，`SystemClock` 只经 `api::config` 转出。
mod clock;

pub mod api;
pub(crate) mod audit;
pub(crate) mod biometric;
pub(crate) mod clipboard_lease;
pub mod conf;
pub(crate) mod conf_store;
pub mod dto;
pub(crate) mod lifecycle;
pub(crate) mod password_strength;
pub(crate) mod plaintext_export;
pub mod port;
pub(crate) mod recovery_key;
pub(crate) mod security_db;
pub(crate) mod shared;
pub(crate) mod ssh_key;
pub mod storage_section;
pub(crate) mod storage_stats;
pub(crate) mod sync_engine;
pub mod types;
pub(crate) mod vault_file;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
