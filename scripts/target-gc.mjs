#!/usr/bin/env node
// cargo target 目录垃圾回收：保守档（增量缓存 + 孤儿包产物）/ 应急档（不调 cargo，按时间保留）
// / 精确档（mark-and-sweep 活跃单元标记）
import fs from "node:fs";
import path from "node:path";
import { spawn, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(SCRIPT_DIR, "..");
const DEFAULT_DIR = ".";
const DATA_DIRS = new Set(["cargo-timings", "test-tmp", "tmp"]);
const ROOT_SKIP = new Set([
  ".cargo-lock",
  ".cargo-build-lock",
  ".cargo-artifact-lock",
  ".rustc_info.json",
  "CACHEDIR.TAG",
]);
const HASH16 = "([0-9a-f]{16})";
const HASH_NAME = /^[0-9a-f]{16}$/;
const LEGACY_PKG_NAME = new RegExp(`^(.*)-${HASH16}$`);
const DEPS_FILE_NAME = new RegExp(`-${HASH16}(?:\\.[^.]*)?$`);
const BUILD_UNIT_PATH = new RegExp(`/build/([^/]+)/${HASH16}/`);
const LEGACY_UNIT_PATH = new RegExp(`/build/(.+)-${HASH16}/`);
// 仅 1.100 之前布局有 profile 根的 deps/；1.100 起产物迁入 build/<pkg>/<hash>/out/，此式永不命中。
const DEP_ARTIFACT_PATH = new RegExp(`/deps/[^/]*-${HASH16}(?:\\.[^/]*)?$`);
const PRECISE_MARKS = ["cargo check --all-targets", "cargo build"];
// 精确档必须先跑 cargo 才能判定活跃集，磁盘写满时这一步会直接失败、白跑一次。
// 余量低于 DEFAULT_MIN_FREE 就先清 incremental 腾空间（零风险）；低于 MIN_FREE_HARD_FLOOR 只告警、仍直接尝试，
// 失败后由脚本自动改跑保守档腾空间并重试一次，不再要求人工分步执行。
// 硬底线取实测值：余量 66 MB 时 cargo 收尾能成功，32 KB 时写 .rustc_info.json 失败（退出码 101）。
const DEFAULT_MIN_FREE = 1024 ** 3;
const MIN_FREE_HARD_FLOOR = 64 * 1024 ** 2;
const COST_RANK = {
  orphan: 0,
  cache: 1,
  data: 1,
  deadlink: 2,
  unit: 3,
  buildUnit: 4,
  wipe: 5,
};
// 档位名的唯一来源：头部打印与 --json 报告的覆盖校验都用它，避免两处字符串各自维护
const MODE_NAMES = {
  precise: "精确档",
  conservative: "保守档",
  emergency: "应急档",
  wipe: "整根档",
};

// 档位由开关唯一决定：标题打印与 --json 报告的覆盖校验都走这里，
// 避免「标题用嵌套三元、校验用硬编码数组」两套口径各自漂移。
function modeNameOf(opts) {
  if (opts.wipe) return MODE_NAMES.wipe;
  if (opts.emergency) return MODE_NAMES.emergency;
  return opts.precise ? MODE_NAMES.precise : MODE_NAMES.conservative;
}

const HELP = `target-gc：cargo target 目录垃圾回收

用法
  node scripts/target-gc.mjs [选项]

默认只做扫描报告，不删除任何文件。

档位
  精确档（默认）       先跑一遍你日常用的 cargo 命令并解析 --message-format=json，
                       拿到本次构建真正引用的单元目录（活跃集），再删除所有非活跃单元目录与随之失效的根级硬链接。
                       同时清 incremental/ 与同包同目标的历史变体（换过 features / RUSTFLAGS / 工具链留下的副本），
                       这两类都是单调垃圾：删掉的不会在下次构建后长回来。
                       bin/example 被 uplift 到 profile 根后，消息里只剩根级路径、反推不出单元目录，
                       此时用消息里的 package_id + target{name,kind} 反查 build/<pkg>/<hash>/fingerprint/ 的目标标签补全。
                       默认标记命令：${PRECISE_MARKS.join(" + ")}；用 --mark 换成你自己的日常命令。
                       交叉目标 profile（target/<triple>/<profile>）在标记命令没带 --target 时天然全部非活跃，
                       按「该目标本轮未构建」清理（等价 cargo clean --target <triple>），不视为覆盖不足。
                       跑标记命令前会先查余量：低于 --min-free 就先清 incremental 腾空间（零风险），
                       腾完按「读数 + 已清量」推算余量（不等文件系统结算）；推算仍低于 64 MB 只告警，
                       照样直接跑标记命令；标记命令因空间不足失败时，脚本自动改跑保守档腾空间，
                       再重试一次标记命令并继续精确档（预演模式不删文件，改为输出保守档报告）。
  保守档（--conservative）清 incremental/ 全部历史快照 + 清理工作区已不存在的包（重命名/删除的 crate）留下的单元目录。
                       不需要编译，也不会让任何单元失效：指纹里记的是 -C incremental=<path> 这个标志而非目录内容，
                       删掉增量缓存后下一次构建仍然全部 fresh。
                       但它属振荡回收：被删的增量会话会在下次重编该 crate 时重新写回，净回收接近 0，
                       同包同目标的历史变体一个也清不掉。只在「跑不了 cargo」或想零风险探一下时用。
  应急档（--emergency） 磁盘写满、cargo 根本跑不起来时的兜底。全程不调用 cargo（不跑标记命令、不读 cargo metadata），
                       只按磁盘上已有证据判定：每个包的每个目标（build/<pkg>/<hash>/，按 fingerprint 里的目标标签分组）
                       保留最近 --keep 个单元目录，其余回收，
                       同时清 incremental/ 与指向已回收单元的根级硬链接。
                       1.100 之前布局：profile 根下的 deps/ 与 .fingerprint/ 不动，只删 build/ 下的单元目录。
                       1.100 起布局：指纹位于 build/<pkg>/<hash>/fingerprint/，随单元目录一并回收。
                       代价：被删单元需要重建；正确性不受影响（target/ 整体只是缓存）。
                       注意 invoked.timestamp 只在真正编译时刷新，它是「上次编译时间」而非「上次使用时间」，
                       所以保留的未必是当前配置用的那个单元（离线无更准信号）。
  整根档（--wipe）     直接删掉所选 profile 目录（等价于对该 profile 执行 cargo clean）。

选项
  --dir <path>          cargo 工作目录（默认 ${DEFAULT_DIR}，相对仓库根；必须在仓库内）
  --target-dir <path>   target 目录（默认 <dir>/target；target/test 这类隔离根会自动识别。
                        相对路径先按 --dir 解析，找不到再按仓库根解析）
  --profile <name>      只处理指定 profile（可重复；debug 精确匹配，test 匹配隔离根 test/debug）
  --emergency           应急档：不调用 cargo，每包每目标按 invoked.timestamp 保留最近 --keep 个单元目录
  --keep <n>            应急档「每包每目标」保留的单元目录数（默认 1，按 fingerprint/invoked.timestamp 的上次编译时间排序）
  --min-free <GB>       精确档跑标记命令前的余量门槛（默认 1 GB；低于它先清 incremental 腾空间，0 表示关闭预清理）
  --conservative        保守档：不调用 cargo，只清 incremental/ 与孤儿包单元（振荡回收，仅跑不了 cargo 时用）
  --precise             精确档（已是默认档，保留此参数只为显式声明）
  --mark <command>      精确档自定义标记命令（可重复，自动追加 --message-format=json）
  --no-shakedown        精确档清理后不跑收尾复验
  --wipe                整根删除所选 profile
  --include-data        连 cargo-timings / tmp / test-tmp 一起统计并清理
  --budget <GB>         回收上限，按「重建代价最小优先」的顺序填充，单项超出剩余额度则跳过
                        顺序：孤儿包 → 缓存/附属数据 → 失效硬链接 → deps 产物（仅 1.100 之前布局出现）→ build script 产物
  --apply               真删（必须同时给 --yes）
  --yes                 确认执行
  --quarantine <dir>    不删除，改为移动到该目录（可恢复，跨盘会自动退化为复制）
  --json <file>         写出 JSON 报告
  --top <n>             Top 列表行数（默认 12）
  --force               跳过「有 cargo 进程在跑」的检查
  --kill-proc-macro-srv 删除前结束 rust-analyzer-proc-macro-srv（它们锁住过程宏 dll，
                        导致删除 EPERM / 重建 LNK1104；rust-analyzer 会按需重启；仅 Windows）
  --allow-mass          精确档删除单元占比超过阈值（90%）时仍然执行
  -h, --help

推荐用法
  node scripts/target-gc.mjs --apply --yes                      # 日常维护：精确档（默认），清增量与历史变体
  node scripts/target-gc.mjs                                    # 同上但只出报告不删（会跑一次标记命令）

  磁盘写满时精确档会先自动清 incremental 腾空间，并照样直接尝试标记命令；
  标记命令因空间不足失败时，脚本自动改跑保守档腾空间、再重试一次精确档，无需人工分步执行。
  仍要手动退让时按下面的顺序：
  1) node scripts/target-gc.mjs --conservative --apply --yes    # 保守档，先腾出空间（零风险，不调 cargo）
  2) node scripts/target-gc.mjs --apply --yes                   # 有余量后重跑精确档，做真正的一次性回收
  3) node scripts/target-gc.mjs --emergency --apply --yes       # 该 profile 没有增量可清时才是最后手段

  其它
  node scripts/target-gc.mjs --mark "cargo test --no-run" --apply --yes
  node scripts/target-gc.mjs --budget 20 --apply --yes          # 限量回收 20 GB
  node scripts/target-gc.mjs --profile test --wipe --apply --yes   # 清测试实例隔离目录

  覆盖 build / test / check 三种单元（更稳，耗时更长）：
  node scripts/target-gc.mjs --apply --yes \\
    --mark "cargo build --workspace --all-targets" \\
    --mark "cargo test --workspace --no-run" \\
    --mark "cargo check --workspace --all-targets"

说明
  · target/test 由 CARGO_TARGET_DIR 指向的独立构建根，脚本按普通 profile 处理，--wipe 才会整根删除。
  · 根级 *.exe / lib*.rlib 是 build/<pkg>/<hash>/out 产物的硬链接，
    只删单元目录不会释放空间，脚本会把失效的根级链接一起删掉。
  · 精确档对所有 profile 生效；只想清某一个就用 --profile。
  · 精确档的标记命令跑失败时先判断是否为空间不足：是则自动改跑保守档（同参数、真删）腾空间，
    再重试一次标记命令，成功则继续精确档；仍失败或非空间原因（如编译错误）则中止，不进入删除阶段。
    预演模式（未加 --apply）不删文件，空间不足时改为输出保守档报告。
  · 布局兼容：同一脚本按路径结构识别，不按 cargo 版本分支。1.100 起编译产物与指纹都在
    build/<pkg>/<hash>/ 下（out/ 与 fingerprint/ 同层，profile 根不再有 deps/ 与 .fingerprint/）；
    1.100 之前是 build/<pkg>-<hash>/ 单元 + profile 根 deps/ 产物 + .fingerprint/ 指纹。
    三种结构互不冲突，同一 target 里新旧残留混存也能一起识别。
  · 应急档不调 cargo，故不做孤儿包判定，也不清 deps/；它按「每包每目标保留最近 --keep 个单元」删，属于时间启发式。
  · 精确档一个活跃依赖产物都没识别到时（旧布局下 deps/ 存在但活跃集为空），跳过 deps/ 清理。
  · 精确档删除单元占比 ≥ 90% 视为「标记命令覆盖不足」，默认拒绝执行；真要整清用 --wipe。
    例外：target/<triple>/<profile> 且该三元没出现在任何标记命令的 --target 里——那是「该目标本轮没构建」，
    照常清理（等价 cargo clean --target <triple>），只打印提示。三元靠 rustc --print target-list 判定。
  · 所有删除项强制校验落在所属 profile 目录内，--quarantine 目录不允许位于 target 目录内。
  · 开始前与删除前各查一次：cargo / rustc 进程 + profile 的 .cargo-lock 是否被占用。
    进程检查 Windows 用 Get-Process、其它平台用 pgrep；锁检查只在 Windows 有效（Unix 的 flock 是协作式的）。
  · rust-analyzer 本体常驻不算冲突（它只在 check 时短暂起 cargo 进程），
    但它的 rust-analyzer-proc-macro-srv 会把 build/<pkg>/<hash>/out/*.dll 加载进进程：
    Windows 上删除这些单元报 EPERM、之后重建报 LNK1104（Unix 允许 unlink 被 mmap 的文件，无此问题）。
    默认只告警，加 --kill-proc-macro-srv 直接结束（该开关仅 Windows 生效）。
  · 平台差异：硬链接识别用 stat 的 dev+ino（Windows 需 bigint 避免精度丢失），Unix / Windows 通用；
    可用空间用 statfsSync；Windows 上的强制锁才是需要额外处置的唯一来源。
  · 统计口径：同一 inode 的硬链接只计一次；根级链接随单元删除时按 0 B 计。
  · 孤儿包判定用 cargo metadata --offline，失败退 --no-deps（都不触网、不更新索引）。
  · --dir 必须位于仓库内，target 目录必须位于 --dir 之内；--json 只接受 .json 后缀。
  · 收尾复验会依次重跑每一条标记命令，任一失败即判定删多了。`;

function fail(message) {
  console.error(`错误：${message}`);
  process.exit(2);
}

function positiveNumber(raw, flag) {
  const value = Number(raw);
  if (!Number.isFinite(value) || value <= 0) {
    fail(`${flag} 需要正数，收到「${raw}」`);
  }
  return value;
}

// 取值开关与布尔开关各一张表：原来每个开关都重复一遍「取下一个参数 + i += 1」，
// 新增开关只需往表里加一行，越界检查与未知参数兜底都只有一处。
// 用 Map 而非对象字面量，避免 --constructor 这类参数命中 Object.prototype。
const VALUE_FLAGS = new Map([
  [
    "--dir",
    (opts, value) => {
      opts.dir = value;
    },
  ],
  [
    "--target-dir",
    (opts, value) => {
      opts.targetDir = value;
    },
  ],
  [
    "--profile",
    (opts, value) => {
      opts.profiles.push(value);
    },
  ],
  [
    "--mark",
    (opts, value) => {
      opts.marks.push(value);
    },
  ],
  [
    "--quarantine",
    (opts, value) => {
      opts.quarantine = value;
    },
  ],
  [
    "--json",
    (opts, value) => {
      opts.json = value;
    },
  ],
  [
    "--keep",
    (opts, value) => {
      opts.keep = Math.max(1, Math.floor(positiveNumber(value, "--keep")));
    },
  ],
  [
    "--top",
    (opts, value) => {
      opts.top = Math.max(1, Math.floor(positiveNumber(value, "--top")));
    },
  ],
  [
    "--budget",
    (opts, value) => {
      opts.budget = positiveNumber(value, "--budget") * 1024 ** 3;
    },
  ],
  [
    "--min-free",
    (opts, value) => {
      const raw = Number(value);
      if (!Number.isFinite(raw) || raw < 0) {
        fail("--min-free 需要 >= 0 的数字（单位 GB，0 表示关闭预清理）");
      }
      opts.minFree = raw * 1024 ** 3;
    },
  ],
]);

const SWITCH_FLAGS = new Map([
  [
    "--precise",
    (opts) => {
      opts.preciseExplicit = true;
    },
  ],
  [
    "--conservative",
    (opts) => {
      opts.conservative = true;
    },
  ],
  [
    "--emergency",
    (opts) => {
      opts.emergency = true;
    },
  ],
  [
    "--no-shakedown",
    (opts) => {
      opts.shakedown = false;
    },
  ],
  [
    "--wipe",
    (opts) => {
      opts.wipe = true;
    },
  ],
  [
    "--include-data",
    (opts) => {
      opts.includeData = true;
    },
  ],
  [
    "--apply",
    (opts) => {
      opts.apply = true;
    },
  ],
  [
    "--yes",
    (opts) => {
      opts.yes = true;
    },
  ],
  [
    "--force",
    (opts) => {
      opts.force = true;
    },
  ],
  [
    "--allow-mass",
    (opts) => {
      opts.allowMass = true;
    },
  ],
  [
    "--kill-proc-macro-srv",
    (opts) => {
      opts.killProcMacroSrv = true;
    },
  ],
]);

function parseArgs(argv) {
  const opts = {
    dir: DEFAULT_DIR,
    targetDir: null,
    profiles: [],
    marks: [],
    precise: true,
    preciseExplicit: false,
    conservative: false,
    emergency: false,
    keep: 1,
    minFree: DEFAULT_MIN_FREE,
    shakedown: true,
    wipe: false,
    includeData: false,
    budget: null,
    apply: false,
    yes: false,
    quarantine: null,
    json: null,
    top: 12,
    force: false,
    killProcMacroSrv: false,
    allowMass: false,
  };
  const takeValue = (index, flag) => {
    const value = argv[index + 1];
    if (value === undefined || value.startsWith("--")) {
      fail(`${flag} 缺少取值`);
    }
    return value;
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "-h" || arg === "--help") {
      console.log(HELP);
      process.exit(0);
    }
    const setValue = VALUE_FLAGS.get(arg);
    if (setValue) {
      setValue(opts, takeValue(i, arg));
      i += 1;
      continue;
    }
    const toggle = SWITCH_FLAGS.get(arg);
    if (toggle) {
      toggle(opts);
      continue;
    }
    fail(`未知参数「${arg}」（用 --help 查看用法）`);
  }
  if (opts.conservative && opts.preciseExplicit) {
    fail(
      "--conservative 与 --precise 互斥（精确档已是默认档，去掉 --precise 即可）",
    );
  }
  if (opts.conservative && opts.marks.length) {
    fail("--conservative 不调用 cargo，不能与 --mark 同时使用");
  }
  if (opts.conservative) opts.precise = false;
  if (opts.emergency) {
    if (opts.conservative || opts.preciseExplicit || opts.marks.length) {
      fail(
        "--emergency 与 --conservative / --precise / --mark 不能同时使用（应急档不调用 cargo）",
      );
    }
    opts.precise = false;
  }
  if (opts.wipe) {
    if (opts.conservative || opts.preciseExplicit || opts.marks.length) {
      fail(
        "--wipe 与 --conservative / --precise / --mark 不能同时使用（整根删除不需要标记命令）",
      );
    }
    opts.precise = false;
  }
  if (opts.keep !== 1 && !opts.emergency) {
    console.warn("提示：--keep 只对应急档生效，当前档位忽略该参数");
  }
  if (opts.precise && !opts.marks.length) {
    opts.marks = [...PRECISE_MARKS];
  }
  return opts;
}

