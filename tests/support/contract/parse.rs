//! 纯解析：一律以文本入参，不内嵌任何路径。
//!
//! 只留契约真源侧的两个取数口径：`#[derive(... TS ...)]` 类型名扫描与 decl 类型名提取。

use std::collections::BTreeSet;

pub fn ts_derived_names(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut pending = false;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("#[derive(") {
            let inner = rest.trim_end_matches(']').trim_end_matches(')');
            pending = inner.split(',').map(str::trim).any(|item| item == "TS");
            continue;
        }
        if !pending {
            continue;
        }
        if line.starts_with("#[") || line.starts_with("//") || line.is_empty() {
            continue;
        }
        let rest = line
            .strip_prefix("pub struct ")
            .or_else(|| line.strip_prefix("pub enum "));
        if let Some(rest) = rest {
            let name = rest
                .split(|ch: char| ch.is_whitespace() || ch == '{' || ch == '(' || ch == ';')
                .next()
                .unwrap_or("");
            if !name.is_empty() {
                names.insert(name.to_string());
            }
        }
        pending = false;
    }
    names
}

/// 只认 `type ` 开头：decl 表若混入别的形态，口径已漂移，直接报错。
pub fn declared_name(declaration: &str) -> Result<String, String> {
    let rest = declaration
        .strip_prefix("type ")
        .ok_or_else(|| format!("decl 必须以 `type ` 开头: {}", declaration))?;
    let name = rest
        .split(|ch: char| ch.is_whitespace() || ch == '<' || ch == '=')
        .next()
        .unwrap_or("");
    if name.is_empty() {
        return Err(format!("decl 缺类型名: {}", declaration));
    }
    Ok(name.to_string())
}
