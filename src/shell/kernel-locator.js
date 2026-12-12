'use strict';
/**
 * kernel-locator —— 内核发现器
 *
 * 配置墙：程序与内核的全部信息交换走环境变量。
 * 程序不读内核 package.json、不解析内核配置树 —— 只拿到「一个 bin.js 绝对路径」就收工。
 *
 * 发现优先级：
 *   1. DSH_LOCAL_SHELL_KERNEL     —— 显式指定内核目录（最高优先，升级=改这一个变量）
 *   2. <程序目录>/kernels/         —— 便携版布局：内核与程序放一起，整个文件夹搬走就能用
 *   3. 通用自动发现                —— %LOCALAPPDATA%、~/.dsh、npm 全局
 *   4. 报错（绝不猜路径）
 *
 * 本项目不依赖任何外部启动器：没有第三方程序也能独立找到并启动内核。
 */
const fs = require("node:fs");
const path = require("node:path");

function discoverKernelDir(env = process.env) {
  // 优先级 1：显式变量
  const declared = env.DSH_LOCAL_SHELL_KERNEL?.trim();
  if (declared) {
    const dir = path.resolve(declared);
    if (!isKernelDir(dir)) {
      throw new Error(`DSH_LOCAL_SHELL_KERNEL 指向的目录不是合法内核: ${dir}`);
    }
    return { dir, source: "env" };
  }
  // 优先级 2：程序目录内的 kernels/（便携优先——与 data/ 同级）
  //   注意：sidecar.js 位于 <项目>/src/shell/，项目根是上两级
  const projectRoot = path.resolve(__dirname, "..", "..");
  const portable = scanKernelsDir(path.join(projectRoot, "kernels"), "portable");
  if (portable) return portable;

  // 优先级 3：通用自动发现（开源用户的主路径）
  const generic = autoDiscover(env);
  if (generic) return generic;


  throw new Error(
    [
      "未发现可用的 DSH 内核。",
      "",
      "请用以下任一方式指定：",
      "  1) 环境变量 DSH_LOCAL_SHELL_KERNEL=<内核目录>   ← 最直接、最推荐",
      "     内核目录 = 含 node_modules/@deepseek-ai/dsh/lib/bin.js 的那一层",
      "  2) 把内核放进程序目录：<程序目录>/kernels/<版本>/   ← 便携版布局",
      "",
      "已尝试的自动发现位置（按顺序）：",
      "  - <程序目录>/kernels/<版本>/",
      "  - <数据根>/../kernels/",
      "  - %LOCALAPPDATA%/dsh-local-shell/kernels/",
      "  - <家目录>/.dsh/kernels/",
      "  - npm 全局安装的 @deepseek-ai/dsh",
    ].join("\n"),
  );
}

/**
 * 扫一个 kernels 容器目录，取版本最高的合法内核。
 * @param {string} kernelsDir 形如 <root>/kernels，其下每个子目录是一个版本
 * @param {string} source     来源标记，写进返回值便于排查
 * @returns {{dir:string, source:string, version:string}|null}
 */
function scanKernelsDir(kernelsDir, source) {
  if (!fs.existsSync(kernelsDir)) return null;
  let entries;
  try { entries = fs.readdirSync(kernelsDir, { withFileTypes: true }); } catch { return null; }
  const versions = entries
    .filter(e => {
      if (!e.isDirectory()) return false;
      // 跳过安装中的临时目录（.tmp-xxx）与任何点开头的隐藏目录，
      // 它们没有完整内核结构，扫进来只会污染版本列表。
      if (e.name.startsWith(".")) return false;
      return isKernelDir(path.join(kernelsDir, e.name));
    })
    .map(e => e.name)
    .sort(compareVersions);
  if (versions.length === 0) return null;
  const best = versions[versions.length - 1];
  return { dir: path.join(kernelsDir, best), source, version: best };
}

/**
 * 通用自动发现：扫几个标准位置找内核（没有设置环境变量时的主路径）。
 * 找到返回 {dir, source, version}，找不到返回 null。
 */
