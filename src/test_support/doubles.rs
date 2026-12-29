use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, TimeZone, Utc};

use assistant_crypto::error::VaultError;

use crate::biometric::BiometricKeyStore;
use crate::conf::VaultConf;
use crate::port::biometric::BiometricGate;
use crate::port::clipboard::Clipboard;
use crate::port::clock::Clock;
use crate::port::conf::ConfStore;
use crate::port::roots::VaultRoots;
use crate::port::secret::SecretStore;
use crate::port::ssh_agent::{SshAgent, SshKeyEntry};
use crate::port::sync::{RemoteState, SyncTransport, SyncTransportError};
use crate::types::sync::{ConflictFile, RawLogEntry, Readyness, RemoteStatus, RepositoryState};
use crate::types::Millis;

const DB_FILE: &str = "security.db";

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 固定时钟：可设初值、可推进，使依赖时间的断言不依赖真实等待。
pub struct FixedClock {
    now: Mutex<DateTime<Utc>>,
}

impl FixedClock {
    pub fn new(at: DateTime<Utc>) -> Self {
        Self {
            now: Mutex::new(at),
        }
    }

    pub fn from_millis(millis: Millis) -> Self {
        Self::new(Utc.timestamp_millis_opt(millis).unwrap())
    }

    pub fn set(&self, at: DateTime<Utc>) {
        *lock(&self.now) = at;
    }

    pub fn advance_millis(&self, millis: i64) {
        let mut guard = lock(&self.now);
        *guard += chrono::Duration::milliseconds(millis);
    }
}

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        *lock(&self.now)
    }
}

/// 临时根：不建目录、不碰文件系统，路径由调用方给（测试侧用统一测试作用域产出）。
pub struct TempRoots {
    dir: PathBuf,
}

impl TempRoots {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn roots(&self) -> VaultRoots {
        VaultRoots::new(self.dir.join(DB_FILE))
    }
}

/// 内存配置：可给合法配置，也可强制返回校验失败，用来覆盖「配置坏」的分支。
pub struct MemoryConf {
    conf: VaultConf,
    invalid: Option<String>,
}

impl MemoryConf {
    pub fn new(conf: VaultConf) -> Self {
        Self {
            conf,
            invalid: None,
        }
    }

    pub fn default_conf() -> Self {
        Self::new(VaultConf::new())
    }

    pub fn invalid(message: &str) -> Self {
        Self {
            conf: VaultConf::new(),
            invalid: Some(message.to_string()),
        }
    }
}

impl ConfStore for MemoryConf {
    fn vault_conf(&self) -> Result<VaultConf, VaultError> {
        match &self.invalid {
            Some(message) => Err(VaultError::Validation(message.clone())),
            None => Ok(self.conf.clone()),
        }
    }
}

/// 密钥库故障形态：缺失与损坏必须可区分，否则三态判定无法被测。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretFailure {
    Missing,
    Corrupted,
}

fn failure_error(failure: SecretFailure, key_id: &str) -> VaultError {
    match failure {
        SecretFailure::Missing => VaultError::NotFound(format!("secret {key_id} is missing")),
        SecretFailure::Corrupted => {
            VaultError::EntryCorrupted(format!("secret {key_id} is corrupted"))
        }
    }
}

/// 内存密钥库：`get_key` 上可注入缺失 / 损坏，其余动作保持机械语义。
pub struct MemorySecretStore {
    keys: Mutex<BTreeMap<String, Vec<u8>>>,
    failure: Mutex<Option<SecretFailure>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self {
            keys: Mutex::new(BTreeMap::new()),
            failure: Mutex::new(None),
        }
    }

    pub fn failing(failure: SecretFailure) -> Self {
        let store = Self::new();
        *lock(&store.failure) = Some(failure);
        store
    }

    pub fn set_failure(&self, failure: Option<SecretFailure>) {
        *lock(&self.failure) = failure;
    }

    pub fn stored(&self, key_id: &str) -> Option<Vec<u8>> {
        lock(&self.keys).get(key_id).cloned()
    }
}

impl Default for MemorySecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretStore for MemorySecretStore {
    fn set_key(&self, key_id: &str, data: &[u8]) -> Result<(), VaultError> {
        lock(&self.keys).insert(key_id.to_string(), data.to_vec());
        Ok(())
    }

    fn get_key(&self, key_id: &str) -> Result<Vec<u8>, VaultError> {
        if let Some(failure) = *lock(&self.failure) {
            return Err(failure_error(failure, key_id));
        }
        lock(&self.keys)
            .get(key_id)
            .cloned()
            .ok_or_else(|| failure_error(SecretFailure::Missing, key_id))
    }

    fn delete_key(&self, key_id: &str) -> Result<(), VaultError> {
        lock(&self.keys).remove(key_id);
        Ok(())
    }

