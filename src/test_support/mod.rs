//! 测试支撑面：替身与构造器雏形，只在测试构建下编译。
//!
//! 替身只做机械映射（缺失即 `NotFound`、不可用即 `BiometricUnavailable`），
//! 不复刻领域规则（D1）；调用记录用 `Mutex` 存，便于断言「清空时机」这类时序性质。

pub mod doubles;
pub mod fixtures;
pub mod reexports;
pub mod scope;
