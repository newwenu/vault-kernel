# 保险库内核（assistant-vault）

密码库（vault）的领域内核：纯 Rust 库，不含平台库、不读系统目录、不持有界面状态。
宿主（产品装配层、零界面装配层）负责构造端口实现与配置根，再把它们注入内核。

## 分层（自上而下）

| 层 | 模块 | 职责 |
| --- | --- | --- |
| 用例面 | `api` | 对外用例入口，只做参数校验与领域编排，不接触环境 |
| 领域模块 | `security_db` / `vault_file` / `audit` / `biometric` / `clipboard_lease` / `lifecycle` / `password_strength` / `recovery_key` / `ssh_key` / `sync_engine` / `plaintext_export` / `shared` | 密码库语义：加密落盘、审计、剪贴板租约、会话生命周期、强度评估、恢复密钥、SSH 密钥、同步编排 |
| 机制模块 | `conf_group` / `json_config` / `atomic_write` / `conf_lock` / `paths` / `conf_store` / `clock` | 配置组加载与原子写、按组锁、根解析、时钟 |
| 契约面 | `dto` / `types` / `port` / `conf` / `storage_section` | DTO、错误类型、端口声明、配置组 trait |
| 测试支撑 | `test_support`（`test` 或 `test-support` 特性下编译） | `TestScope` 夹具，只供本仓测试 |

依赖方向单向：`api` → 领域 → 机制 → 契约面。端口实现住在宿主侧的适配器 crate，
内核只声明能力与错误分类；内核源码不出现平台库标识。

## 端口清单入口

端口目录的唯一真源是 `src/port/mod.rs` 的 `PORTS` 九行表，每行七列：
`kind` / `contract` / `capabilities` / `error` / `double` / `production` / `consumers`。

| # | 端口 | 形态 | 生产实现 |
| --- | --- | --- | --- |
| 1 | `Clock` | trait | 内核内 `SystemClock`（纯库，无平台依赖） |
| 2 | `Roots` | 值对象 `VaultRoots` | 装配层构造 |
| 3 | `ConfStore` | trait | 内核内 `VaultConfStore` |
| 4 | `SecretStore` | trait | 平台 crate，三支按 target 择一 |
| 5 | `BiometricGate` | trait | 平台 crate，三支按 target 择一 |
| 6 | `Clipboard` | trait | 平台 crate |
| 7 | `SshAgent` | trait | 平台 crate |
| 8 | `SyncTransport` | trait | 宿主同步适配器 |
| 9 | `AuditSink` | 不建端口 | 直写自有库（审计不接触环境） |

`tests/port_catalog.rs` 断言九行齐全、七列非空、能力集只增不删。

## 文档索引

- [ARCHITECTURE.md](./ARCHITECTURE.md)：模块分层、端口与适配器、装配面、安全域分区、特性门控
- [CONF-CONTRACT.md](./CONF-CONTRACT.md)：`vault-config.json` 落盘契约
- [CONTRACT.md](./CONTRACT.md)：DTO 契约的生成与校验
- [CONTRIBUTING.md](./CONTRIBUTING.md)：提交、评审、变更记录与门禁
- [principle/CODE-SPLIT-PRINCIPLE.md](./principle/CODE-SPLIT-PRINCIPLE.md)：代码拆分原则镜像

## 与主仓的关系

本仓是产品仓的密码库内核子仓，以独立 workspace 根自持构建与测试：单独 clone 本仓即可跑完整门禁，
不依赖产品仓的检出与构建产物。产品仓以门面 crate 重新导出本仓公开面，宿主装配层构造端口实现、
注入配置根。内核版本线独立（见 `CHANGELOG.md`），与产品版本互不推导。

本仓文档只描述内核自身：不写产品仓的目录布局、不写本机绝对路径、不引用外链。

## 目录内门禁

单入口 `npm run check` 依次跑七段：`cargo fmt --check` → `cargo clippy --all-targets --all-features -- -D warnings`
→ `cargo test --all-features` → 契约自洽 → 变更记录 → 文档边界 → 依赖自洽。
逐段汇报、末尾汇总，一次运行照亮全部失败段。CI 里编译类三段已分步跑过，最后一步用
`npm run check:gate` 只跑不重复编译的四段。