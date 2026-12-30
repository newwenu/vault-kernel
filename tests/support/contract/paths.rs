//! 路径面：仓库相对路径校验与文件读写。
//!
//! 锚由调用方注入（`resolve_in`），本模块不自行推导仓库根——
//! 内核是独立 clone，任何「向上数几级」的推导都会越出子仓根。

use std::fs;
use std::path::{Component, Path, PathBuf};

pub fn resolve_in(repo_root: &Path, relative: &str) -> Result<PathBuf, String> {
    validate_relative(relative)?;
    Ok(repo_root.join(Path::new(relative)))
}

/// 拒绝空串、绝对路径与 `..`。
pub fn validate_relative(relative: &str) -> Result<(), String> {
    if relative.trim().is_empty() {
        return Err("路径为空".to_string());
    }
    let relative_path = Path::new(relative);
    if relative_path
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!(
            "路径必须是仓库相对路径（不得为绝对路径、不得含 `..`）: {}",
            relative
        ));
    }
    Ok(())
}

pub fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("读取失败 {}: {}", path.display(), error))
}

pub fn write_text(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("创建目录失败 {}: {}", parent.display(), error))?;
    }
    fs::write(path, content).map_err(|error| format!("写入失败 {}: {}", path.display(), error))
}
