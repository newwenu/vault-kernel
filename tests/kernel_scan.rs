//! G8 载体（I133e §6）：对内核 `tests/**/*.rs` 做元扫描（不再扫业务源码），
//! 五条规则 G8R1–G8R5 全部机器可判。
//!
//! 本文件自身也在被扫集合内，故所有模式串一律由片段拼接或字符常量构造，
//! 不在本文件里直接书写逃逸字面量（否则自指误报）。
// tier: L1

use std::fs;
use std::path::{Path, PathBuf};

/// G8R5：白名单条目 ≤ 1，只减不增；新增须先改规格与路线图。
const WHITELIST: [(&str, &str); 1] = [(
    "tests/contract_bindings.rs",
    "读取对象是内核 DTO 契约面的输出镜像，路径来自 `config/contract-artifacts.json` 唯一真源，不含逃逸段",
)];

const ESCAPE_QUOTE: char = '"';
const ANCHOR_TOKEN: &str = r#"env!("CARGO_MANIFEST_DIR")"#;
const MANIFEST_TOKEN_PARTS: [&str; 2] = ["assistant_contract::", "manifest"];
const RENDER_TOKEN_PARTS: [&str; 2] = ["assistant_contract::", "render"];
const INCLUDE_MACROS: [&str; 2] = ["include_str!", "include_bytes!"];
const COMMAND_GATE_FILE: &str = "command_gate.rs";
const KERNEL_SCAN_FILE: &str = "kernel_scan.rs";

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

fn scanned_sources(root: &Path) -> Vec<(String, String)> {
    let mut files = Vec::new();
    collect_rust_files(&root.join("tests"), &mut files);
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

fn is_whitelisted(rel: &str) -> bool {
    WHITELIST.iter().any(|(path, _)| *path == rel)
}

fn escape_marker() -> String {
    format!("{ESCAPE_QUOTE}..")
}

/// G8R1 的取窗：每个锚点出现位置之后的 200 字符。
fn anchor_windows(text: &str) -> Vec<(usize, String)> {
    let mut windows = Vec::new();
    let mut cursor = 0;
    while let Some(offset) = text[cursor..].find(ANCHOR_TOKEN) {
        let start = cursor + offset;
        let after = start + ANCHOR_TOKEN.len();
        let window: String = text[after..].chars().take(200).collect();
        windows.push((start, window));
        cursor = after;
    }
    windows
}

/// G8R3 的取参：宏名后紧跟 `(` 与字符串字面量，其余形态跳过。
fn include_arguments(text: &str) -> Vec<(String, String)> {
    let mut arguments = Vec::new();
    for macro_name in INCLUDE_MACROS {
        let mut cursor = 0;
        while let Some(offset) = text[cursor..].find(macro_name) {
            let start = cursor + offset;
            let after_macro = start + macro_name.len();
            cursor = after_macro;
            let rest = &text[after_macro..];
            if !rest.starts_with('(') {
                continue;
            }
            let Some(open) = rest.find('"') else {
                continue;
            };
            let body = &rest[open + 1..];
            let Some(close) = body.find('"') else {
                continue;
            };
            arguments.push((macro_name.to_string(), body[..close].to_string()));
        }
    }
    arguments
}

/// G8R1：锚链不逃逸——锚点之后的 200 字符窗口内不得出现逃逸段。
#[test]
fn anchors_do_not_escape_the_crate() {
    let root = crate_root();
    let marker = escape_marker();
    let mut hits = Vec::new();
    for (rel, text) in scanned_sources(&root) {
        if is_whitelisted(&rel) {
            continue;
        }
        for (position, window) in anchor_windows(&text) {
            if window.contains(&marker) {
                hits.push(format!(
                    "{}: G8R1 锚点（第 {} 字符）后 200 字符内出现逃逸段",
                    rel, position
                ));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "内核测试的文件读取根必须留在 crate 之内（逃逸段一律改由承接方扫描）：\n{}",
        hits.join("\n")
    );
}

/// G8R2：仓库根读取——不得直接调用契约 crate 的清单 / 渲染模块（白名单除外）。
#[test]
fn repo_root_reads_are_absent() {
    let root = crate_root();
    let manifest_token = MANIFEST_TOKEN_PARTS.concat();
    let render_token = RENDER_TOKEN_PARTS.concat();
    let mut hits = Vec::new();
    for (rel, text) in scanned_sources(&root) {
        if is_whitelisted(&rel) {
            continue;
        }
        for token in [&manifest_token, &render_token] {
            if text.contains(token.as_str()) {
                hits.push(format!("{}: G8R2 出现仓库根读取 {}", rel, token));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "内核测试不得经契约 crate 读仓库根路径：\n{}",
        hits.join("\n")
    );
}

/// G8R3：编译期相对路径——含逃逸段的 `include_str!` / `include_bytes!` 参数
/// 以源文件目录规范化后必须仍在 crate 目录内。
#[test]
fn compile_time_paths_stay_inside_the_crate() {
    let root = crate_root();
    let crate_dir = fs::canonicalize(&root).expect("crate 根可规范化");
    let mut hits = Vec::new();
    for (rel, text) in scanned_sources(&root) {
        if is_whitelisted(&rel) {
            continue;
        }
        let source_path = root.join(&rel);
        let source_dir = source_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| root.clone());
        for (macro_name, argument) in include_arguments(&text) {
            if !argument.contains("..") {
                continue;
            }
            match fs::canonicalize(source_dir.join(&argument)) {
                Ok(target) if target.starts_with(&crate_dir) => {}
                Ok(target) => hits.push(format!(
                    "{}: G8R3 {}(\"{}\") 规范化后落在 crate 之外（{}）",
                    rel,
                    macro_name,
                    argument,
                    target.display()
                )),
                Err(error) => hits.push(format!(
                    "{}: G8R3 {}(\"{}\") 无法规范化：{}",
                    rel, macro_name, argument, error
                )),
            }
        }
    }
    assert!(
        hits.is_empty(),
        "编译期相对路径不得逃出 crate：\n{}",
        hits.join("\n")
    );
}

/// G8R4：在场性——扫描到的 `.rs` 数 ≥ 20，且迁出文件已不在清单内、本载体在清单内。
#[test]
fn scanned_targets_are_present() {
    let root = crate_root();
    let sources = scanned_sources(&root);
    assert!(
        sources.len() >= 20,
        "扫描仅命中 {} 个内核测试源文件，路径解析可能已失效",
        sources.len()
    );
    let names: Vec<String> = sources
        .iter()
        .map(|(rel, _)| rel.rsplit('/').next().unwrap_or(rel.as_str()).to_string())
        .collect();
    assert!(
        !names.iter().any(|name| name == COMMAND_GATE_FILE),
        "G8R4: {} 已整文件迁到宿主 vault_host_rules.rs，内核不得留副本",
        COMMAND_GATE_FILE
    );
    assert!(
        names.iter().any(|name| name == KERNEL_SCAN_FILE),
        "G8R4: 载体 {} 必须在扫描清单内",
        KERNEL_SCAN_FILE
    );
}

/// G8R5：白名单单调——条目 ≤ 1、每行 reason 非空、指向的文件存在。
#[test]
fn whitelist_is_monotonic() {
    assert!(
        WHITELIST.len() <= 1,
        "G8 白名单只减不增（新增须先改规格与路线图）：当前 {} 条",
        WHITELIST.len()
    );
    let root = crate_root();
    for (rel, reason) in WHITELIST {
        assert!(!reason.trim().is_empty(), "白名单 {} 缺 reason", rel);
        assert!(root.join(rel).is_file(), "白名单指向的文件不存在：{}", rel);
    }
}
