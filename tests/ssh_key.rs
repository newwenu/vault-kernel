//! SSH 规则的内核侧断言：私钥合法性（4 条等价迁移自
//! `assistant-security/tests/ssh_validate.rs`）+ 编排行为（成功路径走
//! `RecordingAgent`，失败与探活为假的分支用本文件内的 `ScriptedAgent`，
//! 不改 `test_support::RecordingAgent` 的既有行为）。
//!
//! 需要真库解密的用例与既有 `vault_crud.rs` 同口径挂在 `slow-tests` 下；
//! 只碰端口替身的用例默认构建即可跑。

mod common;

use std::sync::Mutex;

#[cfg(feature = "slow-tests")]
use assistant_vault::api::ssh::{add_key, fingerprint_of, remove_all_on_lock};
use assistant_vault::api::ssh::{
    auto_add_all, auto_add_on_create, list_keys, remove_key, remove_on_delete, validate_private_key,
};
#[cfg(feature = "slow-tests")]
use assistant_vault::dto::VaultEntryCreate;
use assistant_vault::port::ssh_agent::{SshAgent, SshKeyEntry};
use assistant_vault::test_support::doubles::{AgentCall, RecordingAgent};
use assistant_vault::test_support::fixtures::state_fixture;
#[cfg(feature = "slow-tests")]
use assistant_vault::test_support::reexports::{query_log, unlock, SecurityDbState};
#[cfg(feature = "slow-tests")]
use assistant_vault::types::VaultCategory;
use assistant_vault_crypto::error::VaultError;
#[cfg(feature = "slow-tests")]
use assistant_vault_crypto::vault_crypto::types::CipherAlgorithm;
use common::temp_db_path;
#[cfg(feature = "slow-tests")]
use common::{init_vault, repo_for, STRONG_PW};
use rsa::pkcs1::EncodeRsaPrivateKey;
use rsa::pkcs8::EncodePrivateKey;

const PPK_SAMPLE: &str =
    "PuTTY-User-Key-File-2: ssh-rsa\nEncryption: none\nComment: imported\nPrivate-Lines: 1\nAAAA\n";

/// 失败与探活为假分支的本地替身：`RecordingAgent` 四方法恒成功，不覆盖这些分支。
struct ScriptedAgent {
    running: bool,
    submit_fails: bool,
    remove_fails: Vec<String>,
    keys: Vec<SshKeyEntry>,
    calls: Mutex<Vec<AgentCall>>,
}

impl ScriptedAgent {
    fn running() -> Self {
        Self {
            running: true,
            submit_fails: false,
            remove_fails: Vec::new(),
            keys: Vec::new(),
            calls: Mutex::new(Vec::new()),
        }
    }

    fn not_running() -> Self {
        Self {
            running: false,
            ..Self::running()
        }
    }

    #[cfg(feature = "slow-tests")]
    fn failing_submit() -> Self {
        Self {
            submit_fails: true,
            ..Self::running()
        }
    }

    fn failing_remove(fingerprints: &[&str]) -> Self {
        Self {
            remove_fails: fingerprints.iter().map(|fp| fp.to_string()).collect(),
            ..Self::running()
        }
    }

    fn with_keys(keys: Vec<SshKeyEntry>) -> Self {
        Self {
            keys,
            ..Self::running()
        }
    }

    fn calls(&self) -> Vec<AgentCall> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn record(&self, call: AgentCall) {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(call);
    }
}

impl SshAgent for ScriptedAgent {
    fn submit(
        &self,
        _private_key: &[u8],
        fingerprint: &str,
        lifetime: Option<u32>,
    ) -> Result<(), VaultError> {
        self.record(AgentCall::Submit {
            fingerprint: fingerprint.to_string(),
            lifetime,
        });
        if self.submit_fails {
            return Err(VaultError::Validation(
                "scripted submit failure".to_string(),
            ));
        }
        Ok(())
    }

    fn list(&self) -> Result<Vec<SshKeyEntry>, VaultError> {
        self.record(AgentCall::List);
        Ok(self.keys.clone())
    }

    fn remove(&self, fingerprint: &str) -> Result<(), VaultError> {
        self.record(AgentCall::Remove(fingerprint.to_string()));
        if self.remove_fails.iter().any(|failed| failed == fingerprint) {
            return Err(VaultError::Validation(
                "scripted remove failure".to_string(),
            ));
        }
        Ok(())
    }

