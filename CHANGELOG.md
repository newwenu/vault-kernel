# 保险库内核变更记录

本文件只记内核版本线（I133h 规格 §5 D3）：一条变更 = 一个 `## <版本> — <日期>` 标题，
加五字段（来源 / 消费者 / 契约 / 格式 / 档位）与一行理由。版本号取内核
`[workspace.package].version`，与产品仓版本线互不推导。

## 0.2.2 — 2026-01-01

按安全基线收紧规格（`docs/store/I01-security-baseline-hardening-spec.md`）处置三份分析里的
「不碰落盘格式、不扩公开面、不加依赖」项：新增仓根 `.gitattributes`（`* text=auto eol=lf`），
内核仓的索引与工作树行尾统一为 LF，本机 `core.autocrlf` 不再生效；`open_dek` 的中转明文改由
`Zeroizing` 持有，DEK 明文不再残留在已释放堆上；内核与 crypto 两个 crate 根加
`#![deny(unsafe_code)]`，唯一的生产 unsafe（`SecureString::drop` 原地零化）加定点豁免；CI 矩阵补
macOS 平台，让平台支首次进入编译面；同步的 `validate_meta_identity` 把版本读取提到布局校验之前，
新版本仓库不再被误报为「含禁用文件」。

行为变更一处：远端无 `.vault-meta` 且带杂项文件时，错误码由 `RepositoryContainsForbiddenFile`
改为 `NotInitialized`——远端根本不是保险库时报「未初始化」更准。同时 `.tmp` 自愈不再覆盖
版本过新的仓库，v3 仓库一律在读到版本时早退，这是有意为之。

- 来源：内核自主
- 消费者：产品装配, 零界面装配
- 契约：不变
- 格式：无
- 档位：1
- 理由：只收紧 lint、行尾口径与同步错误的判定次序，公开面与落盘格式均未变，故按档 1。

## 0.2.1 — 2026-12-31

按代码质量审计（`docs/store/code-quality-audit.md`）处置可达缺陷：条目 id 校验收到唯一咽喉点
`entry_file_path`，`decode_entry_content` 与冲突解决导入同口径校验，畸形或越界 id 返回
`EntryCorrupted` 而不再拼出仓库外路径、也不再用未认证字段触发 AAD 断言；仓库布局校验进入前先清
残留 `.tmp`，`write_atomically` 失败清理暂存；落盘统一到 `durable_write`（暂存 + 文件同步 +
rename + 父目录同步）；`VACUUM INTO` 路径转义单引号；`rekey` 改用恒定时间比较；manifest 条目 id
纳入校验；备份库生物识别失败原因按时间戳淘汰；锁定态审计日志降为 `debug`。

门禁同批收为五段：删除恒返回 0 的 `scripts/contract.mjs`，契约判据并入第 3 段
`cargo test --all-features` 的 `contract_bindings`，`contract:gen` / `contract:check` 两个 npm
入口随之下线。

- 来源：内核自主
- 消费者：产品装配, 零界面装配
- 契约：不变
- 格式：无
- 档位：1
- 理由：只收紧入参校验与落盘耐久性、并下线不判任何判据的契约脚本，公开面与落盘格式均未变，故按档 1。

## 0.2.0 — 2026-12-31

S9 子仓自持闭环 + 内核转入本仓独立开发：内核不再持有任何指向子仓之外的 path 依赖，
crypto、conf 机制、testkit、契约工具与平台实现全部落在子仓自有成员内；落点、门禁与
回收工具按「单独检出即可构建、测试、清理」收口——根目录的本地落点（IDE 配置与规则、
参考项目检出、临时备份）纳入忽略，文档门禁收窄为只判本机绝对路径，依赖门禁扩到清单
里的全部路径引用（依赖条目、目标定义、构建脚本、工作区成员），新增 `docs/analysis/`
占位目录与 `scripts/target-gc.mjs` 磁盘回收脚本，变更记录改为人工约定、门禁由七段收为六段。

- 来源：内核自主
- 消费者：产品装配, 零界面装配
- 契约：破坏
- 格式：无
- 档位：4
- 理由：`error` 与 `vault_crypto` 迁入成员 crate `crates/vault-crypto`、平台实现迁入嵌套成员 `crates/vault-platform`，`port` 段六个 trait 文件的依赖面与 `dto` / `shared` 段的引用面随改道整体改名，属公开面破坏；同一条版本线内的门禁与落点收口本身为档 1，按最高档取 4。三格式常量未变，故格式按「无」。

## 0.1.0 — 2026-12-30

S7a 收口时的公开面快照：目录形态独立（形态 C）落地，内核首次拥有可追溯的变更记录。

- 来源：内核自主
- 消费者：产品装配, 零界面装配
- 契约：不变
- 格式：无
- 档位：1
- 理由：目录自持 workspace 根属仓库形态改动，公开面未变，故按档 1 建档。