function fmtBytes(bytes) {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index += 1;
  }
  const digits = index === 0 ? 0 : value >= 100 ? 1 : 2;
  return `${value.toFixed(digits)} ${units[index]}`;
}

function padEnd(text, width) {
  const raw = String(text);
  const visual = [...raw].reduce(
    (sum, ch) => sum + (ch.charCodeAt(0) > 0x2e80 ? 2 : 1),
    0,
  );
  return raw + " ".repeat(Math.max(0, width - visual));
}

function padStart(text, width) {
  const raw = String(text);
  const visual = [...raw].reduce(
    (sum, ch) => sum + (ch.charCodeAt(0) > 0x2e80 ? 2 : 1),
    0,
  );
  return " ".repeat(Math.max(0, width - visual)) + raw;
}

function freeSpace(target) {
  try {
    const stat = fs.statfsSync(target);
    return stat.bsize * stat.bavail;
  } catch {
    return null;
  }
}

// 本进程的删除账本。Windows 的删除是异步释放的（文件处于 pending-delete），
// 紧接着 statfs 读到的仍是清理前的旧值；如果流程判定直接用裸读数，刚删掉几 GB
// 也会被判成「磁盘已满」，于是白跑一次保守档、甚至直接放弃。
// 所以判定口径统一为「基准读数 + 已删字节数」的推算下界，再与裸读数取大：
// 结算完成后裸读数更大，自动接管并成为新基准；未结算时用推算值，删掉的量是确定的。
// 裸读数只留给「清理前」的展示，不参与任何判定。
let spaceBaseline = null;
let spaceFreed = 0;

function noteSpaceBaseline(target) {
  if (spaceBaseline !== null) return spaceBaseline;
  const free = freeSpace(target);
  if (free !== null) spaceBaseline = free;
  return spaceBaseline;
}

function noteFreedBytes(bytes) {
  if (bytes > 0) spaceFreed += bytes;
}

function resetSpaceLedger() {
  spaceBaseline = null;
  spaceFreed = 0;
}

