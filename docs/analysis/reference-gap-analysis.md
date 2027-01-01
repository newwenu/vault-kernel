# 参考项目对照与缺口分析

> 对照范围：本仓 `src/` 与 `crates/` 的实现代码，对照 `references/` 下 12 个外部项目（清单见
> `references/0_INDEX/INDEX.md`，检出目录由开发者本机维护）。
> 本文只记录「现状 → 参考做法 → 影响 → 处置口径」，不复述门禁文本；判据以代码为准。
> 与 `docs/store/code-quality-audit.md` 的分工：那篇判「已写代码的正确性」，本文判「该有没有的面」，
> 两者不重叠，处置状态也分别登记。
> 同步层的形态扩展与 git 后端选型是 G1 / G6 / G10 / G11 的专题下钻，见
> `docs/analysis/sync-evolution-analysis.md`；那篇新增的候选缺口记 `N1`–`N3`，并入本文时顺延取号。

## 1 结论

| 分级 | 数量 | 含义 |
| --- | --- | --- |
| 高 | 4 | 产品级硬缺口：不做则某类用户需求无路可走 |
| 中 | 9 | 能力面或安全基线的结构性缺口 |
| 低 | 9 | 工程化与体验补强，可与主线并行 |

总判断：**本仓在「加密落盘 + 完整性/回滚检测 + 同步编排 + 端口化」这条主线上不弱于参考项目，
缺口集中在四块**：

1. **条目模型太窄**——只有扁平文本字段，无附件、无层级、无外来格式入口，直接决定「用户能不能搬进来」；
2. **解锁因子被格式层锁死**——`.vault-meta` 硬判单 slot 且只认 password，keyfile / 硬件因子 /
   双因子在格式上就被排除；
3. **安全参数不可演进**——KDF 参数写死、算法是两值闭集、无 provider 注入面，换强度要改格式；
4. **工程化验证面偏薄**——无 fuzz、无基准、无供应链门禁、CI 缺 macOS，而本仓的不可信输入面已经不小。

另外要纠正一个容易误判的方向：参考项目普遍内嵌的能力（git 后端、网络查询、UI、服务端多用户），
在本仓是**有意外置**（端口 + `tests/egress_guard.rs`），不算缺口，见第 4 节。

## 2 对照基线

### 2.1 已站住的面

| 面 | 本仓做法 | 参考项目对照 | 结论 |
| --- | --- | --- | --- |
| 加密层次 | DEK/KEK 两层，HKDF 按 `vaultId` / `entryId` / meta 三个 info 派生子密钥，条目文件与字段各自 AEAD | gopass 整文件 gpg/age；keepassxc KDBX 全库单流 | 本仓更细 |
| AAD 绑定 | 条目文件 AAD 绑 `id` + `category` + `revision` + `dekVersion`（`crates/vault-crypto/src/vault_crypto/mod.rs`） | 参考项目多数只绑整库或整文件 | 本仓更细 |
| 完整性 | `.vault-meta` HMAC（`src/vault_file/meta.rs`）+ manifest sha256 + 本机 anchor 锚点 | keepassxc 只有 KDBX 内 HMAC block | 本仓多一层「防回滚」 |
| 同步 | `SyncTransport` 端口把 git 能力组织成 pull / push / 冲突预览 / 历史解密（`src/sync_engine/`） | gopass `internal/backend/storage/gitfs`、ripasso 内嵌 git | 本仓内核零 git 依赖 |
| 端口与装配 | 九行端口目录 + 平台实现独立成员 `crates/vault-platform` | keyring-core（抽象内核 + 外置后端）、rustls（provider 显式注入） | 同构 |
| 审计 | 30 个事件 + 脱敏 detail 闭集 + 三队列上限 | gopass `internal/audit` | 本仓更系统 |
| 元测试门禁 | 分层 / 端口目录 / 公开面 / 文档边界 / 错误静默（`tests/`） | 参考项目普遍无此层 | 本仓独有 |

### 2.2 逐项目关系

