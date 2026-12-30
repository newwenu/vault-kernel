# DTO 契约的生成与校验

内核的 DTO 契约面是「Rust 派生 → decl 表 → 单文件 TypeScript 生成物」。本文写清三者关系、
锚点与自洽模式；判据由 `tests/contract_bindings.rs` 断言。

## 1 组成

| 角色 | 位置 | 说明 |
| --- | --- | --- |
| 真源 | `src/dto/**`、`src/shared/**` 上带 `TS` 派生的类型 | 字段与序列化形态的唯一定义处 |
| decl 表 | `tests/contract_bindings.rs` 的 `entries()` | 逐项列出「类型 + 它的 decl 文本」，顺序即生成物顺序 |
| 渲染器 | `tests/support/contract/render.rs` | 头部 + 条目拼接，保持 ts-rs 原生口径 |
| 生成物 | 路径取自契约清单的 `output` | 单文件 TypeScript，不手工编辑 |

DTO 派生 `TS` 但不带 `export`：导出动作只在显式导出用例里发生，常规测试只做比对。

## 2 判据

1. **decl 唯一**：decl 表内文本不得重复（重复即同一类型被列两次）。
2. **decl 非空**：至少一条。
3. **集合相等**：源码 `src/dto` 与 `src/shared` 扫描出的 `TS` 派生类型名集合，必须与 decl 表
   的类型名集合**相等**——漏列与多列都判红。
4. **头部形态**：生成物必须保留 `JsonValue` 的 import 行（`RecoveryEntryDto` 依赖它）。
5. **字节比对**：有锚点时，渲染结果与锚点指向的生成物逐行比对，首个差异报出行号与两侧内容。
6. **自洽模式**：无锚点时，渲染两次并要求字节相等（确定性校验），同时执行 1–4。

## 3 锚点两级

| 环境变量 | 由谁注入 | 指向 | 用途 |
| --- | --- | --- | --- |
| `VAULT_CONTRACT_MANIFEST` | 宿主（产品仓的契约入口） | 契约清单的绝对路径 | 由清单取生成物路径，写盘或比对 |
| `VAULT_CONTRACT_OUT` | 本仓 `scripts/contract.mjs`（`gen`） | 生成物路径（绝对，或相对 crate 根） | 目录内自持时把生成物写到本仓内 |

两者都缺即自洽模式。`VAULT_CONTRACT_MANIFEST` 必须是绝对路径且以清单文件名结尾——路径推导只
发生在注入方，内核不自行推导仓库根。

## 4 目录内用法

| 命令 | 行为 |
| --- | --- |
| `npm run contract:gen` | 跑导出用例（`-- --ignored`），注入 `VAULT_CONTRACT_OUT` 写盘（默认落在 `target/contract/`） |
| `npm run contract:check` | 跑比对用例：自洽模式（确定性 + decl 集合）；外部已注入锚点时按注入值比对 |

产品仓的生成物由产品仓的契约入口负责写盘与比对，本仓的 `gen` 只产出可人工查看的本地副本，
不写入产品仓。

## 5 工具子集

契约工具住在 `tests/support/contract/`，是产品仓同名工具的裁剪副本，只保留测试需要的那部分：

| 模块 | 职责 |
| --- | --- |
| `decl.rs` | decl 表校验：唯一、非空、集合相等、源码扫描 |
| `manifest.rs` | 契约清单解析与按 `id` 取 `output` |
| `parse.rs` | 纯解析（不碰文件系统） |
| `paths.rs` | 纯文件系统操作（读写、路径解析） |
| `render.rs` | 生成物渲染与首个差异定位 |

不迁入的部分：仓库根推导与审计面。前者由锚点替代，后者属于产品仓的契约审计，本仓不重复实现。