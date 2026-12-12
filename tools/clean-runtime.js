#!/usr/bin/env node
/**
 * clean-runtime.js — 清理 runtime/ 下的运行时垃圾
 *
 * 【为什么存在】
 *   runtime/ 是程序的状态目录，调试截图、一次性排查脚本、测试目录、备份存档
 *   全往这里堆。2026-11-25 实测 1.9 MB / 33 个 png / 3 个 ps1 / 2 个测试目录。
 *   没有任何机制清理。
 *
 * 【借鉴】
 *   本脚本的白名单模型来自本机 DSH 计划任务 prune-dsh-backups.mjs
 *   （2026-11-01 该脚本差点把正在跑的健康采样器当垃圾删掉，故改为白名单优先）。
 *
 * 【两条安全原则】
 *   1. 白名单 > 规则：白名单内无论多老都不动；年龄只在白名单之外起作用。
 *   2. 只删明确匹配的类别：不认识的文件一律不碰（比"删掉白名单外一切"安全）。
 *
 * 【用法】
 *   node tools/clean-runtime.js           干跑，只报告
 *   node tools/clean-runtime.js --apply   真删
 *   node tools/clean-runtime.js --json    输出机器可读结果（供程序解析）
 */
"use strict";
const fs = require("node:fs");
const path = require("node:path");

const RUNTIME = path.resolve(__dirname, "..", "runtime");
const APPLY = process.argv.includes("--apply");
const JSON_OUT = process.argv.includes("--json");
const DAY = 86400000;

// ── 分类规则：只处理这里明确列出的类别 ──────────────────
const RULES = [
  { key: "screenshot", label: "调试截图", test: n => /\.png$/i.test(n), days: 7 },
  { key: "tempScript", label: "一次性排查脚本", test: n => /^_.*\.(ps1|js|mjs)$/i.test(n), days: 7 },
  { key: "testDir", label: "测试目录", test: n => /^_test-/.test(n), days: 7, dir: true },
  { key: "archive", label: "备份存档", test: n => /\.(bak|off)$/i.test(n) || /^_task-backup-.*\.xml$/i.test(n), days: 30 },
];

// ── 白名单：命中即永不删除（无论多老）──────────────────
const PROTECT_PATTERNS = [
  /\.lock$/i,        // 四把锁
  /\.log$/i,         // 日志由程序自己的 2MB 截断机制管，不按年龄删
  /^shell-state/i,   // 运行状态
  /^window-handle/i  // 窗口句柄缓存
];
const PROTECT_EXACT = new Set([
  "_orphan_scan.js",   // 手工排查工具，可复用
  "_verify.js",        // 内核 bin.js 校验的负向测试脚本
  "_ws_iso_test.js"    // 工作区隔离测试脚本
]);

function isProtected(name) {
  if (PROTECT_EXACT.has(name)) return true;
  return PROTECT_PATTERNS.some(re => re.test(name));
}

function scan() {
  const now = Date.now();
  const plan = [];
  let names;
  try { names = fs.readdirSync(RUNTIME); }
  catch { return { error: "runtime 目录不存在: " + RUNTIME, plan }; }

  for (const name of names) {
    const full = path.join(RUNTIME, name);
    let st;
    try { st = fs.lstatSync(full); } catch { continue; }

    for (const rule of RULES) {
      const isDir = st.isDirectory();
      if (rule.dir ? !isDir : isDir) continue;
      if (!rule.test(name)) continue;
      if (isProtected(name)) break;

      const ageDays = Math.floor((now - st.mtimeMs) / DAY);
      if (ageDays < rule.days) break;

      plan.push({ name, full, rule: rule.key, label: rule.label, ageDays, isDir, size: isDir ? 0 : st.size });
      break;
    }
  }
  return { plan };
}

function human(bytes) {
  if (bytes < 1024) return bytes + " B";
  if (bytes < 1048576) return (bytes / 1024).toFixed(1) + " KB";
  return (bytes / 1048576).toFixed(1) + " MB";
}

function main() {
  const { plan, error } = scan();
  if (error) {
    if (JSON_OUT) console.log(JSON.stringify({ ok: false, error }));
    else console.error("[clean-runtime] " + error);
    return 2;
  }

  const bytes = plan.reduce((s, x) => s + x.size, 0);
  let deleted = 0, failed = 0;

  if (APPLY) {
    for (const item of plan) {
      try {
        fs.rmSync(item.full, { recursive: item.isDir, force: true });
        deleted++;
      } catch (e) {
        failed++;
        if (!JSON_OUT) console.error("  删除失败 " + item.name + ": " + e.message);
      }
    }
  }

  if (JSON_OUT) {
    console.log(JSON.stringify({
      ok: true, applied: APPLY, runtime: RUNTIME,
      count: plan.length, bytes, deleted, failed,
      items: plan.map(({ name, rule, label, ageDays, size }) => ({ name, rule, label, ageDays, size }))
    }));
    return 0;
  }

  if (plan.length === 0) {
    console.log("[clean-runtime] 没有需要清理的文件（白名单内的都保留）");
    return 0;
  }

  console.log("[clean-runtime] " + (APPLY ? "已清理" : "待清理") + " " + plan.length + " 项 / " + human(bytes));
  console.log("");
  const byRule = {};
  for (const x of plan) (byRule[x.label] ??= []).push(x);
  for (const [label, items] of Object.entries(byRule)) {
    console.log("  [" + label + "] " + items.length + " 项");
    for (const it of items) {
      console.log("    " + it.ageDays + "d  " + (it.isDir ? "<dir> " : human(it.size).padStart(8)) + "  " + it.name);
    }
  }
  if (!APPLY) console.log("\n干跑模式，未删除任何文件。加 --apply 执行。");
  if (failed) { console.log("\n失败 " + failed + " 项"); return 1; }
  return 0;
}

process.exit(main());