    fn has_key(&self, key_id: &str) -> Result<bool, VaultError> {
        Ok(lock(&self.keys).contains_key(key_id))
    }
}

/// 身份校验形态：通过 / 拒绝 / 不可用，三态各自独立。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateMode {
    Pass,
    Deny,
    Unavailable,
}

/// 假门：按模式返回确定结果，并记住凭据是否已注册，使「未注册就签名」可被断言。
///
/// 同时实现 `BiometricKeyStore`（复合面）：前 4 个方法委托到端口 impl，
/// 密钥存取用内存表——委托方向与生产侧一致（复合 → 端口，S6 规格 §6.3）。
pub struct FakeGate {
    mode: Mutex<GateMode>,
    credential: Mutex<bool>,
    keys: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl FakeGate {
    pub fn new(mode: GateMode) -> Self {
        Self {
            mode: Mutex::new(mode),
            credential: Mutex::new(false),
            keys: Mutex::new(BTreeMap::new()),
        }
    }

    pub fn set_mode(&self, mode: GateMode) {
        *lock(&self.mode) = mode;
    }

    pub fn credential_registered(&self) -> bool {
        *lock(&self.credential)
    }
}

impl BiometricGate for FakeGate {
    fn is_available(&self) -> Result<bool, VaultError> {
        Ok(!matches!(*lock(&self.mode), GateMode::Unavailable))
    }

    fn ensure_credential(&self, _key_id: &str) -> Result<(), VaultError> {
        match *lock(&self.mode) {
            GateMode::Pass => {
                *lock(&self.credential) = true;
                Ok(())
            }
            GateMode::Deny => Err(VaultError::BiometricCancelled),
            GateMode::Unavailable => Err(VaultError::BiometricUnavailable),
        }
    }

    fn request_signature(&self, key_id: &str) -> Result<Vec<u8>, VaultError> {
        match *lock(&self.mode) {
            GateMode::Pass => {
                if !self.credential_registered() {
                    return Err(VaultError::BiometricFailed(
                        "credential not registered".to_string(),
                    ));
                }
                Ok(format!("signature:{key_id}").into_bytes())
            }
            GateMode::Deny => Err(VaultError::BiometricCancelled),
            GateMode::Unavailable => Err(VaultError::BiometricUnavailable),
        }
    }

    fn acl_satisfied(&self) -> Result<bool, VaultError> {
        Ok(!matches!(*lock(&self.mode), GateMode::Unavailable))
    }
}

/// 复合面：与端口 impl 同址，前 4 个方法委托到端口，密钥存取用内存表。
///
/// 只为让装配层能注入 `Arc<dyn BiometricKeyStore>`（S6 规格 §6.3）；密码解锁不走此路径。
impl BiometricKeyStore for FakeGate {
    fn is_available(&self) -> Result<bool, VaultError> {
        <Self as BiometricGate>::is_available(self)
    }

    fn set_key(&self, key_id: &str, data: &[u8]) -> Result<(), VaultError> {
        lock(&self.keys).insert(key_id.to_string(), data.to_vec());
        Ok(())
    }

    fn get_key(&self, key_id: &str) -> Result<Vec<u8>, VaultError> {
        lock(&self.keys)
            .get(key_id)
            .cloned()
            .ok_or_else(|| VaultError::NotFound(format!("biometric key {key_id} is missing")))
    }

    fn delete_key(&self, key_id: &str) -> Result<(), VaultError> {
        lock(&self.keys).remove(key_id);
        Ok(())
    }

    fn has_key(&self, key_id: &str) -> Result<bool, VaultError> {
        Ok(lock(&self.keys).contains_key(key_id))
    }

    fn ensure_credential(&self, key_id: &str) -> Result<(), VaultError> {
        <Self as BiometricGate>::ensure_credential(self, key_id)
    }

    fn request_signature(&self, key_id: &str) -> Result<Vec<u8>, VaultError> {
        <Self as BiometricGate>::request_signature(self, key_id)
    }

    fn acl_satisfied(&self) -> Result<bool, VaultError> {
        <Self as BiometricGate>::acl_satisfied(self)
    }
}

/// 一次剪贴板调用。记录而非只留末态，是为了断言「写入后确实被清空」。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardCall {
    Read,
    Write(String),
    Clear,
}

pub struct RecordingClipboard {
    content: Mutex<Option<String>>,
    calls: Mutex<Vec<ClipboardCall>>,
}

