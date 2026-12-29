//! 内核直接依赖白名单与清单形状（规格 §6 G2）。
//!
//! 只解析本 crate 的 `Cargo.toml` 文本，不调用 cargo——闭包成分由 G1 判，
//! 这里只判清单形状（`assistant-contract/tests/dependencies.rs` 同写法）。

use std::collections::BTreeSet;

const WHITELIST: [&str; 23] = [
    "assistant-config",
    "assistant-crypto",
    "serde",
    "serde_json",
    "log",
    "rusqlite",
    "uuid",
    "chrono",
    "zeroize",
    "base64",
    "data-encoding",
    "rand",
    "sha2",
    "hex",
    "hmac",
    "aes-gcm",
    "argon2",
    "hkdf",
    "crc",
    "zxcvbn",
    "ssh-key",
    "rsa",
    "ts-rs",
];

// dev 面只保留不经反向依赖的支撑 crate：真实 git 后端的联调用例住
// `assistant-sync/tests`（`assistant-sync → assistant-vault` 是产品依赖，
// 本 crate dev-depend 它会形成包级环）。

const DEV_DEPENDENCIES: [&str; 2] = ["assistant-contract", "assistant-testkit"];

fn cargo_toml() -> &'static str {
    include_str!("../Cargo.toml")
}

fn section_keys(cargo_toml: &str, header: &str) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    let mut in_section = false;
    for line in cargo_toml.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_section = line == header;
            continue;
        }
        if !in_section || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(key) = line.split('=').next() {
            keys.insert(key.trim().to_string());
        }
    }
    keys
}

#[test]
fn direct_dependencies_equal_whitelist() {
    let actual = section_keys(cargo_toml(), "[dependencies]");
    let expected: BTreeSet<String> = WHITELIST.iter().map(|krate| krate.to_string()).collect();
    assert_eq!(
        actual, expected,
        "内核直接依赖必须等于 23 项白名单（等值，只减不增；`assistant-sync` 行由 S3 删除）"
    );
}

#[test]
fn no_target_dependency_sections() {
    let offenders: Vec<String> = cargo_toml()
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("[target.") && line.ends_with("dependencies]"))
        .map(str::to_string)
        .collect();
    assert!(
        offenders.is_empty(),
        "内核不得有 [target.*dependencies] 段（平台库须住在 assistant-vault-platform）：\n{}",
        offenders.join("\n")
    );
}

#[test]
fn dev_dependencies_stay_out_of_the_criterion() {
    let dev = section_keys(cargo_toml(), "[dev-dependencies]");
    let expected: BTreeSet<String> = DEV_DEPENDENCIES
        .iter()
        .map(|krate| krate.to_string())
        .collect();
    assert_eq!(
        dev, expected,
        "dev 依赖不参与 G2 判据，但测试支撑依赖必须保留"
    );
    assert!(
        section_keys(cargo_toml(), "[dependencies]").is_disjoint(&dev),
        "dev 依赖不得同时出现在 [dependencies]"
    );
}
