#!/usr/bin/env node
// H13 错误静默吞没（错误传播基线）：可失败调用的错误值不得被丢弃且不留任何记录。
//
// 扫描面：`src/**/*.rs` 与 `crates/*/src/**/*.rs` 的生产代码；测试支撑（`test_support/`、
// `#[cfg(test)]` 模块、`crates/*/tests/`）不在判据内。
//
// 四类「丢弃」形态：
//   ① `let _ = <表达式>;`        —— 整值丢弃（右侧是裸标识符的不算：不产生错误；
//                                  `thread::spawn` 也不算：返回句柄不是错误）
//   ② 行尾 `.ok();`              —— 错误折叠成 None 后再丢
//   ③ `filter_map(|..| ..ok())`  —— 行级错误被滤掉
//   ④ `Err(_) =>` / `let Err(_) =` —— 错误值被通配符吃掉
//
// 判定：丢弃处必须在同一表达式范围内留下一种「记录」——日志宏（`log::*` / `eprintln!` /
// `println!`）、审计落库（`audit_*` / `log_at`）、或把失败再包成错误继续传播
// （`Err(` / `?` / `return Err`）；也可在同一行写 `// silent-ok: <理由>`。
// 基线里确属「失败可忽略」的点在 EXEMPTIONS 逐条登记理由——登记本身就是这条静默的书面记录；
// 新增点必须补登记。登记失效（代码已改、片段不复存在）同样判红，逼迫登记随代码同步。
//
// 不判 `.ok()?`、`.unwrap_or_default()`、`.unwrap_or(..)`：前者把失败体现在 None 返回值上，
// 后两者对 Option 同样成立；行级扫描分不出 Result 与 Option，纳入只会制造噪声。
//
// 用法: node scripts/check-silent-errors.mjs
// 退出码 0 通过 / 1 判红（列出 文件:行 的未登记丢弃点与失效登记）。

import fs from "node:fs";
import path from "node:path";

import { ROOT } from "./lib/kernel-git.mjs";

const RULE_LABELS = {
  "let-underscore": "let _ = 丢弃结果",
  "ok-statement": ".ok() 折叠后丢弃",
  "filter-map-ok": "filter_map 滤掉错误",
  "err-arm": "Err(_) 通配丢弃",
};

// 「记录」：日志、审计落库、把失败再包成错误继续传播。
const RECORD_RE =
  /(?:log::|warn!|error!|info!|debug!|trace!|eprintln!|println!|audit_failure|audit_or_pending|log_at|Err\(|\?)/;

const DISCARD_LET_RE = /^let\s+_\s*=\s*(.+)$/;
const BARE_IDENT_RE =
  /^[A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z_][A-Za-z0-9_]*)*;\s*$/;
