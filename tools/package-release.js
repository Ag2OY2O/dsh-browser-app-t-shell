#!/usr/bin/env node
/**
 * package-release.js — 打更新包（zip）
 *
 * 【为什么存在】
 *   update.exe 下载的是整包 zip，不是单个 exe。
 *   整包替换避免「主程序已更新、update.exe 还是旧的」这种混合状态。
 *
 * 【zip 里放什么】
 *   - dsh-local-shell.exe  主程序
 *   - update.exe           更新器自己（自更新）
 *   - uninstall.exe        卸载器
 *   install.exe 不放：它已并入 NSIS 安装包，不是独立文件。
 *
 * 【用法】
 *   node tools/package-release.js --tag v0.1.0
 *   产出：dist/dsh-shell-<version>.zip
 */
const fs = require("node:fs");
const path = require("node:path");
const { execFileSync } = require("node:child_process");

const ROOT = path.resolve(__dirname, "..");
const DIST = path.join(ROOT, "dist");

function arg(name) {
  const i = process.argv.indexOf(name);
  return i >= 0 ? process.argv[i + 1] : null;
}

const tag = arg("--tag");
if (!tag) {
  console.error("缺少 --tag，例如：node tools/package-release.js --tag v0.1.0");
  process.exit(1);
}
const version = tag.replace(/^v/, "");

// 1) 找齐三个 exe
// 必需产物：缺了就没法更新
const required = [
  { name: "dsh-local-shell.exe", path: path.join(ROOT, "src/tauri/target/release/dsh-local-shell.exe") },
  { name: "update.exe", path: path.join(ROOT, "src/updater/target/release/dsh-updater.exe") },
];

// 可选产物：uninstall.exe 由 NSIS 在安装时生成，不在构建产物里。
// 如果本机装过（%LOCALAPPDATA%），可以顺带打包；没有就跳过。
const optional = [
  {
    name: "uninstall.exe",
    path: path.join(process.env.LOCALAPPDATA || "", "DSH Browser App Shell", "uninstall.exe"),
  },
];

const missing = required.filter((s) => !fs.existsSync(s.path));
if (missing.length) {
  console.error("缺少必需产物：");
  for (const m of missing) console.error("  " + m.name + " <- " + m.path);
  console.error("");
  console.error("请先构建：");
  console.error("  cd src/tauri && cargo tauri build");
  console.error("  cd src/updater && cargo build --release");
  process.exit(1);
}

const sources = required.slice();
for (const o of optional) {
  if (fs.existsSync(o.path)) {
    sources.push(o);
  } else {
    console.log("  " + o.name.padEnd(24) + "(跳过：本机未安装，NSIS 安装时生成)");
  }
}

// 2) 准备临时目录
fs.mkdirSync(DIST, { recursive: true });
const stage = path.join(DIST, "_stage");
fs.rmSync(stage, { recursive: true, force: true });
fs.mkdirSync(stage, { recursive: true });

for (const s of sources) {
  fs.copyFileSync(s.path, path.join(stage, s.name));
  const size = fs.statSync(s.path).size;
  console.log("  " + s.name.padEnd(24) + (size / 1024).toFixed(0) + " KB");
}

// 3) 打 zip（用 PowerShell Compress-Archive，零依赖）
const zipName = "dsh-shell-" + version + ".zip";
const zipPath = path.join(DIST, zipName);
if (fs.existsSync(zipPath)) fs.rmSync(zipPath);

const ps = [
  "$ErrorActionPreference='Stop'",
  "Compress-Archive -Path '" + path.join(stage, "*") + "' -DestinationPath '" + zipPath + "' -Force",
].join("; ");

try {
  execFileSync("powershell", ["-NoProfile", "-NonInteractive", "-Command", ps], { stdio: "pipe" });
} catch (e) {
  console.error("打包失败：" + (e.stderr ? e.stderr.toString() : e.message));
  process.exit(1);
}

fs.rmSync(stage, { recursive: true, force: true });

const size = fs.statSync(zipPath).size;
console.log("");
console.log("产出：" + zipPath);
console.log("大小：" + (size / 1024 / 1024).toFixed(2) + " MB");

// 4) 生成 SHA256SUMS（更新链的完整性凭证）
// 为什么必须做：update.exe / install.js 只校验大小防不住伪造；
// GitHub 账号失陷时攻击者能换掉 zip，校验和能挡住。
const crypto = require("node:crypto");
const sumsPath = path.join(DIST, "SHA256SUMS");
const zipData = fs.readFileSync(zipPath);
const zipHash = crypto.createHash("sha256").update(zipData).digest("hex");

// setup.exe 也在 Release 里，一并算上
let lines = [zipHash + "  " + zipName];
const setupDir = path.join(__dirname, "..", "src", "tauri", "target", "release", "bundle", "nsis");
if (fs.existsSync(setupDir)) {
  for (const f of fs.readdirSync(setupDir)) {
    if (f.endsWith(".exe")) {
      const h = crypto.createHash("sha256").update(fs.readFileSync(path.join(setupDir, f))).digest("hex");
      lines.push(h + "  " + f);
    }
  }
}
fs.writeFileSync(sumsPath, lines.join("\n") + "\n", "utf8");
console.log("校验和：" + sumsPath + "（" + lines.length + " 个文件）");
console.log("");
console.log("上传到 Release：");
console.log("  gh release upload " + tag + " \"" + zipPath + "\" \"" + sumsPath + "\" --clobber");