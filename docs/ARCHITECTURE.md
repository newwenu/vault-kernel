# 内核架构

本文只描述内核自身：分层、端口、装配面、安全域与门控。判据以代码与测试为准，文档不重复判据文本。

## 1 分层与依赖方向

```
api（用例面）
  ↓
领域模块（security_db / vault_file / audit / biometric / clipboard_lease /
         lifecycle / password_strength / recovery_key / ssh_key /
         sync_engine / plaintext_export / shared）
  ↓
机制模块（conf_group / json_config / atomic_write / conf_lock / paths / conf_store / clock）
  ↓
契约面（dto / types / port / conf / storage_section）
```

规则：

- 依赖只向下，不向上；同一层内允许单向引用，禁止双向环。
- 组合入口留在上层（`api`），共享叶子下沉（`shared`），避免兄弟模块互相调用。
- 端口实现不在这条链上：内核只声明 `port::*`，实现由宿主的适配器 crate 提供并在装配时注入。
- 机制模块不进公开面（`pub(crate)`）；外部只需要 crate 根的 `ConfGroup` / `LoadPolicy` 两个 trait 名
  与 `conf::UpdateError`。`conf_group_shims!` 的展开体写成 `$crate::ConfGroup`，故这两个名字必须从
  crate 根再导出。

## 2 模块职责

| 模块 | 职责 | 可见性 |
| --- | --- | --- |
| `api` | 用例入口（保险库 CRUD、解锁、同步、剪贴板、审计、SSH），参数校验 + 领域编排 | `pub` |
| `security_db` | SQLCipher 加密库：连接、迁移、条目读写、审计写入 | `pub(crate)` |
| `vault_file` | 整库文件落盘与备份、临时文件回收 | `pub(crate)` |
| `audit` | 审计事件记录与查询（直写自有库，无端口） | `pub(crate)` |
| `biometric` | 生物识别凭据编排（三态：不可用 / 未登记 / 已登记） | `pub(crate)` |
| `clipboard_lease` | 剪贴板租约：写入即起租，到期自动清除 | `pub(crate)` |
| `lifecycle` | 会话生命周期（readyness / prepare / finalize） | `pub(crate)` |
| `password_strength` | 强度评估（`zxcvbn` 封装） | `pub(crate)` |
| `recovery_key` | 恢复密钥派生与校验 | `pub(crate)` |
| `ssh_key` | SSH 密钥解析、指纹、加密落盘 | `pub(crate)` |
| `sync_engine` | 同步编排：把 `SyncTransport` 的能力组织成用例 | `pub(crate)` |
| `plaintext_export` | 明文导出：唯一的明文出口，调用方需显式经过 | `pub(crate)` |
| `shared` | 跨模块共享叶子（错误映射、字段加解密、纯 helper） | `pub(crate)` |
| `conf_group` / `json_config` / `atomic_write` / `conf_lock` / `paths` / `conf_store` | 配置组机制（详见 [CONF-CONTRACT.md](./CONF-CONTRACT.md)） | `pub(crate)` |
| `clock` | 系统时钟实现，全仓唯一取时落点 | 私有，经 `api::config` 转出 |
| `conf` / `storage_section` | 内核配置组定义与存储分区 | `pub` |
| `dto` / `types` / `port` | 契约面：DTO、错误类型、端口声明 | `pub` |
| `test_support` | `TestScope` 夹具（临时根、注入、清理） | `pub`，`test` 或 `test-support` 特性下编译 |

## 3 端口与适配器

端口目录的唯一真源是 `src/port/mod.rs` 的 `PORTS` 九行表；`PortKind` 是闭集
（`Trait` / `ValueObject` / `None`），门禁按形态分支判定而不靠描述字符串匹配。

| 形态 | 端口 | 适配器归属 |
| --- | --- | --- |
| `ValueObject` | `VaultRoots`（`db_path` / `backups_dir` / `audit_dir`） | 装配层构造，不是可替换接口 |
| `Trait` | `Clock` / `ConfStore` | 内核内实现（`SystemClock` / `VaultConfStore`），无平台依赖 |
| `Trait` | `SecretStore` / `BiometricGate` / `Clipboard` / `SshAgent` | 平台 crate（三支按 target 段择一） |
| `Trait` | `SyncTransport` | 宿主同步适配器 |
| `None` | `AuditSink` | 不建端口：审计写自有库、时间由 `Clock` 供给 |

纪律：

- 能力集只增不删；后续批次只加方法、不改签名。
- 错误分类属于端口契约：`BiometricGate` 的三态不可压成两态，`SyncTransport` 有独立的
  `SyncTransportError`。
- 测试替身（`FixedClock` / `TempRoots` / `MemoryConf` / `MemorySecretStore` / `FakeGate` /
  `RecordingClipboard` / `RecordingAgent` / `InMemoryRemote`）住内核，生产实现住适配器。

## 4 装配面

装配（宿主侧）只做三件事，且都必须在内核被调用之前完成：

1. 构造 `VaultRoots` 并交给 `security_db` 的构造入口；
2. 构造 `Clock` 与 `ConfStore` 实现并注入；
3. 调用 `conf::install_conf_roots(data, conf)` 注入配置根。

