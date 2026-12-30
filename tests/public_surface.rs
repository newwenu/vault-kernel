// 公开面断言：公开面 = 四门 ∪ 用例入口 ∪ gated `test_support`。
//
// 判定走源码文本而非编译期反射：`pub mod` 集合、`api` 目录的定义形态、`pub use` 的源模块
// 都只能从文本读出来；快照常量 `API_SURFACE` 让「谁新增了一个转出符号」变成显式动作。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// 公开面终态：四门（`port` / `dto` / `types` / `conf` / `storage_section`）
/// + 第五类 `api` + gated `test_support`。
const PUBLIC_MODULES: &[&str] = &[
    "api",
    "conf",
    "dto",
    "port",
    "storage_section",
    "test_support",
    "types",
];

/// 收窄的非终态模块：降 `pub(crate)`，只能经 `api` 或 `test_support` 触达。
/// `atomic_write` / `conf_group` / `conf_lock` / `json_config` / `paths` 是配置组机制的
/// 内核自持副本，机制本身不进公开面（外部只需 crate 根的 `ConfGroup` / `LoadPolicy`
/// 与 `conf::UpdateError`）。
const CRATE_MODULES: &[&str] = &[
    "atomic_write",
    "audit",
    "biometric",
    "clipboard_lease",
    "conf_group",
    "conf_lock",
    "conf_store",
    "json_config",
    "lifecycle",
    "password_strength",
    "paths",
    "plaintext_export",
    "recovery_key",
    "security_db",
    "shared",
    "ssh_key",
    "storage_stats",
    "sync_engine",
    "vault_file",
];

/// 测试支撑面之外唯一的私有模块：`SystemClock` 只经 `api::config` 转出。
const PRIVATE_MODULES: &[&str] = &["clock"];

/// `api` 门面转出符号快照（SB4 以宿主实测用量为基线）：按用途分组，**只减不增**。
const API_SURFACE: &[(&str, &[&str])] = &[
    (
        "audit",
        &[
            "AuditEvent",
            "clamp_query_limit",
            "path_digest",
            "query_log",
            "sanitized_entry_id",
            "sanitized_fingerprint",
        ],
    ),
    ("config", &["SystemClock", "VaultConfStore"]),
    ("clipboard", &["ClipboardLease", "clear_secs"]),
    ("entries", &["TotpConfig", "estimate_strength"]),
    (
        "export",
        &[
            "validate_export_target",
            "verify_export_token",
            "write_private_file",
        ],
    ),
    (
        "lifecycle",
        &[
            "LockReason",
            "change_password",
            "export_recovery_key",
            "initialize",
            "rebuild_local_db",
            "recovery_backup",
            "refresh_anchor",
            "reset_repository",
            "rotate_dek",
            "sync_write_meta",
            "unlock",
        ],
    ),
    (
        "recovery",
        &["locate_checksum_error", "open_recovery_session"],
    ),
    (
        "ssh",
        &[
            "add_key",
            "auto_add_all",
            "auto_add_on_create",
            "fingerprint_of",
            "list_keys",
            "remove_all_on_lock",
            "remove_key",
            "remove_on_delete",
            "validate_private_key",
        ],
    ),
    (
        "storage",
        &["BiometricKeyStore", "SecurityDbState", "VaultFileManager"],
    ),
    ("sync", &["SyncEngine", "conflict_audit_detail"]),
];

const GATE: &str = "#[cfg(any(test, feature = \"test-support\"))]";

fn crate_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("读取 {} 失败: {}", path.display(), e))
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

/// 去掉行注释后逐行 trim：`//!` / `//` 都算注释，判定只看代码。
fn code_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("//"))
        .map(str::to_string)
        .collect()
}

/// 把跨行的 `pub use` 语句收成一行一条，便于逐条解析。
fn use_statements(lines: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut pending: Option<String> = None;
    for line in lines {
        match pending.as_mut() {
            None => {
                if let Some(rest) = line.strip_prefix("pub use ") {
                    let statement = format!("pub use {}", rest);
                    if statement.ends_with(';') {
                        out.push(statement);
                    } else {
                        pending = Some(statement);
                    }
                }
            }
            Some(acc) => {
                acc.push(' ');
                acc.push_str(line);
                if line.ends_with(';') {
                    out.push(acc.clone());
                    pending = None;
                }
            }
        }
    }
    assert!(pending.is_none(), "存在未闭合的 `pub use` 语句");
    out
}

