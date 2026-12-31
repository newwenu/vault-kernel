// 平台 crate 自测：只断言类型关系与构造。
//
// 三向强制转换证明「同一后端类型恰好实现三份 impl」；工厂用例证明宿主拿到的
// 是 `Box<dyn BiometricKeyStore>` 且 `is_available()` 可调用。本用例不读写真实
// 密钥链，`is_available()` 只走只读探测路径。S4 追加两条同范式断言：剪贴板
// 后端的 `&dyn Clipboard` 转换与 SSH 桥工厂的 `Box<dyn SshAgent>` 构造，
// 同样不写 `write` / `read` / `clear` / `submit` / `remove` / `list`（会触碰真实剪贴板与 agent）。

use assistant_vault::api::storage::BiometricKeyStore;
use assistant_vault::port::biometric::BiometricGate;
use assistant_vault::port::clipboard::Clipboard;
use assistant_vault::port::secret::SecretStore;
use assistant_vault::port::ssh_agent::SshAgent;
use assistant_vault::types::VaultError;
use assistant_vault_platform::clipboard::ArboardBackend;
use assistant_vault_platform::create_key_store;
use assistant_vault_platform::ssh_agent::create_agent_bridge;
use assistant_vault_platform::PlatformKeyStore;

#[test]
fn platform_key_store_coerces_to_three_traits() {
    let store = PlatformKeyStore;

    let _: &dyn SecretStore = &store;
    let _: &dyn BiometricGate = &store;
    let _: &dyn BiometricKeyStore = &store;
}

#[test]
fn create_key_store_returns_boxed_biometric_key_store() {
    let store: Box<dyn BiometricKeyStore> = create_key_store();

    let available: Result<bool, VaultError> = store.is_available();
    assert!(
        matches!(available, Ok(_) | Err(_)),
        "is_available 必须返回 Result 且不 panic"
    );
}

#[test]
fn arboard_backend_coerces_to_clipboard_port() {
    let _: &dyn Clipboard = &ArboardBackend;
}

#[test]
fn create_agent_bridge_returns_boxed_ssh_agent() {
    let bridge: Box<dyn SshAgent> = create_agent_bridge(false, None);

    let running: Result<bool, VaultError> = bridge.is_agent_running();
    assert!(
        matches!(running, Ok(_) | Err(_)),
        "is_agent_running 必须返回 Result 且不 panic"
    );
}
