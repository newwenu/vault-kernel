# I01 — 安全基线收紧规格

> 定位：本规格只处置三份分析文档里「不碰落盘格式、不扩公开面、不新增依赖」的收紧项——
> `N3`（行尾转换）、`G13`（DEK 明文残留）、`G14`（unsafe 无门禁）、`G20`（macOS 支未编译）
> 与同步层批次 0（版本判定次序）。判据以代码与用例为准，本文不复述门禁文本；处置状态在 §8 勾选。

## 1 结论

| 项 | 来源编号 | 一句话 | 改动面 | 契约 | 格式 |
| --- | --- | --- | --- | --- | --- |
| 行尾转换未禁止 | `N3` | 仓根缺 `.gitattributes`，Windows 侧 `autocrlf` 可静默改写内核仓工作树行尾 | 仓根 1 个新文件 + 1 条用例；保险库仓同项移交格式批 | 不变 | 无 |
| DEK 明文残留 | `G13` | `open_dek` 的中转明文未零化，与已声明的零化基线不一致 | `crates/vault-crypto` 1 处 | 不变 | 无 |
| unsafe 无门禁 | `G14` | 全仓唯一生产 unsafe 无 lint 兜底，新增 unsafe 不会被拦 | 两个 crate 根 + 1 处豁免 + 1 条用例 | 不变 | 无 |
| macOS 支未编译 | `G20` | `crates/vault-platform` 的 macOS 支在 CI 里从不编译 | `.github/workflows/ci.yml` 1 行 + 一项实测 | 不变 | 无 |
| 版本判定次序 | 同步分析 §6 | 先布局校验后读版本，新版本仓库被误报「含禁用文件」 | `src/sync_engine/pull_push.rs` 两行次序 + 3 条用例 | 不变 | 无 |

总判断：五项都是「判据明确、回滚代价接近零」的收紧项。公开面（`api` 转出符号、`dto` 字段、
`port` 能力集）与落盘格式（`.vault-meta` / `entries/*.enc` 的字节形态）均不变，因此整体按档 1。

## 2 依据与边界

来源（处置状态各自登记在原文，本批只在原文状态表追加落点）：

- `docs/analysis/reference-gap-analysis.md`：`G13` / `G14` / `G20` 的现状取证与处置口径；
- `docs/analysis/sync-evolution-analysis.md`：§6 的次序问题、§10 的 `N3`；
- `docs/store/code-quality-audit.md` §5：本批不改它已声明的基线，只补「中转明文」这一处漏点。

边界（本批明确不做，理由见 §4）：

- 不碰落盘格式，故 `G7` / `G8` 不在本批；
- 不扩公开面，故 `G15` 不在本批；
- 不新增第三方依赖、不改门禁段数，故 `G16` / `G18` / `G19` 不在本批；
- 不动 `crates/vault-platform` 的 unsafe：平台 FFI 是合理豁免，禁它只会给平台支加噪音。

## 3 逐项规格

### 3.1 `N3` 行尾转换未禁止（完整性）

风险面有两处，落点不同，本节分开处置。

内核仓：仓根无 `.gitattributes`，本机 `core.autocrlf` 一旦为 `true`，检出时会把索引里的 LF 换成 CRLF，
提交时再换回去。语义无损，但 `git ls-files --eol` 会长期混着 `w/crlf` 与 `w/lf`，任何按字节比对的判据
都会在不同机器上得到不同结果。

保险库仓（用户数据所在的独立 git 仓库）：`.enc` 与 `.vault-meta` 的字节被改写即 sha256 不符，
manifest 逐条比对（`src/vault_file/meta.rs` 的 `verify_manifest`）直接判 `VaultManifestMismatch`；
两侧字节不同还会让 `.enc` 每次提交都产生假 diff，冲突检测退化成「永远冲突」（同步分析 §3 的判据 B）。

处置口径：

1. 内核仓写 `* text=auto eol=lf`，一行：索引恒 LF、工作树恒 LF，本机 `core.autocrlf` 彻底失效。
   本仓全是源码、文档与脚本，没有字节敏感文件，`text=auto` 的启发式误判风险为零。