impl RecordingClipboard {
    pub fn new() -> Self {
        Self {
            content: Mutex::new(None),
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn calls(&self) -> Vec<ClipboardCall> {
        lock(&self.calls).clone()
    }
}

impl Default for RecordingClipboard {
    fn default() -> Self {
        Self::new()
    }
}

impl Clipboard for RecordingClipboard {
    fn write(&self, text: &str) -> Result<(), VaultError> {
        *lock(&self.content) = Some(text.to_string());
        lock(&self.calls).push(ClipboardCall::Write(text.to_string()));
        Ok(())
    }

    fn clear(&self) -> Result<(), VaultError> {
        *lock(&self.content) = None;
        lock(&self.calls).push(ClipboardCall::Clear);
        Ok(())
    }

    fn read(&self) -> Result<Option<String>, VaultError> {
        lock(&self.calls).push(ClipboardCall::Read);
        Ok(lock(&self.content).clone())
    }
}

/// 一次代理调用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentCall {
    Submit {
        fingerprint: String,
        lifetime: Option<u32>,
    },
    List,
    Remove(String),
    IsRunning,
}

pub struct RecordingAgent {
    calls: Mutex<Vec<AgentCall>>,
}

impl RecordingAgent {
    pub fn new() -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn calls(&self) -> Vec<AgentCall> {
        lock(&self.calls).clone()
    }
}

impl Default for RecordingAgent {
    fn default() -> Self {
        Self::new()
    }
}

impl SshAgent for RecordingAgent {
    fn submit(
        &self,
        _private_key: &[u8],
        fingerprint: &str,
        lifetime: Option<u32>,
    ) -> Result<(), VaultError> {
        lock(&self.calls).push(AgentCall::Submit {
            fingerprint: fingerprint.to_string(),
            lifetime,
        });
        Ok(())
    }

    fn list(&self) -> Result<Vec<SshKeyEntry>, VaultError> {
        lock(&self.calls).push(AgentCall::List);
        Ok(Vec::new())
    }

    fn remove(&self, fingerprint: &str) -> Result<(), VaultError> {
        lock(&self.calls).push(AgentCall::Remove(fingerprint.to_string()));
        Ok(())
    }

    fn is_agent_running(&self) -> Result<bool, VaultError> {
        lock(&self.calls).push(AgentCall::IsRunning);
        Ok(true)
    }
}

/// 内存远端：可预置 upstream 与 ahead/behind，也可整体置为失败态。
///
/// `conflicts` / `prepare_failure` 是独立的「冲突态」通道：`failure` 会让所有方法
/// 返回 `Err`，`sync_now` 会走 `Err` 分支而非 `Conflict` 分支，故不复用它（S6 §7 PD7）。
pub struct InMemoryRemote {
    state: Mutex<RemoteState>,
    pulls: Mutex<usize>,
    pushes: Mutex<usize>,
    failure: Option<SyncTransportError>,
    conflicts: Vec<ConflictFile>,
    prepare_failure: Option<SyncTransportError>,
}

impl InMemoryRemote {
    pub fn new() -> Self {
        Self::with_state(RemoteState {
            upstream: None,
            ahead: None,
            behind: None,
            fetched: false,
        })
    }

    pub fn with_upstream(upstream: &str) -> Self {
        Self::with_state(RemoteState {
            upstream: Some(upstream.to_string()),
            ahead: Some(0),
            behind: Some(0),
            fetched: false,
        })
    }

    /// 冲突态：`prepare` 返回 `Err`、`detect_conflicts` 返回预置列表、
    /// `abort_state` 返回 `Merge`，使 `sync_now` 走到 `SyncResult::Conflict` 分支。
    pub fn with_conflicts(conflicts: Vec<ConflictFile>) -> Self {
        let mut remote = Self::with_state(RemoteState {
            upstream: Some("origin".to_string()),
            ahead: Some(0),
            behind: Some(0),
            fetched: false,
        });
        remote.conflicts = conflicts;
        remote.prepare_failure = Some(SyncTransportError::GitFailed {
            code: 1,
            stderr: "merge conflict".to_string(),
        });
        remote
    }

    pub fn failing(error: SyncTransportError) -> Self {
        Self {
            state: Mutex::new(RemoteState {
                upstream: None,
                ahead: None,
                behind: None,
                fetched: false,
            }),
            pulls: Mutex::new(0),
            pushes: Mutex::new(0),
            failure: Some(error),
            conflicts: Vec::new(),
            prepare_failure: None,
        }
    }

    fn with_state(state: RemoteState) -> Self {
        Self {
            state: Mutex::new(state),
            pulls: Mutex::new(0),
            pushes: Mutex::new(0),
            failure: None,
            conflicts: Vec::new(),
            prepare_failure: None,
        }
    }

    pub fn in_conflict(&self) -> bool {
        !self.conflicts.is_empty()
    }

    pub fn set_ahead_behind(&self, ahead: u32, behind: u32) {
        let mut state = lock(&self.state);
        state.ahead = Some(ahead);
        state.behind = Some(behind);
    }