/// `pub use` 语句转出的符号名：`X as Y` 取别名，分组花括号逐个展开。
fn symbols_of(statement: &str) -> Vec<String> {
    let body = statement
        .trim_start_matches("pub use ")
        .trim_end_matches(';')
        .replace(['{', '}'], ",");
    body.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| match part.rsplit_once(" as ") {
            Some((_, alias)) => alias.trim().to_string(),
            None => part.rsplit("::").next().unwrap_or(part).trim().to_string(),
        })
        .filter(|name| !name.is_empty())
        .collect()
}

/// `pub use crate::<module>::...` 的源模块名（`api` 内的转出只能指向非公开模块）。
fn source_module(statement: &str) -> Option<String> {
    let body = statement
        .trim_start_matches("pub use ")
        .trim_end_matches(';');
    let rest = body.strip_prefix("crate::")?;
    let first = rest.split("::").next().unwrap_or_default().trim();
    (!first.is_empty()).then(|| first.to_string())
}

/// `lib.rs` 内每个模块声明的可见性：`pub` / `pub(crate)` / `private`。
fn module_visibilities(lines: &[String]) -> BTreeMap<String, String> {
    lines
        .iter()
        .filter_map(|line| {
            let (vis, rest) = if let Some(rest) = line.strip_prefix("pub(crate) mod ") {
                ("pub(crate)", rest)
            } else if let Some(rest) = line.strip_prefix("pub mod ") {
                ("pub", rest)
            } else {
                ("private", line.strip_prefix("mod ")?)
            };
            let name = rest.trim_end_matches(';').trim();
            (!name.is_empty()).then(|| (name.to_string(), vis.to_string()))
        })
        .collect()
}

fn api_group_files() -> Vec<(String, PathBuf)> {
    let dir = crate_root().join("src").join("api");
    let mut files = Vec::new();
    collect_rust_files(&dir, &mut files);
    let mut groups: Vec<(String, PathBuf)> = files
        .into_iter()
        .filter_map(|path| {
            let stem = path.file_stem()?.to_str()?.to_string();
            (stem != "mod").then_some((stem, path))
        })
        .collect();
    groups.sort_by(|a, b| a.0.cmp(&b.0));
    groups
}

/// ① `lib.rs` 的 `pub mod` 集合 = 终态集合；其余 11 模块 `pub(crate)`，`clock` 私有。
#[test]
fn lib_public_modules_match_spec_terminal_set() {
    let lib = read(&crate_root().join("src").join("lib.rs"));
    let visibilities = module_visibilities(&code_lines(&lib));

    let public: BTreeSet<&str> = visibilities
        .iter()
        .filter(|(_, vis)| vis.as_str() == "pub")
        .map(|(name, _)| name.as_str())
        .collect();
    let expected: BTreeSet<&str> = PUBLIC_MODULES.iter().copied().collect();
    assert_eq!(
        public, expected,
        "`lib.rs` 的 `pub mod` 集合必须等于终态（四门 + api + gated test_support）"
    );

    let crate_only: BTreeSet<&str> = visibilities
        .iter()
        .filter(|(_, vis)| vis.as_str() == "pub(crate)")
        .map(|(name, _)| name.as_str())
        .collect();
    let expected_crate_only: BTreeSet<&str> = CRATE_MODULES.iter().copied().collect();
    assert_eq!(
        crate_only, expected_crate_only,
        "非终态模块必须恰好是 19 个 `pub(crate)` 模块"
    );

    let private: BTreeSet<&str> = visibilities
        .iter()
        .filter(|(_, vis)| vis.as_str() == "private")
        .map(|(name, _)| name.as_str())
        .collect();
    let expected_private: BTreeSet<&str> = PRIVATE_MODULES.iter().copied().collect();
    assert_eq!(
        private, expected_private,
        "`clock` 必须是唯一私有模块（`SystemClock` 只经 `api::config` 转出）"
    );
}

/// ② `src/api/` 内零 `fn` / `struct` / `enum` / `trait` / `const` 定义：只允许 `pub mod` 与 `pub use`。
#[test]
fn api_facade_has_no_definitions() {
    let files = {
        let mut files = Vec::new();
        collect_rust_files(&crate_root().join("src").join("api"), &mut files);
        files
    };
    assert!(!files.is_empty(), "`src/api/` 目录缺失或为空");

    let api_root = crate_root().join("src").join("api");
    let mut violations = Vec::new();
    for file in &files {
        let lines = code_lines(&read(file));
        let mut statements = 0usize;
        let mut in_use = false;
        for line in &lines {
            if in_use {
                in_use = !line.ends_with(';');
                continue;
            }
            if line.starts_with("pub use ") {
                statements += 1;
                in_use = !line.ends_with(';');
                continue;
            }
            if line.is_empty() || line.starts_with("#[") {
                continue;
            }
            let is_group_declaration = line.starts_with("pub mod ") && line.ends_with(';');
            if !is_group_declaration {
                violations.push(format!("{}: {}", relative_to(file, &api_root), line));
            }
        }
        assert!(
            !in_use,
            "{}: `pub use` 语句未闭合",
            relative_to(file, &api_root)
        );
        assert_eq!(
            statements,
            use_statements(&lines).len(),
            "{}: `pub use` 语句数与解析结果不一致，扫描可能已失效",
            relative_to(file, &api_root)
        );
    }
    assert!(
        violations.is_empty(),
        "`api` 门面只允许 `pub use` 与分组 `pub mod`，不得出现定义：{:?}",
        violations
    );
}

