//! 内部转出：把集成测试需要的内部符号集中到这一处。
//!
//! 清单以 SB2 实测用量为基线（规格 §4）：只列测试真正用到的符号，不整模块转出——
//! 整模块转出会让「公开面收窄」在测试侧失效。新增符号必须在这里显式添加，
//! 使「谁多要了一个内部符号」变成可审的动作。
//!
//! 四门（`port` / `dto` / `types` / `conf`）与 `storage_section` 不经此面，测试直接导入。

pub use crate::audit::{
    clamp_query_limit, detail_entry_id, log_at, parse_detail, path_digest, query_log,
    sanitized_entry_id, sanitized_fingerprint, sweep_audit_retention, AuditEvent, ParsedDetail,
    ALL_EVENTS,
};
pub use crate::biometric::BiometricKeyStore;
pub use crate::lifecycle::{
    change_password, export_recovery_key, initialize, recovery_backup, refresh_anchor,
    reset_repository, rotate_dek, sync_write_meta, unlock,
};
pub use crate::password_strength::{estimate_strength, StrengthWarning};
pub use crate::plaintext_export::{
    validate_export_target, verify_export_token, write_private_file, EXPORT_CONFIRM_TOKEN,
};
pub use crate::recovery_key::{decode_paper, encode_paper, open_recovery_session};
pub use crate::security_db::meta::get_anchor;
pub use crate::security_db::{
    Anchor, LockReason, PruneReport, SecurityDbState, SQLCIPHER_HARDENING_PRAGMAS,
    SQLCIPHER_PRAGMAS,
};
pub use crate::shared::TotpConfig;
pub use crate::sync_engine::{conflict_audit_detail, mask_entry_preview, SyncEngine};
pub use crate::vault_file::types::{
    BlobCustomField, EntryBlobV2, EntryFileV2, KdfParams, ManifestEntry, TotpBlob, VaultManifest,
    VaultMetaFileV2, VaultSlot,
};
pub use crate::vault_file::{canonical_meta_bytes, VaultFileManager};
