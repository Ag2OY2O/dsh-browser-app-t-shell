#!/usr/bin/env node
/**
 * migrate-sessions.js — 把任意 DSH 数据目录的会话/工作区合并进本项目 data/
 *
 * 【为什么存在】
 *   便携版要让整个文件夹拷走就能用。官方桌面端的数据在 ~/.dsh，本项目在 data/。
 *   用户可能两边都有会话（甚至同一个工作区 id），要合并而不是覆盖。
 *
 * 【迁移源】
 *   不限于官方桌面端：任何「符合 DSH 数据结构」的目录都行。
 *   判据（与程序侧 is_dsh_data_root 一致）：有 storages/workspace.json 或 sessions/ 目录。
 *   不指定 --source 时默认官方桌面端（~/.dsh）。
 *
 * 【合并规则（实测定的，见 docs/TODO.md C3）】
 *   1. 同一个工作区 id → sessionIds 取并集（两边独有都保留）
 *   2. 目标有同名 title 但 id 不同 → 追加 " (2)" 后缀，不合并
 *   3. 源独有 id → 新增，path 改写为 data/workspaces/<标题>
 *   4. 会话目录合并，不覆盖已有文件
 *   5. 拷完改 path → 必须同步重命名会话目录（projectKey(旧) → projectKey(新)）
 *
 * 【安全约束（照搬 prune-empty-sessions.js 的纪律）】
 *   1. 默认干跑；--apply 才真改
 *   2. 改之前强制备份 workspace.json 到 _bak/migrate-<时间戳>/
 *   3. 写回用原子写（tmp + rename）
 *   4. 源目录只读，绝不改源
 *   5. 只改 workspace.json 的 path 字段，其余字段原样保留（Hermes 五次事故：漏字段 → ZodError）
 *
 * 【用法】
 *   node tools/migrate-sessions.js                        干跑，默认源 ~/.dsh
 *   node tools/migrate-sessions.js --source <目录>        指定源目录
 *   node tools/migrate-sessions.js --apply                真执行
 *   node tools/migrate-sessions.js --apply --source <目录>
 */
"use strict";
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
// 会话归属诊断（复用 audit-session-owners.js；只读）
const { auditAt: auditOwners } = require("./audit-session-owners.js");

const ARGS = process.argv.slice(2);
const APPLY = ARGS.includes("--apply");
const di = ARGS.indexOf("--data");
const DATA = di >= 0 && ARGS[di + 1] ? path.resolve(ARGS[di + 1]) : path.resolve(__dirname, "..", "data");
const si = ARGS.indexOf("--source");
const SOURCE = si >= 0 && ARGS[si + 1] ? path.resolve(ARGS[si + 1]) : path.join(os.homedir(), ".dsh");

/** 复刻内核 projectKey(cwd)（与 Rust workspace.rs:107 同一套规则）。 */
function projectKey(cwd) {
  let out = "", sepRun = false;
  for (const ch of cwd) {
    if (ch === "/" || ch === "\\" || ch === ":") {
      if (!sepRun) out += "-";
      sepRun = true;
    } else if (ch !== "~" && /[A-Za-z0-9._-]/.test(ch)) {
      out += ch; sepRun = false;
    } else {
      for (let i = 0; i < ch.length; i++) {
        out += "~" + ch.charCodeAt(i).toString(16).toUpperCase().padStart(4, "0");
      }
      sepRun = false;
    }
  }
  const trimmed = out.replace(/^-+/, "");
  const body = trimmed || "root";
  return "--" + body.slice(0, 251) + "--";
}

