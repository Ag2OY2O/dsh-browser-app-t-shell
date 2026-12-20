#!/usr/bin/env node
/**
 * audit-session-owners.js — 会话归属诊断（只读）
 *
 * 【为什么存在】DSH 会话按 cwd 归组（目录名 = projectKey(cwd)），而 workspace.json 的
 * sessionIds 是另一份登记。两者可能不一致：会话目录在 A 的 key 下、但 workspace.json 把它
 * 登记在 B；或者根本没登记（未分组）；或者同一个 session 出现在两个工作区（双主）。
 * 本脚本只做诊断，绝不修改任何文件（写操作的修复另由显式动作执行）。
 *
 * 【逻辑来源】ws-guard.mjs（~/.dsh/skillopt/bin/）：读会话 header 的 cwd → 最长路径整段
 * 匹配算归属 → 与 workspace.json 的 sessionIds 对照。这里做成只读检查，接进
 * 工作区检查 / 会话修复 / 便携化迁移三个阶段。
 *
 * 【用法】
 *   node tools/audit-session-owners.js [--root <数据根>] [--json]
 *   --root 默认 <程序目录>/data
 *   输出：JSON { ok, dataRoot, sessions, unregistered: [...], misattributed: [...], dualOwned: [...] }
 */
"use strict";
const fs = require("node:fs");
const path = require("node:path");
const zlib = require("node:zlib");

const MAGIC = Buffer.from([0x28, 0xb5, 0x2f, 0xfd]);
const ARGS = process.argv.slice(2);
function arg(name) {
  const i = ARGS.indexOf(name);
  return i >= 0 ? ARGS[i + 1] : null;
}
const JSON_OUT = ARGS.includes("--json");

// 数据根：--root 优先，否则程序目录/data（与 sidecar resolveDataRoot 一致的便携优先）
function defaultDataRoot() {
  return path.resolve(__dirname, "..", "data");
}
const DATA = path.resolve(arg("--root") || defaultDataRoot());
const WS = path.join(DATA, "storages", "workspace.json");
const SESS = path.join(DATA, "sessions");

function normalizePath(p) {
  // 仅大小写与分隔符归一，不替换字符（ws-guard 的教训：折叠字符会抹掉用户刻意改名的意义）
  return String(p).toLowerCase().replace(/[\\/]+/g, "\\").replace(/\\+$/, "");
}

/** 读会话日志 header 里的 cwd（多帧 zstd，找含 "cwd" 的那行） */
function headCwd(file) {
  try {
    const raw = fs.readFileSync(file);
    for (let i = 0; (i = raw.indexOf(MAGIC, i)) >= 0; i += 4) {
      try {
        const text = zlib.zstdDecompressSync(raw.subarray(i)).toString("utf8");
        const hl = text.split("\n").find((l) => l.includes('"cwd"'));
        if (hl) return JSON.parse(hl).cwd || "";
      } catch {}
    }
  } catch {}
  return "";
}

/** cwd 属于哪个工作区：最长路径匹配；必须整段匹配（父目录不能抢占子目录）；匹配不到返回 null */
function ownerFor(cwd, workspaces) {
  if (!cwd) return null;
  const norm = normalizePath(cwd);
  let best = null;
  let bestLen = -1;
  for (const [id, w] of Object.entries(workspaces)) {
    if (!w.path) continue;
    const p = normalizePath(w.path);
    if (norm === p || norm.startsWith(p + "\\")) {
      if (p.length > bestLen) { bestLen = p.length; best = [id, w]; }
    }
  }
  return best;
}

function main() {
  const out = { ok: true, dataRoot: DATA, sessions: 0, unregistered: [], misattributed: [], dualOwned: [] };
  if (!fs.existsSync(WS)) {
    out.ok = false;
    out.error = "workspace.json 不存在：" + WS;
    return out;
  }
  let ws;
  try { ws = JSON.parse(fs.readFileSync(WS, "utf8")); }
  catch (e) { out.ok = false; out.error = "workspace.json 不是合法 JSON：" + e.message; return out; }
  const W = ws && ws.tables && ws.tables.workspaces;
  if (!W || typeof W !== "object") {
    out.ok = false; out.error = "workspace.json 缺少 tables.workspaces"; return out;
  }
  // 会话 → 登记在哪些工作区（用于查双主）
  const whereIs = new Map();
  for (const [id, w] of Object.entries(W)) {
    for (const sid of (w.sessionIds || [])) {
      if (!whereIs.has(sid)) whereIs.set(sid, []);
      whereIs.get(sid).push(id);
    }
  }
  for (const [sid, ids] of whereIs) {
    if (ids.length > 1) out.dualOwned.push({ session: sid, workspaces: ids });
  }
  if (!fs.existsSync(SESS)) return out;
  for (const dir of fs.readdirSync(SESS)) {
    const dp = path.join(SESS, dir);
    let st; try { st = fs.statSync(dp); } catch { continue; }
    if (!st.isDirectory()) continue;
    for (const s of fs.readdirSync(dp)) {
      if (!s.startsWith("session-")) continue;
      const sd = path.join(dp, s);
      let sst; try { sst = fs.statSync(sd); } catch { continue; }
      if (!sst.isDirectory()) continue;
      out.sessions++;
      const files = fs.readdirSync(sd).filter((f) => /^session(\.v\d+)?\.jsonl(\.zstd)?$/.test(f));
      let cwd = "";
      for (const f of files) { cwd = headCwd(path.join(sd, f)); if (cwd) break; }
      const target = ownerFor(cwd, W);
      const current = whereIs.get(s) || [];
      if (current.length === 0) {
        // 未登记：有归属记下「应属谁」；无归属（家目录/无匹配）跳过不算异常
        if (target) out.unregistered.push({ session: s, cwd, shouldBe: target[0], title: target[1].title || "" });
        continue;
      }
      if (target && current.length === 1 && current[0] !== target[0]) {
        out.misattributed.push({ session: s, cwd, inWorkspace: current[0], shouldBe: target[0], title: target[1].title || "" });
      }
    }
  }
  return out;
}

