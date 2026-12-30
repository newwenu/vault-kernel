#!/usr/bin/env node
// H6 内核版本线与变更记录（规格 §6.1）：三判据，判据与产品仓同名脚本同源，
// 只把取数层换成本仓口径（base 侧经本仓 git 读，路径为本仓根相对）。
//   ① 版本号与变更记录同步：最新条目版本必须等于 `[workspace.package].version`；
//      版本未变时条目数不得增加（新增标题即判红）；CHANGELOG 为新建文件时只允许
//      唯一一条基线条目（版本不变却先建档，属合法的一次性基线）
//   ② 最新条目五字段齐全且取值合法（来源 / 消费者 / 契约 / 格式 / 档位）+ 理由非空
//   ③ 理由行不得出现本条版本号以外的 `x.y.z`、不得含「跟随」类措辞；
//      来源非「内核自主」时必须点名触发点（端口名 / api 路径 / 用例名）
// 用法: node scripts/check-changelog.mjs [--base <rev>]（缺省见 lib/kernel-git.mjs）
// 退出码 0 通过 / 1 判红（只检测，不做自动修复）。

import path from "node:path";

import { baseRef, readWorktree, showAt } from "./lib/kernel-git.mjs";

const MANIFEST_REL = "Cargo.toml";
const CHANGELOG_REL = "CHANGELOG.md";

export const SOURCES = ["内核自主", "端口缺口", "契约调整", "缺陷回流"];
export const CONSUMERS = ["产品装配", "零界面装配", "外部消费者"];
export const CONTRACT_STATES = ["破坏", "不变"];
export const FORMAT_STATES = ["无", "不兼容"];
export const GRADES = ["1", "2", "3", "4"];
export const FIELD_KEYS = ["来源", "消费者", "契约", "格式", "档位"];

const TITLE_RE =
  /^##\s+([0-9]+\.[0-9]+\.[0-9]+)\s+[—–-]\s+([0-9]{4}-[0-9]{2}-[0-9]{2})\s*$/;
const FIELD_RE = /^[-*]\s*([^：:]+?)\s*[：:]\s*(.*)$/;
const SEMVER_RE = /[0-9]+\.[0-9]+\.[0-9]+/g;
const FOLLOW_WORDS = /跟随|随产品|同步产品版本/;
// 触发点：端口名 / api 路径 / 用例名，任一命中即视为已点名
const TRIGGERS = [
  /\b[A-Z][A-Za-z0-9]*Port\b/,
  /\bapi::[A-Za-z0-9_:]+/,
  /\bapi\/[A-Za-z0-9_-]+/,
  /\b[A-Za-z0-9_-]+_test\b/,
  /(?:测试|用例)[:：]?\s*[A-Za-z0-9_-]+/,
];

// 条目结构：标题行给出 (版本, 日期)，其后到下一个标题前的行里解析字段。
// 字段以 Map 保存并记录重复次数——重复字段本身是错，不能被「后者覆盖前者」吞掉。
export function parseEntries(text) {
  const entries = [];
  let current = null;
  for (const raw of String(text ?? "").split("\n")) {
    const title = TITLE_RE.exec(raw.trim());
    if (title) {
      current = { version: title[1], date: title[2], lines: [] };
      entries.push(current);
      continue;
    }
    if (current) current.lines.push(raw);
  }
  return entries.map((entry) => {
    const fields = new Map();
    const counts = new Map();
    for (const line of entry.lines) {
      const match = FIELD_RE.exec(line.trim());
      if (!match) continue;
      const key = match[1].trim();
      const value = match[2].trim();
      counts.set(key, (counts.get(key) ?? 0) + 1);
      if (!fields.has(key)) fields.set(key, value);
    }
    return {
      version: entry.version,
      date: entry.date,
      fields,
      counts,
      reason: fields.get("理由") ?? "",
    };
  });
}

