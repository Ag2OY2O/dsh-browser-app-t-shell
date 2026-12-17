#!/usr/bin/env node
/**
 * bump-version.js — 一条命令同步项目各处的版本号（C5 版本集中化）
 *
 * 版本真相源：\`src/tauri/Cargo.toml\` 的 [package] version。
 * 同步位置：
 *   - src/tauri/Cargo.toml      [package] version
 *   - src/updater/Cargo.toml    [package] version
 *   - npm/package.json          version + dshShell.releaseTag (v<version>)
 *   - manifest.json             存在才改：program.version / program.releaseTag（本地发布契约，gitignored）
 *   - CHANGELOG.md              若有 \`## [未发布]\` 改成 \`## [<version>] - <today>\`
 *   - src/tauri/tauri.conf.json **不写** version —— Tauri 2 省略该字段时自动读 Cargo.toml
 *   - Cargo.lock 由 cargo build 自动刷新
 *
 * 用法：
 *   node tools/bump-version.js 0.1.1-rc1        # 真改
 *   node tools/bump-version.js 0.1.1-rc1 --dry  # 只看会改什么
 */
"use strict";
const fs = require("node:fs");
const path = require("node:path");
const ROOT = path.resolve(__dirname, "..");

function fail(msg) { console.error("bump-version: " + msg); process.exit(1); }

const args = process.argv.slice(2);
const DRY = args.includes("--dry");
const version = args.find(a => !a.startsWith("--"));
if (!version) fail("缺少版本号参数，例如：node tools/bump-version.js 0.1.1-rc1");
// 严格 semver（语义化版本 2.0.0）：不接受前导零（1.2.3-01），允许 +build 元数据。
const SEMVER = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*)(?:\.(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*))*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/;
if (!SEMVER.test(version)) fail("版本号不符合 semver：" + version);
const tag = "v" + version;

function bumpCargoToml(rel) {
  const f = path.join(ROOT, rel);
  if (!fs.existsSync(f)) { console.log("skip (不存在): " + rel); return; }
  const src = fs.readFileSync(f, "utf8");
  // 只在 [package] 段里找 version，不能全局匹配第一个 version =（别的段也可能有）
  const pkgIdx = src.indexOf("[package]");
  if (pkgIdx < 0) fail(rel + " 中找不到 [package] 段");
  const head = src.slice(0, pkgIdx);
  const rest = src.slice(pkgIdx);
  const m = rest.match(/^version\s*=\s*"[^"]*"/m);
  if (!m) fail(rel + " 的 [package] 段里找不到 version = \"...\"");
  const out = head + rest.replace(m[0], 'version = "' + version + '"');
  if (!DRY) fs.writeFileSync(f, out);
  console.log((DRY ? "[dry] " : "✔ ") + rel + " -> " + version);
}

bumpCargoToml("src/tauri/Cargo.toml");
bumpCargoToml("src/updater/Cargo.toml");

{
  const f = path.join(ROOT, "npm/package.json");
  if (fs.existsSync(f)) {
    let pkg;
    try {
      pkg = JSON.parse(fs.readFileSync(f, "utf8"));
    } catch (e) {
      fail("npm/package.json 解析失败: " + e.message);
    }
    pkg.version = version;
    if (pkg.dshShell && typeof pkg.dshShell === "object") pkg.dshShell.releaseTag = tag;
    else pkg.dshShell = { releaseTag: tag };
    if (!DRY) fs.writeFileSync(f, JSON.stringify(pkg, null, 2) + "\n");
    console.log((DRY ? "[dry] " : "✔ ") + "npm/package.json version=" + version + " releaseTag=" + tag);
  }
}

{
  const f = path.join(ROOT, "manifest.json");
  if (fs.existsSync(f)) {
    try {
      const m = JSON.parse(fs.readFileSync(f, "utf8"));
      if (m.program && typeof m.program === "object") {
        m.program.version = version;
        m.program.releaseTag = tag;
        if (!DRY) fs.writeFileSync(f, JSON.stringify(m, null, 2) + "\n");
        console.log((DRY ? "[dry] " : "✔ ") + "manifest.json program.version=" + version + " releaseTag=" + tag);
      }
    } catch (e) { console.log("skip manifest.json（解析失败）: " + e.message); }
  }
}

{
  const f = path.join(ROOT, "CHANGELOG.md");
  if (fs.existsSync(f)) {
    const src = fs.readFileSync(f, "utf8");
    if (src.includes("## [未发布]")) {
      const today = new Date().toISOString().slice(0, 10);
      const out = src.replace("## [未发布]", "## [" + version + "] - " + today);
      if (!DRY) fs.writeFileSync(f, out);
      console.log((DRY ? "[dry] " : "✔ ") + "CHANGELOG.md 未发布 -> " + version);
    }
  }
}

console.log(DRY ? "dry-run 完成（未写入）" : "版本号已同步为 " + version);
console.log("提示：Cargo.lock 由 cargo build 自动刷新；tauri.conf.json 不再写 version（读 Cargo.toml）。");
