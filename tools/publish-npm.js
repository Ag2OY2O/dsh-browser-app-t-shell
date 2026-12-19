#!/usr/bin/env node
/**
 * publish-npm.js — 发布 npm 包装包
 *
 * 【为什么存在】
 *   本机 npm registry 指向 npmmirror（只读镜像，不能发布）。
 *   每次手动加 --registry 容易忘，所以固化成脚本。
 *
 * 【用法】
 *   node tools/publish-npm.js --tag v0.1.0        # 指定要指向的 GitHub release
 *   node tools/publish-npm.js --tag v0.1.0 --dry  # 只打包不发布
 *   node tools/publish-npm.js --tag v0.1.1-rc1 --npm-dist-tag next  # 指定 npm dist-tag
 *
 * 【它做什么】
 *   1. 把 --tag 写进 npm/package.json 的 dshShell.releaseTag
 *   2. 校验包内容（文件齐全、语法正确）
 *   3. npm publish --registry https://registry.npmjs.org
 *
 * 【dist-tag 规则】npm 要求预发布版本（版本号含 `-`）发布时显式传 --tag：
 *   正式版自动用 `latest`，预发布自动用 `next`；--npm-dist-tag 可覆盖。
 *   该值会出现在发布前的摘要里，发布不可逆，先核对。
 *
 * 【版本号怎么改】
 *   改 npm/package.json 的 version 字段，或传 --version 1.2.3。
 *   这是"我们认为的稳定版"，与内核版本无关（内核永远取最新）。
 */
const fs = require("node:fs");
const path = require("node:path");
const { execFileSync } = require("node:child_process");

const ROOT = path.resolve(__dirname, "..");
const NPM_DIR = path.join(ROOT, "npm");
const PKG = path.join(NPM_DIR, "package.json");
const REGISTRY = "https://registry.npmjs.org";

function arg(name) {
  const i = process.argv.indexOf(name);
  return i >= 0 ? process.argv[i + 1] : null;
}
const dry = process.argv.includes("--dry");
const tag = arg("--tag");
const version = arg("--version");
// npm 要求预发布版本（含 -rc1 这类）发布时显式给出 dist-tag；
// 默认 rc 走 next，正式版走 latest，也可用 --npm-dist-tag 指定。
const npmDistTag = arg("--npm-dist-tag");

if (!tag) {
  console.error("缺少 --tag，例如：node tools/publish-npm.js --tag v0.1.0");
  process.exit(1);
}
if (!/^v\d+\.\d+\.\d+/.test(tag)) {
  console.error("--tag 格式应为 vX.Y.Z，收到：" + tag);
  process.exit(1);
}
// 【ocr 修复】--npm-dist-tag 格式校验必须早于任何写盘：
// 非法输入在写 npm/package.json 之前就退出，不能留下被改过的文件。
if (npmDistTag && !/^[a-z0-9][a-z0-9._-]*$/i.test(npmDistTag)) {
  console.error("--npm-dist-tag 格式不对：" + npmDistTag + "（应形如 next / latest）");
  process.exit(1);
}

// 1) 校验文件齐全
const required = ["package.json", "bin/cli.js", "lib/install.js", "README.md"];
for (const f of required) {
  if (!fs.existsSync(path.join(NPM_DIR, f))) {
    console.error("缺少文件：" + f);
    process.exit(1);
  }
}

// 2) 语法检查
for (const f of ["bin/cli.js", "lib/install.js"]) {
  try {
    execFileSync(process.execPath, ["--check", path.join(NPM_DIR, f)], { stdio: "pipe" });
  } catch (e) {
    console.error("语法错误：" + f);
    process.exit(1);
  }
}

// 3) 写入 tag 与可选版本号
const pkg = JSON.parse(fs.readFileSync(PKG, "utf8"));
const before = { version: pkg.version, tag: pkg.dshShell && pkg.dshShell.releaseTag };
pkg.dshShell = pkg.dshShell || {};
pkg.dshShell.releaseTag = tag;
if (version) pkg.version = version;
const isPrerelease = String(pkg.version).includes("-");
const releaseDistTag = npmDistTag || (isPrerelease ? "next" : "latest");
fs.writeFileSync(PKG, JSON.stringify(pkg, null, 2) + "\n", "utf8");

console.log("包名    : " + pkg.name);
console.log("版本    : " + before.version + (version ? " -> " + version : ""));
console.log("release : " + before.tag + " -> " + tag);
console.log("registry: " + REGISTRY);
console.log("dist-tag: " + releaseDistTag + (npmDistTag ? "（--npm-dist-tag 指定）" : "（自动）"));

if (dry) {
  console.log("");
  console.log("[--dry] 只写入配置，不发布。");
  process.exit(0);
}

// 4) 发布
try {
  execFileSync("npm", ["publish", "--registry", REGISTRY, "--tag", releaseDistTag], {
    cwd: NPM_DIR,
    stdio: "inherit",
    shell: true,
  });
  console.log("");
  console.log("发布成功：" + pkg.name + "@" + pkg.version + "（dist-tag: " + releaseDistTag + "）");
} catch (e) {
  console.error("");
  console.error("发布失败。常见原因：");
  console.error("  - 版本号已存在（npm 不允许覆盖已发布版本，需先改 version）");
  console.error("  - 未登录：npm login --registry " + REGISTRY);
  console.error("  - 需要 2FA 验证码");
  process.exit(1);
}