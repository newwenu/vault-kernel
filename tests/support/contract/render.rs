//! 渲染口径：装配与写盘比对。
//!
//! 只迁内核 DTO 契约走的分支：`assemble_documented`（ts-rs 原生口径：条目间空行、
//! 文档块在 `export` 之前）+ 写盘 / 读回 / 首个差异定位。宿主侧的通用 `assemble` 族
//! （非文档化装配与 ID 列表装配）不迁——内核只有 vault 一个产物。

use super::paths;

/// ts-rs 12 的 `docs()` 已自带 `/** ... */` 包装，这里只补行尾换行（无文档返回空串）。
pub fn docs_block(docs: Option<&str>) -> String {
    let Some(docs) = docs else {
        return String::new();
    };
    let mut output = docs.to_string();
    if !output.ends_with('\n') {
        output.push('\n');
    }
    output
}

pub fn assemble_documented(
    header: &str,
    blank_between: bool,
    entries: &[(Option<String>, String)],
) -> String {
    let mut output = String::from(header);
    for (index, (docs, declaration)) in entries.iter().enumerate() {
        if index > 0 && blank_between {
            output.push('\n');
        }
        output.push_str(&docs_block(docs.as_deref()));
        output.push_str("export ");
        output.push_str(declaration);
        output.push('\n');
    }
    output
}

/// 写盘（唯一入口经 [`paths`]）：按注入的仓根解析清单给出的相对路径。
pub fn write_contract(
    repo_root: &std::path::Path,
    relative: &str,
    content: &str,
) -> Result<(), String> {
    let path = paths::resolve_in(repo_root, relative)?;
    paths::write_text(&path, content)
}

pub fn read_contract(repo_root: &std::path::Path, relative: &str) -> Result<String, String> {
    let path = paths::resolve_in(repo_root, relative)?;
    paths::read_text(&path)
}

/// 行号从 1 起；行数不一致时缺行一侧显示 `<无此行>`。
pub struct Mismatch {
    pub line: usize,
    pub expected: String,
    pub actual: String,
}

pub fn first_mismatch(expected: &str, actual: &str) -> Option<Mismatch> {
    if expected == actual {
        return None;
    }
    let expected_lines: Vec<&str> = expected.split('\n').collect();
    let actual_lines: Vec<&str> = actual.split('\n').collect();
    for index in 0..expected_lines.len().max(actual_lines.len()) {
        let expected_line = expected_lines.get(index).copied();
        let actual_line = actual_lines.get(index).copied();
        if expected_line != actual_line {
            return Some(Mismatch {
                line: index + 1,
                expected: expected_line.unwrap_or("<无此行>").to_string(),
                actual: actual_line.unwrap_or("<无此行>").to_string(),
            });
        }
    }
    None
}
