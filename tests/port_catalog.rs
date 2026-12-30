// 断言依赖测试支撑面（替身与构造器），故与 `test-support` 特性同门控；
// manifest 同步声明 `required-features`，避免无特性构建时静默 0 用例。
#![cfg(feature = "test-support")]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use assistant_vault::port::biometric::BiometricGate;
use assistant_vault::port::clipboard::Clipboard;
use assistant_vault::port::clock::Clock;
use assistant_vault::port::conf::ConfStore;
use assistant_vault::port::roots::VaultRoots;
use assistant_vault::port::secret::SecretStore;
use assistant_vault::port::ssh_agent::SshAgent;
use assistant_vault::port::sync::SyncTransport;
use assistant_vault::port::{PortKind, PortSpec, PORTS};
use assistant_vault::test_support::doubles::{
    AgentCall, ClipboardCall, FakeGate, FixedClock, GateMode, InMemoryRemote, MemoryConf,
    MemorySecretStore, RecordingAgent, RecordingClipboard, SecretFailure, TempRoots,
};

fn crate_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn collect_rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn relative_to(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// 合成绝对路径：不触碰真实文件系统，只用来验证目录派生规则。
fn synthetic_abs_root() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(r"C:\synthetic-vault")
    } else {
        PathBuf::from("/synthetic-vault")
    }
}

#[test]
fn catalog_has_nine_rows_with_seven_filled_columns() {
    assert_eq!(PORTS.len(), 9, "端口目录必须恰好九行");
    for (offset, spec) in PORTS.iter().enumerate() {
        assert_eq!(
            usize::from(spec.index),
            offset + 1,
            "第 {} 行行号不连续：{}",
            offset + 1,
            spec.name
        );
        for (label, value) in [
            ("contract", spec.contract),
            ("error", spec.error),
            ("double", spec.double),
            ("production", spec.production),
            ("consumers", spec.consumers),
        ] {
            assert!(
                !value.trim().is_empty(),
                "{} 行 {} 列为空（七列必须非空）",
                spec.name,
                label
            );
        }
        assert!(
            !spec.capabilities.is_empty()
                && spec.capabilities.iter().all(|item| !item.trim().is_empty()),
            "{} 行 capabilities 列必须非空",
            spec.name
        );
        if spec.kind == PortKind::None {
            assert!(
                !spec.none_reason.trim().is_empty(),
                "{} 行不建端口但未写明理由",
                spec.name
            );
        } else {
            assert!(
                spec.none_reason.trim().is_empty(),
                "{} 行是端口行，不应带不建端口的理由",
                spec.name
            );
        }
    }

    let trait_rows = PORTS.iter().filter(|s| s.kind == PortKind::Trait).count();
    let value_object_rows = PORTS
        .iter()
        .filter(|s| s.kind == PortKind::ValueObject)
        .count();
    let none_rows = PORTS.iter().filter(|s| s.kind == PortKind::None).count();
    assert_eq!(trait_rows, 7, "trait 端口应七行");
    assert_eq!(value_object_rows, 1, "值对象端口应一行");
    assert_eq!(none_rows, 1, "不建端口应一行");
}