根注入是内核唯一接受路径的入口：内核不自算系统目录、不读环境变量决定落点。宿主启动点与
测试夹具各调用一次，两处取值必须相同——漂移由 canonical 落盘断言兜底。

## 5 安全域分区

| 域 | 约束 | 载体 |
| --- | --- | --- |
| 加密落盘 | 数据库由 SQLCipher 加密，`PRAGMA` 序列固定 | `tests/sqlcipher_pragma.rs` |
| 明文出口 | 明文只经 `plaintext_export` 出内核，其余路径不返回明文字段 | 模块可见性 + 用例 |
| 外联 | 内核不发起网络请求；出站能力只经端口暴露 | `tests/egress_guard.rs` |
| 日志卫生 | 日志不含密钥材料、明文口令与完整凭据 | `tests/log_hygiene.rs` |
| 残留 | 迁出后不应留下的旧机制与旧路径不回归 | `tests/legacy_residue.rs` |

## 6 特性门控

| 特性 | 作用 | 门控方式 |
| --- | --- | --- |
| `test-support` | 编译 `test_support`（`TestScope`）并启用 `tempfile` | 用例目标的 `required-features` |
| `slow-tests` | 慢用例（大库、长时操作） | 用例内 `#[ignore]` 或特性判定 |
| `git-tests` | 真实 git 后端的联调用例 | 同上 |

`[[test]]` 的 `required-features` 是有意为之：不带特性时整包 `cargo test` / `clippy --all-targets`
跳过该目标，而显式 `cargo test --test <name>` 缺特性会报错退出——不退化为「0 用例静默通过」。

`tests/kernel_scan.rs` 与 `tests/contract_bindings.rs` 不依赖 `test-support`：前者只读本 crate
`tests/` 的源文本，后者只读契约输出镜像。

## 7 依赖纪律

- 直接依赖等于 24 项白名单（`tests/layering.rs` 等值断言，只减不增）。
- 不得出现 `[target.*dependencies]`：平台库必须住在平台 crate。
- `tempfile` 是唯一的双声明项：`[dependencies]` 侧 optional（供 `test-support`），
  `[dev-dependencies]` 侧供 `cfg(test)` 单元测试。
- 所有 path 型依赖必须落在本仓内，不得越界（`scripts/check-deps.mjs`）。
- 内核源码与 `tests/**` 不引用宿主 crate 名与宿主目录布局（`tests/doc_boundary.rs` /
  `tests/kernel_scan.rs`）。

## 8 测试面

| 用例目标 | 判什么 |
| --- | --- |
| `tests/layering.rs` | 依赖白名单、无 target 段、dev 面与双声明 |
| `tests/port_catalog.rs` | 端口目录九行七列、能力集、平台标识零引用 |
| `tests/public_surface.rs` | 对外符号面（公开项集合） |
| `tests/dto_contract.rs` | DTO 字段与序列化形态 |
| `tests/contract_bindings.rs` | DTO 契约 decl 集合与生成物（见 [CONTRACT.md](./CONTRACT.md)） |
| `tests/kernel_scan.rs` | `tests/**` 元扫描：不得经宿主的契约工具读仓库根 |
| `tests/doc_boundary.rs` | `src/**` 文档注释不点名宿主与仓库布局 |
| `tests/conf.rs` | 配置组落盘、加载、锁与 canonical 字节 |
| 其余按域 | 审计、生物识别、剪贴板、生命周期、强度、恢复密钥、SSH、同步、CRUD、库文件 |

## 9 平台成员 `crates/vault-platform`

内核只声明端口，平台实现住在独立成员 crate `assistant-vault-platform`（本仓 workspace 成员，
包名 `assistant-vault-platform`）：

| 文件 | 职责 |
| --- | --- |
| `src/lib.rs` | 平台别名 `PlatformKeyStore`（按 target 择一）、`create_key_store()`、`warm_up_keyring_backend()` |
| `src/windows.rs` / `src/macos.rs` / `src/linux.rs` | Windows Hello / Touch ID / libsecret 三支生物识别与钥匙串后端 |
| `src/clipboard.rs` | `ArboardBackend`（`Clipboard` 端口实现） |
| `src/ssh_agent/{mod,windows,unix}.rs` | `create_agent_bridge()` 三支桥（Pageant / OpenSSH Agent / Unix `ssh-add`） |
| `src/identity.rs` | `APP_IDENTIFIER`：钥匙串命名空间名的唯一来源 |
| `tests/ports.rs` | 强制转换与工厂构造断言（不触碰真实密钥链与剪贴板） |

纪律：

- 该成员是**本仓唯一持有平台库**的 crate；内核自身仍零 `[target.*dependencies]`。
- 只经内核门面取符号（`api::storage` / `port::*` / `types::VaultError`），不引用产品仓 crate。
- `APP_IDENTIFIER` 由本成员的 `build.rs` 注入（`rerun-if-env-changed` + 取值校验），
  求值规则与产品仓同名常量逐字同构；两份拷贝的漂移由产品仓一条对拍断言兜底。
- 具体桥类型不外露：宿主只经工厂取 `Box<dyn SshAgent>` / `Box<dyn BiometricKeyStore>`。