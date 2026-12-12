#!/usr/bin/env node
/**
 * dsh-shell — npm 包装入口
 *
 * 【为什么存在】
 *   咱们不是 Node 程序，是 Windows 桌面程序。但 DSH 生态习惯用 npm 分发，
 *   所以发一个几 KB 的包装包：负责把真正的安装程序拉下来并执行。
 *
 * 【不做什么】
 *   - 不把程序打进 npm（13MB 的 exe 不适合走 npm）
 *   - 不动态取 latest（版本由 package.json 的 dshShell.releaseTag 指定，
 *     方便我们同步"我们认为的稳定版"）
 */
const { install } = require("../lib/install.js");

const tag = require("../package.json").dshShell.releaseTag;

install({ tag }).then(
  (code) => process.exit(code),
  (e) => {
    console.error("安装失败：" + (e && e.message ? e.message : e));
    console.error("");
    console.error("也可以手动下载：");
    console.error("  https://github.com/Ag2OY2O/dsh-browser-app-t-shell/releases/tag/" + tag);
    process.exit(1);
  }
);