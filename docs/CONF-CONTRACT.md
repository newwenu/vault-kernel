# `vault-config.json` 落盘契约

本文是内核配置组的落盘契约：字段、默认值、校验、上限、原子写、按组锁与旧布局接管。
判据由 `tests/conf.rs` 断言，本文只写约定。

## 1 组定义

| 项 | 取值 | 来源 |
| --- | --- | --- |
| 组短名 `GROUP` | `"vault"` | `impl ConfGroup for VaultConf` |
| 落盘文件名 `FILE_NAME` | `vault-config.json` | 同上 |
| 加载策略 `LOAD_POLICY` | `Strict`（未知键与损坏都报错，不写回） | 同上 |
| 落盘目录 | 配置根 + 存储分区段 | `get_conf_dir()` |
| 大小上限 `MAX_BYTES` | 未覆写（默认 `None`），上限由字段校验承担 | trait 默认值 |

`VaultConf` 另在自身导出两个固有常量 `GROUP` / `FILE_NAME`，宿主侧注册 applier 时只取这两个值，
不必引入 `ConfGroup` trait。

## 2 字段与默认值

| 字段 | 类型 | 默认 | 校验 |
| --- | --- | --- | --- |
| `vault_auto_lock_minutes` | `u16` | `5` | ≤ 1440（0 表示关闭自动锁） |
| `vault_lock_on_screen_lock` | `bool` | `true` | — |
| `vault_clipboard_clear_seconds` | `u16` | `30` | ≤ 600（0 表示不清剪贴板） |
| `vault_cipher_algorithm` | 枚举 `aes256Gcm` / `chacha20Poly1305` | `aes256Gcm` | 枚举封闭 |
| `vault_hibp_auto_audit` | `bool` | `true` | — |
| `vault_sync_remote_url` | `Option<String>` | `None` | 非空时不得含空白或控制字符，且须为受支持的形态（本地绝对路径 / `ssh` / `http(s)` / `user@host:path`） |
| `vault_ssh_auto_add` | `bool` | `false` | — |
| `vault_ssh_use_pageant` | `bool` | `true` | — |
| `vault_ssh_use_openssh_agent` | `bool` | `true` | — |
| `vault_ssh_auth_sock_override` | `String` | 空 | 非空时须为绝对路径且不含控制字符 |
| `vault_sync_last_at` | `Option<i64>` | `None` | — |
| `vault_sync_ssh_hosts` | `Vec<String>` | 空 | 每项非空、无空白、不含 `@` / `:` / `/`（裸主机名） |

落盘键名与结构体字段同名（`serde` 默认命名），字段级 `#[serde(default)]` 保证旧文件缺键可加载。

## 3 加载与写回

```
load(path):
  1. 存在 <path>.tmp → 读入、校验、原子写回、返回（recover_temp）
  2. 文件不存在 → adopt_legacy(path) 命中则校验后写回；否则用默认值写回
  3. 文件存在 → 先判 MAX_BYTES，再 Strict 反序列化（未知键/损坏即报错），最后 validate()
```

- 损坏不写回：反序列化失败直接返回错误，用户文件保持原样。
- 首次落盘：文件不存在时由加载路径写出默认值（或旧布局接管结果），保证「读必有文件」。
- `save` 先序列化再判 `MAX_BYTES`，超限报错不落盘。

## 4 原子写与 `recover_temp`

- 写盘顺序：建父目录 → 写 `<path>.tmp`（同名换扩展名）→ `sync_all` → `rename` 覆盖目标。
- 崩溃恢复：加载时若发现 `<path>.tmp`，读入内容并尝试解析；成功则校验后原子写回并删除临时文件，
  失败则丢弃临时文件并记日志（不改动用户配置）。
- 临时文件读取失败时保留文件供下次重试，不静默删除。

## 5 按组锁

- 粒度是「一组一把锁」：`GROUP` 短名 → 唯一 `Mutex`，同组互斥、异组并发。
- 锁覆盖整个「读 → 改 → 校验 → 写」：`update_group` 与 `apply_patch` 在锁内完成，返回前已写回。
- 锁登记表只在查表 / 建锁瞬间被持有；锁本体泄漏为 `'static` 以便守卫越过登记表存活。
- 不属于任何配置组的写路径用 `lock_named(<静态键>)`，键必须 `'static`，避免动态键造成无界泄漏。

## 6 旧布局接管（`adopt_legacy`）

- 触发点：目标文件不存在时。
- 读取对象：同目录下的历史 `config.json`。
- 行为：整份反序列化为 `VaultConf`，命中则校验后按新路径写回；未命中（无文件 / 解析失败 /
  字段不合法）则退回默认值。
- 旧路径下的文件不迁移、不删除：留在盘上即视为未登记余量，由宿主的清理流程处置。

## 7 canonical 落盘

同一 `VaultConf` 取值落盘后的字节必须稳定可复现：

- 缩进 2、键序由结构体字段序固定；
- 末尾有换行；换行统一为 `\n`（不出现 `\r`）；
- 不写空键、不写注释、不写尾随空格。

该约定使两侧（内核机制与宿主机制）对同一取值落盘字节逐字节可比，是跨仓对拍断言的判据基础。