'use strict';
/**
 * sidecar —— DSH-Local-Shell 编排主入口
 *
 * 职责链：发现内核 → 复连或拉起内核 → 输出 web URL。
 * 输出协议（stdout，Tauri 程序读）：一行 JSON {"event":"ready","url":...} 或 {"event":"error",...}
 * 纪律：本文件不含任何 DSH 语义（五道墙），Tauri 程序只消费 stdout 的 URL。
 */
const path = require("node:path");
const { discoverKernelDir } = require("./kernel-locator");
const { ensureKernel } = require("./kernel-runner");
const { startHealthWatch } = require("./health-watch");
// 不复向任何外部启动器登记实例。复连探测只读本项目自己的 runtime/shell-state.json。

const INSTANCE_NAME = "DSH-Local-Shell";
const log = m => console.error(`[sidecar] ${m}`); // stdout 专供协议帧，日志走 stderr

/**
 * 数据根解析（便携优先）。
 *
 * 优先级（与内核发现保持一致的三级链）：
 *   1. 环境变量 DSH_LOCAL_SHELL_DATA_ROOT   —— 显式覆盖，最高优先
 *   2. 项目目录内的 ./data/                  —— 便携版布局：整个文件夹搬走就能用
 *   3. 平台标准目录                          —— 兜底（LOCALAPPDATA / XDG / ~/.local/share）
 *
 * 【为什么便携优先】本项目的目标是"U 盘便携版"：把整个程序目录拷到另一台机器就能用，
 * 用户数据、插件配置、模型文件全在里面。平台目录只作为没有写权限时的兜底。
 */
function resolveDataRoot(env) {
  const path = require("node:path");

  // 1) 环境变量覆盖
  const fromEnv = env.DSH_LOCAL_SHELL_DATA_ROOT?.trim();
  if (fromEnv) return { dir: fromEnv, source: "env" };

  // 2) 项目内 ./data（可执行文件所在目录的 data 子目录）
  //    注意：sidecar.js 位于 <项目>/src/shell/，项目根是上两级
  const projectRoot = path.resolve(__dirname, "..", "..");
  const portable = path.join(projectRoot, "data");
  return { dir: portable, source: "portable" };
}

/**
 * 复连探测：读上一轮自己写的 runtime/shell-state.json，取真实端口。
 * 只读自己的状态文件——零外部依赖。
 * 读不到 / 格式不对 → 返回 null，走正常拉起流程。
 */
function findOwnRunningInstance(projectRoot) {
  const fs = require("node:fs");
  const p = require("node:path").join(projectRoot, "runtime", "shell-state.json");
  try {
    const v = JSON.parse(fs.readFileSync(p, "utf-8"));
    const port = Number(new URL(v.url).port);
    return Number.isFinite(port) && port > 0 ? { port, url: v.url } : null;
  } catch { return null; }
}

/** 平台兜底目录（仅用于提示何处可放数据，不自动创建） */
function platformFallback(env) {
  const path = require("node:path");
  const local = env.LOCALAPPDATA?.trim();
  if (process.platform === "win32" && local) return path.join(local, "dsh-local-shell", "data");
  const xdg = env.XDG_DATA_HOME?.trim();
  if (xdg) return path.join(xdg, "dsh-local-shell", "data");
  const home = env.HOME?.trim() || env.USERPROFILE?.trim();
  if (home) return path.join(home, ".local", "share", "dsh-local-shell", "data");
  return null;
}


/**
 * sidecar 单实例锁：用独占方式打开一个锁文件。
 *
 * 为什么用文件而不复用命名 Mutex：Node 侧没有 CreateMutexW；
 * 而独占打开（wx）在 Windows 上依赖文件句柄，进程被杀时系统自动关句柄 → 锁自动释放，
 * 不会出现"上次崩溃留下锁文件，之后就再也起不来"的死局。
 *
 * @returns {{ release: () => void } | null} null 表示已有实例在跑
 */
