# 代码实现质量审计

> 审计范围：本仓 `src/` 与 `crates/` 的实现代码（0.2.0 收口后全量通读）。
> 本文只记录「发现 → 影响 → 处置口径」，判据以代码与用例为准，不复述门禁文本。
> 第 2–4 节为审计时的原始记录，**处置状态以第 8 节为准**；已修项保留原文以便追溯修法。

## 1 结论

| 分级 | 数量 | 含义 |
| --- | --- | --- |
| 高 | 3 | 可达的安全或可用性缺陷，下一版必须修 |
| 中 | 2 | 数据耐久性与输入健壮性缺口 |
| 低 | 6 | 口径不一致，随批次清理 |

总体判断：错误传播、锁 poisoning、敏感类型零化、密码学常量固化四条基线全仓一致，生产路径没有不可恢复崩溃点。
缺陷集中在两个模式上：

1. **外部不可信输入没有在唯一咽喉点收口**——校验只覆盖了其中一条分支；
2. **仓库临时文件没有自愈**——一次写入抖动即可让整条保存链路长期失效。

处置结果：11 项全部在 0.2.1 落地，门禁全绿，新增 4 条回归用例（见第 8 节）。

## 2 高优先级

### 2.1 条目 id 校验只覆盖一条分支

| 路径 | 位置 | 是否校验 id |
| --- | --- | --- |
| `VaultFileManager::import_entry` | `src/vault_file/entry.rs:84` | 校验（`entry.id != entry_id` 即拒） |
| `SyncEngine::import_remote_entry` | `src/sync_engine/history.rs:145` | 不校验 |
| 唯一咽喉点 `entry_file_path` | `src/vault_file/mod.rs:129` | 零校验，直接 `join(format!("{}.enc", id))` |

`import_remote_entry` 的 `content` 来自 `git show :3 <path>`，其中 `id` 字段由远端内容决定；`export_entry`、
`remove_entry_file`、`reencrypt_entries` 都走同一个 `entry_file_path`。

影响：

- **越界写**：`id = "../../../x"` 会拼出 `entries/../../../x.enc`，落到仓库目录之外；
- **条目覆盖**：`id` 指向另一条目时，以 A 的明文覆盖 B 的库行并导出为 B，属静默数据覆盖；
- 前提是攻击者或协作者能产出一份可解密的 `.enc`（持有 `dek`，或本地仓库被整体替换后 pull）。

处置口径：

1. 把 `is_safe_entry_id`（`src/recovery_key/session.rs:123`）上提为 `vault_file` 的公共校验，在
   `entry_file_path` 调用——所有读写删都经过这一点，一处收口即全覆盖；
