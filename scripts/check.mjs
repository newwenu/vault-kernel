#!/usr/bin/env node
// 单入口门禁（规格 §6.1 / docs/CONTRIBUTING.md §4）：七段顺序执行，任一段失败即中断。
//
//   1 格式      cargo fmt --all -- --check
//   2 静态检查  cargo clippy --all-targets --all-features -- -D warnings
//   3 测试      cargo test --all-features
//   4 契约自洽  node scripts/contract.mjs verify
//   5 变更记录  node scripts/check-changelog.mjs
//   6 文档边界  node scripts/check-docs.mjs
//   7 依赖自洽  node scripts/check-deps.mjs
//
// 用法: node scripts/check.mjs [--base <rev>]（--base 透传给变更记录段）
// 退出码 0 全绿 / 1 任一段判红。

import { spawnSync } from "node:child_process";
import path from "node:path";

import { ROOT } from "./lib/kernel-git.mjs";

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

function segments(baseArgs) {
  return [
    cargo(["fmt", "--all", "--", "--check"]),
    cargo(["clippy", "--all-targets", "--all-features", "--", "-D", "warnings"]),
    cargo(["test", "--all-features"]),
    node("契约自洽", "contract.mjs", ["verify"]),
    node("变更记录", "check-changelog.mjs", baseArgs),
    node("文档边界", "check-docs.mjs"),
    node("依赖自洽", "check-deps.mjs"),
  ];
}

function run(segment) {
  const result = spawnSync(segment.bin, segment.args, {
    cwd: ROOT,
    stdio: "inherit",
    shell: process.platform === "win32",
  });
  return result.status ?? 1;
}

function main() {
  const index = process.argv.indexOf("--base");
  const baseArgs = index === -1 ? [] : ["--base", process.argv[index + 1]];
  const list = segments(baseArgs);
  const started = Date.now();

  for (const [offset, segment] of list.entries()) {
    const tag = `${offset + 1}/${list.length}`;
    console.log(`\n==== [check ${tag}] ${segment.label} ====`);
    const at = Date.now();
    const status = run(segment);
    const cost = ((Date.now() - at) / 1000).toFixed(1);
    if (status !== 0) {
      console.log(`\n[check] 判红于第 ${offset + 1} 段（${segment.label}），耗时 ${cost}s`);
      return 1;
    }
    console.log(`---- [check ${tag}] 通过，耗时 ${cost}s`);
  }

  const total = ((Date.now() - started) / 1000).toFixed(1);
  console.log(`\n[check] 全绿：七段通过，总耗时 ${total}s`);
  return 0;
}

if (path.basename(process.argv[1] ?? "") === "check.mjs") {
  process.exit(main());
}