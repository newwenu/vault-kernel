//! 用例入口门面（公开面第五类，D3）：只转出、零定义。
//!
//! 四条规则（规格 §3）：
//! 1. 本目录只允许 `pub use`，不定义 `fn` / `struct` / `enum` / `trait` / `const`。
//! 2. 每个转出的源模块在 `lib.rs` 中是 `pub(crate)` 或私有——门面不与四门形成双入口。
//! 3. 按用途分组，不按实现模块分组：宿主按用途导入，实现结构不泄漏。
//! 4. 转出符号以 `tests/public_surface.rs` 的 `API_SURFACE` 快照为基线，只减不增。

pub mod audit;
pub mod clipboard;
pub mod config;
pub mod entries;
pub mod export;
pub mod lifecycle;
pub mod recovery;
pub mod ssh;
pub mod storage;
pub mod sync;