2. `import_remote_entry` 补上 `entry.id == parse_entry_id(path)` 校验；
3. 校验口径与 manifest 保持一致：非空、无 `/`、无 `\`、无 `..`、无 NUL。

验收：新增用例——`entries/../evil.enc`、id 为空、id 含 NUL 三类条目文件必须返回 `EntryCorrupted`，
且执行后仓库目录之外不产生任何文件。

### 2.2 残留 `.tmp` 让仓库进入不可写状态

现状：`write_atomically`（`src/vault_file/mod.rs:134`）写 tmp 后 rename，**失败不清理**；
`check_repository_layout`（`src/vault_file/mod.rs:93`）是白名单——仓库根只认 `.vault-meta` / `.gitignore` /
`.git` / `entries`，`entries/` 只认 `*.enc`。

失效链：rename 失败（Windows 目标被占用、杀毒扫描、进程崩溃）→ 留下 `.vault-meta.tmp` 或
`entries/<id>.tmp` → 之后 `initialize`、`sync_write_meta`、`export_all_entries`、pull 的前置布局校验
**全部**报 `RepositoryContainsForbiddenFile`。错误信息指向「仓库含禁用文件」，不指向真实原因，
用户侧表现为「保存与同步突然全部失败」。

`clean_temp_files`（`src/vault_file/mod.rs:75`）已存在，但只在 `SyncEngine::init`
（`src/sync_engine/remote_admin.rs:20`）调用一次，正常保存链路不触发。

处置口径：

1. `write_atomically` 在 rename 失败时删除 tmp；
2. `check_repository_layout` 进入时先执行 `clean_temp_files`（自愈），使「坏状态」自动消失。

验收：预置一个根目录 tmp 与一个 `entries/` 下 tmp，调用 `sync_write_meta` 必须成功且两个 tmp 消失。

### 2.3 未认证字段进断言，畸形条目文件触发 panic

现状：`decode_entry_content`（`src/vault_file/entry.rs:266`）先调 `entry_file_aad`
（`crates/vault-crypto/src/vault_crypto/mod.rs:193`），后者经 `push_aad_segment`
（同文件 :180）断言：

```rust
assert!(!segment.is_empty(), ...);
assert!(segment.is_ascii() && !segment.contains('\0'), ...);
```

`file.id` 在这两条断言之前没有任何校验，而它来自**未经认证的外部内容**。

触发：`{"version":2,"id":"",...}`，或 id 含非 ASCII、含 NUL 的 `.enc` 文件。
影响：进程 panic 而不是返回错误；`read_all_entries`（`src/vault_file/entry.rs:198`）的
「跳过不可读条目」语义随之失效——本应被跳过并记入 `unreadable_ids` 的文件会带走整个宿主进程。
同一路径在 `resolve_conflict` 中可达。

处置口径：在 `decode_entry_content` 解析出 `EntryFileV2` 之后、构造 AAD 之前校验 id，非法即返回
`EntryCorrupted`。复用 2.1 的校验函数，一次修法同时覆盖两条入口。

## 3 中优先级

### 3.1 落盘缺目录同步

| 写落点 | 位置 | 现状 |
| --- | --- | --- |
| `write_atomically`（条目文件、`.vault-meta`） | `src/vault_file/mod.rs:134` | 无 `sync_all` |
| `atomic_write`（配置） | `src/atomic_write.rs:5` | 文件 `sync_all`，父目录未同步 |
| `write_private_file`（明文导出） | `src/plaintext_export.rs:60` | 文件 `sync_all`，父目录未同步 |

rename 本身不是持久操作：断电时目录项可能未落盘。`.vault-meta` 与条目文件是整库可恢复性的关键面，
丢失后果远大于普通配置。

处置口径：统一到一个 `durable_write`——写 tmp、`sync_all`、rename、同步父目录（Unix 上
`File::open(parent)?.sync_all()`，Windows 上尽力而为）。不改 rename 语义，只补同步。

### 3.2 `VACUUM INTO` 用 `format!` 拼路径

`src/security_db/state.rs:545`：

```rust
conn.execute_batch(&format!("VACUUM INTO '{}'", backup_path.to_str()...)?)
```

rusqlite 不支持给 `VACUUM INTO` 传参数，路径含单引号（如用户名带 `'`）即语法错误。
处置口径：至少转义单引号（`replace('\'', "''")`）；更稳的做法是先写到已校验的临时文件名，成功后再 rename。

## 4 一致性项

| 位置 | 问题 | 处置 |
| --- | --- | --- |
| `src/security_db/rekey.rs:101` | `dek.expose() != session.dek.expose()` 为非恒定时间比较，同类型已有 `ct_eq` | 改为 `!dek.ct_eq(session.dek())` |
| `src/vault_file/meta.rs:238` | `validate_meta_v2` 校验了 vaultId / slotId / cipher，但 manifest 条目 id 只查排序 | 复用 2.1 的校验函数 |
| `src/atomic_write.rs:11` | `File::create` 会截断并跟随符号链接，与 `write_private_file` 的 `create_new` 口径不一致 | 统一为 `create_new` |
| `src/security_db/state.rs:107` | 生物识别失败原因超限时取 `keys().next()`，淘汰的是任意键而非最旧 | 按时间戳淘汰，或注释写明「任意淘汰」 |
| `src/security_db/state.rs:146` | 锁定态每记一条事件就打一条 `warn!`，高频场景是日志噪音 | 降为 `debug!` |
| `src/sync_engine/preview.rs:52` | `parse_entry_id` 接受任意 `rest`（含 `/`），不拒绝嵌套路径 | 与 2.1 共用同一校验 |

## 5 已验证的质量基线

| 检查项 | 结论 | 判据 |
| --- | --- | --- |
| 生产路径崩溃点 | 无 `unwrap` / `expect` / `panic` / `assert` | 命中项全部落在 `#[cfg(test)]` 或 `src/test_support/`；例外仅 `src/vault_file/meta.rs:147`（HMAC 密钥长度）与 `:153`（序列化不变量），均为编译期不变量 |
| 锁 poisoning | 全部 `unwrap_or_else(\|e\| e.into_inner())` | 无一处会因毒化级联 panic |
| 敏感类型零化 | `Dek` / `Kek` / `DbKey` / `MetaKey` / `PerEntryKey` / `VaultPlaintext` / `SecureString` 均 `Zeroize` + `Drop`，Debug 输出 `[REDACTED; N bytes]`；`open_dek` 的中转明文由 `Zeroizing` 持有（0.2.2 补齐） | `crates/vault-crypto/src/vault_crypto/types.rs` |
| 审计 pending | 三个队列都有上限与丢弃计数 | 无界增长不存在 |
| 全量重加密 | 先全部暂存，全部成功才批量 rename，失败清理完整 | `src/vault_file/entry.rs:112` |
| 密码学常量 | 密钥长度、nonce 长度、AAD 前缀均为常量，无运行时动态分支 | `crates/vault-crypto/src/vault_crypto/mod.rs` |

