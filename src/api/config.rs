//! 装配注入用途：生产侧时钟与配置读取实现。
//!
//! `clock` 是私有模块，这里是 `SystemClock` 的唯一转出路径。
//! `conf_store` 是 `pub(crate)` 模块，`VaultConfStore` 同样只经此处转出。

pub use crate::clock::SystemClock;
pub use crate::conf_store::VaultConfStore;