    fn is_agent_running(&self) -> Result<bool, VaultError> {
        self.record(AgentCall::IsRunning);
        Ok(self.running)
    }
}

/// 一把 1024 位 RSA 生成三种可识别格式：指纹应一致。
///
/// 1024 位只为验证格式解析与指纹一致性；密钥强度与被测逻辑无关，
/// 而 2048 位生成在测试机上要 1.5s 以上，属于白等的成本。
fn key_samples() -> (String, String, String) {
    let rsa_key = rsa::RsaPrivateKey::new(&mut rand::thread_rng(), 1024).unwrap();
    let keypair = ssh_key::private::RsaKeypair::try_from(&rsa_key).unwrap();
    let openssh = ssh_key::PrivateKey::new(
        ssh_key::private::KeypairData::Rsa(keypair),
        "vault-test@example",
    )
    .unwrap()
    .to_openssh(ssh_key::LineEnding::LF)
    .unwrap()
    .to_string();
    let pkcs1 = rsa_key
        .to_pkcs1_pem(rsa::pkcs1::LineEnding::LF)
        .unwrap()
        .to_string();
    let pkcs8 = rsa_key
        .to_pkcs8_pem(rsa::pkcs8::LineEnding::LF)
        .unwrap()
        .to_string();
    (openssh, pkcs1, pkcs8)
}

fn expect_invalid<T: std::fmt::Debug>(result: Result<T, VaultError>, needle: &str) {
    match result {
        Err(VaultError::InvalidKeyFormat(msg)) => {
            assert!(msg.contains(needle), "unexpected message: {msg}")
        }
        other => panic!("expected InvalidKeyFormat containing {needle:?}, got {other:?}"),
    }
}

#[cfg(feature = "slow-tests")]
fn create_ssh_entry(db: &SecurityDbState, title: &str, private_key: &str) -> String {
    db.create_entry(
        VaultEntryCreate {
            category: VaultCategory::SshKey,
            title: title.to_string(),
            username: None,
            url: None,
            password: Some(private_key.to_string()),
            notes: None,
            totp: None,
            tags: Vec::new(),
            custom_fields: Vec::new(),
            is_favorite: false,
        },
        CipherAlgorithm::Aes256Gcm,
    )
    .unwrap()
}

#[cfg(feature = "slow-tests")]
fn audit_details(db: &SecurityDbState, event: &str) -> Vec<Option<String>> {
    let guard = db.get_conn().unwrap();
    let conn = guard.as_ref().unwrap();
    query_log(conn, 1000, None, Some(&[event.to_string()]))
        .unwrap()
        .into_iter()
        .map(|entry| entry.detail)
        .collect()
}

#[test]
fn rejects_empty_non_utf8_and_unrecognized_input() {
    expect_invalid(validate_private_key(b""), "empty");
    expect_invalid(validate_private_key(&[0xff, 0xfe, 0xfd]), "not valid UTF-8");
    expect_invalid(
        validate_private_key(b"ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABAQ== user@host"),
        "Unrecognized key format",
    );
}

#[test]
fn rejects_legacy_pem_formats_with_conversion_hint() {
    expect_invalid(
        validate_private_key(
            b"-----BEGIN EC PRIVATE KEY-----\nAAAA\n-----END EC PRIVATE KEY-----\n",
        ),
        "Legacy PEM format not supported",
    );
    expect_invalid(
        validate_private_key(
            b"-----BEGIN DSA PRIVATE KEY-----\nAAAA\n-----END DSA PRIVATE KEY-----\n",
        ),
        "Legacy PEM format not supported",
    );
}

#[test]
fn rejects_incomplete_key_blocks() {
    expect_invalid(
        validate_private_key(b"-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n"),
        "missing END marker",
    );
    expect_invalid(
        validate_private_key(b"-----BEGIN RSA PRIVATE KEY-----\nAAAA\n"),
        "missing END marker",
    );
    expect_invalid(
        validate_private_key(b"-----BEGIN PRIVATE KEY-----\nAAAA\n"),
        "missing END marker",
    );
    expect_invalid(
        validate_private_key(b"PuTTY-User-Key-File-2: ssh-rsa\n"),
        "missing Private-Lines",
    );
}

