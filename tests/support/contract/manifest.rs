//! 清单纯文本面：解析、按 id 取 output、路径枚举。
//!
//! 只保留子仓需要的读法；宿主侧的 `load`（推导仓库根）、`validate` 与
//! `check_completeness`（审计面）不迁——清单由父仓注入路径后按文本读入。

use serde::Deserialize;

pub const MANIFEST_PATH: &str = "config/contract-artifacts.json";

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: u32,
    pub artifacts: Vec<Artifact>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub id: String,
    pub kind: Kind,
    pub mode: Mode,
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub outputs: Vec<String>,
    #[serde(default)]
    pub auxiliary: Vec<String>,
    pub owner: Owner,
    pub link: String,
    #[serde(default)]
    pub inputs: Vec<String>,
    #[serde(default, rename = "selfContained")]
    pub self_contained: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Rust,
    Node,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Decl,
    Const,
    Scan,
    Node,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owner {
    #[serde(default)]
    pub bin: bool,
    #[serde(default, rename = "crate")]
    pub krate: Option<String>,
    #[serde(default)]
    pub test: Option<String>,
    #[serde(default)]
    pub script: Option<String>,
}

impl Artifact {
    pub fn all_paths(&self) -> Vec<(&'static str, &str)> {
        let mut paths = Vec::new();
        if let Some(output) = self.output.as_deref() {
            paths.push(("output", output));
        }
        paths.extend(self.outputs.iter().map(|path| ("outputs", path.as_str())));
        paths.extend(
            self.auxiliary
                .iter()
                .map(|path| ("auxiliary", path.as_str())),
        );
        paths
    }
}

pub fn parse(text: &str) -> Result<Manifest, String> {
    serde_json::from_str(text).map_err(|error| format!("清单解析失败 {}: {}", MANIFEST_PATH, error))
}

pub fn output_of(manifest: &Manifest, id: &str) -> Result<String, String> {
    manifest
        .artifacts
        .iter()
        .find(|artifact| artifact.id == id)
        .ok_or_else(|| format!("清单无条目: {}", id))?
        .output
        .clone()
        .ok_or_else(|| format!("{} 缺 output", id))
}
