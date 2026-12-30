use crate::conf_group::{ConfGroup, LoadPolicy};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 组级写路径的失败分类：`update_group` 的返回值由内核自持机制定义，经本门面转出，
/// 宿主不必依赖机制模块本身。
pub use crate::conf_group::UpdateError;

/// 上限 24 小时。
pub const MAX_AUTO_LOCK_MINUTES: u16 = 24 * 60;
/// 上限 10 分钟。
pub const MAX_CLIPBOARD_CLEAR_SECONDS: u16 = 600;

/// 内核配置根注入：宿主启动构造点紧随父仓根注入后以同一取值再装一次。
/// 内核不自算系统目录，也不反向依赖父仓配置机制；两处取值漂移由 canonical 落盘断言兜底。
pub fn install_conf_roots(data: impl Into<PathBuf>, conf: impl Into<PathBuf>) {
    crate::paths::install(crate::paths::Roots::new(data, conf));
}

fn default_true() -> bool {
    true
}

fn default_vault_auto_lock_minutes() -> u16 {
    5
}

fn default_vault_clipboard_clear_seconds() -> u16 {
    30
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VaultCipherAlgorithm {
    #[serde(rename = "aes256Gcm")]
    #[default]
    Aes256Gcm,
    #[serde(rename = "chacha20Poly1305")]
    Chacha20Poly1305,
}

impl VaultCipherAlgorithm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Aes256Gcm => "aes256Gcm",
            Self::Chacha20Poly1305 => "chacha20Poly1305",
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct VaultConf {
    #[serde(default = "default_vault_auto_lock_minutes")]
    pub vault_auto_lock_minutes: u16,
    #[serde(default = "default_true")]
    pub vault_lock_on_screen_lock: bool,
    #[serde(default = "default_vault_clipboard_clear_seconds")]
    pub vault_clipboard_clear_seconds: u16,
    #[serde(default)]
    pub vault_cipher_algorithm: VaultCipherAlgorithm,
    #[serde(default = "default_true")]
    pub vault_hibp_auto_audit: bool,
    #[serde(default)]
    pub vault_sync_remote_url: Option<String>,
    #[serde(default)]
    pub vault_ssh_auto_add: bool,
    #[serde(default = "default_true")]
    pub vault_ssh_use_pageant: bool,
    #[serde(default = "default_true")]
    pub vault_ssh_use_openssh_agent: bool,
    #[serde(default)]
    pub vault_ssh_auth_sock_override: String,
    #[serde(default)]
    pub vault_sync_last_at: Option<i64>,
    #[serde(default)]
    pub vault_sync_ssh_hosts: Vec<String>,
}

impl VaultConf {
    pub fn new() -> Self {
        Self {
            vault_auto_lock_minutes: 5,
            vault_lock_on_screen_lock: true,
            vault_clipboard_clear_seconds: 30,
            vault_cipher_algorithm: VaultCipherAlgorithm::Aes256Gcm,
            vault_hibp_auto_audit: true,
            vault_sync_remote_url: None,
            vault_ssh_auto_add: false,
            vault_ssh_use_pageant: true,
            vault_ssh_use_openssh_agent: true,
            vault_ssh_auth_sock_override: String::new(),
            vault_sync_last_at: None,
            vault_sync_ssh_hosts: Vec::new(),
        }
    }

    fn validate_auth_sock(&self) -> Result<(), String> {
        let raw = &self.vault_ssh_auth_sock_override;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        if raw.chars().any(|c| c.is_control()) {
            return Err("vault_ssh_auth_sock_override must not contain control characters".into());
        }
        if !Path::new(trimmed).is_absolute() {
            return Err(format!(
                "vault_ssh_auth_sock_override must be an absolute path, got {}",
                trimmed
            ));
        }
        Ok(())
    }

    fn validate_remote_url(&self) -> Result<(), String> {
        let Some(raw) = self.vault_sync_remote_url.as_deref() else {
            return Ok(());
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(
                "vault_sync_remote_url must not contain whitespace or control characters".into(),
            );
        }
        if is_supported_remote_url(trimmed) {
            return Ok(());
        }
        Err(format!(
            "vault_sync_remote_url has unsupported form: {} (expected http(s)://, ssh://, file://, user@host:path or an absolute local path)",
            trimmed
        ))
    }

    fn validate_ssh_hosts(&self) -> Result<(), String> {
        for host in &self.vault_sync_ssh_hosts {
            let trimmed = host.trim();
            if trimmed.is_empty() {
                return Err("vault_sync_ssh_hosts must not contain empty entries".into());
            }
            if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
                return Err(format!(
                    "vault_sync_ssh_hosts entry must be a bare host name, got {}",
                    trimmed
                ));
            }
            if trimmed.contains('@') || trimmed.contains("://") || trimmed.contains('/') {
                return Err(format!(
                    "vault_sync_ssh_hosts entry must be a bare host name, got {}",
                    trimmed
                ));
            }
        }
        Ok(())
    }

    /// 配置组短名：宿主侧注册 applier 只取这个值，不必引入 `ConfGroup` trait。
    pub const GROUP: &'static str = <Self as ConfGroup>::GROUP;

    /// 落盘文件名：与 [`ConfGroup::FILE_NAME`] 同一真源，宿主侧直接按它拼路径。
    pub const FILE_NAME: &'static str = <Self as ConfGroup>::FILE_NAME;

    /// 读-改-校验-写：语义与父仓同名函数一致，内部委托内核自持机制（锁覆盖整个读-改-写）。
    pub fn update_group<R>(
        mutate: impl FnOnce(&mut Self) -> Result<(R, bool), String>,
    ) -> Result<(Self, Self, R), UpdateError> {
        crate::conf_group::update_group::<Self, R>(mutate)
    }

    /// 补丁写回：语义与父仓同名函数一致，写回发生在返回之前。
    pub fn apply_patch(patch: serde_json::Value) -> Result<(Self, Self), String> {
        crate::conf_group::apply_patch::<Self>(patch)
    }
}

