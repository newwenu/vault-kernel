use serde::{Deserialize, Serialize};

/// 条目明文载荷（blob）的形状与域类型同源，定义落在 `types::blob`；此处重导出保持
/// `vault_file::types::*` 路径不变。
pub use crate::types::blob::{BlobCustomField, EntryBlobV2, TotpBlob, ENTRY_BLOB_SCHEMA_V1};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryFileV2 {
    pub version: u32,
    pub id: String,
    pub category: String,
    pub revision: i64,
    pub dek_version: u32,
    pub cipher: String,
    pub encrypted_blob: String,
}

pub const ENTRY_FILE_VERSION_V2: u32 = 2;

#[derive(Debug, Clone)]
pub struct ImportedEntry {
    pub id: String,
    pub category: String,
    pub revision: i64,
    pub dek_version: u32,
    pub blob: EntryBlobV2,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultMetaFileV2 {
    pub version: u32,
    pub vault_id: String,
    pub dek_version: u32,
    pub cipher: String,
    pub slots: Vec<VaultSlot>,
    pub manifest: VaultManifest,
    #[serde(default)]
    pub recovery_backup: Option<RecoveryBackup>,
    pub integrity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultSlot {
    pub id: String,
    #[serde(rename = "type")]
    pub slot_type: String,
    pub payload_kind: String,
    pub kdf: KdfParams,
    pub wrapped_dek: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KdfParams {
    pub algo: String,
    pub salt: String,
    pub m: u32,
    pub t: u32,
    pub p: u32,
    pub v: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultManifest {
    pub count: u32,
    pub entries: Vec<ManifestEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestEntry {
    pub id: String,
    pub sha256: String,
    pub dek_version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryBackup {
    pub dek_version: u32,
    pub confirmed_at: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultMetaIntegrityView<'a> {
    pub version: u32,
    pub vault_id: &'a str,
    pub dek_version: u32,
    pub cipher: &'a str,
    pub slots: &'a [VaultSlot],
    pub manifest: &'a VaultManifest,
    pub recovery_backup: Option<&'a RecoveryBackup>,
}

impl VaultMetaFileV2 {
    pub fn integrity_view(&self) -> VaultMetaIntegrityView<'_> {
        VaultMetaIntegrityView {
            version: self.version,
            vault_id: &self.vault_id,
            dek_version: self.dek_version,
            cipher: &self.cipher,
            slots: &self.slots,
            manifest: &self.manifest,
            recovery_backup: self.recovery_backup.as_ref(),
        }
    }
}