2. 内核仓**不写** `*.enc -diff` / `.vault-meta -diff`：这两类文件只存在于保险库仓，写在内核仓是永远
   匹配不到的空规则，还会让人误以为风险已经处置。
3. 保险库仓的 `.gitattributes`（`* -text`，理由见上）移交格式批：`check_repository_layout` 的白名单
   只放行 `.vault-meta` / `.gitignore` / `.git` / `entries/` 四个名字，新增文件名即落盘格式变更，
   与本批「不碰落盘格式」的边界冲突（见 §4）。
4. 不改 `MINIMAL_GITIGNORE`：仓库内的 `.gitignore` 由内核自己写，管的是「本机态不入库」，
   与「行尾不改写」是两件事，混在一处会让两套判据互相牵连。

验收：新增用例断言仓根 `.gitattributes` 的内容恰为 `* text=auto eol=lf` 一行——多出任何一行
（尤其 `* -text`）即口径回退。人工复核两条：`git check-attr -a -- src/lib.rs` 输出 `text: auto` 与
`eol: lf`；`git ls-files --eol` 全仓 `w/lf`、零 `w/crlf`。两条都依赖本机 git 与已入库文件，不进用例。

### 3.2 `G13` DEK 明文残留（机密性）

现状：`crates/vault-crypto/src/vault_crypto/mod.rs` 的 `open_dek`（约 :111–:140）里
`let plaintext = cipher.decrypt(...)` 是裸 `Vec<u8>`；拷进 `[u8; 32]` 后 `plaintext` 直接 drop，
DEK 明文残留在已释放堆上。`Dek` 自身零化，**中转明文没有**。

处置口径：

1. `let plaintext = Zeroizing::new(cipher.decrypt(...).map_err(|_| VaultError::InvalidPassword)?);`
2. 其余不动：长度校验（`try_into` 失败映射 `VaultCorrupted`）、错误映射语义（GCM 解密失败一律
   `InvalidPassword`）均保持原样。
3. 本项只改这一处。同文件 `decrypt_entry_blob` / `decrypt_field` 的 `combined` 是密文，
   `derive_kek` 的输出已是 `Kek`（自身零化），都不需要额外处理——写进本节是为了避免下一轮
   把「顺手加 Zeroizing」当成同类缺口又改一遍。

验收：无自动判据（堆残留不可观测）。判据 = 代码评审 + 本节登记；评审只需确认 `open_dek` 内
明文中转变量类型是 `Zeroizing<Vec<u8>>`，且不存在裸 `Vec<u8>` 中转。

### 3.3 `G14` unsafe 无门禁（安全基线）

现状：`src/lib.rs:1` 只有两条 clippy deny；`crates/vault-crypto/src/lib.rs` 无任何 lint 属性；
全仓生产代码唯一 `unsafe` 在 `crates/vault-crypto/src/vault_crypto/types.rs:108`
（`SecureString::drop` 里的 `String::as_bytes_mut`，用于原地零化）。新增 unsafe 目前无任何自动拦截。

处置口径：

1. `src/lib.rs` 顶部加 `#![deny(unsafe_code)]`；
2. `crates/vault-crypto/src/lib.rs` 顶部加 `#![deny(unsafe_code)]`；
3. `types.rs` 的该处加 `#[allow(unsafe_code)]` + 一行理由（零化必须原地改字节；Miri 无法覆盖清零语义，见 `G21`）；
4. **不**加进 `[workspace.lints.rust]`：那会连 `crates/vault-platform` 一起禁，而平台支的 8 处 FFI unsafe
   （`windows.rs` / `macos.rs` / `linux.rs`）是合理豁免；
5. 用 `allow` 而不是 `expect`：`[workspace.lints.rust]` 已有 `unfulfilled_lint_expectations = "deny"`，
   将来若零化改写成安全写法，`expect` 会立刻变成判红项。

验收：