## 6 处置顺序

| 批次 | 范围 | 验收 |
| --- | --- | --- |
| 1 | 2.1 + 2.3（同一修法：`entry_file_path` 与 `decode_entry_content` 收口 id 校验） | 三条越界/畸形用例转绿，`npm run check` 全绿 |
| 2 | 2.2（tmp 自愈） | 预置 tmp 用例转绿 |
| 3 | 3.1（durable_write） | 落盘用例（目录同步部分按平台门控） |
| 4 | 3.2 与第 4 节 | 无新增用例，靠既有门禁回归 |

第 1 批改动最小、收益最大，应优先；第 3 批涉及平台差异，单独一轮。

## 7 复现与检查

| 目的 | 命令 |
| --- | --- |
| 崩溃点普查 | `rg -n '\.unwrap\(\)\|\.expect\(\|panic!' src crates --glob '*.rs'`，逐条确认落在测试或编译期不变量 |
| 断言普查 | `rg -n 'assert!\(' crates/vault-crypto/src/vault_crypto/mod.rs` |
| 临时文件落点 | `rg -n 'with_extension\("tmp"\)\|TEMP_SUFFIX' src` |
| 布局白名单 | `rg -n 'RepositoryContainsForbiddenFile' src` |
| 门禁 | `npm run check` |

## 8 处置结果（0.2.1）

四批一次落地，逐项对照第 2–4 节。

| 项 | 状态 | 落点 |
| --- | --- | --- |
| 2.1 条目 id 校验只覆盖一条分支 | 已修 | `vault_file::is_safe_entry_id` 成为唯一判据；`entry_file_path` 改为返回 `Result` 并在咽喉点校验；`import_remote_entry` 增加 `expected_id` 比对；`parse_entry_id` 复用同一判据；`recovery_key::session` 的本地副本改为转发 |
| 2.2 残留 `.tmp` 让仓库不可写 | 已修 | `check_repository_layout` 进入前调 `clean_temp_files`；`clean_temp_files` 只删常规文件与符号链接；`write_atomically` 失败清理暂存 |
| 2.3 未认证字段进断言 | 已修 | `decode_entry_content` 在构造 AAD 之前校验 id，非法即 `EntryCorrupted` |
| 3.1 落盘缺目录同步 | 已修 | 新增 `atomic_write::durable_write`（`create_new` 建暂存、文件 `sync_all`、rename、`sync_dir`）；`write_atomically` 与 `plaintext_export` 均接入 |
| 3.2 `VACUUM INTO` 路径拼接 | 已修 | 内联前 `replace('\'', "''")` |
| 4 `rekey` 非恒定时间比较 | 已修 | 改用 `Dek::ct_eq` |
| 4 manifest 条目 id 未校验 | 已修 | `validate_meta_v2` 增加 id 白名单检查 |
| 4 `atomic_write` 用 `File::create` | 已修 | 统一为 `create_new`，已存在则先删再建 |
| 4 生物识别失败原因淘汰策略 | 已修 | 改为按时间戳淘汰最早一条 |
| 4 锁定态审计日志噪音 | 已修 | `warn!` 降为 `debug!` |
| 4 `parse_entry_id` 接受嵌套路径 | 已修 | 追加 `is_safe_entry_id` 过滤 |

新增回归用例（`tests/vault_file.rs`）：

| 用例 | 断言 |
| --- | --- |
| `entry_file_path_rejects_unsafe_entry_id` | 空串、`.`、`..`、`../evil`、含分隔符、含 NUL、非 ASCII 一律 `EntryCorrupted` |
| `decode_entry_file_rejects_unsafe_id_instead_of_panicking` | 畸形 id 的条目文件返回错误而不 panic |
| `check_repository_layout_self_heals_stale_temp_files` | 根与 `entries/` 下的残留 `.tmp` 被清掉且校验通过 |
| `read_vault_meta_v2_rejects_unsafe_manifest_entry_id` | manifest 内越界 id 判为 `VaultCorrupted` |

门禁：`npm run check` 全绿（fmt / clippy / 测试 / 文档边界 / 依赖自洽）。