| 参考项目 | 主要可借面 | 本仓对应落点 | 关系 |
| --- | --- | --- | --- |
| gopass | backend（crypto / storage 可换）→ store → action 三层 | `src/port/` + `src/sync_engine/` | 编排层已对齐，**后端可换性未对齐**（G10） |
| libgit2 | `include/git2/*.h` 是 git 语义的能力边界清单（`merge.h` 5 个合并标志、`index.h` 冲突迭代器、`rebase.h` 无 interactive） | `src/port/sync.rs` 的 `SyncTransport` | 能力面是本仓所需面的超集，超集部分本仓不用；**仅作后端选型取证**，见 `docs/analysis/sync-evolution-analysis.md` §7.2 |
| rust-keepass | KDB 1.x 纯 Rust 读写，parser / crypter / header / entry 分层 | 无 | **未覆盖**（G2） |
| vaultwarden | 客户端 API + 附件 + 组织模型 | 无 | 组织/服务端有意不补；**附件未覆盖**（G1） |
| bitwarden-sdk | 内核与各绑定各自独立 crate，`sdk-schemas` 契约包 | 根包 + `crates/vault-crypto` + `crates/vault-platform` + `dto` 契约 | 已对齐 |
| keepassxc | core / crypto / format / keys / streams / sshagent 分离；Kdbx3-4、KeePass1、OPUX、Bitwarden、ProtonPass 一整套 reader/writer；`keys/FileKey` + `ChallengeResponseKey` + `drivers`；`crypto/kdf` 可升级；`streams/` 流式 | 部分 | 分层已对齐；**格式导入（G2）、多因子（G7）、KDF 升级（G8）、流式（G6）未对齐** |
| keyring-core | 只定义 Store / Credential trait，后端由外部 crate 实现 | `src/port/secret.rs` + `crates/vault-platform` | 已对齐 |
| keyring-rs / v3 | 两代方案对照（抽象内核 vs 单 crate 直连） | `crates/vault-platform` 按 target 择一 | 已对齐 |
| rage | 协议核心 → 插件接口 → 门面 → CLI 四层，`age-plugin` 协议 | `src/port/` 九行目录 | 同构，**但无「插件式算法」扩展点**（G9） |
| ripasso | 内核 crate + 两个前端 crate | 本仓即内核，前端在宿主 | 已对齐 |
| rustls | `CryptoProvider` / `KeyProvider` / `SecureRandom` 显式注入；`deny.toml`；对核心 crate 禁 unsafe | 部分 | 注入面未对齐（G9）；**供应链门禁（G18）与 unsafe 兜底（G14）未覆盖** |

## 3 缺口清单

编号 `G1`–`G22`，按域分组；同一编号跨批次引用时以编号为准。

### 3.1 条目模型与互操作

#### G1 无附件与二进制内容（高）

现状：条目只有文本字段，`EntryBlobV2` 的字段集是 `title` / `username` / `url` / `password` /
`notes` / `custom_fields` / `totp` / `tags` / `is_favorite` / 时间戳
（`src/vault_file/types.rs`）；库表 `vault_entries` 同样只有文本列（`src/security_db/schema.rs` 的 `INIT_SQL`）。

参考：keepassxc `src/format/OpVaultReaderAttachments.cpp` + KDBX binary pool；vaultwarden 附件表 +
对象存储；gopass 把任意文件当 secret 存。

影响：一旦要「存密钥文件、证件扫描件、软件许可证」，落盘格式必须升 v3，且要连带 G6（流式）。

处置口径：

1. 条目文件增加 `attachments` 数组，每项 `{ id, name, size, sha256, cipher, nonce, data }`，
   附件密文独立 AEAD，AAD 绑 `entryId` + `attachmentId` + `sha256`；
2. 大附件不进 JSON 单文件，改为 `entries/<id>/attachments/<aid>.bin`，与 G6 同批；
3. manifest 与 `.vault-meta` 的 `manifest.entries` 增加附件摘要列，`verify_manifest` 一并校验。

验收：新增用例——附件往返、附件被篡改（改 1 字节）必须 `EntryCorrupted`、附件 id 非法必须拒绝，
且 `verify_manifest` 能识别「条目文件完好但附件被替换」。

#### G2 无外来格式导入（高）

