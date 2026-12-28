//! 生命周期用途：初始化、解锁、改密、换 DEK、重建与重置，以及锁定原因。

pub use crate::lifecycle::{
    change_password, export_recovery_key, initialize, rebuild_local_db, recovery_backup,
    refresh_anchor, reset_repository, rotate_dek, sync_write_meta, unlock,
};
pub use crate::security_db::LockReason;
