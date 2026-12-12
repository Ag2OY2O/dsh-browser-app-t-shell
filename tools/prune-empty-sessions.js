#!/usr/bin/env node
/**
 * prune-empty-sessions.js — 清理程序自己 data/ 下的空会话
 *
 * 【为什么存在】
 *   点「新建会话」后内核立刻建目录、写几条初始化事件。若没说话就切走，
 *   GUI 侧边栏不显示它，但目录与 workspace.json 登记都留着，没有任何机制清理。
 *
 * 【借鉴】
 *   逻辑移植自本机计划任务 prune-empty-sessions.mjs（DSH 全局版）。
 *   本程序与 DSH 官方版的差异：
 *     1. 路径指向 <项目>/data，不碰 ~/.dsh；
 *     2. **只干跑**：本脚本永不删除，删除由程序在用户二级确认后执行；
 *     3. 单次调用只处理一个阶段，避免"边算边删"的半途状态。
 *
 * 【空会话双判据】
 *   A. 有日志但零对话 —— 解包后没有 user/message、assistant/message、request/header，
 *      只有 session / permission-preset / sandbox-mode 这类初始化事件；
 *   B. 空目录 —— 有会话目录但连 session.v4.jsonl.zstd 都没有。
 *      只判 A 会漏掉 B（旧版就漏过，导致永远清不掉）。
 *
 * 【安全约束（照搬）】
 *   1. 只删空会话，有对话的一律不碰；
 *   2. 保留最近 GRACE_DAYS 天（默认 7）；
 *   3. 删除前必须从 workspace.json 摘除登记，且摘除后过三关自检；
 *   4. 写回用原子写（tmp + rename）；
 *   5. 路径必须在 sessions/ 之下，防越界。
 *
 * 【用法】
 *   node tools/prune-empty-sessions.js            干跑并输出 JSON 计划
 *   node tools/prune-empty-sessions.js --days 3   改宽限天数
 *   node tools/prune-empty-sessions.js --apply --ids a,b,c
 *        执行删除。--ids 必须由调用方显式给出（程序在用户确认后传入），
 *        防止「算出来的」和「要删的」不是同一批。
 */
"use strict";
const fs = require("node:fs");
const path = require("node:path");
const zlib = require("node:zlib");

const DATA = path.resolve(__dirname, "..", "data");
const SESS = path.join(DATA, "sessions");
const WS = path.join(DATA, "storages", "workspace.json");
const MAGIC = Buffer.from([0x28, 0xb5, 0x2f, 0xfd]);

const ARGS = process.argv.slice(2);
const APPLY = ARGS.includes("--apply");
const di = ARGS.indexOf("--days");
const GRACE_DAYS = di >= 0 ? Number(ARGS[di + 1]) || 7 : 7;
const CUTOFF = Date.now() - GRACE_DAYS * 86400000;
const ii = ARGS.indexOf("--ids");
const ONLY_IDS = ii >= 0 ? new Set(String(ARGS[ii + 1] || "").split(",").filter(Boolean)) : null;

function readAllEvents(file) {
  const events = [];
  let raw;
  try { raw = fs.readFileSync(file); } catch { return events; }
  const marks = [];
  for (let i = 0; (i = raw.indexOf(MAGIC, i)) >= 0; i += 4) marks.push(i);
  for (let k = 0; k < marks.length; k++) {
    const end = k + 1 < marks.length ? marks[k + 1] : raw.length;
    try {
      const text = zlib.zstdDecompressSync(raw.subarray(marks[k], end)).toString("utf8");
      for (const line of text.split("\n")) {
        if (!line.trim()) continue;
        try { events.push(JSON.parse(line)); } catch {}
      }
    } catch {}
  }
  return events;
}

function findShells() {
  const shells = [];
  let slugs;
  try { slugs = fs.readdirSync(SESS); } catch { return shells; }

  for (const slug of slugs) {
    const sp = path.join(SESS, slug);
    try { if (!fs.statSync(sp).isDirectory()) continue; } catch { continue; }
    let names;
    try { names = fs.readdirSync(sp); } catch { continue; }

    for (const name of names) {
      const dir = path.join(sp, name);
      try { if (!fs.statSync(dir).isDirectory()) continue; } catch { continue; }
      const file = path.join(dir, "session.v4.jsonl.zstd");
      let entries;
      try { entries = fs.readdirSync(dir); } catch { continue; }

      // 判据 B：空目录
      if (!fs.existsSync(file)) {
        if (!entries.length) {
          const dst = fs.statSync(dir);
          if (dst.mtime.getTime() <= CUTOFF)
            shells.push({ id: name, dir, size: 0, mtime: dst.mtimeMs, empty: true, cwd: null });
        }
        continue;  // 有其它文件但无标准日志 → 不碰
      }

      const st = fs.statSync(file);
      if (st.mtimeMs > CUTOFF) continue;   // 宽限期内不动

      // 判据 A：有日志但零对话
      const events = readAllEvents(file);
      const hasTalk = events.some(e =>
        e.type === "user/message" || e.type === "assistant/message" || e.type === "request/header");
      if (hasTalk) continue;

      const header = events.find(e => e.type === "session");
      if (!header) continue;   // 解不出 header（损坏）→ 保守不碰

      shells.push({ id: header.id || name, dir, size: st.size, mtime: st.mtimeMs, empty: false, cwd: header.cwd || null });
    }
  }
  return shells;
}

