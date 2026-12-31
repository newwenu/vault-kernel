#!/usr/bin/env node
// H12 文档边界（规格 §4.1 / §6.1）：本仓文档不得出现本机绝对路径。
//
//   唯一判据：`docs/**/*.md` 与仓根 `README.md` 不得出现盘符路径与 `file://`；
//   仓内引用一律相对路径，机器级配置只写变量名与取值性质。
//   文档是否齐备、占位目录是否在场不在此判（文档集合随项目形态变化，不做硬编码清单）。
//
// 用法: node scripts/check-docs.mjs
// 退出码 0 通过 / 1 判红（列出 文件:行: 命中片段）。

import fs from "node:fs";
import path from "node:path";

import { ROOT } from "./lib/kernel-git.mjs";

const ABSOLUTE_PATH_PATTERNS = [
  { pattern: /\b[A-Za-z]:[\\/]/, why: "本机绝对路径（盘符）" },
  { pattern: /file:\/\//i, why: "本机绝对路径（file://）" },
];

function listDocs() {
  const files = [];
  const docsRoot = path.join(ROOT, "docs");
  const walk = (dir, rel) => {
    if (!fs.existsSync(dir)) return;
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const childRel = path.posix.join(rel, entry.name);
      if (entry.isDirectory()) walk(path.join(dir, entry.name), childRel);
      else if (entry.name.toLowerCase().endsWith(".md")) files.push(childRel);
    }
  };
  walk(docsRoot, "docs");
  if (fs.existsSync(path.join(ROOT, "README.md"))) files.push("README.md");
  return files;
}

function scanBoundary(rel) {
  const text = fs.readFileSync(path.join(ROOT, rel), "utf8");
  const hits = [];
  text.split("\n").forEach((line, index) => {
    const trimmed = line.trim();
    for (const rule of ABSOLUTE_PATH_PATTERNS) {
      const match = rule.pattern.exec(trimmed);
      if (match) hits.push({ line: index + 1, why: rule.why, token: match[0] });
    }
  });
  return hits;
}

function main() {
  const issues = [];

  console.log("[docs] H12 文档边界");
  const docs = listDocs();
  console.log(`  扫描：${docs.length} 个 md（docs/** 与仓根 README）`);
  for (const rel of docs) {
    for (const hit of scanBoundary(rel)) issues.push({ file: rel, ...hit });
  }

  if (issues.length === 0) {
    console.log("[docs] 通过：绝对路径零命中");
    return 0;
  }
  console.log(`[docs] 判红 ${issues.length} 处：`);
  for (const issue of issues) {
    const where = issue.line > 0 ? `${issue.file}:${issue.line}` : issue.file;
    console.log(`  [红] ${where} ${issue.why}：${issue.token}`);
  }
  return 1;
}

if (path.basename(process.argv[1] ?? "") === "check-docs.mjs") {
  process.exit(main());
}