/** 目标工作区目录名：标题里的非法字符替换成 _ */
function safeDirName(title) {
  return (title || "untitled").replace(/[<>:"/\\|?*]/g, "_").replace(/\u201c|\u201d|\u2018|\u2019/g, "_").trim() || "untitled";
}

/** 判断一个目录是不是 DSH 数据目录 */
function isDshDataRoot(dir) {
  try {
    if (fs.existsSync(path.join(dir, "storages", "workspace.json"))) return true;
    if (fs.statSync(path.join(dir, "sessions")).isDirectory()) return true;
  } catch { /* ignore */ }
  return false;
}

function readWorkspaceJson(dir) {
  const p = path.join(dir, "storages", "workspace.json");
  if (!fs.existsSync(p)) return null;
  return JSON.parse(fs.readFileSync(p, "utf8"));
}

/** 找 room 目录冲突的替代名：foo -> foo (2) -> foo (3) ... */
function uniqueTitle(base, used) {
  let name = base, n = 2;
  while (used.has(name.toLowerCase())) { name = base + " (" + n++ + ")"; }
  used.add(name.toLowerCase());
  return name;
}

function fail(msg) { console.error(JSON.stringify({ ok: false, error: msg })); process.exit(1); }

// ============ 1. 侦察 ============
if (!isDshDataRoot(SOURCE)) {
  fail("源目录不是 DSH 数据目录（需有 storages/workspace.json 或 sessions/）：" + SOURCE);
}
if (path.resolve(SOURCE) === path.resolve(DATA)) fail("源目录就是 data/ 自己，无需迁移");
if (!fs.existsSync(path.join(DATA, "storages", "workspace.json")) && !fs.existsSync(path.join(DATA, "sessions"))) {
  fail("目标 data/ 不是 DSH 数据目录，请先启动一次程序：" + DATA);
}

const srcWs = readWorkspaceJson(SOURCE);
const dstWsPath = path.join(DATA, "storages", "workspace.json");
const dstWs = fs.existsSync(dstWsPath) ? JSON.parse(fs.readFileSync(dstWsPath, "utf8")) : { unit: { name: "workspace", version: 2 }, global: {}, tables: { workspaces: {} } };

if (!dstWs.tables) dstWs.tables = {};
if (!dstWs.tables.workspaces) dstWs.tables.workspaces = {};
if (!dstWs.global) dstWs.global = { workspaceIds: [] };
if (!Array.isArray(dstWs.global.workspaceIds)) dstWs.global.workspaceIds = [];

// 【修漏点 2026-12-17】归档/置顶的会话标记也要合并。
// 归档不是移动文件，只是 global.archivedSessionIds 里的 id 列表；
// 会话文件仍在 sessions/ 下。不合并的话迁移后归档会话会变回「未归档」。
// pinnedSessionIds 同理（置顶/收藏）。
for (const field of ["archivedSessionIds", "pinnedSessionIds"]) {
  const dstSet = new Set(Array.isArray(dstWs.global[field]) ? dstWs.global[field] : []);
  const srcList = Array.isArray(srcWs?.global?.[field]) ? srcWs.global[field] : [];
  for (const id of srcList) dstSet.add(id);
  dstWs.global[field] = [...dstSet];
}

const srcTables = (srcWs && srcWs.tables && srcWs.tables.workspaces) || {};
const dstTables = dstWs.tables.workspaces;

// 现有 title 集合（用于重名检测）
const usedTitles = new Set(Object.values(dstTables).map(w => String(w.title || "").toLowerCase()).filter(Boolean));

// ============ 2. 计划 ============
// 用「源路径 → 目标新路径」映射，后面重命名会话目录要用
const pathMap = [];     // { from, to, key }
const sessionCopies = []; // { id, dirs: [...] }
const wsPlans = [];     // 给用户看 / 干跑报告

for (const [id, w] of Object.entries(srcTables)) {
  const srcPath = String(w.path || "");
  if (!srcPath) continue;
  const existing = dstTables[id];
  if (existing) {
    // 同 id → 合并 sessionIds（并集），真正写进目标对象
    const before = new Set(existing.sessionIds || []);
    const merged = new Set(before);
    for (const s of (w.sessionIds || [])) merged.add(s);
    existing.sessionIds = [...merged];

    // 把 path 改写到便携位置：data/workspaces/<标题>
    // 标题用目标已有的 title（保持 GUI 侧一致）。
    // 原路径如果是「程序目录之外」才改；已经是 data/workspaces 下的就不动。
    const title = existing.title || w.title || "untitled";
    const portablePath = path.join(DATA, "workspaces", safeDirName(title));
    const alreadyPortable = String(existing.path || "").startsWith(path.join(DATA, "workspaces"));
    const oldPath = String(existing.path || srcPath);
    if (!alreadyPortable) {
      existing.path = portablePath;
    }
    // 会话目录重命名映射：源 key(旧路径) → 目标 key(新路径)
    pathMap.push({ from: oldPath, to: existing.path, fromSrc: srcPath });
    wsPlans.push({
      kind: "merge",
      id,
      title,
      oldPath: alreadyPortable ? "(已便携)" : oldPath,
      path: existing.path,
      added: merged.size - before.size,
    });
  } else {
    const title = uniqueTitle(String(w.title || "untitled"), usedTitles);
    const newPath = path.join(DATA, "workspaces", safeDirName(title));
    const entry = { ...w, path: newPath, title };
    wsPlans.push({ kind: "add", id, title, path: newPath, srcPath });
    dstTables[id] = entry;
    if (!dstWs.global.workspaceIds.includes(id)) dstWs.global.workspaceIds.push(id);
    pathMap.push({ from: srcPath, to: newPath });
  }
}

// 会话目录计划：两块
//   ① 目标 data/sessions 里已有的「旧 key 目录」要改名成新 key（否则改完 path 会话全丢）
//   ② 源 sessions 里的目录拷过去（按目标 key 落位）
const srcSessions = path.join(SOURCE, "sessions");
const dstSessions = path.join(DATA, "sessions");
const sessionDirPlan = [];   // 源 → 目标拷贝
const dirRenames = [];       // 目标内旧 key → 新 key 改名

// ① 目标已有的旧 key 目录：用 pathMap 的 from(旧路径) 算旧 key，to(新路径) 算新 key
for (const m of pathMap) {
  const oldKey = projectKey(m.from);
  const newKey = projectKey(m.to);
  if (oldKey === newKey) continue;
  if (fs.existsSync(path.join(dstSessions, oldKey))) {
    dirRenames.push({ oldKey, newKey });
  }
}

// ② 源目录：逐个 sessions/<key>
if (fs.existsSync(srcSessions)) {
  for (const key of fs.readdirSync(srcSessions)) {
    const from = path.join(srcSessions, key);
    if (!fs.statSync(from).isDirectory()) continue;
    // 源 key 对应的是源 workspace 的旧 path → 找到目标里的等价 path → 算出目标 key
    const m = pathMap.find(x => projectKey(x.from) === key);
    const toKey = m ? projectKey(m.to) : key;
    sessionDirPlan.push({ from, key, toKey });
  }
}

// 【2026-12-17】全局 AGENTS.md 也跟着搬：
// 便携模式下 DSH_HOME=data → 内核只读 <data>/AGENTS.md（以及 agents 根的 data/agents/AGENTS.md），
// 官方 ~/.dsh/AGENTS.md 不会再被读到。源里若有，目标没有就拷过来；
// 目标已有则不覆盖（避免冲掉用户自己写的项目全局指令）。
const agentsPlans = [];
for (const rel of ["AGENTS.md", path.join("agents", "AGENTS.md")]) {
  const s = path.join(SOURCE, rel);
  const d = path.join(DATA, rel);
  if (!fs.existsSync(s)) continue;
  agentsPlans.push({ from: rel, to: rel, status: fs.existsSync(d) ? "skip-exists" : "copy" });
}

// 【2026-12-17 用户要求】工作区自己的 AGENTS.md 也跟着工作区走：
// 迁移把 workspace.json 的 path 改到 data/workspaces/<标题>（新目录是空的），
// 原工作区目录里的 AGENTS.md 若存在就拷进新目录；不存在就静默跳过。
// 目标已有 AGENTS.md 则不覆盖（保护用户已写好的）。
const workspaceAgentsPlan = [];
for (const m of pathMap) {
  const dest = path.join(m.to, "AGENTS.md");
  const candidates = [...new Set([m.from, m.fromSrc].filter(Boolean))];
  let srcFound = null;
  for (const c of candidates) {
    const sf = path.join(c, "AGENTS.md");
    if (fs.existsSync(sf)) { srcFound = sf; break; }
  }
  if (!srcFound) continue; // 没有就静默跳过
  if (path.resolve(srcFound) === path.resolve(dest)) continue; // 已经是同一个文件
  workspaceAgentsPlan.push({
    from: srcFound,
    to: dest,
    status: fs.existsSync(dest) ? "skip-exists" : "copy",
  });
}

// 报告
const report = {
  ok: true,
  source: SOURCE,
  data: DATA,
  apply: APPLY,
  workspaces: wsPlans,
  sessionDirs: sessionDirPlan.map(s => ({ key: s.key, toKey: s.toKey })),
  dirRenames: dirRenames.map(r => ({ from: r.oldKey, to: r.newKey })),
  agents: agentsPlans,
  workspaceAgents: workspaceAgentsPlan,
  warnings: [],
  // 【归属诊断】迁移前（只读）；apply 后再复核一次
  ownerAuditBefore: auditOwners(DATA),
};
if (wsPlans.some(p => p.kind === "add") && !fs.existsSync(path.join(DATA, "workspaces"))) {
  report.warnings.push("目标 workspaces/ 目录不存在，apply 时会创建");
}

if (!APPLY) {
  console.log(JSON.stringify(report, null, 2));
  process.exit(0);
}

// ============ 3. 执行（--apply）============
// 3.0 备份
const stamp = new Date().toISOString().replace(/[:.]/g, "-");
const bakDir = path.resolve(__dirname, "..", "_bak", "migrate-" + stamp);
fs.mkdirSync(bakDir, { recursive: true });
if (fs.existsSync(dstWsPath)) fs.copyFileSync(dstWsPath, path.join(bakDir, "workspace.json.before"));
// 回滚清单：记下这次会动哪些路径，便于人工回滚
fs.writeFileSync(path.join(bakDir, "rollback.json"), JSON.stringify({
  source: SOURCE, data: DATA,
  ws: wsPlans.map(w => ({ id: w.id, oldPath: w.oldPath, newPath: w.path })),
  dirRenames: dirRenames.map(r => ({ oldKey: r.oldKey, newKey: r.newKey })),
}, null, 2));

// 3.1 拷会话目录（合并不覆盖）
function copyDirMerge(src, dst) {
  fs.mkdirSync(dst, { recursive: true });
  for (const e of fs.readdirSync(src, { withFileTypes: true })) {
    const s = path.join(src, e.name), d = path.join(dst, e.name);
    if (e.isDirectory()) copyDirMerge(s, d);
    else if (!fs.existsSync(d)) fs.copyFileSync(s, d);
  }
}
// 3.0b 目标已有的旧 key 目录改名为新 key（否则改完 path 目标自己的会话全丢）。
// 新 key 目录若已存在，合并内容后删掉旧目录，避免同名会话重复/冲突。
for (const rn of dirRenames) {
  const oldDir = path.join(dstSessions, rn.oldKey);
  const newDir = path.join(dstSessions, rn.newKey);
  if (!fs.existsSync(oldDir)) continue;
  if (fs.existsSync(newDir)) {
    copyDirMerge(oldDir, newDir);
    fs.rmSync(oldDir, { recursive: true, force: true });
  } else {
    fs.renameSync(oldDir, newDir);
  }
}

for (const s of sessionDirPlan) {
  copyDirMerge(s.from, path.join(dstSessions, s.toKey));
}

// 3.2 拷 session_projcache（不是可丢缓存）
const srcCache = path.join(SOURCE, "storages", "session_projcache");
if (fs.existsSync(srcCache)) copyDirMerge(srcCache, path.join(DATA, "storages", "session_projcache"));

// 3.3 拷插件小数据（只拷已知安全的小文件，不给整包）
for (const f of ["schedule.json", "team_rooms.json", "archive_manager_favorites.json", "dsh-image-gen-spend.json"]) {
  const s = path.join(SOURCE, "storages", f), d = path.join(DATA, "storages", f);
  if (fs.existsSync(s) && !fs.existsSync(d)) fs.copyFileSync(s, d);
}

// 3.3b 拷全局 AGENTS.md（目标已有则跳过）
for (const ap of agentsPlans) {
  if (ap.status !== "copy") continue;
  const s = path.join(SOURCE, ap.from), d = path.join(DATA, ap.to);
  fs.mkdirSync(path.dirname(d), { recursive: true });
  if (fs.existsSync(s)) fs.copyFileSync(s, d);
}

// 3.3c 拷工作区自带的 AGENTS.md（目标已有则跳过）
for (const wa of workspaceAgentsPlan) {
  if (wa.status !== "copy") continue;
  // 【ocr medium 修复】计划阶段查过一次，执行阶段必须再查一次：
  // 计划与执行之间会拷会话/projcache/插件数据，目标可能已被写入；
  // 只在计划时判断，「目标已有则不覆盖」的保护就会在执行期失效。
  if (fs.existsSync(wa.to)) continue;
  fs.mkdirSync(path.dirname(wa.to), { recursive: true });
  if (fs.existsSync(wa.from)) fs.copyFileSync(wa.from, wa.to);
}

// 3.4 建工作区目录
for (const p of wsPlans) {
  if (p.kind === "add") fs.mkdirSync(p.path, { recursive: true });
}

// 3.5 原子写回 workspace.json（只改 path/title/sessionIds，其余原样）
const tmp = dstWsPath + ".tmp-" + process.pid;
fs.writeFileSync(tmp, JSON.stringify(dstWs, null, 2) + "\n");
fs.renameSync(tmp, dstWsPath);

report.backup = bakDir;
// 【归属诊断】迁移后复核：确认没引入新异常
report.ownerAuditAfter = auditOwners(DATA);
console.log(JSON.stringify(report, null, 2));
