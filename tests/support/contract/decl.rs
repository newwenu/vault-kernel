//! decl 表校验：类型名提取、非空、去重、与真源双向差集。
//!
//! 口径与宿主 `generators::decl` 一致；`assemble`（通用装配）不迁——
//! 内核只走 `render::assemble_documented`。

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use super::parse;
use super::paths;

pub fn names(declarations: &[String]) -> Result<BTreeSet<String>, String> {
    declarations
        .iter()
        .map(|declaration| parse::declared_name(declaration))
        .collect()
}

/// 空集合一律拒绝——空表会让前端类型闭集静默塌缩。
pub fn require_non_empty(items: &BTreeSet<String>, label: &str) -> Result<(), String> {
    if items.is_empty() {
        return Err(format!("{} 的真源类型集合为空：口径可能已漂移", label));
    }
    Ok(())
}

/// decl 表空表与重复登记一律拒绝——重复名会在生成物里互相遮蔽。
pub fn require_unique(declarations: &[String], label: &str) -> Result<(), String> {
    if declarations.is_empty() {
        return Err(format!(
            "{} 的 decl 表为空：空表会让前端类型静默消失",
            label
        ));
    }
    let mut seen = BTreeSet::new();
    for declaration in declarations {
        let name = parse::declared_name(declaration)?;
        if !seen.insert(name.clone()) {
            return Err(format!("{} 的 decl 表重复登记: {}", label, name));
        }
    }
    Ok(())
}

pub fn require_same_set(
    source: &BTreeSet<String>,
    declared: &BTreeSet<String>,
    label: &str,
) -> Result<(), String> {
    let missing: Vec<&String> = source.difference(declared).collect();
    let stale: Vec<&String> = declared.difference(source).collect();
    if missing.is_empty() && stale.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{} 的真源与 decl 表不一致：漏注册 {:?}，多注册 {:?}",
        label, missing, stale
    ))
}

/// 磁盘遍历留在这里：`parse` 只解析文本，避免遍历与解析口径各写一份。
pub fn scan_ts_derived(dir: &Path, exclude: Option<&Path>) -> Result<BTreeSet<String>, String> {
    let entries =
        fs::read_dir(dir).map_err(|error| format!("读取目录失败 {}: {}", dir.display(), error))?;
    let mut names = BTreeSet::new();
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("读取目录条目失败 {}: {}", dir.display(), error))?;
        let path = entry.path();
        if let Some(exclude) = exclude {
            if path.starts_with(exclude) {
                continue;
            }
        }
        if path.is_dir() {
            names.extend(scan_ts_derived(&path, exclude)?);
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        names.extend(parse::ts_derived_names(&paths::read_text(&path)?));
    }
    Ok(names)
}