function out(obj) { console.log(JSON.stringify(obj)); }

function k3Check(ws) {
  const errs = [];
  const W = ws.tables?.workspaces ?? {};
  for (const [id, w] of Object.entries(W)) {
    for (const f of ["path", "title", "sessionIds", "createdAt", "updatedAt"])
      if (w[f] === undefined) errs.push("缺字段 " + (w.title || id) + "." + f);
  }
  const order = ws.global?.workspaceIds || [];
  const rows = Object.keys(W);
  if (order.length !== rows.length) errs.push("order(" + order.length + ")!=rows(" + rows.length + ")");
  for (const id of order) if (!rows.includes(id)) errs.push("order 悬空 " + id);
  for (const r of rows) if (!order.includes(r)) errs.push("orphan " + r);
  const seen = new Set();
  for (const w of Object.values(W))
    for (const sid of w.sessionIds || []) {
      if (seen.has(sid)) errs.push("双主 " + sid);
      else seen.add(sid);
    }
  return errs;
}

function main() {
  if (!fs.existsSync(SESS)) {
    out({ ok: false, error: "sessions 目录不存在: " + SESS });
    return 2;
  }
  const shells = findShells();

  // ── 干跑 ──
  if (!APPLY) {
    const totalBytes = shells.reduce((a, s) => a + s.size, 0);
    out({
      ok: true, applied: false, graceDays: GRACE_DAYS,
      count: shells.length, bytes: totalBytes,
      items: shells.slice(0, 100).map(s => ({
        id: s.id, size: s.size, empty: s.empty,
        mtime: new Date(s.mtime).toISOString().slice(0, 16).replace("T", " "),
        cwd: s.cwd || (s.empty ? "（空目录）" : "")
      }))
    });
    return 0;
  }

  // ── 执行删除（必须显式给 --ids）──
  if (!ONLY_IDS || ONLY_IDS.size === 0) {
    out({ ok: false, error: "缺少 --ids：执行删除必须由调用方显式指定会话 id" });
    return 2;
  }
  const targets = shells.filter(s => ONLY_IDS.has(s.id));
  if (targets.length === 0) {
    out({ ok: false, error: "指定的 id 中没有一个是当前可删的空会话（可能已过期或已处理）" });
    return 2;
  }

  // 先摘登记 + 三关自检 + 原子写
  let ws;
  try { ws = JSON.parse(fs.readFileSync(WS, "utf8")); }
  catch (e) { out({ ok: false, error: "读 workspace.json 失败: " + e.message }); return 1; }

  const ids = new Set(targets.map(t => t.id));
  let removedReg = 0;
  for (const w of Object.values(ws.tables?.workspaces ?? {})) {
    const before = (w.sessionIds || []).length;
    w.sessionIds = (w.sessionIds || []).filter(s => !ids.has(s));
    if (w.sessionIds.length !== before) {
      removedReg += before - w.sessionIds.length;
      w.updatedAt = new Date().toISOString();
    }
  }

  const errs = k3Check(ws);
  if (errs.length) {
    out({ ok: false, error: "三关自检失败，拒绝写入: " + errs.slice(0, 5).join("; ") });
    return 1;
  }

  const tmp = WS + ".prune.tmp";
  try {
    fs.writeFileSync(tmp, JSON.stringify(ws, null, 2), "utf8");
    fs.renameSync(tmp, WS);
  } catch (e) {
    try { fs.unlinkSync(tmp); } catch {}
    out({ ok: false, error: "写回 workspace.json 失败: " + e.message });
    return 1;
  }

  // 再删目录（路径必须落在 sessions/ 之下）
  const sessRoot = path.resolve(SESS) + path.sep;
  let okCount = 0;
  const fails = [];
  for (const t of targets) {
    const resolved = path.resolve(t.dir);
    if (!resolved.startsWith(sessRoot)) { fails.push(t.id + ": 路径越界"); continue; }
    try {
      if (t.empty) fs.rmdirSync(resolved);
      else fs.rmSync(resolved, { recursive: true, force: true });
      okCount++;
    } catch (e) { fails.push(t.id + ": " + e.code); }
  }

  out({
    ok: true, applied: true,
    deleted: okCount, failed: fails.length, removedReg,
    bytes: targets.reduce((a, s) => a + s.size, 0),
    deletedIds: targets.filter(t => !fails.some(f => f.startsWith(t.id))).map(t => t.id),
    fails
  });
  return fails.length ? 1 : 0;
}

process.exit(main());