    pub fn pull_count(&self) -> usize {
        *lock(&self.pulls)
    }

    pub fn push_count(&self) -> usize {
        *lock(&self.pushes)
    }
}

impl Default for InMemoryRemote {
    fn default() -> Self {
        Self::new()
    }
}

impl SyncTransport for InMemoryRemote {
    fn pull(&self) -> Result<(), SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        if lock(&self.state).upstream.is_none() {
            return Err(SyncTransportError::NotInitialized);
        }
        *lock(&self.pulls) += 1;
        Ok(())
    }

    fn push(&self, _force: bool) -> Result<(), SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        if lock(&self.state).upstream.is_none() {
            return Err(SyncTransportError::NotInitialized);
        }
        *lock(&self.pushes) += 1;
        Ok(())
    }

    fn remote_state(&self, fetch: bool) -> Result<RemoteState, SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        let mut state = lock(&self.state).clone();
        if fetch {
            state.fetched = true;
        }
        Ok(state)
    }

    fn finalize(&self, _message: &str, _force: bool) -> Result<(), SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        if lock(&self.state).upstream.is_none() {
            return Err(SyncTransportError::NotInitialized);
        }
        *lock(&self.pushes) += 1;
        Ok(())
    }

    fn remote_status(&self, fetch: bool) -> Result<RemoteStatus, SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        let state = lock(&self.state).clone();
        Ok(RemoteStatus {
            upstream: state.upstream.clone(),
            ahead: state.ahead,
            behind: state.behind,
            fetched: state.fetched || fetch,
            checked_at: 0,
            error_kind: None,
            error_detail: None,
        })
    }

    fn is_initialized(&self) -> bool {
        lock(&self.state).upstream.is_some()
    }

    fn has_remote(&self) -> Result<bool, SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        Ok(lock(&self.state).upstream.is_some())
    }

    fn state(&self) -> Result<RepositoryState, SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        if self.in_conflict() {
            return Ok(RepositoryState::Merge);
        }
        Ok(RepositoryState::Clean)
    }

    fn readyness(&self) -> Result<Readyness, SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        if lock(&self.state).upstream.is_some() {
            Ok(Readyness::Ready)
        } else {
            Ok(Readyness::NoRemote)
        }
    }

    fn ls_remote(&self, _url: &str) -> Result<usize, SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        Ok(1)
    }

    fn remote_url(&self, _remote: &str) -> Result<String, SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        lock(&self.state)
            .upstream
            .clone()
            .ok_or(SyncTransportError::NotInitialized)
    }

    fn remotes(&self) -> Result<Vec<String>, SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        Ok(Vec::new())
    }

    fn set_remote(&self, _remote: &str, url: &str) -> Result<(), SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        lock(&self.state).upstream = Some(url.to_string());
        Ok(())
    }

    fn add_remote(&self, _remote: &str, url: &str) -> Result<(), SyncTransportError> {
        self.set_remote(_remote, url)
    }

    fn remove_remote(&self, _remote: &str) -> Result<(), SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        lock(&self.state).upstream = None;
        Ok(())
    }

    fn ensure_upstream(&self) -> Result<bool, SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        Ok(lock(&self.state).upstream.is_some())
    }

    fn prepare(&self) -> Result<(), SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        if let Some(error) = &self.prepare_failure {
            return Err(error.clone());
        }
        Ok(())
    }

    fn log(
        &self,
        _path: Option<&str>,
        _limit: usize,
    ) -> Result<Vec<RawLogEntry>, SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        Ok(Vec::new())
    }

    fn show_file(&self, _reference: &str, _path: &str) -> Result<String, SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        Ok(String::new())
    }

    fn last_commit_info(
        &self,
        _reference: Option<&str>,
        _path: &str,
    ) -> Result<(String, i64), SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        Ok((String::new(), 0))
    }

    fn detect_conflicts(&self) -> Result<Vec<ConflictFile>, SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        Ok(self.conflicts.clone())
    }

    fn resolve_conflict_local(&self, _path: &str) -> Result<(), SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        Ok(())
    }

    fn resolve_conflict_remote(&self, _path: &str) -> Result<(), SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        Ok(())
    }

    fn init(&self) -> Result<(), SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        Ok(())
    }

    fn clone(&self, url: &str, _quiet: bool) -> Result<(), SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        lock(&self.state).upstream = Some(url.to_string());
        Ok(())
    }

    fn abort_state(&self) -> Result<RepositoryState, SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        if self.in_conflict() {
            return Ok(RepositoryState::Merge);
        }
        Ok(RepositoryState::Clean)
    }

    fn reset_hard_all(&self) -> Result<(), SyncTransportError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        Ok(())
    }
}