export function parseWorkspaceVersion(text) {
  let inSection = false;
  for (const raw of String(text ?? "").split("\n")) {
    const header = /^\s*\[([^\]]+)\]\s*$/.exec(raw);
    if (header) {
      inSection =
        header[1].replace(/"/g, "").replace(/\s+/g, "") === "workspace.package";
      continue;
    }
    if (!inSection) continue;
    const match = /^\s*version\s*=\s*"([^"]+)"/.exec(raw);
    if (match) return match[1];
  }
  return null;
}

// ① 版本线同步。baseEntries 为 null 表示 base 上还没有 CHANGELOG（新建文件的基线首条）。
export function judgeVersions({ version, entries, baseVersion, baseEntries }) {
  const issues = [];
  const push = (code, message) => issues.push({ code, message });

  if (!version) {
    push("H6①", "内核 manifest 的 [workspace.package] 未取到 version");
    return issues;
  }
  if (entries.length === 0) {
    push("H6①", "CHANGELOG 没有任何 `## <版本> — <日期>` 条目");
    return issues;
  }
  if (entries[0].version !== version) {
    push(
      "H6①",
      `最新条目版本 ${entries[0].version} 与内核 version ${version} 不一致`,
    );
  }
  const seen = new Set();
  const duplicated = [];
  for (const entry of entries) {
    if (seen.has(entry.version)) duplicated.push(entry.version);
    seen.add(entry.version);
  }
  if (duplicated.length > 0) {
    push("H6①", `重复版本条目：${duplicated.join(" / ")}`);
  }

  if (baseEntries === null) {
    if (entries.length !== 1) {
      push(
        "H6①",
        `CHANGELOG 为新建文件，基线首条必须唯一，实测 ${entries.length} 条`,
      );
    }
    return issues;
  }
  if (baseVersion === version) {
    if (entries.length !== baseEntries.length) {
      push(
        "H6①",
        `内核 version 未变（${version}），但条目数由 ${baseEntries.length} 变为 ${entries.length}：版本未变不得新增标题`,
      );
    }
    return issues;
  }
  if (entries.length < baseEntries.length + 1) {
    push(
      "H6①",
      `内核 version 由 ${baseVersion ?? "（空）"} 变为 ${version}，但条目数未增加（${baseEntries.length} → ${entries.length}）`,
    );
  }
  return issues;
}

// ② 五字段齐全 + 取值合法 + 理由非空
export function judgeFields(entry) {
  const issues = [];
  const push = (message) => issues.push({ code: "H6②", message });
  if (!entry) {
    push("没有可判的最新条目");
    return issues;
  }
  for (const key of FIELD_KEYS) {
    if (!entry.fields.has(key)) {
      push(`最新条目 ${entry.version} 缺字段「${key}」`);
    } else if (entry.counts.get(key) > 1) {
      push(
        `最新条目 ${entry.version} 的字段「${key}」重复 ${entry.counts.get(key)} 次`,
      );
    }
  }
  if (entry.counts.get("理由") > 1) {
    push(
      `最新条目 ${entry.version} 的「理由」行重复 ${entry.counts.get("理由")} 次`,
    );
  }

  const source = entry.fields.get("来源");
  if (source !== undefined && !SOURCES.includes(source)) {
    push(`来源「${source}」不在 {${SOURCES.join(", ")}} 内`);
  }
  const consumers = entry.fields.get("消费者");
  if (consumers !== undefined) {
    const list = consumers
      .split(/[,，、]/)
      .map((item) => item.trim())
      .filter(Boolean);
    if (list.length === 0) push("消费者为空");
    for (const item of list) {
      if (!CONSUMERS.includes(item)) {
        push(`消费者「${item}」不在 {${CONSUMERS.join(", ")}} 内`);
      }
    }
  }
  const contract = entry.fields.get("契约");
  if (contract !== undefined && !CONTRACT_STATES.includes(contract)) {
    push(`契约「${contract}」不在 {${CONTRACT_STATES.join(", ")}} 内`);
  }
  const format = entry.fields.get("格式");
  if (format !== undefined && !FORMAT_STATES.includes(format)) {
    push(`格式「${format}」不在 {${FORMAT_STATES.join(", ")}} 内`);
  }
  const grade = entry.fields.get("档位");
  if (grade !== undefined && !GRADES.includes(grade)) {
    push(`档位「${grade}」不在 {${GRADES.join(", ")}} 内`);
  }
  if (!entry.reason) push("理由行为空");
  return issues;
}

