#!/usr/bin/env node
// H12 文档边界（规格 §4.1 / §6.1）：本仓文档只描述内核自身。
//
//   ① 六件齐备：README / ARCHITECTURE / CONF-CONTRACT / CONTRACT / CONTRIBUTING /
//      principle/CODE-SPLIT-PRINCIPLE，缺一判红。
//   ② 三个占位目录在场：store / archived / achievement（各带 .gitkeep）。
//   ③ 边界：`docs/**/*.md` 与仓根 `README.md` 不得出现产品仓路径前缀、盘符绝对路径、
//      `file://`、外链；仓内引用一律相对路径，与产品仓的关系用文字表述。
//   ④ 镜像：principle 镜像的声明段（两行）与既定文本逐字相同。
//
// 用法: node scripts/check-docs.mjs
// 退出码 0 通过 / 1 判红（列出 文件:行: 命中片段）。

import fs from "node:fs";
import path from "node:path";

import { ROOT } from "./lib/kernel-git.mjs";

const REQUIRED_DOCS = [
  "docs/README.md",
  "docs/ARCHITECTURE.md",
  "docs/CONF-CONTRACT.md",
  "docs/CONTRACT.md",
  "docs/CONTRIBUTING.md",
  "docs/principle/CODE-SPLIT-PRINCIPLE.md",
];

const REQUIRED_PLACEHOLDERS = [
  "docs/store/.gitkeep",
  "docs/archived/.gitkeep",
  "docs/achievement/.gitkeep",
];

const FORBIDDEN = [
  { token: "src-tauri/", why: "产品仓路径前缀" },
  { token: "src-tauri\\", why: "产品仓路径前缀" },
  { token: "docs/store/", why: "产品仓路径前缀" },
  { token: "docs/archived/", why: "产品仓路径前缀" },
  { token: "docs/analysis/", why: "产品仓路径前缀" },
  { token: "docs/achievement/", why: "产品仓路径前缀" },
  { token: "references/", why: "产品仓路径前缀" },
  { token: "temp-backup/", why: "产品仓路径前缀" },
];

const FORBIDDEN_PATTERNS = [
  { pattern: /\b[A-Za-z]:[\\/]/, why: "本机绝对路径（盘符）" },
  { pattern: /file:\/\//i, why: "本机绝对路径（file://）" },
  { pattern: /(?:https?|ftp):\/\//i, why: "外链" },
];

const PRINCIPLE_REL = "docs/principle/CODE-SPLIT-PRINCIPLE.md";
const PRINCIPLE_DECLARATION = [
  "> 性质：**镜像**｜唯一来源：产品仓的「代码拆分原则」，本仓只镜像与执行，判据以其为准；适用范围：本仓全部 Rust 代码（`src/` 与 `tests/`）的拆分与目录分组同用本文件判据",
  "> 本文件只写原则（判据、边界、模式、禁止事项）；执行顺序、验证命令、待拆清单、进度与扫描快照都不属于原则，不在本文件出现。其它文档需要拆分判据时只引用本文件，不复述条款。",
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
    for (const rule of FORBIDDEN) {
      if (trimmed.includes(rule.token)) {
        hits.push({ line: index + 1, why: rule.why, token: rule.token });
      }
    }
    for (const rule of FORBIDDEN_PATTERNS) {
      const match = rule.pattern.exec(trimmed);
      if (match) hits.push({ line: index + 1, why: rule.why, token: match[0] });
    }
  });
  return hits;
}

function judgeDeclaration() {
  const file = path.join(ROOT, PRINCIPLE_REL);
  if (!fs.existsSync(file)) return [];
  const lines = fs.readFileSync(file, "utf8").split("\n");
  const actual = [];
  for (const line of lines) {
    if (line.startsWith(">")) actual.push(line.trim());
    else if (actual.length > 0) break;
  }
  const issues = [];
  if (actual.length !== PRINCIPLE_DECLARATION.length) {
    issues.push({
      why: `声明段行数应为 ${PRINCIPLE_DECLARATION.length}，实测 ${actual.length}`,
      token: actual.join(" / ").slice(0, 40),
    });
  }
  PRINCIPLE_DECLARATION.forEach((expected, index) => {
    if (actual[index] === expected) return;
    issues.push({
      why: `声明段第 ${index + 1} 行与既定文本不一致`,
      token: actual[index] ?? "（缺行）",
    });
  });
  return issues.map((issue) => ({ file: PRINCIPLE_REL, line: 0, ...issue }));
}

function main() {
  const issues = [];

  console.log("[docs] H12 文档边界");
  for (const rel of REQUIRED_DOCS) {
    if (!fs.existsSync(path.join(ROOT, rel))) {
      issues.push({ file: rel, line: 0, why: "六件文档缺失", token: rel });
    }
  }
  for (const rel of REQUIRED_PLACEHOLDERS) {
    if (!fs.existsSync(path.join(ROOT, rel))) {
      issues.push({ file: rel, line: 0, why: "占位目录缺失", token: rel });
    }
  }

  const docs = listDocs();
  console.log(`  扫描：${docs.length} 个 md（docs/** 与仓根 README）`);
  for (const rel of docs) {
    for (const hit of scanBoundary(rel)) issues.push({ file: rel, ...hit });
  }
  issues.push(...judgeDeclaration());

  if (issues.length === 0) {
    console.log("[docs] 通过：六件齐备、占位在场、边界零命中、镜像声明段逐字");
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