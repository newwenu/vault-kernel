use log::error;
use serde::{de::DeserializeOwned, Serialize};
use std::{fs::File, io::Read, path::Path};

use super::atomic_write::{atomic_write, recover_temp};
use super::conf_group::ConfGroup;
use super::paths;

/// 由宿主在启动构造点注入，内核不自算系统目录。
pub fn get_conf_dir() -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    Ok(paths::require()?.conf().to_path_buf())
}

/// 超 [`ConfGroup::MAX_BYTES`] 一律报错不写回；内核只实现 `Strict` 分支：损坏即报错且不写回用户配置。
pub fn load_conf<C: ConfGroup>(path: &Path) -> Result<C, Box<dyn std::error::Error>> {
    if let Some(tmp_bytes) = recover_temp(path) {
        check_max_bytes::<C>(tmp_bytes.len() as u64, path)?;
        match serde_json::from_slice::<C>(&tmp_bytes) {
            Ok(config) => {
                config.validate()?;
                save_json_config_with_limit(path, &config, C::MAX_BYTES)?;
                return Ok(config);
            }
            Err(_) => error!("[{}] temp file invalid, discarding", C::LOG_TAG),
        }
    }

    if !path.exists() {
        let config = match C::adopt_legacy(path) {
            Some(legacy) => {
                legacy.validate()?;
                legacy
            }
            None => C::default(),
        };
        save_json_config_with_limit(path, &config, C::MAX_BYTES)?;
        return Ok(config);
    }

    check_max_bytes::<C>(std::fs::metadata(path)?.len(), path)?;

    let config: C = load_json_config_strict(path, C::LOG_TAG)?;
    config.validate()?;
    Ok(config)
}

fn check_max_bytes<C: ConfGroup>(len: u64, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    match C::MAX_BYTES {
        Some(max) if len > max => {
            error!(
                "[{}] config {} is {} bytes, exceeds limit of {} bytes",
                C::LOG_TAG,
                path.display(),
                len,
                max
            );
            Err(format!("[{}] config exceeds {} bytes", C::LOG_TAG, max).into())
        }
        _ => Ok(()),
    }
}

pub(crate) fn save_json_config_with_limit<T: Serialize>(
    path: &Path,
    config: &T,
    max_bytes: Option<u64>,
) -> Result<(), Box<dyn std::error::Error>> {
    let json = serde_json::to_string_pretty(config)?;
    if let Some(max) = max_bytes {
        if json.len() as u64 > max {
            error!(
                "refusing to write {} ({} bytes exceeds limit of {} bytes)",
                path.display(),
                json.len(),
                max
            );
            return Err(format!("config exceeds {} bytes", max).into());
        }
    }
    atomic_write(path, json.as_bytes())?;
    Ok(())
}

/// 文件损坏时返回错误且不写回用户配置。
pub fn load_json_config_strict<T>(path: &Path, tag: &str) -> Result<T, Box<dyn std::error::Error>>
where
    T: DeserializeOwned,
{
    let mut file = File::open(path)?;
    let mut contents = String::new();
    file.read_to_string(&mut contents)?;

    serde_json::from_str::<T>(&contents).map_err(|e| {
        error!(
            "[{}] parse error: {}, refusing to overwrite user config",
            tag, e
        );
        format!("[{}] config is corrupt: {}", tag, e).into()
    })
}

/// 结构体故意不加 `deny_unknown_fields`（读文件必须向前兼容），严格性只能放在
/// 本函数一侧；也不写字段白名单，避免与字段清单形成第二份需同步的副本。
pub fn amend_json_config<T>(current: &T, patch: serde_json::Value) -> Result<T, String>
where
    T: Serialize + DeserializeOwned,
{
    let current_val = serde_json::to_value(current).map_err(|e| e.to_string())?;
    let mut merged = match current_val {
        serde_json::Value::Object(map) => map,
        other => return Err(format!("current config must be an object: {}", other)),
    };
    let patch_map = match patch {
        serde_json::Value::Object(map) => map,
        other => return Err(format!("patch must be an object: {}", other)),
    };
    merged.extend(patch_map);

    let json = serde_json::to_string_pretty(&serde_json::Value::Object(merged))
        .map_err(|e| e.to_string())?;
    let mut de = serde_json::Deserializer::from_str(&json);
    let mut ignored: Vec<String> = Vec::new();
    let conf: T = serde_ignored::deserialize(&mut de, |path: serde_ignored::Path<'_>| {
        ignored.push(path.to_string())
    })
    .map_err(|e| format!("amend deserialization failed: {}", e))?;

    if ignored.is_empty() {
        return Ok(conf);
    }

    ignored.sort();
    ignored.dedup();
    Err(format!("unknown config key: {}", ignored.join(", ")))
}
