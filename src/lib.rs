#![deny(unsafe_code)]
#![deny(clippy::cast_sign_loss, clippy::cast_possible_truncation)]

// 系统时钟实现：由装配层构造并注入，是全仓唯一取时落点（G7 ⑥ 扫描排除本模块）。
// 私有模块，`SystemClock` 只经 `api::config` 转出。
mod clock;

// 配置组机制的内核自持副本（`conf_group` / `json_config` / `conf_lock` / `paths` 同批）：
// 与父仓 `assistant-config` 同构但按内核实际路径裁剪，只留 `Strict` 加载、`MAX_BYTES`、
// `adopt_legacy`、`amend`、原子写、按组锁。机制本身不进公开面：外部只需 crate 根的两个
// trait 名与 `conf::UpdateError`。
pub(crate) mod atomic_write;

pub mod api;
pub(crate) mod audit;
pub(crate) mod biometric;
pub(crate) mod clipboard_lease;
pub mod conf;
pub(crate) mod conf_group;
pub(crate) mod conf_lock;
pub(crate) mod conf_store;
pub mod dto;
pub(crate) mod json_config;
pub(crate) mod lifecycle;
pub(crate) mod password_strength;
pub(crate) mod paths;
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

// `conf_group_shims!` 的展开体全部写成 `<$t as $crate::ConfGroup>::…`，复制进内核后
// `$crate` 指向内核自身，故这两个名字必须从 crate 根再导出。
pub use conf_group::{ConfGroup, LoadPolicy};

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