- 编译期：`cargo clippy --all-targets --all-features -- -D warnings` 零告警（`deny(unsafe_code)` 是编译期判据）；
- 文本普查（新增用例）：扫 `src/**` 与 `crates/vault-crypto/src/**`，统计 `unsafe {` / `unsafe impl` /
  `unsafe fn` 三形态的出现位置，断言集合恰为 `crates/vault-crypto/src/vault_crypto/types.rs` 的 1 处；
  `crates/vault-platform/src/**` 不在此判据内。
- **判据必须按词元形态而非裸词**：`src/vault_file/mod.rs` 与 `src/vault_file/entry.rs` 的错误文案里含
  「unsafe entry id」，裸词扫描会假红。

### 3.4 `G20` macOS 支未编译（验证面）

现状：`.github/workflows/ci.yml` 的矩阵是 `[windows-latest, ubuntu-latest]`；
`crates/vault-platform/src/macos.rs`（`security-framework` / `core-foundation` 支）在 CI 里从不编译，
漂移只在用户机器上暴露。

处置口径：

1. 矩阵加 `macos-latest`；
2. OpenSSL 步骤已有 `if: runner.os == 'Windows'` 门控、`libsecret` 步骤已有 `if: runner.os == 'Linux'` 门控，
   都不需要改；
3. 落地时实测一项：macOS 上 `libsqlite3-sys` 的 bundled SQLCipher 是否需要 `OPENSSL_DIR`
   （`README.md` 的口径是 macOS 走 CommonCrypto、不需要该变量）。若实测相反，则在该 runner 上按同一方式注入，
   并把结论写回 `docs/CONTRIBUTING.md` §4 的前置说明；
4. 不动 `crates/vault-platform` 的任何 `cfg`：本项只补验证面，平台实现的改动属另一批。

验收：三平台 workflow 全绿；macOS 支至少编译通过（`cargo clippy --all-targets --all-features` 覆盖它，
含 `tests/ports.rs` 的强制转换断言，该用例不触真实钥匙串）。

### 3.5 版本判定次序（数据安全 / 误报）

现状：`src/sync_engine/pull_push.rs` 的 `validate_meta_identity`（:149）先 `check_repository_layout()`（:153），
后 `read_vault_meta_v2()`（:157）。后者对 `version > 2` 返回 `VaultError::VaultVersionTooNew`
（`src/vault_file/meta.rs:164`），经同文件的 `map_meta_error`（:17）收敛为 `SyncError::UnsupportedVaultVersion`。

影响（同步分析 §6.2）：旧内核拉取新内核产出的仓库时，布局白名单先撞上新目录，报
`RepositoryContainsForbiddenFile`，**永远走不到版本判定**。用户把「版本太旧」读成「仓库坏了」，
第一反应是删库重建；且报错发生在 `git pull` 已改写工作树之后，用户没有「不落地」的选择。

处置口径：

1. 把 `read_vault_meta_v2()` 提到 `check_repository_layout()` 之前；
2. 错误映射不动：`VaultVersionTooNew → UnsupportedVaultVersion`、`NotInitialized → NotInitialized` 已存在；
3. 次序反转后的语义对照：

| 远端仓库形态 | 反转前 | 反转后 |
| --- | --- | --- |
| v2 合法 | 布局通过 → 读 meta | 同（两处都通过） |
| v2 + 禁用文件 | `RepositoryContainsForbiddenFile` | 读 meta 通过 → 布局判红（同一错误码） |
| v3 + 新目录（本项要修的场景） | `RepositoryContainsForbiddenFile`（误报） | `UnsupportedVaultVersion` |
| v3 + 无新目录 | `UnsupportedVaultVersion` | 同 |
| v1 仓库 | 布局通过 → 读 meta → `UnsupportedVaultVersion` | 读 meta → `UnsupportedVaultVersion`（同码，提前一步） |
| 无 `.vault-meta` + 有杂项文件 | `RepositoryContainsForbiddenFile` | `NotInitialized` |