function acquireSidecarLock(projectRoot) {
  const fs = require("node:fs");
  const lockPath = require("node:path").join(projectRoot, "runtime", "sidecar.lock");
  try {
    fs.mkdirSync(require("node:path").dirname(lockPath), { recursive: true });
    const fd = fs.openSync(lockPath, "wx");  // wx = 独占创建，已存在则抛错
    fs.writeSync(fd, String(process.pid));
    return {
      release: () => {
        try { fs.closeSync(fd); } catch {}
        try { fs.unlinkSync(lockPath); } catch {}
      },
    };
  } catch (e) {
    if (e.code !== "EEXIST") return null;
    //
    // 锁文件已存在：必须确认持有者是不是**真的还在跑的 sidecar**。
    //
    // 不能用 process.kill(pid, 0) 判断：那个只能确认"这个 PID 有没有进程"，
    // 而 PID 会被系统复用——上一个 sidecar 死了，它的 PID 可能已经给了一个完全无关的进程，
    // 于是锁被误判成"仍被持有"，程序就永远起不来（实测踩过）。
    //
    // 正确做法：查该 PID 的进程名，必须是 node 才算持有者还活着。
    let holderPid = 0;
    try {
      holderPid = parseInt(fs.readFileSync(lockPath, "utf-8").trim(), 10);
    } catch { return null; }

    const alive = isSidecarAlive(holderPid);
    if (alive) return null;   // 真的已有 sidecar 在跑

    // 持有者已死 → 清掉孤儿锁并重新获取
    log(`清理孤儿锁（pid=${holderPid} 已不是运行中的 sidecar）`);
    try { fs.unlinkSync(lockPath); } catch {}
    try {
      const fd2 = fs.openSync(lockPath, "wx");
      fs.writeSync(fd2, String(process.pid));
      return {
        release: () => {
          try { fs.closeSync(fd2); } catch {}
          try { fs.unlinkSync(lockPath); } catch {}
        },
      };
    } catch { return null; }
  }
}

/**
 * 判断某个 PID 是不是一个仍在运行的 node 进程（sidecar 的宿主）。
 * 用 tasklist 查进程名：毫秒级，且能挡住 PID 复用造成的误判。
 */
function isSidecarAlive(pid) {
  if (!Number.isFinite(pid) || pid <= 0) return false;
  try {
    const { execFileSync } = require("node:child_process");
    const out = execFileSync("tasklist", ["/FI", `PID eq ${pid}`, "/FO", "CSV", "/NH"], {
      encoding: "utf-8",
      timeout: 3000,
      windowsHide: true,
    });
    return /node\.exe/i.test(out);
  } catch {
    // tasklist 失败时保守处理：当作"没有活着的 sidecar"，允许启动。
    // 宁可多起一个（会被端口/内核的原子锁兜住），也不要因为查不到而永远起不来。
    return false;
  }
}

/**
 * 强制重启模式：跳过单实例锁与复连，先停掉在跑的内核，再重新拉起。
 *
 * 由程序在「重启内核（会中断）」菜单里以 `node sidecar.js --force-restart` 调用。
 * 与普通启动的区别：普通启动发现已有内核就复连复用；这个模式必须换掉它。
 */
const FORCE_RESTART = process.argv.includes("--force-restart");

