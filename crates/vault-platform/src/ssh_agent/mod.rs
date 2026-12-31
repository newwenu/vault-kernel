//! ssh-agent 端口实现（S4 从 `assistant-security::ssh_agent` 迁入）。
//!
//! 三支桥（Pageant / OpenSSH Agent / Unix ssh-add）的既有实现逐字迁移，trait 换成内核
//! 端口 `SshAgent`，方法名 `add_key` / `remove_key` / `list_keys` → `submit` / `remove` /
//! `list`（`is_agent_running` 同名），键信息类型换成契约面 `SshKeyEntry`
//! （`added_by_vault` 恒 `false`，由宿主覆写）。具体桥类型不外露，宿主只经工厂取
//! `Box<dyn SshAgent>`。

use assistant_vault::port::ssh_agent::SshAgent;
use assistant_vault::types::VaultError;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod unix;

#[cfg(target_os = "windows")]
mod windows;

pub fn create_agent_bridge(
    use_pageant: bool,
    auth_sock_override: Option<String>,
) -> Box<dyn SshAgent> {
    #[cfg(target_os = "windows")]
    {
        let _ = auth_sock_override;
        if use_pageant {
            log::debug!("SSH agent bridge: Pageant");
            return Box::new(windows::PageantBridge);
        }
        log::debug!("SSH agent bridge: OpenSSH Agent");
        Box::new(windows::OpenSshAgentBridge)
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let _ = use_pageant;
        log::debug!("SSH agent bridge: Unix ssh-add");
        Box::new(unix::UnixSshAgentBridge { auth_sock_override })
    }
}

fn run_ssh_add(
    args: &[&str],
    auth_sock_override: Option<&str>,
) -> Result<std::process::Output, VaultError> {
    let ssh_add = find_ssh_add_binary()?;
    let mut cmd = std::process::Command::new(&ssh_add);
    cmd.args(args);
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    inject_ssh_auth_sock(&mut cmd, auth_sock_override);
    #[cfg(target_os = "windows")]
    let _ = auth_sock_override;
    cmd.output()
        .map_err(|e| VaultError::Other(format!("ssh-add execution failed: {}", e)))
}

fn find_ssh_add_binary() -> Result<String, VaultError> {
    if cfg!(target_os = "windows") {
        let candidates = [
            std::env::var("GIT_INSTALL_ROOT")
                .map(|root| format!("{}\\usr\\bin\\ssh-add.exe", root)),
            Ok("C:\\Program Files\\Git\\usr\\bin\\ssh-add.exe".to_string()),
            Ok("C:\\Program Files (x86)\\Git\\usr\\bin\\ssh-add.exe".to_string()),
        ];
        for path in candidates.into_iter().flatten() {
            if std::path::Path::new(&path).exists() {
                return Ok(path);
            }
        }
        Err(VaultError::Other(
            "ssh-add not found: install Git for Windows".to_string(),
        ))
    } else {
        Ok("ssh-add".to_string())
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn inject_ssh_auth_sock(cmd: &mut std::process::Command, override_path: Option<&str>) {
    if let Some(path) = override_path {
        cmd.env("SSH_AUTH_SOCK", path);
    }
}