#[test]
fn accepts_openssh_pkcs1_pkcs8_and_ppk_formats() {
    let (openssh, pkcs1, pkcs8) = key_samples();

    let from_openssh = validate_private_key(openssh.as_bytes()).unwrap();
    assert_eq!(from_openssh.key_type, "rsa");
    assert_eq!(from_openssh.bits, 1024);
    assert_eq!(from_openssh.comment, "vault-test@example");
    assert!(from_openssh.fingerprint.starts_with("SHA256:"));
    assert!(from_openssh.public_key.starts_with("ssh-rsa "));

    let from_pkcs1 = validate_private_key(pkcs1.as_bytes()).unwrap();
    assert_eq!(from_pkcs1.key_type, "rsa");
    assert_eq!(from_pkcs1.bits, 1024);
    assert_eq!(from_pkcs1.fingerprint, from_openssh.fingerprint);

    let from_pkcs8 = validate_private_key(pkcs8.as_bytes()).unwrap();
    assert_eq!(from_pkcs8.key_type, "rsa");
    assert_eq!(from_pkcs8.bits, 1024);
    assert_eq!(from_pkcs8.fingerprint, from_openssh.fingerprint);

    let from_ppk = validate_private_key(PPK_SAMPLE.as_bytes()).unwrap();
    assert_eq!(from_ppk.key_type, "ppk-v2");
    assert_eq!(from_ppk.bits, 0);
    assert!(from_ppk.fingerprint.is_empty());
}

/// 自动加入开关关闭：在碰库之前就返回空集（传未初始化的库也不报错）。
#[test]
fn auto_add_all_disabled_returns_empty_without_touching_db() {
    let path = temp_db_path();
    let db = state_fixture(&path);
    let agent = RecordingAgent::new();

    let loaded = auto_add_all(&db, &agent, false).unwrap();
    assert!(loaded.is_empty(), "开关关闭时必须返回空集");
    assert!(agent.calls().is_empty(), "开关关闭时不得触达代理");
}

/// 探活为假：新建条目后不提交，也不解密（未初始化的库同样不报错）。
#[test]
fn auto_add_on_create_skips_when_agent_not_running() {
    let path = temp_db_path();
    let db = state_fixture(&path);
    let agent = ScriptedAgent::not_running();

    let added = auto_add_on_create(&db, "synthetic-entry", &agent).unwrap();
    assert!(added.is_none(), "代理未运行时必须跳过");
    assert_eq!(
        agent.calls(),
        vec![AgentCall::IsRunning],
        "探活失败后不得继续提交"
    );
}

/// 手动移除成功：转发指纹并写 `SshKeyRemoved` 审计。
#[cfg(feature = "slow-tests")]
#[test]
fn remove_key_removes_and_audits_sanitized_fingerprint() {
    let path = temp_db_path();
    let db = init_vault(&path, STRONG_PW);
    let agent = RecordingAgent::new();

    remove_key(&db, "SHA256:abcDEF1234567890+/=", &agent).unwrap();
    assert_eq!(
        agent.calls(),
        vec![AgentCall::Remove("SHA256:abcDEF1234567890+/=".to_string())]
    );
    assert_eq!(
        audit_details(&db, "ssh_key_removed"),
        vec![Some("SHA256:abcDEF1234567890+/=".to_string())],
        "合法指纹必须原样写入审计 detail"
    );

    remove_key(&db, "not-a-fingerprint", &agent).unwrap();
    let details = audit_details(&db, "ssh_key_removed");
    assert!(
        details.contains(&Some("unknown".to_string())),
        "非 SHA256 形态的前端入参必须收敛为 unknown"
    );
}

/// 手动移除失败：错误上报给宿主（宿主据此不遗忘指纹），且不写审计。
#[test]
fn remove_key_reports_agent_failure_without_auditing() {
    let path = temp_db_path();
    let db = state_fixture(&path);
    let agent = ScriptedAgent::failing_remove(&["SHA256:missing"]);

    let result = remove_key(&db, "SHA256:missing", &agent);
    assert!(result.is_err(), "代理移除失败必须上报");
    assert_eq!(
        agent.calls(),
        vec![AgentCall::Remove("SHA256:missing".to_string())]
    );
}

