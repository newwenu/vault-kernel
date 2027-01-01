# 参与内核开发

本仓是独立自持的 workspace：检出本目录即可构建、测试、跑门禁，不需要产品仓的检出。

## 1 提交与评审

- **一次提交一个变化原因**：纯搬移（只改路径与导入）与语义改动分开提交，便于回滚与定位。
- **改动面自证**：提交说明写清「改了哪些层、为什么、门禁结果」；跨层改动要说明依赖方向为何仍然单向。
- **公开面先定后改**：`api` 的签名、`dto` 的字段、`port` 的能力集属于契约面，改动前先确认消费者。
- **不引入未声明的依赖**：直接依赖是等值白名单，新增依赖要先改白名单与判据说明。
- **评审看判据不看行数**：拆分是否必要按 [principle/CODE-SPLIT-PRINCIPLE.md](./principle/CODE-SPLIT-PRINCIPLE.md) 判，
  行数只是初筛。

## 2 变更记录（`CHANGELOG.md`）

一条变更 = 一个 `## <版本> — <日期>` 标题 + 五字段 + 一行理由。

| 字段 | 取值 |
| --- | --- |
| 来源 | 内核自主 / 端口缺口 / 契约调整 / 缺陷回流 |
| 消费者 | 产品装配 / 零界面装配 / 外部消费者（可多选，逗号分隔） |
| 契约 | 破坏 / 不变 |
| 格式 | 无 / 不兼容 |
| 档位 | 1 / 2 / 3 / 4 |
| 理由 | 一行，说明为什么取这个版本档位 |

规则（本仓无脚本判据，由评审时人工核对）：

- 标题版本号必须等于 `[workspace.package].version`。
- 版本号未变时**不得新增标题**；版本号变化时条目数必须同步增加。
- 同一版本号不得出现两个标题。
- 理由行不得出现本条版本号以外的版本号，也不得用「跟随产品版本」一类措辞——内核版本的取值理由
  必须能脱离产品版本独立解释。
- 来源不是「内核自主」时，理由行要点名触发点（端口名 / 用例面路径 / 用例名）。

## 3 版本线

内核版本线独立：版本号在根清单的 `[workspace.package]` 里，取值权归本仓，与产品仓版本互不推导。
发布口径只由本仓的变更记录决定，不看产品仓的发布节奏。

## 4 目录内门禁

构建前置：Windows 上 SQLCipher 的 bundled 构建需要 `OPENSSL_DIR`，否则 `libsqlite3-sys` 的
build script 直接失败。把本目录的 `.cargo/config.toml.example` 复制为 `.cargo/config.toml`
（已被忽略、不进仓库），填本机的静态三元组安装树根；Linux / macOS 删掉该行即可（系统 OpenSSL
或 CommonCrypto 已够用）。CI 由 workflow 自行装库并注入同名变量，不依赖这个文件。

macOS 前置结论：不需要手工注入 `OPENSSL_DIR`——`bundled-sqlcipher` 的 OpenSSL 由 `openssl-sys`
自行定位，runner 镜像自带 Homebrew OpenSSL。该结论以 macOS 段首次全绿为准；若该段因找不到
OpenSSL 判红，按 Windows 同法在该 runner 上注入 `OPENSSL_DIR`，并把结论回写到本行。

行尾口径：仓根 `.gitattributes` 声明 `* text=auto eol=lf`，索引与工作树一律 LF，本机
`core.autocrlf` 不再生效。本仓全是源码、文档与脚本，没有字节敏感文件，不需要 `-text` 兜底；
保险库仓（`.enc` / `.vault-meta` 拒绝行尾转换）的口径随落盘格式批次落地。

单入口 `npm run check`，顺序执行各段、逐段汇报，末尾汇总失败段列表（不因首段判红就跳过其余段，
一次运行照亮全部错误面）。下表是本仓门禁段的唯一清单，其余文档只指路不复述：

| 段 | 命令 | 判什么 |
| --- | --- | --- |
| 1 格式 | `cargo fmt --all -- --check` | 格式零差异 |
| 2 静态检查 | `cargo clippy --all-targets --all-features -- -D warnings` | 零告警（含 `workspace.lints` 的 deny 项） |
| 3 测试 | `cargo test --all-features` | 全量用例（含 `required-features` 门控目标；契约自洽的 `contract_bindings` 在此段执行） |
| 4 文档边界 | `node scripts/check-docs.mjs` | `docs/**/*.md` 与仓根 `README.md` 里本机绝对路径（盘符路径、`file:` 协议地址）零命中 |
| 5 依赖自洽 | `node scripts/check-deps.mjs` | 清单里的全部路径引用（依赖条目、目标定义、构建脚本、工作区成员）落在本仓内 |
| 6 错误静默 | `node scripts/check-silent-errors.mjs` | `src/**` 与 `crates/*/src/**` 生产代码里可失败调用的错误值不被丢弃：丢弃处必须有日志、审计或错误传播，否则须在脚本 `EXEMPTIONS` 登记理由 |

两档入口：`npm run check` 全量（本地默认）；`npm run check:gate` 用 `--skip-build` 跳过编译类段，用于 CI——
编译类段在 workflow 里已分步跑过，再跑一遍只是重复编译与重复判据。

单段也可直接跑（例如 `node scripts/check-docs.mjs`），用于定位失败段。契约判据没有独立脚本，
单独核对时直接跑 `cargo test --features test-support --test contract_bindings`（见 [CONTRACT.md](./CONTRACT.md) §4）。

只放「目录内可判」的门禁：需要两侧对拍或产品仓视角的判据（同源比对、子仓在场、消费清单、变更档位）
留在产品仓门禁，本仓不重复实现。

lint 配置面（`clippy.toml`）归本仓自治，内容只反映本仓自身的直接依赖闭包：`disallowed-methods` /
`disallowed-types` 的路径只能写在直接依赖该 crate 的源码里，未依赖的 crate 路径在本仓永不命中，
故不承载本仓用不到的条目；本仓引入某依赖时，该依赖下的禁列条目须同批补齐。这份配置只服务本仓
目录内的 clippy，条目增减按本仓依赖面判断。

## 5 文档纪律

- 文档只描述内核自身：不写产品仓的目录布局与文件位置，与产品仓的关系用文字表述。
- 不写本机绝对路径（盘符、用户目录、工具链安装位置）；仓内引用一律相对路径。
- 不写外链；需要外部依据时用文字说明「依据某规范」，不贴地址。
- 拆分判据只引用原则文件，不复述条款。
- `docs/` 下的活跃目录放规格与计划；存档目录冻结不再修改，活跃文档不指向存档目录。