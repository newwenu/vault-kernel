//! 端口目录：内核与外部环境之间的唯一契约面。
//!
//! 本模块只承载能力声明、错误分类与目录表，不放任何实现（设计 §7.5）。
//! 每个 trait 端口一个文件；`VaultRoots` 是构造参数型值对象，不是可替换接口。

pub mod biometric;
pub mod clipboard;
pub mod clock;
pub mod conf;
pub mod roots;
pub mod secret;
pub mod ssh_agent;
pub mod sync;

/// 目录行的形态。闭集，使门禁能按形态分支判定而不靠描述字符串匹配。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortKind {
    Trait,
    ValueObject,
    None,
}

/// 端口目录的一行。
///
/// 七列指 `kind` / `contract` / `capabilities` / `error` / `double` / `production` / `consumers`，
/// 门禁要求九行齐全且七列非空；`none_reason` 只在 `kind == None` 时要求非空。
pub struct PortSpec {
    pub index: u8,
    pub name: &'static str,
    pub kind: PortKind,
    pub contract: &'static str,
    pub capabilities: &'static [&'static str],
    pub error: &'static str,
    pub double: &'static str,
    pub production: &'static str,
    pub consumers: &'static str,
    pub none_reason: &'static str,
}

/// 端口目录九行。能力集只增不删（INV2），后续批次只加方法、不改签名。
pub const PORTS: &[PortSpec] = &[
    PortSpec {
        index: 1,
        name: "Clock",
        kind: PortKind::Trait,
        contract: "port::clock::Clock",
        capabilities: &["now", "now_millis"],
        error: "无（时钟不失败）",
        double: "FixedClock",
        production: "clock::SystemClock（内核内，纯库无平台依赖）",
        consumers: "S1/SB3：state / rekey / entries / lifecycle / history",
        none_reason: "",
    },
    PortSpec {
        index: 2,
        name: "Roots",
        kind: PortKind::ValueObject,
        contract: "port::roots::VaultRoots",
        capabilities: &["db_path", "backups_dir", "audit_dir"],
        error: "无",
        double: "TempRoots",
        production: "装配层构造",
        consumers: "S1/SB3：SecurityDbState 构造",
        none_reason: "",
    },
    PortSpec {
        index: 3,
        name: "ConfStore",
        kind: PortKind::Trait,
        contract: "port::conf::ConfStore",
        capabilities: &["vault_conf"],
        error: "VaultError::Validation",
        double: "MemoryConf",
        production: "VaultConfStore（内核内，conf_store.rs）",
        consumers: "S4：api::clipboard::clear_secs",
        none_reason: "",
    },
    PortSpec {
        index: 4,
        name: "SecretStore",
        kind: PortKind::Trait,
        contract: "port::secret::SecretStore",
        capabilities: &[
            "set_key",
            "get_key",
            "delete_key",
            "has_key",
            "set_key_unprotected",
        ],
        error: "VaultError（含 BiometricUnavailable）",
        double: "MemorySecretStore",
        production: "assistant-vault-platform（windows / macos / linux 三支按 target 段择一）",
        consumers: "S2",
        none_reason: "",
    },
    PortSpec {
        index: 5,
        name: "BiometricGate",
        kind: PortKind::Trait,
        contract: "port::biometric::BiometricGate",
        capabilities: &[
            "is_available",
            "ensure_credential",
            "request_signature",
            "acl_satisfied",
        ],
        error: "VaultError（三态不可压成两态）",
        double: "FakeGate",
        production: "assistant-vault-platform（windows / macos / linux 三支按 target 段择一）",
        consumers: "S2",
        none_reason: "",
    },
    PortSpec {
        index: 6,
        name: "Clipboard",
        kind: PortKind::Trait,
        contract: "port::clipboard::Clipboard",
        capabilities: &["read", "write", "clear"],
        error: "VaultError::Clipboard",
        double: "RecordingClipboard",
        production: "assistant-vault-platform::clipboard",
        consumers: "S4",
        none_reason: "",
    },
    PortSpec {
        index: 7,
        name: "SshAgent",
        kind: PortKind::Trait,
        contract: "port::ssh_agent::SshAgent",
        capabilities: &["submit", "list", "remove", "is_agent_running"],
        error: "VaultError::Other",
        double: "RecordingAgent",
        production: "assistant-vault-platform::ssh_agent",
        consumers: "S4",
        none_reason: "",
    },
    PortSpec {
        index: 8,
        name: "SyncTransport",
        kind: PortKind::Trait,
        contract: "port::sync::SyncTransport",
        capabilities: &[
            "pull",
            "finalize",
            "remote_status",
            "is_initialized",
            "has_remote",
            "state",
            "readyness",
            "ls_remote",
            "remote_url",
            "remotes",
            "set_remote",
            "add_remote",
            "remove_remote",
            "ensure_upstream",
            "prepare",
            "log",
            "show_file",
            "last_commit_info",
            "detect_conflicts",
            "resolve_conflict_local",
            "resolve_conflict_remote",
            "init",
            "clone",
            "abort_state",
            "reset_hard_all",
            "push",
            "remote_state",
        ],
        error: "SyncTransportError",
        double: "InMemoryRemote",
        production: "assistant-sync 适配器",
        consumers: "S3",
        none_reason: "",
    },
    PortSpec {
        index: 9,
        name: "AuditSink",
        kind: PortKind::None,
        contract: "—（登记 U2）",
        capabilities: &["—（不建端口）"],
        error: "—",
        double: "—（内存 db 即观测面）",
        production: "直写自有库",
        consumers: "—",
        none_reason: "审计写入是领域写自有库、无环境接触；时间由 Clock 供给，不另立通道（U2）",
    },
];
