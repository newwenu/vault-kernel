//! 剪贴板用途：租约与清空时长（规格 §4 PB2 新增）。
//!
//! 宿主只从这里导入；实现住在 `clipboard_lease`，平台后端经端口注入。

pub use crate::clipboard_lease::{clear_secs, ClipboardLease};