impl ConfGroup for VaultConf {
    const GROUP: &'static str = "vault";
    const LOG_TAG: &'static str = "VaultConf";
    const FILE_NAME: &'static str = "vault-config.json";
    const LOAD_POLICY: LoadPolicy = LoadPolicy::Strict;

    /// 首段必须等于分区首段（`SectionRegistry::register` 校验），故与分区其它落点同目录。
    /// 旧位置 `<config>/vault-config.json` 不迁移：留在盘上即视为未登记余量。
    fn get_conf_dir() -> Result<PathBuf, Box<dyn std::error::Error>> {
        let roots = crate::paths::require()?;
        Ok(roots.data().join(crate::storage_section::SEGMENT))
    }

    /// 历史布局：从同目录 `config.json` 接管 vault 字段；新位置下无此文件，首次启用即用默认值。
    fn adopt_legacy(vault_path: &Path) -> Option<Self> {
        let legacy_path = vault_path.parent()?.join("config.json");
        let contents = std::fs::read_to_string(legacy_path).ok()?;
        let value: serde_json::Value = serde_json::from_str(&contents).ok()?;
        serde_json::from_value(value).ok()
    }

    fn validate(&self) -> Result<(), String> {
        if self.vault_auto_lock_minutes > MAX_AUTO_LOCK_MINUTES {
            return Err(format!(
                "vault_auto_lock_minutes must be <= {} (0 disables auto-lock), got {}",
                MAX_AUTO_LOCK_MINUTES, self.vault_auto_lock_minutes
            ));
        }
        if self.vault_clipboard_clear_seconds > MAX_CLIPBOARD_CLEAR_SECONDS {
            return Err(format!(
                "vault_clipboard_clear_seconds must be <= {} (0 keeps clipboard), got {}",
                MAX_CLIPBOARD_CLEAR_SECONDS, self.vault_clipboard_clear_seconds
            ));
        }
        self.validate_auth_sock()?;
        self.validate_remote_url()?;
        self.validate_ssh_hosts()?;
        Ok(())
    }
}

crate::conf_group_shims!(VaultConf);

fn is_absolute_local_path(value: &str) -> bool {
    if value.starts_with('/') || value.starts_with("\\\\") {
        return true;
    }
    let bytes = value.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

fn is_scp_style_remote(value: &str) -> bool {
    let Some((left, path)) = value.split_once(':') else {
        return false;
    };
    if path.is_empty() {
        return false;
    }
    let Some((user, host)) = left.split_once('@') else {
        return false;
    };
    !user.is_empty() && !host.is_empty() && !host.contains('/') && !user.contains('/')
}

fn is_supported_remote_url(value: &str) -> bool {
    if is_absolute_local_path(value) || value.starts_with("file://") {
        return true;
    }
    for scheme in ["https://", "http://", "ssh://"] {
        if let Some(rest) = value.strip_prefix(scheme) {
            let authority = rest.split('/').next().unwrap_or("");
            let host = authority.rsplit('@').next().unwrap_or("");
            return !host.is_empty();
        }
    }
    is_scp_style_remote(value)
}

impl Default for VaultConf {
    fn default() -> Self {
        Self::new()
    }
}
