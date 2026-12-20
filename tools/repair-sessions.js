#!/usr/bin/env node
/**
 * tools/repair-sessions.js — 扫描/修复 DSH 会话日志（C4）
 *
 * 【为什么存在】
 * DSH 会话日志是「多帧 zstd 拼接的 JSONL」。当两个写入者撞车（见下），
 * 或 llm/retry 策略链语义损坏时，加载器会拒绝整个日志 → GUI 报「历史加载失败」。
 * 本脚本复用 dsh-session-log-repair（MIT，jsoncode）的纯函数修复引擎
 * （已 vendor 到 src/shell/vendor/session-log-repair/），离线扫描并修复。
 *
 * 【能修什么】
 *   - seq 撞车/回退行（seq gap / torn JSONL record）
 *   - 末尾半条记录（写记录没写换行）
 *   - llm/retry 策略链字段级损坏（attempt 不连续 / retryId 变）
 * 不能修（会拒绝）：真缺行（got > expected）、结构不完整的尾帧。
 *
 * 【安全】
 *   - 默认干跑，--apply 才写盘
 *   - 写前备份到 <backup-dir>（默认 _bak/session-repair/<时间戳>/）
 *   - 修复前检查文件是否被占用（另一个进程正在写）
 *   - 修复后再校验（verifyDense）
 *
 * 【用法】
 *   node tools/repair-sessions.js                   干跑：扫描所有会话
 *   node tools/repair-sessions.js --apply           修复所有可修的
 *   node tools/repair-sessions.js --root <目录>     指定 sessions 根（默认 data/sessions）
 *   node tools/repair-sessions.js --file <日志>     只处理一个会话日志
 *   node tools/repair-sessions.js --json            机器可读输出
 */
"use strict";
const fs = require("node:fs");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

const ROOT = path.resolve(__dirname, "..");
const ARGS = process.argv.slice(2);
const APPLY = ARGS.includes("--apply");
const JSON_OUT = ARGS.includes("--json");
const ri = ARGS.indexOf("--root");
const SESSIONS_ROOT = ri >= 0 && ARGS[ri + 1] ? path.resolve(ARGS[ri + 1]) : path.join(ROOT, "data", "sessions");
const fi = ARGS.indexOf("--file");
const SINGLE_FILE = fi >= 0 && ARGS[fi + 1] ? path.resolve(ARGS[fi + 1]) : null;
const bi = ARGS.indexOf("--backup-dir");
const BACKUP_BASE = bi >= 0 && ARGS[bi + 1] ? path.resolve(ARGS[bi + 1]) : path.join(ROOT, "_bak", "session-repair");

const SCRIPT = path.join(ROOT, "src", "shell", "vendor", "session-log-repair", "repair-retry-semantics.mjs");
// 会话归属诊断（复用 audit-session-owners.js；只读）
const { auditAt: auditOwners } = require("./audit-session-owners.js");

function findLogs(dir, max = 5000) {
  const out = [];
  const walk = (d) => {
    if (out.length >= max) return;
    let ents;
    try { ents = fs.readdirSync(d, { withFileTypes: true }); } catch { return; }
    for (const e of ents) {
      if (out.length >= max) return;
      const p = path.join(d, e.name);
      if (e.isDirectory()) {
        // 跳过插件修复时留下的备份目录（<session-id>-repair-backup-<ts>/session.v4.jsonl.zstd）。
        // 那些是历史备份，不是活的会话日志；扫进来会被误报「可修复」。
        if (!/-repair-backup-/.test(e.name)) walk(p);
      }
      // 会话日志名有版本号：session.v4.jsonl.zstd（早期也有 session.jsonl.zstd）
      else if (/^session(\.v\d+)?\.jsonl(\.zstd)?$/.test(e.name)) out.push(p);
    }
  };
  walk(dir);
  return out;
}

/** 文件是否被别的进程占用（正在写）。写盘前必须查：活写入者不能碰。
 *
 * 【注意】这是 best-effort：Windows 下 Node 的 open 默认 share-all，
 * 未必能抓出所有占用；真正的强保护是「修完再校验 + 备份可回滚」。
 */
function isFileBusy(file) {
  try {
    const fd = fs.openSync(file, "r+");
    fs.closeSync(fd);
    return false;
  } catch (e) {
    const c = e && e.code;
    if (c === "EBUSY" || c === "EPERM" || c === "EACCES") return true;
    return false;
  }
}