最后一行是**有意的语义变更**：远端根本不是保险库时，报「未初始化」比报「含禁用文件」更准。

4. 不得破坏「v1 仓库报 `UnsupportedVaultVersion` 而不是 `AlreadyExists`」这条既有约定
   （`src/lifecycle.rs:47` 的注释依赖它）。`validate_meta_identity` 只被同步路径调用，`initialize` 路径不经过它，
   反转不影响该约定。
5. `check_repository_layout` 的 `.tmp` 自愈（0.2.1 落点）在反转后不再覆盖 v3 仓库；v3 本来就该早退，
   v2 的正常链路不受影响。这条要写进提交说明，避免下一轮把它当回归。

验收（3 条用例，复用 `tests/sync_common` 夹具与 `test_support::doubles::InMemoryRemote` 替身）：

| 用例 | 构造 | 断言 |
| --- | --- | --- |
| 版本过新 + 新目录 | `.vault-meta` 的 `version = 3`，且仓库内含 `entries/<合法 id>/` 子目录 | `SyncError::UnsupportedVaultVersion`，且**不是** `RepositoryContainsForbiddenFile` |
| v2 + 禁用文件（回归） | 合法 v2 meta + 仓库根 `security.db` | 仍为 `RepositoryContainsForbiddenFile` |
| 无 meta（回归） | 空仓库目录 | `SyncError::NotInitialized` |

## 4 移交与不做

| 项 | 处置 | 理由 | 前置 |
| --- | --- | --- | --- |
| `G15` reveal 限速缺失 | 移交独立规格（下一份） | 补实现要新增 `api` 出口并让 `RevealResult` 真正有出口，删实现要摘掉 `dto` 与 `audit` 变体——两条路都动公开面与 `tests/public_surface.rs` 的 `API_SURFACE` 快照 / `contract_bindings` 的 decl 集合。本批口径是「零公开面变化」，混做会让快照改动与安全收紧的回归面叠在一起 | 先定「补 vs 删」：消费者侧是否需要 reveal 出口 |
| `G18` 供应链门禁 | 移交工程化批次 | 要加 `deny.toml` 并给单入口门禁加一段，属构建链与门禁形态改动 | `cargo deny` 在本机可用 |
| `G19` 工具链固定与披露流程 | 同上 | `rust-toolchain.toml` 会改变 CI 与本地编译器的取值口径 | 先定 channel 与 components |
| `G16` fuzz | 同上 | fuzz 目标不进 `[dependencies]`，需先定目录与崩溃样本回填口径 | 无 |
| `G7` / `G8` | 不做 | 都动 `.vault-meta` 语义与 `version` 升 3，属格式批，单独一轮 | 格式批次先立 |
| `N3` 保险库仓的 `.gitattributes` | 移交格式批 | 要写进保险库仓就得让 `check_repository_layout` 的白名单放行新文件名，属落盘格式变更；本批只统一内核仓口径（§3.1） | 格式批次先立 |
| `crates/vault-platform` 的 unsafe | 不做 | 平台 FFI 的合理豁免 | 无 |

## 5 验收与门禁

| 段 | 本批相关性 |
| --- | --- |
| 1 格式 | 新增 lint 属性与用例需过格式 |
| 2 静态检查 | `G14` 的编译期判据 |
| 3 测试 | §3.1 / §3.3 / §3.5 的新用例 |
| 4 文档边界 | 本规格与三份分析文档的状态登记更新 |
| 5 依赖自洽 | 本批无新增依赖，应保持零命中 |
| 6 错误静默 | §3.5 只改次序，不得引入丢弃错误值 |

新增用例目标：`tests/security_baseline.rs`（自动发现、不依赖 `test-support`，因此**不需要**在根清单加
`[[test]]` 条目）；§3.5 的用例落在既有同步目标内（取 `tests/vault_sync_db.rs` 与 `tests/vault_file.rs`
中夹具已就绪者），这类目标已在清单里声明 `required-features = ["test-support"]`，不改清单。

