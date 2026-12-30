//! 内核侧应用根路径注入点。
//! 内核不自算系统目录：宿主在启动构造点解析出基根后经 `conf::install_conf_roots` 注入。

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

/// 根路径快照：`data` 是数据基根，`conf` 是配置组基根，均由宿主解析、内核只按需拼接。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    data: PathBuf,
    conf: PathBuf,
}

impl Roots {
    pub fn new(data: impl Into<PathBuf>, conf: impl Into<PathBuf>) -> Self {
        Self {
            data: data.into(),
            conf: conf.into(),
        }
    }

    pub fn data(&self) -> &Path {
        &self.data
    }

    pub fn conf(&self) -> &Path {
        &self.conf
    }
}

static ROOTS: RwLock<Option<Arc<Roots>>> = RwLock::new(None);

/// 注入根路径。宿主启动构造点调用一次；测试可逐例重设，把落点隔离到临时目录。
pub fn install(roots: Roots) {
    *ROOTS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::new(roots));
}

/// 读取已注入的根路径；未注入时返回 `None`（启动构造点之外不假定存在）。
pub fn get() -> Option<Arc<Roots>> {
    ROOTS
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// 读取根路径，未注入即报错：不做任何回退（不落相对路径、不落当前目录）。
pub fn require() -> Result<Arc<Roots>, Box<dyn std::error::Error>> {
    get().ok_or_else(|| "内核根路径未注入：启动构造点未调用 conf::install_conf_roots".into())
}