/** 调 vendor 脚本跑单个日志；返回解析后的结果。
 *
 * 【为什么不能只看 JSON】vendor 脚本在「日志是干净的」时直接打印
 * `[clean] <path>: no seq collision ...`（131 行），根本不走 --json 分支！
 * 所以必须同时看 stdout 文本，不能只靠 JSON.parse。
 */
function runOne(file, apply, backupDir) {
  if (apply && isFileBusy(file)) {
    return { file, code: 0, stdout: "", stderr: "", parsed: null, status: "busy",
      detail: "文件正被占用（可能 DSH 正在写），已跳过" };
  }
  const args = [SCRIPT, "--file", file, "--json"];
  if (apply) args.push("--apply", "--backup-dir", backupDir);
  const r = spawnSync(process.execPath, args, { encoding: "utf8", timeout: 120000 });
  const out = (r.stdout || "").trim();
  const err = (r.stderr || "").trim();
  // vendor 的 --json 输出是「多行 JSON + 尾部可能还有 [dry run] 提示」，
  // 直接 JSON.parse(out) 会因尾文字失败。截取第一个 '{' 到最后一个 '}' 再 parse。
  let parsed = null;
  const b0 = out.indexOf('{'), b1 = out.lastIndexOf('}');
  if (b0 >= 0 && b1 > b0) {
    try { parsed = JSON.parse(out.slice(b0, b1 + 1)); } catch { /* 留 null */ }
  }
  // 分类：clean / repaired(apply 后) / repairable / refused / error
  let status;
  if (out.includes("[clean]")) status = "clean";
  else if (out.includes("[refused]") || err.includes("[refused]")) status = "refused";
  else if (parsed) {
    // parsed 存在说明有 seq 撞车或 retry 语义修复要做
    status = apply ? "repaired" : "repairable";
  } else if (r.status === 0) status = "clean";
  else status = "error";
  return { file, code: r.status, stdout: out, stderr: err, parsed, status };
}

const files = SINGLE_FILE ? [SINGLE_FILE] : findLogs(SESSIONS_ROOT);
const stamp = new Date().toISOString().replace(/[:.]/g, "-");
const backupDir = path.join(BACKUP_BASE, stamp);

const results = [];
files.forEach((f, i) => {
  // 每个日志一个独立备份子目录 —— vendor 按 basename(logPath) 写备份，
  // 所有日志都叫 session.v4.jsonl.zstd，共用目录会互相覆盖。
  const sid = path.basename(path.dirname(f)) || "session";
  const subDir = path.join(backupDir, String(i) + "-" + sid);
  results.push(runOne(f, APPLY, subDir));
});

const clean = results.filter(r => r.status === "clean");
const repairable = results.filter(r => r.status === "repairable" || r.status === "repaired");
const failed = results.filter(r => r.status === "refused" || r.status === "error" || r.status === "busy");

const summary = {
  ok: true,
  apply: APPLY,
  sessionsRoot: SINGLE_FILE || SESSIONS_ROOT,
  total: files.length,
  clean: clean.length,
  repairable: repairable.length,
  failed: failed.length,
  backupDir: APPLY ? backupDir : undefined,
  // 【归属诊断】只读：会话 header cwd 与 workspace.json 的 sessionIds 对照
  ownerAudit: auditOwners(path.join(ROOT, "data")),
  items: results.map(r => ({
    file: r.file,
    code: r.code,
    status: r.status,
    detail: r.status === "clean" ? "" : (r.detail || r.stderr || r.stdout || "").slice(0, 300),
    ...(r.parsed ? { report: r.parsed } : {}),
  })),
};

if (JSON_OUT) console.log(JSON.stringify(summary, null, 2));
else {
  console.log("扫描 " + files.length + " 个会话日志：" + clean.length + " 正常，"
    + repairable.length + " 可修复，"
    + failed.length + " 失败" + (APPLY ? "（已执行修复）" : "（干跑，未改任何东西）"));
  for (const it of summary.items) {
    if (it.status !== "clean" && it.status !== "ok") {
      console.log("  [" + it.status + "] " + it.file + (it.detail ? " — " + it.detail : ""));
    }
  }
  if (APPLY) console.log("备份目录：" + backupDir);
}
process.exit(failed.length > 0 && !APPLY ? 1 : 0);