// 可作为模块被 require：auditOwners(dataRoot) 返回诊断对象
function auditOwners(dataRoot) {
  const old = {};
  // 重新赋值模块级常量不可行，所以 main() 依赖 DATA/WS/SESS；这里提供独立版本。
  return auditAt(dataRoot);
}
function auditAt(dataRoot) {
  const data = path.resolve(dataRoot);
  const wsPath = path.join(data, "storages", "workspace.json");
  const sessDir = path.join(data, "sessions");
  const out = { ok: true, dataRoot: data, sessions: 0, unregistered: [], misattributed: [], dualOwned: [] };
  if (!fs.existsSync(wsPath)) { out.ok = false; out.error = "workspace.json 不存在：" + wsPath; return out; }
  let ws;
  try { ws = JSON.parse(fs.readFileSync(wsPath, "utf8")); }
  catch (e) { out.ok = false; out.error = "workspace.json 不是合法 JSON：" + e.message; return out; }
  const W = ws && ws.tables && ws.tables.workspaces;
  if (!W || typeof W !== "object") { out.ok = false; out.error = "workspace.json 缺少 tables.workspaces"; return out; }
  const whereIs = new Map();
  for (const [id, w] of Object.entries(W)) {
    for (const sid of (w.sessionIds || [])) {
      if (!whereIs.has(sid)) whereIs.set(sid, []);
      whereIs.get(sid).push(id);
    }
  }
  for (const [sid, ids] of whereIs) {
    if (ids.length > 1) out.dualOwned.push({ session: sid, workspaces: ids });
  }
  if (!fs.existsSync(sessDir)) return out;
  for (const dir of fs.readdirSync(sessDir)) {
    const dp = path.join(sessDir, dir);
    let st; try { st = fs.statSync(dp); } catch { continue; }
    if (!st.isDirectory()) continue;
    for (const s of fs.readdirSync(dp)) {
      if (!s.startsWith("session-")) continue;
      const sd = path.join(dp, s);
      let sst; try { sst = fs.statSync(sd); } catch { continue; }
      if (!sst.isDirectory()) continue;
      out.sessions++;
      const files = fs.readdirSync(sd).filter((f) => /^session(\.v\d+)?\.jsonl(\.zstd)?$/.test(f));
      let cwd = "";
      for (const f of files) { cwd = headCwd(path.join(sd, f)); if (cwd) break; }
      const target = ownerFor(cwd, W);
      const current = whereIs.get(s) || [];
      if (current.length === 0) {
        if (target) out.unregistered.push({ session: s, cwd, shouldBe: target[0], title: target[1].title || "" });
        continue;
      }
      if (target && current.length === 1 && current[0] !== target[0]) {
        out.misattributed.push({ session: s, cwd, inWorkspace: current[0], shouldBe: target[0], title: target[1].title || "" });
      }
    }
  }
  return out;
}

module.exports = { auditOwners, auditAt, headCwd, ownerFor, normalizePath };

if (require.main === module) {
  const res = main();
  if (JSON_OUT) {
    process.stdout.write(JSON.stringify(res, null, 2) + "\n");
  } else {
    console.log("数据根：" + res.dataRoot);
    console.log("会话总数：" + res.sessions);
    console.log("未登记：" + res.unregistered.length + "；归属错位：" + res.misattributed.length + "；双主：" + res.dualOwned.length);
    for (const u of res.unregistered.slice(0, 20)) console.log("  [未登记] " + u.session.slice(0, 16) + " → 应属 " + u.title + "（" + u.shouldBe + "）");
    for (const m of res.misattributed.slice(0, 20)) console.log("  [错位] " + m.session.slice(0, 16) + " 登记在 " + m.inWorkspace + " 但 cwd 属 " + m.title);
    for (const d of res.dualOwned.slice(0, 20)) console.log("  [双主] " + d.session.slice(0, 16) + " ∈ " + d.workspaces.join(" + "));
  }
}