现状：`import_entries` 只吃自有 `VaultEntryCreate`（`src/security_db/import_export.rs`）；
`VaultEntryCsvRow` 只是自有 DTO 的行形态（`src/types/mod.rs`），CSV 的解析与写出都在宿主侧。
全仓无 KDBX / 1PUX / Bitwarden JSON / ProtonPass 任何解析。

参考：keepassxc `src/format/` 有 `Kdbx3Reader` / `Kdbx4Reader` / `KeePass1Reader` / `OPUXReader` /
`OpVaultReader` / `BitwardenReader` / `ProtonPassReader` / `CsvParser` / `CsvExporter` / `HtmlExporter`；
rust-keepass 是纯 Rust KDB 读写。

影响：用户从 KeePass / Bitwarden / 1Password 迁入无路，是**产品级硬缺口**；且这是「加法」，
不影响现有落盘格式。

处置口径：

1. 新增 `src/import_formats/`，每个格式一个子模块，只做「读 → `Vec<VaultEntryImport>`」单向，
   不实现写回（本仓格式完整性更强，不做双向）；
2. 统一入口 `import_from_format(bytes, format, password) -> Result<Vec<VaultEntryImport>, VaultError>`，
   落到既有 `import_entries` 的去重与事务链路；
3. 解析器一律不 panic：畸形输入返回 `VaultError::Validation`，与错误静默门禁口径一致；
4. 解密后的外来明文只在栈上活一个作用域，用 `Zeroizing` 包住。

验收：每种格式一条最小样本用例 + 一条畸形样本用例（截断 / 错密码 / 缺字段），
后者必须返回错误而不是 panic；导入后 `count_entries` 与源条数一致。

#### G3 无层级容器（中）

现状：组织维度只有 `category` 枚举 + `tags`（`src/shared/mod.rs` 的 `VaultCategory`），
`vault_entries` 无父节点列。

参考：keepassxc Group 树；Bitwarden folder / collection；gopass 路径即树。

影响：条目上万后组织能力不足；`tags` 只能兜底，语义与「树」不同（无继承、无折叠、无移动）。

处置口径：先判要不要。若要做，落点不是加列，而是加一张 `vault_groups(id, parent_id, name, sort)` +
条目 `group_id` 外键，且必须与同步的 manifest 一起演进。**建议排在 G1/G2 之后**，
因为它会连带改同步冲突的粒度。

验收：若实施——树移动不产生孤儿（外键 + 删组策略明确）、同步后两设备树形一致。

#### G4 无口令生成器（低）

现状：全仓 `rand` 只用于 salt / nonce / id / 包裹密钥（`src/lifecycle.rs`、`src/security_db/rekey.rs`、
`src/security_db/biometric_ops.rs`）；只有 `zxcvbn` 评估（`src/password_strength/mod.rs`），无生成。

参考：gopass `generate`、Bitwarden generator。

影响：生成器在宿主侧也能做，但**字符集与「拒绝采样避免 modulo 偏差」这类正确性细节**
留在内核更稳（宿主各自实现容易写出偏差）。

处置口径：`src/password_strength/` 增加 `generate(len, charset, avoid_ambiguous) -> SecureString`，
用 `rand::Rng::gen_range` 逐字符取（不用 `%`），返回 `SecureString` 而不是 `String`。

验收：长度与字符集断言；不含歧义字符断言；连续 1000 次无重复。

#### G5 搜索面窄且无 FTS（中）

现状：`list_entries` 用 `LIKE %..%`，只覆盖 `title` / `username` / `url`
（`src/security_db/entries/query.rs`）；`notes` 与自定义字段名不可搜。

参考：keepassxc 全字段搜索 + 高级查询语法；Bitwarden 全字段。

影响：`notes` 里存的信息实际不可发现；`LIKE %..%` 也无法走索引，条目上万后线性退化。

处置口径：两条路，先判成本——

1. 最小改法：`notes` 走一次解密后内存过滤（有性能上限，需 `slow-tests` 用例标出规模拐点）；
2. 完整改法：SQLCipher 上建 FTS5 外部内容表，但**FTS 索引本身是明文**，必须放本机库且与
   `PRAGMA cipher_memory_security` 口径一致，同时 `notes` 得先进索引再加密入库，属格式级改动。

建议：先做 1，把 2 作为 G1 之后的一批。