function autoDiscover(env) {
  const local = env.LOCALAPPDATA?.trim();
  const home = env.USERPROFILE?.trim() || env.HOME?.trim();
  const dataRoot = env.DSH_LOCAL_SHELL_DATA_ROOT?.trim();

  const roots = [];
  if (dataRoot) roots.push(path.join(dataRoot, "..", "kernels"));
  if (local) roots.push(path.join(local, "dsh-local-shell", "kernels"));
  if (home) roots.push(path.join(home, ".dsh", "kernels"));

  for (const dir of roots) {
    const hit = scanKernelsDir(dir, "auto-discover");
    if (hit) return hit;
  }

  // npm 全局安装的 @deepseek-ai/dsh：其父目录即"含 node_modules/@deepseek-ai/dsh"的内核根
  if (home) {
    for (const prefix of [
      path.join(home, "AppData", "Roaming", "npm", "node_modules"),
      path.join(home, ".npm-global", "lib", "node_modules"),
      "/usr/local/lib/node_modules",
      "/usr/lib/node_modules",
    ]) {
      const parent = path.dirname(path.dirname(path.dirname(path.join(prefix, "@deepseek-ai", "dsh"))));
      if (isKernelDir(parent)) {
        return { dir: parent, source: "npm-global" };
      }
    }
  }

  return null;
}

/** 合法内核 = 目录下存在 node_modules/@deepseek-ai/dsh/lib/bin.js（只看文件存在，不看内容） */
function isKernelDir(dir) {
  return fs.existsSync(path.join(dir, "node_modules", "@deepseek-ai", "dsh", "lib", "bin.js"));
}

/**
 * 语义化版本比较（只覆盖本项目用到的形态：x.y.z、x.y.z-rc.N、x.y.z-alpha.N）。
 *
 * 关键语义（semver 规定）：**主版本相同的情况下，有预发布标识的版本低于没有的**。
 * 即 0.2.2 > 0.2.2-rc.5。
 *
 * 旧实现把 "-rc.5" 拆成普通数字段参与比较，导致 (0.2.2 vs 0.2.2-rc.5) 算成 -5，
 * 正式版被判成"更旧"——后果是正式版发布后永远选不中，一直跑 rc。
 *
 * @returns 负数表示 a<b，0 表示相等，正数表示 a>b
 */
function compareVersions(a, b) {
  const split = v => {
    const s = String(v).trim().replace(/^v/i, "");
    const [main, pre] = s.split("-", 2);
    return {
      main: main.split(".").map(n => parseInt(n, 10) || 0),
      pre: pre ? pre.split(".") : [],
    };
  };

  const A = split(a);
  const B = split(b);

  // ① 先比主版本段（不足位补 0）
  for (let i = 0; i < Math.max(A.main.length, B.main.length); i++) {
    const d = (A.main[i] || 0) - (B.main[i] || 0);
    if (d !== 0) return d;
  }

  // ② 主版本相等 → 判断预发布
  if (A.pre.length === 0 && B.pre.length === 0) return 0;
  if (A.pre.length === 0) return 1;    // a 是正式版，a 更大
  if (B.pre.length === 0) return -1;   // b 是正式版，b 更大

  // ③ 都是预发布 → 逐段比较（数字段按数值，其余按字典序）
  for (let i = 0; i < Math.max(A.pre.length, B.pre.length); i++) {
    const x = A.pre[i];
    const y = B.pre[i];
    if (x === undefined) return -1;    // 段数少者更小（rc.1 < rc.1.1）
    if (y === undefined) return 1;
    const nx = /^\d+$/.test(x);
    const ny = /^\d+$/.test(y);
    if (nx && ny) {
      const d = parseInt(x, 10) - parseInt(y, 10);
      if (d !== 0) return d;
    } else {
      const d = String(x).localeCompare(String(y));
      if (d !== 0) return d;
    }
  }
  return 0;
}

module.exports = { discoverKernelDir, isKernelDir };