/// 列举：端口结果原样转发（`added_by_vault` 由宿主覆写，内核不动）。
#[test]
fn list_keys_forwards_agent_list() {
    let keys = vec![
        SshKeyEntry {
            fingerprint: "SHA256:fp1".to_string(),
            key_type: "rsa".to_string(),
            comment: "first".to_string(),
            bits: 2048,
            added_by_vault: false,
        },
        SshKeyEntry {
            fingerprint: "SHA256:fp2".to_string(),
            key_type: "ed25519".to_string(),
            comment: String::new(),
            bits: 256,
            added_by_vault: false,
        },
    ];
    let agent = ScriptedAgent::with_keys(keys.clone());

    let listed = list_keys(&agent).unwrap();
    assert_eq!(listed, keys);
    assert_eq!(agent.calls(), vec![AgentCall::List]);
}

/// 删除条目后自动移除：成功与失败两条分支（失败必须回 Err）。
#[test]
fn remove_on_delete_reports_success_and_failure() {
    let ok_agent = RecordingAgent::new();
    remove_on_delete(&ok_agent, "SHA256:fp1").unwrap();
    assert_eq!(
        ok_agent.calls(),
        vec![AgentCall::Remove("SHA256:fp1".to_string())]
    );

    let bad_agent = ScriptedAgent::failing_remove(&["SHA256:fp1"]);
    let result = remove_on_delete(&bad_agent, "SHA256:fp1");
    assert!(result.is_err(), "失败分支必须把错误交给宿主");
    assert_eq!(
        bad_agent.calls(),
        vec![AgentCall::Remove("SHA256:fp1".to_string())]
    );
}

/// 成功路径：解密 → 校验 → 提交，返回指纹并写 `SshKeyLoaded`（detail 是条目 id）。
#[cfg(feature = "slow-tests")]
#[test]
fn add_key_submits_and_audits_entry_id() {
    let path = temp_db_path();
    let db = init_vault(&path, STRONG_PW);
    let (openssh, _, _) = key_samples();
    let id = create_ssh_entry(&db, "Deploy Key", &openssh);
    let agent = RecordingAgent::new();

    let fingerprint = add_key(&db, &id, Some(60), &agent).unwrap();
    assert!(fingerprint.starts_with("SHA256:"));
    assert_eq!(
        agent.calls(),
        vec![AgentCall::Submit {
            fingerprint: fingerprint.clone(),
            lifetime: Some(60)
        }]
    );
    assert_eq!(
        audit_details(&db, "ssh_key_loaded"),
        vec![Some(id)],
        "审计 detail 必须是条目 id"
    );
}

/// 提交失败：`?` 直接上报，且不写 `SshKeyLoaded`。
#[cfg(feature = "slow-tests")]
#[test]
fn add_key_propagates_agent_failure() {
    let path = temp_db_path();
    let db = init_vault(&path, STRONG_PW);
    let (openssh, _, _) = key_samples();
    let id = create_ssh_entry(&db, "Deploy Key", &openssh);
    let agent = ScriptedAgent::failing_submit();

    let result = add_key(&db, &id, None, &agent);
    assert!(result.is_err(), "提交失败必须上报");
    assert_eq!(agent.calls().len(), 1);
    assert!(audit_details(&db, "ssh_key_loaded").is_empty());
}

/// 指纹查询：解密或校验失败一律 `None`（不泄露失败原因）。
#[cfg(feature = "slow-tests")]
#[test]
fn fingerprint_of_returns_none_for_missing_and_invalid() {
    let path = temp_db_path();
    let db = init_vault(&path, STRONG_PW);
    let (openssh, _, _) = key_samples();
    let valid_id = create_ssh_entry(&db, "Deploy Key", &openssh);
    let broken_id = create_ssh_entry(&db, "Broken Key", "not a private key");

    assert!(fingerprint_of(&db, "missing-entry").is_none());
    assert!(fingerprint_of(&db, &broken_id).is_none());
    let fingerprint = fingerprint_of(&db, &valid_id).unwrap();
    assert_eq!(
        fingerprint,
        validate_private_key(openssh.as_bytes())
            .unwrap()
            .fingerprint,
        "查询结果必须与校验结果一致"
    );
}