function trustedFree(target) {
  const observed = freeSpace(target);
  const base = noteSpaceBaseline(target);
  if (observed === null) return base === null ? null : base + spaceFreed;
  if (base === null) return observed;
  const estimated = base + spaceFreed;
  if (observed >= estimated) {
    spaceBaseline = observed - spaceFreed;
    return observed;
  }
  return estimated;
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

// Windows 上删除后可用空间会滞后结算（文件处于 pending-delete），紧接着 statfs
// 读到的仍是清理前的旧值——本脚本早先就踩过「删了 1 GB、实测增加 0 B」。
// 这只影响「删除之后」的实测汇报（流程判定改用「读数 + 已删量」直接推算，不等结算），
// 所以这里只为报告服务：按已删字节数轮询，涨到位或读数连续稳定即返回观察到的最大值。
async function settledFreeAfter(target, baseline, expect) {
  let best = baseline;
  let quiet = 0;
  const deadline = Date.now() + 20000;
  while (Date.now() < deadline) {
    await sleep(1000);
    const now = freeSpace(target);
    if (now === null) return best;
    if (now > best) {
      best = now;
      quiet = 0;
    } else {
      quiet += 1;
    }
    if (best - baseline >= expect) break;
    if (quiet >= 4) break;
  }
  return best;
}

function measureTree(root, tracked) {
  const byPath = new Map();
  const inodes = new Map();
  const counted = new Set();
  let total = 0;
  let files = 0;
  const stack = [[root, null]];
  while (stack.length) {
    const [current, owner] = stack.pop();
    let stat;
    try {
      stat = fs.lstatSync(current, { bigint: true });
    } catch {
      continue;
    }
    const key = tracked.has(current) ? current : owner;
    if (stat.isDirectory()) {
      let entries;
      try {
        entries = fs.readdirSync(current);
      } catch {
        continue;
      }
      for (const entry of entries) {
        stack.push([path.join(current, entry), key]);
      }
      continue;
    }
    const size = Number(stat.size);
    files += 1;
    const identity =
      stat.nlink > 1n && stat.ino !== 0n ? `${stat.dev}:${stat.ino}` : null;
    if (identity) {
      const row = inodes.get(identity) ?? [];
      row.push(current);
      inodes.set(identity, row);
      if (!counted.has(identity)) {
        counted.add(identity);
        total += size;
      }
    } else {
      total += size;
    }
    if (key) {
      const row = byPath.get(key) ?? { bytes: 0, files: 0, newest: 0 };
      row.bytes += size;
      row.files += 1;
      row.newest = Math.max(row.newest, Number(stat.mtimeMs));
      byPath.set(key, row);
    }
  }
  return { total, files, byPath, inodes };
}

function isProfileRoot(candidate) {
  for (const name of ["build", "deps", "incremental"]) {
    if (fs.existsSync(path.join(candidate, name))) return true;
  }
  return fs.existsSync(path.join(candidate, ".cargo-lock"));
}

function findProfileRoots(root) {
  const found = [];
  const visit = (dir, depth) => {
    let entries;
    try {
      entries = fs.readdirSync(dir, { withFileTypes: true });
    } catch {
      return;
    }
    for (const entry of entries) {
      if (!entry.isDirectory() || DATA_DIRS.has(entry.name)) continue;
      const full = path.join(dir, entry.name);
      if (isProfileRoot(full)) found.push(full);
      else if (depth < 2) visit(full, depth + 1);
    }
  };
  visit(root, 0);
  return found;
}

// 按路径结构识别单元，不按 cargo 版本分支：
//   1.100 起：build/<pkg>/<hash>/（产物在 out/、指纹在 fingerprint/，均随单元目录删除）
//   1.100 之前：build/<pkg>-<hash>/ 单元 + profile 根 deps/*-<hash>.* 产物 + .fingerprint/
// 三种结构互不冲突，同一 target 里新旧残留混存也能一起识别；deps 分支在 1.100 起布局下空转。
function scanUnits(profileRoot) {
  const units = [];
  const depsFiles = [];
  const buildDir = path.join(profileRoot, "build");
  if (fs.existsSync(buildDir)) {
    for (const pkgEntry of fs.readdirSync(buildDir, { withFileTypes: true })) {
      if (!pkgEntry.isDirectory()) continue;
      const pkgPath = path.join(buildDir, pkgEntry.name);
      const subs = fs
        .readdirSync(pkgPath, { withFileTypes: true })
        .filter((entry) => entry.isDirectory());
      const hashSubs = subs.filter((entry) => HASH_NAME.test(entry.name));
      if (hashSubs.length) {
        for (const sub of hashSubs) {
          units.push({
            pkg: pkgEntry.name,
            hash: sub.name,
            path: path.join(pkgPath, sub.name),
          });
        }
        if (hashSubs.length === subs.length) continue;
      }
      const legacy = LEGACY_PKG_NAME.exec(pkgEntry.name);
      if (legacy) {
        units.push({ pkg: legacy[1], hash: legacy[2], path: pkgPath });
      }
    }
  }
  const depsDir = path.join(profileRoot, "deps");
  if (fs.existsSync(depsDir)) {
    for (const entry of fs.readdirSync(depsDir, { withFileTypes: true })) {
      if (!entry.isFile()) continue;
      const matched = DEPS_FILE_NAME.exec(entry.name);
      if (matched)
        depsFiles.push({
          hash: matched[1],
          path: path.join(depsDir, entry.name),
        });
    }
  }
  return { units, depsFiles };
}

// 同一包下的 build script、lib、bin 是不同单元，各占一个 hash 目录，互不竞争；
// 只有「同一目标换过 features / RUSTFLAGS / 工具链版本」才会出现多个 hash 目录。
// 目标标签取自 fingerprint/ 里的文件名（如 lib-assistant_vault、build-script-build）。
// 1.100 的目录里同时有 dep-lib-foo、lib-foo、lib-foo.json、output-lib-foo，
// 更新的版本又加了 lib-foo.timestamp，所以一律剥掉 dep-/output- 前缀与 .json/.timestamp 后缀，
// 只留裸标签；同一单元里的各种形态都归一成同一个标签，不依赖 readdir 顺序。
function unitTargetLabels(unitPath) {
  let entries;
  try {
    entries = fs.readdirSync(path.join(unitPath, "fingerprint"));
  } catch {
    return [];
  }
  const labels = new Set();
  for (const name of entries) {
    if (name === "invoked.timestamp" || name.startsWith("output-")) continue;
    const base = name.startsWith("dep-") ? name.slice(4) : name;
    const label = base.replace(/\.(json|timestamp)$/, "");
    if (label) labels.add(label);
  }
  return [...labels];
}

function unitTargetLabel(unitPath) {
  return unitTargetLabels(unitPath)[0] ?? "unknown";
}

// 时间戳的 mtime 只在单元真正编译时写入：fresh 命中会在 prepare_target 里直接返回
// Job::new_fresh()，不会刷新它。所以它表示「上次编译时间」，不是「上次使用时间」。
// 1.100 用整单元一个 invoked.timestamp；更新的版本改为按目标的 <label>.timestamp，两种都读。
function unitBuildStamp(unitPath) {
  const stampDir = path.join(unitPath, "fingerprint");
  let entries;
  try {
    entries = fs.readdirSync(stampDir);
  } catch {
    return 0;
  }
  let newest = 0;
  for (const name of entries) {
    if (name !== "invoked.timestamp" && !name.endsWith(".timestamp")) continue;
    try {
      newest = Math.max(newest, fs.statSync(path.join(stampDir, name)).mtimeMs);
    } catch {
      continue;
    }
  }
  return newest;
}

// 同一包同一目标的所有单元：应急档按时间保留、历史变体估算共用这一套分组口径，
// 避免两处各自拼 `${pkg}|${targetLabel}` 的键。
function groupUnitsByTarget(units) {
  const byTarget = new Map();
  for (const unit of units) {
    const key = `${unit.pkg}|${unitTargetLabel(unit.path)}`;
    const row = byTarget.get(key) ?? [];
    row.push(unit);
    byTarget.set(key, row);
  }
  return byTarget;
}

// 排序口径：优先指纹时间戳，缺失时退回目录内文件的最新 mtime；最新在前。
function newestUnitFirst(sizeOf) {
  return (a, b) =>
    (unitBuildStamp(b.path) || sizeOf(b.path).newest) -
    (unitBuildStamp(a.path) || sizeOf(a.path).newest);
}

// 保守档不跑 cargo，判定不了「当前配置用的是哪个变体」，但能给出冗余变体的下界估计：
// 同包同目标只留最近一个，其余即历史 features / RUSTFLAGS / 工具链留下的变体。
// 这只是估算（时间序不代表当前配置），用来告诉用户「精确档还能清多少」，不作为删除依据。
function redundancyEstimate(units, sizeOf) {
  let count = 0;
  let bytes = 0;
  for (const row of groupUnitsByTarget(units).values()) {
    const extra = row.sort(newestUnitFirst(sizeOf)).slice(1);
    for (const unit of extra) {
      count += 1;
      bytes += sizeOf(unit.path).bytes;
    }
  }
  return { count, bytes };
}

function scanRootArtifacts(profileRoot) {
  const artifacts = [];
  for (const entry of fs.readdirSync(profileRoot, { withFileTypes: true })) {
    if (entry.isDirectory() || ROOT_SKIP.has(entry.name)) continue;
    artifacts.push(path.join(profileRoot, entry.name));
  }
  return artifacts;
}

// 硬链接识别不依赖平台工具：Windows 的 ino 是 NTFS 文件索引号、Unix 的 ino 是 inode 号，
// stat 都能拿到。注意 Windows 的 ino 超过 2^53，必须用 bigint 读，否则不同文件会撞成同一个值。
function inodeKeyOf(file) {
  try {
    const stat = fs.lstatSync(file, { bigint: true });
    if (stat.ino === 0n) return null;
    return `${stat.dev}:${stat.ino}`;
  } catch {
    return null;
  }
}

function classifyArtifactPath(rawPath) {
  const normalized = String(rawPath).replace(/\\/g, "/");
  const hashUnit = BUILD_UNIT_PATH.exec(normalized);
  if (hashUnit) return { unit: `${hashUnit[1]}|${hashUnit[2]}` };
  const legacyUnit = LEGACY_UNIT_PATH.exec(normalized);
  if (legacyUnit) return { unit: `${legacyUnit[1]}|${legacyUnit[2]}` };
  const dep = DEP_ARTIFACT_PATH.exec(normalized);
  if (dep) return { hash: dep[1] };
  return null;
}

// compiler-artifact 的 filenames 只给 uplift 之后的根级路径（bin/example 会被拷到
// target/debug/ 下），拿不到 build/<pkg>/<hash>/out 的原始路径，精确档就漏判这些单元。
// 消息里还有 package_id、target{name,kind}，可以反推指纹标签再回查磁盘，补全活跃集。
// 只在路径反推不出单元时才启用：标签匹配分不清「同一目标的不同 hash 变体」，
// 对已有路径证据的目标启用会把历史变体一并保活，精确档就失去意义。
// kind 描述必须和 cargo 的 TargetKind::description() 对齐：proc-macro 也算 lib，
// 集成测试算 integration-test，build script 算 build-script。
const TARGET_KIND_DESC = {
  lib: "lib",
  rlib: "lib",
  dylib: "lib",
  cdylib: "lib",
  staticlib: "lib",
  "proc-macro": "lib",
  bin: "bin",
  example: "example",
  test: "integration-test",
  bench: "bench",
  "custom-build": "build-script",
};

// registry/git 包的 package_id 片段是 name@version，能直接取名字；path 包（含工作区成员）
// 片段只有版本号，只能退回清单文件所在目录名。目录名未必等于包名，所以回查时若该目录不存在
// 就退化为「全包按标签匹配」：宁可多留几个单元，也不能漏掉正在用的单元。
function artifactPackageKey(message) {
  const fragment =
    String(message.package_id ?? "")
      .split("#")
      .pop() ?? "";
  const at = fragment.lastIndexOf("@");
  if (at > 0) return fragment.slice(0, at);
  const manifest = message.manifest_path;
  return manifest ? path.basename(path.dirname(manifest)) : "";
}

// 指纹标签 = {flavor}{kind}-{目标名}，flavor 取自编译模式（test-/doc-/run-，普通编译为空）。
// artifact 消息不带编译模式，四种 flavor 全试一遍；同一目标的多个 hash 目录一并算活跃。
function labelMatchesTarget(label, kindDesc, targetName) {
  for (const flavor of ["", "test-", "doc-", "run-"]) {
    if (label === `${flavor}${kindDesc}-${targetName}`) return true;
  }
  return false;
}

// 一次扫完一个 profile 的 build/ 目录，建「标签 -> 单元」索引，避免逐目标重复读盘。
function unitLabelIndex(profileRoot) {
  const index = new Map();
  const pkgs = new Set();
  const buildDir = path.join(profileRoot, "build");
  if (!fs.existsSync(buildDir)) return { index, pkgs };
  for (const pkgEntry of fs.readdirSync(buildDir, { withFileTypes: true })) {
    if (!pkgEntry.isDirectory()) continue;
    const pkgPath = path.join(buildDir, pkgEntry.name);
    let subs;
    try {
      subs = fs.readdirSync(pkgPath, { withFileTypes: true });
    } catch {
      continue;
    }
    const hashSubs = subs.filter(
      (entry) => entry.isDirectory() && HASH_NAME.test(entry.name),
    );
    if (!hashSubs.length) continue;
    pkgs.add(pkgEntry.name);
    for (const sub of hashSubs) {
      for (const label of unitTargetLabels(path.join(pkgPath, sub.name))) {
        const row = index.get(label) ?? [];
        row.push({ pkg: pkgEntry.name, hash: sub.name });
        index.set(label, row);
      }
    }
  }
  return { index, pkgs };
}

function resolveArtifactUnits(live, roots) {
  if (!live.targets.size) return 0;
  let added = 0;
  for (const root of roots) {
    const { index, pkgs } = unitLabelIndex(root);
    for (const key of live.targets) {
      const [pkg, kindDesc, targetName] = key.split("\u0000");
      const scoped = pkg && pkgs.has(pkg) ? pkg : null;
      for (const [label, row] of index) {
        if (!labelMatchesTarget(label, kindDesc, targetName)) continue;
        for (const unit of row) {
          if (scoped && unit.pkg !== scoped) continue;
          const unitKey = `${unit.pkg}|${unit.hash}`;
          if (live.units.has(unitKey)) continue;
          live.units.add(unitKey);
          added += 1;
        }
      }
    }
  }
  return added;
}

function collectMessage(message, live) {
  const paths = [];
  if (message.reason === "compiler-artifact") {
    for (const file of message.filenames ?? []) paths.push(file);
    if (message.executable) {
      live.executables += 1;
      paths.push(message.executable);
    }
  } else if (message.reason === "build-script-executed" && message.out_dir) {
    paths.push(message.out_dir);
  }
  let unitHit = false;
  for (const item of paths) {
    const key = classifyArtifactPath(item);
    if (!key) continue;
    if (key.unit) {
      live.units.add(key.unit);
      unitHit = true;
    }
    if (key.hash) live.hashes.add(key.hash);
  }
  if (message.reason !== "compiler-artifact" || unitHit) return;
  const kindDesc = TARGET_KIND_DESC[(message.target?.kind ?? [])[0]];
  const targetName = message.target?.name;
  if (!kindDesc || !targetName) return;
  live.targets.add(
    `${artifactPackageKey(message)}\u0000${kindDesc}\u0000${targetName}`,
  );
}

function runMark(command, cwd) {
  if (/--message-format(=\S*|\s+\S+)?/.test(command)) {
    const explicit = /--message-format[= ](\S+)/.exec(command);
    if (explicit && explicit[1] !== "json") {
      return Promise.resolve({
        code: -1,
        live: {
          units: new Set(),
          hashes: new Set(),
          targets: new Set(),
          executables: 0,
        },
        parseErrors: 0,
        stderr: `标记命令自带 --message-format=${explicit[1]}，会读不到活跃集；请去掉该参数或改成 json`,
      });
    }
  }
  const full = command.includes("--message-format")
    ? command
    : `${command} --message-format=json`;
  return new Promise((resolve) => {
    const live = {
      units: new Set(),
      hashes: new Set(),
      targets: new Set(),
      executables: 0,
    };
    const child = spawn(full, { cwd, shell: true, windowsHide: true });
    const errors = [];
    let parseErrors = 0;
    let buffer = "";
    const consume = (raw) => {
      const line = raw.trim();
      if (!line.startsWith("{")) return;
      try {
        collectMessage(JSON.parse(line), live);
      } catch {
        parseErrors += 1;
        errors.push(`无法解析的 JSON 行：${line.slice(0, 200)}`);
      }
    };
    const drain = () => {
      let index = buffer.indexOf("\n");
      while (index >= 0) {
        consume(buffer.slice(0, index));
        buffer = buffer.slice(index + 1);
        index = buffer.indexOf("\n");
      }
    };
    child.stdout.setEncoding("utf8");
    child.stdout.on("data", (chunk) => {
      buffer += chunk;
      drain();
    });
    child.stderr.setEncoding("utf8");
    child.stderr.on("data", (chunk) => {
      errors.push(chunk);
      if (errors.length > 2000) errors.splice(0, 1000);
    });
    child.on("error", (error) => {
      resolve({ code: -1, live, parseErrors, stderr: error.message });
    });
    child.on("close", (code) => {
      if (buffer) {
        consume(buffer);
        buffer = "";
      }
      resolve({
        code,
        live,
        parseErrors,
        stderr: errors.join("").slice(-4000),
      });
    });
  });
}

// pwsh 优先，缺失时退 powershell.exe；两者都没有则返回 null，由调用方决定是否降级为告警
function runShell(script) {
  for (const exe of ["pwsh", "powershell.exe"]) {
    const result = spawnSync(
      exe,
      ["-NoProfile", "-NonInteractive", "-Command", script],
      { encoding: "utf8" },
    );
    if (!result.error) return result;
  }
  return null;
}

// rust-analyzer 会为每个工作区派生 rust-analyzer-proc-macro-srv，它把 build/<pkg>/<hash>/out/*.dll
// 加载进自己的进程里；这些句柄既让删除报 EPERM，也让重建链接报 LNK1104。它不属于 cargo 构建，
// 所以不能按「cargo 在跑」直接否决，但必须显式处置。
// 仅 Windows 需要：Unix 允许 unlink 已被 mmap 的文件，句柄不阻止删除，空间随后续关闭自动释放。
// 一次 shell 调用同时拿到 cargo/rustc 计数与 proc-macro-srv pid，省掉重复的进程启动开销。
function probeProcesses() {
  if (process.platform !== "win32") {
    for (const name of ["cargo", "rustc"]) {
      const result = spawnSync("pgrep", ["-x", name], { encoding: "utf8" });
      if (result.error)
        return { busy: false, macroPids: [], unavailable: true };
      if (result.status === 0)
        return { busy: true, macroPids: [], unavailable: false };
    }
    return { busy: false, macroPids: [], unavailable: false };
  }
  const result = runShell(
    "(Get-Process cargo,rustc -ErrorAction SilentlyContinue | Measure-Object).Count; " +
      "(Get-Process rust-analyzer-proc-macro-srv -ErrorAction SilentlyContinue | ForEach-Object { $_.Id }) -join ','",
  );
  if (!result || result.status !== 0) {
    return { busy: false, macroPids: [], unavailable: true };
  }
  const lines = result.stdout.trim().split(/\r?\n/);
  const busy = Number((lines[0] ?? "").trim()) > 0;
  const macroPids = (lines[1] ?? "")
    .split(",")
    .map((value) => Number(value.trim()))
    .filter((value) => Number.isInteger(value) && value > 0);
  return { busy, macroPids, unavailable: false };
}

function killProcMacroServers(pids) {
  if (!pids.length) return false;
  const result = runShell(
    `Stop-Process -Id ${pids.join(",")} -Force -ErrorAction SilentlyContinue`,
  );
  return Boolean(result) && result.status === 0;
}

// 构建锁只能靠「以 r+ 打开被独占的文件会失败」来探测，而这只在 Windows 的强制锁语义下成立；
// Unix 上 flock 是协作式的，打开照样成功，所以非 Windows 以进程检查为准。
function lockHeld(profileRoots) {
  for (const root of profileRoots) {
    for (const name of [
      ".cargo-lock",
      ".cargo-build-lock",
      ".cargo-artifact-lock",
    ]) {
      const file = path.join(root, name);
      if (!fs.existsSync(file)) continue;
      let handle = null;
      try {
        handle = fs.openSync(file, "r+");
      } catch {
        return file;
      } finally {
        if (handle !== null) fs.closeSync(handle);
      }
    }
  }
  return null;
}

function assertIdle(profileRoots, opts, phase) {
  if (opts.force) return;
  const probe = probeProcesses();
  if (probe.unavailable) {
    console.warn(
      `${phase}无法检查 cargo / rustc 进程（找不到 pwsh / powershell.exe），请自行确认没有构建在跑`,
    );
  }
  if (probe.busy) {
    fail(
      `${phase}检测到 cargo / rustc 进程正在运行，构建与回收会互相破坏；等它结束或加 --force`,
    );
  }
  const locked = lockHeld(profileRoots);
  if (locked) {
    fail(
      `${phase}构建锁被占用：${locked}（有构建正在写 target），等它结束或加 --force`,
    );
  }
  const macroPids = probe.macroPids;
  if (!macroPids.length) return;
  if (opts.killProcMacroSrv) {
    const killed = killProcMacroServers(macroPids);
    console.log(
      killed
        ? `${phase}已结束 ${macroPids.length} 个 rust-analyzer-proc-macro-srv（rust-analyzer 会按需重启）`
        : `${phase}结束 rust-analyzer-proc-macro-srv 失败，请手动在 IDE 里重启 rust-analyzer`,
    );
    return;
  }
  console.warn(
    `${phase}检测到 ${macroPids.length} 个 rust-analyzer-proc-macro-srv：它们持有 build/*/out/*.dll 句柄，` +
      "删除会报 EPERM、随后重建会报 LNK1104。加 --kill-proc-macro-srv 自动结束，或在 IDE 里重启 rust-analyzer",
  );
}

// 孤儿包判定只要包名集合，不需要依赖图：先 --offline（磁盘写满/断网时也不卡在索引更新），
// 失败再退 --no-deps（依赖图最省，仍能列出 workspace 成员）。
function workspacePackages(cwd) {
  const run = (args) =>
    spawnSync("cargo", args, {
      cwd,
      encoding: "utf8",
      maxBuffer: 64 * 1024 * 1024,
    });
  let result = run(["metadata", "--format-version", "1", "--offline"]);
  if (result.status !== 0) {
    result = run(["metadata", "--format-version", "1", "--no-deps"]);
  }
  if (result.status !== 0) return null;
  try {
    return new Set(
      JSON.parse(result.stdout).packages.map((entry) => entry.name),
    );
  } catch {
    return null;
  }
}

function profileLabel(targetRoot, root) {
  return path.relative(targetRoot, root).split(path.sep).join("/");
}

// 交叉目标 profile（target/<triple>/<profile>）：cargo 只有带 --target 才会写这个目录。
// 标记命令不带 --target 时它必然全部非活跃，那是「该目标本轮没构建」而不是「标记命令覆盖不足」，
// 不该撞 ≥90% 阈值报错；照常清理即可（等价 cargo clean --target <triple>）。
// 三元用 rustc --print target-list 判定，避免把 target/test 这类隔离根误认成三元；
// rustc 不可用时退回形状判断（三元至少 3 段、以 - 连接），test 这类单段名不会被误判。
let tripleListCache;
const TRIPLE_SHAPE = /^[a-z0-9_]+(-[a-z0-9_.]+){2,}$/;

function knownTriples() {
  if (tripleListCache !== undefined) return tripleListCache;
  const result = spawnSync("rustc", ["--print", "target-list"], {
    encoding: "utf8",
    windowsHide: true,
  });
  tripleListCache =
    result.error || result.status !== 0
      ? null
      : new Set(
          result.stdout
            .split(/\r?\n/)
            .map((line) => line.trim())
            .filter(Boolean),
        );
  return tripleListCache;
}

function profileTriple(label) {
  const segments = label.split("/");
  if (segments.length < 2) return null;
  const first = segments[0];
  const triples = knownTriples();
  if (triples) return triples.has(first) ? first : null;
  return TRIPLE_SHAPE.test(first) ? first : null;
}

function hostTriple() {
  const result = spawnSync("rustc", ["-vV"], {
    encoding: "utf8",
    windowsHide: true,
  });
  if (result.error || result.status !== 0) return null;
  const match = /^host:\s*(\S+)$/m.exec(result.stdout);
  return match ? match[1] : null;
}

// 标记命令里的 --target 决定本轮会写哪些三元目录（支持 --target=x / --target x，带引号也可）。
function markTargetTriples(marks) {
  const found = new Set();
  for (const command of marks) {
    const pattern = /--target(?:=|\s+)(?:"([^"]+)"|'([^']+)'|([^\s"']+))/g;
    for (const match of command.matchAll(pattern)) {
      found.add(match[1] ?? match[2] ?? match[3]);
    }
  }
  return found;
}

