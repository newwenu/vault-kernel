#!/usr/bin/env node
// 子仓取数层（规格 §4.2）：自持脚本只在本仓内取数。
//
// base 解析顺序：显式参数 → `KERNEL_BASE` 环境变量 → CI 的 merge-base → `HEAD^`。
// 读内容一律用**本仓根相对**路径；base 侧取不到（首次提交、或本目录嵌在上层仓而
// 上层根没有同名文件）时返回 null，由调用方走「无基线」分支。

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const ROOT = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
);

export function gitAt(args, { cwd = ROOT } = {}) {
  const result = spawnSync("git", args, { cwd, encoding: "utf8" });
  return result.status === 0 ? String(result.stdout ?? "") : null;
}

function normalize(value) {
  return String(value).replace(/\r\n/g, "\n");
}

export function isRepo({ cwd = ROOT } = {}) {
  return gitAt(["rev-parse", "--is-inside-work-tree"], { cwd })?.trim() === "true";
}

export function baseRef(explicit, { cwd = ROOT, env = process.env } = {}) {
  if (typeof explicit === "string" && explicit.trim().length > 0) {
    return explicit.trim();
  }
  const fromEnv = String(env.KERNEL_BASE ?? "").trim();
  if (fromEnv.length > 0) return fromEnv;
  const baseBranch = String(env.GITHUB_BASE_REF ?? "").trim();
  if (env.GITHUB_ACTIONS === "true" && baseBranch.length > 0) {
    const mergeBase = gitAt(["merge-base", "HEAD", `origin/${baseBranch}`], {
      cwd,
    });
    if (mergeBase !== null && mergeBase.trim().length > 0) {
      return mergeBase.trim();
    }
  }
  return "HEAD^";
}

export function showAt(rev, rel, { cwd = ROOT } = {}) {
  const out = gitAt(["show", `${rev}:${rel}`], { cwd });
  return out === null ? null : normalize(out);
}

export function readWorktree(rel, { cwd = ROOT } = {}) {
  const file = path.join(cwd, rel);
  if (!fs.existsSync(file)) return null;
  return normalize(fs.readFileSync(file, "utf8"));
}

export function changedFiles(base, { cwd = ROOT } = {}) {
  const out = gitAt(["diff", "--name-only", base, "--"], { cwd });
  if (out === null) return null;
  return out
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
}

export function headSha({ cwd = ROOT } = {}) {
  const out = gitAt(["rev-parse", "HEAD"], { cwd });
  return out === null ? null : out.trim();
}