//! SSH 用途：私钥校验与代理编排（规格 §4 PB2 新增）。
//!
//! 宿主只从这里导入；实现住在 `ssh_key`，代理经端口注入。

pub use crate::ssh_key::{
    add_key, auto_add_all, auto_add_on_create, fingerprint_of, list_keys, remove_all_on_lock,
    remove_key, remove_on_delete, validate_private_key,
};
