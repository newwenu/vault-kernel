//! 导出用途：明文导出目标校验、令牌校验与私有文件写入。

pub use crate::plaintext_export::{
    validate_export_target, verify_export_token, write_private_file,
};
