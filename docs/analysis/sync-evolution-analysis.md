# 同步层演进分析：数据形态扩展与 git 后端选型

> 定位：本文是 `docs/analysis/reference-gap-analysis.md` 的专题下钻，只回答两个问题——
> (1) 同步仓库除「条目 + 元数据」外还能装下哪些数据形态，准入判据是什么；
> (2) 传输层要不要从「外调 git 命令」换成「内嵌 git crate」。
> 缺口编号 `G1` / `G6` / `G10` / `G11` 沿用主文档，本文不另起编号；本文新增的候选缺口记 `N1`–`N3`，
> 并入主文档时按主文档规则顺延取号。判据以代码为准，本文不复述门禁文本。

## 1 结论

| 结论 | 依据 | 落点 |
| --- | --- | --- |
| 数据形态能扩，但只放行「可加密 + 可确定性序列化 + 可条目级寻址」三类齐备的形态 | 仓库是 git 传输层，字节级 diff 与冲突裁决是它的基本约束 | §3 |
| 值得扩的是 3 类：条目级附件、条目级大对象分块、仓库级共享元数据 | 与参考项目对照后，这三类是真实诉求且能守住判据 | §4.1–§4.3 |
| 不进仓库的是 4 类：搜索索引、回收站对象池、缩略图缓存、审计日志 | 都是「本机态」，入仓只带来不可裁决冲突与明文旁路 | §4.5 |
| **扩展任何新目录形态之前，先修一处次序问题**：版本判定要提到布局校验之前 | 现在 `check_repository_layout` 先跑，未来版本仓库带新目录时旧内核报「含禁用文件」而不是「版本过新」 | §6 |
| git 后端保持外调 CLI，不换 libgit2 / gix | 「去掉外部 git 依赖」这个诉求换 gix 也达不成；libgit2 能力面是本仓所需面的严格超集但超集部分用不上；换后端要重做 27 个端口方法与 13 态映射 | §7 |
| 删除不需要新数据形态 | 删除已在 manifest 与 git 历史里留痕，自建 tombstone 等于自建第二份历史 | §4.4 |

一句话：**形态可以扩，传输层不要动；扩形态的前置是先修版本判定次序。**

## 2 现状基线

### 2.1 同步数据集与三道闸门

| 路径 | 载体 | 说明 |
| --- | --- | --- |
| `.vault-meta` | `VaultMetaFileV2`（`src/vault_file/types.rs`） | `version` / `vault_id` / `dek_version` / `cipher` / `slots` / `manifest` / `recovery_backup` / `integrity` |
| `entries/<id>.enc` | `EntryFileV2` 外层 + `EntryBlobV2` 内层 | 外层明文头带 `revision` / `dek_version` / `cipher`，内层整体 AEAD |
| `.gitignore` | `MINIMAL_GITIGNORE` 常量（`src/vault_file/mod.rs`） | 由内核自己写，不读用户配置 |

三道闸门决定「仓库里能出现什么」：

1. **布局白名单**（`check_repository_layout`，`src/vault_file/mod.rs`）：顶层只认
   `.vault-meta` / `.gitignore` / `.git` / `entries/`；`entries/` 内只认**文件**且必须以 `.enc` 结尾；
   其余一律 `RepositoryContainsForbiddenFile`。校验前先 `clean_temp_files` 自愈崩溃残留的 `.tmp`。
2. **本机态排除**（`MINIMAL_GITIGNORE`，同文件）：`security.db` / `-wal` / `-shm`、`backups/`、
   `.audit/`、`vault-config.json`、`recovery/`、`*.tmp`。
3. **manifest 逐条比对**（`verify_manifest`，`src/vault_file/meta.rs`）：manifest 每条列
   `id` + `sha256` + `dek_version`，缺文件或多文件都判 `VaultManifestMismatch`。

合起来是一句话：**仓库里能出现什么由白名单决定，不由黑名单决定。** 这直接决定了「加一种数据形态」
的成本——不是「写个新文件」，而是「改白名单 + 改闸门 + 改迁移」。

### 2.2 落盘格式的可扩展点