function selectProfiles(targetRoot, roots, wanted) {
  if (!wanted.length) return roots;
  const labels = roots.map((root) => profileLabel(targetRoot, root));
  const exact = roots.filter((root, index) => wanted.includes(labels[index]));
  if (exact.length) {
    const missing = wanted.filter((name) => !labels.includes(name));
    if (missing.length) {
      fail(
        `--profile 有未匹配的项：「${missing.join("、")}」，现有：${labels.join("、")}`,
      );
    }
    return exact;
  }
  const byName = roots.filter((root) => wanted.includes(path.basename(root)));
  if (byName.length === 1) return byName;
  const bySegment = roots.filter((root, index) =>
    wanted.some((name) => labels[index].split("/").includes(name)),
  );
  if (bySegment.length === 1) return bySegment;
  fail(
    `没有唯一匹配到 profile「${wanted.join("、")}」，现有：${labels.join("、")}（隔离根请写完整，如 test/debug）`,
  );
}

function insideRoot(root, candidate) {
  const rel = path.relative(root, candidate);
  return rel !== "" && !rel.startsWith("..") && !path.isAbsolute(rel);
}

// 「单元」口径的回收项：只有 unit / orphan 是可重建的编译单元，cache / data /
// deadlink 是附属项。比例告警、按包汇总、单元计数共用这一个口径。
function sweptCandidates(plan) {
  return plan.candidates.filter(
    (entry) => entry.kind === "unit" || entry.kind === "orphan",
  );
}

