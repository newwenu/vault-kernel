# 保险库内核（assistant-vault）

密码库（vault）的领域内核：纯 Rust 库，不含平台库、不读系统目录、不持有界面状态。
本仓是独立自持的 workspace —— 单独检出即可构建、测试、跑门禁，不依赖产品仓的检出与产物。

- 版本线：`0.2.0`（取值权归本仓，见 [CHANGELOG.md](./CHANGELOG.md)）
- 许可：MIT（见 [LICENSE](./LICENSE)）

## 快速开始

前置：

- Rust stable（`edition = 2021`）
- Node ≥ 20（门禁脚本用，见 [package.json](./package.json) 的 `engines`）
- Windows 上另需 `OPENSSL_DIR` 指向静态 OpenSSL 安装树根 —— SQLCipher 的 bundled 构建由
  `libsqlite3-sys` 编译，找不到该变量会直接 panic。把 [.cargo/config.toml.example](./.cargo/config.toml.example)
  复制为 `.cargo/config.toml`（已被忽略、不进仓库）后填本机路径；Linux 装 `libssl-dev` + `pkg-config`、
  macOS 走 CommonCrypto，都不需要这个文件。

```powershell
cargo build --all-features     # 构建
cargo test  --all-features     # 全量用例
npm run check                  # 六段门禁（本地单入口）
```

## 门禁

单入口 `npm run check` 顺序跑六段，逐段汇报、末尾汇总失败段（不因首段判红就跳过其余段）：

| 段 | 命令 | 判什么 |
| --- | --- | --- |
| 1 格式 | `cargo fmt --all -- --check` | 格式零差异 |
| 2 静态检查 | `cargo clippy --all-targets --all-features -- -D warnings` | 零告警 |
| 3 测试 | `cargo test --all-features` | 全量用例 |
| 4 契约自洽 | `node scripts/contract.mjs verify` | DTO 声明集合与生成物确定性 |
| 5 文档边界 | `node scripts/check-docs.mjs` | 文档内本机绝对路径（盘符路径、`file:` 协议地址）零命中 |
| 6 依赖自洽 | `node scripts/check-deps.mjs` | 清单里的全部路径引用落在本仓内 |

两档入口：`npm run check` 全量六段（本地默认）；`npm run check:gate` 只跑 4–6 段，
供 CI 在编译类三段已分步跑过时使用。单段也可直接跑，用于定位失败段。
判据细节见 [docs/CONTRIBUTING.md](./docs/CONTRIBUTING.md) §4。

## 目录结构

| 路径 | 内容 |
| --- | --- |
| `src/` | 内核本体：`api` 用例面 → 领域模块 → 机制模块 → 契约面，依赖单向向下 |
| `crates/vault-crypto` | 加密原语工具 crate（无状态、无平台依赖） |
| `crates/vault-platform` | 平台适配器 crate：本仓唯一持有平台库的成员，按 target 段择一实现端口 |
| `tests/` | 集成用例与门禁断言（分层、端口目录、公开面、文档边界、编译期路径等） |
| `scripts/` | 门禁脚本与磁盘回收工具 `target-gc.mjs` |
| `docs/` | 架构、契约、参与指南与文档纪律 |
| `target/` | 构建产物（已忽略） |

模块分层、端口清单与安全域分区见 [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md)；
端口目录的唯一真源是 `src/port/mod.rs` 的 `PORTS` 表。

## 特性门控

| 特性 | 作用 |
| --- | --- |
| `test-support` | 编译 `src/test_support`（`TestScope` 夹具），并打开依赖它的一组集成用例目标 |
| `slow-tests` | 标记耗时用例 |
| `git-tests` | 标记需要本机 git 的同步用例 |

## 文档

| 文档 | 内容 |
| --- | --- |
| [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md) | 模块分层、端口与适配器、装配面、安全域分区、特性门控 |
| [docs/CONTRACT.md](./docs/CONTRACT.md) | DTO 契约的生成与校验 |
| [docs/CONF-CONTRACT.md](./docs/CONF-CONTRACT.md) | `vault-config.json` 落盘契约 |
| [docs/CONTRIBUTING.md](./docs/CONTRIBUTING.md) | 提交、评审、变更记录与门禁 |
| [docs/principle/CODE-SPLIT-PRINCIPLE.md](./docs/principle/CODE-SPLIT-PRINCIPLE.md) | 代码拆分原则（镜像） |
| [CHANGELOG.md](./CHANGELOG.md) | 内核版本线与变更记录 |

`docs/store/`、`docs/analysis/`、`docs/archived/`、`docs/achievement/` 四个目录各带 `.gitkeep`：
分别是活跃文档、预先分析、存档与待归档的落点。

文档只描述内核自身：不写产品仓的目录布局、不写本机绝对路径、不引用外链；仓内引用一律相对路径。

## 与产品仓的关系

产品仓以门面 crate 重新导出本仓公开面，宿主装配层构造端口实现、注入配置根。
内核版本线独立，与产品版本互不推导。