| 字段 | 现状 | 扩展余量 |
| --- | --- | --- |
| `EntryFileV2.revision` | `i64`，随每次写自增，参与 AAD | 已在头里，可作为「同 revision 不同内容」的冲突判据 |
| `EntryBlobV2.custom_fields` | `name` / `value` / `is_secret` 三元组 | 可承载小结构，但**不适合承载二进制**（内层整体 AEAD，改一个字节要重写整个 blob） |
| `EntryBlobV2.tags` | `Vec<String>`，无层级 | 层级/分组是 G3 的事，与同步形态无关 |
| `VaultMetaFileV2.manifest` | 只列条目 | 加任何新对象都要扩 manifest，否则新对象**不受完整性保护** |
| `VaultMetaFileV2.slots` | 单 slot 且只认 password（G7） | 与同步形态正交 |

`manifest` 那一行是本文最关键的观察：**任何进仓库的新对象，如果不进 manifest，就等于绕过了
完整性三层防护里的中间一层**，比「没有附件功能」更糟。

### 2.3 传输端口的能力面

| 面 | 现状 | 位置 |
| --- | --- | --- |
| 方法数 | 27 个，全部围绕 git 语义（pull / push / 冲突 / 历史 / remote 管理） | `src/port/sync.rs` |
| 仓库状态 | `RepositoryState` 13 态（含 `Am` / `Mailbox` / `Stash` / `Unknown`） | `src/types/sync.rs` |
| 错误面 | 两变体：`GitCli(String)`、`GitFailed { code, stderr }` | `src/port/sync.rs` |
| 冲突裁决 | 逐文件 local / remote / mergeBoth；`.vault-meta` 单独走 `resolve_meta_conflict` | `src/sync_engine/history.rs` |
| 待确认删除 | `PendingRemovals` 只存内存（`Mutex<Option<_>>`），无拒绝出口 | `src/sync_engine/mod.rs` |

## 3 数据形态的准入判据

新增一种落盘形态，必须同时满足 A/B/C；触犯 D 直接否决。

| 判据 | 内容 | 为什么是本仓的硬约束 |
| --- | --- | --- |
| A 可加密 | 每个落盘单元独立 AEAD，AAD 至少绑 `id` / `category` / `revision` / `dekVersion` | 本仓是条目级 AEAD（`crates/vault-crypto/src/vault_crypto/mod.rs`），形态若只能整库加密，会退回「改一个字节重写全库」 |
| B 可确定性序列化 | 同一逻辑内容必须产出同一串字节 | 否则 git 每次提交都产生假 diff，冲突检测退化成「永远冲突」 |
| C 可条目级寻址 | 冲突必须能定位到单个文件，且文件名能反解出对象 id | 当前自动裁决的前提就是「冲突粒度 = 文件粒度 = 条目粒度」，`resolve_conflict` 靠 `parse_entry_id` 把路径反解回 id（`src/sync_engine/preview.rs`） |
| D 否决 | 引入跨单元引用或顺序依赖（一个对象的正确性依赖另一个对象的存在） | 跨单元引用会让「部分同步」变成「静默损坏」：git 是整体 merge，但 manifest 校验是逐条比对，缺一半就整仓判红，且**无法告知缺的是哪一半** |

判据 C 是很多人会漏的一条：把附件塞进 `EntryBlobV2` 内层（base64）能过 A 和 B，但过不了 C——
冲突粒度变成「整条目」，用户为了一个 5 MB 附件冲突必须裁决密码字段。这就是 §4.1 要单列的原因。

## 4 可扩展的数据形态

### 4.1 条目级附件（G1 下钻）

现状：无。`EntryBlobV2` 只有扁平文本字段；`entries/` 下只认 `*.enc` 单层文件，子目录直接判禁用文件。

外部参考：

| 参考项目 | 做法 | 可借点 |
| --- | --- | --- |
| vaultwarden | 附件存独立表 + 独立 blob 存储，与 cipher 表解耦 | 「附件独立于条目行」这个建模方向 |
| keepassxc | KDBX 内二进制附件 + `streams/` 流式读写 | 流式而非全量读入内存（与 G6 同一落点） |
| bitwarden-sdk | `sdk-schemas` 里附件是独立契约对象 | 附件要有自己的 DTO 与生命周期，不寄生在条目 DTO |

两种落点对比：

