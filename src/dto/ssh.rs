use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SshKeyInfoDto {
    pub fingerprint: String,
    pub key_type: String,
    pub comment: String,
    pub bits: u32,
    pub added_by_vault: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SshKeyMetaDto {
    pub key_type: String,
    pub bits: u32,
    pub fingerprint: String,
    pub comment: String,
    pub public_key: String,
}

impl From<crate::ssh_key::SshKeyMeta> for SshKeyMetaDto {
    fn from(meta: crate::ssh_key::SshKeyMeta) -> Self {
        Self {
            key_type: meta.key_type,
            bits: meta.bits,
            fingerprint: meta.fingerprint,
            comment: meta.comment,
            public_key: meta.public_key,
        }
    }
}

impl From<crate::port::ssh_agent::SshKeyEntry> for SshKeyInfoDto {
    fn from(entry: crate::port::ssh_agent::SshKeyEntry) -> Self {
        Self {
            fingerprint: entry.fingerprint,
            key_type: entry.key_type,
            comment: entry.comment,
            bits: entry.bits,
            added_by_vault: entry.added_by_vault,
        }
    }
}
