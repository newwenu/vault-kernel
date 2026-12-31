// 应用标识符注入（I133j S9 / D39 ①）：取值规则逐字镜像产品仓 `assistant-config/build.rs` 的
// 同名段——同样的环境变量名、同样的字符集校验、同样的 `rustc-env` 注入。
// 漂移由产品仓的一条对拍断言兜底。
fn main() {
    println!("cargo:rerun-if-env-changed=ASSISTANT_IDENTIFIER");
    if let Ok(value) = std::env::var("ASSISTANT_IDENTIFIER") {
        assert!(!value.is_empty(), "ASSISTANT_IDENTIFIER 不得为空");
        assert!(
            value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_')),
            "ASSISTANT_IDENTIFIER 只允许字母数字与 -._：{value}"
        );
        println!("cargo:rustc-env=ASSISTANT_IDENTIFIER={value}");
    }
}
