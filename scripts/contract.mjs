#!/usr/bin/env node
// 契约自洽入口（规格 §4.2 / §6.1）：目录内自持版，不依赖产品仓的契约入口。
//
//   node scripts/contract.mjs gen               导出生成物到本仓（注入 `VAULT_CONTRACT_OUT`）
//   node scripts/contract.mjs verify            比对：无锚点即自洽模式（确定性 + decl 集合），
//                                               外部已注入锚点时按注入值比对
//   node scripts/contract.mjs verify --covered  同上，但自洽模式下不重跑 `cargo test`
//                                               （`contract_bindings` 已被 check.mjs 第 3 段跑过）
//
// 真源与判据见 docs/CONTRACT.md；本脚本只负责注入锚点与转交退出码。

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

import { ROOT } from "./lib/kernel-git.mjs";

const OUTPUT_ENV = "VAULT_CONTRACT_OUT";
const MANIFEST_ENV = "VAULT_CONTRACT_MANIFEST";
const DEFAULT_OUTPUT = path.posix.join("target", "contract", "vault.contract.ts");
const TARGET = "contract_bindings";

function run(args, env) {
  // 不经 shell：由 Node 直接按 PATH 解析 `cargo`（Windows 上自动补 `.exe`），
  // 避免命令行被安装路径里的空格截断。
  const result = spawnSync(
    "cargo",
    ["test", "--features", "test-support", "--test", TARGET, ...args],
    { cwd: ROOT, env, stdio: "inherit" },
  );
  return result.status ?? 1;
}

function gen() {
  const out = String(process.env[OUTPUT_ENV] ?? DEFAULT_OUTPUT).trim();
  const target = path.isAbsolute(out) ? out : path.join(ROOT, out);
  fs.mkdirSync(path.dirname(target), { recursive: true });
  console.log(`[contract] 导出生成物 -> ${target}`);
  const status = run(["--", "--ignored"], {
    ...process.env,
    [OUTPUT_ENV]: target,
  });
  if (status === 0) console.log("[contract] 导出完成（生成物仅供本地查看，不回写产品仓）");
  return status;
}

function verify(covered) {
  const anchored = [MANIFEST_ENV, OUTPUT_ENV].some(
    (name) => String(process.env[name] ?? "").trim().length > 0,
  );
  console.log(
    `[contract] 比对模式：${anchored ? "外部锚点" : "自洽（确定性 + decl 集合）"}`,
  );
  if (!anchored && covered) {
    console.log(
      "[contract] 跳过重跑：自洽模式由 `cargo test --all-features` 的 contract_bindings 覆盖",
    );
    return 0;
  }
  const status = run([], process.env);
  if (status === 0) console.log("[contract] 通过：生成物与真源一致");
  return status;
}

function main() {
  const argv = process.argv.slice(2);
  const mode = argv[0] ?? "verify";
  if (mode === "gen") return gen();
  if (mode === "verify") return verify(argv.includes("--covered"));
  console.error(`[contract] 未知模式「${mode}」，可用：gen / verify`);
  return 2;
}

if (path.basename(process.argv[1] ?? "") === "contract.mjs") {
  process.exit(main());
}