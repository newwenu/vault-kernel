//! 条目明文载荷（blob）的形状：磁盘内层 AEAD 明文、导出与会话共用，故落在域类型层。

use serde::{Deserialize, Serialize};

pub const ENTRY_BLOB_SCHEMA_V1: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryBlobV2 {
    pub schema: u32,
    pub title: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub custom_fields: Vec<BlobCustomField>,
    #[serde(default)]
    pub totp: Option<TotpBlob>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub is_favorite: bool,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
}

impl EntryBlobV2 {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            schema: ENTRY_BLOB_SCHEMA_V1,
            title: title.into(),
            username: None,
            url: None,
            password: None,
            notes: None,
            custom_fields: Vec::new(),
            totp: None,
            tags: Vec::new(),
            is_favorite: false,
            created_at: 0,
            updated_at: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TotpBlob {
    pub secret: String,
    #[serde(default = "default_totp_digits")]
    pub digits: u32,
    #[serde(default = "default_totp_period")]
    pub period: u32,
    #[serde(default = "default_totp_algorithm")]
    pub algorithm: String,
}

impl TotpBlob {
    /// 从本机库存的 TOTP payload（JSON 字符串）还原；非法 payload 返回 `None`。
    pub fn from_stored_payload(stored: &str) -> Option<Self> {
        let config = crate::shared::totp::TotpConfig::from_stored(stored)?;
        let secret = config.secret().to_str().ok()?.to_string();
        Some(Self {
            secret,
            digits: config.digits(),
            period: config.period(),
            algorithm: config.algorithm().as_str().to_string(),
        })
    }

    pub fn to_stored_payload(&self) -> String {
        let algorithm = self.algorithm.parse().unwrap_or_default();
        crate::shared::totp::TotpConfig::from_parts(
            &self.secret,
            self.digits,
            self.period,
            algorithm,
        )
        .to_stored()
    }
}

fn default_totp_digits() -> u32 {
    6
}

fn default_totp_period() -> u32 {
    30
}

fn default_totp_algorithm() -> String {
    "sha1".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobCustomField {
    pub name: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub is_secret: bool,
}
