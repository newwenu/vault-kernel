//! 审计用途：事件类型、脱敏辅助与查询入口。

pub use crate::audit::{
    clamp_query_limit, path_digest, query_log, sanitized_entry_id, sanitized_fingerprint,
    AuditEvent,
};