#[test]
fn trait_rows_construct_dyn_doubles() {
    let declared: BTreeSet<&str> = PORTS
        .iter()
        .filter(|s| s.kind == PortKind::Trait)
        .map(|s| s.double)
        .collect();
    let built: BTreeSet<&str> = [
        "FixedClock",
        "MemoryConf",
        "MemorySecretStore",
        "FakeGate",
        "RecordingClipboard",
        "RecordingAgent",
        "InMemoryRemote",
    ]
    .into_iter()
    .collect();
    assert_eq!(declared, built, "目录登记的替身与可构造替身必须一一对应");

    let clock: Arc<dyn Clock> = Arc::new(FixedClock::from_millis(1_700_000_000_000));
    assert_eq!(clock.now_millis(), 1_700_000_000_000);

    let conf: Arc<dyn ConfStore> = Arc::new(MemoryConf::default_conf());
    assert!(conf.vault_conf().is_ok());
    let bad_conf: Arc<dyn ConfStore> = Arc::new(MemoryConf::invalid("synthetic broken conf"));
    assert!(bad_conf.vault_conf().is_err());

    let secret: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
    secret.set_key("synthetic-key", b"synthetic").unwrap();
    assert!(secret.has_key("synthetic-key").unwrap());
    assert_eq!(secret.get_key("synthetic-key").unwrap(), b"synthetic");
    secret
        .set_key_unprotected("synthetic-plain", b"plain")
        .unwrap();
    secret.delete_key("synthetic-key").unwrap();
    assert!(!secret.has_key("synthetic-key").unwrap());
    let missing: Arc<dyn SecretStore> =
        Arc::new(MemorySecretStore::failing(SecretFailure::Missing));
    assert!(missing.get_key("synthetic-key").is_err());
    let corrupted: Arc<dyn SecretStore> =
        Arc::new(MemorySecretStore::failing(SecretFailure::Corrupted));
    assert!(corrupted.get_key("synthetic-key").is_err());

    let gate: Arc<dyn BiometricGate> = Arc::new(FakeGate::new(GateMode::Pass));
    assert!(gate.is_available().unwrap());
    gate.ensure_credential("synthetic-key").unwrap();
    assert!(gate.request_signature("synthetic-key").is_ok());
    assert!(gate.acl_satisfied().unwrap());
    let denied: Arc<dyn BiometricGate> = Arc::new(FakeGate::new(GateMode::Deny));
    assert!(denied.ensure_credential("synthetic-key").is_err());
    let unavailable: Arc<dyn BiometricGate> = Arc::new(FakeGate::new(GateMode::Unavailable));
    assert!(!unavailable.is_available().unwrap());

    let clipboard_double = Arc::new(RecordingClipboard::new());
    let clipboard: Arc<dyn Clipboard> = clipboard_double.clone();
    assert!(
        clipboard.read().unwrap().is_none(),
        "空剪贴板的读端口必须返回 None"
    );
    clipboard.write("synthetic-secret").unwrap();
    clipboard.clear().unwrap();
    assert_eq!(
        clipboard_double.calls(),
        vec![
            ClipboardCall::Read,
            ClipboardCall::Write("synthetic-secret".to_string()),
            ClipboardCall::Clear
        ]
    );

    let agent_double = Arc::new(RecordingAgent::new());
    let agent: Arc<dyn SshAgent> = agent_double.clone();
    agent
        .submit(b"synthetic-private-key", "SHA256:synthetic", Some(60))
        .unwrap();
    assert!(agent.list().unwrap().is_empty());
    agent.remove("SHA256:synthetic").unwrap();
    assert!(agent.is_agent_running().unwrap());
    assert_eq!(
        agent_double.calls(),
        vec![
            AgentCall::Submit {
                fingerprint: "SHA256:synthetic".to_string(),
                lifetime: Some(60)
            },
            AgentCall::List,
            AgentCall::Remove("SHA256:synthetic".to_string()),
            AgentCall::IsRunning
        ]
    );

    let sync: Arc<dyn SyncTransport> = Arc::new(InMemoryRemote::with_upstream("origin"));
    sync.pull().unwrap();
    sync.push(false).unwrap();
    assert!(sync.remote_state(true).unwrap().fetched);
    let uninitialized: Arc<dyn SyncTransport> = Arc::new(InMemoryRemote::new());
    assert!(uninitialized.pull().is_err(), "无 upstream 时不得静默成功");
}

#[test]
fn value_object_row_derives_dirs_without_touching_fs() {
    let row = PORTS
        .iter()
        .find(|s| s.kind == PortKind::ValueObject)
        .expect("值对象端口行缺失");
    assert_eq!(row.name, "Roots");
    assert_eq!(row.double, "TempRoots");

    let root = synthetic_abs_root();
    let temp = TempRoots::new(root.clone());
    let roots = temp.roots();
    assert_eq!(roots.db_path(), root.join("security.db").as_path());
    assert_eq!(roots.backups_dir().unwrap(), root.join("backups"));
    assert_eq!(roots.audit_dir().unwrap(), root.join("audit"));
    assert_eq!(roots, VaultRoots::new(root.join("security.db")));

    let relative = VaultRoots::new("relative/security.db");
    assert!(
        relative.backups_dir().is_err(),
        "相对路径不得派生目录，否则会落到进程 cwd"
    );
}

/// A6：`test_support` 只能以门控形态出现在 `lib.rs`，生产构建（无 `test-support`）不得暴露其符号。
#[test]
fn test_support_is_gated_by_the_fixture_feature() {
    let path = crate_root().join("src").join("lib.rs");
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("读取 {} 失败: {}", path.display(), e));
    let lines: Vec<&str> = text.lines().collect();
    let declaration = lines
        .iter()
        .position(|line| line.trim() == "pub mod test_support;")
        .expect("lib.rs 必须声明 `pub mod test_support;`");
    let gate = lines
        .get(declaration.wrapping_sub(1))
        .map(|line| line.trim())
        .unwrap_or_default();
    assert_eq!(
        gate, "#[cfg(any(test, feature = \"test-support\"))]",
        "`test_support` 必须紧跟特性门控，否则生产构建会带出测试支撑面符号"
    );
    let occurrences = lines
        .iter()
        .filter(|line| line.contains("test_support"))
        .count();
    assert_eq!(
        occurrences, 1,
        "`test_support` 只能有一处声明，多出的一处即绕开门控的第二个入口"
    );
}

/// 契约路径 `port::<file>::<Symbol>` 的第二段即端口文件名；不建端口的行没有文件。
fn file_stem(spec: &PortSpec) -> Option<&'static str> {
    let mut parts = spec.contract.split("::");
    parts.next()?;
    parts.next()
}