| 落点 | 白名单改动 | 冲突粒度 | 完整性 | 体积 |
| --- | --- | --- | --- | --- |
| `entries/<id>.enc` 内嵌 base64 | 零改动 | 整条目（过不了判据 C） | manifest 已覆盖 | base64 膨胀约 33%，且改附件重写整条目 |
| `entries/<id>/<sha256>.enc` 子目录 | 改 `check_repository_layout`：`entries/` 下允许「一层的 `*.enc` 或 `<id>/` 子目录」，子目录内只认 `*.enc` | 单附件（满足 C） | **必须扩 manifest**，否则附件不受完整性保护 | 按需读，可去重 |

处置口径：走子目录方案，且**必须扩 manifest**。落地要动四处：

1. `EntryFileV2` 加 `attachments: Vec<AttachmentRef>`（`sha256` / `name` / `size` / `is_secret` / `created_at`），
   附件本体单独落盘；`AttachmentRef` 只存元信息，不存内容。
2. `check_repository_layout` 放开 `entries/<id>/` 一层子目录，但**仍禁止再深一层**，并把「子目录名必须是
   合法 entry id」写进校验（复用 `is_safe_entry_id`）。
3. `VaultManifest` 扩成 `entries` + `objects` 两段（或 `entries` 条目内嵌 `attachments` 的 `sha256` 列表），
   `verify_manifest` 同时校验两段。
4. 新增审计事件（附件增删读），detail 只写 `path_digest`，不写文件名原文。

验收：附件往返（导出 → 拉取 → 解密 → 字节相等）；附件被篡改一字节 → `VaultManifestMismatch`；
条目删除后其附件目录不留孤儿；`entries/<id>/../x.enc` 这类越界路径被判 `EntryCorrupted`。

### 4.2 条目级大对象分块（G6 下钻）

现状：`read_all_entries` 一次性把全仓条目读进内存；单条目也无大小上限。

外部参考：keepassxc `streams/` 的流式读写、rage 的流式解密（分块 AEAD 而非整文件 AEAD）。

处置口径：与 G6 合并处置，**不要为分块单独引入新文件后缀**。分块属于「单个 `.enc` 内部的事」：
文件格式内部改成「头 + N 个 chunk 记录」，每个 chunk 独立 AEAD 且 AAD 追加 `chunkIndex`，
这样既满足判据 A（单元级 AEAD），也不改白名单（满足最小改动）。

验收：超大对象（设定上限，如单条目 64 MB）能边读边解密且峰值内存不随对象大小线性增长；
chunk 顺序被调换 → 解密失败而非静默错位。

### 4.3 仓库级共享元数据

现状：`vault-config.json` 被 `MINIMAL_GITIGNORE` 显式排除，`VaultConf` 里混着两类字段——
本机偏好（`vault_auto_lock_minutes` / `vault_clipboard_clear_seconds` / 三个 `vault_ssh_*`）与
仓库语义（`vault_sync_remote_url`）。前者不该跨设备同步，后者本来就在 `.vault-meta` 或 git remote 里。

外部参考：gopass 的 `config.yml` + `.gpg-id` 在 store 层而非 backend 层；keepassxc 的 KDBX `Meta`
段承载自定义数据（custom data / custom icons）。

处置口径：**暂不新增 `settings.enc`**。理由是现有两类字段都有归属，没有第三类真实诉求：

| 字段类 | 归属 | 结论 |
| --- | --- | --- |
| 本机偏好 | 本机 `vault-config.json`（不入库） | 保持 |
| 仓库语义（`cipher` / `dek_version`） | `.vault-meta` | 已有 |
| 远程地址 | git remote | 已有 |

若将来出现「必须跨设备一致且不属于条目」的配置（例如全库级密码生成策略、全库级 HIBP 开关），
再新立 `settings.enc`，并按 §5 的七处清单落地。**不要**把 `vault-config.json` 整体入库。

### 4.4 条目的历史快照与删除留痕：不自建

现状：删除 = 文件消失 + manifest 减一条；`list_deleted_entry_ids` 在 DB 侧留 tombstone，
`export_all_entries` 按它删文件（`src/sync_engine/export.rs`）。

结论：**仓库侧不需要 tombstone 文件、不需要 `deleted/` 目录、不需要自建快照**。三件事 git 已经全给了：

| 需求 | git 已提供 | 本仓已有的用法 |
| --- | --- | --- |
| 谁在何时删了什么 | `git log --diff-filter=D` | `SyncTransport::log` |
| 删除能否撤销 | 从历史 commit 取回文件 | `SyncTransport::show_file`（冲突裁决已用 `:3` 引用） |
| 条目历史版本预览 | `log` + `show_file` | `src/sync_engine/history.rs` |