验收：`notes` 关键字能命中；`slow-tests` 用例给出 1 万条目下的查询耗时基线。

#### G6 无流式大对象（低，随 G1 触发）

现状：条目文件与整库都是 `fs::read` 全量进内存（`src/vault_file/entry.rs`、`src/vault_file/meta.rs`）。

参考：keepassxc `src/streams/` 有 `HashedBlockStream` / `HmacBlockStream` /
`SymmetricCipherStream` / `LayeredStream`。

影响：G1 落地后立刻撞上——100 MB 附件全量进内存会 OOM，且明文驻留时间变长。

处置口径：附件单独成文件（G1 处置 2），读写走 `Read`/`Write` + 分块 AEAD（或先整体 AEAD
但按块读入），不进 `EntryBlobV2` 的 JSON。

验收：预置 50 MB 附件，读写峰值内存不超过附件大小的常数倍（用 `slow-tests` 用例标记）。

### 3.2 解锁因子与密码学演进

#### G7 解锁因子被格式层锁死（高）

现状：`validate_meta_v2` 硬判 `slots.len() == 1` 且 `slot.slot_type == "password"`
（`src/vault_file/meta.rs`）；恢复密钥只是 `recovery_backup` 旁挂字段，不是第二 slot。

参考：keepassxc `src/keys/` 有 `FileKey`（keyfile）+ `ChallengeResponseKey` + `drivers/`（YubiKey）；
Bitwarden 有 TOTP 双因子。

影响：keyfile / 硬件因子 / 双因子解锁在**格式层**就被排除；即使宿主想做，`.vault-meta` 会直接判
`VaultCorrupted`。这是格式债，越晚改越贵。

处置口径：

1. `validate_meta_v2` 的 `slots.len() == 1` 放宽为 `>= 1`，并引入「slot 组合」语义：
   `slots` 内按 `required` 标记分为「全部必需」与「任一满足」两组；
2. `build_slot_aad` 已按 `payloadKind` / `slotType` / `slotId` / `dekVersion` 绑 AAD，无需改；
3. 恢复密钥从旁挂字段升为 `slotType = "recovery"` 的第二 slot，`recovery_backup` 保留为兼容读；
4. 迁移：读 v2 单 slot 库照旧，写时按新结构落盘，`version` 升 3。

验收：新增用例——双 slot 库（password + keyfile）解锁成功、缺一因子必须失败、
AAD 跨 slot 不串（用 A 的 slotId 解 B 的 slot 必须 `InvalidPassword`）、v2 单 slot 库读路径回归。

#### G8 KDF 无升级路径（高）

现状：初始化写死 `m = 65536 / t = 3 / p = 4`（`src/lifecycle.rs` 常量段）；改密复用原参数、只换 salt
（`src/security_db/rekey.rs` 两处 `derive_kek` 都传 `slot.kdf.m/t/p`）。

参考：keepassxc `src/crypto/kdf/` 的 `AesKdf` / `Argon2Kdf` 可随库升级；Bitwarden 迭代数可升。

影响：换到更强机器后无法「顺手抬强度」；也没有 unlock 时「检测参数偏弱并建议升级」的动作。
安全参数一旦落后就是长期的隐性风险。

处置口径：

1. 抽 `KdfPolicy`：`target`（当前推荐参数）与 `floor`（最低可接受参数）两个常量集；
2. `unlock` 成功后比对 `slot.kdf` 与 `floor`，低于下限返回一个可观察信号（DTO 字段或专门错误），
   由宿主决定是否提示；
3. `change_master_password` 改为「按 `target` 重算参数」而不是沿用原参数——改密本来就是
   唯一能无痛抬强度的时机；
4. `KdfParams.v` 已有，无需改格式。

验收：新增用例——改密后 `slot.kdf.m` 等于 `target`；`floor` 以下的库解锁返回提示信号；
旧参数库仍可解锁（不因未升级而失败）。

#### G9 算法敏捷性为零（中）

现状：`CipherAlgorithm` 是两值闭集（`Aes256Gcm` / `ChaCha20Poly1305`，
`crates/vault-crypto/src/vault_crypto/types.rs`），`validate_meta_v2` 只认 `argon2id`，
无 provider 注入面。

