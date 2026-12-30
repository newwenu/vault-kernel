//! 契约工具子集：内核自持 DTO 契约的渲染与比对面。
//!
//! 只迁内核实际走的分支——`decl` 表校验、`render` 的文档化装配与写盘比对、
//! `manifest` 的纯文本面、`paths` 的纯 fs 面、`parse` 的两个类型名提取函数。
//! **不迁**宿主侧的仓库根推导（`repo_root` / `manifest::load`）与审计面：
//! 那部分的基准是宿主 workspace 根，独立 clone 下必然越界，改由锚点注入。

#![allow(dead_code)]

pub mod decl;
pub mod manifest;
pub mod parse;
pub mod paths;
pub mod render;