自建快照等于自建第二份历史，且两份历史一旦不一致（例如 `force_push` 后 git 历史被覆盖而自建快照还在），
就出现「两个真相」。这是 §3 判据 D 的典型触犯。

留一个真实缺口（`N1`）：**待确认删除只有接受路径，没有拒绝路径**。`push` 与 `sync_now` 在
`pending_removals()` 非空时直接早返回 `PendingRemovals`（`src/sync_engine/pull_push.rs`），
唯一出口是 `confirm_removals`；而 `pending_removals` 只存内存，重启即丢——用户「拒绝远端删除」
只能靠杀掉进程。处置：加 `reject_removals`（清 pending 且不删本地），并把 pending 落进本机库
（不入仓库），使「待裁决」跨重启可见。验收：拒绝后 `push` 可正常完成且本地条目仍在。

### 4.5 明确不进仓库的四类

| 形态 | 为什么不进 | 判据 |
| --- | --- | --- |
| 搜索索引 / 倒排表 | 派生数据，可由条目重建；入仓会因重建时序不同产生无意义冲突 | 判据 D（跨单元引用）+ B（非确定性） |
| 回收站对象池 | 与 git 历史重复（§4.4） | 判据 D |
| 缩略图 / 预览缓存 | 派生数据，且是明文旁路风险（缩略图可能含明文片段） | 判据 A（缓存难保证每单元独立 AEAD） |
| 审计日志 | 本机态；`MINIMAL_GITIGNORE` 已排除 `.audit/` | 既有决策，不重开 |

## 5 新增形态的准入清单

任何进仓库的新形态，都要过这张表；漏一处就会出现「功能能跑但完整性有洞」。

| # | 位置 | 现状 | 新增形态要改什么 |
| --- | --- | --- | --- |
| 1 | `check_repository_layout`（`src/vault_file/mod.rs`） | 顶层 4 项 + `entries/*.enc` | 加白名单项；子目录层级与命名规则 |
| 2 | `MINIMAL_GITIGNORE`（同文件） | 已排除 7 类本机态 | 确认新形态不是本机态；若是，加到排除表 |
| 3 | `VaultManifest`（`src/vault_file/types.rs`） | `count` + `entries[{id, sha256, dek_version}]` | 扩出对象段或条目内嵌引用列表 |
| 4 | `verify_manifest`（`src/vault_file/meta.rs`） | 逐条比对 sha256 | 覆盖新对象段 |
| 5 | `export_all_entries`（`src/sync_engine/export.rs`） | 全量快照 → 逐条 `export_entry`，再按 `deleted_ids` 删文件 | 新对象也要有「全量导出 + 孤儿清理」 |
| 6 | `read_all_entries` / `import_from_repo`（`src/sync_engine/pull_push.rs`） | 全量读 → 逐条 upsert | 新对象要有自己的导入路径与 `ImportOutcome` 语义 |
| 7 | `diff_entry_fields`（`src/sync_engine/preview.rs`） | 12 个标量字段 + 自定义字段按名比对 | 新对象要有字段级 diff，否则冲突预览显示不出差异 |

第 5、6 两行是「全量导出 → 全量导入」模型的直接后果：**这个模型没有增量路径**，
新形态每加一种，导出与导入各加一条全量遍历。这也是 §7 不建议在换后端的同时扩形态的原因——
两件事都会动这两行，混做会让回归面叠在一起。

## 6 扩展前必须先修的次序问题

### 6.1 现状

`validate_meta_identity`（`src/sync_engine/pull_push.rs`）的顺序是：

1. `self.vault_file.check_repository_layout()` —— 先跑布局白名单；
2. `self.vault_file.read_vault_meta_v2()` —— 后读版本号，`> 2` 才返回 `VaultVersionTooNew`
   （`src/vault_file/meta.rs`，经 `pull_push.rs` 的 `map_meta_error` 收敛为 `SyncError::UnsupportedVaultVersion`）。

### 6.2 后果

一旦按 §4 加了新目录（`entries/<id>/` 或顶层 `attachments/`），**旧内核**遇到新内核产出的仓库时：

| 步骤 | 实际发生 | 用户看到 |
| --- | --- | --- |
| `git pull` | 成功，工作树已被 merge 改写 | — |
| `check_repository_layout` | 撞上新目录，返回 `RepositoryContainsForbiddenFile` | 「仓库含禁用文件」 |
| 版本读取 | **根本没执行到** | 永远看不到「请升级版本」 |