参考：rustls `CryptoProvider` / `KeyProvider` 显式注入；rage `age-plugin` 协议；
gopass `internal/backend/crypto` 可切 gpg / age / plain。

影响：接新 AEAD、接 PQC、换 KDF 都要动枚举 + discriminant + 门禁，属结构性成本；
且算法选择目前散在「字符串常量 + 枚举」两处，新增算法容易只改一处。

处置口径：不追求一步到位（rage 那种插件协议对本仓过重）。取中间档——

1. 把「算法字符串 ↔ 枚举」收成唯一映射表（`cipher` 字段、`discriminant`、`validate` 三处共用一个表）；
2. KDF 同理：`algo` 字符串 ↔ 实现的映射表，未知算法返回 `UnsupportedVaultVersion` 而非
   `VaultCorrupted`（语义上「不支持」≠「损坏」）；
3. provider 注入暂不做，但在 `crates/vault-crypto` 顶部写明「新增算法必须同时改哪三处」。

验收：新增一个假算法走「未知即不支持」路径的用例；映射表一致性由单元用例断言（枚举全量遍历）。

### 3.3 存储与同步

#### G10 落盘后端不可替换（中）

现状：`SyncTransport` 可换实现，但条目落盘固定「仓库目录 + `entries/*.enc` + `.vault-meta`」
（`src/vault_file/`），`entry_file_path` 是唯一咽喉点。

参考：gopass `internal/backend/storage/` 有 fs / gitfs / gogit / fossilfs / jjfs / cryptfs 六后端，
`internal/backend/crypto` 与存储正交。

影响：接 S3 / WebDAV / 对象存储只能在同步适配器里**模拟 git 语义**，不是原生后端；
且「后端」与「同步传输」两个概念被压成一个端口。

处置口径：先判要不要。若要做，**不是**把 `VaultFileManager` 改成 trait（那会污染所有调用点），
而是：

1. 在 `SyncTransport` 之外另立 `RepositoryStore` 端口，只暴露
   `read/write/list/remove/rename` 五个方法 + `sync_dir`；
2. `VaultFileManager` 内部改走该端口，`entry_file_path` 降为「默认实现」的内部细节；
3. 端口目录从九行扩到十行（能力集只增不删，符合既有纪律）。

验收：若实施——`InMemoryStore` 替身跑通全量条目用例；端口目录用例更新为十行。

#### G11 冲突一律人工裁决（中）

现状：`.vault-meta` 永不自动合并（`src/sync_engine/history.rs`）；条目冲突逐文件选 local/remote
（`src/sync_engine/preview.rs` 的 `diff_entry_fields`）。

参考：gopass / ripasso 走 git 三方合并 + 「较新胜」。

影响：多设备高频写会反复弹窗。这是**有意的保守取舍**（保险库场景下自动合并的代价是静默数据覆盖），
缺的只是「可配置的自动策略」这一档，不是「必须自动」。

处置口径：只加「策略枚举 + 每策略的字段级裁决表」，不加自动三方合并：

1. `ConflictPolicy`：`Manual`（默认，现状）/ `PreferNewer` / `PreferLocal` / `PreferRemote`；
2. `PreferNewer` 只在 `updated_at` 严格大于时自动取，且**字段级**：非冲突字段保留两侧，
   冲突字段按策略取，取完写一条审计；
3. 密码 / TOTP 字段即使在 `PreferNewer` 下也必须人工裁决（覆盖用户凭据的风险不可自动化）。

验收：新增用例——`PreferNewer` 下仅时间戳较新方生效、相等时回落人工；
密码字段在任何策略下都产出待裁决项。

#### G12 单库单实例（低）

现状：一个 `VaultFileManager` = 一个仓库 = 一个 vault，无多库注册概念。

参考：gopass `mount`、keepassxc 多 DB 同时打开。

影响：多库目前靠宿主多实例，内核无统一入口——可用，但「跨库搜索 / 跨库审计」无落点。

处置口径：暂不处置。若宿主提出跨库需求，落点是 `VaultRegistry`（只做「名字 → `VaultFileManager`」
的注册与枚举），不进 `api` 公开面之前先按 `tests/public_surface.rs` 的 `API_SURFACE` 快照流程评估。

