use chrono::{DateTime, Utc};

use crate::port::clock::Clock;

/// 系统时钟：内核内唯一允许读系统时间的实现。
///
/// 纯库，无平台依赖；SB3 起所有业务取时改经 `Clock` 注入，本实现只在装配层被构造。
pub struct SystemClock;

impl SystemClock {
    pub fn new() -> Self {
        Self
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}
