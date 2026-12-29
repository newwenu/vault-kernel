use serde::{Deserialize, Serialize};

/// 同步域错误。变体与文案与迁移前的 `assistant-sync::types::SyncError` 逐一对应；
/// `Display` 文本属可观察行为（经 `dto::convert::error` 透出 DTO 文案），逐字保留。
#[derive(Debug)]
pub enum SyncError {
    Io(String),
    GitCli(String),
    GitFailed { code: i32, stderr: String },
    NotInitialized,
    NoRemoteConfigured,
    NoUpstreamConfigured,
    VaultLocked,
    Conflict(String),
    HmacFailed,
    VaultMetaIntegrityFailed(String),
    HistoryDecryptFailed(String),
    UnsupportedEntryFileVersion(String),
    EntryCorrupted(String),
    VaultKeyMismatch(String),
    VaultDekVersionAhead { remote: u32, local: u32 },
    VaultDekVersionBehind { remote: u32, local: u32 },
    VaultManifestMismatch,
    UnsupportedVaultVersion,
    VaultCorrupted(String),
    HistoryDekUnavailable(u32),
    RepositoryContainsForbiddenFile(String),
    Other(String),
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(message) => write!(f, "IO error: {message}"),
            Self::GitCli(message) => write!(f, "Git CLI error: {message}"),
            Self::GitFailed { code, stderr } => {
                write!(f, "Git operation failed (exit {code}): {stderr}")
            }
            Self::NotInitialized => f.write_str("Sync not initialized"),
            Self::NoRemoteConfigured => f.write_str("No remote configured"),
            Self::NoUpstreamConfigured => f.write_str("No upstream branch configured"),
            Self::VaultLocked => f.write_str("Vault is locked"),
            Self::Conflict(message) => write!(f, "Conflict detected: {message}"),
            Self::HmacFailed => f.write_str("HMAC verification failed"),
            Self::VaultMetaIntegrityFailed(message) => {
                write!(f, "Vault meta integrity check failed: {message}")
            }
            Self::HistoryDecryptFailed(message) => write!(
                f,
                "Entry version cannot be decrypted with the current vault key: {message}"
            ),
            Self::UnsupportedEntryFileVersion(message) => {
                write!(f, "Unsupported entry file version: {message}")
            }
            Self::EntryCorrupted(message) => write!(f, "Vault entry corrupted: {message}"),
            Self::VaultKeyMismatch(message) => write!(
                f,
                "Remote repository uses a different master key (another device changed the master password): {message}"
            ),
            Self::VaultDekVersionAhead { remote, local } => write!(
                f,
                "Remote vault uses a newer data key generation (remote {remote} > local {local})"
            ),
            Self::VaultDekVersionBehind { remote, local } => write!(
                f,
                "Remote vault uses an older data key generation (remote {remote} < local {local})"
            ),
            Self::VaultManifestMismatch => f.write_str("Vault manifest does not match entry files"),
            Self::UnsupportedVaultVersion => {
                f.write_str("Unsupported vault version; reset required")
            }
            Self::VaultCorrupted(message) => {
                write!(f, "Vault meta is corrupted or unparsable: {message}")
            }
            Self::HistoryDekUnavailable(version) => write!(
                f,
                "History entry was encrypted with a retired data key (dekVersion {version})"
            ),
            Self::RepositoryContainsForbiddenFile(path) => {
                write!(f, "Repository contains forbidden file: {path}")
            }
            Self::Other(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for SyncError {}

impl From<std::io::Error> for SyncError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Readyness {
    NoSync,
    RepoState(RepositoryState),
    NoRemote,
    Dirty,
    Ready,
}

impl std::fmt::Display for Readyness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSync => f.write_str("no sync configured"),
            Self::NoRemote => f.write_str("no remote configured"),
            Self::Dirty => f.write_str("uncommitted changes"),
            Self::Ready => f.write_str("ready"),
            Self::RepoState(state) => write!(f, "repository busy with {state}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteStatusErrorKind {
    NoRemote,
    NoUpstream,
    FetchFailed,
    CompareFailed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatus {
    pub upstream: Option<String>,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    pub fetched: bool,
    pub checked_at: i64,
    pub error_kind: Option<RemoteStatusErrorKind>,
    pub error_detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RepositoryState {
    Clean,
    Merge,
    Rebase,
    RebaseInteractive,
    RebaseMerge,
    Apply,
    CherryPick,
    Revert,
    Bisect,
    Am,
    Mailbox,
    Stash,
    Unknown,
}

impl RepositoryState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Merge => "merge",
            Self::Rebase => "rebase",
            Self::RebaseInteractive => "rebase-interactive",
            Self::RebaseMerge => "rebase-merge",
            Self::Apply => "apply",
            Self::CherryPick => "cherry-pick",
            Self::Revert => "revert",
            Self::Bisect => "bisect",
            Self::Am => "am",
            Self::Mailbox => "mailbox",
            Self::Stash => "stash",
            Self::Unknown => "unknown",
        }
    }
}

impl std::fmt::Display for RepositoryState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingRemovalEntry {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingRemovals {
    pub entries: Vec<PendingRemovalEntry>,
    pub total_local: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UnreadableReason {
    KeyMismatch,
    Corrupt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncResult {
    Success,
    NoRemote,
    Conflict(Vec<ConflictFile>),
    PendingRemovals(PendingRemovals),
    UnreadableEntries {
        ids: Vec<String>,
        reason: UnreadableReason,
    },
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictFile {
    pub path: String,
    pub local_hash: String,
    pub remote_hash: String,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConfig {
    pub remote_url: Option<String>,
    pub remote_name: String,
    pub ssh_key_path: Option<String>,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            remote_url: None,
            remote_name: "origin".to_string(),
            ssh_key_path: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictResolution {
    UseLocal,
    UseRemote,
    MergeBoth,
    Skip,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub total: u32,
    pub inserted: u32,
    pub updated: u32,
    pub skipped: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub summary: ImportSummary,
    pub removed_ids: Vec<String>,
    pub unreadable_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryCommit {
    pub hash: String,
    /// unix 毫秒
    pub timestamp: i64,
    pub message: String,
    pub entry_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryPreviewField {
    pub name: String,
    pub value: String,
    pub is_secret: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictPreview {
    pub entry_id: String,
    pub local: Option<EntryPreview>,
    pub remote: Option<EntryPreview>,
    #[serde(default)]
    pub local_error: Option<String>,
    #[serde(default)]
    pub remote_error: Option<String>,
    #[serde(default)]
    pub diff_fields: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryPreview {
    pub id: String,
    pub commit: String,
    #[serde(default)]
    pub commit_author: Option<String>,
    /// unix 毫秒（由 Git `%ct` 秒值 ×1000，低三位恒为 `000`）
    #[serde(default)]
    pub commit_time: Option<i64>,
    pub category: String,
    pub revision: i64,
    pub title: String,
    pub username: Option<String>,
    pub url: Option<String>,
    pub password: Option<String>,
    pub notes: Option<String>,
    pub totp_secret: Option<String>,
    pub custom_fields: Vec<EntryPreviewField>,
    pub tags: Vec<String>,
    pub is_favorite: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// `git log` 单条原始记录：端口 `log` 的返回元素。
pub struct RawLogEntry {
    pub hash: String,
    /// unix 毫秒（由 Git `%ct` 秒值 ×1000，低三位恒为 `000`）
    pub timestamp: i64,
    pub message: String,
    pub paths: Vec<String>,
}

/// 远端 URL 视为含密材料：任何日志、错误、UI 展示前都去掉 `user:token@`，
/// 只保留 `scheme://host/path`。
pub fn redact_url_userinfo(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = rest.find("://") {
        let split = index + 3;
        out.push_str(&rest[..split]);
        let tail = &rest[split..];
        let authority_end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '/' | '"' | '\''))
            .unwrap_or(tail.len());
        let authority = &tail[..authority_end];
        match authority.rfind('@') {
            Some(at) => out.push_str(&authority[at + 1..]),
            None => out.push_str(authority),
        }
        rest = &tail[authority_end..];
    }
    out.push_str(rest);
    out
}

/// 单个远端 URL 的展示形态；非 URL 文本原样返回。
pub fn redact_remote_url(url: &str) -> String {
    redact_url_userinfo(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_userinfo_from_https_url() {
        let raw = "https://alice:secret@git.example.com/group/repo.git";
        let redacted = redact_remote_url(raw);
        assert_eq!(redacted, "https://git.example.com/group/repo.git");
        assert!(!redacted.contains("alice"));
        assert!(!redacted.contains("secret"));
    }

    #[test]
    fn strips_userinfo_inside_longer_text() {
        let raw = "fatal: unable to access 'https://token@git.example.com/repo.git/': 403";
        let redacted = redact_url_userinfo(raw);
        assert!(!redacted.contains("token"));
        assert!(redacted.contains("https://git.example.com/repo.git/"));
    }

    #[test]
    fn leaves_url_without_userinfo_untouched() {
        let raw = "https://git.example.com/repo.git";
        assert_eq!(redact_remote_url(raw), raw);
    }

    #[test]
    fn leaves_ssh_scp_style_url_untouched() {
        let raw = "git@git.example.com:group/repo.git";
        assert_eq!(redact_remote_url(raw), raw);
    }
}
