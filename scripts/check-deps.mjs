#!/usr/bin/env node
// H10 依赖自洽（规格 §6.1）：path 型依赖必须落在本仓内。
//
// 扫描面：根清单与各成员的 `Cargo.toml` 中所有 `[... dependencies]` 段（含 `[workspace.dependencies]`
// 与 `[target.<cfg>.dependencies]`）的 `path = "..."` 条目。解析基准是该清单所在目录，
// 边界是本仓根：解析结果越出本仓根即判红（`../` 越界、绝对路径外指都算）。
//
// 用法: node scripts/check-deps.mjs
// 退出码 0 通过 / 1 判红（列出越界条目与解析后的落点）。

import fs from "node:fs";
import path from "node:path";

import { ROOT } from "./lib/kernel-git.mjs";

const ROOT_MANIFEST = "Cargo.toml";
const SECTION_RE = /^\s*\[([^\]]+)\]\s*$/;
const DEP_SECTION_RE = /^(?:workspace\.|target\.[^\]]*\.)?dependencies$/;
const PATH_RE = /\bpath\s*=\s*"([^"]*)"/;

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

function pathEntries(manifestRel) {
  const absolute = path.join(ROOT, manifestRel);
  const text = fs.readFileSync(absolute, "utf8");
  const baseDir = path.dirname(absolute);
  const entries = [];
  let section = null;
  for (const raw of text.split("\n")) {
    const header = SECTION_RE.exec(raw.trim());
    if (header) {
      section = header[1].replace(/"/g, "").trim();
      continue;
    }
    if (section === null || !DEP_SECTION_RE.test(section)) continue;
    const match = PATH_RE.exec(raw);
    if (!match) continue;
    const raw_path = match[1].trim();
    entries.push({
      manifest: manifestRel,
      section,
      raw: raw_path,
      resolved: path.resolve(baseDir, raw_path),
    });
  }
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
  console.log(`  path 条目：${entries.length} 条`);
  for (const entry of entries) {
    console.log(
      `    ${entry.manifest} [${entry.section}] path = "${entry.raw}" -> ${entry.resolved}`,
    );
  }
  if (offenders.length === 0) {
    console.log("[deps] 通过：全部 path 条目落在本仓内");
    return 0;
  }
  console.log(`[deps] 判红 ${offenders.length} 处：`);
  for (const entry of offenders) {
    console.log(
      `  [红] ${entry.manifest} [${entry.section}] path = "${entry.raw}" 解析为 ${entry.resolved}，越出本仓根 ${ROOT}`,
    );
  }
  return 1;
}

if (path.basename(process.argv[1] ?? "") === "check-deps.mjs") {
  process.exit(main());
}