### 3.4 安全实现细节

#### G13 `open_dek` 明文未清零（中）

现状：`cipher.decrypt` 得到的 `Vec<u8>` 拷进 `[u8; 20]` 后直接 drop
（`crates/vault-crypto/src/vault_crypto/mod.rs` 的 `open_dek`）。DEK 明文会残留在已释放堆上。

参考：keepassxc 用 secure memory；rage / bitwarden-sdk 全链路 `Zeroizing`。

影响：与 `docs/store/code-quality-audit.md` §5 已声明的「敏感类型零化」基线不一致——`Dek` 本身零化，
但**中转明文没有**。

处置口径：`let plaintext = Zeroizing::new(cipher.decrypt(...)?)`，其余不动。
同批扫一遍 `decrypt_entry_blob` / `decrypt_field` 的 `combined`（密文，无需清零）与
`derive_kek` 的 `out`（已是 `Kek` 持有，无需额外处理）。

验收：无新增用例可判（堆残留不可观测）；由代码评审 + 本项登记为判据。

#### G14 无 `unsafe` 兜底 lint（中）

现状：`SecureString::drop` 用 `as_bytes_mut`（`crates/vault-crypto/src/vault_crypto/types.rs`），
全仓无 `#![forbid(unsafe_code)]` / `#![deny(unsafe_code)]`。

参考：rustls 对核心 crate 明令禁 unsafe。

影响：新增 unsafe 无门禁拦截，等于这条基线只靠评审。

处置口径：`crates/vault-crypto/src/lib.rs` 与 `src/lib.rs` 各加 `#![deny(unsafe_code)]`，
`SecureString::drop` 处加 `#[allow(unsafe_code)]` + 一行理由注释（这是唯一豁免）。
`crates/vault-platform` 不加（平台 FFI 需要）。

验收：`cargo clippy --all-targets --all-features -D warnings` 通过；故意加一处 unsafe 应判红。

#### G15 审计事件与行为漂移（中）

现状：`VaultRevealRateLimited` 只有定义与 `Display`（`src/audit/mod.rs`），全仓无对应限速实现；
`RevealResult` DTO 有定义（`src/dto/mod.rs`）但无任何出口。

参考：keepassxc / Bitwarden 的「查看密码」有速率限制与超时回掩。

影响：审计字典承诺了一个不存在的行为。两种收法都合理，但不能放着。

处置口径：二选一，倾向补实现——

1. 补：`src/security_db/state.rs` 或 `src/clipboard_lease/` 侧加「N 秒内最多 M 次 reveal」，
   超限返回专门错误并记 `VaultRevealRateLimited`；
2. 删：去掉该事件变体与 `RevealResult` DTO，`ALL_EVENTS` 同步缩减。

验收：选 1 时新增用例——连续 reveal 超阈值被拒且落审计；选 2 时 `ALL_EVENTS` 与 `Display`
的一致性用例自然收敛。

### 3.5 工程化与供应链

#### G16 无 fuzz 目标（低）

现状：不可信输入面已不小——`.vault-meta` JSON、条目文件 JSON、base64、otpauth URI、CSV 行。
全仓无 fuzz harness。

参考：rustls / rage 均有 fuzz。

影响：解析器只靠手写畸形样本用例覆盖，覆盖率上不去。

处置口径：`cargo-fuzz` 不引入为直接依赖（门禁白名单是等值断言），fuzz 目标放独立目录且不进
`[dependencies]`；先做三个入口：`decode_entry_content`、`read_vault_meta_v2`、
`TotpConfig::from_stored`。

验收：fuzz 跑满一轮无 panic / 无 OOM；崩溃样本回填为普通用例。

#### G17 无基准（低）

现状：无 criterion、无 `benches/`。

参考：rustls 有 `BENCHMARKING.md`。

影响：KDF 参数（`m = 65536 / t = 3 / p = 4`）与解锁耗时是安全参数，没有基线就无法论证
「够不够 / 太慢」；G8 的 `target` 取值也就没有依据。

处置口径：先只做解锁（`derive_kek` + `open_dek`）与单条目加解密两条基准，与 G8 同批落地，
使 `target` 取值有数据支撑。