#[test]
fn port_files_match_catalog_rows() {
    let dir = crate_root().join("src").join("port");
    let actual: BTreeSet<String> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("读取 {} 失败: {}", dir.display(), e))
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let stem = path.file_stem()?.to_str()?.to_string();
            (path.extension()?.to_str()? == "rs" && stem != "mod").then_some(stem)
        })
        .collect();
    let expected: BTreeSet<String> = PORTS
        .iter()
        .filter(|spec| spec.kind != PortKind::None)
        .filter_map(|spec| file_stem(spec).map(str::to_string))
        .collect();

    assert_eq!(
        actual, expected,
        "src/port 下的端口文件必须与目录表端口行一一对应（不建端口的行不应有文件）"
    );
    assert_eq!(actual.len(), 8, "端口文件应为七 trait + 一值对象");
}

#[test]
fn kernel_sources_have_no_platform_crate_reference() {
    let src = crate_root().join("src");
    let mut files = Vec::new();
    collect_rust_files(&src, &mut files);
    assert!(
        files.len() > 40,
        "扫描仅命中 {} 个源文件，内核源码路径解析可能已失效",
        files.len()
    );

    let mut violations = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file)
            .unwrap_or_else(|e| panic!("读取 {} 失败: {}", file.display(), e));
        let rel = relative_to(file, &src);
        let haystack = strip_std_windows_paths(&text);
        for token in PLATFORM_TOKENS {
            if haystack.contains(token) {
                violations.push(format!("{}: {}", rel, token));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "内核源码出现平台 crate 引用（闭包有、源码须零引用）：\n{}",
        violations.join("\n")
    );
}

#[test]
fn time_source_is_confined_to_system_clock() {
    let src = crate_root().join("src");
    let mut files = Vec::new();
    collect_rust_files(&src, &mut files);
    assert!(
        files.len() > 40,
        "扫描仅命中 {} 个源文件，路径解析可能已失效",
        files.len()
    );

    let mut violations = Vec::new();
    let mut direct_time_files = BTreeSet::new();
    let mut free_fn_sites = BTreeSet::new();
    for file in &files {
        let text = fs::read_to_string(file)
            .unwrap_or_else(|e| panic!("读取 {} 失败: {}", file.display(), e));
        let rel = relative_to(file, &src);
        if rel == "clock.rs" {
            continue;
        }
        for token in ["SystemTime::now", "Local::now"] {
            if text.contains(token) {
                violations.push(format!("{}: {}", rel, token));
            }
        }
        if text.matches("Utc::now()").count() > 0 {
            direct_time_files.insert(rel.clone());
        }
        if text.contains("fn now_millis()") {
            free_fn_sites.insert(rel.clone());
        }
    }
    assert!(
        direct_time_files.is_empty(),
        "内核只允许 src/clock.rs 出现 Utc::now()，其余文件须经 SecurityDbState::now_millis() 取时：{:?}",
        direct_time_files
    );
    assert!(
        free_fn_sites.is_empty(),
        "now_millis 自由函数必须清零（只允许 SecurityDbState::now_millis 方法）：{:?}",
        free_fn_sites
    );
    assert!(
        violations.is_empty(),
        "取时通道越界：\n{}",
        violations.join("\n")
    );
}

/// A1（S4 PB1）：Clipboard 能力集逐项断言，顺序与 `port::clipboard::Clipboard` 声明一致。
#[test]
fn clipboard_row_declares_read_write_clear_capabilities() {
    let row = PORTS
        .iter()
        .find(|spec| spec.name == "Clipboard")
        .expect("Clipboard 行缺失");
    let expected: &[&str] = &["read", "write", "clear"];
    assert_eq!(
        row.capabilities, expected,
        "Clipboard 能力集必须为 read / write / clear（`read` 前置），只增不删"
    );
}

/// A4 / A5（S4 PB3）：第 6、7 行的 `production` 指向平台 crate 模块路径，阶段标记已摘除。
#[test]
fn clipboard_and_ssh_agent_rows_point_at_the_platform_crate() {
    for name in ["Clipboard", "SshAgent"] {
        let row = PORTS
            .iter()
            .find(|spec| spec.name == name)
            .unwrap_or_else(|| panic!("{} 行缺失", name));
        assert!(
            row.production.contains("assistant-vault-platform"),
            "{} 行 production 必须指向平台 crate：{:?}",
            name,
            row.production
        );
        assert!(
            !row.production.contains("（S4）"),
            "{} 行 production 不得保留阶段标记：{:?}",
            name,
            row.production
        );
    }
}

/// 端口面禁止出现的平台/宿主库标识。用 `use` 形态的 token 避免散文误命中。
/// `arboard::` 由 S4 PB1 追加：剪贴板实现必须住在 assistant-vault-platform。
const PLATFORM_TOKENS: [&str; 10] = [
    "keyring",
    "security-framework",
    "core-foundation",
    "libsecret",
    "windows-sys",
    "windows-future",
    "windows::",
    "machine-uid",
    "dirs-sys",
    "arboard::",
];

/// 标准库 `std::os::windows::` 与平台 crate 的 `windows::` 同形：先抹掉前者，
/// 只留平台 crate 引用。测试支撑面（`test_support/scope.rs`）需要 `MetadataExt`
/// 判重解析点，那属于 std，不是平台 crate。
fn strip_std_windows_paths(text: &str) -> String {
    text.replace("os::windows::", "os::")
}