// 汇总工具：原来 main 里对 plans / candidates 反复手写 reduce（总字节、增量字节、
// 历史变体字节与个数、单元数…），口径一改要同步改七八处，现在只留一个入口。
function sumBy(items, pick) {
  return items.reduce((sum, item) => sum + (pick(item) ?? 0), 0);
}

function mergeSets(base, extra) {
  return new Set([...base, ...extra]);
}

// 累积一次标记命令的活跃集：四个字段一起并，避免调用方逐字段抄一遍。
function mergeLive(live, delta) {
  live.units = mergeSets(live.units, delta.units);
  live.hashes = mergeSets(live.hashes, delta.hashes);
  live.targets = mergeSets(live.targets, delta.targets);
  live.executables += delta.executables;
}

function planProfile(context, profileRoot) {
  const { units, depsFiles } = scanUnits(profileRoot);
  const rootArtifacts = scanRootArtifacts(profileRoot);
  const tracked = new Set(units.map((unit) => unit.path));
  tracked.add(path.join(profileRoot, "incremental"));
  for (const name of DATA_DIRS) tracked.add(path.join(profileRoot, name));
  for (const dep of depsFiles) tracked.add(dep.path);
  const tree = measureTree(profileRoot, tracked);
  const sizeOf = (target) =>
    tree.byPath.get(target) ?? { bytes: 0, files: 0, newest: 0 };
  const isLiveUnit = (unit) =>
    context.live.units.has(`${unit.pkg}|${unit.hash}`) ||
    context.live.hashes.has(unit.hash);
  const isOrphanPkg = (pkg) =>
    Boolean(context.packages) && !context.packages.has(pkg);
  let emergencyKeep = null;
  if (context.emergency) {
    emergencyKeep = new Set();
    for (const row of groupUnitsByTarget(units).values()) {
      row
        .sort(newestUnitFirst(sizeOf))
        .slice(0, context.opts.keep)
        .forEach((unit) => emergencyKeep.add(unit.path));
    }
  }
  const plan = {
    root: profileRoot,
    label: profileLabel(context.targetRoot, profileRoot) || ".",
    total: tree.total,
    unitCount: units.length,
    liveCount: 0,
    candidates: [],
    incremental: null,
    redundancy: null,
    data: [],
  };

  if (context.opts.wipe) {
    plan.candidates.push({
      kind: "wipe",
      path: profileRoot,
      bytes: plan.total,
      label: `${plan.label}（整根）`,
      cost: COST_RANK.wipe,
    });
    return plan;
  }

  const incrementalDir = path.join(profileRoot, "incremental");
  if (fs.existsSync(incrementalDir)) {
    const size = sizeOf(incrementalDir);
    plan.incremental = size.bytes;
    plan.candidates.push({
      kind: "cache",
      path: incrementalDir,
      bytes: size.bytes,
      label: `${plan.label}/incremental（${size.files} 个文件）`,
      cost: COST_RANK.cache,
    });
  }

  for (const unit of units) {
    const live = isLiveUnit(unit);
    if (live) plan.liveCount += 1;
    let reason = null;
    if (context.emergency) {
      if (!emergencyKeep.has(unit.path)) reason = "旧单元（应急档按时间保留）";
    } else if (context.precise) {
      if (!live) reason = "非活跃单元";
    } else if (isOrphanPkg(unit.pkg)) {
      reason = "包已不在工作区";
    }
    if (!reason) continue;
    const orphan = reason === "包已不在工作区";
    const size = sizeOf(unit.path);
    plan.candidates.push({
      kind: orphan ? "orphan" : "unit",
      path: unit.path,
      bytes: size.bytes,
      pkg: unit.pkg,
      label: `${plan.label}/build/${unit.pkg}/${unit.hash}`,
      cost: orphan ? COST_RANK.orphan : COST_RANK.buildUnit,
      reason,
    });
  }

  const sweptUnits = new Set(sweptCandidates(plan).map((entry) => entry.path));
  if (!context.precise && !context.emergency) {
    plan.redundancy = redundancyEstimate(
      units.filter((unit) => !isOrphanPkg(unit.pkg)),
      sizeOf,
    );
  }
  for (const artifact of rootArtifacts) {
    const identity = inodeKeyOf(artifact);
    if (!identity) continue;
    const targets = (tree.inodes.get(identity) ?? [])
      .filter((peer) => path.resolve(peer) !== path.resolve(artifact))
      .map((peer) => classifyArtifactPath(peer))
      .filter(Boolean);
    if (!targets.length) continue;
    const linkedLive = targets.some((target) => {
      if (target.unit) {
        const [, hash] = target.unit.split("|");
        return (
          context.live.units.has(target.unit) ||
          context.live.hashes.has(hash) ||
          !context.precise
        );
      }
      return context.live.hashes.has(target.hash);
    });
    const linkedOrphan = targets.some(
      (target) => target.unit && isOrphanPkg(target.unit.split("|")[0]),
    );
    const unitAlsoSwept = targets.some((target) => {
      if (!target.unit) return false;
      const [pkg, hash] = target.unit.split("|");
      return sweptUnits.has(path.join(profileRoot, "build", pkg, hash));
    });
    const dead = context.emergency
      ? unitAlsoSwept
      : context.precise
        ? !linkedLive
        : linkedOrphan;
    if (!dead) continue;
    const size = fs.lstatSync(artifact).size;
    plan.candidates.push({
      kind: "deadlink",
      path: artifact,
      bytes: unitAlsoSwept ? 0 : size,
      label: `${plan.label}/${path.basename(artifact)}（硬链接）`,
      cost: COST_RANK.deadlink,
      reason: unitAlsoSwept ? "随单元目录一并释放" : "指向已删除单元",
    });
  }

  for (const dep of depsFiles) {
    if (!context.precise) continue;
    if (context.live.hashes.has(dep.hash)) continue;
    if (!context.live.hashes.size) {
      context.depsSkipped = (context.depsSkipped ?? 0) + 1;
      continue;
    }
    plan.candidates.push({
      kind: "unit",
      path: dep.path,
      bytes: sizeOf(dep.path).bytes,
      label: `${plan.label}/deps/${path.basename(dep.path)}`,
      cost: COST_RANK.unit,
      reason: "非活跃依赖产物",
    });
  }

  if (context.opts.includeData) {
    for (const name of DATA_DIRS) {
      const dataDir = path.join(profileRoot, name);
      if (!fs.existsSync(dataDir)) continue;
      plan.candidates.push({
        kind: "data",
        path: dataDir,
        bytes: sizeOf(dataDir).bytes,
        label: `${plan.label}/${name}`,
        cost: COST_RANK.data,
        reason: "构建附属数据",
      });
    }
  }

  return plan;
}