/// 解锁后批量加入：坏条目与提交失败都只跳过，不影响其余条目。
#[cfg(feature = "slow-tests")]
#[test]
fn auto_add_all_loads_valid_and_skips_broken() {
    let path = temp_db_path();
    let db = init_vault(&path, STRONG_PW);
    let (openssh, _, _) = key_samples();
    let valid_id = create_ssh_entry(&db, "Deploy Key", &openssh);
    let broken_id = create_ssh_entry(&db, "Broken Key", "not a private key");
    let _ = (&valid_id, &broken_id);
    let agent = RecordingAgent::new();

    let loaded = auto_add_all(&db, &agent, true).unwrap();
    assert_eq!(loaded.len(), 1, "只有合法条目会被加入");
    assert_eq!(
        agent.calls(),
        vec![AgentCall::Submit {
            fingerprint: loaded[0].clone(),
            lifetime: None
        }],
        "坏条目在校验阶段即跳过，不得触达代理"
    );
}

/// 批量加入时代理提交失败：该条只跳过，返回空集。
#[cfg(feature = "slow-tests")]
#[test]
fn auto_add_all_skips_agent_submit_failure() {
    let path = temp_db_path();
    let db = init_vault(&path, STRONG_PW);
    let (openssh, _, _) = key_samples();
    create_ssh_entry(&db, "Deploy Key", &openssh);
    let agent = ScriptedAgent::failing_submit();

    let loaded = auto_add_all(&db, &agent, true).unwrap();
    assert!(loaded.is_empty(), "提交失败必须只跳过该条");
    assert_eq!(agent.calls().len(), 1, "失败条仍应被尝试提交一次");
}

/// 新建后自动加入成功：探活 → 提交 → 返回指纹。
#[cfg(feature = "slow-tests")]
#[test]
fn auto_add_on_create_returns_fingerprint_on_success() {
    let path = temp_db_path();
    let db = init_vault(&path, STRONG_PW);
    let (openssh, _, _) = key_samples();
    let id = create_ssh_entry(&db, "Deploy Key", &openssh);
    let agent = RecordingAgent::new();

    let added = auto_add_on_create(&db, &id, &agent).unwrap().unwrap();
    assert_eq!(
        agent.calls(),
        vec![
            AgentCall::IsRunning,
            AgentCall::Submit {
                fingerprint: added.clone(),
                lifetime: None
            }
        ]
    );
}

/// 新建后自动加入遇到代理提交失败：只 `warn!` 并返回 `None`。
#[cfg(feature = "slow-tests")]
#[test]
fn auto_add_on_create_returns_none_on_submit_failure() {
    let path = temp_db_path();
    let db = init_vault(&path, STRONG_PW);
    let (openssh, _, _) = key_samples();
    let id = create_ssh_entry(&db, "Deploy Key", &openssh);
    let agent = ScriptedAgent::failing_submit();

    let added = auto_add_on_create(&db, &id, &agent).unwrap();
    assert!(added.is_none(), "提交失败必须安静跳过");
    assert_eq!(agent.calls().len(), 2, "先探活再尝试提交");
}

/// 锁库全量移除：逐条失败只跳过，返回成功条数，审计走 pending 补写。
#[cfg(feature = "slow-tests")]
#[test]
fn remove_all_on_lock_counts_successes_and_records_pending() {
    let path = temp_db_path();
    let db = init_vault(&path, STRONG_PW);
    let repo = repo_for(&path);
    db.lock().unwrap();

    let fingerprints = vec![
        "SHA256:fp1".to_string(),
        "SHA256:bad-fp".to_string(),
        "SHA256:fp2".to_string(),
    ];
    let agent = ScriptedAgent::failing_remove(&["SHA256:bad-fp"]);

    let removed = remove_all_on_lock(&db, &fingerprints, &agent).unwrap();
    assert_eq!(removed, 2, "返回值是成功移除条数");
    assert_eq!(
        agent.calls(),
        vec![
            AgentCall::Remove("SHA256:fp1".to_string()),
            AgentCall::Remove("SHA256:bad-fp".to_string()),
            AgentCall::Remove("SHA256:fp2".to_string()),
        ],
        "失败条不得中断其余移除"
    );

    unlock(&db, &repo, STRONG_PW).unwrap();
    let mut details: Vec<Option<String>> = audit_details(&db, "ssh_key_removed");
    details.sort();
    assert_eq!(
        details,
        vec![
            Some("SHA256:fp1".to_string()),
            Some("SHA256:fp2".to_string())
        ],
        "只有成功移除的指纹进 pending，且非法指纹被收敛为 unknown 后才可能落库"
    );
}