验收：两条基准可跑；把结果写进 G8 的处置记录。

#### G18 无供应链门禁（低）

现状：只有 `clippy.toml` + `tests/layering.rs` 的依赖白名单等值断言；无 `deny.toml`、无
`cargo-audit`。

参考：rustls `deny.toml`。

影响：许可证与已知漏洞没有自动判据；白名单只判「数量与名字」，不判「版本与许可」。

处置口径：加 `deny.toml`（licenses / bans / advisories / sources 四组），接入 `npm run check` 作为
第 7 段或独立入口；不改依赖白名单的判据。

验收：`cargo deny check` 零命中；故意引入一个 GPL 依赖应判红。

#### G19 无工具链固定与漏洞披露流程（低）

现状：无 `rust-toolchain.toml`，无 `SECURITY.md`。

参考：vaultwarden、rage 均有 `rust-toolchain.toml`；bitwarden-sdk、rustls、vaultwarden 均有披露流程。

影响：`edition = 2021` + stable 的漂移只在 CI 暴露；安全问题无对外口径。

处置口径：加 `rust-toolchain.toml`（channel + components 固定）与 `SECURITY.md`（披露渠道与响应窗口）。
两份都是仓根文件，不属文档目录纪律范围。

验收：CI 使用固定工具链通过；`SECURITY.md` 存在且不含本机路径与外链地址（按文档纪律写「文字说明」）。

#### G20 CI 缺 macOS（中）

现状：CI 矩阵只有 `windows-latest` / `ubuntu-latest`（`.github/workflows/ci.yml`），
而 `crates/vault-platform` 有 `macos` 支（`src/macos.rs` + `security-framework` 依赖）。

影响：**macOS 平台支在 CI 里从不编译**，漂移只会在用户机器上暴露；`security-framework` /
`core-foundation` 的版本兼容问题无法提前发现。

处置口径：矩阵加 `macos-latest`；macOS 支不需要额外装库（CommonCrypto 已在系统内），
只需确认 `OPENSSL_DIR` 注入步骤按 `runner.os == 'Windows'` 门控即可。

验收：三平台 CI 全绿；`crates/vault-platform` 的 macOS 支至少编译通过。

#### G21 无 Miri / UB 检查（低，依赖 G14）

现状：有 unsafe（G14）且不禁。

处置口径：G14 落地后 unsafe 只剩一处豁免，Miri 收益有限；**建议不做**，改为在 G14 的
豁免注释里写明「该 unsafe 只用于 `String::as_bytes_mut` 的零化，Miri 无法覆盖清零语义」。

验收：不适用（登记为「明确不做」）。

### 3.6 文档面

#### G22 参考索引无沉淀（低，本文即落点）

现状：`references/0_INDEX/INDEX.md` 每个项目只有一行描述；`docs/analysis/` 此前只有 `.gitkeep`。

影响：「为什么选这个参考、借了什么、拒了什么」没有落点，下次对照要重做一遍。

处置口径：本文即该落点。后续新增参考项目时，在本仓 §2.2 增一行，并写清「借哪一面 / 拒哪一面」。

验收：本文与 `references/0_INDEX/INDEX.md` 的项目集合一致（新增项目必须同步本文）。

## 4 明确不补的面

| 面 | 为什么不补 | 判据 |
| --- | --- | --- |
| 网络出联（HIBP 查询、泄漏检测） | 内核不发起网络请求是硬纪律，查询在宿主侧 | `tests/egress_guard.rs` |
| WebSocket 通知、浏览器集成协议 | 属宿主/产品仓职责 | 端口目录只到 `SyncTransport` 为止 |
| 组织 / 共享 / 多用户 / 2FA 服务端 | 本仓定位本地单用户保险库 | `docs/ARCHITECTURE.md` §5 |
| UI / 自动填充 / 国际化 | 内核零界面 | 同上 |
| KDBX 作为主存储格式 | 自有格式在完整性上更强（HMAC + manifest + anchor 三层） | 本文 §2.1 |
| 自动三方合并 | 保险库场景下自动合并的代价是静默数据覆盖，只加策略不加合并（G11） | 本文 G11 |
| Miri | G14 落地后只剩一处可解释的 unsafe（G21） | 本文 G21 |