function trimToBudget(plans, budget) {
  if (!budget) return plans;
  const ordered = plans
    .flatMap((plan) => plan.candidates.map((entry) => ({ plan, entry })))
    .sort(
      (a, b) => a.entry.cost - b.entry.cost || b.entry.bytes - a.entry.bytes,
    );
  const chosen = new Set();
  let total = 0;
  for (const item of ordered) {
    if (total >= budget) break;
    // 单项超过剩余额度就跳过，而不是硬塞进来把总量顶超预算
    if (total + item.entry.bytes > budget) continue;
    chosen.add(item.entry);
    total += item.entry.bytes;
  }
  for (const plan of plans) {
    plan.candidates = plan.candidates.filter((entry) => chosen.has(entry));
  }
  if (!chosen.size && ordered.length) {
    const smallest = ordered.reduce(
      (min, item) => Math.min(min, item.entry.bytes),
      Infinity,
    );
    console.warn(
      `提示：--budget ${fmtBytes(budget)} 小于所有可回收项（最小一项 ${fmtBytes(smallest)}），未选中任何项`,
    );
  }
  return plans;
}

const RM_OPTIONS = {
  recursive: true,
  force: true,
  maxRetries: 3,
  retryDelay: 200,
};

function removePath(target, dest) {
  let link = false;
  try {
    link = fs.lstatSync(target).isSymbolicLink();
  } catch {
    link = false;
  }
  if (link) {
    if (dest) {
      let finalDest = dest;
      if (fs.existsSync(finalDest)) finalDest = `${dest}.dup-${Date.now()}`;
      fs.mkdirSync(path.dirname(finalDest), { recursive: true });
      fs.renameSync(target, finalDest);
      return;
    }
    fs.unlinkSync(target);
    return;
  }
  if (dest) {
    let finalDest = dest;
    if (fs.existsSync(finalDest)) finalDest = `${dest}.dup-${Date.now()}`;
    fs.mkdirSync(path.dirname(finalDest), { recursive: true });
    try {
      fs.renameSync(target, finalDest);
    } catch {
      fs.cpSync(target, finalDest, {
        recursive: true,
        preserveTimestamps: true,
      });
      fs.rmSync(target, RM_OPTIONS);
    }
    return;
  }
  fs.rmSync(target, RM_OPTIONS);
}

// 精确档的活跃集只能靠跑一遍 cargo 拿到，磁盘写满时这一步会直接失败，等于白跑一次。
// 所以跑标记命令前先看余量：低于 minFree 就先清 incremental（零风险：指纹记的是
// -C incremental=<path> 标志而非目录内容，删掉不影响 fresh 判定）。
// 判定一律走 trustedFree（「基准读数 + 已删字节数」推算，不等结算）：Windows 的删除
// 是异步释放的，裸读数会滞后，用它判定会把刚腾出来的空间当成没有。
// 预演模式也照做：拿不到活跃集就没有报告，腾空间必须真删（预演只承诺不删「回收项」）。
// 余量低于硬底线时不再早退：标记命令失败后由调用方自动改跑保守档腾空间再重试一次。
// 返回推算出的余量；minFree 关闭或读不到时返回 null（调用方沿用原值）。
function makeRoomForMark(roots, targetRoot, opts) {
  if (!opts.minFree) return null;
  const free = trustedFree(targetRoot);
  if (free === null || free >= opts.minFree) return null;
  const dirs = roots
    .map((root) => path.join(root, "incremental"))
    .filter((dir) => fs.existsSync(dir));
  const lowNote =
    free < MIN_FREE_HARD_FLOOR
      ? `磁盘余量仅 ${fmtBytes(free)}，低于硬底线 ${fmtBytes(MIN_FREE_HARD_FLOOR)}，标记命令很可能写不进去`
      : `磁盘余量 ${fmtBytes(free)} 低于 ${fmtBytes(opts.minFree)}，标记命令可能因空间不足失败`;
  const retryNote =
    "失败后自动跑保守档腾空间再重试一次（保守档也腾不出空间时改用 --emergency）";
  if (!dirs.length) {
    console.warn(
      `警告：${lowNote}；所选 profile 又没有 incremental 可清，仍直接尝试标记命令，\n` +
        `      ${retryNote}`,
    );
    return null;
  }
  console.log(
    `磁盘余量 ${fmtBytes(free)} 低于 ${fmtBytes(opts.minFree)}，先清 incremental 腾空间` +
      "（否则标记命令写不进去、白跑一次）",
  );
  console.log(
    "  预清理一律真删，不受 --quarantine 与预演影响：移动或保留都不释放空间，等于没腾",
  );
  assertIdle(roots, opts, "预清理前");
  let freed = 0;
  for (const dir of dirs) {
    const bytes = measureTree(dir, new Set()).total;
    try {
      removePath(dir, null);
      freed += bytes;
      noteFreedBytes(bytes);
      console.log(
        `  已清 ${path.relative(targetRoot, dir)}（${fmtBytes(bytes)}）`,
      );
    } catch (error) {
      console.warn(`  清理失败：${dir} → ${error.message}`);
    }
  }
  // 不轮询等结算：可用空间只会滞后于真实值，而刚删掉的字节数是确定的，
  // 用 trustedFree（基准读数 + 已删量）推算，算完就往下跑，省掉十几秒等待。
  const trusted = trustedFree(targetRoot) ?? free + freed;
  console.log(
    `  预计余量 ${fmtBytes(trusted)}（基准读数 ${fmtBytes(free)} + 已清 ${fmtBytes(freed)}，未等结算）`,
  );
  if (trusted < opts.minFree) {
    console.warn(
      `警告：预计余量 ${fmtBytes(trusted)} 仍低于 ${fmtBytes(opts.minFree)}，仍直接尝试标记命令；\n` +
        `      ${retryNote}`,
    );
  }
  return trusted;
}

// 标记命令失败时判断是否为空间不足：cargo/rustc 的 ENOSPC 文案，或推算余量仍低于硬底线。
// 余量必须用 trustedFree：刚清过 incremental 时裸读数还没结算，用它判定会把已经腾出来的
// 空间当成没有，于是重复跑保守档、把增量缓存越清越干净（净回收却接近 0）。
const DISK_FULL_PATTERN =
  /no space left on device|not enough space|not enough disk space|ENOSPC|os error 28|空间不足|磁盘已满|磁盘空间不足/i;

function looksDiskFull(stderr, targetRoot) {
  if (DISK_FULL_PATTERN.test(stderr ?? "")) return true;
  const free = trustedFree(targetRoot);
  return free !== null && free < MIN_FREE_HARD_FLOOR;
}

function snapshotLive(live) {
  return {
    units: new Set(live.units),
    hashes: new Set(live.hashes),
    targets: new Set(live.targets),
    executables: live.executables,
  };
}

function restoreLive(live, snapshot) {
  live.units = new Set(snapshot.units);
  live.hashes = new Set(snapshot.hashes);
  live.targets = new Set(snapshot.targets);
  live.executables = snapshot.executables;
}

// 逐条跑标记命令：统一「打标题 → 跑命令 → 记耗时 → 判定失败即停」的循环。
// 精确档用它累积活跃集，收尾复验用它做纯校验，两边不再各写一遍循环。
async function runMarkBatch(commands, workDir, title, isFailure) {
  const steps = [];
  for (const command of commands) {
    console.log(`\n${title}：${command}`);
    const started = Date.now();
    const result = await runMark(command, workDir);
    steps.push({ command, result, seconds: (Date.now() - started) / 1000 });
    if (isFailure(result)) break;
  }
  return steps;
}

// 跑一组标记命令并累积活跃集；任一条失败即回滚到进入前的活跃集并返回失败信息，
// 由调用方决定重试还是中止。磁盘写满时原样重跑没有意义，必须先腾空间。
async function runMarkSet(context, workDir, opts) {
  const snapshot = snapshotLive(context.live);
  const steps = await runMarkBatch(
    opts.marks,
    workDir,
    "标记",
    (result) => result.code !== 0 || result.parseErrors > 20,
  );
  for (const { command, result, seconds } of steps) {
    if (result.code !== 0) {
      restoreLive(context.live, snapshot);
      console.error(result.stderr);
      return {
        ok: false,
        kind: "command",
        command,
        code: result.code,
        stderr: result.stderr,
      };
    }
    if (result.parseErrors > 20) {
      restoreLive(context.live, snapshot);
      console.error(result.stderr);
      return {
        ok: false,
        kind: "parse",
        command,
        parseErrors: result.parseErrors,
        stderr: result.stderr,
      };
    }
    mergeLive(context.live, result.live);
    console.log(
      `活跃单元 ${result.live.units.size} 个 · 活跃依赖产物 ${result.live.hashes.size} 个 · 耗时 ${seconds.toFixed(1)}s`,
    );
  }
  return { ok: true };
}

// 标记命令因空间不足失败时，用同一批 --dir/--target-dir/--profile 参数起一个保守档子进程。
// 保守档不调 cargo，只清 incremental 与孤儿包单元，是唯一「自己就能腾出空间」的档位；
// 复用子进程而不是在进程内重跑，是为了不把保守档的判定与汇报逻辑在精确档里复制一份。
function runConservativeFallback(workDir, targetRoot, opts) {
  const args = [
    fileURLToPath(import.meta.url),
    "--conservative",
    "--apply",
    "--yes",
    "--dir",
    workDir,
    "--target-dir",
    targetRoot,
  ];
  for (const profile of opts.profiles) args.push("--profile", profile);
  if (opts.includeData) args.push("--include-data");
  if (opts.force) args.push("--force");
  if (opts.killProcMacroSrv) args.push("--kill-proc-macro-srv");
  if (opts.top !== 12) args.push("--top", String(opts.top));
  console.log(
    "\n标记命令判定为空间不足，自动改跑保守档腾空间（清 incremental + 孤儿包单元，不调 cargo）",
  );
  const result = spawnSync(process.execPath, args, {
    cwd: REPO_ROOT,
    stdio: "inherit",
  });
  if (result.error) return { ok: false, reason: result.error.message };
  if (result.status !== 0) {
    return { ok: false, reason: `保守档退出码 ${result.status}` };
  }
  return { ok: true };
}

