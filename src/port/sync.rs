use crate::types::sync::{
    ConflictFile, RawLogEntry, Readyness, RemoteStatus, RepositoryState, SyncError,
};

/// 传输侧失败分类。跨端口的 6 个变体与 `SyncError` 同名变体一一对应（`Display` 文本经
/// `SyncError` 逐字保留），`Unavailable` / `Transport` 是 S1 遗留、生产路径不再产生。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncTransportError {
    Unavailable(String),
    NotInitialized,
    Transport(String),
    Io(String),
    GitCli(String),
    GitFailed { code: i32, stderr: String },
    NoUpstreamConfigured,
    Other(String),
}

impl From<SyncError> for SyncTransportError {
    fn from(error: SyncError) -> Self {
        match error {
            SyncError::Io(message) => Self::Io(message),
            SyncError::GitCli(message) => Self::GitCli(message),
            SyncError::GitFailed { code, stderr } => Self::GitFailed { code, stderr },
            SyncError::NotInitialized => Self::NotInitialized,
            SyncError::NoUpstreamConfigured => Self::NoUpstreamConfigured,
            SyncError::Other(message) => Self::Other(message),
            other => Self::Other(other.to_string()),
        }
    }
}

impl From<SyncTransportError> for SyncError {
    fn from(error: SyncTransportError) -> Self {
        match error {
            SyncTransportError::Unavailable(message) => Self::GitCli(message),
            SyncTransportError::NotInitialized => Self::NotInitialized,
            SyncTransportError::Transport(message) => Self::Other(message),
            SyncTransportError::Io(message) => Self::Io(message),
            SyncTransportError::GitCli(message) => Self::GitCli(message),
            SyncTransportError::GitFailed { code, stderr } => Self::GitFailed { code, stderr },
            SyncTransportError::NoUpstreamConfigured => Self::NoUpstreamConfigured,
            SyncTransportError::Other(message) => Self::Other(message),
        }
    }
}

/// 远端状态快照。字段是内核判定「能否拉取 / 是否落后」所需的最小集合。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteState {
    pub upstream: Option<String>,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    pub fetched: bool,
}

/// 同步传输端口。只承载传输动作，同步状态机与冲突处理留内核。
pub trait SyncTransport: Send + Sync {
    fn pull(&self) -> Result<(), SyncTransportError>;
    fn finalize(&self, message: &str, force: bool) -> Result<(), SyncTransportError>;
    fn remote_status(&self, fetch: bool) -> Result<RemoteStatus, SyncTransportError>;
    fn is_initialized(&self) -> bool;
    fn has_remote(&self) -> Result<bool, SyncTransportError>;
    fn state(&self) -> Result<RepositoryState, SyncTransportError>;
    fn readyness(&self) -> Result<Readyness, SyncTransportError>;
    fn ls_remote(&self, url: &str) -> Result<usize, SyncTransportError>;
    fn remote_url(&self, remote: &str) -> Result<String, SyncTransportError>;
    fn remotes(&self) -> Result<Vec<String>, SyncTransportError>;
    fn set_remote(&self, remote: &str, url: &str) -> Result<(), SyncTransportError>;
    fn add_remote(&self, remote: &str, url: &str) -> Result<(), SyncTransportError>;
    fn remove_remote(&self, remote: &str) -> Result<(), SyncTransportError>;
    fn ensure_upstream(&self) -> Result<bool, SyncTransportError>;
    fn prepare(&self) -> Result<(), SyncTransportError>;
    fn log(&self, path: Option<&str>, limit: usize)
        -> Result<Vec<RawLogEntry>, SyncTransportError>;
    fn show_file(&self, reference: &str, path: &str) -> Result<String, SyncTransportError>;
    fn last_commit_info(
        &self,
        reference: Option<&str>,
        path: &str,
    ) -> Result<(String, i64), SyncTransportError>;
    fn detect_conflicts(&self) -> Result<Vec<ConflictFile>, SyncTransportError>;
    fn resolve_conflict_local(&self, path: &str) -> Result<(), SyncTransportError>;
    fn resolve_conflict_remote(&self, path: &str) -> Result<(), SyncTransportError>;
    fn init(&self) -> Result<(), SyncTransportError>;
    fn clone(&self, url: &str, quiet: bool) -> Result<(), SyncTransportError>;
    fn abort_state(&self) -> Result<RepositoryState, SyncTransportError>;
    fn reset_hard_all(&self) -> Result<(), SyncTransportError>;
    fn push(&self, force: bool) -> Result<(), SyncTransportError>;
    fn remote_state(&self, fetch: bool) -> Result<RemoteState, SyncTransportError>;
}