async function main() {
  const lockRoot = path.resolve(__dirname, "..", "..");

  // 0) 单实例锁。
  //    强制重启模式下，锁的意义反过来：要先接管"别人持有的锁"，再重新建。
  //    否则会像实测那样——被锁挡住，什么都不做。
  let lock;
  if (FORCE_RESTART) {
    log("强制重启模式：忽略已有 sidecar 锁，接管控制权");
    try { require("node:fs").unlinkSync(require("node:path").join(lockRoot, "runtime", "sidecar.lock")); } catch {}
    lock = acquireSidecarLock(lockRoot);
    if (!lock) {
      process.stdout.write(JSON.stringify({ event: "error", message: "强制重启时仍无法获取 sidecar 锁" }) + "\n");
      process.exit(1);
    }
  } else {
    lock = acquireSidecarLock(lockRoot);
    if (!lock) {
      log("已有 sidecar 实例在运行，本次退出（由程序复用已有内核）");
      process.stdout.write(JSON.stringify({ event: "reused", message: "已有 sidecar 实例" }) + "\n");
      process.exit(0);
    }
  }
  process.on("exit", () => lock.release());
  process.on("SIGINT", () => { lock.release(); process.exit(0); });

  // 1) 发现内核（配置墙：只拿路径，不看内容）
  const kernel = discoverKernelDir();
  log(`内核: ${kernel.dir} (来源=${kernel.source})`);

  // 2) 数据根：沿用已验证的 D 盘布局；workspace 用当前目录
  const env = process.env;
  // 数据根用程序专属变量，避免与其他 DSH 客户端共用同一个数据目录互相污染。
  // 便携优先：环境变量 > 项目内 ./data > 平台兜底
  const rootInfo = resolveDataRoot(env);
  const dshHome = rootInfo.dir;
  log(`数据根: ${dshHome}（来源: ${rootInfo.source}）`);
  if (rootInfo.source === "portable") {
    log("  → 便携模式：数据与程序同目录，整个文件夹可整体迁移");
    const fb = platformFallback(env);
    if (fb) log(`  → 如需改用平台目录，设置 DSH_LOCAL_SHELL_DATA_ROOT=${fb}`);
  }
  const workspace = process.cwd();

  // 3) 不向任何外部启动器登记实例。本程序独立运行，不给别人写数据。

  // 4) 复连或拉起内核（生命周期墙）。复连端口读本项目自己的 shell-state.json（上一轮真实端口），不写死
  const projectRoot = path.resolve(__dirname, "..", "..");
  const running = findOwnRunningInstance(projectRoot);
  // 优先复用上一轮端口（避免换端口导致 origin 变化、cookie 失效），否则从 3080 起选
  const port = running?.port || Number(env.DSH_LOCAL_SHELL_PORT || 3080);
  const persistPath = path.join(__dirname, "..", "..", "runtime", "shell-state.json");
  const { reused, httpUrl, proc } = await ensureKernel({
    kernelDir: kernel.dir,
    dshHome,
    profile: env.DSH_LOCAL_SHELL_PROFILE || "web",
    port,
    candidatePorts: FORCE_RESTART ? [] : [running?.port, 3080],  // 强制重启不参与复连探测
    persistPath,
    forceRestart: FORCE_RESTART,
    log,
    onServerDied: () => {
      log("[sidecar] 内核服务已退出");
    },
  });

  // 5) 向程序报 URL（stdout 唯一协议帧）。运行态已由 kernel-runner 写进 runtime/shell-state.json
  process.stdout.write(JSON.stringify({ event: "ready", url: httpUrl, reused, kernelVersion: kernel.version || "env" }) + "\n");

  // 【A14】启动健康监视：补「卡死但不退出」的盲区。
  // 只读取证，不重启不杀进程；异常才落快照，平时只探活。
  const health = startHealthWatch({
    url: httpUrl,
    runtimeDir: path.join(projectRoot, "runtime"),
    log,
  });

  // sidecar 常驻：内核活着它就活着；内核退出时标记并退出（Tauri 程序据此决策重拉/恢复页）
  if (proc) {
    proc.on("exit", () => {
      log("内核已退出，sidecar 收尾");
      health.stop();
      process.exit(0);
    });
  }
}

// 【P3】只有被直接执行时才跑 main()。
// 被 require 时只导出纯函数供测试用——否则测试一 import 就会真的去拉内核。
if (require.main === module) {
  main().catch(e => {
    process.stdout.write(JSON.stringify({ event: "error", message: String(e?.message || e) }) + "\n");
    process.exit(1);
  });
}

module.exports = {
  resolveDataRoot,
  findOwnRunningInstance,
  platformFallback,
  acquireSidecarLock,
  isSidecarAlive,
};