// ③ 理由可脱离产品版本解释
export function judgeReason(entry) {
  const issues = [];
  const push = (message) => issues.push({ code: "H6③", message });
  if (!entry || !entry.reason) return issues;
  const foreign = [...entry.reason.matchAll(SEMVER_RE)]
    .map((match) => match[0])
    .filter((version) => version !== entry.version);
  if (foreign.length > 0) {
    push(
      `理由行出现本条版本号 ${entry.version} 以外的版本号：${foreign.join(" / ")}`,
    );
  }
  const follow = FOLLOW_WORDS.exec(entry.reason);
  if (follow) {
    push(`理由行含「${follow[0]}」措辞：内核版本的取值理由不得由产品版本代答`);
  }
  const source = entry.fields.get("来源");
  if (source !== undefined && source !== "内核自主") {
    if (!TRIGGERS.some((pattern) => pattern.test(entry.reason))) {
      push(
        `来源为「${source}」但理由行未点名触发点（端口名 / api 路径 / 用例名）`,
      );
    }
  }
  return issues;
}

export function judgeChangelog({ version, entries, baseVersion, baseEntries }) {
  return [
    ...judgeVersions({ version, entries, baseVersion, baseEntries }),
    ...judgeFields(entries[0]),
    ...judgeReason(entries[0]),
  ];
}

function argValue(name, fallback) {
  const index = process.argv.indexOf(name);
  return index === -1 ? fallback : process.argv[index + 1];
}

function report({ version, entries, baseVersion, baseEntries, issues, base }) {
  const latest = entries[0];
  console.log("[changelog] H6 版本线与变更记录");
  console.log(
    `  内核版本：${version ?? "（未取到）"}；条目 ${entries.length} 条${
      latest ? `（最新 ${latest.version} — ${latest.date}）` : ""
    }`,
  );
  console.log(
    `  基线：${baseEntries === null ? "无 CHANGELOG（新建文件，按基线首条判）" : `${baseEntries.length} 条，version ${baseVersion ?? "（未取到）"}`}；base=${base}`,
  );
  if (issues.length === 0) {
    console.log("[changelog] 通过：H6① / H6② / H6③ 零违规");
    return 0;
  }
  console.log(`[changelog] 判红 ${issues.length} 处：`);
  for (const issue of issues)
    console.log(`  [红] ${issue.code} ${issue.message}`);
  return 1;
}

// 取数层：工作树的 manifest / CHANGELOG + 基线上的同两文件。
// base 上没有 CHANGELOG 时 baseEntries 为 null（新建文件，按基线首条判）。
export function loadInputs({ base }) {
  const version = parseWorkspaceVersion(readWorktree(MANIFEST_REL));
  const entries = parseEntries(readWorktree(CHANGELOG_REL));
  const baseManifest = showAt(base, MANIFEST_REL);
  const baseChangelog = showAt(base, CHANGELOG_REL);
  return {
    version,
    entries,
    baseVersion:
      baseManifest === null ? null : parseWorkspaceVersion(baseManifest),
    baseEntries: baseChangelog === null ? null : parseEntries(baseChangelog),
  };
}

function main() {
  const base = baseRef(argValue("--base", null));
  const inputs = loadInputs({ base });
  const issues = judgeChangelog(inputs);
  return report({ ...inputs, issues, base });
}

if (path.basename(process.argv[1] ?? "") === "check-changelog.mjs") {
  process.exit(main());
}