const SPAWN_RE = /^(?:std\s*::\s*)?thread\s*::\s*spawn\s*\(/;
const OK_STATEMENT_RE = /\.ok\(\)\s*;\s*$/;
const FILTER_MAP_OK_RE = /filter_map\(.*\.ok\(\)\s*\)/;
const ERR_ARM_RE = /Err\(_\)\s*=>|let\s+Err\(_\)\s*=/;
const INLINE_MARKER_RE = /\/\/\s*silent-ok\s*:/;
const TEST_MODULE_RE = /^(?:pub(?:\([^)]*\))?\s+)?mod\s+[A-Za-z0-9_]+\s*\{\s*$/;
const CFG_TEST_RE = /^#\[cfg\((?:test|any\(test)/;

// 基线登记：文件 + 归一化片段 + 理由。同文件同片段的多处命中共用一条登记。
const EXEMPTIONS = [
  {
    file: "src/vault_file/entry.rs",
    snippet: "let _ = fs::remove_file(&staging_path);",
    why: "重加密失败分支的暂存文件清理；主错误已返回，清理失败无可补救",
  },
  {
    file: "src/security_db/rekey.rs",
    snippet: "let _ = std::fs::remove_file(&db_path);",
    why: "本地库重建失败后删除半成品库文件；主错误已返回",
  },
  {
    file: "src/security_db/biometric_ops.rs",
    snippet: "let _ = key_store.delete_key(KEY_ID_FINGERPRINT);",
    why: "一致性检查判为残留后清理指纹 key，best-effort；判定已由返回值给出",
  },
  {
    file: "src/security_db/biometric_ops.rs",
    snippet: "let _ = key_store.delete_key(KEY_ID_WRAPPING_KEY);",
    why: "一致性检查判为残缺后清理包装 key，best-effort；判定已由返回值给出",
  },
  {
    file: "src/security_db/biometric_ops.rs",
    snippet: "let _ = key_store.delete_key(KEY_ID_PAYLOAD);",
    why: "一致性检查判为残缺后清理载荷 key，best-effort；判定已由返回值给出",
  },
  {
    file: "src/plaintext_export.rs",
    snippet: "let _ = std::fs::remove_file(&tmp);",
    why: "导出写入/rename 失败后的暂存清理；主错误已返回",
  },
  {
    file: "src/atomic_write.rs",
    snippet: "let _ = fs::remove_file(&temp);",
    why: "落盘失败后的暂存清理；主错误已返回，下次写入前还会再清一次",
  },
  {
    file: "src/audit/mod.rs",
    snippet: "let _ = write_db_at(conn, event, detail, timestamp);",
    why: "write_db_at 内部已 warn 并返回错误；审计不可阻断主流程",
  },
  {
    file: "src/security_db/state.rs",
    snippet: "let guard = self.get_conn().ok();",
    why: "取连接失败按「锁定」处理，事件转 record_locked_event 落 pending",
  },
  {
    file: "src/security_db/state.rs",
    snippet: "let legacy_dir = self.roots.audit_dir().ok();",
    why: "遗留审计目录取不到即视为无遗留，迁移本身是尽力而为",
  },
  {
    file: "src/security_db/state.rs",
    snippet: ".filter_map(|entry| entry.ok())",
    why: "备份目录逐项读取失败即跳过该项，裁剪是尽力而为",
  },
  {
    file: "src/security_db/state.rs",
    snippet: "Err(_) => continue,",
    why: "读元数据失败的备份项跳过，绝不按目标删除",
  },
  {
    file: "src/security_db/import_export.rs",
    snippet: "Ok(rows.filter_map(|r| r.ok()).collect())",
    why: "行读取失败跳过该 id，导出后续按 id 解密会单独报错",
  },
  {
    file: "src/security_db/rekey.rs",
    snippet: ".filter_map(|suffix| suffix.parse::<u32>().ok())",
    why: "槽位号解析失败即跳过，只取最大值用于生成新槽位 id",
  },
  {
    file: "src/sync_engine/preview.rs",
    snippet: "Err(_) => continue,",
    why: "预览标题取不到即留空标题，冲突清单不因单条读失败而中断",
  },
  {
    file: "crates/vault-platform/src/windows.rs",
    snippet: "let _ = AllowSetForegroundWindow(ASFW_ANY);",
    why: "窗口前台化是尽力而为，失败不影响剪贴板写入",
  },
  {
    file: "crates/vault-platform/src/linux.rs",
    snippet: "let _ = secret_password_clear_sync(",
    why: "返回值丢弃，失败经 GError 指针读取并映射成错误",
  },
  {
    file: "crates/vault-platform/src/macos.rs",
    snippet: "Err(_) => Ok(false),",
    why: "查询失败按「无 key」返回：未设 kSecReturn* 时 crate 把失败折成空结果",
  },
];

function normalize(text) {
  return text.replace(/\s+/g, " ").trim();
}

function listSources() {
  const files = [];
  const walk = (dir, rel) => {
    if (!fs.existsSync(dir)) return;
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const childRel = path.posix.join(rel, entry.name);
      if (entry.isDirectory()) {
        if (entry.name === "test_support") continue;
        walk(path.join(dir, entry.name), childRel);
      } else if (entry.name.endsWith(".rs")) {
        files.push(childRel);
      }
    }
  };
  walk(path.join(ROOT, "src"), "src");
  const cratesDir = path.join(ROOT, "crates");
  if (fs.existsSync(cratesDir)) {
    for (const entry of fs.readdirSync(cratesDir, { withFileTypes: true })) {
      if (!entry.isDirectory()) continue;
      walk(
        path.join(cratesDir, entry.name, "src"),
        path.posix.join("crates", entry.name, "src"),
      );
    }
  }
  return files;
}

function countBraces(line) {
  let depth = 0;
  for (const ch of line) {
    if (ch === "{") depth += 1;
    if (ch === "}") depth -= 1;
  }
  return depth;
}

// `#[cfg(test)]` 紧邻 `mod <name> {` 时整段跳过：测试模块里的吞没由断言负责。
function skipTestModule(lines, index) {
  let cursor = index + 1;
  while (cursor < lines.length && lines[cursor].trim() === "") cursor += 1;
  if (cursor >= lines.length) return -1;
  if (!TEST_MODULE_RE.test(lines[cursor].trim())) return -1;
  let depth = 0;
  for (let i = cursor; i < lines.length; i += 1) {
    depth += countBraces(lines[i]);
    if (depth <= 0) return i;
  }
  return lines.length - 1;
}

