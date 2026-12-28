/// 传输侧失败分类。只区分「后端不可用 / 尚未初始化 / 传输动作失败」，
/// 冲突与版本判定属内核状态机，不在此处表达。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncTransportError {
    Unavailable(String),
    NotInitialized,
    Transport(String),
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
    fn push(&self, force: bool) -> Result<(), SyncTransportError>;
    fn remote_state(&self, fetch: bool) -> Result<RemoteState, SyncTransportError>;
}