两个后果都不轻：错误信息把「版本太旧」误报成「仓库坏了」，用户的第一反应是删库重建；
而且工作树已经被 merge 改过，报错发生在**数据已落地之后**，用户没有「不落地」的选择。

### 6.3 处置

把版本读取提到布局校验之前：

1. `validate_meta_identity` 先 `read_vault_meta_v2()`，再 `check_repository_layout()`；
2. 版本 `> 2` 时**在布局校验前**返回 `VaultVersionTooNew`，不再往下走；
3. 版本 `<= 2` 时照旧跑布局校验（此时白名单是匹配的）。

注意顺序反转不能破坏「v1 仓库报 `UnsupportedVaultVersion` 而不是 `AlreadyExists`」这条既有约定
（`src/lifecycle.rs` 的注释明确依赖它），反转只影响 v2 与「未知更高版本」的相对次序。

### 6.4 验收

新增用例：构造 `version = 3` 且带 `entries/<id>/` 子目录的仓库 → 拉取返回
`SyncError::UnsupportedVaultVersion`，且**不返回** `RepositoryContainsForbiddenFile`；
同时断言工作树未被 `export_all_entries` 改写。

### 6.5 这是所有新形态的先决条件

§4 的每一种落点都要动白名单。**在白名单能扩之前，必须先让旧内核能正确地说「请升级」**，
否则每加一种形态，就是给旧内核加一种「误报仓库损坏」的路径。这也是 §8 把它排在批次 0 的原因。

## 7 git 后端选型

### 7.1 三方案对照

| 方案 | 收益 | 成本 | 硬障碍 |
| --- | --- | --- | --- |
| 现状：外调 `git` CLI（`src/port/sync.rs` 的 `GitCli` 错误变体） | 能力面 = 完整 git；`RepositoryState` 13 态可直接解析；无新依赖 | 需要用户装 git；每次操作一次进程启动 | 无 |
| 内嵌 libgit2（`git2` crate） | 无进程启动开销；无 git 环境也能跑；错误面从「字符串」变成结构化 `ErrorCode` | 27 个方法全部重写；13 态要重新映射（libgit2 只有 12 个 state 值，缺 `Stash` / `Mailbox` / `Am` 三个显式态）；C 依赖进构建链 | libgit2 无交互式 rebase（见 §7.2），本仓当前不依赖，但 `RepositoryState::RebaseInteractive` 会失去来源 |
| 内嵌 gix（gitoxide，纯 Rust） | 纯 Rust，无 C 依赖；错误类型化 | 同上重写 27 个方法；生态成熟度低于 libgit2 | SSH 传输默认仍外调 `ssh` 二进制（**本文未在本机复核，见 §9**），即「去掉外部 git 依赖」这个核心诉求达不成 |

结论：**保持外调 CLI**。理由是「换后端要解决的问题」与「换后端付出的成本」不成比例：

- 想解决的其实是「用户机器上没装 git」与「进程启动开销」：后者在同步这种分钟级操作里不构成体验瓶颈；
  前者当前**没有专门的自检口**——`Readyness` 只判 `NoSync` / `NoRemote` / `Dirty` / `RepoState` /
  `Ready`（`src/types/sync.rs`），不判 git 可执行性，缺 git 时会在第一次操作时抛 `GitCli` 字符串错误。
  所以这一项的处置是「补一个启动自检 + 安装引导」，不是「换后端」；
- 付出的却是 27 个方法重写 + 13 态映射 + 错误面重构 + 构建链加 C 依赖，而 `tests/layering.rs`
  的依赖白名单是**等值断言（只减不增）**，加 `git2` 必须先改门禁。

### 7.2 libgit2 稀疏检出取证

为验证「libgit2 会不会因能力不足挡住本仓」，按 `--filter=blob:none --sparse` 稀疏检出
`references/1-vault-sync/libgit2`（`include/git2` + `src/libgit2` + `tests/libgit2/merge` +
`tests/libgit2/rebase`，约 8 MB）。实测结论：