## 5 处置顺序

按「改动小、收益大」与「格式债越早越便宜」两条排序。

| 批次 | 范围 | 为什么这个顺序 | 验收 |
| --- | --- | --- | --- |
| 1 | G13 + G14 + G15 + G20 | 四项都是小改、可验证，直接收紧安全基线；G20 补上唯一未编译的平台支 | 门禁全绿；三平台 CI 全绿 |
| 2 | G8 + G7 | 都动 `.vault-meta` 语义，越晚做迁移成本越高；先 G8（参数可演进）再 G7（slot 结构），两者共用 `version` 升 3 的一次迁移 | 旧库可读、新库双 slot 可解、改密抬参数 |
| 3 | G2 + G5（最小改法） | 纯加法，不动落盘格式，可与批次 2 并行 | 每种外来格式一条样本用例 + 一条畸形用例 |
| 4 | G1 + G6 | 改落盘格式与 IO 模型，单独一轮；G1 必须先于 G3（树） | 附件往返 + 篡改 + 大附件内存上限 |
| 5 | G9 + G10 + G11 | 结构性改动，需先定「后端/传输」是否拆成两个端口；G11 只加策略 | 端口目录用例更新、冲突策略用例 |
| 6 | G16 + G17 + G18 + G19 | 工程化补齐，与上面任意批次并行 | fuzz 一轮无崩溃、基准可跑、`cargo deny` 零命中 |
| 7 | G4 + G12 + G3 + G22 | 体验与可选面；G3 视产品需求决定做不做 | 按各条验收口径 |

批次 1 与批次 2 的边界：批次 1 不碰格式，批次 2 只碰格式；两批之间不要混做，否则格式迁移与
安全收紧的回归面会叠在一起。

## 6 取证与复核

| 目的 | 命令 |
| --- | --- |
| 附件 / 二进制面 | `rg -n 'attachment\|binary\|blob_data' src crates --glob '*.rs'` |
| 外来格式解析面 | `rg -n 'kdbx\|opvault\|1pux\|bitwarden' src crates --glob '*.rs'` |
| slot 与因子面 | `rg -n 'slots.len()\|slot_type' src/vault_file/meta.rs` |
| KDF 参数取值点 | `rg -n 'DEFAULT_KDF_\|kdf\.m\|kdf\.t\|kdf\.p' src` |
| 算法映射散点 | `rg -n 'aes256Gcm\|chacha20Poly1305\|discriminant' src crates --glob '*.rs'` |
| unsafe 面 | `rg -n 'unsafe' src crates --glob '*.rs'` |
| 审计事件与实现配对 | `rg -n 'VaultRevealRateLimited\|RevealResult' src` |
| 门禁 | `npm run check` |

## 7 处置状态

本文为对照分析；已处置项按批次在本节登记（格式与
`docs/store/code-quality-audit.md` §8 一致：项 / 状态 / 落点）。

| 项 | 状态 | 落点 |
| --- | --- | --- |
| `G13` `open_dek` 明文未清零 | 已修（0.2.2） | `crates/vault-crypto/src/vault_crypto/mod.rs` 的中转明文改 `Zeroizing`；判据为评审登记，见 `docs/store/I01-security-baseline-hardening-spec.md` §3.2 |
| `G14` 无 `unsafe` 兜底 lint | 已修（0.2.2） | `src/lib.rs` 与 `crates/vault-crypto/src/lib.rs` 各加 `#![deny(unsafe_code)]`；唯一豁免加 `#[allow(unsafe_code)]` + 理由；词元普查用例 `tests/security_baseline.rs` |
| `G20` CI 缺 macOS | 已修（0.2.2） | `.github/workflows/ci.yml` 矩阵加 `macos-latest`；macOS 的 `OPENSSL_DIR` 结论写回 `docs/CONTRIBUTING.md` §4 |
| `G21` 无 Miri / UB 检查 | 不做（随 `G14` 收口） | 豁免注释内写明「该 unsafe 只用于 `String::as_bytes_mut` 的零化，Miri 无法覆盖清零语义」 |
| 其余 `G1`–`G12` / `G15`–`G19` / `G22` | 未处置 | — |