/// ③ `api` 每个 `pub use` 的源模块在 `lib.rs` 中非公开：门面不得与四门形成双入口。
#[test]
fn api_sources_are_not_public_modules() {
    let visibilities =
        module_visibilities(&code_lines(&read(&crate_root().join("src").join("lib.rs"))));
    let mut violations = Vec::new();
    for (group, file) in api_group_files() {
        for statement in use_statements(&code_lines(&read(&file))) {
            let Some(source) = source_module(&statement) else {
                violations.push(format!("{}: `{}` 未指向 `crate::` 模块", group, statement));
                continue;
            };
            match visibilities.get(&source) {
                Some(vis) if vis == "pub" => {
                    violations.push(format!("{}: 源模块 `{}` 仍是 `pub mod`", group, source));
                }
                Some(_) => {}
                None => violations.push(format!("{}: `lib.rs` 未声明源模块 `{}`", group, source)),
            }
        }
    }
    assert!(
        violations.is_empty(),
        "`api` 只能转出非公开模块的符号：{:?}",
        violations
    );
}

/// ④ `api` 转出符号名集合 = `API_SURFACE` 快照常量：只减不增，新增是显式动作。
#[test]
fn api_surface_matches_snapshot() {
    let snapshot: BTreeMap<&str, BTreeSet<&str>> = API_SURFACE
        .iter()
        .map(|(group, symbols)| (*group, symbols.iter().copied().collect()))
        .collect();

    let actual: BTreeMap<String, BTreeSet<String>> = api_group_files()
        .into_iter()
        .map(|(group, file)| {
            let symbols: BTreeSet<String> = use_statements(&code_lines(&read(&file)))
                .iter()
                .flat_map(|statement| symbols_of(statement))
                .collect();
            (group, symbols)
        })
        .collect();

    let actual_groups: BTreeSet<&str> = actual.keys().map(String::as_str).collect();
    let snapshot_groups: BTreeSet<&str> = snapshot.keys().copied().collect();
    assert_eq!(
        actual_groups, snapshot_groups,
        "`api` 的分组文件必须与 `API_SURFACE` 分组一一对应"
    );

    for (group, expected) in &snapshot {
        let actual_symbols = actual.get(*group).expect("分组文件缺失");
        let actual_refs: BTreeSet<&str> = actual_symbols.iter().map(String::as_str).collect();
        assert_eq!(
            &actual_refs, expected,
            "`api::{}` 的转出符号与快照不一致：快照只减不增，新增符号必须显式写进 `API_SURFACE`",
            group
        );
    }
}

/// ⑤ `test_support` 只出现在 `cfg(any(test, feature = "test-support"))` 之后。
#[test]
fn test_support_is_gated() {
    let lib_lines = code_lines(&read(&crate_root().join("src").join("lib.rs")));
    let declaration = lib_lines
        .iter()
        .position(|line| line == "pub mod test_support;")
        .expect("`lib.rs` 必须声明 `pub mod test_support;`");
    let gate = lib_lines
        .get(declaration.wrapping_sub(1))
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        gate, GATE,
        "`test_support` 必须紧跟特性门控，否则生产构建会带出测试支撑面符号"
    );
    assert_eq!(
        lib_lines
            .iter()
            .filter(|line| line.contains("test_support"))
            .count(),
        1,
        "`test_support` 只能有一处声明，多出的一处即绕开门控的第二个入口"
    );

    let src = crate_root().join("src");
    let mut files = Vec::new();
    collect_rust_files(&src, &mut files);
    let mut violations = Vec::new();
    for file in &files {
        let lines = code_lines(&read(file));
        for (offset, line) in lines.iter().enumerate() {
            if !line.contains("mod test_support") {
                continue;
            }
            let gate = offset
                .checked_sub(1)
                .and_then(|prev| lines.get(prev))
                .map(String::as_str)
                .unwrap_or_default();
            if gate != GATE {
                violations.push(format!("{}: {}", relative_to(file, &src), line));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "`test_support` 的模块声明必须都带特性门控：{:?}",
        violations
    );
}
