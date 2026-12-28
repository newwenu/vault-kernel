use chrono::{DateTime, Utc};

use crate::types::Millis;

/// 取时端口。内核所有时间来源都必须经它，禁止在业务代码里直接读系统时钟。
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;

    fn now_millis(&self) -> Millis {
        self.now().timestamp_millis()
    }
}