// 精确档的活跃集：预清理腾空间 → 跑标记命令 → 空间不足时自动跑保守档并重试一次
// → 反查补全活跃单元 → 空活跃集兜底。返回最后一次可信的磁盘余量（拿不到则 null），
// main 因此不必关心「重试了几次、余量从哪来」。
async function prepareLiveSet(context, roots, workDir, opts) {
  const { targetRoot } = context;
  // 保守档 / 应急档 / 整根档不调 cargo，没有活跃集，直接返回（main 因此可以无条件调用）
  if (!context.precise) return null;
  let free = makeRoomForMark(roots, targetRoot, opts);
  let marks = await runMarkSet(context, workDir, opts);
  if (!marks.ok) {
    if (marks.kind === "parse") {
      fail(
        `标记命令有 ${marks.parseErrors} 行 JSON 无法解析，活跃集不可信，未进入删除阶段`,
      );
    }
    if (!looksDiskFull(marks.stderr, targetRoot)) {
      fail(
        `标记命令失败（退出码 ${marks.code}），未进入删除阶段：${marks.command}\n` +
          "（不是空间不足，按上面的 cargo 输出修复后重跑）",
      );
    }
    const cleaned = runConservativeFallback(workDir, targetRoot, opts);
    if (!cleaned.ok) {
      fail(
        `标记命令因空间不足失败（退出码 ${marks.code}），自动跑保守档也没腾出空间（${cleaned.reason}）：${marks.command}\n` +
          "改用应急档：node scripts/target-gc.mjs --emergency --apply --yes\n" +
          "（若刚跑过回收、读数尚未结算，确认实际有余量后可加 --min-free 0 跳过预清理）",
      );
    }
    // 保守档是子进程，它自己删了多少本进程不知道，账本会漏记；
    // 子进程收尾已按实测等过结算（settledFreeAfter），所以这里重新取基准即可。
    resetSpaceLedger();
    noteSpaceBaseline(targetRoot);
    const refree = trustedFree(targetRoot);
    if (refree !== null) {
      console.log(`\n保守档完成后磁盘余量 ${fmtBytes(refree)}`);
      free = refree;
    }
    marks = await runMarkSet(context, workDir, opts);
    if (!marks.ok) {
      fail(
        `保守档腾空间后标记命令仍失败（退出码 ${marks.code}），未进入删除阶段：${marks.command}\n` +
          "改用应急档：node scripts/target-gc.mjs --emergency --apply --yes",
      );
    }
  }
  const recovered = resolveArtifactUnits(context.live, roots);
  if (recovered) {
    console.log(
      `按包名+目标标签反查补全活跃单元 ${recovered} 个（uplift 后只剩根级路径的目标靠这条兜底）`,
    );
  }
  if (!context.live.units.size && !context.live.hashes.size) {
    fail(
      "标记命令没有产出任何活跃单元，拒绝继续（避免把整个 target 判成垃圾）",
    );
  }
  return free;
}

function packageSummary(plans, top) {
  const rows = new Map();
  for (const plan of plans) {
    for (const entry of plan.candidates) {
      if (entry.kind !== "unit" && entry.kind !== "orphan") continue;
      const key = entry.pkg;
      const row = rows.get(key) ?? { pkg: key, count: 0, bytes: 0 };
      row.count += 1;
      row.bytes += entry.bytes;
      rows.set(key, row);
    }
  }
  return [...rows.values()].sort((a, b) => b.bytes - a.bytes).slice(0, top);
}

// 扫描 + 预算裁剪，并汇报扫描阶段丢掉的口径（未识别到活跃依赖产物时跳过 deps/）。
function buildPlans(context, roots, opts) {
  const plans = trimToBudget(
    roots.map((root) => planProfile(context, root)),
    opts.budget,
  );
  if (context.depsSkipped) {
    console.warn(
      `提示：未识别到任何活跃依赖产物，跳过 deps/ 下 ${context.depsSkipped} 个文件的清理（避免误删）`,
    );
  }
  return plans;
}

// 规划结果的风险告警：交叉目标 profile、应急档启发式、精确档 ≥90% 单元删除、
// 没跑到链接阶段。原来这些判断连同临时数组摊在 main 里，把「规划 → 报告」夹成好几段。
function warnPlanRisks(context, plans, opts) {
  const massProfiles = [];
  const crossTargetProfiles = [];
  if (opts.precise) {
    const markTargets = markTargetTriples(opts.marks);
    for (const plan of plans) {
      if (plan.unitCount < 20) continue;
      const swept = sweptCandidates(plan).length;
      if (swept / plan.unitCount < 0.9) continue;
      const triple = profileTriple(plan.label);
      if (triple && !markTargets.has(triple)) {
        crossTargetProfiles.push({
          label: plan.label,
          triple,
          swept,
          total: plan.unitCount,
        });
        continue;
      }
      massProfiles.push(`${plan.label}（${swept}/${plan.unitCount}）`);
    }
  }
  if (crossTargetProfiles.length) {
    const host = hostTriple();
    const detail = crossTargetProfiles
      .map(
        (item) =>
          `${item.label}（${item.swept}/${item.total}${item.triple === host ? "，host 三元" : ""}）`,
      )
      .join("、");
    console.log(
      `交叉目标 profile ${detail}：标记命令没有 --target 该三元，cargo 本轮只写` +
        `${host ? ` host（${host}）` : " host"}/<profile>，这些目录自然全部非活跃。` +
        "按「该目标本轮未构建」清理（等价 cargo clean --target <triple>），不算覆盖不足",
    );
  }
  if (opts.emergency) {
    const totalUnits = sumBy(plans, (plan) => plan.unitCount);
    const sweptUnits = sumBy(plans, (plan) => sweptCandidates(plan).length);
    console.warn(
      `应急档按时间启发式判定（每包每目标保留最近 ${opts.keep} 个单元），将回收 ${sweptUnits} / ${totalUnits} 个单元，` +
        "被回收的单元需要重建；1.100 之前布局不动 profile 根的 deps/ 与 .fingerprint/，" +
        "1.100 起布局的指纹在单元目录内、随单元一并回收",
    );
  }
  if (massProfiles.length) {
    const message = `精确档判定删除 ${massProfiles.join("、")} 的 ≥90% 单元，通常是标记命令覆盖不足（如漏了 --all-targets / --features）`;
    if (opts.apply && !opts.allowMass) {
      fail(`${message}；确认要整清请改用 --wipe，或加 --allow-mass`);
    }
    console.warn(`警告：${message}`);
  }
  if (opts.precise && !context.live.executables) {
    console.warn(
      "提示：标记命令没有产出任何可执行文件，说明没跑到链接阶段（如只有 cargo check）。" +
        "若你日常会 cargo build，请把 build 命令也加进 --mark，否则 build/ 下的链接产物会被清掉",
    );
  }
}

// 回收计划报告：profile 明细 → 按包统计 → 最大的回收项 → 合计与预计余量 →
// （保守档）下一步建议。返回合计字节与项数，供 --json 报告与删除阶段复用。
function printPlans(plans, opts, freeBefore) {
  let reclaim = 0;
  let count = 0;
  for (const plan of plans) {
    const planReclaim = sumBy(plan.candidates, (entry) => entry.bytes);
    reclaim += planReclaim;
    count += plan.candidates.length;
    console.log(`\nprofile ${plan.label}`);
    console.log(`  合计        ${padStart(fmtBytes(plan.total), 10)}`);
    if (!opts.wipe) {
      const sweptUnits = sweptCandidates(plan).length;
      const liveNote = opts.precise
        ? `活跃 ${plan.liveCount} · `
        : opts.emergency
          ? `保留 ${plan.unitCount - sweptUnits} · `
          : "";
      console.log(
        `  单元        ${padStart(String(plan.unitCount), 10)} 个（${liveNote}可回收 ${sweptUnits}）`,
      );
      if (plan.incremental !== null) {
        console.log(
          `  incremental ${padStart(fmtBytes(plan.incremental), 10)}`,
        );
      }
    }
    console.log(
      `  可回收      ${padStart(fmtBytes(planReclaim), 10)}（${plan.candidates.length} 项）`,
    );
  }

  const summary = packageSummary(plans, opts.top);
  if (summary.length) {
    console.log("\n按包统计（可回收）");
    console.log(
      `${padEnd("包名", 34)}${padStart("单元", 6)}${padStart("可回收", 12)}`,
    );
    for (const row of summary) {
      console.log(
        `${padEnd(row.pkg, 34)}${padStart(String(row.count), 6)}${padStart(fmtBytes(row.bytes), 12)}`,
      );
    }
  }

  const largest = plans
    .flatMap((plan) => plan.candidates)
    .sort((a, b) => b.bytes - a.bytes)
    .slice(0, opts.top);
  if (largest.length) {
    console.log("\n最大的回收项");
    for (const entry of largest) {
      console.log(
        `${padStart(fmtBytes(entry.bytes), 10)}  ${entry.reason ?? entry.kind}  ${entry.label}`,
      );
    }
  }

  console.log(`\n可回收合计 ${fmtBytes(reclaim)}（${count} 项）`);
  if (freeBefore !== null) {
    console.log(`清理后预计余量 ${fmtBytes(freeBefore + reclaim)}`);
  }

  if (!opts.precise && !opts.emergency && !opts.wipe) {
    printConservativeNextSteps(plans, opts, reclaim, freeBefore);
  }
  return { reclaim, count };
}

// 保守档的「下一步」：把可回收拆成增量缓存 / 历史变体两部分，说明单跑保守档
// 为什么净回收接近 0，并给出精确档或分步执行的建议。
function printConservativeNextSteps(plans, opts, reclaim, freeBefore) {
  const totalBytes = sumBy(plans, (plan) => plan.total);
  const incrementalBytes = sumBy(plans, (plan) => plan.incremental);
  const redundantBytes = sumBy(plans, (plan) => plan.redundancy?.bytes);
  const redundantCount = sumBy(plans, (plan) => plan.redundancy?.count);
  console.log("\n下一步（保守档只做振荡回收，单跑会清完又长回来）");
  const share = totalBytes ? ((reclaim / totalBytes) * 100).toFixed(1) : "0.0";
  console.log(
    `  本次可回收   ${padStart(fmtBytes(reclaim), 10)}（占所选 profile 的 ${share}%）`,
  );
  if (incrementalBytes) {
    console.log(
      `  其中增量缓存 ${padStart(fmtBytes(incrementalBytes), 10)}：下次重编该 crate 会重新写回，净回收接近 0`,
    );
  }
  if (redundantBytes) {
    console.log(
      `  历史变体     ${padStart(fmtBytes(redundantBytes), 10)}（${redundantCount} 个单元，同包同目标只留最近一个的估算下界）`,
    );
    console.log(
      "              这些是换过 features / RUSTFLAGS / 工具链留下的副本，属单调垃圾，保守档清不掉",
    );
  } else {
    console.log("  历史变体     未发现同包同目标的多余变体，保守档已够用");
  }
  console.log("  建议         node scripts/target-gc.mjs --apply --yes");
  console.log(
    "               精确档（默认档）同时清增量与历史变体，删掉的不会在下次构建后长回来",
  );
  if (freeBefore !== null && redundantBytes > reclaim + incrementalBytes) {
    console.log(
      "               若精确档的标记命令因磁盘写满跑不起来：先跑本档腾空间，再重跑精确档",
    );
  }
}

