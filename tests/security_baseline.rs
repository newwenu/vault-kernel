//! 安全基线收紧的自动判据载体（I01 §3.1 行尾口径、§3.3 unsafe 面）。
//!
//! 只读源文件文本与仓根 `.gitattributes`，不依赖 `test-support`，故走 cargo 自动发现、
//! 不需要在根清单加 `[[test]]` 条目。
//!
//! 行尾口径断言的是「恰为 `* text=auto eol=lf` 一行」：本仓全是源码、文档与脚本，没有字节
//! 敏感文件，归一才是目标；`.enc` / `.vault-meta` 的拒绝转换属于保险库仓，随落盘格式批次落地。
//!
//! unsafe 普查按词元形态（`unsafe {` / `unsafe impl` / `unsafe fn`）而不是裸词：
//! 错误文案里含「unsafe entry id」的字符串会把裸词扫描打成假红。
// tier: L1

use std::fs;
use std::path::{Path, PathBuf};

const GITATTRIBUTES: &str = ".gitattributes";

/// 内核仓行尾口径：索引与工作树一律 LF，本机 `core.autocrlf` 不再生效。
const GITATTRIBUTES_RULE: &str = "* text=auto eol=lf";

const UNSAFE_TOKENS: [&str; 3] = ["unsafe {", "unsafe impl", "unsafe fn"];

/// 全仓唯一允许的 unsafe：`SecureString::drop` 里原地清零字节。
const UNSAFE_ALLOWED_FILE: &str = "crates/vault-crypto/src/vault_crypto/types.rs";
const UNSAFE_ALLOWED_COUNT: usize = 1;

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

/// 判据面：内核 `src/**` 与 `crates/vault-crypto/src/**`。
/// `crates/vault-platform` 不在内——平台 FFI 的 unsafe 是合理豁免。
fn baseline_sources(root: &Path) -> Vec<(String, String)> {
    let mut files = Vec::new();
    collect_rust_files(&root.join("src"), &mut files);
    collect_rust_files(&root.join("crates/vault-crypto/src"), &mut files);
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let text = fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("读取 {} 失败: {}", path.display(), e));
            (relative_to(&path, root), text)
        })
        .collect()
}

#[test]
fn gitattributes_normalizes_line_endings() {
    let path = crate_root().join(GITATTRIBUTES);
    let text = fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "读取 {} 失败: {}（缺此文件时 autocrlf 会按本机配置改写工作树行尾）",
            path.display(),
            e
        )
    });
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();

    assert_eq!(
        lines.as_slice(),
        [GITATTRIBUTES_RULE],
        "{} 应恰为 `{}` 一行：本仓无字节敏感文件，不需要 `-text` 兜底，\
         而 `-text` 会让行尾不再归一。实际内容：{:?}",
        GITATTRIBUTES,
        GITATTRIBUTES_RULE,
        lines
    );
}

#[test]
fn unsafe_token_census_is_exactly_one_allowance() {
    let root = crate_root();
    let mut hits: Vec<(String, usize)> = Vec::new();
    for (rel, text) in baseline_sources(&root) {
        for (index, line) in text.lines().enumerate() {
            if UNSAFE_TOKENS.iter().any(|token| line.contains(token)) {
                hits.push((rel.clone(), index + 1));
            }
        }
    }

    assert_eq!(
        hits.len(),
        UNSAFE_ALLOWED_COUNT,
        "unsafe 面只允许 {} 处（{}），实际 {} 处：{:?}",
        UNSAFE_ALLOWED_COUNT,
        UNSAFE_ALLOWED_FILE,
        hits.len(),
        hits
    );
    assert_eq!(
        hits[0].0, UNSAFE_ALLOWED_FILE,
        "唯一豁免的 unsafe 必须在 {}，实际在 {}:{}",
        UNSAFE_ALLOWED_FILE, hits[0].0, hits[0].1
    );
}
