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

规则：

- 标题版本号必须等于 `[workspace.package].version`；两者不一致即判红。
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

单入口 `npm run check`，七段顺序执行、逐段汇报，末尾汇总失败段列表（不因首段判红就跳过其余段，
一次运行照亮全部错误面）：

| 段 | 命令 | 判什么 |
| --- | --- | --- |
| 1 格式 | `cargo fmt --all -- --check` | 格式零差异 |
| 2 静态检查 | `cargo clippy --all-targets --all-features -- -D warnings` | 零告警（含 `workspace.lints` 的 deny 项） |
| 3 测试 | `cargo test --all-features` | 全量用例（含 `required-features` 门控目标，已覆盖契约自洽） |
| 4 契约自洽 | `node scripts/contract.mjs verify` | DTO decl 集合与确定性（见 [CONTRACT.md](./CONTRACT.md)）；无外部锚点时判据已由第 3 段的 `contract_bindings` 跑过，故不重跑 `cargo test`，只保留独立失败面 |
| 5 变更记录 | `node scripts/check-changelog.mjs` | 版本线同步、五字段、理由可解释 |
| 6 文档边界 | `node scripts/check-docs.mjs` | 六件齐备、无产品仓路径 / 绝对路径 / 外链、镜像声明段逐字 |
| 7 依赖自洽 | `node scripts/check-deps.mjs` | path 型依赖全部落在本仓内 |

两档入口：`npm run check` 全量七段（本地默认）；`npm run check:gate` 只跑 4–7 段，用于 CI——
编译类三段在 workflow 里已分步跑过，再跑一遍只是重复编译与重复判据。

单段也可直接跑（例如 `node scripts/check-docs.mjs`），用于定位失败段；`node scripts/contract.mjs verify`
不带 `--covered` 时会真的重跑 `cargo test`，供单独核对契约时用。

只放「目录内可判」的门禁：需要两侧对拍或产品仓视角的判据（同源比对、子仓在场、消费清单、变更档位）
留在产品仓门禁，本仓不重复实现。

## 5 文档纪律

- 文档只描述内核自身：不写产品仓的目录布局与文件位置，与产品仓的关系用文字表述。
- 不写本机绝对路径（盘符、用户目录、工具链安装位置）；仓内引用一律相对路径。
- 不写外链；需要外部依据时用文字说明「依据某规范」，不贴地址。
- 拆分判据只引用原则文件，不复述条款。
- `docs/` 下的活跃目录放规格与计划；存档目录冻结不再修改，活跃文档不指向存档目录。