| 能力 | libgit2 实际 | 本仓是否需要 |
| --- | --- | --- |
| 合并标志（`git_merge_flag_t`） | 5 个：`FIND_RENAMES` / `FAIL_ON_CONFLICT` / `SKIP_REUC` / `NO_RECURSIVE` / `VIRTUAL_BASE` | **不需要**。本仓不做三方合并（G11 明确「只加策略不加合并」） |
| 文件级合并档位（`git_merge_file_flag_t`） | 10 个，含白空格三档（`IGNORE_WHITESPACE` / `_CHANGE` / `_EOL`）与 `ACCEPT_CONFLICTS` | **不需要**。`.enc` 是不透明密文，任何白空格档都产不出有意义结果 |
| 合并倾向（`git_merge_file_favor_t`） | 4 个：`NORMAL` / `OURS` / `THEIRS` / `UNION` | 部分需要：`OURS` / `THEIRS` 对应逐文件裁决，`UNION` 无意义 |
| 冲突迭代（`include/git2/index.h`） | 完整：`conflict_add` / `_get` / `_remove` / `_cleanup` / `_iterator_new` / `_iterator_next` | **需要且已覆盖**——「枚举冲突路径」正是 `detect_conflicts` 的实现基础 |
| rebase（`include/git2/rebase.h`） | 8 个函数：`options_init` / `init` / `open` / `next` / `inmemory_index` / `commit` / `abort` / `finish`；**无 todo-list 编辑，即无 interactive** | **不需要**。本仓同步是 merge + 逐文件裁决，不走 rebase |
| 仓库状态（`include/git2/repository.h`） | 12 个值（`NONE` + 11），含 `REBASE_INTERACTIVE` / `REBASE_MERGE` / `APPLY_MAILBOX(_OR_REBASE)` | 需要，且需映射：本仓 13 态里的 `Stash` / `Mailbox` / `Am` 在 libgit2 无同名态，只能降级映射 |

结论：**libgit2 的能力面是本仓所需面的严格超集，超集部分（重命名检测、三方合并、白空格档位、
rebase 全套）本仓一条都用不上**。所以「换 libgit2 不会因能力不足受阻」，但这恰恰也说明
**换它拿不到任何能力收益**——收益只在「无进程启动」和「无 git 环境」两项。

### 7.3 两处结论纠正

写作过程中有两处早前判断被代码推翻，登记在此避免后续沿用：

**纠正一：不能说「`removed_ids` 无法区分远端删除与远端不完整」。**
`validate_remote_meta` 在导入前先跑 `verify_manifest`，远端缺文件会直接判 `VaultManifestMismatch`；
`import_from_repo` 算 `removed_ids` 时还额外过滤掉「仍在远端 manifest 里」的 id
（`src/sync_engine/pull_push.rs`）。所以「删除」与「不完整」在 manifest 层面是可分的。
真实缺口只剩 `N1`（§4.4）：待确认删除无拒绝路径且不持久化。

**纠正二：不能说「`PreferNewer` 应该先比 `revision` 再比 `updated_at`」——这条规则**已经存在**。**
`upsert_imported_entries` 的陈旧判定是
`entry.revision < revision || (entry.revision == revision && entry.updated_at <= updated_at)`
（`src/security_db/entries/import.rs`）。所以 G11 落地时**不要新造判据**，直接复用该规则，
否则导入路径与冲突策略路径会对「谁更新」给出两个不同答案。

### 7.4 将来若真要换后端的最小切口

不做，但把切口记下来，避免将来重走一遍分析：

1. **端口不动**。`SyncTransport` 27 个方法就是后端能力的抽象，换后端只换 `crates/vault-platform` 里的实现。
2. **加特性门控**。`Cargo.toml` 已声明 `git-tests` 特性但**没有任何 `[[test]]` 用它**（其余用例目标的
   `required-features` 都是 `test-support`）。换后端时正好把它启用，让「真实 git 后端」的联调用例
   成为切换后端的回归基线。
3. **先只适配 4 个方法**：`is_initialized` / `has_remote` / `state` / `readyness`——这四个是启动自检面，
   适配通即证明「无 git 环境可启动」这个唯一真收益成立；其余 23 个方法再按调用热度补齐。
4. **13 态映射表先写死**。libgit2 只有 12 态，`Stash` / `Mailbox` / `Am` 必须给出明确的降级口径
   （映射到 `Unknown` 还是自行探测），不能让 `RepositoryState` 变成「两个后端返回不同值」的不确定面。

## 8 建议顺序

