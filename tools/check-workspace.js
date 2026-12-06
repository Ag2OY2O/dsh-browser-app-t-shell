#!/usr/bin/env node
// check-workspace.js —— workspace.json 改后自查（三关，一关都别跳）
//
// 用法：
//   node tools/check-workspace.js                    默认检查 <项目>/data/storages/workspace.json
//   node tools/check-workspace.js <文件路径>          指定文件
//
// 三关：① JSON 可解析  ② 每条记录必填字段齐全  ③ 一致性五查
// 判据：最后一行必须是「✓ 全部通过」；任何 ✗ = 重启必炸，改完不算完。
//
// 来源：改写自 Hermes 的 ~/.dsh/check-workspace.js（本机 Agent 工具，逻辑保留）。
// 差异：默认路径改为本项目自己的 workspace.json，并支持相对/绝对路径。
const fs = require("fs");
const path = require("path");

const projectRoot = path.resolve(__dirname, "..");
const target = process.argv[2]
  ? path.resolve(process.argv[2])
  : path.join(projectRoot, "data", "storages", "workspace.json");

console.log("检查目标: " + target);
console.log("");

let j;
try {
  j = JSON.parse(fs.readFileSync(target, "utf8"));
} catch (e) {
  console.log("✗ 第一关: 读取或解析失败: " + e.message);
  process.exit(1);
}
console.log("✓ 第一关: JSON 有效");

// ② 必填字段
let bad = 0;
const req = ["path", "title", "sessionIds", "createdAt", "updatedAt"];
const workspaces = j?.tables?.workspaces;
if (!workspaces || typeof workspaces !== "object") {
  console.log("✗ 第二关: 缺少 tables.workspaces");
  process.exit(1);
}
for (const [k, v] of Object.entries(workspaces)) {
  const miss = req.filter(f => v[f] === undefined);
  if (miss.length) {
    bad++;
    console.log("✗ 缺字段: " + k + " (" + (v.title || "?") + ") 缺 " + miss.join(","));
  }
}
if (!bad) console.log("✓ 第二关: 必填字段齐全");

// ③ 一致性五查
let n2 = 0;
const order = j?.global?.workspaceIds || [];
const rows = Object.keys(workspaces);

if (order.length !== rows.length) {
  n2++;
  console.log("✗ order 与表行数不一致: " + order.length + " ≠ " + rows.length);
}
for (const id of order) {
  if (!rows.includes(id)) { n2++; console.log("✗ order 有但表里没有: " + id); }
}
for (const r of rows) {
  if (!order.includes(r)) { n2++; console.log("✗ orphan(表里有但 order 没有): " + r); }
}

const paths = new Set();
for (const w of Object.values(workspaces)) {
  if (paths.has(w.path)) { n2++; console.log("✗ path 冲突: " + w.path); }
  else paths.add(w.path);
}

const owners = new Map();
for (const w of Object.values(workspaces)) {
  for (const sid of (w.sessionIds || [])) {
    if (owners.has(sid)) {
      n2++;
      console.log("✗ 双主: " + sid + " ∈ " + owners.get(sid) + " + " + w.title);
    } else owners.set(sid, w.title);
  }
}
if (!n2) console.log("✓ 第三关: 一致性五查通过");

const total = bad + n2;
console.log("");
console.log(total ? "✗ 共 " + total + " 处问题——修完前不算改完" : "✓ 全部通过，可以放心重启");
process.exit(total ? 1 : 0);