function armSwallows(lines, index, line, match) {
  const after = line.slice(match.index + match[0].length);
  if (RECORD_RE.test(after)) return false;
  if (!after.trim().startsWith("{")) return true;
  let depth = 0;
  let body = after;
  for (let i = index; i < lines.length; i += 1) {
    const text = i === index ? after : lines[i];
    if (i > index) body += `\n${text}`;
    depth += countBraces(text);
    if (depth <= 0) break;
  }
  return !RECORD_RE.test(body);
}

function scanFile(rel) {
  const lines = fs.readFileSync(path.join(ROOT, rel), "utf8").split(/\r?\n/);
  const hits = [];
  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index].trim();
    if (CFG_TEST_RE.test(line)) {
      const end = skipTestModule(lines, index);
      if (end >= 0) {
        index = end;
        continue;
      }
    }
    if (line.length === 0 || line.startsWith("//")) continue;
    if (INLINE_MARKER_RE.test(line)) continue;

    const errArm = ERR_ARM_RE.exec(line);
    if (errArm) {
      if (armSwallows(lines, index, line, errArm)) {
        hits.push({ file: rel, line: index + 1, rule: "err-arm", text: line });
      }
      continue;
    }

    const discard = DISCARD_LET_RE.exec(line);
    if (discard) {
      const rhs = discard[1];
      if (BARE_IDENT_RE.test(rhs) || SPAWN_RE.test(rhs)) continue;
      if (!RECORD_RE.test(rhs)) {
        hits.push({
          file: rel,
          line: index + 1,
          rule: "let-underscore",
          text: line,
        });
      }
      continue;
    }

    if (OK_STATEMENT_RE.test(line) && !RECORD_RE.test(line)) {
      hits.push({
        file: rel,
        line: index + 1,
        rule: "ok-statement",
        text: line,
      });
      continue;
    }

    if (FILTER_MAP_OK_RE.test(line)) {
      hits.push({
        file: rel,
        line: index + 1,
        rule: "filter-map-ok",
        text: line,
      });
    }
  }
  return hits;
}

function main() {
  const files = listSources();
  const hits = files.flatMap(scanFile);

  const registered = new Map();
  for (const item of EXEMPTIONS) {
    const key = `${item.file}\u0000${normalize(item.snippet)}`;
    if (!registered.has(key)) registered.set(key, { why: item.why, used: 0 });
  }

  const unregistered = [];
  for (const hit of hits) {
    const key = `${hit.file}\u0000${normalize(hit.text)}`;
    const entry = registered.get(key);
    if (entry) {
      entry.used += 1;
      continue;
    }
    unregistered.push(hit);
  }

  const stale = [...registered.entries()].filter(
    ([, entry]) => entry.used === 0,
  );

  console.log("[silent] H13 错误静默吞没");
  console.log(
    `  扫描：${files.length} 个 rs（src/** 与 crates/*/src/**，剔除测试支撑）`,
  );
  console.log(
    `  丢弃点：${hits.length} 处（已登记 ${hits.length - unregistered.length} 处，未登记 ${unregistered.length} 处）`,
  );

  if (unregistered.length === 0 && stale.length === 0) {
    console.log("[silent] 通过：丢弃处全部有记录或已登记理由");
    return 0;
  }

  if (unregistered.length > 0) {
    console.log(`[silent] 判红 ${unregistered.length} 处未登记丢弃：`);
    for (const hit of unregistered) {
      console.log(
        `  [红] ${hit.file}:${hit.line} ${RULE_LABELS[hit.rule]}：${hit.text}`,
      );
    }
    console.log(
      "  处置：补日志/审计/错误传播，或在本脚本 EXEMPTIONS 登记「为何可忽略」。",
    );
  }

  if (stale.length > 0) {
    console.log(`[silent] 判红 ${stale.length} 条失效登记（片段已不存在）：`);
    for (const [key, entry] of stale) {
      const [file, snippet] = key.split("\u0000");
      console.log(
        `  [红] ${file} 的登记 "${snippet}" 已无对应命中：${entry.why}`,
      );
    }
    console.log("  处置：删除该条登记，或按新代码片段更新它。");
  }
  return 1;
}

if (path.basename(process.argv[1] ?? "") === "check-silent-errors.mjs") {
  process.exit(main());
}
