use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

use super::conf_lock::lock_group;
use super::json_config::{
    amend_json_config, get_conf_dir as conf_dir_root, load_conf, save_json_config_with_limit,
};

/// 配置加载策略。内核副本只实现 `Strict`：`Lenient` / `LenientWithMigrate` 分支不进内核
/// （内核唯一配置组 `VaultConf` 不使用它们），该枚举因此只有严格一态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadPolicy {
    /// 损坏即报错，且**不写回**用户配置文件。
    Strict,
}

/// 一个配置组的生命周期契约：只声明策略与特性专属逻辑，目录解析、接管与原子写入由
/// [`load_conf`] / [`save_json_config_with_limit`] 承担。
pub trait ConfGroup: Serialize + DeserializeOwned + Clone + PartialEq + Default + Sized {
    const GROUP: &'static str;
    const LOG_TAG: &'static str;
    const FILE_NAME: &'static str;
    const LOAD_POLICY: LoadPolicy;

    /// 单个配置文件的总量上界（字节），`None` 表示不设上界；检查点由机制层负责，覆写 `validate()` 的组不必重复检查。
    const MAX_BYTES: Option<u64> = None;

    /// 旧配置接管：主文件不存在时从旧位置读取；`None` 表示无旧配置可用。
    fn adopt_legacy(_path: &Path) -> Option<Self> {
        None
    }

    /// 字段级校验。加载期与 [`apply_patch`] 写回前都会调用。
    fn validate(&self) -> Result<(), String> {
        Ok(())
    }

    fn get_conf_dir() -> Result<PathBuf, Box<dyn std::error::Error>> {
        conf_dir_root()
    }

    fn get_conf_path() -> Result<PathBuf, Box<dyn std::error::Error>> {
        Ok(Self::get_conf_dir()?.join(Self::FILE_NAME))
    }

    fn load() -> Result<Self, Box<dyn std::error::Error>> {
        Self::load_from(&Self::get_conf_path()?)
    }

    fn load_from(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        load_conf::<Self>(path)
    }

    fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
        self.save_to(&Self::get_conf_path()?)
    }

    fn save_to(&self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        save_json_config_with_limit(path, self, Self::MAX_BYTES)
    }

    fn amend(self, patch: Value) -> Result<Self, String> {
        amend_json_config(&self, patch)
    }
}

/// 组级写路径的失败分类：`Display` 直接输出内层文案，`apply_patch` 对外错误字符串与父仓同名函数逐字一致。
#[derive(Debug)]
pub enum UpdateError {
    Load(String),
    Rejected(String),
    Write(String),
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Load(m) | Self::Rejected(m) | Self::Write(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for UpdateError {}

/// 读-改-校验-写的唯一入口，返回 `(旧值, 新值, 闭包产出)`；锁覆盖整个「读-改-写」，`need_write` 为假时不校验、不动文件。
pub fn update_group_at<C, R>(
    path: &Path,
    mutate: impl FnOnce(&mut C) -> Result<(R, bool), String>,
) -> Result<(C, C, R), UpdateError>
where
    C: ConfGroup,
{
    let _guard = lock_group::<C>();
    let prev = C::load_from(path).map_err(|e| UpdateError::Load(e.to_string()))?;
    let mut next = prev.clone();
    let (out, need_write) = mutate(&mut next).map_err(UpdateError::Rejected)?;
    if need_write {
        next.validate().map_err(UpdateError::Rejected)?;
        next.save_to(path)
            .map_err(|e| UpdateError::Write(e.to_string()))?;
    }
    Ok((prev, next, out))
}

pub fn update_group<C, R>(
    mutate: impl FnOnce(&mut C) -> Result<(R, bool), String>,
) -> Result<(C, C, R), UpdateError>
where
    C: ConfGroup,
{
    let path = C::get_conf_path().map_err(|e| UpdateError::Load(e.to_string()))?;
    update_group_at(&path, mutate)
}

/// 补丁写回的唯一入口；闭包恒返回 `need_write = true`，空补丁也会写盘（与父仓同名函数一致）。
pub fn apply_patch<C: ConfGroup>(patch: Value) -> Result<(C, C), String> {
    let path = C::get_conf_path().map_err(|e| e.to_string())?;
    update_group_at::<C, ()>(&path, |conf| {
        *conf = conf.clone().amend(patch)?;
        Ok(((), true))
    })
    .map(|(prev, next, ())| (prev, next))
    .map_err(|e| e.to_string())
}

/// 为配置组生成与迁移前同名的固有方法，保持既有调用点零改动；委托目标写全限定形式，避免同名时自递归。
#[macro_export]
macro_rules! conf_group_shims {
    ($t:ty) => {
        impl $t {
            pub fn get_conf_dir() -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
                <$t as $crate::ConfGroup>::get_conf_dir()
            }

            pub fn get_conf_path() -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
                <$t as $crate::ConfGroup>::get_conf_path()
            }

            pub fn load() -> Result<Self, Box<dyn std::error::Error>> {
                <$t as $crate::ConfGroup>::load()
            }

            pub fn load_from(path: &std::path::Path) -> Result<Self, Box<dyn std::error::Error>> {
                <$t as $crate::ConfGroup>::load_from(path)
            }

            pub fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
                <$t as $crate::ConfGroup>::save(self)
            }

            pub fn save_to(
                &self,
                path: &std::path::Path,
            ) -> Result<(), Box<dyn std::error::Error>> {
                <$t as $crate::ConfGroup>::save_to(self, path)
            }

            pub fn validate(&self) -> Result<(), String> {
                <$t as $crate::ConfGroup>::validate(self)
            }

            pub fn amend(self, patch: serde_json::Value) -> Result<Self, String> {
                <$t as $crate::ConfGroup>::amend(self, patch)
            }
        }
    };
}
