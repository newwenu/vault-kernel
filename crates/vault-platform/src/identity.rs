//! 应用标识符：生物识别命名空间（Windows Hello 凭据名 / 钥匙串 service 名）的唯一来源。
//!
//! 求值规则逐字镜像产品仓 `assistant-config` 的同名常量：编译期 `option_env!` + 缺省
//! `"com.assistant"`，取值由本 crate 的 `build.rs` 注入。不得改成运行期 `env::var`——
//! 宿主侧规则要求标识符只在构建期求值。两份拷贝的漂移由产品仓对拍断言兜底。

pub const APP_IDENTIFIER: &str = match option_env!("ASSISTANT_IDENTIFIER") {
    Some(value) => value,
    None => "com.assistant",
};