| 批次 | 范围 | 为什么这个顺序 | 验收 |
| --- | --- | --- | --- |
| 0 | §6 版本判定次序 | 所有新形态的前置条件，改动最小（一个函数内两行次序） | §6.4 用例 |
| 1 | `N1` 拒绝删除路径 + pending 落本机库 | 不改格式、不改白名单，纯可用性缺口，且与 §4.4 的结论绑定 | 拒绝后 `push` 可完成、本地条目仍在 |
| 2 | §4.1 附件（对应 G1） | 动白名单 + 动 manifest，必须单独一轮；先于 G6 | 附件往返 + 篡改 + 孤儿清理 |
| 3 | §4.2 分块（与 G6 合并） | 只动单个 `.enc` 内部格式，不动白名单 | 峰值内存不随对象线性增长 |
| 4 | G11 冲突策略 | 复用 §7.3 纠正二里的既有陈旧判定，不新造判据 | 策略用例 + 密码字段始终人工 |
| 5 | G10 后端可换性 | 结构性改动，须先定「后端 / 传输」是否拆两个端口；与 git 后端选型（§7）解耦 | 端口目录用例更新为十行 |

批次 2 与批次 3 之间不要混做：一个动白名单，一个动文件内部格式，回归面不同，混做会让
`VaultManifestMismatch` 的失败原因无法归因。

## 9 取证与复核

| 目的 | 命令 |
| --- | --- |
| 白名单与布局闸门 | `rg -n 'RepositoryContainsForbiddenFile\|ENTRIES_DIR\|VAULT_META_FILE' src/vault_file` |
| 本机态排除表 | `rg -n 'MINIMAL_GITIGNORE' -A 10 src/vault_file/mod.rs` |
| manifest 结构 | `rg -n 'struct VaultManifest\|struct ManifestEntry' src/vault_file/types.rs` |
| 版本判定与布局校验次序 | `rg -n 'check_repository_layout\(\)\|read_vault_meta_v2\(\)' src/sync_engine src/vault_file` |
| 陈旧判定规则 | `rg -n 'SkippedStale' -B 6 src/security_db/entries/import.rs` |
| 待确认删除出口 | `rg -n 'pending_removals\|confirm_removals\|reject_removals' src/sync_engine` |
| 端口方法面 | `rg -n '^    fn ' src/port/sync.rs` |
| 仓库状态枚举 | `rg -n 'GIT_REPOSITORY_STATE_' references/1-vault-sync/libgit2/include/git2/repository.h` |
| libgit2 合并能力 | `rg -n 'GIT_MERGE_' references/1-vault-sync/libgit2/include/git2/merge.h` |
| libgit2 rebase 能力 | `rg -n 'git_rebase_' references/1-vault-sync/libgit2/include/git2/rebase.h` |
| gix SSH 传输（**待复核**） | 本文 §7.1 的 gix 结论未在本机复核（`references/` 未检出 gix）。若要把它当决策依据，按同一稀疏检出方式拉 `gix-transport` 后再判一次 |
| 门禁 | `npm run check` |

## 10 处置状态

本文为专题分析；已处置项按 §8 批次在本节登记（格式与 `docs/store/code-quality-audit.md` §8
一致：项 / 状态 / 落点）。

| 项 | 状态 | 落点 |
| --- | --- | --- |
| §6 版本判定次序 | 已修（0.2.2） | `src/sync_engine/pull_push.rs` 的 `validate_meta_identity` 把版本读取提到布局校验之前；三条用例在 `tests/vault_file.rs`，判据见 `docs/store/I01-security-baseline-hardening-spec.md` §3.5 |
| `N1` 拒绝删除路径 | 未处置 | — |
| `N2` `git-tests` 特性零使用 | 未处置 | §7.4 第 2 条 |
| `N3` 缺 `.gitattributes` | 部分处置（0.2.2） | 内核仓新增 `.gitattributes`（`* text=auto eol=lf`），内容由 `tests/security_baseline.rs` 断言；保险库仓的 `* -text`（`.enc` / `.vault-meta` 拒绝行尾转换）需 `check_repository_layout` 白名单放行新文件名，属落盘格式变更，移交格式批，见 `docs/store/I01-security-baseline-hardening-spec.md` §3.1 |
| G1 / G6 / G10 / G11 | 未处置 | 主文档 `docs/analysis/reference-gap-analysis.md` |