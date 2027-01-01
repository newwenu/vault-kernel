#!/usr/bin/env node
// 单入口门禁（规格 §6.1）：按 `segments()` 的次序逐段执行，逐段汇报，末尾汇总。
// 段的清单与判据只在 docs/CONTRIBUTING.md §4 维护，本文件不复制一份：
// 加段改 `segments()` 与那张表两处即可，注释不随段数变动。
//
// 用法:
//   node scripts/check.mjs                  全部门禁段（本地默认）
//   node scripts/check.mjs --skip-build     跳过编译类段（CI 已分步跑过时用）
// 退出码 0 全绿 / 1 有段判红。

import { spawnSync } from "node:child_process";
import path from "node:path";

import { ROOT } from "./lib/kernel-git.mjs";

const BUILD_SEGMENTS = 3;

const cargo = (args) => ({
  label: `cargo ${args.join(" ")}`,
  bin: "cargo",
  args,
});

const node = (label, script, extra = []) => ({
  label,
  bin: process.execPath,
  args: [path.join(ROOT, "scripts", script), ...extra],
});

function segments() {
  return [
    cargo(["fmt", "--all", "--", "--check"]),
    cargo([
      "clippy",
      "--all-targets",
      "--all-features",
      "--",
      "-D",
      "warnings",
    ]),
    cargo(["test", "--all-features"]),
    node("文档边界", "check-docs.mjs"),
    node("依赖自洽", "check-deps.mjs"),
    node("错误静默", "check-silent-errors.mjs"),
  ];
}

function run(segment) {
  // 不经 shell：段的可执行文件可能是 `process.execPath`（安装路径常含空格），
  // 交给 shell 拼命令行会被空格截断成 `'C:\Program' is not recognized`。
  const result = spawnSync(segment.bin, segment.args, {
    cwd: ROOT,
    stdio: "inherit",
  });
  return result.status ?? 1;
}

function main() {
  const argv = process.argv.slice(2);
  const skipBuild = argv.includes("--skip-build");

  const list = segments().filter(
    (_, offset) => !(skipBuild && offset < BUILD_SEGMENTS),
  );
  const started = Date.now();
  const failed = [];

  for (const [offset, segment] of list.entries()) {
    const tag = `${offset + 1}/${list.length}`;
    console.log(`\n==== [check ${tag}] ${segment.label} ====`);
    const at = Date.now();
    const status = run(segment);
    const cost = ((Date.now() - at) / 1000).toFixed(1);
    if (status === 0) {
      console.log(`---- [check ${tag}] 通过，耗时 ${cost}s`);
      continue;
    }
    console.log(`---- [check ${tag}] 判红，耗时 ${cost}s`);
    failed.push({ tag, label: segment.label, cost });
  }

  const total = ((Date.now() - started) / 1000).toFixed(1);
  if (failed.length === 0) {
    console.log(`\n[check] 全绿：${list.length} 段通过，总耗时 ${total}s`);
    return 0;
  }
  console.log(
    `\n[check] 判红 ${failed.length} 段（共 ${list.length} 段，总耗时 ${total}s）：`,
  );
  for (const item of failed) {
    console.log(`  [红] 第 ${item.tag} 段 ${item.label}（${item.cost}s）`);
  }
  return 1;
}

if (path.basename(process.argv[1] ?? "") === "check.mjs") {
  process.exit(main());
}
