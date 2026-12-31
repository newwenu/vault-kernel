#!/usr/bin/env node
// H10 依赖自洽（规格 §6.1）：清单里的路径引用必须落在本仓内。
//
// 扫描面：根清单与各成员的 `Cargo.toml`，三类路径引用全部纳入：
//   ① 依赖条目 `path = "..."`——覆盖 `[dependencies]` / `[dev-dependencies]` /
//      `[build-dependencies]`、`[workspace.dependencies]`、`[target.<cfg>.*]`、
//      `[patch.*]` / `[replace]`；
//   ② 目标定义 `path = "..."`——`[package] build`、`[lib]`、`[[bin]]`、`[[test]]`、
//      `[[bench]]`、`[[example]]`；
//   ③ `[workspace]` 的 `members` / `exclude` / `default-members` 数组项。
// 解析基准是该清单所在目录，边界是本仓根：解析结果越出本仓根即判红（`../` 越界、
// 绝对路径外指都算）。
//
// 用法: node scripts/check-deps.mjs
// 退出码 0 通过 / 1 判红（列出越界条目与解析后的落点）。

import fs from "node:fs";
import path from "node:path";

import { ROOT } from "./lib/kernel-git.mjs";

const ROOT_MANIFEST = "Cargo.toml";
// 同时认表段头 `[deps]` 与数组表段头 `[[test]]`：后者漏认会让 section 停在上一段，
// 把目标定义的 `path` 误判成依赖条目。
const SECTION_RE = /^\s*\[\[?([^\]]+)\]\]?\s*$/;
const PATH_RE = /\bpath\s*=\s*"([^"]*)"/;
// `[package] build` 不叫 path 却同样是路径引用：指向的 `.rs` 会被编译执行。
const BUILD_RE = /^\s*build\s*=\s*"([^"]*)"/;
const ARRAY_KEY_RE = /^(members|exclude|default-members)\s*=\s*\[/;
const STRING_RE = /"([^"]*)"/g;

function collectManifests() {
  const manifests = [ROOT_MANIFEST];
  const crates = path.join(ROOT, "crates");
  if (!fs.existsSync(crates)) return manifests;
  for (const entry of fs.readdirSync(crates, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const rel = path.posix.join("crates", entry.name, "Cargo.toml");
    if (fs.existsSync(path.join(ROOT, rel))) manifests.push(rel);
  }
  return manifests;
}

function kindOf(section) {
  if (section === null) return "清单顶";
  const bare = section.replace(/"/g, "").trim();
  if (/^patch\b|^replace$/.test(bare)) return "补丁";
  if (/dependencies$/.test(bare)) return "依赖";
  if (bare === "workspace") return "工作区";
  return "目标";
}

function countBrackets(line) {
  let depth = 0;
  for (const ch of line) {
    if (ch === "[") depth += 1;
    if (ch === "]") depth -= 1;
  }
  return depth;
}

function pathEntries(manifestRel) {
  const absolute = path.join(ROOT, manifestRel);
  const text = fs.readFileSync(absolute, "utf8");
  const baseDir = path.dirname(absolute);
  const entries = [];
  let section = null;
  let array = null;

  const push = (kind, raw) => {
    const value = raw.trim();
    if (value.length === 0) return;
    entries.push({
      manifest: manifestRel,
      kind,
      raw: value,
      resolved: path.resolve(baseDir, value),
    });
  };

  const flushArray = () => {
    for (const match of array.buf.matchAll(STRING_RE)) {
      push(`工作区 ${array.key}`, match[1]);
    }
    array = null;
  };

  for (const rawLine of text.split("\n")) {
    const line = rawLine.trim();
    if (line.startsWith("#")) continue;

    if (array !== null) {
      array.buf += ` ${line}`;
      array.depth += countBrackets(line);
      if (array.depth === 0) flushArray();
      continue;
    }

    const header = SECTION_RE.exec(line);
    if (header) {
      section = header[1];
      continue;
    }

    if (section === "workspace") {
      const key = ARRAY_KEY_RE.exec(line);
      if (key) {
        array = { key: key[1], buf: line, depth: countBrackets(line) };
        if (array.depth === 0) flushArray();
        continue;
      }
    }

    const match = PATH_RE.exec(line);
    if (match) {
      push(kindOf(section), match[1]);
      continue;
    }

    const build = BUILD_RE.exec(line);
    if (build) push("构建脚本", build[1]);
  }

  if (array !== null) flushArray();
  return entries;
}

function insideRoot(target) {
  const relative = path.relative(ROOT, target);
  if (relative === "") return true;
  if (path.isAbsolute(relative)) return false;
  return !relative.split(path.sep).includes("..");
}

function main() {
  const manifests = collectManifests();
  const entries = manifests.flatMap(pathEntries);
  const offenders = entries.filter((entry) => !insideRoot(entry.resolved));

  console.log("[deps] H10 依赖自洽");
  console.log(`  清单：${manifests.join(" / ")}`);
  console.log(`  路径引用：${entries.length} 条`);
  for (const entry of entries) {
    console.log(
      `    ${entry.manifest} [${entry.kind}] "${entry.raw}" -> ${entry.resolved}`,
    );
  }
  if (offenders.length === 0) {
    console.log("[deps] 通过：全部路径引用落在本仓内");
    return 0;
  }
  console.log(`[deps] 判红 ${offenders.length} 处：`);
  for (const entry of offenders) {
    console.log(
      `  [红] ${entry.manifest} [${entry.kind}] "${entry.raw}" 解析为 ${entry.resolved}，越出本仓根 ${ROOT}`,
    );
  }
  return 1;
}

if (path.basename(process.argv[1] ?? "") === "check-deps.mjs") {
  process.exit(main());
}
