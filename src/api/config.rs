//! 装配注入用途：生产侧时钟实现。
//!
//! `clock` 是私有模块，这里是 `SystemClock` 的唯一转出路径（规格 §3）。

pub use crate::clock::SystemClock;