CI：三平台（`windows-latest` / `ubuntu-latest` / `macos-latest`）全绿。

## 6 版本与变更记录

- 版本：`0.2.1` → `0.2.2`（`[workspace.package].version` 与 `package.json` 的 `version` 同步）；
- 五字段：来源「内核自主」；消费者「产品装配, 零界面装配」；契约「不变」；格式「无」；档位「1」；
- 理由一行：只收紧 lint、行尾口径与同步错误的判定次序，公开面与落盘格式均未变，故按档 1；
- 正文须点名三处行为：`.gitattributes` 新增、`open_dek` 明文零化、同步「版本先于布局」的判定次序。

## 7 取证与复核

| 目的 | 命令 |
| --- | --- |
| 行尾口径取证 | `git check-attr -a -- src/lib.rs`、`git ls-files --eol` |
| unsafe 面取证 | `rg -n 'unsafe \{|unsafe impl|unsafe fn' src crates --glob '*.rs'` |
| lint 面取证 | `rg -n 'deny\(unsafe_code\)' src crates` |
| 判定次序取证 | `rg -n 'check_repository_layout\(\)|read_vault_meta_v2\(\)' src/sync_engine/pull_push.rs` |
| CI 矩阵取证 | `rg -n 'matrix|os: \[' .github/workflows/ci.yml` |
| 明文中转取证 | `rg -n 'let plaintext|Zeroizing' crates/vault-crypto/src/vault_crypto/mod.rs` |
| 门禁 | `npm run check` |
| 单段复核 | `node scripts/check-docs.mjs`、`node scripts/check-deps.mjs`、`node scripts/check-silent-errors.mjs` |

## 8 清单

- [x] `N3` 新增仓根 `.gitattributes`（`* text=auto eol=lf`）｜验收：恰一行在场
- [x] `N3` 新增用例 `tests/security_baseline.rs` 断言恰为一行｜验收：`cargo test --all-features` 该用例转绿
- [x] `N3` 人工复核 `git check-attr -a -- src/lib.rs` 输出 `text: auto` / `eol: lf`、`git ls-files --eol` 零 `w/crlf`｜验收：复核结论写进提交说明
- [x] `N3` 保险库仓的 `* -text` 登记为格式批移交项｜验收：§4 移交表有该行
- [x] `G13` `open_dek` 中转明文改 `Zeroizing`｜验收：评审确认无裸 `Vec<u8>` 中转
- [x] `G14` `src/lib.rs` 加 `#![deny(unsafe_code)]`｜验收：静态检查段零告警
- [x] `G14` `crates/vault-crypto/src/lib.rs` 加 `#![deny(unsafe_code)]`｜验收：同上
- [x] `G14` `types.rs` 唯一 unsafe 加 `#[allow(unsafe_code)]` + 理由注释｜验收：同上
- [x] `G14` 新增 unsafe 词元普查用例（集合恰为 1 处豁免）｜验收：该用例转绿
- [x] `G20` `.github/workflows/ci.yml` 矩阵加 `macos-latest`｜验收：三平台全绿
- [x] `G20` 实测 macOS 是否需要 `OPENSSL_DIR`，结论写回 `docs/CONTRIBUTING.md` §4｜验收：结论行在场
- [x] §3.5 `validate_meta_identity` 版本读取提到布局校验之前｜验收：两行次序与本文 §3.5 一致
- [x] §3.5 新增「version = 3 + 子目录 → `UnsupportedVaultVersion`」用例｜验收：错误码不是 `RepositoryContainsForbiddenFile`
- [x] §3.5 回归「v2 + 禁用文件」「无 meta」两条用例｜验收：错误码分别为 `RepositoryContainsForbiddenFile` / `NotInitialized`
- [x] 三份分析文档的状态表追加落点（`G13` / `G14` / `G20` / `N3` / §6）｜验收：状态与落点一致
- [x] `CHANGELOG.md` 新增 `0.2.2` 条目（五字段 + 一行理由）｜验收：标题版本号等于 `[workspace.package].version`