// 参数 → 目录的解析与校验集中在这里：main 只拿结果，不再把七条 fail 校验
// 夹在流程中间，读代码时能一眼看到「解析 → 探测 → 标记 → 规划 → 报告 → 删除 → 复验」。
function resolveLayout(opts) {
  const workDir = path.resolve(REPO_ROOT, opts.dir);
  let targetRoot;
  if (opts.targetDir) {
    if (path.isAbsolute(opts.targetDir)) {
      targetRoot = path.resolve(opts.targetDir);
    } else {
      const byWorkDir = path.resolve(workDir, opts.targetDir);
      const byRepo = path.resolve(REPO_ROOT, opts.targetDir);
      targetRoot = fs.existsSync(byWorkDir)
        ? byWorkDir
        : fs.existsSync(byRepo)
          ? byRepo
          : byWorkDir;
    }
  } else {
    targetRoot = path.resolve(workDir, "target");
  }
  if (workDir !== REPO_ROOT && !insideRoot(REPO_ROOT, workDir)) {
    fail(`--dir 必须在仓库内（${REPO_ROOT}），收到：${workDir}`);
  }
  if (!fs.existsSync(targetRoot) || !fs.statSync(targetRoot).isDirectory()) {
    fail(`target 目录不存在：${targetRoot}`);
  }
  if (!insideRoot(workDir, targetRoot)) {
    fail(`target 目录必须位于 --dir 之内：${targetRoot}`);
  }
  if (targetRoot === workDir || targetRoot === REPO_ROOT) {
    fail(`target 目录不能是工作目录或仓库根本身：${targetRoot}`);
  }
  if (opts.json && path.extname(opts.json).toLowerCase() !== ".json") {
    fail("--json 只接受 .json 后缀，避免覆盖其它文件");
  }
  let quarantineRoot = null;
  if (opts.quarantine) {
    quarantineRoot = path.resolve(opts.quarantine);
    if (
      quarantineRoot === targetRoot ||
      insideRoot(targetRoot, quarantineRoot)
    ) {
      fail("--quarantine 目录不能位于 target 目录内（移动后不会释放空间）");
    }
    if (path.parse(quarantineRoot).root !== path.parse(targetRoot).root) {
      console.warn(
        "提示：--quarantine 与 target 不在同一磁盘，将退化为复制（需双倍空间）",
      );
    }
  }
  return { workDir, targetRoot, quarantineRoot };
}

// 删除 / 隔离阶段：逐项校验路径落在 profile 与 target 之内，按 --quarantine 决定移动还是删除，
// 最后一次性汇报「删了多少、失败多少、EPERM/EBUSY 多少、结算后的余量」。
async function applyPlans(
  plans,
  opts,
  { targetRoot, quarantineRoot, freeBefore },
) {
  const count = sumBy(plans, (plan) => plan.candidates.length);
  console.log(`\n${opts.quarantine ? "移动到隔离目录" : "删除"} ${count} 项…`);
  let freed = 0;
  let failed = 0;
  let locked = 0;
  for (const plan of plans) {
    const scope = plan.root;
    const destDir = quarantineRoot
      ? path.join(quarantineRoot, plan.label.replace(/[\\/]/g, "_"))
      : null;
    for (const entry of plan.candidates) {
      const resolved = path.resolve(entry.path);
      const inScope = opts.wipe
        ? resolved === scope
        : insideRoot(scope, resolved);
      const inTarget = insideRoot(targetRoot, resolved);
      if (!inScope || !inTarget) {
        console.warn(`跳过越界路径：${resolved}`);
        failed += 1;
        continue;
      }
      try {
        removePath(
          resolved,
          destDir ? path.join(destDir, path.basename(resolved)) : null,
        );
        freed += entry.bytes;
        // 隔离模式不释放空间（只是移动），只有真删才记账
        if (!destDir) noteFreedBytes(entry.bytes);
      } catch (error) {
        console.warn(`失败：${resolved} → ${error.message}`);
        failed += 1;
        if (error.code === "EPERM" || error.code === "EBUSY") locked += 1;
      }
    }
  }
  // 删除在 Windows 上是异步释放的，立即 statfs 会得到 0 增量甚至旧值；
  // 按已删字节数等结算再汇报，避免出现「删了 1 GB、实测增加 0 B」这种自相矛盾的输出。
  const freeAfter =
    freed > 0 && freeBefore !== null
      ? await settledFreeAfter(targetRoot, freeBefore, freed)
      : freeSpace(targetRoot);
  console.log(`\n完成：${fmtBytes(freed)} · 失败 ${failed} 项`);
  if (locked) {
    console.warn(
      `其中 ${locked} 项是 EPERM / EBUSY（文件被进程占用），通常是 rust-analyzer-proc-macro-srv 持有过程宏 dll。` +
        "重跑时加 --kill-proc-macro-srv，否则这些目录会一直残留并让后续构建报 LNK1104",
    );
  }
  if (freeAfter !== null) {
    const delta = freeBefore === null ? null : freeAfter - freeBefore;
    const note =
      delta !== null && delta <= 0 && freed > 0
        ? "（磁盘有其它写入或删除尚未结算，稍后复查）"
        : delta === null
          ? ""
          : `（实测增加 ${fmtBytes(Math.max(0, delta))}）`;
    console.log(`磁盘余量 ${fmtBytes(freeAfter)}${note}`);
  }
  return { freed, failed, locked, freeAfter };
}

// 收尾复验：删完再跑一遍标记命令，确认剩余产物仍自洽（没删多）。
async function shakedownMarks(opts, workDir) {
  const started = Date.now();
  const steps = await runMarkBatch(
    opts.marks,
    workDir,
    "收尾复验",
    (result) => result.code !== 0,
  );
  for (const { command, result } of steps) {
    if (result.code !== 0) {
      console.error(result.stderr);
      fail(`复验失败（${command}），删多了，请重跑一次完整构建确认`);
    }
  }
  console.log(
    `复验通过，剩余产物自洽（${((Date.now() - started) / 1000).toFixed(1)}s）`,
  );
}

// --json 落盘：只允许覆盖「本脚本对同一 target 的报告」，且不能写进 target 目录。
function writeReport(report, opts, targetRoot) {
  const reportPath = path.resolve(opts.json);
  if (insideRoot(targetRoot, reportPath)) {
    fail("--json 不能写到 target 目录内（会被下一次回收删掉）");
  }
  if (fs.existsSync(reportPath)) {
    let ours = false;
    try {
      const previous = JSON.parse(fs.readFileSync(reportPath, "utf8"));
      ours =
        Object.values(MODE_NAMES).includes(previous.mode) &&
        previous.targetRoot === targetRoot &&
        Array.isArray(previous.profiles);
    } catch {
      ours = false;
    }
    if (!ours) {
      fail(
        `--json 目标已存在且不是本脚本对同一 target 的报告，拒绝覆盖：${reportPath}`,
      );
    }
  }
  fs.mkdirSync(path.dirname(reportPath), { recursive: true });
  fs.writeFileSync(reportPath, `${JSON.stringify(report, null, 2)}\n`, "utf8");
  console.log(`报告已写入 ${opts.json}`);
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const { workDir, targetRoot, quarantineRoot } = resolveLayout(opts);
  const roots = selectProfiles(
    targetRoot,
    findProfileRoots(targetRoot),
    opts.profiles,
  );
  if (!roots.length) fail(`在 ${targetRoot} 下没有识别到任何 profile 目录`);

  const mode = modeNameOf(opts);
  console.log(`target-gc · ${mode} · ${targetRoot}`);
  noteSpaceBaseline(targetRoot);
  let freeBefore = freeSpace(targetRoot);
  if (freeBefore !== null) console.log(`磁盘余量 ${fmtBytes(freeBefore)}`);
  console.log(
    `profile：${roots.map((root) => path.relative(targetRoot, root)).join("、")}`,
  );

  if (opts.apply && !opts.yes) fail("--apply 需要同时给 --yes 确认");
  if (opts.apply) assertIdle(roots, opts, "开始前");

  let packages = null;
  if (opts.emergency) {
    console.log(
      `应急档：不调用 cargo（跳过 metadata 与标记命令），每包每目标按 invoked.timestamp 保留最近 ${opts.keep} 个单元`,
    );
  } else {
    packages = workspacePackages(workDir);
    if (!packages)
      console.warn(
        "警告：cargo metadata 失败，无法识别孤儿包（保守档将只清 incremental）",
      );
  }

  const context = {
    opts,
    targetRoot,
    packages,
    precise: opts.precise,
    emergency: opts.emergency,
    live: {
      units: new Set(),
      hashes: new Set(),
      targets: new Set(),
      executables: 0,
    },
  };
  const liveFree = await prepareLiveSet(context, roots, workDir, opts);
  if (liveFree !== null) freeBefore = liveFree;

  console.log("\n扫描中…");
  const plans = buildPlans(context, roots, opts);
  warnPlanRisks(context, plans, opts);

  const { reclaim, count } = printPlans(plans, opts, freeBefore);

  // 先确认环境仍然空闲，再落报告：否则报告会记下一份根本没执行的回收计划
  if (opts.apply) assertIdle(roots, opts, "删除前");

  const report = {
    mode,
    targetRoot,
    freeBefore,
    reclaim,
    count,
    profiles: plans.map((plan) => ({
      label: plan.label,
      total: plan.total,
      unitCount: plan.unitCount,
      liveCount: plan.liveCount,
      incremental: plan.incremental,
      redundancy: plan.redundancy,
      candidates: plan.candidates.map((entry) => ({
        kind: entry.kind,
        label: entry.label,
        bytes: entry.bytes,
        reason: entry.reason ?? null,
      })),
    })),
  };
  if (opts.json) writeReport(report, opts, targetRoot);

  if (!opts.apply) {
    console.log("\n预演完成，未删除任何文件；加 --apply --yes 执行。");
    return;
  }

  const outcome = await applyPlans(plans, opts, {
    targetRoot,
    quarantineRoot,
    freeBefore,
  });
  if (!outcome.failed && opts.precise && opts.shakedown) {
    await shakedownMarks(opts, workDir);
  }
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
